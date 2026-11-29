//! Integration tests for `furryties-ipc` framing, router metrics, topic filtering,
//! and multi-client RPC + broadcast roundtrips.

use furryties_ipc::client::{ClientConfig, IpcClient};
use furryties_ipc::codec::{decode_payload, encode_frame};
use furryties_ipc::protocol::{CompositorAction, Envelope, Event, Request, Response, WireFormat};
use furryties_ipc::router::IpcRouter;
use furryties_ipc::server::IpcServer;
use furryties_ipc::subscription::{EventTopic, SubscriptionFilter};
use furryties_ipc::theme_types::ThemePreset;
use furryties_ipc::types::{NotificationPayload, PerformanceProfile};
use std::sync::Arc;
use std::time::Duration;

#[test]
fn subscription_filter_matches_selected_topics() {
    let mut filter = SubscriptionFilter::only([EventTopic::Theme, EventTopic::Profile]);
    assert!(filter.matches(&Event::ProfileChanged(PerformanceProfile::Gaming)));
    assert!(!filter.matches(&Event::BrightnessChanged(0.5)));
    filter.add_topic(EventTopic::Brightness);
    assert!(filter.matches(&Event::BrightnessChanged(0.5)));
    filter.record_delivered();
    filter.record_dropped(2);
    assert_eq!(filter.stats(), (1, 2));
}

#[test]
fn all_wire_formats_roundtrip_complex_requests() {
    let reqs = vec![
        Request::Ping,
        Request::GetStatus,
        Request::SetProfile(PerformanceProfile::DevAi),
        Request::CompositorCommand(CompositorAction::SwitchWorkspace { id: 4 }),
        Request::PushNotification(NotificationPayload::new("test", "Hello", "World")),
    ];

    for (idx, req) in reqs.into_iter().enumerate() {
        let env = Envelope::request(idx as u64 + 1, req);
        for fmt in [WireFormat::Json, WireFormat::Bincode] {
            let bytes = encode_frame(&env, fmt).unwrap();
            let decoded = decode_payload(&bytes[4..]).unwrap();
            assert_eq!(decoded, env);
        }
    }
    assert!(ThemePreset::builtin_presets().len() >= 5);
}

#[tokio::test]
async fn router_tracks_requests_and_errors_over_unix_socket() {
    let sock = std::env::temp_dir().join(format!("furryties-ipc-it-{}.sock", uuid::Uuid::new_v4()));
    let server = Arc::new(IpcServer::new(&sock, WireFormat::Bincode));
    let raw_handler = Arc::new(|req: Request| async move {
        match req {
            Request::Ping => Response::Pong { uptime_secs: 42 },
            _ => Response::Error("not allowed".into()),
        }
    });
    let router = Arc::new(IpcRouter::new(raw_handler));
    let metrics = router.metrics();

    let server_bg = Arc::clone(&server);
    let router_bg = Arc::clone(&router);
    let task = tokio::spawn(async move {
        server_bg.run(router_bg).await.unwrap();
    });

    tokio::time::sleep(Duration::from_millis(60)).await;
    let mut cfg = ClientConfig::new(&sock);
    cfg.format = WireFormat::Bincode;
    let client = IpcClient::connect(cfg);
    tokio::time::sleep(Duration::from_millis(60)).await;

    let ok = client.request(Request::Ping).await.unwrap();
    assert_eq!(ok, Response::Pong { uptime_secs: 42 });
    assert!(client.request(Request::ScanWifi).await.is_err());

    let (total, errs) = metrics.snapshot();
    assert_eq!(total, 2);
    assert_eq!(errs, 1);

    server.shutdown();
    let _ = task.await;
}
