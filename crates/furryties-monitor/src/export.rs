//! CSV, JSON, and Markdown telemetry & process snapshot exporters.

use crate::alerts::AlertEvent;
use crate::history::{SeriesStats, TelemetryHistory, TelemetryRecord, TimeResolution};
use crate::processes::ProcessEntry;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// Output serialization format supported by `furryties-monitor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Csv,
    Json,
    Markdown,
}

impl std::str::FromStr for ExportFormat {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "csv" => Ok(Self::Csv),
            "json" => Ok(Self::Json),
            "md" | "markdown" => Ok(Self::Markdown),
            other => Err(format!("unsupported export format '{other}'")),
        }
    }
}

/// Structured JSON diagnostic bundle.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticExport {
    pub exported_at: DateTime<Utc>,
    pub resolution: TimeResolution,
    pub cpu_stats: SeriesStats,
    pub mem_stats: SeriesStats,
    pub gpu_util_stats: SeriesStats,
    pub gpu_temp_stats: SeriesStats,
    pub anomalies: Vec<String>,
    pub active_alerts: Vec<AlertEvent>,
    pub samples: Vec<TelemetryRecord>,
    pub top_processes: Vec<ProcessEntry>,
}

/// Exports time-series telemetry records to RFC 4180 CSV.
pub fn export_telemetry_csv(history: &TelemetryHistory) -> String {
    let mut out = String::from(
        "timestamp,cpu_percent,cpu_freq_mhz,load_1m,mem_percent,mem_used_mib,swap_percent,gpu_util_percent,gpu_vram_used_mib,gpu_temp_c,gpu_power_w,disk_read_kib_s,disk_write_kib_s,net_rx_kib_s,net_tx_kib_s,max_thermal_c\n",
    );
    for rec in history.records() {
        out.push_str(&format!(
            "{},{:.2},{},{:.2},{:.2},{:.2},{:.2},{:.2},{},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2}\n",
            rec.timestamp.to_rfc3339(),
            rec.cpu_percent,
            rec.cpu_freq_mhz,
            rec.load_1m,
            rec.mem_percent,
            rec.mem_used_mib,
            rec.swap_percent,
            rec.gpu_util_percent,
            rec.gpu_vram_used_mib,
            rec.gpu_temp_c,
            rec.gpu_power_w,
            rec.disk_read_kib_s,
            rec.disk_write_kib_s,
            rec.net_rx_kib_s,
            rec.net_tx_kib_s,
            rec.max_thermal_c,
        ));
    }
    out
}

/// Exports a process snapshot table to RFC 4180 CSV with proper field escaping.
pub fn export_processes_csv(procs: &[ProcessEntry]) -> String {
    let mut out = String::from(
        "pid,ppid,user,state,cpu_percent,rss_kib,pss_kib,threads,nice,read_kib_s,write_kib_s,name,cmdline\n",
    );
    for p in procs {
        out.push_str(&format!(
            "{},{},{},{},{:.2},{},{},{},{},{:.2},{:.2},{},{}\n",
            p.pid,
            p.ppid,
            csv_escape(&p.user),
            p.state,
            p.cpu_percent,
            p.rss_kib,
            p.pss_kib,
            p.threads,
            p.nice,
            p.read_rate_kib_s,
            p.write_rate_kib_s,
            csv_escape(&p.name),
            csv_escape(&p.cmdline),
        ));
    }
    out
}

/// Exports structured JSON diagnostics bundle.
pub fn export_diagnostics_json(
    history: &TelemetryHistory,
    procs: &[ProcessEntry],
    active_alerts: &[&AlertEvent],
    resolution: TimeResolution,
    pretty: bool,
) -> anyhow::Result<String> {
    let bundle = DiagnosticExport {
        exported_at: Utc::now(),
        resolution,
        cpu_stats: history.cpu_pct.stats(resolution),
        mem_stats: history.mem_pct.stats(resolution),
        gpu_util_stats: history.gpu_util_pct.stats(resolution),
        gpu_temp_stats: history.gpu_temp_c.stats(resolution),
        anomalies: history.detect_anomalies(2.5),
        active_alerts: active_alerts.iter().map(|&e| e.clone()).collect(),
        samples: history.records().iter().cloned().collect(),
        top_processes: procs.iter().take(25).cloned().collect(),
    };
    let text = if pretty {
        serde_json::to_string_pretty(&bundle)?
    } else {
        serde_json::to_string(&bundle)?
    };
    Ok(text)
}

/// Exports a human-readable Markdown incident diagnostics report.
pub fn export_diagnostics_markdown(
    history: &TelemetryHistory,
    procs: &[ProcessEntry],
    active_alerts: &[&AlertEvent],
    resolution: TimeResolution,
) -> String {
    let cpu = history.cpu_pct.stats(resolution);
    let mem = history.mem_pct.stats(resolution);
    let gpu_u = history.gpu_util_pct.stats(resolution);
    let gpu_t = history.gpu_temp_c.stats(resolution);

    let mut md = String::new();
    md.push_str("# FurrytiesOS System Monitor Diagnostics Report\n\n");
    md.push_str(&format!(
        "- Generated: `{}`\n- Resolution: `{}`\n- Recorded Samples: `{}`\n\n",
        Utc::now().to_rfc3339(),
        resolution.label(),
        history.sample_count(),
    ));

    md.push_str("## Telemetry Percentiles\n\n");
    md.push_str("| Metric | Latest | Mean | p50 | p95 | p99 | Max |\n");
    md.push_str("| --- | ---: | ---: | ---: | ---: | ---: | ---: |\n");
    md.push_str(&format!(
        "| CPU (%) | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |\n",
        cpu.latest, cpu.mean, cpu.p50, cpu.p95, cpu.p99, cpu.max
    ));
    md.push_str(&format!(
        "| Memory (%) | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |\n",
        mem.latest, mem.mean, mem.p50, mem.p95, mem.p99, mem.max
    ));
    md.push_str(&format!(
        "| GPU Util (%) | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |\n",
        gpu_u.latest, gpu_u.mean, gpu_u.p50, gpu_u.p95, gpu_u.p99, gpu_u.max
    ));
    md.push_str(&format!(
        "| GPU Temp (C) | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |\n\n",
        gpu_t.latest, gpu_t.mean, gpu_t.p50, gpu_t.p95, gpu_t.p99, gpu_t.max
    ));

    md.push_str("## Active Alerts\n\n");
    if active_alerts.is_empty() {
        md.push_str("_No active alerts._\n\n");
    } else {
        for alert in active_alerts {
            md.push_str(&format!(
                "- **[{}]** `{}` — {} (triggered `{}`)\n",
                alert.severity.label(),
                alert.rule_id,
                alert.message,
                alert.triggered_at.to_rfc3339(),
            ));
        }
        md.push('\n');
    }

    md.push_str("## Top Processes\n\n");
    md.push_str("| PID | User | State | CPU% | RSS (MiB) | Threads | Name |\n");
    md.push_str("| ---: | --- | :---: | ---: | ---: | ---: | --- |\n");
    for p in procs.iter().take(15) {
        md.push_str(&format!(
            "| {} | {} | {} | {:.1} | {:.1} | {} | `{}` |\n",
            p.pid,
            p.user,
            p.state,
            p.cpu_percent,
            p.rss_kib as f64 / 1024.0,
            p.threads,
            p.name.replace('|', "\\|"),
        ));
    }
    md
}

/// Writes an exported report directly to `path` in the selected format.
pub fn write_export_file(
    path: &Path,
    format: ExportFormat,
    history: &TelemetryHistory,
    procs: &[ProcessEntry],
    active_alerts: &[&AlertEvent],
    resolution: TimeResolution,
) -> anyhow::Result<usize> {
    let payload = match format {
        ExportFormat::Csv => export_telemetry_csv(history),
        ExportFormat::Json => {
            export_diagnostics_json(history, procs, active_alerts, resolution, true)?
        }
        ExportFormat::Markdown => {
            export_diagnostics_markdown(history, procs, active_alerts, resolution)
        }
    };
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, payload.as_bytes())?;
    Ok(payload.len())
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}
