//! Async-ready pseudo-terminal (`portable-pty`) session controller with
//! environment construction, working-directory startup, and graceful fallback status.

use anyhow::Result;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

/// Runtime lifecycle state of a PTY backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PtyState {
    Starting,
    Running { shell: String, cols: u16, rows: u16 },
    Exited(i32),
    HardwareFallback(String),
}

/// Spawn parameters for a new terminal PTY session.
#[derive(Debug, Clone)]
pub struct PtySpawnSpec {
    pub shell: String,
    pub cols: u16,
    pub rows: u16,
    pub cwd: Option<String>,
    pub env: BTreeMap<String, String>,
}

impl PtySpawnSpec {
    pub fn new(shell: impl Into<String>, cols: u16, rows: u16) -> Self {
        Self {
            shell: shell.into(),
            cols: cols.max(2),
            rows: rows.max(1),
            cwd: None,
            env: BTreeMap::new(),
        }
    }
}

/// Manages a live pseudo-terminal child shell.
pub struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    pub state: PtyState,
}

impl PtySession {
    pub fn spawn(shell: &str, cols: u16, rows: u16) -> Result<(Self, Box<dyn Read + Send>)> {
        Self::spawn_with_spec(&PtySpawnSpec::new(shell, cols, rows))
    }

    pub fn spawn_with_spec(spec: &PtySpawnSpec) -> Result<(Self, Box<dyn Read + Send>)> {
        let pty_system = native_pty_system();
        let pair = pty_system.openpty(PtySize {
            rows: spec.rows,
            cols: spec.cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;

        let mut cmd = CommandBuilder::new(&spec.shell);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "furryties-term");
        cmd.env("FURRYTIES_TERM", "1");
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        if let Some(dir) = &spec.cwd {
            if Path::new(dir).is_dir() {
                cmd.cwd(dir);
            }
        }
        let _child = pair.slave.spawn_command(cmd)?;

        let reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;

        Ok((
            Self {
                master: pair.master,
                writer,
                state: PtyState::Running {
                    shell: spec.shell.clone(),
                    cols: spec.cols,
                    rows: spec.rows,
                },
            },
            reader,
        ))
    }

    pub fn write_bytes(&mut self, data: &[u8]) -> Result<()> {
        self.writer.write_all(data)?;
        self.writer.flush()?;
        Ok(())
    }

    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<()> {
        let cols = cols.max(2);
        let rows = rows.max(1);
        self.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        if let PtyState::Running { shell, .. } = &self.state {
            self.state = PtyState::Running {
                shell: shell.clone(),
                cols,
                rows,
            };
        }
        Ok(())
    }
}
