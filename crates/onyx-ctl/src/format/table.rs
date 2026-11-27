//! Custom ANSI box-drawing table and Unicode block sparkline formatter for `onyx-ctl`.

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

/// Renders a bordered two-column key/value table using Unicode box-drawing characters.
pub fn render_kv_table(title: &str, rows: &[(&str, String)]) -> String {
    let key_w = rows
        .iter()
        .map(|(k, _)| k.chars().count())
        .max()
        .unwrap_or(8)
        .max(8);
    let val_w = rows
        .iter()
        .map(|(_, v)| v.chars().count())
        .max()
        .unwrap_or(16)
        .max(title.chars().count());

    let inner_w = key_w + val_w + 5;
    let mut out = String::new();
    out.push_str(&format!("┌{}┐\n", "─".repeat(inner_w)));
    out.push_str(&format!("│ {:<width$} │\n", title, width = inner_w - 2));
    out.push_str(&format!("├{}┬{}┤\n", "─".repeat(key_w + 2), "─".repeat(val_w + 2)));
    for (k, v) in rows {
        out.push_str(&format!("│ {:<kw$} │ {:<vw$} │\n", k, v, kw = key_w, vw = val_w));
    }
    out.push_str(&format!("└{}┴{}┘\n", "─".repeat(key_w + 2), "─".repeat(val_w + 2)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_sparkline_and_table() {
        assert_eq!(render_sparkline(&[0.0, 0.5, 1.0]), "▁▅█");
        let tbl = render_kv_table("Onyx OS", &[("Profile", "gaming".into())]);
        assert!(tbl.contains("Onyx OS"));
        assert!(tbl.contains("gaming"));
    }
}
