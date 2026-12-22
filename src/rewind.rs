use serde_json::{Value, json};

pub const AGENT_REWIND_METHOD: &str = "agent.rewind.request";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewindMode {
    Conversation,
    Files,
    Both,
}

impl RewindMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Conversation => "conversation",
            Self::Files => "files",
            Self::Both => "both",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Conversation => "回退对话",
            Self::Files => "回退文件",
            Self::Both => "回退对话和文件",
        }
    }

    pub fn impact_summary(self) -> &'static str {
        match self {
            Self::Conversation => "删除该消息及之后的对话历史，并将原消息放回输入框（不修改文件）",
            Self::Files => "将工作区文件还原到该消息之前的状态（保留对话历史，未提交改动可能丢失）",
            Self::Both => "删除该消息及之后的对话历史并还原工作区文件，原消息将放回输入框",
        }
    }

    pub fn restores_composer(self) -> bool {
        matches!(self, Self::Conversation | Self::Both)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RewindCapabilities {
    pub conversation: bool,
    pub files: bool,
    pub both: bool,
}

impl RewindCapabilities {
    pub fn from_agent_value(value: &Value) -> Self {
        let Some(caps) = value.get("capabilities").and_then(Value::as_object) else {
            return Self::default();
        };
        let flag = |key: &str| caps.get(key).and_then(Value::as_bool).unwrap_or(false);
        Self {
            conversation: flag("supportsRewindConversation"),
            files: flag("supportsRewindFiles"),
            both: flag("supportsRewindBoth"),
        }
    }

    pub fn available_modes(self) -> Vec<RewindMode> {
        let mut modes = Vec::with_capacity(3);
        if self.conversation {
            modes.push(RewindMode::Conversation);
        }
        if self.files {
            modes.push(RewindMode::Files);
        }
        if self.both {
            modes.push(RewindMode::Both);
        }
        modes
    }

    pub fn any(self) -> bool {
        self.conversation || self.files || self.both
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RewindStep {
    #[default]
    SelectMode,
    Confirm,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewindModal {
    pub agent_id: String,
    pub host_id: String,
    pub message_id: String,
    pub message_preview: String,
    pub rewound_text: String,
    pub options: Vec<RewindMode>,
    pub selected_idx: usize,
    pub step: RewindStep,
    pub pending: bool,
    pub error: Option<String>,
}

impl RewindModal {
    pub fn new(
        agent_id: String,
        host_id: String,
        message_id: String,
        rewound_text: String,
        options: Vec<RewindMode>,
    ) -> Self {
        let preview = compact_preview(&rewound_text, 120);
        Self {
            agent_id,
            host_id,
            message_id,
            message_preview: preview,
            rewound_text,
            options,
            selected_idx: 0,
            step: RewindStep::SelectMode,
            pending: false,
            error: None,
        }
    }

    pub fn selected_mode(&self) -> Option<RewindMode> {
        self.options.get(self.selected_idx).copied()
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.options.is_empty() || self.pending || self.step != RewindStep::SelectMode {
            return;
        }
        let len = self.options.len() as isize;
        let next = (self.selected_idx as isize + delta).rem_euclid(len) as usize;
        self.selected_idx = next;
    }

    pub fn page_move(&mut self, delta: isize) {
        if self.options.is_empty() || self.pending || self.step != RewindStep::SelectMode {
            return;
        }
        let last = self.options.len() - 1;
        let next = (self.selected_idx as isize + delta).clamp(0, last as isize) as usize;
        self.selected_idx = next;
    }

    pub fn select_index(&mut self, index: usize) -> bool {
        if index < self.options.len() && !self.pending {
            self.selected_idx = index;
            true
        } else {
            false
        }
    }
}

pub fn compact_preview(text: &str, max_chars: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = single.chars();
    let preview: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

pub fn build_rewind_params(agent_id: &str, message_id: &str, mode: RewindMode) -> Value {
    json!({
        "agentId": agent_id,
        "messageId": message_id,
        "mode": mode.as_str(),
    })
}

pub fn parse_rewind_response(result: &Value) -> Result<(), String> {
    let error = result
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let ok = result.get("ok").and_then(Value::as_bool);
    match (ok, error) {
        (Some(true), None) => Ok(()),
        (_, Some(err)) => Err(err),
        (Some(false), None) => Err("回退 Agent 失败".to_owned()),
        (None, None) => Ok(()),
    }
}

/// Follows ait `restoreComposerTextIfEmpty`: only populate the draft when the
/// current composer text is empty so an in-progress draft is never overwritten.
pub fn restore_composer_text_if_empty(current_text: &str, rewound_text: &str) -> Option<String> {
    if !current_text.is_empty() || rewound_text.is_empty() {
        return None;
    }
    Some(rewound_text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_rewind_capabilities_and_defaults_missing_to_false() {
        let legacy = json!({"id": "a1", "provider": "claude"});
        let caps = RewindCapabilities::from_agent_value(&legacy);
        assert!(!caps.any());
        assert!(caps.available_modes().is_empty());

        let partial = json!({
            "id": "a2",
            "capabilities": {
                "supportsRewindConversation": true,
                "supportsRewindFiles": false
            }
        });
        let caps = RewindCapabilities::from_agent_value(&partial);
        assert!(caps.any());
        assert_eq!(caps.available_modes(), vec![RewindMode::Conversation]);

        let full = json!({
            "id": "a3",
            "capabilities": {
                "supportsRewindConversation": true,
                "supportsRewindFiles": true,
                "supportsRewindBoth": true
            }
        });
        let caps = RewindCapabilities::from_agent_value(&full);
        assert_eq!(
            caps.available_modes(),
            vec![RewindMode::Conversation, RewindMode::Files, RewindMode::Both]
        );
    }

    #[test]
    fn builds_rewind_params_matching_protocol_schema() {
        let params = build_rewind_params("agent-1", "msg-42", RewindMode::Both);
        assert_eq!(
            params,
            json!({
                "agentId": "agent-1",
                "messageId": "msg-42",
                "mode": "both"
            })
        );
    }

    #[test]
    fn parses_rewind_response_ok_and_error() {
        assert_eq!(
            parse_rewind_response(&json!({"agentId": "a1", "ok": true, "error": null})),
            Ok(())
        );
        assert_eq!(
            parse_rewind_response(&json!({"agentId": "a1", "ok": false, "error": "Unsupported"})),
            Err("Unsupported".to_owned())
        );
        assert_eq!(
            parse_rewind_response(&json!({"agentId": "a1", "ok": false, "error": null})),
            Err("回退 Agent 失败".to_owned())
        );
    }

    #[test]
    fn restore_composer_preserves_non_empty_draft() {
        assert_eq!(
            restore_composer_text_if_empty("", "old prompt"),
            Some("old prompt".to_owned())
        );
        assert_eq!(
            restore_composer_text_if_empty("typing new", "old prompt"),
            None
        );
        assert_eq!(restore_composer_text_if_empty("", ""), None);
    }

    #[test]
    fn mode_restore_semantics_match_ait() {
        assert!(RewindMode::Conversation.restores_composer());
        assert!(!RewindMode::Files.restores_composer());
        assert!(RewindMode::Both.restores_composer());
    }
}
