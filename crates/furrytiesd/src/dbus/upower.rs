//! UPower D-Bus / `upower -d` power-supply and lid-state cache.

use std::process::Command;

/// High-level AC/battery/lid power summary from UPower.
#[derive(Debug, Clone, PartialEq)]
pub struct UPowerSnapshot {
    pub on_battery: bool,
    pub lid_is_present: bool,
    pub lid_is_closed: bool,
    pub warning_level: String,
    pub percentage: f32,
    pub energy_rate_watts: f32,
}

impl Default for UPowerSnapshot {
    fn default() -> Self {
        Self {
            on_battery: false,
            lid_is_present: false,
            lid_is_closed: false,
            warning_level: "none".into(),
            percentage: 100.0,
            energy_rate_watts: 0.0,
        }
    }
}

/// Queries UPower over D-Bus with `upower -d` fallback.
pub async fn query_upower_snapshot() -> UPowerSnapshot {
    let mut snap = UPowerSnapshot::default();
    if let Ok(Ok(conn)) = tokio::time::timeout(
        std::time::Duration::from_millis(1500),
        zbus::Connection::system(),
    )
    .await
    {
        if let Ok(proxy) = zbus::Proxy::new(
            &conn,
            "org.freedesktop.UPower",
            "/org/freedesktop/UPower",
            "org.freedesktop.UPower",
        )
        .await
        {
            if let Ok(v) = proxy.get_property::<bool>("OnBattery").await {
                snap.on_battery = v;
            }
            if let Ok(v) = proxy.get_property::<bool>("LidIsPresent").await {
                snap.lid_is_present = v;
            }
            if let Ok(v) = proxy.get_property::<bool>("LidIsClosed").await {
                snap.lid_is_closed = v;
            }
        }
    }

    if let Ok(out) = Command::new("upower").args(["-d"]).output() {
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let parsed = parse_upower_dump(&stdout);
            if parsed.percentage > 0.0 {
                snap.percentage = parsed.percentage;
                snap.energy_rate_watts = parsed.energy_rate_watts;
                snap.warning_level = parsed.warning_level;
            }
        }
    }
    snap
}

/// Parses key fields from `upower -d` text output.
pub fn parse_upower_dump(output: &str) -> UPowerSnapshot {
    let mut snap = UPowerSnapshot::default();
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("on-battery:") {
            snap.on_battery = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = trimmed.strip_prefix("lid-is-closed:") {
            snap.lid_is_closed = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = trimmed.strip_prefix("lid-is-present:") {
            snap.lid_is_present = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = trimmed.strip_prefix("warning-level:") {
            snap.warning_level = val.trim().to_string();
        } else if let Some(val) = trimmed.strip_prefix("percentage:") {
            if let Ok(p) = val.trim().trim_end_matches('%').parse::<f32>() {
                snap.percentage = p.clamp(0.0, 100.0);
            }
        } else if let Some(val) = trimmed.strip_prefix("energy-rate:") {
            if let Some(first) = val.split_whitespace().next() {
                if let Ok(w) = first.parse::<f32>() {
                    snap.energy_rate_watts = w;
                }
            }
        }
    }
    snap
}
