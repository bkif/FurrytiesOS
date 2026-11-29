//! Thermal zone (`/sys/class/thermal/thermal_zone*`) and Linux `hwmon`
//! (`/sys/class/hwmon/hwmon*`) temperature & fan RPM telemetry collector.

use chrono::Utc;
use furryties_ipc::app_types::{FanReading, ThermalReport};
use furryties_ipc::metrics_types::ThermalZone;
use std::fs;
use std::path::Path;

/// Default temperature threshold (°C) above which thermal throttling warning is flagged.
pub const DEFAULT_THROTTLE_TEMP_C: f32 = 90.0;

/// Reads all Linux thermal zones from `/sys/class/thermal`.
pub fn read_thermal_zones() -> Vec<ThermalZone> {
    read_thermal_zones_from(Path::new("/sys/class/thermal"))
}

pub fn read_thermal_zones_from(base: &Path) -> Vec<ThermalZone> {
    let mut zones = Vec::new();
    let Ok(entries) = fs::read_dir(base) else {
        return zones;
    };

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("thermal_zone") {
            continue;
        }
        let dir = entry.path();
        let zone_type = fs::read_to_string(dir.join("type"))
            .unwrap_or_else(|_| "unknown".into())
            .trim()
            .to_string();
        let temp_celsius = fs::read_to_string(dir.join("temp"))
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .map(|mc| mc / 1000.0)
            .unwrap_or(0.0);

        zones.push(ThermalZone {
            name,
            zone_type,
            temp_celsius,
        });
    }
    zones.sort_by(|a, b| a.name.cmp(&b.name));
    zones
}

/// Reads temperature sensors and fan RPM / PWM speeds from `/sys/class/hwmon`.
pub fn read_hwmon_sensors() -> (Vec<ThermalZone>, Vec<FanReading>) {
    read_hwmon_sensors_from(Path::new("/sys/class/hwmon"))
}

pub fn read_hwmon_sensors_from(base: &Path) -> (Vec<ThermalZone>, Vec<FanReading>) {
    let mut temps = Vec::new();
    let mut fans = Vec::new();

    let Ok(entries) = fs::read_dir(base) else {
        return (temps, fans);
    };

    let mut dirs: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    dirs.sort();

    for dir in dirs {
        let chip_name = fs::read_to_string(dir.join("name"))
            .unwrap_or_else(|_| {
                dir.file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "hwmon".into())
            })
            .trim()
            .to_string();

        // Scan temp1..=temp12
        for idx in 1..=12 {
            let input_path = dir.join(format!("temp{idx}_input"));
            if !input_path.exists() {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(&input_path) {
                if let Ok(mc) = raw.trim().parse::<f32>() {
                    let label = fs::read_to_string(dir.join(format!("temp{idx}_label")))
                        .map(|s| s.trim().to_string())
                        .unwrap_or_else(|_| format!("{chip_name}:temp{idx}"));
                    temps.push(ThermalZone {
                        name: format!("{chip_name}_temp{idx}"),
                        zone_type: label,
                        temp_celsius: mc / 1000.0,
                    });
                }
            }
        }

        // Scan fan1..=fan8
        for idx in 1..=8 {
            let input_path = dir.join(format!("fan{idx}_input"));
            if !input_path.exists() {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(&input_path) {
                if let Ok(rpm) = raw.trim().parse::<u32>() {
                    let label = fs::read_to_string(dir.join(format!("fan{idx}_label")))
                        .map(|s| s.trim().to_string())
                        .unwrap_or_else(|_| format!("{chip_name} Fan {idx}"));
                    let max_rpm = fs::read_to_string(dir.join(format!("fan{idx}_max")))
                        .ok()
                        .and_then(|s| s.trim().parse::<u32>().ok());
                    let pwm_percent = fs::read_to_string(dir.join(format!("pwm{idx}")))
                        .ok()
                        .and_then(|s| s.trim().parse::<f32>().ok())
                        .map(|v| (v / 255.0 * 100.0).clamp(0.0, 100.0));
                    fans.push(FanReading {
                        label,
                        rpm,
                        max_rpm,
                        pwm_percent,
                    });
                }
            }
        }
    }

    (temps, fans)
}

/// Builds a combined [`ThermalReport`] merging thermal zones and `hwmon` sensors.
pub fn collect_thermal_report(throttle_threshold_c: f32) -> ThermalReport {
    let mut zones = read_thermal_zones();
    let (hwmon_temps, fans) = read_hwmon_sensors();
    zones.extend(hwmon_temps);
    build_thermal_report(zones, fans, throttle_threshold_c)
}

pub fn build_thermal_report(
    zones: Vec<ThermalZone>,
    fans: Vec<FanReading>,
    throttle_threshold_c: f32,
) -> ThermalReport {
    let highest_temp_c = zones
        .iter()
        .map(|z| z.temp_celsius)
        .fold(0.0f32, f32::max);
    let throttling_detected = highest_temp_c >= throttle_threshold_c;
    ThermalReport {
        timestamp: Utc::now(),
        zones,
        fans,
        highest_temp_c,
        throttling_detected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_thermal_report_with_throttle_flag() {
        let report = build_thermal_report(
            vec![
                ThermalZone {
                    name: "tz0".into(),
                    zone_type: "x86_pkg_temp".into(),
                    temp_celsius: 92.5,
                },
                ThermalZone {
                    name: "tz1".into(),
                    zone_type: "nvme".into(),
                    temp_celsius: 44.0,
                },
            ],
            vec![FanReading {
                label: "CPU Fan".into(),
                rpm: 2100,
                max_rpm: Some(3200),
                pwm_percent: Some(68.0),
            }],
            90.0,
        );
        assert!(report.throttling_detected);
        assert!((report.highest_temp_c - 92.5).abs() < 0.01);
        assert_eq!(report.fans.len(), 1);
    }
}
