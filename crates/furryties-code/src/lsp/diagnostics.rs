//! Per-file and workspace LSP diagnostic store with gutter badges,
//! next/prev jump navigation, and `furryties-ipc` `CodeDiagnosticSummary` synthesis.

use crate::lsp::protocol::{LspDiagnostic, LspPosition, LspSeverity};
use furryties_ipc::app_types::CodeDiagnosticSummary;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Diagnostic store indexed by canonical file path.
#[derive(Debug, Clone, Default)]
pub struct DiagnosticStore {
    by_file: BTreeMap<PathBuf, Vec<LspDiagnostic>>,
}

impl DiagnosticStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_for_file(&mut self, path: PathBuf, mut diagnostics: Vec<LspDiagnostic>) {
        diagnostics.sort_by(|a, b| {
            a.range
                .start
                .cmp(&b.range.start)
                .then_with(|| a.severity.cmp(&b.severity))
        });
        if diagnostics.is_empty() {
            self.by_file.remove(&path);
        } else {
            self.by_file.insert(path, diagnostics);
        }
    }

    pub fn clear_file(&mut self, path: &Path) {
        self.by_file.remove(path);
    }

    pub fn for_file(&self, path: &Path) -> &[LspDiagnostic] {
        self.by_file.get(path).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Returns the most severe diagnostic on `line` (0-based) for gutter icon rendering.
    pub fn line_severity(&self, path: &Path, line: u32) -> Option<LspSeverity> {
        self.for_file(path)
            .iter()
            .filter(|d| d.range.start.line <= line && d.range.end.line >= line)
            .map(|d| d.severity)
            .min()
    }

    /// Returns `(total_errors, total_warnings)` across all open/indexed files.
    pub fn totals(&self) -> (u32, u32) {
        let mut errors = 0u32;
        let mut warnings = 0u32;
        for diags in self.by_file.values() {
            for d in diags {
                match d.severity {
                    LspSeverity::Error => errors += 1,
                    LspSeverity::Warning => warnings += 1,
                    _ => {}
                }
            }
        }
        (errors, warnings)
    }

    /// Finds the next diagnostic strictly after `pos` in `path` (wrapping around to first).
    pub fn next_diagnostic(&self, path: &Path, pos: LspPosition) -> Option<&LspDiagnostic> {
        let list = self.for_file(path);
        if list.is_empty() {
            return None;
        }
        list.iter()
            .find(|d| d.range.start > pos)
            .or_else(|| list.first())
    }

    /// Builds an IPC [`CodeDiagnosticSummary`] for `file_path` to broadcast to `furryties-shell`.
    pub fn to_ipc_summary(&self, workspace_root: &Path, file_path: &Path) -> CodeDiagnosticSummary {
        let list = self.for_file(file_path);
        let mut errors = 0u32;
        let mut warnings = 0u32;
        let mut top: Option<&LspDiagnostic> = None;

        for d in list {
            match d.severity {
                LspSeverity::Error => errors += 1,
                LspSeverity::Warning => warnings += 1,
                _ => {}
            }
            if top.map(|t| d.severity < t.severity).unwrap_or(true) {
                top = Some(d);
            }
        }

        CodeDiagnosticSummary {
            workspace_root: workspace_root.to_path_buf(),
            file_path: file_path.to_path_buf(),
            errors,
            warnings,
            top_message: top.map(|d| d.message.clone()),
            top_level: top.map(|d| d.severity.to_ipc()),
        }
    }

    /// Flattens all diagnostics across the workspace for the Problems dock panel.
    pub fn all_entries(&self) -> Vec<(&PathBuf, &LspDiagnostic)> {
        let mut out = Vec::new();
        for (path, diags) in &self.by_file {
            for d in diags {
                out.push((path, d));
            }
        }
        out.sort_by(|a, b| {
            a.1.severity
                .cmp(&b.1.severity)
                .then_with(|| a.0.cmp(b.0))
                .then_with(|| a.1.range.start.cmp(&b.1.range.start))
        });
        out
    }
}
