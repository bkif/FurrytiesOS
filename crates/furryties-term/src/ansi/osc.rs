//! OSC (Operating System Command) sequence handler supporting:
//! - `OSC 0/1/2`: Window & icon title
//! - `OSC 4`: Dynamic 256-color palette override
//! - `OSC 7`: Working directory URI (`file://host/path`) with percent decoding
//! - `OSC 8`: Hyperlinks (`id=...:uri`)
//! - `OSC 9;4`: ConEmu/Windows Terminal/Ghostty progress indicator
//! - `OSC 10/11/12`: Dynamic foreground/background/cursor color
//! - `OSC 52`: Base64 clipboard write & query
//! - `OSC 133`: FinalTerm / shell integration semantic prompt marks (`A/B/C/D`)

use crate::ansi::sgr::parse_hex_rgb;

/// Shell integration semantic mark (`OSC 133;A/B/C/D`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptMarkKind {
    /// `A`: Prompt start.
    PromptStart,
    /// `B`: Command input start.
    CommandStart,
    /// `C`: Command execution / output start.
    OutputStart,
    /// `D`: Command finished with exit code.
    CommandFinished(i32),
}

/// Progress bar state reported via `OSC 9;4;state;progress`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OscProgressState {
    #[default]
    Hidden,
    Normal(u8),
    Error(u8),
    Indeterminate,
    Paused(u8),
}

/// Decoded high-level OSC event applied to [`crate::grid::TerminalGrid`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OscEvent {
    SetTitle(String),
    SetIconTitle(String),
    SetWorkingDir(String),
    SetHyperlink { id: Option<String>, uri: Option<String> },
    SetPaletteColor { index: u8, rgb: [u8; 3] },
    SetDefaultFg([u8; 3]),
    SetDefaultBg([u8; 3]),
    SetCursorColor([u8; 3]),
    ClipboardCopy { target: String, text: String },
    Progress(OscProgressState),
    PromptMark(PromptMarkKind),
}

/// Parses raw `vte` OSC parameter byte slices into structured [`OscEvent`]s.
pub fn parse_osc(params: &[&[u8]]) -> Vec<OscEvent> {
    let Some(code_bytes) = params.first() else {
        return Vec::new();
    };
    let Ok(code_str) = std::str::from_utf8(code_bytes) else {
        return Vec::new();
    };
    let mut events = Vec::new();

    match code_str {
        "0" => {
            if let Some(title) = params.get(1).and_then(|b| std::str::from_utf8(b).ok()) {
                events.push(OscEvent::SetTitle(title.to_string()));
                events.push(OscEvent::SetIconTitle(title.to_string()));
            }
        }
        "1" => {
            if let Some(title) = params.get(1).and_then(|b| std::str::from_utf8(b).ok()) {
                events.push(OscEvent::SetIconTitle(title.to_string()));
            }
        }
        "2" => {
            if let Some(title) = params.get(1).and_then(|b| std::str::from_utf8(b).ok()) {
                events.push(OscEvent::SetTitle(title.to_string()));
            }
        }
        "4" => {
            // Pairs of `index;color`
            let mut i = 1;
            while i + 1 < params.len() {
                if let (Ok(idx_s), Ok(col_s)) = (
                    std::str::from_utf8(params[i]),
                    std::str::from_utf8(params[i + 1]),
                ) {
                    if let (Ok(index), Some(rgb)) = (idx_s.parse::<u8>(), parse_hex_rgb(col_s)) {
                        events.push(OscEvent::SetPaletteColor { index, rgb });
                    }
                }
                i += 2;
            }
        }
        "7" => {
            if let Some(uri) = params.get(1).and_then(|b| std::str::from_utf8(b).ok()) {
                if let Some(path) = parse_file_uri(uri) {
                    events.push(OscEvent::SetWorkingDir(path));
                }
            }
        }
        "8" => {
            let meta = params
                .get(1)
                .and_then(|b| std::str::from_utf8(b).ok())
                .unwrap_or("");
            let uri = params
                .get(2)
                .and_then(|b| std::str::from_utf8(b).ok())
                .unwrap_or("");
            if uri.is_empty() {
                events.push(OscEvent::SetHyperlink {
                    id: None,
                    uri: None,
                });
            } else {
                let id = meta
                    .split(':')
                    .find_map(|kv| kv.strip_prefix("id="))
                    .map(ToString::to_string);
                events.push(OscEvent::SetHyperlink {
                    id,
                    uri: Some(uri.to_string()),
                });
            }
        }
        "9" => {
            if params.get(1) == Some(&&b"4"[..]) {
                let state = params
                    .get(2)
                    .and_then(|b| std::str::from_utf8(b).ok())
                    .unwrap_or("0");
                let pct = params
                    .get(3)
                    .and_then(|b| std::str::from_utf8(b).ok())
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(0)
                    .min(100);
                let prog = match state {
                    "0" => OscProgressState::Hidden,
                    "1" => OscProgressState::Normal(pct),
                    "2" => OscProgressState::Error(pct),
                    "3" => OscProgressState::Indeterminate,
                    "4" => OscProgressState::Paused(pct),
                    _ => OscProgressState::Hidden,
                };
                events.push(OscEvent::Progress(prog));
            }
        }
        "10" => {
            if let Some(rgb) = params
                .get(1)
                .and_then(|b| std::str::from_utf8(b).ok())
                .and_then(parse_hex_rgb)
            {
                events.push(OscEvent::SetDefaultFg(rgb));
            }
        }
        "11" => {
            if let Some(rgb) = params
                .get(1)
                .and_then(|b| std::str::from_utf8(b).ok())
                .and_then(parse_hex_rgb)
            {
                events.push(OscEvent::SetDefaultBg(rgb));
            }
        }
        "12" => {
            if let Some(rgb) = params
                .get(1)
                .and_then(|b| std::str::from_utf8(b).ok())
                .and_then(parse_hex_rgb)
            {
                events.push(OscEvent::SetCursorColor(rgb));
            }
        }
        "52" => {
            if let (Some(target_b), Some(payload_b)) = (params.get(1), params.get(2)) {
                if let (Ok(target), Ok(payload)) = (
                    std::str::from_utf8(target_b),
                    std::str::from_utf8(payload_b),
                ) {
                    if payload != "?" {
                        if let Some(decoded) = decode_base64_utf8(payload) {
                            events.push(OscEvent::ClipboardCopy {
                                target: target.to_string(),
                                text: decoded,
                            });
                        }
                    }
                }
            }
        }
        "133" => {
            if let Some(kind_s) = params.get(1).and_then(|b| std::str::from_utf8(b).ok()) {
                let mark = match kind_s {
                    "A" => Some(PromptMarkKind::PromptStart),
                    "B" => Some(PromptMarkKind::CommandStart),
                    "C" => Some(PromptMarkKind::OutputStart),
                    "D" => {
                        let code = params
                            .get(2)
                            .and_then(|b| std::str::from_utf8(b).ok())
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(0);
                        Some(PromptMarkKind::CommandFinished(code))
                    }
                    _ => None,
                };
                if let Some(m) = mark {
                    events.push(OscEvent::PromptMark(m));
                }
            }
        }
        _ => {}
    }

    events
}

/// Decodes a `file://hostname/encoded%20path` URI into a local POSIX path.
pub fn parse_file_uri(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let slash_idx = rest.find('/')?;
    let raw_path = &rest[slash_idx..];
    Some(percent_decode(raw_path))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Pure-Rust RFC 4648 base64 decoder for `OSC 52` clipboard transfers.
pub fn decode_base64_utf8(input: &str) -> Option<String> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.chunks_exact(4) {
        let a = b64_val(chunk[0])?;
        let b = b64_val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = b64_val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = b64_val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    String::from_utf8(out).ok()
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}
