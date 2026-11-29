//! Full VT100/VT220/xterm CSI (`ESC [`) command dispatcher.

use crate::ansi::modes::ModeSideEffect;
use crate::config::CursorStyle;
use crate::grid::TerminalGrid;
use vte::Params;

/// Dispatches a parsed `vte` CSI sequence onto `grid`.
pub fn dispatch_csi(
    grid: &mut TerminalGrid,
    params: &Params,
    intermediates: &[u8],
    ignore: bool,
    action: char,
) {
    if ignore {
        return;
    }

    let is_private = intermediates.contains(&b'?');
    let is_space = intermediates.contains(&b' ');
    let is_gt = intermediates.contains(&b'>');

    let p0 = param_or(params, 0, 0);
    let p1_or_1 = param_or_nonzero(params, 0, 1);
    let p2_or_1 = param_or_nonzero(params, 1, 1);

    match action {
        // Cursor Up (CUU)
        'A' => grid.move_cursor_up(p1_or_1),
        // Cursor Down (CUD)
        'B' | 'e' => grid.move_cursor_down(p1_or_1),
        // Cursor Forward (CUF)
        'C' | 'a' => grid.move_cursor_right(p1_or_1),
        // Cursor Backward (CUB)
        'D' => grid.move_cursor_left(p1_or_1),
        // Cursor Next Line (CNL)
        'E' => {
            grid.move_cursor_down(p1_or_1);
            grid.set_cursor_col(0);
        }
        // Cursor Previous Line (CPL)
        'F' => {
            grid.move_cursor_up(p1_or_1);
            grid.set_cursor_col(0);
        }
        // Cursor Horizontal Absolute (CHA)
        'G' | '`' => grid.set_cursor_col(p1_or_1.saturating_sub(1)),
        // Cursor Position (CUP / HVP)
        'H' | 'f' => grid.set_cursor_pos(p1_or_1.saturating_sub(1), p2_or_1.saturating_sub(1)),
        // Cursor Vertical Position Absolute (VPA)
        'd' => grid.set_cursor_row(p1_or_1.saturating_sub(1)),
        // Cursor Forward Tabulation (CHT)
        'I' => {
            for _ in 0..p1_or_1 {
                grid.tab_forward();
            }
        }
        // Cursor Backward Tabulation (CBT)
        'Z' => {
            for _ in 0..p1_or_1 {
                grid.tab_backward();
            }
        }
        // Erase in Display (ED)
        'J' => match p0 {
            0 => grid.erase_display_below(),
            1 => grid.erase_display_above(),
            2 => grid.clear_screen(),
            3 => {
                grid.clear_screen();
                grid.scrollback.clear();
            }
            _ => {}
        },
        // Erase in Line (EL)
        'K' => match p0 {
            0 => grid.erase_line_right(),
            1 => grid.erase_line_left(),
            2 => grid.erase_line_all(),
            _ => {}
        },
        // Insert Blank Characters (ICH)
        '@' => grid.insert_blank_chars(p1_or_1),
        // Delete Characters (DCH)
        'P' => grid.delete_chars(p1_or_1),
        // Erase Characters (ECH)
        'X' => grid.erase_chars(p1_or_1),
        // Insert Lines (IL)
        'L' => grid.insert_lines(p1_or_1),
        // Delete Lines (DL)
        'M' => grid.delete_lines(p1_or_1),
        // Scroll Up (SU)
        'S' => grid.scroll_up_region(p1_or_1),
        // Scroll Down (SD)
        'T' => grid.scroll_down_region(p1_or_1),
        // Repeat preceding graphic character (REP)
        'b' => grid.repeat_last_char(p1_or_1),
        // Device Attributes (DA1 / DA2)
        'c' => {
            if is_gt {
                // Secondary DA: VT220 compatible Furryties Terminal
                grid.push_pty_response(b"\x1b[>1;100;0c");
            } else if p0 == 0 {
                // Primary DA: VT220 with ANSI color
                grid.push_pty_response(b"\x1b[?62;22c");
            }
        }
        // Tab Clear (TBC)
        'g' => match p0 {
            0 => grid.clear_tab_stop_at_cursor(),
            3 => grid.clear_all_tab_stops(),
            _ => {}
        },
        // Set Mode / Reset Mode (SM / RM / DECSET / DECRST)
        'h' | 'l' => {
            let enable = action == 'h';
            for sub in params.iter() {
                if let Some(&p) = sub.first() {
                    if is_private {
                        match grid.modes.set_dec_private(p, enable) {
                            ModeSideEffect::EnterAltScreen { save_cursor, clear } => {
                                grid.enter_alt_screen(save_cursor, clear);
                            }
                            ModeSideEffect::LeaveAltScreen { restore_cursor } => {
                                grid.leave_alt_screen(restore_cursor);
                            }
                            ModeSideEffect::ResetCursorToHome => grid.set_cursor_pos(0, 0),
                            ModeSideEffect::None => {}
                        }
                    } else {
                        grid.modes.set_ansi_mode(p, enable);
                    }
                }
            }
        }
        // SGR attributes & colors
        'm' => {
            grid.sgr.apply_vte_params(params);
            grid.sync_active_sgr_fields();
        }
        // Device Status Report (DSR)
        'n' => match p0 {
            5 => grid.push_pty_response(b"\x1b[0n"),
            6 => {
                let row = grid.cursor_row + 1;
                let col = grid.cursor_col + 1;
                let resp = format!("\x1b[{row};{col}R");
                grid.push_pty_response(resp.as_bytes());
            }
            _ => {}
        },
        // DECSCUSR Cursor Style (`CSI Ps SP q`)
        'q' if is_space => {
            let (style, blink) = match p0 {
                0 | 1 => (CursorStyle::Block, true),
                2 => (CursorStyle::Block, false),
                3 => (CursorStyle::Underline, true),
                4 => (CursorStyle::Underline, false),
                5 => (CursorStyle::Beam, true),
                6 => (CursorStyle::Beam, false),
                _ => (CursorStyle::Block, true),
            };
            grid.cursor_style = style;
            grid.modes.cursor_blink = blink;
        }
        // DECSTBM Set Top and Bottom Margins (Scroll Region)
        'r' if !is_private => {
            let top = param_or_nonzero(params, 0, 1).saturating_sub(1);
            let bottom = param_or_nonzero(params, 1, grid.rows).saturating_sub(1);
            grid.set_scroll_region(top, bottom);
        }
        // Save Cursor (SCOSC)
        's' if !is_private => grid.save_cursor(),
        // Restore Cursor (SCORC)
        'u' if !is_private => grid.restore_cursor(),
        _ => {}
    }
}

fn param_or(params: &Params, idx: usize, default: usize) -> usize {
    params
        .iter()
        .nth(idx)
        .and_then(|s| s.first().copied())
        .map(|v| v as usize)
        .unwrap_or(default)
}

fn param_or_nonzero(params: &Params, idx: usize, default: usize) -> usize {
    let v = param_or(params, idx, default);
    if v == 0 { default } else { v }
}
