//! Integrated bottom dock panel (Problems, Output Log, Embedded Terminal history).

use std::collections::VecDeque;

/// Active bottom dock tab in `furryties-code`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DockTab {
    #[default]
    Problems,
    Output,
    Terminal,
}

impl DockTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Problems => "Problems",
            Self::Output => "Output",
            Self::Terminal => "Terminal",
        }
    }
}

/// Bottom dock state managing build output lines and terminal command history.
#[derive(Debug, Clone)]
pub struct TerminalDock {
    pub visible: bool,
    pub active_tab: DockTab,
    output_lines: VecDeque<String>,
    terminal_lines: VecDeque<String>,
    command_history: Vec<String>,
    max_lines: usize,
}

impl TerminalDock {
    pub fn new() -> Self {
        Self {
            visible: true,
            active_tab: DockTab::Problems,
            output_lines: VecDeque::with_capacity(500),
            terminal_lines: VecDeque::with_capacity(500),
            command_history: Vec::new(),
            max_lines: 500,
        }
    }

    pub fn push_output(&mut self, line: impl Into<String>) {
        if self.output_lines.len() >= self.max_lines {
            self.output_lines.pop_front();
        }
        self.output_lines.push_back(line.into());
    }

    pub fn push_terminal_line(&mut self, line: impl Into<String>) {
        if self.terminal_lines.len() >= self.max_lines {
            self.terminal_lines.pop_front();
        }
        self.terminal_lines.push_back(line.into());
    }

    pub fn record_command(&mut self, cmd: impl Into<String>) {
        let c = cmd.into();
        self.push_terminal_line(format!("$ {c}"));
        self.command_history.push(c);
    }

    pub fn output_tail(&self, n: usize) -> Vec<&str> {
        let skip = self.output_lines.len().saturating_sub(n);
        self.output_lines.iter().skip(skip).map(String::as_str).collect()
    }

    pub fn terminal_tail(&self, n: usize) -> Vec<&str> {
        let skip = self.terminal_lines.len().saturating_sub(n);
        self.terminal_lines.iter().skip(skip).map(String::as_str).collect()
    }

    pub fn history(&self) -> &[String] {
        &self.command_history
    }
}

impl Default for TerminalDock {
    fn default() -> Self {
        Self::new()
    }
}
