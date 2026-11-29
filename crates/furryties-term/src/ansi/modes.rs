//! ANSI & DEC Private terminal mode flags (`CSI Pm h/l`, `CSI ? Pm h/l`).

use serde::{Deserialize, Serialize};

/// Mouse reporting protocol requested by a terminal application (vim, tmux, htop).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MouseTrackingMode {
    #[default]
    Disabled,
    /// `?1000`: Report button press & release.
    Normal,
    /// `?1002`: Report press, release, and motion while button held.
    ButtonEvent,
    /// `?1003`: Report all pointer motion events.
    AnyEvent,
}

/// Complete set of VT100/VT220/xterm terminal mode flags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalModes {
    /// `?1` DECCKM: Application cursor keys (`ESC O A` vs `ESC [ A`).
    pub app_cursor_keys: bool,
    /// `?6` DECOM: Origin mode (cursor coordinates relative to scroll region).
    pub origin_mode: bool,
    /// `?7` DECAWM: Auto-wrap at right margin.
    pub auto_wrap: bool,
    /// `?12` ATT610: Cursor blinking enabled.
    pub cursor_blink: bool,
    /// `?25` DECTCEM: Cursor visible.
    pub cursor_visible: bool,
    /// `?47` / `?1047` / `?1049`: Alternate screen buffer active.
    pub alt_screen: bool,
    /// `?1000` / `?1002` / `?1003`: Mouse tracking mode.
    pub mouse_tracking: MouseTrackingMode,
    /// `?1006`: SGR extended mouse coordinate encoding (`CSI < Pb;Px;Py M/m`).
    pub sgr_mouse: bool,
    /// `?1004`: Focus in (`ESC [ I`) / focus out (`ESC [ O`) event reporting.
    pub focus_reporting: bool,
    /// `?2004`: Bracketed paste (`ESC [ 200 ~ ... ESC [ 201 ~`).
    pub bracketed_paste: bool,
    /// `?2026`: Synchronized frame update (defer GPU flush until disabled).
    pub synchronized_output: bool,
    /// `4` IRM: Insert/Replace mode (insert shifts right instead of overwriting).
    pub insert_mode: bool,
    /// `20` LNM: Linefeed/Newline mode (`\n` also performs `\r`).
    pub linefeed_newline: bool,
    /// `ESC =` / `ESC >`: Application keypad mode.
    pub app_keypad: bool,
}

impl Default for TerminalModes {
    fn default() -> Self {
        Self {
            app_cursor_keys: false,
            origin_mode: false,
            auto_wrap: true,
            cursor_blink: true,
            cursor_visible: true,
            alt_screen: false,
            mouse_tracking: MouseTrackingMode::Disabled,
            sgr_mouse: false,
            focus_reporting: false,
            bracketed_paste: false,
            synchronized_output: false,
            insert_mode: false,
            linefeed_newline: false,
            app_keypad: false,
        }
    }
}

/// Action returned when toggling a DEC private mode requires a buffer transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeSideEffect {
    None,
    EnterAltScreen { save_cursor: bool, clear: bool },
    LeaveAltScreen { restore_cursor: bool },
    ResetCursorToHome,
}

impl TerminalModes {
    /// Applies a DEC private mode (`CSI ? <param> h/l`) and returns any side effect.
    pub fn set_dec_private(&mut self, param: u16, enable: bool) -> ModeSideEffect {
        match param {
            1 => self.app_cursor_keys = enable,
            6 => {
                self.origin_mode = enable;
                return ModeSideEffect::ResetCursorToHome;
            }
            7 => self.auto_wrap = enable,
            12 => self.cursor_blink = enable,
            25 => self.cursor_visible = enable,
            47 => {
                if enable && !self.alt_screen {
                    self.alt_screen = true;
                    return ModeSideEffect::EnterAltScreen {
                        save_cursor: false,
                        clear: false,
                    };
                } else if !enable && self.alt_screen {
                    self.alt_screen = false;
                    return ModeSideEffect::LeaveAltScreen {
                        restore_cursor: false,
                    };
                }
            }
            1047 => {
                if enable && !self.alt_screen {
                    self.alt_screen = true;
                    return ModeSideEffect::EnterAltScreen {
                        save_cursor: false,
                        clear: true,
                    };
                } else if !enable && self.alt_screen {
                    self.alt_screen = false;
                    return ModeSideEffect::LeaveAltScreen {
                        restore_cursor: false,
                    };
                }
            }
            1049 => {
                if enable && !self.alt_screen {
                    self.alt_screen = true;
                    return ModeSideEffect::EnterAltScreen {
                        save_cursor: true,
                        clear: true,
                    };
                } else if !enable && self.alt_screen {
                    self.alt_screen = false;
                    return ModeSideEffect::LeaveAltScreen {
                        restore_cursor: true,
                    };
                }
            }
            1000 => {
                self.mouse_tracking = if enable {
                    MouseTrackingMode::Normal
                } else {
                    MouseTrackingMode::Disabled
                };
            }
            1002 => {
                self.mouse_tracking = if enable {
                    MouseTrackingMode::ButtonEvent
                } else {
                    MouseTrackingMode::Disabled
                };
            }
            1003 => {
                self.mouse_tracking = if enable {
                    MouseTrackingMode::AnyEvent
                } else {
                    MouseTrackingMode::Disabled
                };
            }
            1004 => self.focus_reporting = enable,
            1006 => self.sgr_mouse = enable,
            2004 => self.bracketed_paste = enable,
            2026 => self.synchronized_output = enable,
            _ => {}
        }
        ModeSideEffect::None
    }

    /// Applies an ANSI standard mode (`CSI <param> h/l`).
    pub fn set_ansi_mode(&mut self, param: u16, enable: bool) {
        match param {
            4 => self.insert_mode = enable,
            20 => self.linefeed_newline = enable,
            _ => {}
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
