//! `furryties-monitor` library — FurrytiesOS hardware telemetry, multi-resolution
//! history analytics, `/proc` process manager, alert engine, exporters, and
//! Liquid Glass `furryties-ui` dashboard.

pub mod alerts;
pub mod export;
pub mod history;
pub mod proc_tree_view;
pub mod processes;
pub mod sensors;
pub mod sparklines;
pub mod ui;

use crate::alerts::{AlertEngine, AlertEvent, AlertInput};
use crate::export::{write_export_file, ExportFormat};
use crate::history::{TelemetryHistory, TimeResolution};
use crate::processes::signals::{send_signal_checked, ProcessSignal, SignalAuditEntry, SignalPolicy};
use crate::processes::{ProcessEntry, ProcessScanner, ProcessSummary, ProcessTree};
use crate::sensors::{LocalSensorCollector, NetInterfaceRate};
use crate::ui::{build_dashboard, MonitorTab, MonitorUiState};
use chrono::Utc;
use furryties_ipc::app_types::ServiceState;
use furryties_ipc::protocol::Event;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::compute_layout;
use furryties_ui::math::Rect;
use furryties_ui::renderer::pipeline::RenderBatch;
use std::path::Path;

/// High-level coordinator owning telemetry history, process scanner, alerts, and UI state.
pub struct MonitorApp {
    pub history: TelemetryHistory,
    pub scanner: ProcessScanner,
    pub local_sensors: LocalSensorCollector,
    pub processes: Vec<ProcessEntry>,
    pub process_tree: ProcessTree,
    pub interfaces: Vec<NetInterfaceRate>,
    pub alerts: AlertEngine,
    pub signal_policy: SignalPolicy,
    pub signal_audit: Vec<SignalAuditEntry>,
    pub ui_state: MonitorUiState,
    pub theme: ThemeTokens,
}

impl MonitorApp {
    pub fn new() -> Self {
        Self {
            history: TelemetryHistory::new(),
            scanner: ProcessScanner::new(),
            local_sensors: LocalSensorCollector::new(),
            processes: Vec::new(),
            process_tree: ProcessTree::default(),
            interfaces: Vec::new(),
            alerts: AlertEngine::with_default_rules(),
            signal_policy: SignalPolicy::default(),
            signal_audit: Vec::new(),
            ui_state: MonitorUiState::default(),
            theme: ThemeTokens::default(),
        }
    }

    /// Performs a local `/proc` and `/sys` fallback refresh tick.
    pub fn poll_local(&mut self, elapsed_secs: f64) -> Vec<AlertEvent> {
        let snap = self.local_sensors.sample_live(elapsed_secs);
        self.history.record(&snap.hardware);
        self.history.record_thermal(snap.thermal);
        self.history.record_disk(snap.disk);
        self.history.record_battery(snap.battery);
        self.interfaces = snap.interfaces;

        self.refresh_processes(elapsed_secs);

        if snap.fallback_reasons.is_empty() {
            self.ui_state.telemetry_state = ServiceState::Ready(());
        } else {
            self.ui_state.telemetry_state = ServiceState::HardwareFallback {
                data: (),
                reason: snap.fallback_reasons.join("; "),
            };
        }

        self.evaluate_alerts()
    }

    /// Scans `/proc` for updated process entries and rebuilds the hierarchy tree.
    pub fn refresh_processes(&mut self, elapsed_secs: f64) {
        self.processes = self.scanner.scan(elapsed_secs);
        self.process_tree = ProcessTree::build(&self.processes);
    }

    /// Ingests an IPC event broadcast by `furrytiesd`, returning any newly fired alerts.
    pub fn handle_ipc_event(&mut self, ev: Event) -> Vec<AlertEvent> {
        match ev {
            Event::MetricsTick(m) => {
                self.history.record(&m);
                self.ui_state.telemetry_state = if self.history.is_gpu_fallback() {
                    ServiceState::HardwareFallback {
                        data: (),
                        reason: "GPU telemetry in fallback mode".into(),
                    }
                } else {
                    ServiceState::Ready(())
                };
                self.evaluate_alerts()
            }
            Event::ThermalUpdated(t) => {
                self.history.record_thermal(t);
                self.evaluate_alerts()
            }
            Event::DiskUpdated(d) => {
                self.history.record_disk(d);
                Vec::new()
            }
            Event::BatteryUpdated(b) => {
                self.history.record_battery(b);
                self.evaluate_alerts()
            }
            Event::NetworkChanged(n) => {
                self.history.record_network(n);
                Vec::new()
            }
            Event::ThemeUpdated(t) => {
                self.theme = *t;
                Vec::new()
            }
            Event::ProfileChanged(p) => {
                self.ui_state.active_profile = p;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Evaluates configured alert rules against the latest recorded telemetry & process summary.
    pub fn evaluate_alerts(&mut self) -> Vec<AlertEvent> {
        let summary = ProcessSummary::from_entries(&self.processes);
        let input = AlertInput {
            hardware: self.history.latest_hardware.as_ref(),
            thermal: self.history.latest_thermal.as_ref(),
            battery: self.history.latest_battery.as_ref(),
            zombie_count: summary.zombies,
        };
        self.alerts.evaluate(&input, Utc::now())
    }

    /// Dispatches a checked POSIX signal and logs the audit result in the UI status bar.
    pub fn dispatch_signal(
        &mut self,
        pid: i32,
        signal: ProcessSignal,
        confirmed: bool,
    ) -> Result<SignalAuditEntry, processes::signals::SignalGuardrailError> {
        let name = self
            .processes
            .iter()
            .find(|p| p.pid == pid)
            .map(|p| p.name.as_str());
        let res = send_signal_checked(pid, name, signal, confirmed, &self.signal_policy);
        match &res {
            Ok(entry) => {
                self.signal_audit.push(entry.clone());
                self.ui_state.last_status_banner = Some(entry.detail.clone());
            }
            Err(err) => {
                self.ui_state.last_status_banner = Some(err.to_string());
            }
        }
        res
    }

    /// Switches the active monitor tab.
    pub fn select_tab(&mut self, tab: MonitorTab) {
        self.ui_state.active_tab = tab;
    }

    /// Switches chart time-window granularity.
    pub fn set_resolution(&mut self, res: TimeResolution) {
        self.ui_state.resolution = res;
    }

    /// Exports current diagnostics snapshot to disk.
    pub fn export_to_file(&self, path: &Path, format: ExportFormat) -> anyhow::Result<usize> {
        let active = self.alerts.active_alerts();
        write_export_file(
            path,
            format,
            &self.history,
            &self.processes,
            &active,
            self.ui_state.resolution,
        )
    }

    /// Builds the `furryties-ui` dashboard widget tree and emits GPU render commands into a `RenderBatch`.
    pub fn render_frame(&self, width: f32, height: f32) -> RenderBatch {
        let widget = build_dashboard(
            &self.ui_state,
            &self.history,
            &self.processes,
            &self.process_tree,
            &self.interfaces,
            &self.alerts,
            &self.theme,
        );
        let layout = compute_layout(&widget.to_layout_node(), Rect::new(0.0, 0.0, width, height));
        let mut batch = RenderBatch::new();
        batch.emit_tree(&widget, &layout, &self.theme);
        batch
    }
}

impl Default for MonitorApp {
    fn default() -> Self {
        Self::new()
    }
}
