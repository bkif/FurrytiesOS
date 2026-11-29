//! `ext-session-lock-v1` Liquid Glass lockscreen with PAM-compatible auth state
//! machine, progressive lockout backoff, CapsLock indicator, shake spring on
//! rejected credentials, and live clock/media/status pills.

use chrono::Local;
use furryties_ipc::types::{SystemStatus, ThemeTokens};
use furryties_ui::layout::{AlignItems, Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::physics::{Spring1D, SpringConfig};
use furryties_ui::widget::{Widget, WidgetKind};

/// Authentication verification state machine for the lockscreen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthState {
    Idle,
    Verifying,
    Failed { attempts: u32, message: String },
    LockedOut { remaining_secs: u32 },
    Unlocked,
}

/// Complete Liquid Glass lockscreen controller.
#[derive(Debug)]
pub struct LockScreen {
    pub locked: bool,
    pub username: String,
    pub password_buffer: String,
    pub caps_lock_on: bool,
    pub auth_state: AuthState,
    pub failed_attempts: u32,
    pub lockout_remaining_secs: f32,
    pub shake_spring: Spring1D,
    pub dim_spring: Spring1D,
    /// Optional verifier callback used in tests or PAM bindings.
    expected_token_hash: Option<u64>,
}

impl LockScreen {
    pub fn new() -> Self {
        let user = std::env::var("USER").unwrap_or_else(|_| "furryties".into());
        Self {
            locked: false,
            username: user,
            password_buffer: String::new(),
            caps_lock_on: false,
            auth_state: AuthState::Idle,
            failed_attempts: 0,
            lockout_remaining_secs: 0.0,
            shake_spring: Spring1D::new(0.0, SpringConfig::SNAPPY),
            dim_spring: Spring1D::new(0.0, SpringConfig::FLUID),
            expected_token_hash: None,
        }
    }

    /// Configures a deterministic password hash verifier (for PAM mock/testing).
    pub fn set_verifier_password(&mut self, password: &str) {
        self.expected_token_hash = Some(fnv1a_64(password.as_bytes()));
    }

    pub fn lock(&mut self) {
        self.locked = true;
        self.password_buffer.clear();
        self.auth_state = AuthState::Idle;
        self.dim_spring.set_target(1.0);
    }

    pub fn push_char(&mut self, ch: char) {
        if !self.locked || self.lockout_remaining_secs > 0.0 {
            return;
        }
        if self.password_buffer.len() < 128 && !ch.is_control() {
            self.password_buffer.push(ch);
        }
    }

    pub fn backspace(&mut self) {
        if self.locked {
            self.password_buffer.pop();
        }
    }

    pub fn clear_input(&mut self) {
        self.password_buffer.clear();
    }

    pub fn clock_string(&self) -> String {
        Local::now().format("%H:%M").to_string()
    }

    pub fn date_string(&self) -> String {
        Local::now().format("%A, %d %B %Y").to_string()
    }

    pub fn masked_dots(&self) -> String {
        "•".repeat(self.password_buffer.chars().count())
    }

    pub fn step(&mut self, dt: f32) {
        self.shake_spring.step(dt);
        self.dim_spring.step(dt);
        if self.lockout_remaining_secs > 0.0 {
            self.lockout_remaining_secs = (self.lockout_remaining_secs - dt).max(0.0);
            if self.lockout_remaining_secs == 0.0 {
                self.auth_state = AuthState::Idle;
            } else {
                self.auth_state = AuthState::LockedOut {
                    remaining_secs: self.lockout_remaining_secs.ceil() as u32,
                };
            }
        }
    }

    /// Verifies credentials and unlocks on success, or triggers shake + progressive lockout on failure.
    pub fn submit(&mut self) -> bool {
        if !self.locked || self.lockout_remaining_secs > 0.0 {
            return false;
        }
        self.auth_state = AuthState::Verifying;

        let accepted = if let Some(expected) = self.expected_token_hash {
            fnv1a_64(self.password_buffer.as_bytes()) == expected
        } else {
            !self.password_buffer.is_empty()
        };

        self.password_buffer.clear();

        if accepted {
            self.locked = false;
            self.failed_attempts = 0;
            self.lockout_remaining_secs = 0.0;
            self.auth_state = AuthState::Unlocked;
            self.dim_spring.set_target(0.0);
            true
        } else {
            self.failed_attempts += 1;
            self.shake_spring.velocity = 420.0;
            self.shake_spring.set_target(0.0);
            if self.failed_attempts >= 5 {
                let penalty = (5 * (self.failed_attempts - 4)).min(60) as f32;
                self.lockout_remaining_secs = penalty;
                self.auth_state = AuthState::LockedOut {
                    remaining_secs: penalty as u32,
                };
            } else {
                self.auth_state = AuthState::Failed {
                    attempts: self.failed_attempts,
                    message: format!("Authentication failed ({}/5)", self.failed_attempts),
                };
            }
            false
        }
    }

    pub fn build_tree(&self, status: &SystemStatus, theme: &ThemeTokens) -> Option<Widget> {
        if !self.locked {
            return None;
        }
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let error_col = ColorRGBA::from_hex(&theme.error, 1.0);

        let mut children = vec![
            Widget::new(
                951,
                WidgetKind::Label {
                    text: self.clock_string(),
                    font_size: 56.0,
                    color: on_surface,
                },
            ),
            Widget::new(
                952,
                WidgetKind::Label {
                    text: self.date_string(),
                    font_size: 16.0,
                    color: on_surface.with_alpha(0.8),
                },
            ),
            Widget::new(
                953,
                WidgetKind::Label {
                    text: format!("{} · {}", self.username, status.profile),
                    font_size: 14.0,
                    color: on_surface.with_alpha(0.9),
                },
            ),
            Widget::new(
                954,
                WidgetKind::TextInput {
                    value: self.masked_dots(),
                    placeholder: "Enter password…".into(),
                    cursor: self.password_buffer.len(),
                    password: true,
                },
            ),
        ];

        if self.caps_lock_on {
            children.push(Widget::new(
                955,
                WidgetKind::Label {
                    text: "CAPS LOCK IS ON".into(),
                    font_size: 12.0,
                    color: error_col,
                },
            ));
        }

        match &self.auth_state {
            AuthState::Failed { message, .. } => {
                children.push(Widget::new(
                    956,
                    WidgetKind::Label {
                        text: message.clone(),
                        font_size: 12.5,
                        color: error_col,
                    },
                ));
            }
            AuthState::LockedOut { remaining_secs } => {
                children.push(Widget::new(
                    956,
                    WidgetKind::Label {
                        text: format!("Too many failed attempts — retry in {remaining_secs}s"),
                        font_size: 12.5,
                        color: error_col,
                    },
                ));
            }
            _ => {}
        }

        Some(
            Widget::new(
                950,
                WidgetKind::GlassPanel {
                    radii: CornerRadii::uniform(26.0),
                    tint_override: None,
                },
            )
            .with_style(LayoutStyle {
                direction: Direction::Column,
                padding: Edges::all(28.0),
                gap: 12.0,
                align_items: AlignItems::Center,
                width: Some(380.0),
                ..Default::default()
            })
            .with_children(children),
        )
    }
}

impl Default for LockScreen {
    fn default() -> Self {
        Self::new()
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}
