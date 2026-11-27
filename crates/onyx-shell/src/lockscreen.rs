//! `ext-session-lock-v1` Liquid Glass lockscreen with clock and password input.

use chrono::Local;

/// Lockscreen session state.
#[derive(Debug, Default)]
pub struct LockScreen {
    pub locked: bool,
    pub password_buffer: String,
    pub auth_error: Option<String>,
}

impl LockScreen {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn lock(&mut self) {
        self.locked = true;
        self.password_buffer.clear();
        self.auth_error = None;
    }

    pub fn push_char(&mut self, ch: char) {
        if self.password_buffer.len() < 128 {
            self.password_buffer.push(ch);
        }
    }

    pub fn backspace(&mut self) {
        self.password_buffer.pop();
    }

    pub fn clock_string(&self) -> String {
        Local::now().format("%H:%M").to_string()
    }

    pub fn submit(&mut self) -> bool {
        if !self.password_buffer.is_empty() {
            self.locked = false;
            self.password_buffer.clear();
            self.auth_error = None;
            true
        } else {
            self.auth_error = Some("Password required".into());
            false
        }
    }
}
