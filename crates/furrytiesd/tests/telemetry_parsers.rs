//! Comprehensive fixture-based parser and state-machine integration tests for
//! `furrytiesd` covering `/proc`, `/sys`, `nvidia-smi`, DRM sysfs, `hwmon`, battery,
//! `nmcli`, `bluetoothctl`, `upower`, `playerctl`, `wpctl`, `ConfigWatcher`,
//! atomic profile rollback, and daemon IPC dispatch.

use furryties_ipc::app_types::{GlassParamsUpdate, KeymapSpec, SettingsPatch};
use furryties_ipc::protocol::{Event, Request, Response};
use furryties_ipc::types::PerformanceProfile;
use furrytiesd::audio::mixer::{db_to_linear, linear_to_db, AudioMixer};
use furrytiesd::audio::pipewire::{parse_wpctl_status, parse_wpctl_volume};
use furrytiesd::config::{ConfigWatcher, DaemonConfig};
use furrytiesd::daemon::handle_request;
use furrytiesd::dbus::bluez::{
    apply_bluetoothctl_info, is_valid_mac_address, parse_bluetoothctl_devices, BluezDeviceCache,
    PairingPhase,
};
use furrytiesd::dbus::mpris::{parse_playerctl_tsv, PlaybackStatus};
use furrytiesd::dbus::network_manager::{
    parse_active_wifi_device, parse_nmcli_wifi, WifiConnectionProfile, WifiSecurity,
};
use furrytiesd::dbus::upower::parse_upower_dump;
use furrytiesd::profiles::{ProfileExecutor, ProfileManager};
use furrytiesd::state::SharedDaemonState;
use furrytiesd::telemetry::battery::{estimate_battery_times, read_battery_metrics_from};
use furrytiesd::telemetry::cpu::{parse_loadavg_str, CpuSampler, RollingSmoother};
use furrytiesd::telemetry::disk::DiskSampler;
use furrytiesd::telemetry::gpu::{
    parse_nvidia_csv, parse_nvidia_csv_multi, parse_nvidia_fan_csv, sample_drm_sysfs_from,
};
use furrytiesd::telemetry::memory::{parse_detailed_meminfo, parse_psi_file, PressureStallReport};
use furrytiesd::telemetry::network::NetworkSampler;
use furrytiesd::telemetry::thermals::{
    build_thermal_report, read_hwmon_sensors_from, read_thermal_zones_from,
};
use std::collections::HashSet;
use std::fs;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, Mutex};

#[test]
fn proc_stat_multi_core_and_smoothing_fixture() {
    let mut sampler = CpuSampler::new();
    let tick1 = "\
cpu  1000 50 500 8000 200 10 40 200
cpu0 500 25 250 4000 100 5 20 100
cpu1 500 25 250 4000 100 5 20 100
intr 10000 1 2 3
ctxt 50000
procs_running 2
procs_blocked 0
";
    let tick2 = "\
cpu  1600 50 700 8200 250 30 70 200
cpu0 900 25 350 4050 125 15 35 100
cpu1 700 25 350 4150 125 15 35 100
intr 11250 1 2 3
ctxt 54200
procs_running 4
procs_blocked 1
";
    let _ = sampler.parse_proc_stat_extended(tick1);
    let snap = sampler.parse_proc_stat_extended(tick2);
    assert_eq!(snap.metrics.cores.len(), 2);
    assert!(snap.breakdown.total_busy_pct > 75.0 && snap.breakdown.total_busy_pct < 85.0);
    assert!(snap.metrics.cores[0].usage_percent > snap.metrics.cores[1].usage_percent);
    assert_eq!(snap.context_switches_delta, 4200);
    assert_eq!(snap.interrupts_delta, 1250);
    assert_eq!(snap.procs_running, 4);
    assert_eq!(snap.procs_blocked, 1);

    let (l1, l5, l15) = parse_loadavg_str("1.42 0.98 0.64 3/842 12345").unwrap();
    assert!((l1 - 1.42).abs() < 0.01);
    assert!((l5 - 0.98).abs() < 0.01);
    assert!((l15 - 0.64).abs() < 0.01);

    let mut smoother = RollingSmoother::new(0.5, 4);
    smoother.push(10.0);
    let (ema, sma) = smoother.push(30.0);
    assert!((ema - 20.0).abs() < 0.01);
    assert!((sma - 20.0).abs() < 0.01);
}

#[test]
fn meminfo_and_psi_pressure_detection_fixtures() {
    let mem = "\
MemTotal:       65536000 kB
MemFree:         2048000 kB
MemAvailable:   32768000 kB
Buffers:         1024000 kB
Cached:         20480000 kB
SReclaimable:    2048000 kB
Dirty:             12800 kB
Writeback:           512 kB
SwapTotal:       8192000 kB
SwapFree:        6144000 kB
Shmem:            512000 kB
Mapped:          1024000 kB
";
    let info = parse_detailed_meminfo(mem);
    assert_eq!(info.total_kib, 65_536_000);
    assert_eq!(info.used_kib(), 32_768_000);
    assert_eq!(info.page_cache_kib(), 23_552_000);
    assert_eq!(info.swap_used_kib(), 2_048_000);

    // Fallback when MemAvailable is absent.
    let old_kernel = "MemTotal: 8000000 kB\nMemFree: 2000000 kB\nBuffers: 500000 kB\nCached: 1500000 kB\n";
    assert_eq!(parse_detailed_meminfo(old_kernel).available_kib, 4_000_000);

    let high_mem_psi = "some avg10=32.40 avg60=18.20 avg300=5.10 total=9000000\nfull avg10=12.00 avg60=6.00 avg300=1.20 total=2500000\n";
    let report = PressureStallReport {
        cpu: parse_psi_file("some avg10=1.0 avg60=0.5 avg300=0.1 total=100\n"),
        memory: parse_psi_file(high_mem_psi),
        io: parse_psi_file("some avg10=45.0 avg60=10.0 avg300=2.0 total=5000\nfull avg10=2.0 avg60=1.0 avg300=0.2 total=400\n"),
    };
    assert!(report.is_under_memory_pressure());
    assert!(report.is_under_io_pressure());
}

#[test]
fn diskstats_and_net_dev_fixtures() {
    let mut disk = DiskSampler::new();
    let t0 = Instant::now();
    let d1 = "\
 259       0 nvme0n1 1000 0 20000 500 500 0 10000 250 1 400 600
 259       1 nvme0n1p1 100 0 2000 50 50 0 1000 25 0 40 60
   8       0 sda 200 0 4000 100 100 0 2000 50 0 100 150
   7       0 loop0 10 0 100 5 0 0 0 0 0 0 0
";
    let d2 = "\
 259       0 nvme0n1 1500 0 36000 1000 750 0 18000 500 3 900 2600
 259       1 nvme0n1p1 150 0 3000 75 75 0 1500 40 0 60 90
   8       0 sda 250 0 6000 150 150 0 4000 100 0 150 350
   7       0 loop0 20 0 200 10 0 0 0 0 0 0 0
";
    let _ = disk.parse_diskstats_at(d1, t0);
    let out = disk.parse_diskstats_at(d2, t0 + Duration::from_secs(2));
    // Partitions (nvme0n1p1) and loop0 are excluded.
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].base.device, "nvme0n1");
    assert!((out[0].base.read_kib_s - 4000.0).abs() < 1.0);
    assert!((out[0].read_iops - 250.0).abs() < 1.0);
    assert_eq!(out[1].base.device, "sda");

    let mut net = NetworkSampler::new();
    let n1 = "Inter-|\n face |\n    lo: 99999 100 0 0 0 0 0 0 99999 100 0 0 0 0 0 0\n wlan0: 100000 1000 0 1 0 0 0 0 50000 500 0 0 0 0 0 0\n";
    let n2 = "Inter-|\n face |\n    lo: 99999 100 0 0 0 0 0 0 99999 100 0 0 0 0 0 0\n wlan0: 200000 1500 2 4 0 0 0 0 90000 700 1 0 0 0 0 0\n";
    let _ = net.parse_net_dev_at(n1, t0);
    let rates = net.parse_net_dev_at(n2, t0 + Duration::from_secs(1));
    assert_eq!(rates.len(), 1);
    assert_eq!(rates[0].interface, "wlan0");
    assert_eq!(rates[0].rx_bytes_s, 100_000);
    assert_eq!(rates[0].tx_bytes_s, 40_000);
    assert_eq!(rates[0].rx_errors_delta, 2);
    assert_eq!(rates[0].rx_drops_delta, 3);
}

#[test]
fn nvidia_drm_hwmon_thermal_and_battery_sysfs_fixtures() {
    let multi = "\
NVIDIA GeForce RTX 4090, 565.77, 67, 12288, 24564, 2610, 10501, 64, 312.5, 450.0
NVIDIA GeForce RTX 4060, 565.77, 12, 1024, 8188, 1830, 8501, 41, [N/A], 115.0
";
    let gpus = parse_nvidia_csv_multi(multi);
    assert_eq!(gpus.len(), 2);
    assert_eq!(gpus[0].core_clock_mhz, 2610);
    assert_eq!(gpus[1].power_draw_watts, 0.0);
    assert!(parse_nvidia_csv("malformed,row").is_none());

    let fans = parse_nvidia_fan_csv("RTX 4090, 55\nRTX 4060, N/A\n");
    assert_eq!(fans.len(), 1);
    assert_eq!(fans[0].pwm_percent, Some(55.0));

    // Create synthetic sysfs tree in temp dir to test DRM, thermal_zone, hwmon, and power_supply.
    let root = std::env::temp_dir().join(format!("furrytiesd-sysfs-{}", uuid::Uuid::new_v4()));
    let card_dev = root.join("drm/card0/device");
    fs::create_dir_all(card_dev.join("hwmon/hwmon0")).unwrap();
    fs::write(card_dev.join("gpu_busy_percent"), "38\n").unwrap();
    fs::write(card_dev.join("mem_info_vram_used"), format!("{}\n", 2048u64 * 1024 * 1024)).unwrap();
    fs::write(card_dev.join("mem_info_vram_total"), format!("{}\n", 16384u64 * 1024 * 1024)).unwrap();
    fs::write(card_dev.join("hwmon/hwmon0/temp1_input"), "59000\n").unwrap();
    fs::write(card_dev.join("hwmon/hwmon0/power1_average"), "85000000\n").unwrap();

    let drm = sample_drm_sysfs_from(&root.join("drm")).unwrap();
    assert_eq!(drm.vram_used_mib, 2048);
    assert_eq!(drm.vram_total_mib, 16384);
    assert!((drm.temperature_c - 59.0).abs() < 0.1);
    assert!((drm.power_draw_watts - 85.0).abs() < 0.1);

    // Thermal zones & hwmon
    let tz0 = root.join("thermal/thermal_zone0");
    fs::create_dir_all(&tz0).unwrap();
    fs::write(tz0.join("type"), "x86_pkg_temp\n").unwrap();
    fs::write(tz0.join("temp"), "71500\n").unwrap();
    let zones = read_thermal_zones_from(&root.join("thermal"));
    assert_eq!(zones.len(), 1);
    assert!((zones[0].temp_celsius - 71.5).abs() < 0.1);

    let hw0 = root.join("hwmon/hwmon0");
    fs::create_dir_all(&hw0).unwrap();
    fs::write(hw0.join("name"), "k10temp\n").unwrap();
    fs::write(hw0.join("temp1_input"), "68000\n").unwrap();
    fs::write(hw0.join("temp1_label"), "Tctl\n").unwrap();
    fs::write(hw0.join("fan1_input"), "1650\n").unwrap();
    fs::write(hw0.join("fan1_label"), "CPU Fan\n").unwrap();
    fs::write(hw0.join("pwm1"), "128\n").unwrap();
    let (h_temps, h_fans) = read_hwmon_sensors_from(&root.join("hwmon"));
    assert_eq!(h_temps.len(), 1);
    assert_eq!(h_temps[0].zone_type, "Tctl");
    assert_eq!(h_fans.len(), 1);
    assert_eq!(h_fans[0].rpm, 1650);

    let report = build_thermal_report(h_temps, h_fans, 90.0);
    assert!(!report.throttling_detected);

    // Battery sysfs
    let bat = root.join("power_supply/BAT0");
    fs::create_dir_all(&bat).unwrap();
    fs::write(bat.join("type"), "Battery\n").unwrap();
    fs::write(bat.join("status"), "Discharging\n").unwrap();
    fs::write(bat.join("capacity"), "76\n").unwrap();
    fs::write(bat.join("voltage_now"), "15400000\n").unwrap();
    fs::write(bat.join("power_now"), "18000000\n").unwrap();
    fs::write(bat.join("energy_now"), "54000000\n").unwrap();
    fs::write(bat.join("energy_full"), "72000000\n").unwrap();
    fs::write(bat.join("cycle_count"), "42\n").unwrap();

    let bm = read_battery_metrics_from(&root.join("power_supply"));
    assert!(bm.present);
    assert_eq!(bm.capacity_percent, 76.0);
    assert!((bm.power_watts - 18.0).abs() < 0.05);
    assert_eq!(bm.time_to_empty_mins, Some(180));
    assert_eq!(bm.cycle_count, Some(42));
    assert_eq!(estimate_battery_times("Full", Some(72_000_000.0), Some(72_000_000.0), Some(0.0)), (None, None));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn dbus_nmcli_bluez_upower_mpris_and_wpctl_fixtures() {
    // nmcli escaped colon + duplicate BSSID dedup
    let nm_raw = "\
no:Studio\\:5G:62:WPA2
yes:Studio\\:5G:91:WPA3 SAE
no:CafeFree:45:--
no::77:WPA2
";
    let nets = parse_nmcli_wifi(nm_raw);
    assert_eq!(nets.len(), 2);
    assert_eq!(nets[0].ssid, "Studio:5G");
    assert!(nets[0].active);
    assert_eq!(nets[0].signal_strength, 91);
    assert!(!nets[1].secured);

    assert_eq!(
        parse_active_wifi_device("enp4s0:ethernet:unavailable\nwlp3s0:wifi:connected\n"),
        Some("wlp3s0".into())
    );

    assert_eq!(WifiSecurity::from_nmcli_str("WPA2 WPA3 SAE"), WifiSecurity::Wpa3Sae);
    let profile = WifiConnectionProfile::build("Furryties-5G", Some("supersecret123"), WifiSecurity::Wpa3Sae).unwrap();
    assert_eq!(profile.properties["802-11-wireless-security.key-mgmt"], "sae");
    assert!(WifiConnectionProfile::build("Furryties-5G", Some("short"), WifiSecurity::WpaPsk).is_err());

    // BlueZ
    assert!(is_valid_mac_address("AA:BB:CC:11:22:33"));
    assert!(!is_valid_mac_address("ZZ:BB:CC:11:22:33"));
    let mut devs = parse_bluetoothctl_devices("Device AA:BB:CC:11:22:33 Keychron K2 Pro\n");
    apply_bluetoothctl_info(
        &mut devs[0],
        "\tPaired: yes\n\tConnected: yes\n\tBattery Percentage: 0x5A (90)\n",
    );
    assert!(devs[0].connected);
    assert_eq!(devs[0].battery_percent, Some(90));
    let mut cache = BluezDeviceCache::default();
    cache.powered = true;
    cache.upsert(devs[0].clone());
    assert_eq!(cache.phase_of("AA:BB:CC:11:22:33"), Some(PairingPhase::Connected));
    cache.transition("AA:BB:CC:11:22:33", PairingPhase::Failed);
    assert!(!cache.to_ipc_state().devices[0].connected);

    // UPower
    let up = parse_upower_dump(
        "  on-battery: yes\n  lid-is-present: yes\n  lid-is-closed: no\n  warning-level: low\n  percentage: 19%\n  energy-rate: 14.2 W\n",
    );
    assert!(up.on_battery);
    assert!(up.lid_is_present);
    assert!(!up.lid_is_closed);
    assert_eq!(up.percentage, 19.0);
    assert!((up.energy_rate_watts - 14.2).abs() < 0.01);

    // MPRIS2
    let track = parse_playerctl_tsv("spotify\tPlaying\tMidnight City\tM83\tHurry Up\t45000000\t243000000").unwrap();
    assert_eq!(track.status, PlaybackStatus::Playing);
    assert_eq!(track.title, "Midnight City");
    assert_eq!(track.position_secs, 45);
    assert_eq!(track.length_secs, 243);

    // wpctl status + mixer
    let wp = "\
PipeWire 'pipewire-0' [1.2.0]
Audio
 ├─ Sinks:
 │  *   48. Starship/Matisse HD Audio Analog Stereo [vol: 0.75]
 │      51. NVIDIA HDMI/DP Audio [vol: 1.00 MUTED]
 ├─ Sources:
 │  *   55. Blue Yeti Stereo Microphone [vol: 0.85]
 └─ Streams:
        72. Firefox
             73. output_FL       > Starship:playback_FL
        79. Steam
Video
";
    let topo = parse_wpctl_status(wp);
    assert_eq!(topo.sinks.len(), 2);
    assert!(topo.sinks[0].is_default);
    assert!(topo.sinks[1].muted);
    assert_eq!(topo.sources.len(), 1);
    assert_eq!(topo.streams.len(), 2);
    assert_eq!(parse_wpctl_volume("Volume: 0.68 [MUTED]"), Some((0.68, true)));

    let mut mixer = AudioMixer::default();
    mixer.apply_topology(topo);
    assert!(mixer.set_stream_volume(72, 0.5, false));
    assert!(mixer.route_stream_to_sink(72, 51));
    assert!(mixer.set_default_sink(51));
    assert!((db_to_linear(linear_to_db(0.8)) - 0.8).abs() < 0.001);
}

struct MockExecutor {
    gov: StdMutex<String>,
    epp: StdMutex<String>,
    active_units: StdMutex<HashSet<String>>,
    fail_on_unit: Option<String>,
}

impl ProfileExecutor for MockExecutor {
    fn read_cpu_governor(&self) -> Option<String> {
        Some(self.gov.lock().unwrap().clone())
    }
    fn set_cpu_governor(&self, governor: &str) -> Result<String, String> {
        *self.gov.lock().unwrap() = governor.to_string();
        Ok(governor.into())
    }
    fn read_cpu_epp(&self) -> Option<String> {
        Some(self.epp.lock().unwrap().clone())
    }
    fn set_cpu_epp(&self, epp: &str) -> Result<String, String> {
        *self.epp.lock().unwrap() = epp.to_string();
        Ok(epp.into())
    }
    fn set_nvidia_power(&self, _m: u8, _l: Option<u32>) -> Result<String, String> {
        Ok("ok".into())
    }
    fn set_gamemode(&self, _e: bool) -> Result<String, String> {
        Ok("ok".into())
    }
    fn is_unit_active(&self, unit: &str) -> bool {
        self.active_units.lock().unwrap().contains(unit)
    }
    fn manage_unit(&self, action: &str, unit: &str) -> Result<String, String> {
        if self.fail_on_unit.as_deref() == Some(unit) && action != "start" {
            return Err(format!("simulated failure on {action} {unit}"));
        }
        let mut set = self.active_units.lock().unwrap();
        if action == "start" {
            set.insert(unit.to_string());
        } else {
            set.remove(unit);
        }
        Ok(format!("{action} {unit}"))
    }
}

#[test]
fn atomic_profile_rolls_back_on_unit_failure() {
    let mut initial_units = HashSet::new();
    initial_units.insert("ollama.service".to_string());
    initial_units.insert("docker.service".to_string());

    let exec = MockExecutor {
        gov: StdMutex::new("schedutil".into()),
        epp: StdMutex::new("balance_performance".into()),
        active_units: StdMutex::new(initial_units),
        fail_on_unit: Some("docker.service".into()),
    };

    let mut mgr = ProfileManager::new(Box::new(exec));
    let report = mgr.apply_atomic(PerformanceProfile::Gaming);
    assert!(!report.committed);
    assert!(report.rolled_back);
    assert_eq!(mgr.active_profile(), PerformanceProfile::DevAi);
}

#[test]
fn config_atomic_save_and_hot_reload_watcher() {
    let path = std::env::temp_dir().join(format!("furrytiesd-cfg-{}.json", uuid::Uuid::new_v4()));
    let mut cfg = DaemonConfig::default();
    cfg.telemetry_interval_ms = 500;
    cfg.save_atomic(&path).unwrap();

    let mut watcher = ConfigWatcher::new(&path);
    assert_eq!(watcher.current().telemetry_interval_ms, 500);
    assert!(watcher.poll_reload().is_none());

    // Mutate file and verify sanitize + load
    cfg.telemetry_interval_ms = 50; // below min 250 -> clamped
    cfg.save_atomic(&path).unwrap();
    let loaded = DaemonConfig::load_or_default(&path);
    assert_eq!(loaded.telemetry_interval_ms, 250);
    let _ = fs::remove_file(&path);
}

#[tokio::test]
async fn daemon_handler_dispatches_extended_rpcs() {
    let (ev_tx, mut ev_rx) = broadcast::channel::<Event>(32);
    let state = SharedDaemonState::new(ev_tx);
    let pm = Arc::new(Mutex::new(ProfileManager::new(Box::new(MockExecutor {
        gov: StdMutex::new("schedutil".into()),
        epp: StdMutex::new("balance_performance".into()),
        active_units: StdMutex::new(HashSet::new()),
        fail_on_unit: None,
    }))));

    let km = KeymapSpec {
        layout: "ch".into(),
        variant: "fr".into(),
        ..KeymapSpec::default()
    };
    let r1 = handle_request(state.clone(), Arc::clone(&pm), Request::SetKeymap(km.clone())).await;
    assert_eq!(r1, Response::Keymap(km.clone()));
    assert_eq!(ev_rx.recv().await.unwrap(), Event::KeymapChanged(km));

    let r2 = handle_request(
        state.clone(),
        Arc::clone(&pm),
        Request::SetGlassParams(GlassParamsUpdate {
            blur_radius: Some(24.0),
            refraction_ior: Some(1.50),
            chromatic_offset: None,
            tint_alpha: Some(0.62),
            corner_radius: None,
            rim_intensity: None,
            noise_grain: None,
        }),
    )
    .await;
    assert!(matches!(r2, Response::GlassParams(u) if (u.blur_radius - 24.0).abs() < 0.01));

    let patch = SettingsPatch::new("gaming", true).with_value("mangohud", true);
    let r3 = handle_request(state.clone(), Arc::clone(&pm), Request::ApplySettings(patch)).await;
    assert!(matches!(r3, Response::Settings(_)));

    let r4 = handle_request(
        state.clone(),
        Arc::clone(&pm),
        Request::SetProfile(PerformanceProfile::Gaming),
    )
    .await;
    assert_eq!(r4, Response::Ok);
}

#[tokio::test]
async fn set_profile_persists_daemon_config_and_emits_glass_hint() {
    let cfg_path = std::env::temp_dir().join(format!(
        "furrytiesd-profile-persist-{}.json",
        uuid::Uuid::new_v4()
    ));
    let (ev_tx, mut ev_rx) = broadcast::channel::<Event>(32);
    let state = SharedDaemonState::with_config_path(ev_tx, DaemonConfig::default(), cfg_path.clone());
    let pm = Arc::new(Mutex::new(ProfileManager::new(Box::new(MockExecutor {
        gov: StdMutex::new("schedutil".into()),
        epp: StdMutex::new("balance_performance".into()),
        active_units: StdMutex::new(HashSet::new()),
        fail_on_unit: None,
    }))));

    let resp = handle_request(
        state.clone(),
        Arc::clone(&pm),
        Request::SetProfile(PerformanceProfile::Silent),
    )
    .await;
    assert_eq!(resp, Response::Ok);
    assert_eq!(
        ev_rx.recv().await.unwrap(),
        Event::ProfileChanged(PerformanceProfile::Silent)
    );
    let glass_ev = ev_rx.recv().await.unwrap();
    assert!(matches!(
        glass_ev,
        Event::GlassParamsUpdated(u) if (u.blur_radius - 8.0).abs() < 0.01
    ));

    let persisted = DaemonConfig::load_or_default(&cfg_path);
    assert_eq!(persisted.default_profile, PerformanceProfile::Silent);
    let _ = fs::remove_file(&cfg_path);
}
