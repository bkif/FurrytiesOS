//! Sandboxed tool execution queue with explicit user approval gating and audit logging.

use crate::actions::parser::{extract_tool_calls, ParsedToolCall};
use crate::actions::safety::{classify_and_validate, ToolRiskLevel, ToolSafetyVerdict};
use chrono::{DateTime, Utc};
use furryties_ipc::protocol::Request;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Outcome recorded for every tool invocation in the security audit trail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AuditOutcome {
    AutoDispatchedReadOnly,
    PendingApproval,
    ApprovedAndDispatched,
    DeniedByUser,
    BlockedBySandbox,
}

/// Immutable security audit record for an AI tool call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolAuditEntry {
    pub id: Uuid,
    pub timestamp: DateTime<Utc>,
    pub tool: String,
    pub risk: ToolRiskLevel,
    pub summary: String,
    pub outcome: AuditOutcome,
    pub detail: String,
}

/// Queued mutating tool invocation waiting for explicit user click ("Approve" / "Deny").
#[derive(Debug, Clone)]
pub struct PendingToolAction {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub verdict: ToolSafetyVerdict,
    pub ipc_request: Request,
}

/// Manages tool intake, confirmation queuing, IPC request dispatch, and audit log retention.
#[derive(Debug, Clone)]
pub struct ToolExecutor {
    pub require_confirmation_for_mutations: bool,
    pub pending: Vec<PendingToolAction>,
    pub audit_log: Vec<ToolAuditEntry>,
}

impl Default for ToolExecutor {
    fn default() -> Self {
        Self {
            require_confirmation_for_mutations: true,
            pending: Vec::new(),
            audit_log: Vec::new(),
        }
    }
}

impl ToolExecutor {
    /// Parses an assistant response, classifies every tool call, immediately returns any
    /// `SafeReadOnly` IPC requests, queues `ConfirmRequired` actions, and blocks `Denied` calls.
    pub fn ingest_assistant_response(&mut self, assistant_text: &str) -> Vec<Request> {
        let parsed = extract_tool_calls(assistant_text);
        self.ingest_calls(&parsed)
    }

    pub fn ingest_calls(&mut self, calls: &[ParsedToolCall]) -> Vec<Request> {
        let mut immediate_requests = Vec::new();
        for call in calls {
            let verdict = classify_and_validate(call);
            let id = Uuid::new_v4();
            let now = Utc::now();

            match verdict.risk {
                ToolRiskLevel::SafeReadOnly => {
                    if let Some(req) = verdict.ipc_request.clone() {
                        immediate_requests.push(req);
                    }
                    self.audit_log.push(ToolAuditEntry {
                        id,
                        timestamp: now,
                        tool: verdict.tool,
                        risk: verdict.risk,
                        summary: verdict.summary,
                        outcome: AuditOutcome::AutoDispatchedReadOnly,
                        detail: verdict.rationale,
                    });
                }
                ToolRiskLevel::ConfirmRequired => {
                    if let Some(req) = verdict.ipc_request.clone() {
                        if self.require_confirmation_for_mutations {
                            self.audit_log.push(ToolAuditEntry {
                                id,
                                timestamp: now,
                                tool: verdict.tool.clone(),
                                risk: verdict.risk,
                                summary: verdict.summary.clone(),
                                outcome: AuditOutcome::PendingApproval,
                                detail: verdict.rationale.clone(),
                            });
                            self.pending.push(PendingToolAction {
                                id,
                                created_at: now,
                                verdict,
                                ipc_request: req,
                            });
                        } else {
                            immediate_requests.push(req);
                            self.audit_log.push(ToolAuditEntry {
                                id,
                                timestamp: now,
                                tool: verdict.tool,
                                risk: verdict.risk,
                                summary: verdict.summary,
                                outcome: AuditOutcome::ApprovedAndDispatched,
                                detail: "Auto-approved (confirmation disabled by user setting)".into(),
                            });
                        }
                    }
                }
                ToolRiskLevel::Denied => {
                    self.audit_log.push(ToolAuditEntry {
                        id,
                        timestamp: now,
                        tool: verdict.tool,
                        risk: verdict.risk,
                        summary: verdict.summary,
                        outcome: AuditOutcome::BlockedBySandbox,
                        detail: verdict.rationale,
                    });
                }
            }
        }
        immediate_requests
    }

    /// Approves a queued tool action by UUID and returns its validated IPC [`Request`] for dispatch.
    pub fn approve(&mut self, action_id: Uuid) -> Option<Request> {
        let idx = self.pending.iter().position(|p| p.id == action_id)?;
        let action = self.pending.remove(idx);
        self.audit_log.push(ToolAuditEntry {
            id: action.id,
            timestamp: Utc::now(),
            tool: action.verdict.tool,
            risk: action.verdict.risk,
            summary: action.verdict.summary,
            outcome: AuditOutcome::ApprovedAndDispatched,
            detail: "Explicitly approved by user".into(),
        });
        Some(action.ipc_request)
    }

    /// Denies and removes a queued tool action, recording the user decision in the audit log.
    pub fn deny(&mut self, action_id: Uuid) -> bool {
        let Some(idx) = self.pending.iter().position(|p| p.id == action_id) else {
            return false;
        };
        let action = self.pending.remove(idx);
        self.audit_log.push(ToolAuditEntry {
            id: action.id,
            timestamp: Utc::now(),
            tool: action.verdict.tool,
            risk: action.verdict.risk,
            summary: action.verdict.summary,
            outcome: AuditOutcome::DeniedByUser,
            detail: "Explicitly denied by user".into(),
        });
        true
    }
}
