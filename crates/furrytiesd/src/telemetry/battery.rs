//! `/sys/class/power_supply` battery and AC adapter telemetry parser.

use furryties_ipc::app_types::BatteryMetrics;
use std::fs;
use std::path::Path;

/// Reads primary battery metrics from `/sys/class/power_supply`.
pub fn read_battery_metrics() -> BatteryMetrics {
    read_battery_metrics_from(Path::new("/sys/class/power_supply"))
}

/// Reads primary battery metrics from an arbitrary sysfs power_supply root (testable).
pub fn read_battery_metrics_from(base: &Path) -> BatteryMetrics {
    let Ok(entries) = fs::read_dir(base) else {
        return BatteryMetrics::default();
    };

    let mut dirs: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    dirs.sort();

    for dir in dirs {
        let supply_type = read_trimmed(&dir.join("type")).unwrap_or_default();
        let name = dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if !supply_type.eq_ignore_ascii_case("Battery") && !name.starts_with("BAT") {
            continue;
        }

        let status = read_trimmed(&dir.join("status")).unwrap_or_else(|| "Unknown".into());
        let capacity_percent = read_f64(&dir.join("capacity"))
            .or_else(|| {
                let now = read_f64(&dir.join("energy_now"))
                    .or_else(|| read_f64(&dir.join("charge_now")))?;
                let full = read_f64(&dir.join("energy_full"))
                    .or_else(|| read_f64(&dir.join("charge_full")))?;
                if full > 0.0 {
                    Some((now / full * 100.0).clamp(0.0, 100.0))
                } else {
                    None
                }
            })
            .unwrap_or(0.0) as f32;

        let voltage_uv = read_f64(&dir.join("voltage_now")).unwrap_or(0.0);
        let voltage_volts = (voltage_uv / 1_000_000.0) as f32;

        let power_uw = read_f64(&dir.join("power_now")).or_else(|| {
            let current_ua = read_f64(&dir.join("current_now"))?;
            if voltage_uv > 0.0 {
                Some((current_ua * voltage_uv) / 1_000_000.0)
            } else {
                None
            }
        });
        let power_watts = power_uw.map(|uw| (uw.abs() / 1_000_000.0) as f32).unwrap_or(0.0);

        let energy_now_uwh = read_f64(&dir.join("energy_now")).or_else(|| {
            let charge_uah = read_f64(&dir.join("charge_now"))?;
            if voltage_uv > 0.0 {
                Some((charge_uah * voltage_uv) / 1_000_000.0)
            } else {
                None
            }
        });
        let energy_full_uwh = read_f64(&dir.join("energy_full")).or_else(|| {
            let charge_uah = read_f64(&dir.join("charge_full"))?;
            if voltage_uv > 0.0 {
                Some((charge_uah * voltage_uv) / 1_000_000.0)
            } else {
                None
            }
        });

        let (time_to_empty_mins, time_to_full_mins) = estimate_battery_times(
            &status,
            energy_now_uwh,
            energy_full_uwh,
            power_uw.map(f64::abs),
        );

        let cycle_count = read_trimmed(&dir.join("cycle_count"))
            .and_then(|s| s.parse::<u32>().ok());

        return BatteryMetrics {
            present: true,
            device_name: name,
            status,
            capacity_percent,
            power_watts,
            voltage_volts,
            time_to_empty_mins,
            time_to_full_mins,
            cycle_count,
        };
    }

    BatteryMetrics::default()
}

pub fn estimate_battery_times(
    status: &str,
    energy_now_uwh: Option<f64>,
    energy_full_uwh: Option<f64>,
    power_uw: Option<f64>,
) -> (Option<u32>, Option<u32>) {
    let Some(power) = power_uw else {
        return (None, None);
    };
    if power < 10_000.0 {
        return (None, None);
    }
    if status.eq_ignore_ascii_case("Discharging") {
        let mins = energy_now_uwh.map(|e| ((e / power) * 60.0).round().clamp(0.0, 9999.0) as u32);
        (mins, None)
    } else if status.eq_ignore_ascii_case("Charging") {
        let mins = match (energy_now_uwh, energy_full_uwh) {
            (Some(now), Some(full)) if full > now => {
                Some((((full - now) / power) * 60.0).round().clamp(0.0, 9999.0) as u32)
            }
            _ => None,
        };
        (None, mins)
    } else {
        (None, None)
    }
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn read_f64(path: &Path) -> Option<f64> {
    read_trimmed(path)?.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_discharging_and_charging_minutes() {
        let (empty, full) = estimate_battery_times(
            "Discharging",
            Some(45_000_000.0),
            Some(90_000_000.0),
            Some(15_000_000.0),
        );
        assert_eq!(empty, Some(180));
        assert_eq!(full, None);

        let (empty2, full2) = estimate_battery_times(
            "Charging",
            Some(45_000_000.0),
            Some(90_000_000.0),
            Some(30_000_000.0),
        );
        assert_eq!(empty2, None);
        assert_eq!(full2, Some(90));
    }
}
