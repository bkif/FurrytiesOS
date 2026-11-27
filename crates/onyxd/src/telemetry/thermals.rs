//! `/sys/class/thermal/thermal_zone*` thermal sensor reader.

use onyx_ipc::metrics_types::ThermalZone;
use std::fs;
use std::path::Path;

/// Reads all available Linux thermal zones from `/sys/class/thermal`.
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
        let path = entry.path();
        let zone_type = fs::read_to_string(path.join("type"))
            .unwrap_or_else(|_| "unknown".into())
            .trim()
            .to_string();
        let temp_mc: f32 = fs::read_to_string(path.join("temp"))
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0.0);
        zones.push(ThermalZone {
            name,
            zone_type,
            temp_celsius: temp_mc / 1000.0,
        });
    }
    zones.sort_by(|a, b| a.name.cmp(&b.name));
    zones
}
