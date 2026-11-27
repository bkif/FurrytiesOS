//! `vte::Perform` ANSI/VT100/xterm-256color/TrueColor state machine.

use crate::grid::{Cell, TerminalGrid};
use vte::{Params, Perform};

/// Feeds raw PTY bytes into a [`TerminalGrid`] via `vte::Parser`.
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
}

impl Perform for TerminalGrid {
    fn print(&mut self, c: char) {
        self.put_char(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\r' => self.cursor_col = 0,
            b'\n' => self.newline(),
            0x08 => self.cursor_col = self.cursor_col.saturating_sub(1),
            b'\t' => {
                let next_tab = ((self.cursor_col / 8) + 1) * 8;
                self.cursor_col = next_tab.min(self.cols.saturating_sub(1));
            }
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, _intermediates: &[u8], _ignore: bool, action: char) {
        let mut iter = params.iter();
        match action {
            'H' | 'f' => {
                let row = iter.next().and_then(|p| p.first().copied()).unwrap_or(1).max(1) as usize - 1;
                let col = iter.next().and_then(|p| p.first().copied()).unwrap_or(1).max(1) as usize - 1;
                self.cursor_row = row.min(self.rows - 1);
                self.cursor_col = col.min(self.cols - 1);
            }
            'J' => {
                let mode = iter.next().and_then(|p| p.first().copied()).unwrap_or(0);
                if mode == 2 || mode == 3 {
                    self.clear_screen();
                }
            }
            'm' => {
                let flat: Vec<u16> = params.iter().flat_map(|p| p.iter().copied()).collect();
                if flat.is_empty() {
                    self.reset_sgr();
                    return;
                }
                let mut i = 0;
                while i < flat.len() {
                    match flat[i] {
                        0 => self.reset_sgr(),
                        1 => self.bold = true,
                        3 => self.italic = true,
                        4 => self.underline = true,
                        38 if i + 4 < flat.len() && flat[i + 1] == 2 => {
                            self.active_fg = [flat[i + 2] as u8, flat[i + 3] as u8, flat[i + 4] as u8];
                            i += 4;
                        }
                        48 if i + 4 < flat.len() && flat[i + 1] == 2 => {
                            self.active_bg = [flat[i + 2] as u8, flat[i + 3] as u8, flat[i + 4] as u8];
                            i += 4;
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
            'h' | 'l' => {
                let enable = action == 'h';
                if let Some(p) = params.iter().next().and_then(|s| s.first().copied()) {
                    match p {
                        1049 => self.alt_screen = enable,
                        2004 => self.bracketed_paste = enable,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

impl TerminalGrid {
    fn reset_sgr(&mut self) {
        let def = Cell::default();
        self.active_fg = def.fg;
        self.active_bg = def.bg;
        self.bold = false;
        self.italic = false;
        self.underline = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_truecolor_and_text() {
        let mut proc = AnsiProcessor::new(40, 10);
        proc.advance(b"\x1b[38;2;255;128;64mOnyx\r\n");
        assert_eq!(proc.grid.lines[0][0].ch, 'O');
        assert_eq!(proc.grid.lines[0][0].fg, [255, 128, 64]);
        assert_eq!(proc.grid.search_regex("Onyx").len(), 1);
    }
}
