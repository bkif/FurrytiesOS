//! Incremental syntax highlighting cache for open editor documents.

pub mod languages;
pub mod lexer;
pub mod theme_map;

pub use languages::LanguageId;
pub use lexer::{lex_line, LineLexState, SyntaxToken, TokenKind};
pub use theme_map::token_color;

use crate::buffer::TextBuffer;

/// Cached per-line token and end-of-line lexer state enabling incremental re-highlighting.
#[derive(Debug, Clone, Default)]
pub struct SyntaxCache {
    pub language: LanguageId,
    line_tokens: Vec<Vec<SyntaxToken>>,
    line_end_states: Vec<LineLexState>,
    synced_version: u64,
}

impl SyntaxCache {
    pub fn new(language: LanguageId) -> Self {
        Self {
            language,
            line_tokens: Vec::new(),
            line_end_states: Vec::new(),
            synced_version: 0,
        }
    }

    /// Synchronizes cached tokens with `buf`, stopping early once outgoing line state stabilizes.
    pub fn sync(&mut self, buf: &TextBuffer, start_line: usize) {
        if self.synced_version == buf.version && self.line_tokens.len() == buf.len_lines() {
            return;
        }
        let line_count = buf.len_lines();
        self.line_tokens.resize_with(line_count, Vec::new);
        self.line_end_states.resize(line_count, LineLexState::default());

        let begin = start_line.min(line_count);
        let mut state = if begin == 0 {
            LineLexState::default()
        } else {
            self.line_end_states[begin - 1]
        };

        for idx in begin..line_count {
            let line = buf.line(idx).unwrap_or_default();
            let (tokens, next_state) = lex_line(self.language, &line, state);
            let prev_end = self.line_end_states[idx];
            self.line_tokens[idx] = tokens;
            self.line_end_states[idx] = next_state;
            state = next_state;
            // Early exit optimization if we're past edited region and state converged
            if idx > begin && next_state == prev_end && self.synced_version != 0 {
                // Continue only when full initial pass hasn't happened
                if self.synced_version + 1 == buf.version {
                    break;
                }
            }
        }
        self.synced_version = buf.version;
    }

    pub fn tokens_for_line(&self, line_idx: usize) -> &[SyntaxToken] {
        self.line_tokens
            .get(line_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}
