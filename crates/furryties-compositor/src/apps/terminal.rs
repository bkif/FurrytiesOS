//! Real interactive Linux PTY terminal (`furryties-term`) spawning `/bin/bash -l`
//! over `posix_openpt` / `grantpt` / `unlockpt` / `fork`, draining PTY output
//! non-blockingly via a background reader thread + `mpsc::channel`, parsing ANSI
//! SGR colors & cursor control sequences, and forwarding keyboard input + control
//! codes (`Enter`, `Backspace`, `Tab`, `Ctrl+C`, `Ctrl+D`, arrows) directly to the PTY.

use crate::apps::{clip_chars, AppCommand, AppTheme, InteractiveApp};
use crate::drm_blitter::Xrgb8888Canvas;
use crate::input::evdev::{
    KEY_BACKSPACE, KEY_DELETE, KEY_DOWN, KEY_END, KEY_ENTER, KEY_ESC, KEY_HOME, KEY_KPENTER,
    KEY_LEFT, KEY_PAGEDOWN, KEY_PAGEUP, KEY_RIGHT, KEY_TAB, KEY_UP,
};
use crate::input::keybinds::Modifiers;
use furryties_ui::math::Rect;
use std::collections::VecDeque;
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "linux")]
use std::sync::mpsc::{self, Receiver};
#[cfg(target_os = "linux")]
use std::sync::Arc;
#[cfg(target_os = "linux")]
use std::thread::JoinHandle;

const DEFAULT_FG: [u8; 3] = [232, 236, 246];
const MAX_SCROLLBACK: usize = 600;

/// Builds the complete `KEY=VALUE` environment passed to interactive PTY shells so
/// GUI applications (`firefox`, `steam`, Qt/GTK/Electron apps) launched from
/// `furryties-term` never lose `WAYLAND_DISPLAY`, `DISPLAY`, `XDG_RUNTIME_DIR`,
/// D-Bus session addressing, or VM software-GL fallback settings.
pub fn collect_pty_env_entries() -> Vec<String> {
    let home_val = std::env::var("HOME").unwrap_or_else(|_| "/root".into());
    let path_val = std::env::var("PATH")
        .unwrap_or_else(|_| "/usr/local/sbin:/usr/local/bin:/usr/bin:/bin".into());
    let user_val = std::env::var("USER").unwrap_or_else(|_| "furryties".into());
    let lang_val = std::env::var("LANG").unwrap_or_else(|_| "fr_CH.UTF-8".into());
    let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| {
        #[cfg(target_os = "linux")]
        {
            format!("/run/user/{}", unsafe { libc::geteuid() })
        }
        #[cfg(not(target_os = "linux"))]
        {
            "/run/user/1000".to_string()
        }
    });
    let wayland_display =
        std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".to_string());
    let x11_display = std::env::var("DISPLAY").unwrap_or_else(|_| ":0".to_string());
    let current_desktop =
        std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "Furryties".to_string());
    let session_desktop =
        std::env::var("XDG_SESSION_DESKTOP").unwrap_or_else(|_| "furryties".to_string());
    let xkb_layout = std::env::var("XKB_DEFAULT_LAYOUT").unwrap_or_else(|_| "ch".to_string());
    let xkb_variant = std::env::var("XKB_DEFAULT_VARIANT").unwrap_or_else(|_| "fr".to_string());

    let mut entries = vec![
        "TERM=xterm-256color".to_string(),
        "COLORTERM=truecolor".to_string(),
        "PS1=\\u@\\h:\\w\\$ ".to_string(),
        format!("HOME={home_val}"),
        format!("PATH={path_val}"),
        format!("USER={user_val}"),
        format!("LANG={lang_val}"),
        format!("XDG_RUNTIME_DIR={runtime_dir}"),
        format!("WAYLAND_DISPLAY={wayland_display}"),
        format!("DISPLAY={x11_display}"),
        "XDG_SESSION_TYPE=wayland".to_string(),
        format!("XDG_CURRENT_DESKTOP={current_desktop}"),
        format!("XDG_SESSION_DESKTOP={session_desktop}"),
        "MOZ_ENABLE_WAYLAND=1".to_string(),
        "GDK_BACKEND=wayland,x11,*".to_string(),
        "QT_QPA_PLATFORM=wayland;xcb".to_string(),
        "QT_WAYLAND_DISABLE_WINDOWDECORATION=1".to_string(),
        "SDL_VIDEODRIVER=wayland".to_string(),
        "CLUTTER_BACKEND=wayland".to_string(),
        "ELECTRON_OZONE_PLATFORM_HINT=auto".to_string(),
        format!("XKB_DEFAULT_LAYOUT={xkb_layout}"),
        format!("XKB_DEFAULT_VARIANT={xkb_variant}"),
    ];

    if let Ok(bus) = std::env::var("DBUS_SESSION_BUS_ADDRESS") {
        if !bus.is_empty() {
            entries.push(format!("DBUS_SESSION_BUS_ADDRESS={bus}"));
        }
    } else {
        let candidate_bus = format!("{runtime_dir}/bus");
        if std::path::Path::new(&candidate_bus).exists() {
            entries.push(format!("DBUS_SESSION_BUS_ADDRESS=unix:path={candidate_bus}"));
        }
    }

    for optional_key in [
        "LIBGL_ALWAYS_SOFTWARE",
        "WLR_NO_HARDWARE_CURSORS",
        "WLR_RENDERER_ALLOW_SOFTWARE",
        "GALLIUM_DRIVER",
        "FURRYTIES_COMPOSITOR_SOCK",
        "FURRYTIES_DAEMON_SOCK",
    ] {
        if let Ok(val) = std::env::var(optional_key) {
            if !val.is_empty() {
                entries.push(format!("{optional_key}={val}"));
            }
        }
    }

    entries
}

/// Single character cell with foreground RGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermCell {
    pub ch: char,
    pub fg: [u8; 3],
}

impl Default for TermCell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: DEFAULT_FG,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnsiState {
    Normal,
    Esc,
    Csi,
    Osc,
    OscEsc,
}

/// Pure, unit-testable ANSI terminal emulator screen & scrollback ring buffer.
#[derive(Debug, Clone)]
pub struct TerminalBuffer {
    pub cols: usize,
    pub rows: usize,
    pub scrollback: VecDeque<Vec<TermCell>>,
    pub screen: Vec<Vec<TermCell>>,
    pub cur_row: usize,
    pub cur_col: usize,
    pub scroll_offset: usize,
    cur_fg: [u8; 3],
    bold: bool,
    ansi_state: AnsiState,
    csi_buf: String,
    osc_buf: String,
    pub osc_title: Option<String>,
}

impl TerminalBuffer {
    pub fn new(cols: usize, rows: usize) -> Self {
        let c = cols.max(20);
        let r = rows.max(6);
        Self {
            cols: c,
            rows: r,
            scrollback: VecDeque::with_capacity(128),
            screen: vec![vec![TermCell::default(); c]; r],
            cur_row: 0,
            cur_col: 0,
            scroll_offset: 0,
            cur_fg: DEFAULT_FG,
            bold: false,
            ansi_state: AnsiState::Normal,
            csi_buf: String::new(),
            osc_buf: String::new(),
            osc_title: None,
        }
    }

    /// Feeds raw UTF-8/ANSI bytes from the PTY into the terminal screen buffer.
    pub fn feed_bytes(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        for ch in text.chars() {
            self.feed_char(ch);
        }
    }

    fn feed_char(&mut self, ch: char) {
        match self.ansi_state {
            AnsiState::Normal => match ch {
                '\x1b' => self.ansi_state = AnsiState::Esc,
                '\r' => self.cur_col = 0,
                '\n' => self.line_feed(),
                '\x08' => {
                    if self.cur_col > 0 {
                        self.cur_col -= 1;
                    }
                }
                '\t' => {
                    let next_tab = ((self.cur_col / 8) + 1) * 8;
                    self.cur_col = next_tab.min(self.cols.saturating_sub(1));
                }
                '\x07' => {}
                c if !c.is_control() => self.put_char(c),
                _ => {}
            },
            AnsiState::Esc => match ch {
                '[' => {
                    self.csi_buf.clear();
                    self.ansi_state = AnsiState::Csi;
                }
                ']' => {
                    self.osc_buf.clear();
                    self.ansi_state = AnsiState::Osc;
                }
                '(' | ')' => {
                    // Charset designator — consume silently
                    self.ansi_state = AnsiState::Normal;
                }
                'c' => {
                    self.clear_screen();
                    self.ansi_state = AnsiState::Normal;
                }
                _ => self.ansi_state = AnsiState::Normal,
            },
            AnsiState::Csi => {
                if ('@'..='~').contains(&ch) {
                    let seq = std::mem::take(&mut self.csi_buf);
                    self.exec_csi(&seq, ch);
                    self.ansi_state = AnsiState::Normal;
                } else if self.csi_buf.len() < 48 {
                    self.csi_buf.push(ch);
                } else {
                    self.csi_buf.clear();
                    self.ansi_state = AnsiState::Normal;
                }
            }
            AnsiState::Osc => match ch {
                '\x07' => {
                    self.finish_osc();
                    self.ansi_state = AnsiState::Normal;
                }
                '\x1b' => self.ansi_state = AnsiState::OscEsc,
                c => {
                    if self.osc_buf.len() < 160 {
                        self.osc_buf.push(c);
                    }
                }
            },
            AnsiState::OscEsc => {
                if ch == '\\' {
                    self.finish_osc();
                }
                self.ansi_state = AnsiState::Normal;
            }
        }
    }

    fn finish_osc(&mut self) {
        let raw = std::mem::take(&mut self.osc_buf);
        if let Some((code, title)) = raw.split_once(';') {
            if matches!(code, "0" | "2") && !title.trim().is_empty() {
                self.osc_title = Some(title.trim().to_string());
            }
        }
    }

    fn put_char(&mut self, ch: char) {
        self.scroll_offset = 0;
        if self.cur_col >= self.cols {
            self.cur_col = 0;
            self.line_feed();
        }
        if self.cur_row < self.rows && self.cur_col < self.cols {
            self.screen[self.cur_row][self.cur_col] = TermCell {
                ch,
                fg: self.cur_fg,
            };
            self.cur_col += 1;
        }
    }

    fn line_feed(&mut self) {
        self.scroll_offset = 0;
        if self.cur_row + 1 < self.rows {
            self.cur_row += 1;
        } else {
            let top = self.screen.remove(0);
            self.scrollback.push_back(top);
            while self.scrollback.len() > MAX_SCROLLBACK {
                self.scrollback.pop_front();
            }
            self.screen.push(vec![TermCell::default(); self.cols]);
        }
    }

    fn clear_screen(&mut self) {
        for row in &mut self.screen {
            for cell in row {
                *cell = TermCell::default();
            }
        }
        self.cur_row = 0;
        self.cur_col = 0;
    }

    fn exec_csi(&mut self, params: &str, final_ch: char) {
        // Ignore private mode sequences like `?2004h`, `?25l`, `?1049h`
        if params.starts_with('?') || params.starts_with('>') {
            return;
        }
        let nums: Vec<usize> = params
            .split(';')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<usize>().ok())
            .collect();

        match final_ch {
            'm' => self.apply_sgr(&nums),
            'J' => match nums.first().copied().unwrap_or(0) {
                2 | 3 => self.clear_screen(),
                0 => {
                    for c in self.cur_col..self.cols {
                        self.screen[self.cur_row][c] = TermCell::default();
                    }
                    for r in (self.cur_row + 1)..self.rows {
                        for cell in &mut self.screen[r] {
                            *cell = TermCell::default();
                        }
                    }
                }
                _ => {}
            },
            'K' => match nums.first().copied().unwrap_or(0) {
                0 => {
                    for c in self.cur_col..self.cols {
                        self.screen[self.cur_row][c] = TermCell::default();
                    }
                }
                1 => {
                    let end = self.cur_col.min(self.cols);
                    for c in 0..end {
                        self.screen[self.cur_row][c] = TermCell::default();
                    }
                }
                2 => {
                    for cell in &mut self.screen[self.cur_row] {
                        *cell = TermCell::default();
                    }
                }
                _ => {}
            },
            'H' | 'f' => {
                let row = nums.first().copied().unwrap_or(1).saturating_sub(1);
                let col = nums.get(1).copied().unwrap_or(1).saturating_sub(1);
                self.cur_row = row.min(self.rows.saturating_sub(1));
                self.cur_col = col.min(self.cols.saturating_sub(1));
            }
            'A' => {
                let n = nums.first().copied().unwrap_or(1).max(1);
                self.cur_row = self.cur_row.saturating_sub(n);
            }
            'B' => {
                let n = nums.first().copied().unwrap_or(1).max(1);
                self.cur_row = (self.cur_row + n).min(self.rows.saturating_sub(1));
            }
            'C' => {
                let n = nums.first().copied().unwrap_or(1).max(1);
                self.cur_col = (self.cur_col + n).min(self.cols.saturating_sub(1));
            }
            'D' => {
                let n = nums.first().copied().unwrap_or(1).max(1);
                self.cur_col = self.cur_col.saturating_sub(n);
            }
            'G' => {
                let col = nums.first().copied().unwrap_or(1).saturating_sub(1);
                self.cur_col = col.min(self.cols.saturating_sub(1));
            }
            _ => {}
        }
    }

    fn apply_sgr(&mut self, codes: &[usize]) {
        if codes.is_empty() {
            self.cur_fg = DEFAULT_FG;
            self.bold = false;
            return;
        }
        let mut i = 0;
        while i < codes.len() {
            match codes[i] {
                0 => {
                    self.cur_fg = DEFAULT_FG;
                    self.bold = false;
                }
                1 => self.bold = true,
                22 => self.bold = false,
                30 => self.cur_fg = [110, 118, 138],
                31 => self.cur_fg = [243, 139, 168],
                32 => self.cur_fg = [166, 227, 161],
                33 => self.cur_fg = [249, 226, 175],
                34 => self.cur_fg = [137, 180, 250],
                35 => self.cur_fg = [245, 194, 231],
                36 => self.cur_fg = [148, 226, 213],
                37 => self.cur_fg = DEFAULT_FG,
                39 => self.cur_fg = DEFAULT_FG,
                90 => self.cur_fg = [148, 156, 178],
                91 => self.cur_fg = [255, 158, 184],
                92 => self.cur_fg = [180, 245, 178],
                93 => self.cur_fg = [255, 236, 180],
                94 => self.cur_fg = [162, 200, 255],
                95 => self.cur_fg = [255, 205, 242],
                96 => self.cur_fg = [168, 242, 232],
                97 => self.cur_fg = [250, 252, 255],
                38 if i + 4 < codes.len() && codes[i + 1] == 2 => {
                    self.cur_fg = [
                        codes[i + 2].min(255) as u8,
                        codes[i + 3].min(255) as u8,
                        codes[i + 4].min(255) as u8,
                    ];
                    i += 4;
                }
                38 if i + 2 < codes.len() && codes[i + 1] == 5 => {
                    let idx = codes[i + 2].min(255) as u8;
                    self.cur_fg = xterm256_to_rgb(idx);
                    i += 2;
                }
                _ => {}
            }
            i += 1;
        }
    }

    /// Returns trimmed text lines currently visible on the screen (useful for tests & rendering).
    pub fn visible_lines(&self, max_rows: usize) -> Vec<Vec<TermCell>> {
        let total = self.scrollback.len() + self.screen.len();
        let show = max_rows.min(total);
        let end = total.saturating_sub(self.scroll_offset);
        let start = end.saturating_sub(show);
        let mut out = Vec::with_capacity(show);
        for idx in start..end {
            if idx < self.scrollback.len() {
                out.push(self.scrollback[idx].clone());
            } else {
                out.push(self.screen[idx - self.scrollback.len()].clone());
            }
        }
        out
    }

    /// Concatenates the current screen text (trimmed per line) for assertions and inspection.
    pub fn screen_text(&self) -> String {
        self.screen
            .iter()
            .map(|row| {
                let s: String = row.iter().map(|c| c.ch).collect();
                s.trim_end().to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn xterm256_to_rgb(idx: u8) -> [u8; 3] {
    match idx {
        0..=15 => match idx % 8 {
            0 => [120, 128, 148],
            1 => [243, 139, 168],
            2 => [166, 227, 161],
            3 => [249, 226, 175],
            4 => [137, 180, 250],
            5 => [245, 194, 231],
            6 => [148, 226, 213],
            _ => DEFAULT_FG,
        },
        16..=231 => {
            let n = idx - 16;
            let r = (n / 36) * 51;
            let g = ((n / 6) % 6) * 51;
            let b = (n % 6) * 51;
            [r, g, b]
        }
        232..=255 => {
            let v = 8 + (idx - 232) * 10;
            [v, v, v]
        }
    }
}

/// Translates a compositor key event into raw PTY input byte sequence.
pub fn encode_key_for_pty(key: u16, mods: Modifiers, ch: Option<char>) -> Option<Vec<u8>> {
    if mods.ctrl {
        if let Some(c) = ch {
            let lower = c.to_ascii_lowercase();
            if lower.is_ascii_lowercase() {
                let ctrl_byte = (lower as u8) - b'a' + 1;
                return Some(vec![ctrl_byte]);
            }
        }
    }

    match key {
        KEY_ENTER | KEY_KPENTER => Some(vec![b'\r']),
        KEY_BACKSPACE => Some(vec![0x7f]),
        KEY_TAB => Some(vec![b'\t']),
        KEY_ESC => Some(vec![0x1b]),
        KEY_UP => Some(b"\x1b[A".to_vec()),
        KEY_DOWN => Some(b"\x1b[B".to_vec()),
        KEY_RIGHT => Some(b"\x1b[C".to_vec()),
        KEY_LEFT => Some(b"\x1b[D".to_vec()),
        KEY_HOME => Some(b"\x1b[H".to_vec()),
        KEY_END => Some(b"\x1b[F".to_vec()),
        KEY_DELETE => Some(b"\x1b[3~".to_vec()),
        KEY_PAGEUP => Some(b"\x1b[5~".to_vec()),
        KEY_PAGEDOWN => Some(b"\x1b[6~".to_vec()),
        _ => ch.map(|c| {
            let mut buf = [0u8; 4];
            c.encode_utf8(&mut buf).as_bytes().to_vec()
        }),
    }
}

// ---------------------------------------------------------------------------
// Live Linux PTY process handle (`posix_openpt` + `fork` + non-blocking reader)
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
struct LivePty {
    master_fd: i32,
    child_pid: libc::pid_t,
    rx: Receiver<Vec<u8>>,
    stop: Arc<AtomicBool>,
    reader_thread: Option<JoinHandle<()>>,
    exited: bool,
}

#[cfg(target_os = "linux")]
impl LivePty {
    fn spawn(cols: u16, rows: u16) -> Result<Self, String> {
        use std::ffi::{CStr, CString};
        use std::sync::Mutex;

        static PTSNAME_LOCK: Mutex<()> = Mutex::new(());

        // SAFETY: Standard POSIX PTY master allocation.
        let master_fd = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) };
        if master_fd < 0 {
            return Err(format!(
                "posix_openpt failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        // SAFETY: Valid `master_fd`.
        if unsafe { libc::grantpt(master_fd) } != 0 || unsafe { libc::unlockpt(master_fd) } != 0 {
            unsafe { libc::close(master_fd) };
            return Err(format!(
                "grantpt/unlockpt failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        let slave_path = {
            let _guard = PTSNAME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            // SAFETY: Protected by `PTSNAME_LOCK` and immediately copied to owned `CString`.
            let ptr = unsafe { libc::ptsname(master_fd) };
            if ptr.is_null() {
                unsafe { libc::close(master_fd) };
                return Err("ptsname returned null".into());
            }
            let s = unsafe { CStr::from_ptr(ptr) }.to_bytes().to_vec();
            CString::new(s).map_err(|_| "invalid slave pts name".to_string())?
        };

        let winsize = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // SAFETY: Valid `master_fd` and `winsize` pointer.
        unsafe {
            libc::ioctl(master_fd, libc::TIOCSWINSZ as _, &winsize);
        }

        // Prepare exec arguments and environment BEFORE fork() so child performs zero heap allocations.
        let bash_path = CString::new("/bin/bash").map_err(|_| "invalid bash path".to_string())?;
        let sh_path = CString::new("/bin/sh").map_err(|_| "invalid sh path".to_string())?;
        let login_flag = CString::new("-l").map_err(|_| "invalid login flag".to_string())?;
        let home_val = std::env::var("HOME").unwrap_or_else(|_| "/root".into());
        let env_entries = collect_pty_env_entries();
        let env_cstrings: Vec<CString> = env_entries
            .into_iter()
            .filter_map(|entry| CString::new(entry).ok())
            .collect();
        let mut envp: Vec<*const libc::c_char> =
            env_cstrings.iter().map(|c| c.as_ptr()).collect();
        envp.push(std::ptr::null());

        let bash_argv = [bash_path.as_ptr(), login_flag.as_ptr(), std::ptr::null()];
        let sh_argv = [sh_path.as_ptr(), std::ptr::null()];
        let home_cstr = CString::new(home_val).ok();

        // SAFETY: Child executes strictly async-signal-safe syscalls before execve/_exit.
        let pid = unsafe { libc::fork() };
        if pid < 0 {
            unsafe { libc::close(master_fd) };
            return Err(format!("fork failed: {}", std::io::Error::last_os_error()));
        }

        if pid == 0 {
            unsafe {
                libc::setsid();
                let slave_fd = libc::open(slave_path.as_ptr(), libc::O_RDWR);
                if slave_fd < 0 {
                    libc::_exit(126);
                }
                libc::ioctl(slave_fd, libc::TIOCSCTTY as _, 0 as libc::c_int);
                libc::dup2(slave_fd, 0);
                libc::dup2(slave_fd, 1);
                libc::dup2(slave_fd, 2);
                if slave_fd > 2 {
                    libc::close(slave_fd);
                }
                libc::close(master_fd);
                if let Some(ref hc) = home_cstr {
                    let _ = libc::chdir(hc.as_ptr());
                }
                libc::execve(bash_path.as_ptr(), bash_argv.as_ptr(), envp.as_ptr());
                libc::execve(sh_path.as_ptr(), sh_argv.as_ptr(), envp.as_ptr());
                libc::_exit(127);
            }
        }

        // Parent: set master_fd non-blocking for safe writes & spawn background poll/read thread.
        unsafe {
            let flags = libc::fcntl(master_fd, libc::F_GETFL);
            if flags >= 0 {
                libc::fcntl(master_fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
            }
        }

        let read_fd = unsafe { libc::fcntl(master_fd, libc::F_DUPFD_CLOEXEC, 3) };
        if read_fd < 0 {
            unsafe {
                libc::kill(pid, libc::SIGKILL);
                libc::waitpid(pid, std::ptr::null_mut(), 0);
                libc::close(master_fd);
            }
            return Err("failed to dup PTY master fd".into());
        }

        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);

        let reader_thread = std::thread::Builder::new()
            .name("furryties-pty-reader".into())
            .spawn(move || {
                let mut buf = [0u8; 4096];
                while !stop_bg.load(Ordering::Relaxed) {
                    let mut pfd = libc::pollfd {
                        fd: read_fd,
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    let ready = unsafe { libc::poll(&mut pfd, 1, 40) };
                    if ready < 0 {
                        let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
                        if err == libc::EINTR {
                            continue;
                        }
                        break;
                    }
                    if ready == 0 {
                        continue;
                    }
                    if (pfd.revents & libc::POLLIN) != 0 {
                        let n = unsafe {
                            libc::read(read_fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len())
                        };
                        if n > 0 {
                            if tx.send(buf[..n as usize].to_vec()).is_err() {
                                break;
                            }
                        } else if n == 0 {
                            break;
                        } else {
                            let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
                            if err == libc::EAGAIN || err == libc::EINTR {
                                continue;
                            }
                            break;
                        }
                    }
                    if (pfd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)) != 0 {
                        break;
                    }
                }
                unsafe {
                    libc::close(read_fd);
                }
            })
            .ok();

        Ok(Self {
            master_fd,
            child_pid: pid,
            rx,
            stop,
            reader_thread,
            exited: false,
        })
    }

    fn write_bytes(&self, bytes: &[u8]) {
        if self.master_fd < 0 || self.exited || bytes.is_empty() {
            return;
        }
        let mut written = 0;
        while written < bytes.len() {
            let n = unsafe {
                libc::write(
                    self.master_fd,
                    bytes[written..].as_ptr() as *const libc::c_void,
                    bytes.len() - written,
                )
            };
            if n > 0 {
                written += n as usize;
            } else {
                break;
            }
        }
    }

    fn drain_output(&mut self, buf: &mut TerminalBuffer) -> bool {
        let mut changed = false;
        while let Ok(chunk) = self.rx.try_recv() {
            buf.feed_bytes(&chunk);
            changed = true;
        }
        if !self.exited && self.child_pid > 0 {
            let mut status: libc::c_int = 0;
            let res = unsafe { libc::waitpid(self.child_pid, &mut status, libc::WNOHANG) };
            if res == self.child_pid {
                self.exited = true;
                buf.feed_bytes(b"\r\n[shell exited - press Enter to restart or Super+Q to close]\r\n");
                changed = true;
            }
        }
        changed
    }

    fn terminate(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if self.child_pid > 0 && !self.exited {
            unsafe {
                libc::kill(self.child_pid, libc::SIGHUP);
                libc::kill(self.child_pid, libc::SIGTERM);
                let mut status: libc::c_int = 0;
                for _ in 0..5 {
                    if libc::waitpid(self.child_pid, &mut status, libc::WNOHANG) == self.child_pid {
                        self.exited = true;
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                if !self.exited {
                    libc::kill(self.child_pid, libc::SIGKILL);
                    let _ = libc::waitpid(self.child_pid, &mut status, libc::WNOHANG);
                    self.exited = true;
                }
            }
        }
        if self.master_fd >= 0 {
            unsafe {
                libc::close(self.master_fd);
            }
            self.master_fd = -1;
        }
        if let Some(handle) = self.reader_thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for LivePty {
    fn drop(&mut self) {
        self.terminate();
    }
}

/// Interactive compositor terminal application backed by a real Linux PTY shell.
pub struct TerminalApp {
    app_id: String,
    base_title: String,
    pub buffer: TerminalBuffer,
    #[cfg(target_os = "linux")]
    pty: Option<LivePty>,
}

impl TerminalApp {
    pub fn new() -> Self {
        Self::new_with_app_id("furryties-term", "Furryties Terminal")
    }

    pub fn new_with_app_id(app_id: impl Into<String>, base_title: impl Into<String>) -> Self {
        #[allow(unused_mut)]
        let mut buffer = TerminalBuffer::new(96, 30);
        #[cfg(target_os = "linux")]
        let pty = match LivePty::spawn(96, 30) {
            Ok(p) => Some(p),
            Err(err) => {
                buffer.feed_bytes(format!("PTY initialization warning: {err}\r\n").as_bytes());
                None
            }
        };
        Self {
            app_id: app_id.into(),
            base_title: base_title.into(),
            buffer,
            #[cfg(target_os = "linux")]
            pty,
        }
    }

    /// Creates a headless in-memory terminal (no spawned shell) for deterministic unit tests.
    pub fn new_offline(cols: usize, rows: usize) -> Self {
        Self {
            app_id: "furryties-term".into(),
            base_title: "Furryties Terminal".into(),
            buffer: TerminalBuffer::new(cols, rows),
            #[cfg(target_os = "linux")]
            pty: None,
        }
    }

    #[allow(unused_variables)]
    pub fn write_input_bytes(&mut self, bytes: &[u8]) {
        #[cfg(target_os = "linux")]
        if let Some(ref pty) = self.pty {
            pty.write_bytes(bytes);
        }
    }
}

impl Default for TerminalApp {
    fn default() -> Self {
        Self::new()
    }
}

impl InteractiveApp for TerminalApp {
    fn app_id(&self) -> &str {
        &self.app_id
    }

    fn title(&self) -> String {
        if let Some(ref t) = self.buffer.osc_title {
            format!("{} - {}", self.base_title, clip_chars(t, 36))
        } else {
            self.base_title.clone()
        }
    }

    fn render(&self, canvas: &mut Xrgb8888Canvas<'_>, rect: Rect, theme: &AppTheme) {
        // Deep frosted obsidian terminal surface
        canvas.fill_rect_alpha(rect, [0.04, 0.05, 0.08, 0.94]);

        let footer_h = 20.0f32;
        let text_area = Rect::new(
            rect.x + 8.0,
            rect.y + 6.0,
            (rect.width - 16.0).max(12.0),
            (rect.height - footer_h - 10.0).max(12.0),
        );

        let cell_w = 6i32;
        let cell_h = 11i32;
        let max_cols = ((text_area.width as i32) / cell_w).max(1) as usize;
        let max_rows = ((text_area.height as i32) / cell_h).max(1) as usize;

        let visible = self.buffer.visible_lines(max_rows);
        for (row_idx, row) in visible.iter().enumerate() {
            let py = text_area.y as i32 + (row_idx as i32) * cell_h;
            let mut col = 0usize;
            while col < row.len().min(max_cols) {
                let fg = row[col].fg;
                let start = col;
                let mut run = String::new();
                while col < row.len().min(max_cols) && row[col].fg == fg {
                    run.push(row[col].ch);
                    col += 1;
                }
                if run.chars().any(|c| c != ' ') {
                    let px = text_area.x as i32 + (start as i32) * cell_w;
                    canvas.draw_text_5x7_clipped(px, py, &run, 1, fg, text_area);
                }
            }
        }

        // Draw cursor block when viewing live bottom screen
        if self.buffer.scroll_offset == 0 {
            let screen_top_in_visible = visible.len().saturating_sub(self.buffer.screen.len());
            let vis_row = screen_top_in_visible + self.buffer.cur_row;
            if vis_row < max_rows && self.buffer.cur_col < max_cols {
                let cx = text_area.x + (self.buffer.cur_col as f32) * (cell_w as f32);
                let cy = text_area.y + (vis_row as f32) * (cell_h as f32);
                canvas.fill_rect_alpha(
                    Rect::new(cx, cy, 6.0, 9.0),
                    [
                        theme.accent_rgb[0] as f32 / 255.0,
                        theme.accent_rgb[1] as f32 / 255.0,
                        theme.accent_rgb[2] as f32 / 255.0,
                        0.82,
                    ],
                );
            }
        }

        // Bottom PTY status strip
        let footer = Rect::new(rect.x, rect.y + rect.height - footer_h, rect.width, footer_h);
        canvas.fill_rect_alpha(footer, [0.09, 0.10, 0.16, 0.90]);
        let scroll_hint = if self.buffer.scroll_offset > 0 {
            format!("SCROLL -{}  |  ", self.buffer.scroll_offset)
        } else {
            String::new()
        };
        let status = format!(
            "{}BASH PTY  |  CTRL+C INT  CTRL+D EOF  SHIFT+PGUP SCROLL  SUPER+Q CLOSE",
            scroll_hint
        );
        let max_status_chars = ((rect.width - 16.0).max(12.0) / 6.0) as usize;
        canvas.draw_text_5x7_clipped(
            (footer.x + 8.0) as i32,
            (footer.y + 6.0) as i32,
            &clip_chars(&status, max_status_chars),
            1,
            [170, 182, 210],
            footer,
        );
    }

    fn handle_key(&mut self, key: u16, mods: Modifiers, ch: Option<char>) -> AppCommand {
        // Shift+PageUp / Shift+PageDown scrolls scrollback history locally
        if mods.shift && key == KEY_PAGEUP {
            let max_off = self.buffer.scrollback.len();
            self.buffer.scroll_offset = (self.buffer.scroll_offset + 5).min(max_off);
            return AppCommand::None;
        }
        if mods.shift && key == KEY_PAGEDOWN {
            self.buffer.scroll_offset = self.buffer.scroll_offset.saturating_sub(5);
            return AppCommand::None;
        }

        // Restart shell if child exited and user presses Enter
        #[cfg(target_os = "linux")]
        if matches!(key, KEY_ENTER | KEY_KPENTER) {
            if self.pty.as_ref().map(|p| p.exited).unwrap_or(true) {
                if let Ok(new_pty) = LivePty::spawn(96, 30) {
                    self.pty = Some(new_pty);
                    self.buffer.clear_screen();
                    return AppCommand::None;
                }
            }
        }

        self.buffer.scroll_offset = 0;
        if let Some(bytes) = encode_key_for_pty(key, mods, ch) {
            self.write_input_bytes(&bytes);
        }
        AppCommand::None
    }

    fn handle_click(&mut self, _x: f32, _y: f32, _rect: Rect) -> AppCommand {
        self.buffer.scroll_offset = 0;
        AppCommand::None
    }

    fn tick(&mut self) -> bool {
        #[cfg(target_os = "linux")]
        {
            if let Some(ref mut pty) = self.pty {
                return pty.drain_output(&mut self.buffer);
            }
        }
        false
    }

    fn send_command(&mut self, cmd: &str) -> bool {
        let line = format!("{cmd}\n");
        self.write_input_bytes(line.as_bytes());
        true
    }

    fn shutdown(&mut self) {
        #[cfg(target_os = "linux")]
        if let Some(ref mut pty) = self.pty {
            pty.terminate();
        }
    }
}
