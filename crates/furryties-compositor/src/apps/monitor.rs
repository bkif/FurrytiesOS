//! Real live Linux system monitor (`furryties-monitor`) reading `/proc/stat`,
//! `/proc/meminfo`, `/proc/uptime`, `/proc/loadavg`, and top processes from
//! `/proc/<pid>/{comm,status}` with non-blocking 1-second refresh and live gauge bars.

use crate::apps::{clip_chars, point_in_rect, AppCommand, AppTheme, InteractiveApp};
use crate::drm_blitter::Xrgb8888Canvas;
use crate::input::evdev::{KEY_DOWN, KEY_PAGEDOWN, KEY_PAGEUP, KEY_UP};
use crate::input::keybinds::Modifiers;
use furryties_ui::math::Rect;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct ProcessEntry {
    pub pid: u32,
    pub comm: String,
    pub rss_kib: u64,
}

#[derive(Debug, Clone, Default)]
struct CpuTimes {
    total: u64,
    idle: u64,
}

/// Interactive live system monitor app backed by Linux `/proc`.
pub struct MonitorApp {
    pub cpu_pct: f32,
    pub core_pcts: Vec<f32>,
    pub cpu_history: VecDeque<f32>,
    pub mem_used_mib: u64,
    pub mem_total_mib: u64,
    pub swap_used_mib: u64,
    pub swap_total_mib: u64,
    pub uptime_secs: u64,
    pub load_avg: String,
    pub processes: Vec<ProcessEntry>,
    pub scroll: usize,
    prev_total_cpu: Option<CpuTimes>,
    prev_cores: Vec<CpuTimes>,
    last_refresh: Instant,
}

impl MonitorApp {
    pub fn new() -> Self {
        let mut app = Self {
            cpu_pct: 0.0,
            core_pcts: Vec::new(),
            cpu_history: VecDeque::with_capacity(48),
            mem_used_mib: 0,
            mem_total_mib: 0,
            swap_used_mib: 0,
            swap_total_mib: 0,
            uptime_secs: 0,
            load_avg: "0.00 0.00 0.00".into(),
            processes: Vec::new(),
            scroll: 0,
            prev_total_cpu: None,
            prev_cores: Vec::new(),
            last_refresh: Instant::now()
                .checked_sub(Duration::from_secs(5))
                .unwrap_or_else(Instant::now),
        };
        app.refresh();
        app
    }

    /// Samples `/proc/stat`, `/proc/meminfo`, `/proc/uptime`, `/proc/loadavg`, and `/proc/<pid>`.
    pub fn refresh(&mut self) {
        self.last_refresh = Instant::now();
        self.sample_cpu();
        self.sample_mem();
        self.sample_uptime_and_load();
        self.sample_processes();
    }

    fn sample_cpu(&mut self) {
        let Ok(stat) = std::fs::read_to_string("/proc/stat") else {
            return;
        };
        let mut core_idx = 0usize;
        let mut new_core_pcts = Vec::new();
        for line in stat.lines() {
            if let Some(rest) = line.strip_prefix("cpu ") {
                if let Some(cur) = parse_cpu_times(rest) {
                    if let Some(ref prev) = self.prev_total_cpu {
                        self.cpu_pct = cpu_delta_pct(prev, &cur);
                    }
                    self.prev_total_cpu = Some(cur);
                    self.cpu_history.push_back(self.cpu_pct);
                    while self.cpu_history.len() > 40 {
                        self.cpu_history.pop_front();
                    }
                }
            } else if line.starts_with("cpu") {
                let mut parts = line.splitn(2, ' ');
                let _label = parts.next();
                if let Some(rest) = parts.next() {
                    if let Some(cur) = parse_cpu_times(rest) {
                        let pct = if let Some(prev) = self.prev_cores.get(core_idx) {
                            cpu_delta_pct(prev, &cur)
                        } else {
                            0.0
                        };
                        if core_idx < self.prev_cores.len() {
                            self.prev_cores[core_idx] = cur;
                        } else {
                            self.prev_cores.push(cur);
                        }
                        new_core_pcts.push(pct);
                        core_idx += 1;
                    }
                }
            } else {
                break;
            }
        }
        if !new_core_pcts.is_empty() {
            self.core_pcts = new_core_pcts;
        }
    }

    fn sample_mem(&mut self) {
        let Ok(info) = std::fs::read_to_string("/proc/meminfo") else {
            return;
        };
        let mut mem_total = 0u64;
        let mut mem_avail = 0u64;
        let mut swap_total = 0u64;
        let mut swap_free = 0u64;
        for line in info.lines() {
            if let Some(v) = parse_meminfo_kib(line, "MemTotal:") {
                mem_total = v;
            } else if let Some(v) = parse_meminfo_kib(line, "MemAvailable:") {
                mem_avail = v;
            } else if let Some(v) = parse_meminfo_kib(line, "SwapTotal:") {
                swap_total = v;
            } else if let Some(v) = parse_meminfo_kib(line, "SwapFree:") {
                swap_free = v;
            }
        }
        self.mem_total_mib = mem_total / 1024;
        self.mem_used_mib = mem_total.saturating_sub(mem_avail) / 1024;
        self.swap_total_mib = swap_total / 1024;
        self.swap_used_mib = swap_total.saturating_sub(swap_free) / 1024;
    }

    fn sample_uptime_and_load(&mut self) {
        if let Ok(raw) = std::fs::read_to_string("/proc/uptime") {
            if let Some(secs) = raw.split_whitespace().next().and_then(|s| s.parse::<f64>().ok()) {
                self.uptime_secs = secs.max(0.0) as u64;
            }
        }
        if let Ok(raw) = std::fs::read_to_string("/proc/loadavg") {
            let parts: Vec<&str> = raw.split_whitespace().take(3).collect();
            if parts.len() == 3 {
                self.load_avg = parts.join(" ");
            }
        }
    }

    fn sample_processes(&mut self) {
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return;
        };
        let mut procs = Vec::new();
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let Some(pid) = fname.to_str().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            let dir = entry.path();
            let Ok(comm_raw) = std::fs::read_to_string(dir.join("comm")) else {
                continue;
            };
            let comm = comm_raw.trim().to_string();
            if comm.is_empty() {
                continue;
            }
            let mut rss_kib = 0u64;
            if let Ok(status) = std::fs::read_to_string(dir.join("status")) {
                for line in status.lines() {
                    if let Some(v) = parse_meminfo_kib(line, "VmRSS:") {
                        rss_kib = v;
                        break;
                    }
                }
            }
            procs.push(ProcessEntry { pid, comm, rss_kib });
        }
        procs.sort_by(|a, b| b.rss_kib.cmp(&a.rss_kib).then_with(|| a.pid.cmp(&b.pid)));
        procs.truncate(64);
        self.processes = procs;
        if self.scroll >= self.processes.len() {
            self.scroll = self.processes.len().saturating_sub(1);
        }
    }

    fn refresh_button_rect(rect: Rect) -> Rect {
        Rect::new(rect.x + rect.width - 82.0, rect.y + 6.0, 72.0, 20.0)
    }
}

impl Default for MonitorApp {
    fn default() -> Self {
        Self::new()
    }
}

impl InteractiveApp for MonitorApp {
    fn app_id(&self) -> &str {
        "furryties-monitor"
    }

    fn title(&self) -> String {
        format!("Furryties Monitor - CPU {:02.0}%", self.cpu_pct)
    }

    fn render(&self, canvas: &mut Xrgb8888Canvas<'_>, rect: Rect, theme: &AppTheme) {
        canvas.fill_rect_alpha(rect, [0.05, 0.06, 0.10, 0.92]);
        let accent_f = [
            theme.accent_rgb[0] as f32 / 255.0,
            theme.accent_rgb[1] as f32 / 255.0,
            theme.accent_rgb[2] as f32 / 255.0,
        ];

        // Header strip with uptime, loadavg, and Refresh button
        let hdr = Rect::new(rect.x, rect.y, rect.width, 32.0);
        canvas.fill_rect_alpha(hdr, [0.09, 0.10, 0.16, 0.88]);
        let hrs = self.uptime_secs / 3600;
        let mins = (self.uptime_secs % 3600) / 60;
        let secs = self.uptime_secs % 60;
        let summary = format!(
            "UPTIME {:02}:{:02}:{:02}   LOAD {}   PROCS {}",
            hrs,
            mins,
            secs,
            self.load_avg,
            self.processes.len()
        );
        let max_sum = ((rect.width - 104.0).max(16.0) / 6.0) as usize;
        canvas.draw_text_5x7_clipped(
            (rect.x + 10.0) as i32,
            (rect.y + 12.0) as i32,
            &clip_chars(&summary, max_sum),
            1,
            [232, 238, 250],
            hdr,
        );
        let rbtn = Self::refresh_button_rect(rect);
        canvas.blend_rounded_glass_rect(rbtn, 6.0, [accent_f[0], accent_f[1], accent_f[2], 0.45], [1.0, 1.0, 1.0, 0.30]);
        canvas.draw_text_5x7_clipped(
            (rbtn.x + 12.0) as i32,
            (rbtn.y + 6.0) as i32,
            "REFRESH",
            1,
            [248, 250, 255],
            rbtn,
        );

        // CPU & Memory gauge cards side by side
        let card_y = rect.y + 40.0;
        let card_h = 84.0f32;
        let half_w = ((rect.width - 28.0) * 0.5).max(80.0);

        let cpu_card = Rect::new(rect.x + 10.0, card_y, half_w, card_h);
        canvas.blend_rounded_glass_rect(cpu_card, 10.0, [0.09, 0.11, 0.17, 0.86], theme.glass_rim);
        canvas.draw_text_5x7_clipped(
            (cpu_card.x + 10.0) as i32,
            (cpu_card.y + 10.0) as i32,
            &format!("CPU USAGE  {:04.1}%", self.cpu_pct),
            1,
            theme.accent_rgb,
            cpu_card,
        );
        draw_progress_bar(
            canvas,
            Rect::new(cpu_card.x + 10.0, cpu_card.y + 26.0, (cpu_card.width - 20.0).max(16.0), 12.0),
            self.cpu_pct / 100.0,
            [accent_f[0], accent_f[1], accent_f[2], 0.90],
        );
        // Core summary strip
        let cores_text: String = self
            .core_pcts
            .iter()
            .take(4)
            .enumerate()
            .map(|(i, p)| format!("C{}:{:02.0}%", i, p))
            .collect::<Vec<_>>()
            .join(" ");
        let max_core_chars = ((cpu_card.width - 20.0).max(8.0) / 6.0) as usize;
        canvas.draw_text_5x7_clipped(
            (cpu_card.x + 10.0) as i32,
            (cpu_card.y + 48.0) as i32,
            &clip_chars(&cores_text, max_core_chars),
            1,
            [188, 200, 224],
            cpu_card,
        );

        // Mini sparkline bars for CPU history
        let spark_w = (cpu_card.width - 20.0).max(16.0);
        if !self.cpu_history.is_empty() {
            let bar_w = (spark_w / (self.cpu_history.len().max(1) as f32)).clamp(2.0, 6.0);
            for (i, &pct) in self.cpu_history.iter().enumerate() {
                let bh = (pct / 100.0 * 16.0).clamp(1.0, 16.0);
                let bx = cpu_card.x + 10.0 + (i as f32) * bar_w;
                if bx + bar_w > cpu_card.x + cpu_card.width - 8.0 {
                    break;
                }
                canvas.fill_rect_alpha(
                    Rect::new(bx, cpu_card.y + card_h - 6.0 - bh, (bar_w - 1.0).max(1.0), bh),
                    [accent_f[0], accent_f[1], accent_f[2], 0.72],
                );
            }
        }

        let mem_card = Rect::new(rect.x + 18.0 + half_w, card_y, half_w, card_h);
        canvas.blend_rounded_glass_rect(mem_card, 10.0, [0.09, 0.11, 0.17, 0.86], theme.glass_rim);
        let mem_frac = if self.mem_total_mib > 0 {
            self.mem_used_mib as f32 / self.mem_total_mib as f32
        } else {
            0.0
        };
        canvas.draw_text_5x7_clipped(
            (mem_card.x + 10.0) as i32,
            (mem_card.y + 10.0) as i32,
            &format!("RAM  {} / {} MiB", self.mem_used_mib, self.mem_total_mib),
            1,
            [148, 226, 213],
            mem_card,
        );
        draw_progress_bar(
            canvas,
            Rect::new(mem_card.x + 10.0, mem_card.y + 26.0, (mem_card.width - 20.0).max(16.0), 12.0),
            mem_frac,
            [0.48, 0.86, 0.80, 0.90],
        );
        let swap_frac = if self.swap_total_mib > 0 {
            self.swap_used_mib as f32 / self.swap_total_mib as f32
        } else {
            0.0
        };
        canvas.draw_text_5x7_clipped(
            (mem_card.x + 10.0) as i32,
            (mem_card.y + 46.0) as i32,
            &format!("SWAP {} / {} MiB", self.swap_used_mib, self.swap_total_mib),
            1,
            [249, 226, 175],
            mem_card,
        );
        draw_progress_bar(
            canvas,
            Rect::new(mem_card.x + 10.0, mem_card.y + 62.0, (mem_card.width - 20.0).max(16.0), 10.0),
            swap_frac,
            [0.96, 0.78, 0.48, 0.85],
        );

        // Top Processes table
        let tbl_top = card_y + card_h + 12.0;
        let tbl_h = (rect.y + rect.height - tbl_top - 24.0).max(40.0);
        let tbl_rect = Rect::new(rect.x + 10.0, tbl_top, (rect.width - 20.0).max(40.0), tbl_h);
        canvas.blend_rounded_glass_rect(tbl_rect, 10.0, [0.07, 0.08, 0.13, 0.88], [1.0, 1.0, 1.0, 0.16]);

        canvas.draw_text_5x7_clipped(
            (tbl_rect.x + 10.0) as i32,
            (tbl_rect.y + 8.0) as i32,
            "PID     PROCESS                           RSS",
            1,
            theme.accent_rgb,
            tbl_rect,
        );

        let row_h = 18.0f32;
        let rows_avail = ((tbl_rect.height - 26.0) / row_h).floor().max(1.0) as usize;
        let start = self.scroll.min(self.processes.len());
        let end = (start + rows_avail).min(self.processes.len());

        for (i, proc_entry) in self.processes[start..end].iter().enumerate() {
            let ry = tbl_rect.y + 24.0 + (i as f32) * row_h;
            let rr = Rect::new(tbl_rect.x + 6.0, ry, tbl_rect.width - 12.0, row_h - 1.0);
            if i % 2 == 1 {
                canvas.fill_rect_alpha(rr, [1.0, 1.0, 1.0, 0.03]);
            }
            let line = format!(
                "{:<7} {:<32} {:>6.1} MiB",
                proc_entry.pid,
                clip_chars(&proc_entry.comm, 31),
                proc_entry.rss_kib as f64 / 1024.0
            );
            let max_c = ((rr.width - 8.0).max(8.0) / 6.0) as usize;
            canvas.draw_text_5x7_clipped(
                (rr.x + 4.0) as i32,
                (rr.y + 5.0) as i32,
                &clip_chars(&line, max_c),
                1,
                [226, 232, 246],
                rr,
            );
        }

        // Footer
        let footer = Rect::new(rect.x, rect.y + rect.height - 20.0, rect.width, 20.0);
        canvas.fill_rect_alpha(footer, [0.09, 0.10, 0.16, 0.90]);
        canvas.draw_text_5x7_clipped(
            (footer.x + 8.0) as i32,
            (footer.y + 6.0) as i32,
            "LIVE /PROC REFRESH (1S)  |  UP/DOWN SCROLL  R REFRESH  SUPER+Q CLOSE",
            1,
            [170, 182, 210],
            footer,
        );
    }

    fn handle_key(&mut self, key: u16, _mods: Modifiers, ch: Option<char>) -> AppCommand {
        match key {
            KEY_UP => self.scroll = self.scroll.saturating_sub(1),
            KEY_DOWN => {
                if self.scroll + 1 < self.processes.len() {
                    self.scroll += 1;
                }
            }
            KEY_PAGEUP => self.scroll = self.scroll.saturating_sub(8),
            KEY_PAGEDOWN => {
                if !self.processes.is_empty() {
                    self.scroll = (self.scroll + 8).min(self.processes.len() - 1);
                }
            }
            _ => {
                if matches!(ch, Some('r' | 'R')) {
                    self.refresh();
                }
            }
        }
        AppCommand::None
    }

    fn handle_click(&mut self, x: f32, y: f32, rect: Rect) -> AppCommand {
        if point_in_rect(Self::refresh_button_rect(rect), x, y) {
            self.refresh();
            return AppCommand::Toast("MONITOR REFRESHED".into());
        }
        AppCommand::None
    }

    fn tick(&mut self) -> bool {
        if self.last_refresh.elapsed() >= Duration::from_secs(1) {
            self.refresh();
            return true;
        }
        false
    }
}

fn draw_progress_bar(canvas: &mut Xrgb8888Canvas<'_>, rect: Rect, frac: f32, fill_rgba: [f32; 4]) {
    canvas.blend_rounded_glass_rect(rect, 5.0, [1.0, 1.0, 1.0, 0.10], [1.0, 1.0, 1.0, 0.18]);
    let w = (rect.width * frac.clamp(0.0, 1.0)).max(2.0);
    if frac > 0.005 {
        canvas.blend_rounded_glass_rect(
            Rect::new(rect.x, rect.y, w, rect.height),
            5.0,
            fill_rgba,
            [1.0, 1.0, 1.0, 0.24],
        );
    }
}

fn parse_cpu_times(rest: &str) -> Option<CpuTimes> {
    let nums: Vec<u64> = rest
        .split_whitespace()
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let idle = nums[3].saturating_add(nums.get(4).copied().unwrap_or(0));
    let total: u64 = nums.iter().copied().sum();
    Some(CpuTimes { total, idle })
}

fn cpu_delta_pct(prev: &CpuTimes, cur: &CpuTimes) -> f32 {
    let dt = cur.total.saturating_sub(prev.total);
    let di = cur.idle.saturating_sub(prev.idle);
    if dt == 0 {
        0.0
    } else {
        ((dt.saturating_sub(di)) as f32 / dt as f32 * 100.0).clamp(0.0, 100.0)
    }
}

fn parse_meminfo_kib(line: &str, prefix: &str) -> Option<u64> {
    line.strip_prefix(prefix)?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()
}
