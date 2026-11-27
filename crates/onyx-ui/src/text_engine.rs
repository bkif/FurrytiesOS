//! Word-wrapping text shaper, ellipsis truncation, caret positioning, and
//! selection range hit-testing.

use crate::math::Vec2;

/// A single laid-out line of text with byte range and advance width.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedLine {
    pub text: String,
    pub start_byte: usize,
    pub end_byte: usize,
    pub width_px: f32,
}

/// Result of shaping a paragraph within a maximum width.
#[derive(Debug, Clone)]
pub struct ShapedText {
    pub lines: Vec<ShapedLine>,
    pub line_height: f32,
    pub total_size: Vec2,
}

/// Monospace/proportional approximate text shaper for fast layout & caret math.
#[derive(Debug, Clone, Copy)]
pub struct TextShaper {
    pub font_size: f32,
    pub char_advance_ratio: f32,
    pub line_height_ratio: f32,
}

impl TextShaper {
    pub const fn new(font_size: f32) -> Self {
        Self {
            font_size,
            char_advance_ratio: 0.56,
            line_height_ratio: 1.35,
        }
    }

    #[inline]
    pub fn char_width(self, ch: char) -> f32 {
        let base = self.font_size * self.char_advance_ratio;
        match ch {
            ' ' | 'i' | 'l' | '!' | '.' | ',' | ':' | ';' => base * 0.65,
            'm' | 'w' | 'M' | 'W' => base * 1.35,
            _ => base,
        }
    }

    pub fn measure_str(self, s: &str) -> f32 {
        s.chars().map(|c| self.char_width(c)).sum()
    }

    /// Word-wraps `text` into lines fitting within `max_width`, optionally
    /// truncating the final line with `…` if `max_lines` is exceeded.
    pub fn shape(self, text: &str, max_width: f32, max_lines: Option<usize>) -> ShapedText {
        let line_height = self.font_size * self.line_height_ratio;
        let mut lines = Vec::new();
        let mut byte_offset = 0usize;

        for raw_line in text.split('\n') {
            if raw_line.is_empty() {
                lines.push(ShapedLine {
                    text: String::new(),
                    start_byte: byte_offset,
                    end_byte: byte_offset,
                    width_px: 0.0,
                });
                byte_offset += 1;
                continue;
            }

            let mut cur = String::new();
            let mut cur_w = 0.0f32;
            let mut line_start = byte_offset;

            for word in raw_line.split_inclusive(' ') {
                let ww = self.measure_str(word);
                if !cur.is_empty() && cur_w + ww > max_width {
                    let end = line_start + cur.len();
                    lines.push(ShapedLine {
                        text: cur.trim_end().to_string(),
                        start_byte: line_start,
                        end_byte: end,
                        width_px: cur_w,
                    });
                    line_start = end;
                    cur.clear();
                    cur_w = 0.0;
                }
                cur.push_str(word);
                cur_w += ww;
            }

            if !cur.is_empty() {
                let end = line_start + cur.len();
                lines.push(ShapedLine {
                    text: cur.trim_end().to_string(),
                    start_byte: line_start,
                    end_byte: end,
                    width_px: cur_w,
                });
            }
            byte_offset += raw_line.len() + 1;
        }

        if let Some(limit) = max_lines {
            if lines.len() > limit && limit > 0 {
                lines.truncate(limit);
                if let Some(last) = lines.last_mut() {
                    if !last.text.ends_with('…') {
                        last.text.push('…');
                        last.width_px = self.measure_str(&last.text);
                    }
                }
            }
        }

        let max_w = lines.iter().map(|l| l.width_px).fold(0.0f32, f32::max);
        let total_h = lines.len().max(1) as f32 * line_height;
        ShapedText {
            lines,
            line_height,
            total_size: Vec2::new(max_w, total_h),
        }
    }

    /// Maps a horizontal pixel offset `x` within a single line to the nearest
    /// character index for cursor caret placement.
    pub fn hit_test_char_index(self, line: &str, x: f32) -> usize {
        if x <= 0.0 {
            return 0;
        }
        let mut acc = 0.0f32;
        for (idx, ch) in line.chars().enumerate() {
            let w = self.char_width(ch);
            if x < acc + w * 0.5 {
                return idx;
            }
            acc += w;
        }
        line.chars().count()
    }
}
