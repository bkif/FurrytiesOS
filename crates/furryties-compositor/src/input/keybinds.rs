//! Configurable keybind table defaulting to Swiss French (`ch-fr`) XKB layout.

use furryties_ipc::protocol::CompositorAction;

/// XKB keyboard configuration defaulting to Swiss French (`ch-fr`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XkbConfig {
    pub rules: String,
    pub model: String,
    pub layout: String,
    pub variant: String,
    pub options: Vec<String>,
}

impl Default for XkbConfig {
    fn default() -> Self {
        Self {
            rules: "evdev".into(),
            model: "pc105".into(),
            layout: "ch".into(),
            variant: "fr".into(),
            options: vec!["caps:escape".into()],
        }
    }
}

/// Modifier bitmask for compositor shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub super_key: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// High-level result of matching a keybinding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeybindOutcome {
    Spawn(String),
    Action(CompositorAction),
    TogglePowerMenu,
    ToggleClipboardHistory,
    ToggleCalendarMedia,
    DismissOverlay,
}

/// Matches a key symbol name (e.g. `"Return"`, `"space"`, `"e"`, `"1"`) and
/// modifier state against FurrytiesOS's default compositor keybindings.
pub fn match_keybind(mods: Modifiers, keysym: &str) -> Option<KeybindOutcome> {
    if !mods.super_key {
        if !mods.shift && !mods.ctrl && !mods.alt && keysym == "Escape" {
            return Some(KeybindOutcome::DismissOverlay);
        }
        return None;
    }

    match (mods.shift, keysym) {
        (false, "Return") | (false, "KP_Enter") => {
            Some(KeybindOutcome::Spawn("furryties-term".into()))
        }
        (false, "space") => Some(KeybindOutcome::Action(CompositorAction::ToggleLauncher)),
        (false, "e") | (false, "E") => Some(KeybindOutcome::Spawn("furryties-files".into())),
        (false, "m") | (false, "M") => Some(KeybindOutcome::Spawn("furryties-monitor".into())),
        (false, "s") | (false, "S") => Some(KeybindOutcome::Spawn("furryties-settings".into())),
        (false, "d") | (false, "D") => Some(KeybindOutcome::Spawn("furryties-code".into())),
        (false, "b") | (false, "B") => Some(KeybindOutcome::Spawn("firefox".into())),
        (false, "g") | (false, "G") => Some(KeybindOutcome::Spawn("steam".into())),
        (false, "a") | (false, "A") => {
            Some(KeybindOutcome::Action(CompositorAction::ToggleAiDrawer))
        }
        (false, "c") | (false, "C") => Some(KeybindOutcome::Action(
            CompositorAction::ToggleControlCenter,
        )),
        (false, "v") | (false, "V") => Some(KeybindOutcome::ToggleClipboardHistory),
        (false, "n") | (false, "N") => Some(KeybindOutcome::ToggleCalendarMedia),
        (false, "q") | (false, "Q") => {
            Some(KeybindOutcome::Action(CompositorAction::CloseFocusedWindow))
        }
        (false, "f") | (false, "F") => {
            Some(KeybindOutcome::Action(CompositorAction::ToggleFullscreen))
        }
        (true, "f") | (true, "F") => {
            Some(KeybindOutcome::Action(CompositorAction::ToggleFloating))
        }
        (false, "l") | (false, "L") => Some(KeybindOutcome::Action(CompositorAction::LockSession)),
        (false, "Tab") => Some(KeybindOutcome::Action(CompositorAction::ToggleOverview)),
        (true, "Tab") => Some(KeybindOutcome::Action(CompositorAction::CycleLayout)),
        (false, "Escape") => Some(KeybindOutcome::TogglePowerMenu),
        (shift, key) if key.len() == 1 && key.as_bytes()[0].is_ascii_digit() => {
            let digit = key.as_bytes()[0] - b'0';
            if (1..=9).contains(&digit) {
                if shift {
                    Some(KeybindOutcome::Action(
                        CompositorAction::MoveWindowToWorkspace {
                            window_id: None,
                            workspace_id: digit,
                        },
                    ))
                } else {
                    Some(KeybindOutcome::Action(CompositorAction::SwitchWorkspace {
                        id: digit,
                    }))
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_keymap_is_ch_fr_and_shortcuts_match() {
        let xkb = XkbConfig::default();
        assert_eq!(xkb.layout, "ch");
        assert_eq!(xkb.variant, "fr");

        let sup = Modifiers {
            super_key: true,
            ..Default::default()
        };
        assert_eq!(
            match_keybind(sup, "Return"),
            Some(KeybindOutcome::Spawn("furryties-term".into()))
        );
        assert_eq!(
            match_keybind(sup, "space"),
            Some(KeybindOutcome::Action(CompositorAction::ToggleLauncher))
        );
        assert_eq!(
            match_keybind(sup, "e"),
            Some(KeybindOutcome::Spawn("furryties-files".into()))
        );
        assert_eq!(
            match_keybind(sup, "m"),
            Some(KeybindOutcome::Spawn("furryties-monitor".into()))
        );
        assert_eq!(
            match_keybind(sup, "b"),
            Some(KeybindOutcome::Spawn("firefox".into()))
        );
        assert_eq!(
            match_keybind(sup, "g"),
            Some(KeybindOutcome::Spawn("steam".into()))
        );
        assert_eq!(
            match_keybind(sup, "Tab"),
            Some(KeybindOutcome::Action(CompositorAction::ToggleOverview))
        );
        assert_eq!(
            match_keybind(sup, "Escape"),
            Some(KeybindOutcome::TogglePowerMenu)
        );
        assert_eq!(
            match_keybind(sup, "3"),
            Some(KeybindOutcome::Action(CompositorAction::SwitchWorkspace {
                id: 3
            }))
        );
        let sup_shift = Modifiers {
            super_key: true,
            shift: true,
            ..Default::default()
        };
        assert_eq!(
            match_keybind(sup_shift, "5"),
            Some(KeybindOutcome::Action(
                CompositorAction::MoveWindowToWorkspace {
                    window_id: None,
                    workspace_id: 5
                }
            ))
        );
        assert_eq!(
            match_keybind(sup_shift, "Tab"),
            Some(KeybindOutcome::Action(CompositorAction::CycleLayout))
        );
        assert_eq!(
            match_keybind(Modifiers::default(), "Escape"),
            Some(KeybindOutcome::DismissOverlay)
        );
    }
}
