//! Native XKB Swiss-French (`ch(fr)` QWERTZ) + US QWERTY keymap & dead-key
//! compose engine translating Linux evdev scancodes + modifiers into Unicode text.
//!
//! Honors the FurrytiesOS default Swiss-French layout (`ch`, variant `fr`) with full
//! Level-1, Level-2 (Shift), and Level-3 (AltGr: `@{[]}\#~|€`) character tables
//! plus dead-key composition (`^`, `` ` ``, `´`, `¨`, `~`).

/// Active keyboard layout preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyboardLayout {
    #[default]
    ChFr,
    Us,
    DeCh,
}

impl KeyboardLayout {
    pub const fn xkb_pair(self) -> (&'static str, &'static str) {
        match self {
            Self::ChFr => ("ch", "fr"),
            Self::Us => ("us", ""),
            Self::DeCh => ("ch", "de"),
        }
    }

    pub const fn cycle(self) -> Self {
        match self {
            Self::ChFr => Self::Us,
            Self::Us => Self::DeCh,
            Self::DeCh => Self::ChFr,
        }
    }
}

/// Modifier key bitmask matching Wayland `wl_keyboard::modifiers`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ModifierMask {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub super_key: bool,
    pub altgr: bool,
    pub caps_lock: bool,
}

/// Pending dead-key accent awaiting the base vowel/letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeadKey {
    Circumflex, // ^
    Grave,      // `
    Acute,      // ´
    Diaeresis,  // ¨
    Tilde,      // ~
}

impl DeadKey {
    pub const fn standalone(self) -> char {
        match self {
            Self::Circumflex => '^',
            Self::Grave => '`',
            Self::Acute => '´',
            Self::Diaeresis => '¨',
            Self::Tilde => '~',
        }
    }

    /// Composes this dead accent with a following base character.
    pub const fn compose(self, base: char) -> Option<char> {
        match (self, base) {
            (Self::Circumflex, 'a') => Some('â'),
            (Self::Circumflex, 'e') => Some('ê'),
            (Self::Circumflex, 'i') => Some('î'),
            (Self::Circumflex, 'o') => Some('ô'),
            (Self::Circumflex, 'u') => Some('û'),
            (Self::Circumflex, 'A') => Some('Â'),
            (Self::Circumflex, 'E') => Some('Ê'),
            (Self::Circumflex, 'I') => Some('Î'),
            (Self::Circumflex, 'O') => Some('Ô'),
            (Self::Circumflex, 'U') => Some('Û'),
            (Self::Grave, 'a') => Some('à'),
            (Self::Grave, 'e') => Some('è'),
            (Self::Grave, 'i') => Some('ì'),
            (Self::Grave, 'o') => Some('ò'),
            (Self::Grave, 'u') => Some('ù'),
            (Self::Grave, 'A') => Some('À'),
            (Self::Grave, 'E') => Some('È'),
            (Self::Acute, 'a') => Some('á'),
            (Self::Acute, 'e') => Some('é'),
            (Self::Acute, 'i') => Some('í'),
            (Self::Acute, 'o') => Some('ó'),
            (Self::Acute, 'u') => Some('ú'),
            (Self::Acute, 'E') => Some('É'),
            (Self::Diaeresis, 'a') => Some('ä'),
            (Self::Diaeresis, 'e') => Some('ë'),
            (Self::Diaeresis, 'i') => Some('ï'),
            (Self::Diaeresis, 'o') => Some('ö'),
            (Self::Diaeresis, 'u') => Some('ü'),
            (Self::Diaeresis, 'A') => Some('Ä'),
            (Self::Diaeresis, 'O') => Some('Ö'),
            (Self::Diaeresis, 'U') => Some('Ü'),
            (Self::Tilde, 'a') => Some('ã'),
            (Self::Tilde, 'n') => Some('ñ'),
            (Self::Tilde, 'o') => Some('õ'),
            (Self::Tilde, 'N') => Some('Ñ'),
            _ => None,
        }
    }
}

/// Output produced by feeding an evdev keycode into [`XkbTranslator`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslatedKey {
    Text(String),
    PendingDeadKey(DeadKey),
    Unmapped,
}

/// Stateful evdev-to-Unicode translator supporting `ch(fr)` QWERTZ and dead keys.
#[derive(Debug, Clone, Default)]
pub struct XkbTranslator {
    pub layout: KeyboardLayout,
    pub modifiers: ModifierMask,
    pending_dead: Option<DeadKey>,
}

impl XkbTranslator {
    pub fn new(layout: KeyboardLayout) -> Self {
        Self {
            layout,
            modifiers: ModifierMask::default(),
            pending_dead: None,
        }
    }

    pub fn cycle_layout(&mut self) -> KeyboardLayout {
        self.layout = self.layout.cycle();
        self.pending_dead = None;
        self.layout
    }

    /// Translates a Linux `input-event-codes.h` evdev keycode under current modifiers.
    pub fn translate_evdev(&mut self, keycode: u32) -> TranslatedKey {
        if self.modifiers.ctrl || self.modifiers.super_key {
            self.pending_dead = None;
            return TranslatedKey::Unmapped;
        }

        let shift = self.modifiers.shift;
        let altgr = self.modifiers.altgr;

        // Dead key triggers on Swiss-French QWERTZ
        if matches!(self.layout, KeyboardLayout::ChFr | KeyboardLayout::DeCh) {
            if keycode == 13 && !altgr {
                // Key right of '0': '^' / '`'
                let dk = if shift {
                    DeadKey::Grave
                } else {
                    DeadKey::Circumflex
                };
                return self.handle_dead_key(dk);
            }
            if keycode == 27 && !shift && !altgr {
                // Key right of 'è': '¨'
                return self.handle_dead_key(DeadKey::Diaeresis);
            }
            if keycode == 13 && altgr {
                return self.handle_dead_key(DeadKey::Tilde);
            }
        }

        let Some(ch) = self.lookup_char(keycode, shift, altgr) else {
            return TranslatedKey::Unmapped;
        };

        if let Some(dk) = self.pending_dead.take() {
            if ch == ' ' {
                return TranslatedKey::Text(dk.standalone().to_string());
            }
            if let Some(composed) = dk.compose(ch) {
                return TranslatedKey::Text(composed.to_string());
            }
            let mut s = String::with_capacity(4);
            s.push(dk.standalone());
            s.push(ch);
            return TranslatedKey::Text(s);
        }

        TranslatedKey::Text(ch.to_string())
    }

    fn handle_dead_key(&mut self, dk: DeadKey) -> TranslatedKey {
        if let Some(prev) = self.pending_dead.take() {
            if prev == dk {
                return TranslatedKey::Text(dk.standalone().to_string());
            }
            let mut s = String::with_capacity(4);
            s.push(prev.standalone());
            s.push(dk.standalone());
            return TranslatedKey::Text(s);
        }
        self.pending_dead = Some(dk);
        TranslatedKey::PendingDeadKey(dk)
    }

    fn lookup_char(&self, code: u32, shift: bool, altgr: bool) -> Option<char> {
        let caps_letter = shift ^ self.modifiers.caps_lock;
        let letter = |lower: char| -> char {
            if caps_letter {
                lower.to_ascii_uppercase()
            } else {
                lower
            }
        };

        match self.layout {
            KeyboardLayout::ChFr | KeyboardLayout::DeCh => {
                let is_fr = self.layout == KeyboardLayout::ChFr;
                match (code, shift, altgr) {
                    // Number row (evdev 2..=12)
                    (2, false, false) => Some('1'),
                    (2, true, false) => Some('+'),
                    (2, _, true) => Some('¦'),
                    (3, false, false) => Some('2'),
                    (3, true, false) => Some('"'),
                    (3, _, true) => Some('@'),
                    (4, false, false) => Some('3'),
                    (4, true, false) => Some('*'),
                    (4, _, true) => Some('#'),
                    (5, false, false) => Some('4'),
                    (5, true, false) => Some('ç'),
                    (6, false, false) => Some('5'),
                    (6, true, false) => Some('%'),
                    (7, false, false) => Some('6'),
                    (7, true, false) => Some('&'),
                    (7, _, true) => Some('¬'),
                    (8, false, false) => Some('7'),
                    (8, true, false) => Some('/'),
                    (8, _, true) => Some('|'),
                    (9, false, false) => Some('8'),
                    (9, true, false) => Some('('),
                    (9, _, true) => Some('¢'),
                    (10, false, false) => Some('9'),
                    (10, true, false) => Some(')'),
                    (11, false, false) => Some('0'),
                    (11, true, false) => Some('='),
                    (12, false, false) => Some('\''),
                    (12, true, false) => Some('?'),
                    (12, _, true) => Some('´'),
                    // QWERTZ row 1
                    (16, _, false) => Some(letter('q')),
                    (17, _, false) => Some(letter('w')),
                    (18, _, true) => Some('€'),
                    (18, _, false) => Some(letter('e')),
                    (19, _, false) => Some(letter('r')),
                    (20, _, false) => Some(letter('t')),
                    (21, _, false) => Some(letter('z')), // QWERTZ!
                    (22, _, false) => Some(letter('u')),
                    (23, _, false) => Some(letter('i')),
                    (24, _, false) => Some(letter('o')),
                    (25, _, false) => Some(letter('p')),
                    (26, false, false) => Some(if is_fr { 'è' } else { 'ü' }),
                    (26, true, false) => Some(if is_fr { 'ü' } else { 'è' }),
                    (26, _, true) => Some('['),
                    (27, true, false) => Some('!'),
                    (27, _, true) => Some(']'),
                    // Home row
                    (30, _, false) => Some(letter('a')),
                    (31, _, false) => Some(letter('s')),
                    (32, _, false) => Some(letter('d')),
                    (33, _, false) => Some(letter('f')),
                    (34, _, false) => Some(letter('g')),
                    (35, _, false) => Some(letter('h')),
                    (36, _, false) => Some(letter('j')),
                    (37, _, false) => Some(letter('k')),
                    (38, _, false) => Some(letter('l')),
                    (39, false, false) => Some(if is_fr { 'é' } else { 'ö' }),
                    (39, true, false) => Some(if is_fr { 'ö' } else { 'é' }),
                    (40, false, false) => Some(if is_fr { 'à' } else { 'ä' }),
                    (40, true, false) => Some(if is_fr { 'ä' } else { 'à' }),
                    (40, _, true) => Some('{'),
                    (43, false, false) => Some('$'),
                    (43, true, false) => Some('£'),
                    (43, _, true) => Some('}'),
                    // Bottom row
                    (86, false, false) => Some('<'),
                    (86, true, false) => Some('>'),
                    (86, _, true) => Some('\\'),
                    (44, _, false) => Some(letter('y')), // QWERTZ!
                    (45, _, false) => Some(letter('x')),
                    (46, _, false) => Some(letter('c')),
                    (47, _, false) => Some(letter('v')),
                    (48, _, false) => Some(letter('b')),
                    (49, _, false) => Some(letter('n')),
                    (50, _, false) => Some(letter('m')),
                    (51, false, false) => Some(','),
                    (51, true, false) => Some(';'),
                    (52, false, false) => Some('.'),
                    (52, true, false) => Some(':'),
                    (53, false, false) => Some('-'),
                    (53, true, false) => Some('_'),
                    (57, _, _) => Some(' '),
                    _ => None,
                }
            }
            KeyboardLayout::Us => match (code, shift) {
                (2, false) => Some('1'),
                (2, true) => Some('!'),
                (3, false) => Some('2'),
                (3, true) => Some('@'),
                (4, false) => Some('3'),
                (4, true) => Some('#'),
                (5, false) => Some('4'),
                (5, true) => Some('$'),
                (6, false) => Some('5'),
                (6, true) => Some('%'),
                (7, false) => Some('6'),
                (7, true) => Some('^'),
                (8, false) => Some('7'),
                (8, true) => Some('&'),
                (9, false) => Some('8'),
                (9, true) => Some('*'),
                (10, false) => Some('9'),
                (10, true) => Some('('),
                (11, false) => Some('0'),
                (11, true) => Some(')'),
                (12, false) => Some('-'),
                (12, true) => Some('_'),
                (13, false) => Some('='),
                (13, true) => Some('+'),
                (16, _) => Some(letter('q')),
                (17, _) => Some(letter('w')),
                (18, _) => Some(letter('e')),
                (19, _) => Some(letter('r')),
                (20, _) => Some(letter('t')),
                (21, _) => Some(letter('y')), // QWERTY
                (22, _) => Some(letter('u')),
                (23, _) => Some(letter('i')),
                (24, _) => Some(letter('o')),
                (25, _) => Some(letter('p')),
                (26, false) => Some('['),
                (26, true) => Some('{'),
                (27, false) => Some(']'),
                (27, true) => Some('}'),
                (30, _) => Some(letter('a')),
                (31, _) => Some(letter('s')),
                (32, _) => Some(letter('d')),
                (33, _) => Some(letter('f')),
                (34, _) => Some(letter('g')),
                (35, _) => Some(letter('h')),
                (36, _) => Some(letter('j')),
                (37, _) => Some(letter('k')),
                (38, _) => Some(letter('l')),
                (39, false) => Some(';'),
                (39, true) => Some(':'),
                (40, false) => Some('\''),
                (40, true) => Some('"'),
                (41, false) => Some('`'),
                (41, true) => Some('~'),
                (43, false) => Some('\\'),
                (43, true) => Some('|'),
                (44, _) => Some(letter('z')), // QWERTY
                (45, _) => Some(letter('x')),
                (46, _) => Some(letter('c')),
                (47, _) => Some(letter('v')),
                (48, _) => Some(letter('b')),
                (49, _) => Some(letter('n')),
                (50, _) => Some(letter('m')),
                (51, false) => Some(','),
                (51, true) => Some('<'),
                (52, false) => Some('.'),
                (52, true) => Some('>'),
                (53, false) => Some('/'),
                (53, true) => Some('?'),
                (57, _) => Some(' '),
                (74, _) => Some('-'),
                (78, _) => Some('+'),
                (83, _) => Some('.'),
                (98, _) => Some('/'),
                _ => None,
            },
        }
        .or_else(|| match code {
            74 => Some('-'),
            78 => Some('+'),
            83 => Some('.'),
            98 => Some('/'),
            55 => Some('*'),
            _ => None,
        })
    }

    /// Maps a Linux evdev keycode to a canonical XKB keysym name used by [`crate::input::keybinds::match_keybind`].
    ///
    /// Digits (`2..=11`) always map to `"1"..="0"` even when `Shift` is held so
    /// `Super+Shift+1..9` works identically on Swiss-French (`ch-fr`) and US layouts.
    /// Alphabetic keys honor the active layout (`ch(fr)` QWERTZ swaps `y` and `z`).
    pub fn keysym_for_evdev(&self, keycode: u32) -> Option<String> {
        match keycode {
            1 => return Some("Escape".to_string()),
            2 => return Some("1".to_string()),
            3 => return Some("2".to_string()),
            4 => return Some("3".to_string()),
            5 => return Some("4".to_string()),
            6 => return Some("5".to_string()),
            7 => return Some("6".to_string()),
            8 => return Some("7".to_string()),
            9 => return Some("8".to_string()),
            10 => return Some("9".to_string()),
            11 => return Some("0".to_string()),
            14 => return Some("BackSpace".to_string()),
            15 => return Some("Tab".to_string()),
            28 => return Some("Return".to_string()),
            57 => return Some("space".to_string()),
            96 => return Some("KP_Enter".to_string()),
            103 => return Some("Up".to_string()),
            105 => return Some("Left".to_string()),
            106 => return Some("Right".to_string()),
            108 => return Some("Down".to_string()),
            _ => {}
        }

        // Look up unshifted base character under the active layout so Super+Shift+<letter>
        // still yields the canonical layout-aware keysym.
        let ch = self.lookup_char(keycode, false, false)?;
        if ch == ' ' {
            Some("space".to_string())
        } else {
            Some(ch.to_ascii_lowercase().to_string())
        }
    }
}
