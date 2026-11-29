//! Multi-tab and dual-pane browser state for `furryties-files`: per-tab navigation
//! history stack (back/forward/up), multi-selection, breadcrumb segments, and
//! explicit `PaneLoadState`.

use crate::fs_ops::{list_dir_with_options, FileEntry, ListOptions};
use crate::git_status::{scan_repo_summary, RepoStatusSummary};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Explicit loading & error state for a file browser tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneLoadState {
    Loading,
    Ready,
    Empty,
    Error(String),
}

/// Single clickable segment in the breadcrumb path bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreadcrumbSegment {
    pub label: String,
    pub path: PathBuf,
}

/// Single file manager tab with back/forward history and selection state.
#[derive(Debug, Clone)]
pub struct FileTab {
    pub id: u64,
    pub cwd: PathBuf,
    pub back_stack: Vec<PathBuf>,
    pub forward_stack: Vec<PathBuf>,
    pub entries: Vec<FileEntry>,
    pub selected: HashSet<PathBuf>,
    pub cursor_index: usize,
    pub options: ListOptions,
    pub git_summary: Option<RepoStatusSummary>,
    pub load_state: PaneLoadState,
}

impl FileTab {
    pub fn new(id: u64, start_dir: PathBuf) -> Self {
        Self {
            id,
            cwd: start_dir,
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            entries: Vec::new(),
            selected: HashSet::new(),
            cursor_index: 0,
            options: ListOptions::default(),
            git_summary: None,
            load_state: PaneLoadState::Loading,
        }
    }

    pub fn title(&self) -> String {
        self.cwd
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| "/".into())
    }

    pub async fn refresh(&mut self) {
        self.load_state = PaneLoadState::Loading;
        match list_dir_with_options(&self.cwd, &self.options).await {
            Ok(list) => {
                self.entries = list;
                self.selected
                    .retain(|p| self.entries.iter().any(|e| &e.path == p));
                if self.cursor_index >= self.entries.len() {
                    self.cursor_index = self.entries.len().saturating_sub(1);
                }
                self.git_summary = scan_repo_summary(&self.cwd);
                self.load_state = if self.entries.is_empty() {
                    PaneLoadState::Empty
                } else {
                    PaneLoadState::Ready
                };
            }
            Err(e) => {
                self.entries.clear();
                self.load_state = PaneLoadState::Error(e.to_string());
            }
        }
    }

    pub async fn navigate_to(&mut self, dest: PathBuf) {
        if dest == self.cwd {
            self.refresh().await;
            return;
        }
        self.back_stack.push(self.cwd.clone());
        self.forward_stack.clear();
        self.cwd = dest;
        self.selected.clear();
        self.cursor_index = 0;
        self.refresh().await;
    }

    pub async fn go_back(&mut self) -> bool {
        let Some(prev) = self.back_stack.pop() else {
            return false;
        };
        self.forward_stack.push(self.cwd.clone());
        self.cwd = prev;
        self.selected.clear();
        self.cursor_index = 0;
        self.refresh().await;
        true
    }

    pub async fn go_forward(&mut self) -> bool {
        let Some(next) = self.forward_stack.pop() else {
            return false;
        };
        self.back_stack.push(self.cwd.clone());
        self.cwd = next;
        self.selected.clear();
        self.cursor_index = 0;
        self.refresh().await;
        true
    }

    pub async fn go_parent(&mut self) -> bool {
        let Some(parent) = self.cwd.parent().map(Path::to_path_buf) else {
            return false;
        };
        self.navigate_to(parent).await;
        true
    }

    pub fn toggle_select(&mut self, index: usize) {
        if let Some(entry) = self.entries.get(index) {
            if !self.selected.remove(&entry.path) {
                self.selected.insert(entry.path.clone());
            }
            self.cursor_index = index;
        }
    }

    pub fn select_range(&mut self, to_index: usize) {
        if self.entries.is_empty() {
            return;
        }
        let lo = self.cursor_index.min(to_index).min(self.entries.len() - 1);
        let hi = self.cursor_index.max(to_index).min(self.entries.len() - 1);
        for i in lo..=hi {
            self.selected.insert(self.entries[i].path.clone());
        }
        self.cursor_index = to_index.min(self.entries.len() - 1);
    }

    pub fn select_all(&mut self) {
        for entry in &self.entries {
            self.selected.insert(entry.path.clone());
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
    }

    pub fn focused_entry(&self) -> Option<&FileEntry> {
        self.entries.get(self.cursor_index)
    }

    pub fn breadcrumbs(&self) -> Vec<BreadcrumbSegment> {
        let mut segs = Vec::new();
        let mut accum = PathBuf::new();
        for comp in self.cwd.components() {
            accum.push(comp.as_os_str());
            let label = match comp {
                std::path::Component::RootDir => "/".to_string(),
                other => other.as_os_str().to_string_lossy().to_string(),
            };
            segs.push(BreadcrumbSegment {
                label,
                path: accum.clone(),
            });
        }
        segs
    }
}

/// Multi-tab + optional split dual-pane file browser controller.
#[derive(Debug)]
pub struct FileTabManager {
    pub tabs: Vec<FileTab>,
    pub active_tab: usize,
    pub dual_pane: bool,
    pub secondary_tab: Option<FileTab>,
    next_id: u64,
}

impl FileTabManager {
    pub fn new(start_dir: PathBuf) -> Self {
        Self {
            tabs: vec![FileTab::new(1, start_dir)],
            active_tab: 0,
            dual_pane: false,
            secondary_tab: None,
            next_id: 2,
        }
    }

    pub fn open_tab(&mut self, dir: PathBuf) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(FileTab::new(id, dir));
        self.active_tab = self.tabs.len() - 1;
        id
    }

    pub fn close_tab(&mut self, index: usize) -> bool {
        if self.tabs.len() <= 1 || index >= self.tabs.len() {
            return false;
        }
        self.tabs.remove(index);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        true
    }

    pub fn active(&self) -> &FileTab {
        &self.tabs[self.active_tab]
    }

    pub fn active_mut(&mut self) -> &mut FileTab {
        &mut self.tabs[self.active_tab]
    }

    pub fn toggle_dual_pane(&mut self) {
        self.dual_pane = !self.dual_pane;
        if self.dual_pane && self.secondary_tab.is_none() {
            let id = self.next_id;
            self.next_id += 1;
            let cwd = self.active().cwd.clone();
            self.secondary_tab = Some(FileTab::new(id, cwd));
        }
    }
}
