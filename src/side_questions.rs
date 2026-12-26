use serde_json::Value;

pub const SIDE_QUESTION_ASK_METHOD: &str = "agent.side_question.ask.request";
pub const SIDE_QUESTION_CANCEL_METHOD: &str = "agent.side_question.cancel.request";
pub const SIDE_QUESTION_HISTORY_METHOD: &str = "agent.side_question.history.request";
pub const SIDE_QUESTION_TRANSFER_METHOD: &str = "agent.side_question.transfer.request";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SideTurnStatus {
    Running,
    #[default]
    Complete,
    Cancelled,
    Error,
    Interrupted,
}

impl SideTurnStatus {
    pub fn from_str_value(value: Option<&str>) -> Self {
        match value.unwrap_or_default().trim() {
            "running" => Self::Running,
            "complete" => Self::Complete,
            "cancelled" => Self::Cancelled,
            "error" => Self::Error,
            "interrupted" => Self::Interrupted,
            _ => Self::Complete,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Running => "运行中…",
            Self::Complete => "已完成",
            Self::Cancelled => "已取消",
            Self::Error => "出错",
            Self::Interrupted => "已中断",
        }
    }

    pub fn is_running(self) -> bool {
        self == Self::Running
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SideTurn {
    pub id: String,
    pub question: String,
    pub answer: String,
    pub status: SideTurnStatus,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub error: Option<String>,
    pub truncated: bool,
}

impl SideTurn {
    pub fn from_value(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let question = obj
            .get("question")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        Some(Self {
            id,
            question,
            answer: obj
                .get("answer")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            status: SideTurnStatus::from_str_value(obj.get("status").and_then(Value::as_str)),
            created_at: opt_non_empty_str(obj.get("createdAt")),
            updated_at: opt_non_empty_str(obj.get("updatedAt")),
            error: opt_non_empty_str(obj.get("error")),
            truncated: obj
                .get("truncated")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SideTopic {
    pub id: String,
    pub question: String,
    pub answer: String,
    pub status: SideTurnStatus,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub error: Option<String>,
    pub title: Option<String>,
    pub follow_ups: Vec<SideTurn>,
    pub strategy: Option<String>,
    pub truncated: bool,
}

impl SideTopic {
    pub fn from_value(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let id = opt_non_empty_str(obj.get("id"))?;
        let follow_ups = obj
            .get("followUps")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(SideTurn::from_value).collect())
            .unwrap_or_default();
        Some(Self {
            id,
            question: obj
                .get("question")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            answer: obj
                .get("answer")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            status: SideTurnStatus::from_str_value(obj.get("status").and_then(Value::as_str)),
            created_at: opt_non_empty_str(obj.get("createdAt")),
            updated_at: opt_non_empty_str(obj.get("updatedAt")),
            error: opt_non_empty_str(obj.get("error")),
            title: opt_non_empty_str(obj.get("title")),
            follow_ups,
            strategy: opt_non_empty_str(obj.get("strategy")),
            truncated: obj
                .get("truncated")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    /// Latest turn status: when `follow_ups` is non-empty its last entry
    /// supersedes the root topic status.
    pub fn latest_status(&self) -> SideTurnStatus {
        self.follow_ups
            .last()
            .map(|turn| turn.status)
            .unwrap_or(self.status)
    }

    pub fn can_follow_up(&self) -> bool {
        self.latest_status() == SideTurnStatus::Complete
    }

    pub fn display_title(&self) -> String {
        if let Some(title) = self.title.as_deref() {
            return title.to_owned();
        }
        let first_line = self.question.split('\n').next().unwrap_or("").trim();
        if first_line.is_empty() {
            self.id.clone()
        } else {
            first_line.to_owned()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SideQuestionsState {
    pub available: bool,
    pub unavailable_reason: Option<String>,
    pub records: Vec<SideTopic>,
    pub error: Option<String>,
    pub omitted: u64,
    pub reveal: Option<String>,
    pub running_id: Option<String>,
    pub pending_acceptance: bool,
}

impl SideQuestionsState {
    pub fn from_value(value: &Value) -> Option<Self> {
        let payload = value.get("payload").unwrap_or(value);
        let obj = payload.as_object()?;
        let records = obj
            .get("records")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(SideTopic::from_value).collect())
            .unwrap_or_default();
        Some(Self {
            available: obj
                .get("available")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            unavailable_reason: opt_non_empty_str(obj.get("unavailableReason")),
            records,
            error: opt_non_empty_str(obj.get("error")),
            omitted: obj.get("omitted").and_then(Value::as_u64).unwrap_or(0),
            reveal: opt_non_empty_str(obj.get("reveal")),
            running_id: opt_non_empty_str(obj.get("runningId")),
            pending_acceptance: obj
                .get("pendingAcceptance")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    pub fn active_running_id(&self) -> Option<&str> {
        self.running_id.as_deref().or_else(|| {
            self.records
                .iter()
                .find(|topic| topic.latest_status().is_running())
                .map(|topic| topic.id.as_str())
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideAskReceipt {
    Accepted {
        record_id: Option<String>,
        strategy: Option<String>,
    },
    Rejected {
        reason: Option<String>,
    },
    Uncertain {
        reason: Option<String>,
    },
}

impl SideAskReceipt {
    pub fn from_value(value: &Value) -> Self {
        let payload = value.get("payload").unwrap_or(value);
        let receipt = payload
            .get("receipt")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let reason = opt_non_empty_str(payload.get("reason"));
        match receipt {
            "accepted" => Self::Accepted {
                record_id: opt_non_empty_str(payload.get("recordId")),
                strategy: opt_non_empty_str(payload.get("strategy")),
            },
            "uncertain" => Self::Uncertain { reason },
            _ => Self::Rejected { reason },
        }
    }
}

fn opt_non_empty_str(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

/// Parses a leading `/btw` command (case-insensitive).
/// Returns `Some("")` for bare `/btw`, `Some(question)` for `/btw <question>`,
/// and `None` when the text does not start with a standalone `/btw` token.
pub fn parse_btw_command(text: &str) -> Option<&str> {
    let trimmed = text.trim_start();
    if trimmed.len() < 4 {
        return None;
    }
    let head = trimmed.get(..4)?;
    if !head.eq_ignore_ascii_case("/btw") {
        return None;
    }
    let rest = &trimmed[4..];
    if rest.is_empty() {
        return Some("");
    }
    let first = rest.chars().next()?;
    if !first.is_whitespace() {
        return None;
    }
    Some(rest.trim())
}

pub fn format_reason_zh(reason: &str) -> String {
    match reason.trim() {
        "busy" => "已有侧边追问正在运行中，请先等待或取消".to_owned(),
        "topic_not_settled" => "该追问主题尚未完成，暂不能继续追问".to_owned(),
        "unknown_topic" => "未找到对应的侧边追问主题".to_owned(),
        "unsupported_provider" => "当前 Provider 不支持侧边追问".to_owned(),
        "invalid_question" => "追问内容无效，请检查后重试".to_owned(),
        "context_limit" => "上下文已达上限，无法发起侧边追问".to_owned(),
        "" => "侧边追问被拒绝".to_owned(),
        other => format!("侧边追问失败：{other}"),
    }
}

pub fn format_topic_markdown(topic: &SideTopic) -> String {
    let mut out = String::new();
    out.push_str("Q: ");
    out.push_str(topic.question.trim());
    out.push('\n');
    if !topic.answer.trim().is_empty() {
        out.push_str("\nA: ");
        out.push_str(topic.answer.trim());
        out.push('\n');
    } else if let Some(err) = topic.error.as_deref() {
        out.push_str("\nError: ");
        out.push_str(err);
        out.push('\n');
    }
    for (idx, turn) in topic.follow_ups.iter().enumerate() {
        out.push_str(&format!("\n---\nFollow-up #{}:\nQ: ", idx + 1));
        out.push_str(turn.question.trim());
        out.push('\n');
        if !turn.answer.trim().is_empty() {
            out.push_str("\nA: ");
            out.push_str(turn.answer.trim());
            out.push('\n');
        } else if let Some(err) = turn.error.as_deref() {
            out.push_str("\nError: ");
            out.push_str(err);
            out.push('\n');
        }
    }
    out.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_btw_command_handles_variants_and_rejects_prefixes() {
        assert_eq!(parse_btw_command("/btw"), Some(""));
        assert_eq!(parse_btw_command("  /btw   "), Some(""));
        assert_eq!(parse_btw_command("/btw 解释一下"), Some("解释一下"));
        assert_eq!(parse_btw_command("/BTW   hi there  "), Some("hi there"));
        assert_eq!(parse_btw_command("/btw\nmultiline"), Some("multiline"));
        assert_eq!(parse_btw_command("/btwfoo"), None);
        assert_eq!(parse_btw_command("/btw-test"), None);
        assert_eq!(parse_btw_command("please /btw hi"), None);
        assert_eq!(parse_btw_command("hello"), None);
    }

    #[test]
    fn side_questions_state_uses_last_follow_up_status() {
        let state = SideQuestionsState::from_value(&json!({
            "available": true,
            "reveal": "t1",
            "records": [{
                "id": "t1",
                "question": "root q",
                "answer": "root a",
                "status": "complete",
                "strategy": "native",
                "followUps": [
                    { "id": "f1", "question": "fq1", "answer": "fa1", "status": "complete" },
                    { "id": "f2", "question": "fq2", "answer": "", "status": "running" }
                ]
            }]
        }))
        .expect("state");
        assert!(state.available);
        assert_eq!(state.reveal.as_deref(), Some("t1"));
        let topic = &state.records[0];
        assert_eq!(topic.latest_status(), SideTurnStatus::Running);
        assert!(!topic.can_follow_up());
        assert_eq!(state.active_running_id(), Some("t1"));
        let md = format_topic_markdown(topic);
        assert!(md.contains("Q: root q"));
        assert!(md.contains("A: root a"));
        assert!(md.contains("Q: fq2"));
    }

    #[test]
    fn receipt_and_reason_formatting() {
        assert_eq!(
            SideAskReceipt::from_value(&json!({
                "receipt": "accepted", "recordId": "r1", "strategy": "isolated"
            })),
            SideAskReceipt::Accepted {
                record_id: Some("r1".to_owned()),
                strategy: Some("isolated".to_owned()),
            }
        );
        assert_eq!(
            SideAskReceipt::from_value(&json!({ "receipt": "rejected", "reason": "busy" })),
            SideAskReceipt::Rejected {
                reason: Some("busy".to_owned()),
            }
        );
        assert_eq!(
            SideAskReceipt::from_value(&json!({ "receipt": "uncertain", "reason": "timeout" })),
            SideAskReceipt::Uncertain {
                reason: Some("timeout".to_owned()),
            }
        );
        assert!(format_reason_zh("busy").contains("正在运行"));
        assert!(format_reason_zh("topic_not_settled").contains("尚未完成"));
        assert!(format_reason_zh("unknown_topic").contains("未找到"));
        assert!(format_reason_zh("unsupported_provider").contains("不支持"));
        assert!(format_reason_zh("invalid_question").contains("无效"));
        assert!(format_reason_zh("context_limit").contains("上限"));
        assert!(format_reason_zh("weird").contains("weird"));
    }
}
