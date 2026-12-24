//! Subscription-quota continuation helpers (ADR-1034).
//!
//! The daemon reports a resumable quota failure as
//! `runtimeInfo.extra.quotaFailure = { id, resetsAt?, window? }` and accepts a
//! one-time `schedule.create.request` carrying that `quotaFailureId`. This
//! module holds the pure parsing, formatting and request-shaping helpers used
//! by both state and UI; scheduling itself stays on the host daemon.

use chrono::{DateTime, Local, SecondsFormat, Utc};
use serde_json::{Value, json};

use crate::schedules::ScheduleSummary;
use crate::schedules::ScheduleTarget;

/// Providers may still reject work just after their advertised reset, matching
/// ait's default two-minute grace period.
pub const RESET_GRACE_MS: i64 = 2 * 60 * 1000;
/// Refresh interval while a continuation reservation is pending, in UI ticks
/// (120ms tick ≈ 5s), matching ait's five-second schedule refresh.
pub const REFRESH_TICKS: u64 = 42;

pub const SCHEDULE_NAME: &str = "自动继续";
pub const SCHEDULE_PROMPT: &str =
    "从上次中断处继续未完成的任务。先检查已有进度，避免重复执行已完成的操作。";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaFailure {
    pub id: String,
    pub resets_at: Option<String>,
    pub window: Option<String>,
}

impl QuotaFailure {
    /// Strictly parse the durable failure fact. Mirrors ait's client schema:
    /// `id` must be a UUID, `resetsAt` a valid RFC 3339 timestamp when present,
    /// and `window` at most 8 characters. Any malformed fact disables the
    /// continuation offer instead of guessing.
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = value.get("id")?.as_str()?.trim();
        if uuid::Uuid::parse_str(id).is_err() {
            return None;
        }
        let resets_at = match value.get("resetsAt") {
            None | Some(Value::Null) => None,
            Some(item) => {
                let text = item.as_str()?;
                DateTime::parse_from_rfc3339(text).ok()?;
                Some(text.to_owned())
            }
        };
        let window = match value.get("window") {
            None | Some(Value::Null) => None,
            Some(item) => {
                let text = item.as_str()?;
                if text.chars().count() > 8 {
                    return None;
                }
                let trimmed = text.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            }
        };
        Some(Self {
            id: id.to_owned(),
            resets_at,
            window,
        })
    }

    pub fn reset_ms(&self) -> Option<i64> {
        self.resets_at
            .as_deref()
            .and_then(crate::schedules::parse_iso_ms)
    }

    /// Default scheduled continuation time: reset + two minutes, only while
    /// still in the future.
    pub fn auto_resume_ms(&self, now_ms: i64) -> Option<i64> {
        let reset = self.reset_ms()?;
        let auto = reset.checked_add(RESET_GRACE_MS)?;
        (auto > now_ms).then_some(auto)
    }
}

/// Durable error notices that belong to one quota interruption expose its ID
/// so the timeline can fold the raw provider message behind a stable label.
pub fn item_quota_failure_id(item: &Value) -> Option<&str> {
    item.get("quotaFailureId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub fn reservation_matches(
    schedule: &ScheduleSummary,
    failure_id: &str,
    agent_id: &str,
    workspace_id: &str,
) -> bool {
    schedule.quota_failure_id.as_deref() == Some(failure_id)
        && schedule.status != "completed"
        && schedule.workspace_id.as_deref() == Some(workspace_id)
        && matches!(
            &schedule.target,
            ScheduleTarget::Agent { agent_id: id } if id == agent_id
        )
}

pub fn create_params(workspace_id: &str, agent_id: &str, failure_id: &str, at_iso: &str) -> Value {
    json!({
        "workspaceId": workspace_id,
        "name": SCHEDULE_NAME,
        "prompt": SCHEDULE_PROMPT,
        "quotaFailureId": failure_id,
        "cadence": { "type": "once", "at": at_iso },
        "target": { "type": "agent", "agentId": agent_id },
        "maxRuns": 1,
    })
}

pub fn local_datetime_ms(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|time| {
            time.with_timezone(&Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

pub fn local_hhmm_ms(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|time| time.with_timezone(&Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

pub fn local_hhmm_iso(iso: &str) -> String {
    crate::schedules::parse_iso_ms(iso)
        .map(local_hhmm_ms)
        .unwrap_or_else(|| iso.to_owned())
}

pub fn local_iso_ms(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|time| time.to_rfc3339_opts(SecondsFormat::Secs, true))
        .unwrap_or_default()
}

/// Prefill for the inline custom-time editor: round the default reset+grace
/// instant up to the next local minute, like ait's form initial value.
pub fn suggested_custom_text(auto_ms: i64) -> String {
    let rounded = (auto_ms + 59_999).div_euclid(60_000) * 60_000;
    local_datetime_ms(rounded)
}

pub fn format_remaining_ms(ms: i64) -> String {
    crate::schedules::format_duration_ms(ms.max(0))
}

/// Human-readable provider label used in the card headline, matching the
/// Chinese ait client for the common providers.
pub fn provider_label(provider: &str) -> String {
    match provider.trim().to_ascii_lowercase().as_str() {
        "claude" => "Claude".to_owned(),
        "codex" => "Codex".to_owned(),
        "opencode" => "OpenCode".to_owned(),
        "antigravity" | "agy" => "Antigravity".to_owned(),
        "minimax-code" | "minimax_code" => "MiniMax Code".to_owned(),
        "deepseek-harness" | "deepseek_harness" => "DeepSeek Harness".to_owned(),
        "amp" => "Amp".to_owned(),
        "pi" => "Pi".to_owned(),
        "omp" => "OMP".to_owned(),
        "gemini" => "Gemini".to_owned(),
        "" => "Agent".to_owned(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => other.to_owned(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedules::ScheduleCadence;
    use serde_json::json;

    fn schedule(extra: Value) -> ScheduleSummary {
        let mut value = json!({
            "id": "sched-1",
            "workspaceId": "wks_1",
            "prompt": SCHEDULE_PROMPT,
            "cadence": {"type": "once", "at": "2030-01-01T09:02:00Z"},
            "target": {"type": "agent", "agentId": "agent-1"},
            "status": "active",
            "createdAt": "2026-12-24T08:00:00Z",
            "updatedAt": "2026-12-24T08:00:00Z",
            "quotaFailureId": "22222222-2222-4222-8222-222222222222"
        });
        if let Some(object) = extra.as_object() {
            for (key, item) in object {
                value[key] = item.clone();
            }
        }
        ScheduleSummary::from_value(&value).expect("schedule")
    }

    #[test]
    fn parses_strict_failure_fact_like_ait_schema() {
        let valid = QuotaFailure::from_value(&json!({
            "id": "22222222-2222-4222-8222-222222222222",
            "resetsAt": "2030-01-01T09:00:12Z",
            "window": "5h"
        }))
        .expect("valid failure");
        assert_eq!(valid.id, "22222222-2222-4222-8222-222222222222");
        assert_eq!(valid.window.as_deref(), Some("5h"));
        assert!(valid.reset_ms().is_some());

        let no_reset = QuotaFailure::from_value(&json!({
            "id": "22222222-2222-4222-8222-222222222222",
            "resetsAt": null,
            "window": null
        }))
        .expect("valid without reset");
        assert!(no_reset.reset_ms().is_none());

        for bad in [
            json!({"id": "not-a-uuid"}),
            json!({"id": "22222222-2222-4222-8222-222222222222", "resetsAt": "tomorrow"}),
            json!({"id": "22222222-2222-4222-8222-222222222222", "window": "123456789"}),
            json!({"id": "22222222-2222-4222-8222-222222222222", "window": 5}),
        ] {
            assert!(QuotaFailure::from_value(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn auto_resume_is_reset_plus_two_minutes_only_in_future() {
        let failure = QuotaFailure::from_value(&json!({
            "id": "22222222-2222-4222-8222-222222222222",
            "resetsAt": "2030-01-01T09:00:00Z"
        }))
        .unwrap();
        let reset = failure.reset_ms().unwrap();
        assert_eq!(failure.auto_resume_ms(reset), Some(reset + RESET_GRACE_MS));
        assert_eq!(failure.auto_resume_ms(reset + RESET_GRACE_MS), None);
        assert_eq!(failure.auto_resume_ms(reset + RESET_GRACE_MS + 1), None);
        assert!(suggested_custom_text(reset + RESET_GRACE_MS + 1).len() == 16);
    }

    #[test]
    fn reservation_matches_only_active_agent_continuation_for_same_workspace() {
        let active = schedule(json!({}));
        assert!(reservation_matches(
            &active,
            "22222222-2222-4222-8222-222222222222",
            "agent-1",
            "wks_1"
        ));
        assert!(!reservation_matches(
            &active,
            "33333333-3333-4333-8333-333333333333",
            "agent-1",
            "wks_1"
        ));
        assert!(!reservation_matches(
            &active,
            "22222222-2222-4222-8222-222222222222",
            "agent-2",
            "wks_1"
        ));
        assert!(!reservation_matches(
            &active,
            "22222222-2222-4222-8222-222222222222",
            "agent-1",
            "wks_2"
        ));
        let completed = schedule(json!({"status": "completed"}));
        assert!(!reservation_matches(
            &completed,
            "22222222-2222-4222-8222-222222222222",
            "agent-1",
            "wks_1"
        ));
        let other_cadence = schedule(json!({"cadence": {"type": "every", "everyMs": 60000}}));
        assert_eq!(
            other_cadence.cadence,
            ScheduleCadence::Every { every_ms: 60000 }
        );
    }

    #[test]
    fn create_payload_matches_ait_quota_continuation_shape() {
        let params = create_params(
            "wks_1",
            "agent-1",
            "22222222-2222-4222-8222-222222222222",
            "2030-01-01T09:02:00Z",
        );
        assert_eq!(params["workspaceId"], "wks_1");
        assert_eq!(params["name"], "自动继续");
        assert_eq!(
            params["prompt"],
            "从上次中断处继续未完成的任务。先检查已有进度，避免重复执行已完成的操作。"
        );
        assert_eq!(
            params["quotaFailureId"],
            "22222222-2222-4222-8222-222222222222"
        );
        assert_eq!(
            params["cadence"],
            json!({"type":"once","at":"2030-01-01T09:02:00Z"})
        );
        assert_eq!(
            params["target"],
            json!({"type":"agent","agentId":"agent-1"})
        );
        assert_eq!(params["maxRuns"], 1);
        assert!(params.get("runOnCreate").is_none());
    }

    #[test]
    fn quota_failure_notice_id_ignores_blank_and_non_errors() {
        assert_eq!(
            item_quota_failure_id(&json!({"type":"error","quotaFailureId":" f-1 "})),
            Some("f-1")
        );
        assert_eq!(
            item_quota_failure_id(&json!({"type":"error","quotaFailureId":""})),
            None
        );
        assert_eq!(item_quota_failure_id(&json!({"type":"error"})), None);
    }
}
