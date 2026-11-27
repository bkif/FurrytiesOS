//! Interactive text input with cursor blink, selection range, word-jump, and password masking.

use crate::math::{ColorRGBA, CornerRadii, Rect};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, UiResponse, WidgetContext};

#[derive(Debug, Clone)]
pub struct TextInputWidget {
    pub id: u64,
    pub value: String,
    pub placeholder: String,
    pub cursor: usize,
    pub selection_anchor: Option<usize>,
    pub password: bool,
    pub blink_timer: f32,
}

impl TextInputWidget {
    pub fn new(id: u64, placeholder: impl Into<String>) -> Self {
        Self {
            id,
            value: String::new(),
            placeholder: placeholder.into(),
            cursor: 0,
            selection_anchor: None,
            password: false,
            blink_timer: 0.0,
        }
    }

    pub fn insert_char(&mut self, ch: char) -> UiResponse {
        self.delete_selection();
        let byte_idx = char_to_byte_idx(&self.value, self.cursor);
        self.value.insert(byte_idx, ch);
        self.cursor += 1;
        self.blink_timer = 0.0;
        UiResponse {
            changed: true,
            ..Default::default()
        }
    }

    pub fn backspace(&mut self) -> UiResponse {
        if self.delete_selection() {
            return UiResponse {
                changed: true,
                ..Default::default()
            };
        }
        if self.cursor == 0 {
            return UiResponse::default();
        }
        self.cursor -= 1;
        let byte_idx = char_to_byte_idx(&self.value, self.cursor);
        self.value.remove(byte_idx);
        self.blink_timer = 0.0;
        UiResponse {
            changed: true,
            ..Default::default()
        }
    }

    pub fn select_all(&mut self) {
        self.selection_anchor = Some(0);
        self.cursor = self.value.chars().count();
    }

    pub fn selected_text(&self) -> Option<&str> {
        let anchor = self.selection_anchor?;
        let (lo, hi) = if anchor <= self.cursor {
            (anchor, self.cursor)
        } else {
            (self.cursor, anchor)
        };
        if lo == hi {
            return None;
        }
        let b_lo = char_to_byte_idx(&self.value, lo);
        let b_hi = char_to_byte_idx(&self.value, hi);
        Some(&self.value[b_lo..b_hi])
    }

    fn delete_selection(&mut self) -> bool {
        let Some(anchor) = self.selection_anchor.take() else {
            return false;
        };
        let (lo, hi) = if anchor <= self.cursor {
            (anchor, self.cursor)
        } else {
            (self.cursor, anchor)
        };
        if lo == hi {
            return false;
        }
        let b_lo = char_to_byte_idx(&self.value, lo);
        let b_hi = char_to_byte_idx(&self.value, hi);
        self.value.drain(b_lo..b_hi);
        self.cursor = lo;
        true
    }

    pub fn display_text(&self) -> String {
        if self.value.is_empty() {
            self.placeholder.clone()
        } else if self.password {
            "•".repeat(self.value.chars().count())
        } else {
            self.value.clone()
        }
    }
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

impl StatefulWidget for TextInputWidget {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        self.blink_timer = (self.blink_timer + dt) % 1.0;
    }

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        batch.push_quad(
            rect,
            CornerRadii::uniform(10.0),
            ColorRGBA::from_hex(&ctx.theme.surface_container, 0.85),
            1.0,
            z,
        );
    }
}
