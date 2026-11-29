//! High-concurrency multi-client RPC stress tests, partial-frame fuzzing,
//! CRC32 corruption checks, compression & JSON/Bincode wire parity,
//! topic-filter isolation, rate limiting, and reconnect auto-resubscription.

use bytes::BytesMut;
use furryties_ipc::app_types::{
    AiModelInfo, AiPromptRequest, AiStreamChunkPayload, BatteryMetrics, CodeDiagnosticSummary,
    CodeOpenRequest, DiagnosticLevel, DiskReport, GlassParamsUpdate, KeymapSpec, PackageActionKind,
    PackageQuery, PackageRecord, PackageSource, PackageTransactionSummary, SettingsPatch,
    SettingsSnapshot, ThermalReport,
};
use furryties_ipc::client::{ClientConfig, IpcClient};
use furryties_ipc::codec::{
    compress_lz_rle, crc32_ieee, decompress_lz_rle, FrameDecoder, FrameEncoder, FrameOptions,
};
use furryties_ipc::metrics_types::{DiskDeviceMetrics, ThermalZone};
use furryties_ipc::protocol::{
    CompositorAction, Direction, Envelope, Event, Request, Response, WireFormat,
};
use furryties_ipc::rate_limit::RateLimitConfig;
use furryties_ipc::reconnect::ConnectionLifecycle;
use furryties_ipc::router::{IpcRouter, ReadOnlyGuard};
use furryties_ipc::server::{IpcServer, ServerConfig};
use furryties_ipc::subscription::{CoalescingEventQueue, EventTopic};
use furryties_ipc::types::{
    AudioTarget, HardwareMetrics, LiquidGlassUniforms, NotificationPayload, PerformanceProfile,
};
use furryties_ipc::IpcError;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

fn temp_sock(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("furryties-ipc-{tag}-{}.sock", Uuid::new_v4()))
}

#[test]
fn wire_parity_json_and_bincode_across_all_extended_rpcs() {
    let session_id = Uuid::new_v4();
    let sample_requests = vec![
        Request::Ping,
        Request::Heartbeat {
            client_timestamp_ms: 1_700_000_000,
        },
        Request::Subscribe,
        Request::SubscribeTopics(vec![EventTopic::Metrics, EventTopic::AiStream, EventTopic::Code]),
        Request::UnsubscribeTopics(vec![EventTopic::Metrics]),
        Request::GetThermalZones,
        Request::GetDiskMetrics,
        Request::GetBatteryMetrics,
        Request::SetKeymap(KeymapSpec::default()),
        Request::SetGlassParams(GlassParamsUpdate {
            blur_radius: Some(22.0),
            refraction_ior: Some(1.52),
            chromatic_offset: Some(0.003),
            tint_alpha: Some(0.68),
            corner_radius: Some(14.0),
            rim_intensity: Some(0.24),
            noise_grain: Some(0.02),
        }),
        Request::QueryPackages(PackageQuery {
            pattern: "mesa".into(),
            installed_only: false,
            updates_only: true,
            orphans_only: false,
            include_aur: true,
            limit: 50,
        }),
        Request::PlanPackageTransaction {
            packages: vec!["linux-zen".into(), "nvidia-dkms".into()],
            remove: false,
            create_snapshot: true,
        },
        Request::GetSettings,
        Request::ApplySettings(
            SettingsPatch::new("appearance", true)
                .with_value("blur_radius", 20.0f64)
                .with_value("dark_mode", true),
        ),
        Request::AiPrompt(AiPromptRequest::simple("qwen2.5-coder:14b", "Check GPU thermals")),
        Request::AiCancel { session_id },
        Request::AiListModels,
        Request::CodeOpenFile(CodeOpenRequest {
            path: PathBuf::from("/tmp/main.rs"),
            line: Some(42),
            column: Some(8),
            focus_window: true,
        }),
        Request::PublishCodeDiagnostics(CodeDiagnosticSummary {
            workspace_root: PathBuf::from("/tmp/proj"),
            file_path: PathBuf::from("/tmp/proj/src/lib.rs"),
            errors: 1,
            warnings: 3,
            top_message: Some("mismatched types".into()),
            top_level: Some(DiagnosticLevel::Error),
        }),
        Request::CompositorCommand(CompositorAction::FocusDirection(Direction::Right)),
        Request::SetVolume {
            target: AudioTarget::DefaultSink,
            level: 0.72,
            muted: false,
        },
    ];

    for fmt in [WireFormat::Json, WireFormat::Bincode] {
        let mut enc = FrameEncoder::new(FrameOptions::hardened(fmt));
        let mut dec = FrameDecoder::new();
        for (i, req) in sample_requests.iter().enumerate() {
            let env = Envelope::request(i as u64 + 1, req.clone());
            let bytes = enc.encode(&env).unwrap();
            dec.push_bytes(&bytes);
            let out = dec.try_decode().unwrap().unwrap();
            assert_eq!(out, env, "mismatch in format {fmt:?} for request #{i}");
        }
    }
}

#[test]
fn partial_frame_fuzzing_arbitrary_chunk_sizes() {
    let envelopes: Vec<Envelope> = (0..32)
        .map(|i| {
            if i % 3 == 0 {
                Envelope::event(Event::AiStreamChunk(AiStreamChunkPayload {
                    session_id: Uuid::new_v4(),
                    sequence: i,
                    model: "llama3.2".into(),
                    delta: "Liquid Glass refraction shader pass ".repeat((i % 7 + 1) as usize),
                    done: i == 30,
                    tokens_per_sec: Some(64.5),
                    tool_call: None,
                    error: None,
                }))
            } else if i % 3 == 1 {
                Envelope::response(
                    i + 1,
                    Response::ThermalZones(ThermalReport {
                        timestamp: chrono::Utc::now(),
                        zones: vec![ThermalZone {
                            name: "thermal_zone0".into(),
                            zone_type: "x86_pkg_temp".into(),
                            temp_celsius: 54.5,
                        }],
                        fans: vec![],
                        highest_temp_c: 54.5,
                        throttling_detected: false,
                    }),
                )
            } else {
                Envelope::response(
                    i + 1,
                    Response::Packages(vec![PackageRecord {
                        name: format!("furryties-pkg-{i}"),
                        version: "0.1.0-1".into(),
                        available_version: Some("0.2.0-1".into()),
                        description: "Native FurrytiesOS package".into(),
                        source: PackageSource::FurrytiesRepo,
                        installed: true,
                        installed_size_bytes: 1_048_576,
                        depends: vec!["glibc".into(), "wayland".into()],
                        groups: vec!["furryties-base".into()],
                    }]),
                )
            }
        })
        .collect();

    let mut enc = FrameEncoder::new(FrameOptions::hardened(WireFormat::Bincode));
    let mut wire = BytesMut::new();
    for env in &envelopes {
        enc.encode_into(env, &mut wire).unwrap();
    }

    // Feed wire in prime-sized and irregular chunk patterns.
    for chunk_pattern in [vec![1usize], vec![3, 7, 2, 13, 5], vec![19, 1, 64, 2]] {
        let mut dec = FrameDecoder::new();
        let mut cursor = 0usize;
        let mut pat_idx = 0usize;
        let mut decoded = Vec::new();
        while cursor < wire.len() {
            let step = chunk_pattern[pat_idx % chunk_pattern.len()].min(wire.len() - cursor);
            dec.push_bytes(&wire[cursor..cursor + step]);
            cursor += step;
            pat_idx += 1;
            decoded.extend(dec.decode_all().unwrap());
        }
        assert_eq!(decoded, envelopes);
        assert_eq!(dec.buffered_len(), 0);
    }
}

#[test]
fn compression_and_crc_reject_corrupted_payloads() {
    let raw = "furryties-os-liquid-glass-uniforms-".repeat(200).into_bytes();
    let compressed = compress_lz_rle(&raw).unwrap();
    assert!(compressed.len() < raw.len() / 4);
    assert_eq!(decompress_lz_rle(&compressed).unwrap(), raw);

    // Truncated compressed stream fails cleanly without panicking.
    let truncated = &compressed[..compressed.len() / 2];
    assert!(matches!(
        decompress_lz_rle(truncated),
        Err(IpcError::CompressionError(_))
    ));

    // CRC check detects single-byte corruption.
    let c1 = crc32_ieee(&raw);
    let mut mutated = raw.clone();
    mutated[512] ^= 0x80;
    let c2 = crc32_ieee(&mutated);
    assert_ne!(c1, c2);
}

#[tokio::test]
async fn high_concurrency_multi_client_pipelining_stress() {
    let sock = temp_sock("stress");
    let mut cfg = ServerConfig::new(&sock, WireFormat::Bincode);
    cfg.rate_limit = RateLimitConfig {
        burst_capacity: 5_000.0,
        refill_per_sec: 5_000.0,
        ..RateLimitConfig::default()
    };
    let server = Arc::new(IpcServer::with_config(cfg));
    let server_bg = Arc::clone(&server);

    let router = Arc::new(IpcRouter::new(Arc::new(|req: Request| async move {
        match req {
            Request::Ping => Response::Pong { uptime_secs: 99 },
            Request::GetDiskMetrics => Response::DiskMetrics(DiskReport {
                timestamp: chrono::Utc::now(),
                devices: vec![DiskDeviceMetrics {
                    device: "nvme0n1".into(),
                    read_kib_s: 512.0,
                    write_kib_s: 128.0,
                    in_flight_ios: 2,
                }],
                total_read_kib_s: 512.0,
                total_write_kib_s: 128.0,
            }),
            Request::GetBatteryMetrics => Response::BatteryMetrics(BatteryMetrics {
                present: true,
                device_name: "BAT0".into(),
                status: "Charging".into(),
                capacity_percent: 88.0,
                ..BatteryMetrics::default()
            }),
            Request::AiListModels => Response::AiModels(vec![AiModelInfo {
                name: "llama3.2:latest".into(),
                size_bytes: 2_000_000_000,
                parameter_size: "3B".into(),
                quantization: "Q4_K_M".into(),
                family: "llama".into(),
            }]),
            Request::GetSettings => Response::Settings(Box::new(SettingsSnapshot::default())),
            _ => Response::Ok,
        }
    })));
    let metrics = router.metrics();

    let server_task = tokio::spawn(async move {
        server_bg.run(router).await.unwrap();
    });

    tokio::time::sleep(Duration::from_millis(80)).await;

    // Spawn 8 concurrent clients, each pipelining 25 concurrent RPCs (200 total RPCs).
    let mut client_handles = Vec::new();
    for _ in 0..8 {
        let sock_clone = sock.clone();
        client_handles.push(tokio::spawn(async move {
            let client = IpcClient::connect(ClientConfig::new(&sock_clone).with_format(WireFormat::Bincode));
            client.wait_connected(Duration::from_secs(3)).await.unwrap();

            let mut futs = Vec::new();
            for j in 0..25 {
                let c = client.clone();
                futs.push(tokio::spawn(async move {
                    let req = match j % 5 {
                        0 => Request::Ping,
                        1 => Request::GetDiskMetrics,
                        2 => Request::GetBatteryMetrics,
                        3 => Request::AiListModels,
                        _ => Request::GetSettings,
                    };
                    c.request(req).await.unwrap()
                }));
            }
            for f in futs {
                let resp = f.await.unwrap();
                assert!(!resp.is_error());
            }
            let report = client.health_report().await;
            assert!(report.frames_sent >= 25);
            client.shutdown().await;
        }));
    }

    for h in client_handles {
        h.await.unwrap();
    }

    let (total_reqs, errs) = metrics.snapshot();
    assert_eq!(total_reqs, 200);
    assert_eq!(errs, 0);

    server.shutdown();
    let _ = server_task.await;
}

#[tokio::test]
async fn topic_filter_isolation_and_rate_limiting() {
    let sock = temp_sock("topics");
    let mut cfg = ServerConfig::new(&sock, WireFormat::Json);
    cfg.rate_limit = RateLimitConfig {
        burst_capacity: 3.0,
        refill_per_sec: 0.5,
        bypass_control_frames: true,
        ..RateLimitConfig::default()
    };
    let server = Arc::new(IpcServer::with_config(cfg));
    let server_bg = Arc::clone(&server);

    let guard = Arc::new(ReadOnlyGuard::new(false));
    let router = Arc::new(
        IpcRouter::new(Arc::new(|req: Request| async move {
            match req {
                Request::Ping => Response::Pong { uptime_secs: 1 },
                Request::GetStatus => Response::Ok,
                _ => Response::Ok,
            }
        }))
        .with_middleware(guard),
    );

    let server_task = tokio::spawn(async move {
        server_bg.run(router).await.unwrap();
    });
    tokio::time::sleep(Duration::from_millis(80)).await;

    // Client subscribes ONLY to `EventTopic::Packages`.
    let client = IpcClient::connect(
        ClientConfig::new(&sock).with_topics(vec![EventTopic::Packages]),
    );
    client.wait_connected(Duration::from_secs(2)).await.unwrap();
    let mut ev_rx = client.subscribe_events();
    tokio::time::sleep(Duration::from_millis(40)).await;

    // Broadcast non-subscribed event followed by subscribed event.
    server.broadcast(Event::MetricsTick(HardwareMetrics::default()));
    server.broadcast(Event::GlassParamsUpdated(LiquidGlassUniforms::default()));
    let summary = PackageTransactionSummary {
        transaction_id: Uuid::new_v4(),
        action: PackageActionKind::Upgrade,
        packages: vec!["mesa".into()],
        snapshot_name: Some("furryties-pkg-2026".into()),
        download_bytes: 12_000_000,
        net_install_delta_bytes: 256_000,
        dry_run: false,
        succeeded: true,
        message: "upgraded".into(),
    };
    server.broadcast(Event::PackagesChanged(summary.clone()));

    let received = tokio::time::timeout(Duration::from_secs(2), ev_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(received, Event::PackagesChanged(summary));

    // Trigger rate limit on burst of GetStatus requests (burst=3).
    assert!(client.request(Request::GetStatus).await.is_ok());
    assert!(client.request(Request::GetStatus).await.is_ok());
    assert!(client.request(Request::GetStatus).await.is_ok());
    let throttled = client.request(Request::GetStatus).await;
    assert!(matches!(throttled, Err(IpcError::RemoteError(msg)) if msg.contains("rate limit")));
    // Control frames bypass throttling.
    assert!(client.request(Request::Ping).await.is_ok());
    assert!(server.stats().total_rate_limited >= 1);

    client.shutdown().await;
    server.shutdown();
    let _ = server_task.await;
}

#[tokio::test]
async fn client_auto_reconnects_and_resubscribes_after_server_restart() {
    let sock = temp_sock("reconnect");

    let start_server = |sock_path: PathBuf| {
        let server = Arc::new(IpcServer::new(sock_path, WireFormat::Json));
        let bg = Arc::clone(&server);
        let handle = tokio::spawn(async move {
            let h = Arc::new(|req: Request| async move {
                match req {
                    Request::Ping => Response::Pong { uptime_secs: 5 },
                    _ => Response::Ok,
                }
            });
            let _ = bg.run(h).await;
        });
        (server, handle)
    };

    let (s1, h1) = start_server(sock.clone());
    tokio::time::sleep(Duration::from_millis(80)).await;

    let mut cfg = ClientConfig::new(&sock).with_topics(vec![EventTopic::Profile]);
    cfg.initial_backoff = Duration::from_millis(40);
    cfg.max_backoff = Duration::from_millis(120);
    let client = IpcClient::connect(cfg);
    client.wait_connected(Duration::from_secs(2)).await.unwrap();
    let mut events = client.subscribe_events();
    assert_eq!(client.lifecycle(), ConnectionLifecycle::Connected);

    // Tear down first server instance.
    s1.shutdown();
    let _ = h1.await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    // Spin up second server instance on the same socket path.
    let (s2, h2) = start_server(sock.clone());
    tokio::time::sleep(Duration::from_millis(250)).await;
    client.wait_connected(Duration::from_secs(3)).await.unwrap();

    // Verify topic subscription was automatically restored on reconnect.
    s2.broadcast(Event::ProfileChanged(PerformanceProfile::Silent));
    let ev = tokio::time::timeout(Duration::from_secs(2), events.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ev, Event::ProfileChanged(PerformanceProfile::Silent));

    client.shutdown().await;
    s2.shutdown();
    let _ = h2.await;
}

#[test]
fn backpressure_coalescing_preserves_notifications_under_metric_flood() {
    let mut q = CoalescingEventQueue::new(6);
    for i in 0..100 {
        q.push(Event::MetricsTick(HardwareMetrics {
            uptime_secs: i,
            ..HardwareMetrics::default()
        }));
    }
    q.push(Event::NotificationAdded(NotificationPayload::new(
        "furryties-monitor",
        "GPU Thermal",
        "84C",
    )));
    assert_eq!(q.len(), 2);
    assert_eq!(q.coalesced(), 99);
    assert_eq!(q.dropped(), 0);
}
