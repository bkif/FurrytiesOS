//! Notification filtering & routing rule engine supporting app matchers,
//! substring title/body patterns, urgency overrides, timeout overrides, and DND bypass.

use furryties_ipc::types::{NotificationPayload, NotificationUrgency};
use serde::{Deserialize, Serialize};

/// Action applied when a notification rule matches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleAction {
    /// Suppress popup toast (still stored in drawer history unless `Drop`).
    Silent,
    /// Completely discard the notification.
    Drop,
    /// Bypass Do Not Disturb mode.
    BypassDnd,
    /// Override popup timeout in milliseconds (`0` = sticky until dismissed).
    OverrideTimeoutMs(u32),
    /// Promote or demote notification urgency.
    SetUrgency(NotificationUrgency),
}

/// Declarative rule matching incoming desktop notifications.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationRule {
    pub name: String,
    pub app_contains: Option<String>,
    pub title_contains: Option<String>,
    pub min_urgency: Option<NotificationUrgency>,
    pub action: RuleAction,
    pub enabled: bool,
}

impl NotificationRule {
    pub fn matches(&self, payload: &NotificationPayload) -> bool {
        if !self.enabled {
            return false;
        }
        if let Some(app) = &self.app_contains {
            if !payload
                .app_name
                .to_ascii_lowercase()
                .contains(&app.to_ascii_lowercase())
            {
                return false;
            }
        }
        if let Some(title) = &self.title_contains {
            if !payload
                .title
                .to_ascii_lowercase()
                .contains(&title.to_ascii_lowercase())
            {
                return false;
            }
        }
        if let Some(min_u) = self.min_urgency {
            if urgency_rank(payload.urgency) < urgency_rank(min_u) {
                return false;
            }
        }
        true
    }
}

/// Outcome of evaluating all active rules against a notification.
#[derive(Debug, Clone)]
pub struct RuleEvaluation {
    pub drop: bool,
    pub silent: bool,
    pub bypass_dnd: bool,
    pub payload: NotificationPayload,
}

/// Evaluates an ordered list of [`NotificationRule`]s against an incoming notification.
#[derive(Debug, Default)]
pub struct NotificationRuleEngine {
    pub rules: Vec<NotificationRule>,
}

impl NotificationRuleEngine {
    pub fn new() -> Self {
        Self {
            rules: vec![NotificationRule {
                name: "Critical Thermal / Battery Alerts".into(),
                app_contains: Some("furrytiesd".into()),
                title_contains: None,
                min_urgency: Some(NotificationUrgency::Critical),
                action: RuleAction::BypassDnd,
                enabled: true,
            }],
        }
    }

    pub fn add_rule(&mut self, rule: NotificationRule) {
        self.rules.push(rule);
    }

    pub fn evaluate(&self, mut payload: NotificationPayload) -> RuleEvaluation {
        let mut drop = false;
        let mut silent = false;
        let mut bypass_dnd = payload.urgency == NotificationUrgency::Critical;

        for rule in &self.rules {
            if !rule.matches(&payload) {
                continue;
            }
            match rule.action {
                RuleAction::Drop => {
                    drop = true;
                    break;
                }
                RuleAction::Silent => silent = true,
                RuleAction::BypassDnd => bypass_dnd = true,
                RuleAction::OverrideTimeoutMs(ms) => payload.timeout_ms = ms,
                RuleAction::SetUrgency(u) => payload.urgency = u,
            }
        }

        RuleEvaluation {
            drop,
            silent,
            bypass_dnd,
            payload,
        }
    }
}

fn urgency_rank(u: NotificationUrgency) -> u8 {
    match u {
        NotificationUrgency::Low => 0,
        NotificationUrgency::Normal => 1,
        NotificationUrgency::Critical => 2,
    }
}
