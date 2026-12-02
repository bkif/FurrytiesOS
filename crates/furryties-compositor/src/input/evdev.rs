//! Non-blocking Linux `/dev/input/event*` evdev poller, modifier state tracker,
//! `ch-fr` keybind dispatcher, and relative/absolute pointer decoder.
//!
//! Designed to run inside the DRM/KMS compositor event loop without ever blocking
//! video wallpaper presentation. Supports both relative mice (`EV_REL`) and
//! absolute VirtualBox / QEMU USB tablet pointers (`EV_ABS` with `EVIOCGABS`
//! axis range normalization).

use crate::input::keybinds::{match_keybind, KeybindOutcome, Modifiers};
use crate::input::xkb_ch_fr::{ModifierMask, TranslatedKey, XkbTranslator};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Linux `input-event-codes.h` constants
// ---------------------------------------------------------------------------

pub const EV_SYN: u16 = 0x00;
pub const EV_KEY: u16 = 0x01;
pub const EV_REL: u16 = 0x02;
pub const EV_ABS: u16 = 0x03;

pub const KEY_ESC: u16 = 1;
pub const KEY_1: u16 = 2;
pub const KEY_2: u16 = 3;
pub const KEY_3: u16 = 4;
pub const KEY_4: u16 = 5;
pub const KEY_5: u16 = 6;
pub const KEY_6: u16 = 7;
pub const KEY_7: u16 = 8;
pub const KEY_8: u16 = 9;
pub const KEY_9: u16 = 10;
pub const KEY_0: u16 = 11;
pub const KEY_BACKSPACE: u16 = 14;
pub const KEY_TAB: u16 = 15;
pub const KEY_Q: u16 = 16;
pub const KEY_E: u16 = 18;
pub const KEY_R: u16 = 19;
pub const KEY_ENTER: u16 = 28;
pub const KEY_LEFTCTRL: u16 = 29;
pub const KEY_A: u16 = 30;
pub const KEY_S: u16 = 31;
pub const KEY_D: u16 = 32;
pub const KEY_F: u16 = 33;
pub const KEY_L: u16 = 38;
pub const KEY_LEFTSHIFT: u16 = 42;
pub const KEY_C: u16 = 46;
pub const KEY_V: u16 = 47;
pub const KEY_N: u16 = 49;
pub const KEY_M: u16 = 50;
pub const KEY_SLASH: u16 = 53;
pub const KEY_RIGHTSHIFT: u16 = 54;
pub const KEY_LEFTALT: u16 = 56;
pub const KEY_SPACE: u16 = 57;
pub const KEY_CAPSLOCK: u16 = 58;
pub const KEY_KPENTER: u16 = 96;
pub const KEY_RIGHTCTRL: u16 = 97;
pub const KEY_RIGHTALT: u16 = 100;
pub const KEY_HOME: u16 = 102;
pub const KEY_UP: u16 = 103;
pub const KEY_PAGEUP: u16 = 104;
pub const KEY_LEFT: u16 = 105;
pub const KEY_RIGHT: u16 = 106;
pub const KEY_END: u16 = 107;
pub const KEY_DOWN: u16 = 108;
pub const KEY_PAGEDOWN: u16 = 109;
pub const KEY_DELETE: u16 = 111;
pub const KEY_LEFTMETA: u16 = 125;
pub const KEY_RIGHTMETA: u16 = 126;

pub const REL_X: u16 = 0x00;
pub const REL_Y: u16 = 0x01;
pub const REL_WHEEL: u16 = 0x08;

pub const ABS_X: u16 = 0x00;
pub const ABS_Y: u16 = 0x01;

pub const BTN_LEFT: u16 = 0x110;
pub const BTN_RIGHT: u16 = 0x111;
pub const BTN_MIDDLE: u16 = 0x112;

/// Normalized high-level input event decoded from a Linux `struct input_event`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EvdevInputEvent {
    /// Keyboard key press (`value == 1`), release (`value == 0`), or auto-repeat (`value == 2`).
    Key { code: u16, value: i32 },
    /// Mouse button press/release (`BTN_LEFT`, `BTN_RIGHT`, `BTN_MIDDLE`).
    Button { code: u16, pressed: bool },
    /// Relative pointer delta in hardware counts (`REL_X`, `REL_Y`).
    RelMotion { dx: f32, dy: f32 },
    /// Vertical scroll wheel delta (`REL_WHEEL`).
    Scroll { delta_y: i32 },
    /// Normalized `[0.0, 1.0]` absolute pointer coordinate from VirtualBox / QEMU USB tablet.
    AbsMotion {
        norm_x: Option<f32>,
        norm_y: Option<f32>,
    },
}

/// Optional min/max calibration bounds reported by `EVIOCGABS` for an absolute pointer device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AbsAxisRange {
    pub min: i32,
    pub max: i32,
}

impl AbsAxisRange {
    /// Normalizes raw hardware axis value into `[0.0, 1.0]`.
    pub fn normalize(self, value: i32) -> f32 {
        let span = self.max.saturating_sub(self.min);
        if span <= 0 {
            return (value as f32 / 65535.0).clamp(0.0, 1.0);
        }
        ((value - self.min) as f32 / span as f32).clamp(0.0, 1.0)
    }
}

/// Decodes a raw Linux `(type_, code, value)` `input_event` tuple into an [`EvdevInputEvent`].
pub fn decode_linux_input_event(
    type_: u16,
    code: u16,
    value: i32,
    abs_x: Option<AbsAxisRange>,
    abs_y: Option<AbsAxisRange>,
) -> Option<EvdevInputEvent> {
    match type_ {
        EV_KEY => {
            if matches!(code, BTN_LEFT | BTN_RIGHT | BTN_MIDDLE) {
                Some(EvdevInputEvent::Button {
                    code,
                    pressed: value != 0,
                })
            } else if value == 0 || value == 1 || value == 2 {
                Some(EvdevInputEvent::Key { code, value })
            } else {
                None
            }
        }
        EV_REL => match code {
            REL_X if value != 0 => Some(EvdevInputEvent::RelMotion {
                dx: value as f32,
                dy: 0.0,
            }),
            REL_Y if value != 0 => Some(EvdevInputEvent::RelMotion {
                dx: 0.0,
                dy: value as f32,
            }),
            REL_WHEEL if value != 0 => Some(EvdevInputEvent::Scroll { delta_y: value }),
            _ => None,
        },
        EV_ABS => match code {
            ABS_X => {
                let range = abs_x.unwrap_or(AbsAxisRange { min: 0, max: 65535 });
                Some(EvdevInputEvent::AbsMotion {
                    norm_x: Some(range.normalize(value)),
                    norm_y: None,
                })
            }
            ABS_Y => {
                let range = abs_y.unwrap_or(AbsAxisRange { min: 0, max: 65535 });
                Some(EvdevInputEvent::AbsMotion {
                    norm_x: None,
                    norm_y: Some(range.normalize(value)),
                })
            }
            _ => None,
        },
        _ => None,
    }
}

/// Decodes a 64-bit Linux `struct input_event` (24 little-endian bytes: `tv_sec: i64`,
/// `tv_usec: i64`, `type: u16`, `code: u16`, `value: i32`).
pub fn decode_raw_input_event_bytes(
    bytes: &[u8],
    abs_x: Option<AbsAxisRange>,
    abs_y: Option<AbsAxisRange>,
) -> Option<EvdevInputEvent> {
    if bytes.len() < 24 {
        return None;
    }
    let type_ = u16::from_ne_bytes([bytes[16], bytes[17]]);
    let code = u16::from_ne_bytes([bytes[18], bytes[19]]);
    let value = i32::from_ne_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    decode_linux_input_event(type_, code, value, abs_x, abs_y)
}

/// Tracks physical modifier key state across `/dev/input/event*` keyboards and
/// resolves keybindings through [`XkbTranslator`] (`ch-fr`) and [`match_keybind`].
#[derive(Debug, Clone, Default)]
pub struct EvdevKeyboardState {
    pub left_super: bool,
    pub right_super: bool,
    pub left_shift: bool,
    pub right_shift: bool,
    pub left_ctrl: bool,
    pub right_ctrl: bool,
    pub left_alt: bool,
    pub right_alt: bool,
    pub caps_lock: bool,
}

/// Result of decoding an evdev keyboard event into either a global compositor keybind
/// or a translated key/character event destined for the focused interactive window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyboardDispatch {
    Keybind(KeybindOutcome),
    AppKey {
        keycode: u16,
        mods: Modifiers,
        ch: Option<char>,
    },
}

impl EvdevKeyboardState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn modifiers(&self) -> Modifiers {
        Modifiers {
            super_key: self.left_super || self.right_super,
            shift: self.left_shift || self.right_shift,
            ctrl: self.left_ctrl || self.right_ctrl,
            alt: self.left_alt,
        }
    }

    pub fn modifier_mask(&self) -> ModifierMask {
        ModifierMask {
            shift: self.left_shift || self.right_shift,
            ctrl: self.left_ctrl || self.right_ctrl,
            alt: self.left_alt,
            super_key: self.left_super || self.right_super,
            altgr: self.right_alt,
            caps_lock: self.caps_lock,
        }
    }

    fn update_modifier(&mut self, keycode: u16, value: i32) -> bool {
        let pressed = value != 0;
        match keycode {
            KEY_LEFTMETA => {
                self.left_super = pressed;
                true
            }
            KEY_RIGHTMETA => {
                self.right_super = pressed;
                true
            }
            KEY_LEFTSHIFT => {
                self.left_shift = pressed;
                true
            }
            KEY_RIGHTSHIFT => {
                self.right_shift = pressed;
                true
            }
            KEY_LEFTCTRL => {
                self.left_ctrl = pressed;
                true
            }
            KEY_RIGHTCTRL => {
                self.right_ctrl = pressed;
                true
            }
            KEY_LEFTALT => {
                self.left_alt = pressed;
                true
            }
            KEY_RIGHTALT => {
                self.right_alt = pressed;
                true
            }
            KEY_CAPSLOCK => {
                if value == 1 {
                    self.caps_lock = !self.caps_lock;
                }
                true
            }
            _ => false,
        }
    }

    /// Processes an evdev key event (`value`: `0` = release, `1` = press, `2` = repeat).
    /// Updates modifier state, synchronizes `translator.modifiers`, and returns a matched
    /// [`KeybindOutcome`] on non-repeat key press.
    pub fn process_key(
        &mut self,
        keycode: u16,
        value: i32,
        translator: &mut XkbTranslator,
    ) -> Option<KeybindOutcome> {
        let is_modifier = self.update_modifier(keycode, value);
        translator.modifiers = self.modifier_mask();

        // Only fire keybinds on fresh key-down (ignore key release `0` and repeat `2`).
        if is_modifier || value != 1 {
            return None;
        }

        let keysym = translator.keysym_for_evdev(u32::from(keycode))?;
        match_keybind(self.modifiers(), &keysym)
    }

    /// Full keyboard dispatcher translating both global compositor shortcuts (`Super+*`)
    /// and interactive application keystrokes (supporting `ch-fr`/US Shift/AltGr/Ctrl
    /// and auto-repeat `value == 2` for typing, Backspace, and arrow navigation).
    pub fn process_key_event(
        &mut self,
        keycode: u16,
        value: i32,
        translator: &mut XkbTranslator,
    ) -> Option<KeyboardDispatch> {
        let is_modifier = self.update_modifier(keycode, value);
        translator.modifiers = self.modifier_mask();

        if is_modifier || value == 0 {
            return None;
        }

        let mods = self.modifiers();

        // Fresh key-down: check global compositor keybinds first.
        if value == 1 {
            if let Some(keysym) = translator.keysym_for_evdev(u32::from(keycode)) {
                if let Some(outcome) = match_keybind(mods, &keysym) {
                    return Some(KeyboardDispatch::Keybind(outcome));
                }
            }
        }

        // Ignore auto-repeat while Super is held so shortcuts never leak into apps.
        if mods.super_key {
            return None;
        }

        let ch = if mods.ctrl {
            // Preserve base letter for Ctrl+C / Ctrl+D / Ctrl+S / Ctrl+L
            translator
                .keysym_for_evdev(u32::from(keycode))
                .and_then(|s| {
                    let mut chars = s.chars();
                    match (chars.next(), chars.next()) {
                        (Some(c), None) => Some(c),
                        _ => None,
                    }
                })
        } else {
            match translator.translate_evdev(u32::from(keycode)) {
                TranslatedKey::Text(s) => s.chars().next(),
                TranslatedKey::PendingDeadKey(_) | TranslatedKey::Unmapped => None,
            }
        };

        Some(KeyboardDispatch::AppKey { keycode, mods, ch })
    }
}

// ---------------------------------------------------------------------------
// Live Linux `/dev/input/event*` Non-Blocking Device Poller
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, Default)]
struct LinuxInputEvent {
    tv_sec: libc::c_long,
    tv_usec: libc::c_long,
    type_: u16,
    code: u16,
    value: i32,
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
const _: () = {
    assert!(std::mem::size_of::<LinuxInputEvent>() == 24);
};

#[cfg(target_os = "linux")]
#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, Default)]
struct LinuxInputAbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[cfg(target_os = "linux")]
fn query_abs_axis_range(fd: i32, axis: u32) -> Option<AbsAxisRange> {
    #[cfg(target_env = "musl")]
    type IoctlReq = libc::c_int;
    #[cfg(not(target_env = "musl"))]
    type IoctlReq = libc::c_ulong;

    // `_IOR('E', 0x40 + axis, struct input_absinfo)`
    const IOC_READ: u32 = 2;
    let req = (IOC_READ << 30)
        | ((std::mem::size_of::<LinuxInputAbsInfo>() as u32) << 16)
        | ((b'E' as u32) << 8)
        | (0x40 + axis);

    let mut info = LinuxInputAbsInfo::default();
    // SAFETY: Valid evdev fd and `LinuxInputAbsInfo` matches kernel `struct input_absinfo`.
    let rc = unsafe { libc::ioctl(fd, req as IoctlReq, &mut info as *mut LinuxInputAbsInfo) };
    if rc == 0 && info.maximum > info.minimum {
        Some(AbsAxisRange {
            min: info.minimum,
            max: info.maximum,
        })
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
struct OpenEvdevNode {
    path: std::path::PathBuf,
    fd: i32,
    abs_x: Option<AbsAxisRange>,
    abs_y: Option<AbsAxisRange>,
}

#[cfg(target_os = "linux")]
impl Drop for OpenEvdevNode {
    fn drop(&mut self) {
        if self.fd >= 0 {
            // SAFETY: Valid file descriptor owned exclusively by `OpenEvdevNode`.
            unsafe {
                libc::close(self.fd);
            }
            self.fd = -1;
        }
    }
}

/// Non-blocking poller over all readable `/dev/input/event*` kernel input nodes.
pub struct EvdevPoller {
    #[cfg(target_os = "linux")]
    nodes: Vec<OpenEvdevNode>,
    last_scan: Instant,
}

impl EvdevPoller {
    /// Opens every readable `/dev/input/event*` device with `O_RDONLY | O_NONBLOCK | O_CLOEXEC`.
    pub fn open_all() -> Self {
        let mut poller = Self {
            #[cfg(target_os = "linux")]
            nodes: Vec::new(),
            last_scan: Instant::now()
                .checked_sub(Duration::from_secs(10))
                .unwrap_or_else(Instant::now),
        };
        poller.rescan_devices();
        poller
    }

    /// Number of currently opened `/dev/input/event*` device nodes.
    pub fn device_count(&self) -> usize {
        #[cfg(target_os = "linux")]
        {
            self.nodes.len()
        }
        #[cfg(not(target_os = "linux"))]
        {
            0
        }
    }

    /// Re-scans `/dev/input/event*` at most once every 2 seconds to attach hotplugged devices.
    pub fn rescan_if_needed(&mut self) {
        if self.last_scan.elapsed() >= Duration::from_secs(2) {
            self.rescan_devices();
        }
    }

    /// Scans `/dev/input/event*` and opens any newly discovered readable device nodes.
    pub fn rescan_devices(&mut self) {
        self.last_scan = Instant::now();
        #[cfg(target_os = "linux")]
        {
            use std::ffi::CString;
            use std::os::unix::ffi::OsStrExt;

            let Ok(entries) = std::fs::read_dir("/dev/input") else {
                return;
            };
            let mut paths: Vec<std::path::PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("event"))
                        .unwrap_or(false)
                })
                .collect();
            paths.sort();

            for path in paths {
                if self.nodes.iter().any(|n| n.path == path) {
                    continue;
                }
                let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
                    continue;
                };
                // SAFETY: Valid NUL-terminated path opened non-blocking read-only.
                let fd = unsafe {
                    libc::open(
                        c_path.as_ptr(),
                        libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC,
                    )
                };
                if fd < 0 {
                    continue;
                }
                let abs_x = query_abs_axis_range(fd, u32::from(ABS_X));
                let abs_y = query_abs_axis_range(fd, u32::from(ABS_Y));
                self.nodes.push(OpenEvdevNode {
                    path,
                    fd,
                    abs_x,
                    abs_y,
                });
            }
        }
    }

    /// Drains all immediately available events across opened `/dev/input/event*` nodes
    /// without blocking. Disconnected (`ENODEV`) nodes are dropped automatically.
    pub fn poll_events(&mut self) -> Vec<EvdevInputEvent> {
        self.rescan_if_needed();

        #[cfg(target_os = "linux")]
        {
            let mut out = Vec::new();
            let mut disconnected: Vec<usize> = Vec::new();
            let ev_size = std::mem::size_of::<LinuxInputEvent>();

            for (idx, node) in self.nodes.iter().enumerate() {
                let mut raw_buf = [LinuxInputEvent::default(); 32];

                for _ in 0..8 {
                    // SAFETY: `raw_buf` is valid writable storage for `32 * ev_size` bytes.
                    let n = unsafe {
                        libc::read(
                            node.fd,
                            raw_buf.as_mut_ptr() as *mut libc::c_void,
                            raw_buf.len() * ev_size,
                        )
                    };
                    if n <= 0 {
                        if n < 0 {
                            let err = std::io::Error::last_os_error()
                                .raw_os_error()
                                .unwrap_or(0);
                            if err == libc::ENODEV || err == libc::EBADF {
                                disconnected.push(idx);
                            }
                        }
                        break;
                    }
                    let count = (n as usize) / ev_size;
                    for ev in &raw_buf[..count] {
                        if let Some(decoded) = decode_linux_input_event(
                            ev.type_,
                            ev.code,
                            ev.value,
                            node.abs_x,
                            node.abs_y,
                        ) {
                            out.push(decoded);
                        }
                    }
                    if count < raw_buf.len() {
                        break;
                    }
                }
            }

            // Drop disconnected devices in reverse index order.
            for idx in disconnected.into_iter().rev() {
                if idx < self.nodes.len() {
                    self.nodes.remove(idx);
                }
            }

            out
        }

        #[cfg(not(target_os = "linux"))]
        {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::xkb_ch_fr::KeyboardLayout;
    use furryties_ipc::protocol::CompositorAction;

    fn encode_input_event_64(type_: u16, code: u16, value: i32) -> [u8; 24] {
        let mut buf = [0u8; 24];
        buf[16..18].copy_from_slice(&type_.to_ne_bytes());
        buf[18..20].copy_from_slice(&code.to_ne_bytes());
        buf[20..24].copy_from_slice(&value.to_ne_bytes());
        buf
    }

    #[test]
    fn evdev_leftmeta_plus_enter_spawns_furryties_term() {
        let mut kb = EvdevKeyboardState::new();
        let mut xkb = XkbTranslator::new(KeyboardLayout::ChFr);

        // Decode raw 24-byte Linux `input_event` packets for KEY_LEFTMETA down + KEY_ENTER down.
        let meta_down = encode_input_event_64(EV_KEY, KEY_LEFTMETA, 1);
        let enter_down = encode_input_event_64(EV_KEY, KEY_ENTER, 1);
        let enter_repeat = encode_input_event_64(EV_KEY, KEY_ENTER, 2);
        let meta_up = encode_input_event_64(EV_KEY, KEY_LEFTMETA, 0);

        let ev1 = decode_raw_input_event_bytes(&meta_down, None, None).unwrap();
        assert_eq!(ev1, EvdevInputEvent::Key { code: KEY_LEFTMETA, value: 1 });
        assert_eq!(kb.process_key(KEY_LEFTMETA, 1, &mut xkb), None);
        assert!(kb.modifiers().super_key);

        let ev2 = decode_raw_input_event_bytes(&enter_down, None, None).unwrap();
        assert_eq!(ev2, EvdevInputEvent::Key { code: KEY_ENTER, value: 1 });
        assert_eq!(
            kb.process_key(KEY_ENTER, 1, &mut xkb),
            Some(KeybindOutcome::Spawn("furryties-term".into()))
        );

        // Auto-repeat must NOT re-spawn terminals.
        let ev3 = decode_raw_input_event_bytes(&enter_repeat, None, None).unwrap();
        assert_eq!(ev3, EvdevInputEvent::Key { code: KEY_ENTER, value: 2 });
        assert_eq!(kb.process_key(KEY_ENTER, 2, &mut xkb), None);

        // Release Super clears modifier state.
        let _ = decode_raw_input_event_bytes(&meta_up, None, None).unwrap();
        assert_eq!(kb.process_key(KEY_LEFTMETA, 0, &mut xkb), None);
        assert!(!kb.modifiers().super_key);
    }

    #[test]
    fn evdev_ch_fr_shortcuts_for_launcher_files_monitor_overview_power_and_workspaces() {
        let mut kb = EvdevKeyboardState::new();
        let mut xkb = XkbTranslator::new(KeyboardLayout::ChFr);

        kb.process_key(KEY_LEFTMETA, 1, &mut xkb);
        assert_eq!(
            kb.process_key(KEY_SPACE, 1, &mut xkb),
            Some(KeybindOutcome::Action(CompositorAction::ToggleLauncher))
        );
        assert_eq!(
            kb.process_key(KEY_E, 1, &mut xkb),
            Some(KeybindOutcome::Spawn("furryties-files".into()))
        );
        assert_eq!(
            kb.process_key(KEY_M, 1, &mut xkb),
            Some(KeybindOutcome::Spawn("furryties-monitor".into()))
        );
        assert_eq!(
            kb.process_key(KEY_TAB, 1, &mut xkb),
            Some(KeybindOutcome::Action(CompositorAction::ToggleOverview))
        );
        assert_eq!(
            kb.process_key(KEY_ESC, 1, &mut xkb),
            Some(KeybindOutcome::TogglePowerMenu)
        );
        assert_eq!(
            kb.process_key(KEY_Q, 1, &mut xkb),
            Some(KeybindOutcome::Action(CompositorAction::CloseFocusedWindow))
        );
        assert_eq!(
            kb.process_key(KEY_3, 1, &mut xkb),
            Some(KeybindOutcome::Action(CompositorAction::SwitchWorkspace {
                id: 3
            }))
        );

        // Super+Shift+5 on ch(fr) still moves window to workspace 5 despite Shift+5='%'
        kb.process_key(KEY_LEFTSHIFT, 1, &mut xkb);
        assert_eq!(
            kb.process_key(KEY_5, 1, &mut xkb),
            Some(KeybindOutcome::Action(
                CompositorAction::MoveWindowToWorkspace {
                    window_id: None,
                    workspace_id: 5
                }
            ))
        );
    }

    #[test]
    fn evdev_decodes_relative_and_virtualbox_absolute_pointer_events() {
        let rel = decode_linux_input_event(EV_REL, REL_X, 14, None, None);
        assert_eq!(rel, Some(EvdevInputEvent::RelMotion { dx: 14.0, dy: 0.0 }));

        let btn = decode_linux_input_event(EV_KEY, BTN_LEFT, 1, None, None);
        assert_eq!(
            btn,
            Some(EvdevInputEvent::Button {
                code: BTN_LEFT,
                pressed: true
            })
        );

        let range = Some(AbsAxisRange { min: 0, max: 32767 });
        let abs = decode_linux_input_event(EV_ABS, ABS_X, 16384, range, range);
        match abs {
            Some(EvdevInputEvent::AbsMotion {
                norm_x: Some(nx),
                norm_y: None,
            }) => assert!((nx - 0.5).abs() < 0.002),
            other => panic!("unexpected abs decode: {other:?}"),
        }
    }
}
