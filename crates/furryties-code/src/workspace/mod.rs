//! Multi-tab editor workspace coordinator tying together buffers, undo trees,
//! multi-cursor sets, incremental syntax caches, LSP sessions, and file explorer.

pub mod file_tree;
pub mod terminal_dock;

pub use file_tree::{FileTreeRow, WorkspaceFileTree};
pub use terminal_dock::{DockTab, TerminalDock};

use crate::buffer::{CursorSet, Motion, TextBuffer, UndoTree};
use crate::lsp::{LspClientSession, LspCompletionItem, LspPosition};
use crate::syntax::{LanguageId, SyntaxCache};
use anyhow::Result;
use furryties_ipc::app_types::ServiceState;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// A single open editor document tab.
#[derive(Debug, Clone)]
pub struct EditorTab {
    pub id: Uuid,
    pub title: String,
    pub buffer: TextBuffer,
    pub cursors: CursorSet,
    pub history: UndoTree,
    pub syntax: SyntaxCache,
    pub scroll_top_line: usize,
    pub indent_width: usize,
}

impl EditorTab {
    pub fn untitled() -> Self {
        Self {
            id: Uuid::new_v4(),
            title: "untitled".into(),
            buffer: TextBuffer::new(),
            cursors: CursorSet::default(),
            history: UndoTree::new(),
            syntax: SyntaxCache::new(LanguageId::PlainText),
            scroll_top_line: 0,
            indent_width: 4,
        }
    }

    pub fn open_file(path: impl AsRef<Path>) -> Result<Self> {
        let p = path.as_ref();
        let buffer = TextBuffer::open(p)?;
        let lang = LanguageId::from_path(p);
        let mut syntax = SyntaxCache::new(lang);
        syntax.sync(&buffer, 0);
        let title = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unnamed")
            .to_string();
        Ok(Self {
            id: Uuid::new_v4(),
            title,
            buffer,
            cursors: CursorSet::default(),
            history: UndoTree::new(),
            syntax,
            scroll_top_line: 0,
            indent_width: if matches!(lang, LanguageId::TypeScript | LanguageId::JavaScript | LanguageId::Json) {
                2
            } else {
                4
            },
        })
    }

    pub fn insert_text(&mut self, text: &str) {
        let (start_line, _) = self.buffer.byte_to_line_col(self.cursors.primary().start());
        let group = self.cursors.insert_text(&mut self.buffer, text);
        self.history.record(group);
        self.syntax.sync(&self.buffer, start_line);
    }

    pub fn insert_newline(&mut self) {
        let (start_line, _) = self.buffer.byte_to_line_col(self.cursors.primary().start());
        let group = self
            .cursors
            .insert_newline_auto_indent(&mut self.buffer, self.indent_width);
        self.history.record(group);
        self.syntax.sync(&self.buffer, start_line);
    }

    pub fn backspace(&mut self) {
        let (start_line, _) = self.buffer.byte_to_line_col(self.cursors.primary().start());
        if let Some(group) = self.cursors.backspace(&mut self.buffer) {
            self.history.record(group);
            self.syntax.sync(&self.buffer, start_line.saturating_sub(1));
        }
    }

    pub fn undo(&mut self) -> bool {
        if let Some(positions) = self.history.undo(&mut self.buffer) {
            self.cursors.restore_positions(&positions, &self.buffer);
            self.syntax.sync(&self.buffer, 0);
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(positions) = self.history.redo(&mut self.buffer) {
            self.cursors.restore_positions(&positions, &self.buffer);
            self.syntax.sync(&self.buffer, 0);
            true
        } else {
            false
        }
    }

    pub fn move_cursors(&mut self, motion: Motion, extend: bool) {
        self.cursors.move_all(motion, extend, &self.buffer);
    }

    pub fn goto_line_col(&mut self, line_1based: u32, col_1based: u32) {
        let l = line_1based.saturating_sub(1) as usize;
        let c = col_1based.saturating_sub(1) as usize;
        let byte = self.buffer.line_col_to_byte(l, c);
        self.cursors = CursorSet::single(byte);
        self.scroll_top_line = l.saturating_sub(5);
    }

    pub fn save(&mut self) -> Result<PathBuf> {
        let p = self.buffer.save()?;
        self.history.mark_saved();
        Ok(p)
    }

    pub fn primary_lsp_position(&self) -> LspPosition {
        let (l, c) = self.buffer.byte_to_line_col(self.cursors.primary().head);
        LspPosition {
            line: l as u32,
            character: c as u32,
        }
    }
}

/// Top-level `furryties-code` IDE workspace state.
pub struct EditorWorkspace {
    pub root: PathBuf,
    pub file_tree: WorkspaceFileTree,
    pub tabs: Vec<EditorTab>,
    pub active_tab: usize,
    pub lsp: LspClientSession,
    pub dock: TerminalDock,
    pub active_completions: Vec<LspCompletionItem>,
    pub state: ServiceState<()>,
    pub status_message: Option<String>,
}

impl EditorWorkspace {
    pub fn open(root: impl AsRef<Path>) -> Self {
        let root_buf = root.as_ref().to_path_buf();
        let file_tree = WorkspaceFileTree::scan(&root_buf, 5000);
        let lsp = LspClientSession::new("rust-analyzer", root_buf.clone());
        Self {
            root: root_buf,
            file_tree,
            tabs: Vec::new(),
            active_tab: 0,
            lsp,
            dock: TerminalDock::new(),
            active_completions: Vec::new(),
            state: ServiceState::Empty,
            status_message: None,
        }
    }

    pub fn open_file(&mut self, path: impl AsRef<Path>, line: Option<u32>, col: Option<u32>) -> Result<usize> {
        let p = path.as_ref();
        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.buffer.path.as_deref() == Some(p))
        {
            self.active_tab = idx;
            if let Some(l) = line {
                self.tabs[idx].goto_line_col(l, col.unwrap_or(1));
            }
            self.state = ServiceState::Ready(());
            return Ok(idx);
        }

        let mut tab = EditorTab::open_file(p)?;
        if let Some(l) = line {
            tab.goto_line_col(l, col.unwrap_or(1));
        }
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.state = ServiceState::Ready(());
        Ok(self.active_tab)
    }

    pub fn new_untitled_tab(&mut self) -> usize {
        self.tabs.push(EditorTab::untitled());
        self.active_tab = self.tabs.len() - 1;
        self.state = ServiceState::Ready(());
        self.active_tab
    }

    pub fn close_tab(&mut self, idx: usize) -> bool {
        if idx >= self.tabs.len() {
            return false;
        }
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            self.active_tab = 0;
            self.state = ServiceState::Empty;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        true
    }

    pub fn current_tab(&self) -> Option<&EditorTab> {
        self.tabs.get(self.active_tab)
    }

    pub fn current_tab_mut(&mut self) -> Option<&mut EditorTab> {
        self.tabs.get_mut(self.active_tab)
    }
}
