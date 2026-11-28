//! Custom ANSI box-drawing tables (key-value and multi-column) and Unicode block sparklines.

const SPARK_BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// Renders a normalized `[0.0, 1.0]` sample series as a compact Unicode sparkline.
pub fn render_sparkline(samples: &[f32]) -> String {
    samples
        .iter()
        .map(|&v| {
            let idx = ((v.clamp(0.0, 1.0) * 7.0).round() as usize).min(7);
            SPARK_BLOCKS[idx]
        })
        .collect()
}

/// Strips ANSI CSI escape codes to measure visible terminal column width accurately.
pub fn visible_width(s: &str) -> usize {
    let mut count = 0usize;
    let mut in_esc = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if in_esc {
            if c.is_ascii_alphabetic() {
                in_esc = false;
            }
            continue;
        }
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            in_esc = true;
            continue;
        }
        count += 1;
    }
    count
}

fn pad_visible(s: &str, target_width: usize) -> String {
    let vis = visible_width(s);
    if vis >= target_width {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(target_width - vis))
    }
}

/// Renders a bordered two-column key/value table using Unicode box-drawing characters.
pub fn render_kv_table(title: &str, rows: &[(&str, String)]) -> String {
    let key_w = rows
        .iter()
        .map(|(k, _)| visible_width(k))
        .max()
        .unwrap_or(8)
        .max(8);
    let val_w = rows
        .iter()
        .map(|(_, v)| visible_width(v))
        .max()
        .unwrap_or(16)
        .max(visible_width(title));

    let inner_w = key_w + val_w + 5;
    let mut out = String::new();
    out.push_str(&format!("┌{}┐\n", "─".repeat(inner_w)));
    out.push_str(&format!("│ {} │\n", pad_visible(title, inner_w - 2)));
    out.push_str(&format!(
        "├{}┬{}┤\n",
        "─".repeat(key_w + 2),
        "─".repeat(val_w + 2)
    ));
    for (k, v) in rows {
        out.push_str(&format!(
            "│ {} │ {} │\n",
            pad_visible(k, key_w),
            pad_visible(v, val_w)
        ));
    }
    out.push_str(&format!(
        "└{}┴{}┘\n",
        "─".repeat(key_w + 2),
        "─".repeat(val_w + 2)
    ));
    out
}

/// Renders a multi-column Unicode bordered data table.
pub fn render_grid_table(headers: &[&str], rows: &[Vec<String>]) -> String {
    if headers.is_empty() {
        return String::new();
    }
    let mut widths: Vec<usize> = headers.iter().map(|h| visible_width(h)).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if let Some(w) = widths.get_mut(i) {
                *w = (*w).max(visible_width(cell));
            }
        }
    }

    let make_border = |left: char, mid: char, right: char| -> String {
        let segs: Vec<String> = widths.iter().map(|&w| "─".repeat(w + 2)).collect();
        format!("{left}{}{right}\n", segs.join(&mid.to_string()))
    };

    let mut out = String::new();
    out.push_str(&make_border('┌', '┬', '┐'));

    out.push('│');
    for (i, h) in headers.iter().enumerate() {
        out.push_str(&format!(" {} │", pad_visible(h, widths[i])));
    }
    out.push('\n');

    out.push_str(&make_border('├', '┼', '┤'));
    for row in rows {
        out.push('│');
        for (i, &w) in widths.iter().enumerate() {
            let cell = row.get(i).map(String::as_str).unwrap_or("");
            out.push_str(&format!(" {} │", pad_visible(cell, w)));
        }
        out.push('\n');
    }
    out.push_str(&make_border('└', '┴', '┘'));
    out
}
