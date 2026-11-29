//! `vte::Perform` ANSI stream processor, ESC sequence handler, SGR mouse
//! encoder, and bracketed-paste encoder.

use crate::ansi::csi::dispatch_csi;
use crate::ansi::osc::parse_osc;
use crate::grid::TerminalGrid;
use vte::{Params, Perform};

/// Feeds raw PTY byte streams into a [`TerminalGrid`] via `vte::Parser`.
pub struct AnsiProcessor {
    parser: vte::Parser,
    pub grid: TerminalGrid,
}

impl AnsiProcessor {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            parser: vte::Parser::new(),
            grid: TerminalGrid::new(cols, rows),
        }
    }

    pub fn advance(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.grid, bytes);
    }

    /// Encodes a pasted string respecting `?2004` bracketed paste mode.
    pub fn encode_paste(&self, text: &str) -> Vec<u8> {
        if self.grid.modes.bracketed_paste {
            let mut out = Vec::with_capacity(text.len() + 12);
            out.extend_from_slice(b"\x1b[200~");
            out.extend_from_slice(text.as_bytes());
            out.extend_from_slice(b"\x1b[201~");
            out
        } else {
            text.as_bytes().to_vec()
        }
    }

    /// Encodes an SGR (`?1006`) mouse press/release event at 1-based `(col, row)`.
    pub fn encode_mouse_sgr(&self, button: u8, col_0: usize, row_0: usize, pressed: bool) -> Option<Vec<u8>> {
        if !self.grid.modes.sgr_mouse {
            return None;
        }
        let suffix = if pressed { 'M' } else { 'm' };
        let seq = format!("\x1b[<{button};{};{}{suffix}", col_0 + 1, row_0 + 1);
        Some(seq.into_bytes())
    }
}

impl Perform for TerminalGrid {
    fn print(&mut self, c: char) {
        self.put_char(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            0x07 => self.bell_count = self.bell_count.saturating_add(1),
            0x08 => self.cursor_col = self.cursor_col.saturating_sub(1),
            b'\t' => self.tab_forward(),
            b'\n' | 0x0B | 0x0C => {
                self.newline();
                if self.modes.linefeed_newline {
                    self.cursor_col = 0;
                }
            }
            b'\r' => {
                self.cursor_col = 0;
                self.pending_wrap = false;
            }
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if ignore {
            return;
        }
        if intermediates.is_empty() {
            match byte {
                // DECSC: Save cursor & SGR
                b'7' => self.save_cursor(),
                // DECRC: Restore cursor & SGR
                b'8' => self.restore_cursor(),
                // IND: Index (move down 1 line, scrolling if at bottom margin)
                b'D' => self.newline(),
                // NEL: Next Line
                b'E' => {
                    self.cursor_col = 0;
                    self.newline();
                }
                // HTS: Horizontal Tab Set
                b'H' => self.set_tab_stop_at_cursor(),
                // RI: Reverse Index (move up 1 line, scrolling down if at top margin)
                b'M' => self.reverse_index(),
                // RIS: Full terminal reset
                b'c' => self.full_reset(),
                // DECKPAM / DECKPNM
                b'=' => self.modes.app_keypad = true,
                b'>' => self.modes.app_keypad = false,
                _ => {}
            }
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        dispatch_csi(self, params, intermediates, ignore, action);
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        for ev in parse_osc(params) {
            self.apply_osc_event(ev);
        }
    }
}
