//! Integration tests for `furryties-monitor`: multi-resolution ring buffers,
//! procfs/sysfs parsers, process tree & filters, signal guardrails, alert
//! hysteresis/sustain/cooldown, CSV/JSON/Markdown exports, and Liquid Glass UI.

use chrono::{Duration, Utc};
use furryties_ipc::app_types::{BatteryMetrics, ServiceState, ThermalReport};
use furryties_ipc::metrics_types::ThermalZone;
use furryties_ipc::types::{CpuCoreMetrics, CpuMetrics, GpuMetrics, HardwareMetrics, MemoryMetrics};
use furryties_monitor::alerts::{AlertEngine, AlertInput, AlertMetric, AlertRule, AlertSeverity, AlertState};
use furryties_monitor::export::{
    export_diagnostics_json, export_diagnostics_markdown, export_processes_csv,
    export_telemetry_csv, ExportFormat,
};
use furryties_monitor::history::{RingBuffer, TelemetryHistory, TimeResolution};
use furryties_monitor::processes::filter::{
    top_consumers_by_name, ProcessFilter, ProcessSortField, ProcessViewPreset,
};
use furryties_monitor::processes::scanner::{
    parse_cmdline_bytes, parse_etc_passwd, parse_primary_cgroup, parse_proc_io,
    parse_proc_pid_stat, parse_proc_status, parse_smaps_pss_kib, scan_processes,
};
use furryties_monitor::processes::signals::{
    send_signal_checked, ProcessSignal, SignalGuardrailError, SignalPolicy,
};
use furryties_monitor::processes::{ProcessEntry, ProcessSummary, ProcessTree};
use furryties_monitor::sensors::{
    is_partition_device, parse_diskstats, parse_loadavg, parse_meminfo, parse_net_dev,
    parse_proc_stat, parse_uptime_secs, LocalSensorCollector,
};
use furryties_monitor::ui::MonitorTab;
use furryties_monitor::MonitorApp;
use std::collections::BTreeSet;

fn sample_hw(cpu: f32, mem_used: u64, mem_total: u64, gpu_util: f32, gpu_temp: f32) -> HardwareMetrics {
    HardwareMetrics {
        timestamp: Utc::now(),
        cpu: CpuMetrics {
            total_usage_percent: cpu,
            avg_freq_mhz: 4200,
            governor: "performance".into(),
            cores: vec![
                CpuCoreMetrics { core_id: 0, usage_percent: cpu, freq_mhz: 4300 },
                CpuCoreMetrics { core_id: 1, usage_percent: (cpu * 0.8).min(100.0), freq_mhz: 4100 },
            ],
            load_avg_1m: 1.4,
            load_avg_5m: 1.1,
            load_avg_15m: 0.9,
        },
        memory: MemoryMetrics {
            total_kib: mem_total,
            available_kib: mem_total.saturating_sub(mem_used),
            used_kib: mem_used,
            swap_total_kib: 8 * 1024 * 1024,
            swap_used_kib: 512 * 1024,
            disk_read_kib_s: 12_288.0,
            disk_write_kib_s: 4_096.0,
        },
        gpu: GpuMetrics {
            name: "NVIDIA RTX 4090".into(),
            driver: "nvidia 565.57".into(),
            utilization_percent: gpu_util,
            vram_used_mib: 6144,
            vram_total_mib: 24576,
            core_clock_mhz: 2520,
            mem_clock_mhz: 10501,
            temperature_c: gpu_temp,
            power_draw_watts: 280.0,
            power_limit_watts: 450.0,
        },
        uptime_secs: 7200,
    }
}

fn mock_proc(pid: i32, ppid: i32, name: &str, user: &str, uid: u32, state: char, cpu: f32, rss: u64) -> ProcessEntry {
    ProcessEntry {
        pid,
        ppid,
        pgid: pid,
        sid: 1,
        uid,
        user: user.into(),
        name: name.into(),
        cmdline: format!("/usr/bin/{name} --flag"),
        exe_path: Some(format!("/usr/bin/{name}")),
        state,
        threads: 4,
        nice: 0,
        priority: 20,
        utime_ticks: 100,
        stime_ticks: 20,
        cpu_percent: cpu,
        rss_kib: rss,
        pss_kib: rss / 2,
        shared_kib: 2048,
        vmsize_kib: rss * 3,
        swap_kib: 0,
        read_bytes: 1024 * 1024,
        write_bytes: 512 * 1024,
        read_rate_kib_s: 120.0,
        write_rate_kib_s: 60.0,
        fd_count: 16,
        cgroup: "/user.slice/user-1000.slice".into(),
        is_kernel_thread: false,
    }
}

#[test]
fn multires_history_percentiles_ema_and_anomalies() {
    let mut rb = RingBuffer::new(100);
    for i in 1..=100 {
        rb.push(i as f32);
    }
    let stats = rb.stats();
    assert_eq!(stats.count, 100);
    assert!((stats.min - 1.0).abs() < 1e-4);
    assert!((stats.max - 100.0).abs() < 1e-4);
    assert!((stats.p50 - 50.5).abs() < 0.1);
    assert!((stats.p95 - 95.05).abs() < 0.2);
    assert!((stats.p99 - 99.01).abs() < 0.2);
    assert_eq!(rb.downsampled(10).len(), 10);

    let mut hist = TelemetryHistory::new();
    for i in 0..65 {
        let cpu = if i == 64 { 99.0 } else { 20.0 + (i % 3) as f32 };
        hist.record(&sample_hw(cpu, 8_000_000, 32_000_000, 45.0, 62.0));
    }
    assert_eq!(hist.cpu_pct.buffer(TimeResolution::OneSec).len(), 65);
    assert_eq!(hist.cpu_pct.buffer(TimeResolution::TenSec).len(), 6);
    assert_eq!(hist.cpu_pct.buffer(TimeResolution::SixtySec).len(), 1);
    assert_eq!(hist.per_core_cpu.len(), 2);
    assert!(!hist.is_gpu_fallback());
    let anomalies = hist.detect_anomalies(2.5);
    assert!(anomalies.iter().any(|a| a.contains("CPU usage spike")));
}

#[test]
fn procfs_sysfs_parsers_and_delta_rates() {
    let stat_t1 = "cpu  100 0 100 800 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0\ncpu1 50 0 50 400 0 0 0 0\n";
    let stat_t2 = "cpu  200 0 150 900 0 0 0 0\ncpu0 100 0 75 450 0 0 0 0\ncpu1 100 0 75 450 0 0 0 0\n";
    let (j1, cores1) = parse_proc_stat(stat_t1);
    let (j2, cores2) = parse_proc_stat(stat_t2);
    let usage = j2.usage_percent_since(j1);
    assert!((usage - 60.0).abs() < 0.5);
    assert_eq!(cores1.len(), 2);
    assert!((cores2[&0].usage_percent_since(cores1[&0]) - 60.0).abs() < 0.5);

    assert_eq!(parse_loadavg("1.25 0.90 0.75 2/400 1234"), (1.25, 0.90, 0.75));
    assert_eq!(parse_uptime_secs("4567.89 9000.12"), 4567);

    let mem = parse_meminfo(
        "MemTotal:       32768000 kB\nMemAvailable:   16384000 kB\nSwapTotal:      8192000 kB\nSwapFree:       4096000 kB\n",
    );
    assert!((mem.usage_percent() - 50.0).abs() < 0.01);
    assert_eq!(mem.swap_used_kib, 4_096_000);

    let d1 = parse_diskstats("259 0 nvme0n1 10 0 200 0 20 0 400 0 2 0 0\n259 1 nvme0n1p1 10 0 200 0 20 0 400 0 0 0 0\n");
    let d2 = parse_diskstats("259 0 nvme0n1 30 0 600 0 40 0 1200 0 4 0 0\n259 1 nvme0n1p1 30 0 600 0 40 0 1200 0 0 0 0\n");
    assert!(is_partition_device("nvme0n1p1"));
    assert!(!is_partition_device("nvme0n1"));
    assert!(is_partition_device("sda1"));
    assert!(!is_partition_device("sda"));

    let mut collector = LocalSensorCollector::new();
    let _ = collector.compute_disk_report(&d1, 1.0);
    let rep = collector.compute_disk_report(&d2, 1.0);
    assert_eq!(rep.devices.len(), 1);
    assert!((rep.total_read_kib_s - 200.0).abs() < 0.1);
    assert!((rep.total_write_kib_s - 400.0).abs() < 0.1);

    let n1 = parse_net_dev("Inter-|\n face |bytes\n  eth0: 10240 100 0 0 0 0 0 0 20480 200 1 2\n");
    let n2 = parse_net_dev("Inter-|\n face |bytes\n  eth0: 20480 150 0 0 0 0 0 0 61440 300 1 2\n");
    let _ = collector.compute_net_rates(&n1, 1.0);
    let rates = collector.compute_net_rates(&n2, 1.0);
    assert_eq!(rates.len(), 1);
    assert!((rates[0].rx_kib_s - 10.0).abs() < 0.1);
    assert!((rates[0].tx_kib_s - 40.0).abs() < 0.1);
    assert_eq!(rates[0].tx_errors, 1);
    assert_eq!(rates[0].tx_drops, 2);

    // Live /proc sanity check
    let live = scan_processes();
    assert!(!live.is_empty());
}

#[test]
fn proc_pid_parsers_tree_filters_and_signal_guardrails() {
    let stat = parse_proc_pid_stat(
        "4242 (Web Content (1)) R 100 100 100 0 -1 4194304 0 0 0 0 500 120 0 0 20 -5 12 0 0",
    )
    .expect("stat parses with nested parens");
    assert_eq!(stat.pid, 4242);
    assert_eq!(stat.name, "Web Content (1)");
    assert_eq!(stat.state, 'R');
    assert_eq!(stat.ppid, 100);
    assert_eq!(stat.nice, -5);
    assert_eq!(stat.threads, 12);

    let status = parse_proc_status(
        "Uid:\t1000\t1000\t1000\t1000\nVmSize:\t100000 kB\nVmRSS:\t20000 kB\nVmSwap:\t1024 kB\nThreads:\t8\n",
    );
    assert_eq!(status.uid, 1000);
    assert_eq!(status.vm_rss_kib, 20000);
    assert_eq!(status.threads, 8);
    assert_eq!(parse_cmdline_bytes(b"/usr/bin/furryties-term\0--profile\0dev\0"), "/usr/bin/furryties-term --profile dev");
    assert_eq!(parse_smaps_pss_kib("Rss: 2000 kB\nPss: 1234 kB\n"), Some(1234));
    assert_eq!(parse_proc_io("rchar: 10\nread_bytes: 4096\nwrite_bytes: 8192\n").write_bytes, 8192);
    assert_eq!(parse_primary_cgroup("0::/user.slice/furryties.scope\n"), "/user.slice/furryties.scope");
    let passwd = parse_etc_passwd("root:x:0:0:root:/root:/bin/bash\nalice:x:1000:1000::/home/alice:/bin/zsh\n");
    assert_eq!(passwd.get(&1000).map(String::as_str), Some("alice"));

    let procs = vec![
        mock_proc(1, 0, "systemd", "root", 0, 'S', 0.5, 10_000),
        mock_proc(100, 1, "furryties-shell", "alice", 1000, 'S', 4.5, 180_000),
        mock_proc(200, 100, "furryties-term", "alice", 1000, 'R', 12.0, 220_000),
        mock_proc(201, 100, "furryties-term", "alice", 1000, 'Z', 0.0, 4_000),
    ];

    let tree = ProcessTree::build(&procs);
    assert_eq!(tree.total_nodes(), 4);
    let shell_node = tree.find_node(100).unwrap();
    assert_eq!(shell_node.subtree_count, 3);
    assert_eq!(shell_node.subtree_rss_kib, 404_000);
    let ancestry = tree.ancestry_names(200);
    assert_eq!(ancestry.len(), 3);
    assert_eq!(ancestry[0].1, "systemd");
    assert_eq!(ancestry[2].1, "furryties-term");

    let mut collapsed = BTreeSet::new();
    collapsed.insert(100);
    let flat_collapsed = tree.flatten(&collapsed);
    assert_eq!(flat_collapsed.len(), 2);

    let mut filter = ProcessFilter::default();
    filter.preset = ProcessViewPreset::UserOnly;
    filter.select_sort(ProcessSortField::Rss);
    let filtered = filter.apply(&procs);
    assert_eq!(filtered.len(), 3);
    assert_eq!(filtered[0].pid, 200);

    let groups = top_consumers_by_name(&procs, 2);
    assert_eq!(groups[0].name, "furryties-term");
    assert_eq!(groups[0].process_count, 2);
    assert_eq!(ProcessSummary::from_entries(&procs).zombies, 1);

    // Signal policy guardrails
    let policy = SignalPolicy::default();
    assert_eq!(
        send_signal_checked(1, Some("systemd"), ProcessSignal::SigTerm, true, &policy).unwrap_err(),
        SignalGuardrailError::ProtectedInitPid
    );
    assert_eq!(
        send_signal_checked(policy.self_pid, Some("furryties-monitor"), ProcessSignal::SigKill, true, &policy).unwrap_err(),
        SignalGuardrailError::ProtectedSelfPid(policy.self_pid)
    );
    assert!(matches!(
        policy.validate(555, Some("furrytiesd"), ProcessSignal::SigTerm, false),
        Err(SignalGuardrailError::ConfirmationRequired { .. })
    ));
    assert!(policy.validate(555, Some("furrytiesd"), ProcessSignal::SigTerm, true).is_ok());
}

#[test]
fn alert_hysteresis_sustain_cooldown_exports_and_ui_tabs() {
    let mut engine = AlertEngine::new(vec![AlertRule {
        id: "gpu-hot".into(),
        metric: AlertMetric::GpuTemperatureC,
        severity: AlertSeverity::Critical,
        threshold: 85.0,
        hysteresis: 5.0,
        sustain_ticks: 2,
        cooldown_secs: 60,
        enabled: true,
        muted: false,
    }]);

    let t0 = Utc::now();
    let hot = sample_hw(50.0, 8_000_000, 32_000_000, 95.0, 88.0);
    let warm = sample_hw(50.0, 8_000_000, 32_000_000, 70.0, 82.0); // still within hysteresis (80..85)
    let cool = sample_hw(50.0, 8_000_000, 32_000_000, 20.0, 78.0); // recovered (<= 80)

    // Tick 1: sustain=2 not met yet
    assert!(engine.evaluate(&AlertInput { hardware: Some(&hot), ..Default::default() }, t0).is_empty());
    // Tick 2: fires!
    let fired = engine.evaluate(&AlertInput { hardware: Some(&hot), ..Default::default() }, t0 + Duration::seconds(1));
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].state, AlertState::Firing);
    assert!(engine.acknowledge(fired[0].id));
    assert_eq!(engine.active_alerts()[0].state, AlertState::Acknowledged);

    // Warm stays active due to hysteresis
    let _ = engine.evaluate(&AlertInput { hardware: Some(&warm), ..Default::default() }, t0 + Duration::seconds(2));
    assert_eq!(engine.active_alerts().len(), 1);

    // Cool resolves
    let _ = engine.evaluate(&AlertInput { hardware: Some(&cool), ..Default::default() }, t0 + Duration::seconds(3));
    assert!(engine.active_alerts().is_empty());

    // Cooldown prevents immediate refiring inside 60s
    let _ = engine.evaluate(&AlertInput { hardware: Some(&hot), ..Default::default() }, t0 + Duration::seconds(4));
    let refired_early = engine.evaluate(&AlertInput { hardware: Some(&hot), ..Default::default() }, t0 + Duration::seconds(5));
    assert!(refired_early.is_empty());

    // After cooldown expires, refires cleanly
    let refired_late = engine.evaluate(&AlertInput { hardware: Some(&hot), ..Default::default() }, t0 + Duration::seconds(70));
    assert_eq!(refired_late.len(), 1);

    // Full MonitorApp exports & all UI tabs + explicit ServiceState rendering
    let mut app = MonitorApp::new();
    app.history.record(&hot);
    app.history.record_thermal(ThermalReport {
        timestamp: t0,
        zones: vec![ThermalZone { name: "thermal_zone0".into(), zone_type: "x86_pkg_temp".into(), temp_celsius: 71.5 }],
        fans: vec![],
        highest_temp_c: 71.5,
        throttling_detected: false,
    });
    app.history.record_battery(BatteryMetrics {
        present: true,
        device_name: "BAT0".into(),
        status: "Discharging".into(),
        capacity_percent: 64.0,
        power_watts: 18.5,
        voltage_volts: 15.2,
        ..Default::default()
    });
    app.processes = vec![mock_proc(200, 1, "furryties-code", "alice", 1000, 'R', 15.0, 250_000)];
    app.process_tree = ProcessTree::build(&app.processes);
    app.ui_state.selected_pid = Some(200);

    let csv = export_telemetry_csv(&app.history);
    assert!(csv.contains("gpu_temp_c") && csv.contains("88.00"));
    let pcsv = export_processes_csv(&app.processes);
    assert!(pcsv.contains("furryties-code"));
    let json = export_diagnostics_json(&app.history, &app.processes, &engine.active_alerts(), TimeResolution::OneSec, true).unwrap();
    assert!(json.contains("\"gpu_temp_stats\""));
    let md = export_diagnostics_markdown(&app.history, &app.processes, &engine.active_alerts(), TimeResolution::OneSec);
    assert!(md.contains("# FurrytiesOS System Monitor Diagnostics Report"));
    assert_eq!("markdown".parse::<ExportFormat>().unwrap(), ExportFormat::Markdown);

    for state in [
        ServiceState::Loading,
        ServiceState::Empty,
        ServiceState::Error("daemon disconnected".into()),
        ServiceState::HardwareFallback { data: (), reason: "drm fallback".into() },
        ServiceState::Ready(()),
    ] {
        app.ui_state.telemetry_state = state;
        for &tab in MonitorTab::all() {
            app.select_tab(tab);
            let batch = app.render_frame(1280.0, 800.0);
            assert!(!batch.commands.is_empty(), "tab {tab:?} emitted zero commands");
        }
    }
}
