//! Workspace Bot protocol DTOs, derived state, and formatting.
//!
//! Mirrors the Workspace Bot feature of the ait desktop/mobile clients: a
//! single Bot per Workspace, configured with an execution (provider/model),
//! a built-in chat conversation, memory, permissions, and external channels.

use serde_json::{Value, json};

pub const BOT_GET_METHOD: &str = "bot.get.request";
pub const BOT_SETUP_METHOD: &str = "bot.setup.request";
pub const BOT_UPDATE_METHOD: &str = "bot.update.request";
pub const BOT_PAUSE_METHOD: &str = "bot.pause.request";
pub const BOT_RESUME_METHOD: &str = "bot.resume.request";
pub const BOT_REMOVE_METHOD: &str = "bot.remove.request";
pub const BOT_CONVERSATION_OPEN_METHOD: &str = "bot.conversation.open.request";
pub const BOT_CONVERSATION_LIST_METHOD: &str = "bot.conversation.list.request";
pub const BOT_CONVERSATION_RESET_METHOD: &str = "bot.conversation.reset.request";
pub const BOT_CONTEXT_RESET_METHOD: &str = "bot.context.reset.request";
pub const BOT_MESSAGE_SEND_METHOD: &str = "bot.message.send.request";
pub const BOT_HISTORY_GET_METHOD: &str = "bot.history.get.request";
pub const BOT_TURN_GET_METHOD: &str = "bot.turn.get.request";
pub const BOT_TURN_CANCEL_METHOD: &str = "bot.turn.cancel.request";
pub const BOT_MEMORY_GET_METHOD: &str = "bot.memory.get.request";
pub const BOT_MEMORY_UPDATE_METHOD: &str = "bot.memory.update.request";
pub const BOT_CHANNEL_LIST_METHOD: &str = "bot.channel.list.request";

pub const BOT_CORE_CAPABILITIES: [&str; 10] = [
    BOT_GET_METHOD,
    BOT_SETUP_METHOD,
    BOT_UPDATE_METHOD,
    BOT_PAUSE_METHOD,
    BOT_RESUME_METHOD,
    BOT_REMOVE_METHOD,
    BOT_CONVERSATION_OPEN_METHOD,
    BOT_MESSAGE_SEND_METHOD,
    BOT_HISTORY_GET_METHOD,
    BOT_TURN_GET_METHOD,
];

fn str_at(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

fn array_values(value: Option<&Value>) -> Vec<&Value> {
    value
        .and_then(Value::as_array)
        .map(|items| items.iter().collect())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotExecution {
    pub provider: String,
    pub model: Option<String>,
    pub mode_id: Option<String>,
    pub thinking: Option<String>,
}

impl BotExecution {
    pub fn from_value(value: &Value) -> Option<Self> {
        let provider = str_at(value, "provider")?;
        if provider.trim().is_empty() {
            return None;
        }
        Some(Self {
            provider,
            model: non_empty(str_at(value, "model")),
            mode_id: non_empty(str_at(value, "modeId")),
            thinking: non_empty(str_at(value, "thinking")),
        })
    }

    pub fn to_value(&self) -> Value {
        json!({
            "provider": self.provider,
            "model": self.model,
            "modeId": self.mode_id,
            "thinking": self.thinking,
        })
    }

    pub fn display(&self) -> String {
        match self.model.as_deref() {
            Some(model) => format!("{} · {}", self.provider, model),
            None => format!("{} · 默认模型", self.provider),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BotStateKind {
    Active,
    Paused { reason: String },
    Retired { at: String },
    Unknown(String),
}

impl Default for BotStateKind {
    fn default() -> Self {
        Self::Unknown("unknown".to_owned())
    }
}

impl BotStateKind {
    pub fn from_value(value: &Value) -> Self {
        match value.get("kind").and_then(Value::as_str).unwrap_or_default() {
            "active" => Self::Active,
            "paused" => Self::Paused {
                reason: str_at(value, "reason").unwrap_or_else(|| "user".to_owned()),
            },
            "retired" => Self::Retired {
                at: str_at(value, "at").unwrap_or_default(),
            },
            other => Self::Unknown(other.to_owned()),
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(self, Self::Active)
    }

    pub fn is_paused(&self) -> bool {
        matches!(self, Self::Paused { .. })
    }

    #[allow(dead_code)]
    pub fn is_retired(&self) -> bool {
        matches!(self, Self::Retired { .. })
    }

    pub fn symbol(&self) -> &'static str {
        match self {
            Self::Active => "●",
            Self::Paused { .. } => "⏸",
            Self::Retired { .. } => "✕",
            Self::Unknown(_) => "?",
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Active => "已启用".to_owned(),
            Self::Paused { reason } if reason == "directory_missing" => {
                "已暂停（目录缺失）".to_owned()
            }
            Self::Paused { .. } => "已暂停".to_owned(),
            Self::Retired { .. } => "已移除".to_owned(),
            Self::Unknown(kind) => format!("未知状态（{kind}）"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotPermissions {
    pub groups: Vec<String>,
    pub manage_scope: Option<String>,
    pub modes: Vec<(String, Vec<String>)>,
    pub has_agent_configs: bool,
}

impl BotPermissions {
    pub fn from_value(value: &Value) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        let groups = array_values(value.get("groups"))
            .into_iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let modes = value
            .get("modes")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .map(|(provider, ids)| {
                        let ids = ids
                            .as_array()
                            .map(|items| {
                                items
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .map(str::to_owned)
                                    .collect()
                            })
                            .unwrap_or_default();
                        (provider.clone(), ids)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            groups,
            manage_scope: non_empty(str_at(value, "manageScope")),
            modes,
            has_agent_configs: value
                .get("agentConfigs")
                .and_then(Value::as_array)
                .is_some(),
        })
    }

    pub fn preset_label(&self) -> &'static str {
        let has = |group: &str| self.groups.iter().any(|item| item == group);
        let legacy = has("agents") && !has("create_agents") && !has("manage_agents");
        let core = has("observe");
        if self.groups.len() == 1 && core {
            return "只观察";
        }
        let assistant_groups = ["observe", "stop", "schedules"];
        let agent_groups = if legacy {
            ["agents"].as_slice()
        } else {
            ["create_agents", "manage_agents"].as_slice()
        };
        let only_base = self.groups.iter().all(|group| {
            assistant_groups.contains(&group.as_str()) || agent_groups.contains(&group.as_str())
        });
        let base_present = core
            && has("stop")
            && has("schedules")
            && agent_groups.iter().all(|group| has(group));
        if base_present && only_base {
            return "助手";
        }
        let manager_allowed = [
            "observe",
            "stop",
            "schedules",
            "create_agents",
            "manage_agents",
            "create_workspaces",
            "scripts",
        ];
        if base_present
            && has("create_workspaces")
            && has("scripts")
            && !has("terminals")
            && self
                .groups
                .iter()
                .all(|group| manager_allowed.contains(&group.as_str()))
        {
            return "管理者";
        }
        "自定义"
    }

    pub fn groups_summary(&self) -> String {
        if self.groups.is_empty() {
            return "（无）".to_owned();
        }
        self.groups.join(", ")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotView {
    pub workspace_id: String,
    pub execution: BotExecution,
    pub builtin_channel_id: String,
    pub state: BotStateKind,
    pub permissions: Option<BotPermissions>,
    pub wake_scope: Option<String>,
    pub created_at: String,
}

impl BotView {
    pub fn from_value(value: &Value) -> Option<Self> {
        let workspace_id = str_at(value, "workspaceId")?;
        let execution = value
            .get("execution")
            .and_then(BotExecution::from_value)
            .unwrap_or_default();
        Some(Self {
            workspace_id,
            execution,
            builtin_channel_id: str_at(value, "builtinChannelId").unwrap_or_default(),
            state: value
                .get("state")
                .map(BotStateKind::from_value)
                .unwrap_or_default(),
            permissions: value
                .get("permissions")
                .and_then(BotPermissions::from_value),
            wake_scope: non_empty(str_at(value, "wakeScope")),
            created_at: str_at(value, "createdAt").unwrap_or_default(),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotConversation {
    pub id: String,
    pub channel_id: String,
    pub peer: String,
    pub generation: u64,
    pub next_sequence: u64,
    pub session_agent_id: Option<String>,
    pub channel_kind: Option<String>,
    pub last_activity_at: Option<String>,
}

impl BotConversation {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = str_at(value, "id")?;
        Some(Self {
            id,
            channel_id: str_at(value, "channelId").unwrap_or_default(),
            peer: str_at(value, "peer").unwrap_or_default(),
            generation: value.get("generation").and_then(Value::as_u64).unwrap_or(0),
            next_sequence: value
                .get("nextSequence")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            session_agent_id: non_empty(str_at(value, "sessionAgentId")),
            channel_kind: non_empty(str_at(value, "channelKind")),
            last_activity_at: non_empty(str_at(value, "lastActivityAt")),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotTurnMessage {
    pub id: String,
    pub text: String,
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotNotification {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub summary: Option<String>,
}

impl BotNotification {
    pub fn from_value(value: &Value) -> Option<Self> {
        Some(Self {
            id: str_at(value, "id").unwrap_or_default(),
            kind: str_at(value, "kind").unwrap_or_default(),
            title: str_at(value, "title").unwrap_or_default(),
            summary: non_empty(str_at(value, "summary")),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotTurn {
    pub id: String,
    pub conversation_id: String,
    pub message_id: String,
    pub sequence: u64,
    pub generation: u64,
    pub text: String,
    pub reply: Option<String>,
    pub messages: Vec<BotTurnMessage>,
    pub status: String,
    pub delivery: String,
    pub error: Option<String>,
    pub created_at: String,
    pub wake: Vec<BotNotification>,
    pub silent: bool,
    pub passive: bool,
}

impl BotTurn {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = str_at(value, "id")?;
        let messages = array_values(value.get("messages"))
            .into_iter()
            .filter_map(|message| {
                let id = str_at(message, "id")?;
                Some(BotTurnMessage {
                    id,
                    text: str_at(message, "text").unwrap_or_default(),
                    status: str_at(message, "status").unwrap_or_else(|| "completed".to_owned()),
                })
            })
            .collect();
        let wake = value
            .get("wake")
            .and_then(|wake| wake.get("notifications"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(BotNotification::from_value)
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            id,
            conversation_id: str_at(value, "conversationId").unwrap_or_default(),
            message_id: str_at(value, "messageId").unwrap_or_default(),
            sequence: value.get("sequence").and_then(Value::as_u64).unwrap_or(0),
            generation: value.get("generation").and_then(Value::as_u64).unwrap_or(0),
            text: str_at(value, "text").unwrap_or_default(),
            reply: non_empty(str_at(value, "reply")),
            messages,
            status: str_at(value, "status").unwrap_or_default(),
            delivery: str_at(value, "delivery").unwrap_or_default(),
            error: non_empty(str_at(value, "error")),
            created_at: str_at(value, "createdAt").unwrap_or_default(),
            wake,
            silent: value.get("silent").and_then(Value::as_bool).unwrap_or(false),
            passive: value.get("passive").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    pub fn is_pending(&self) -> bool {
        matches!(
            self.status.as_str(),
            "queued" | "sending" | "running" | "needs_approval"
        )
    }

    pub fn has_wake(&self) -> bool {
        !self.wake.is_empty()
    }

    pub fn status_label(&self) -> String {
        match self.status.as_str() {
            "queued" => "排队中".to_owned(),
            "sending" => "正在启动…".to_owned(),
            "running" => "处理中…".to_owned(),
            "needs_approval" => "等待批准".to_owned(),
            "completed" => "已完成".to_owned(),
            "failed" => "失败".to_owned(),
            "uncertain" => "执行已中断，请重置 Bot 对话后继续".to_owned(),
            "cancelled" => "已取消".to_owned(),
            other => other.to_owned(),
        }
    }

    /// Assistant replies shown in chat; hides the `NO_REPLY` sentinel on wake/passive
    /// turns and legacy `reply` fallback while keeping normal messages untouched.
    pub fn visible_messages(&self) -> Vec<BotTurnMessage> {
        let messages = if !self.messages.is_empty() {
            self.messages.clone()
        } else if let Some(reply) = self.reply.as_deref() {
            vec![BotTurnMessage {
                id: "legacy".to_owned(),
                text: reply.to_owned(),
                status: "completed".to_owned(),
            }]
        } else {
            Vec::new()
        };
        if !self.has_wake() && !self.passive {
            return messages;
        }
        if self.silent {
            return Vec::new();
        }
        let pending = self.is_pending();
        messages
            .into_iter()
            .filter(|message| {
                let text = message.text.trim();
                if text == "NO_REPLY" {
                    return false;
                }
                !(pending && !text.is_empty() && "NO_REPLY".starts_with(text))
            })
            .collect()
    }

    #[allow(dead_code)]
    pub fn reply_text(&self) -> Option<String> {
        let messages = self.visible_messages();
        if messages.is_empty() {
            None
        } else {
            Some(
                messages
                    .iter()
                    .map(|message| message.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            )
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotChannel {
    pub id: String,
    pub kind: String,
    pub enabled: bool,
    pub access: Option<String>,
}

impl BotChannel {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = str_at(value, "id")?;
        let kind = value
            .get("config")
            .and_then(|config| config.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        Some(Self {
            id,
            kind,
            enabled: value.get("enabled").and_then(Value::as_bool).unwrap_or(false),
            access: non_empty(str_at(value, "access")),
        })
    }

    pub fn kind_label(&self) -> &str {
        match self.kind.as_str() {
            "builtin" => "Ait 内置",
            "telegram" => "Telegram",
            "feishu" => "飞书",
            "lark" => "Lark",
            "weixin" => "微信",
            "qq" => "QQ",
            "photon_imessage" => "iMessage",
            "webhook" => "Webhook",
            "github" => "GitHub",
            other => other,
        }
    }

    pub fn access_label(&self) -> &str {
        match self.access.as_deref().unwrap_or("same") {
            "same" => "与 Ait 相同",
            "observe" => "只查看",
            "chat" => "只对话",
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bot_view_execution_state_and_permissions() {
        let view = BotView::from_value(&json!({
            "workspaceId": "w1",
            "execution": {"provider": "codex", "model": "gpt-5", "modeId": null, "thinking": "high"},
            "builtinChannelId": "c1",
            "state": {"kind": "paused", "reason": "user"},
            "permissions": {
                "groups": ["observe", "create_agents", "manage_agents", "stop", "schedules"],
                "modes": {"codex": ["auto"]},
                "manageScope": "bot"
            },
            "wakeScope": "own",
            "createdAt": "t"
        }))
        .expect("bot view");
        assert_eq!(view.execution.display(), "codex · gpt-5");
        assert!(view.state.is_paused());
        assert_eq!(view.state.label(), "已暂停");
        let permissions = view.permissions.expect("permissions");
        assert_eq!(permissions.preset_label(), "助手");
        assert_eq!(permissions.groups_summary().split(", ").count(), 5);
        assert_eq!(permissions.manage_scope.as_deref(), Some("bot"));
        assert_eq!(permissions.modes.len(), 1);

        let active = BotView::from_value(&json!({"workspaceId": "w2", "state": {"kind": "active"}}))
            .expect("active bot");
        assert!(active.state.is_active());
        assert!(BotPermissions::default().preset_label() == "自定义");
    }

    #[test]
    fn turn_pending_visible_reply_and_silent_sentinels() {
        let turn = BotTurn::from_value(&json!({
            "id": "t1", "conversationId": "c1", "messageId": "m1",
            "sequence": 1, "generation": 0, "text": "hello",
            "reply": "legacy reply", "status": "running", "delivery": "pending",
            "messages": [
                {"id": "a", "text": "partial", "status": "streaming"},
                {"id": "b", "text": " more", "status": "streaming"}
            ]
        }))
        .expect("turn");
        assert!(turn.is_pending());
        assert_eq!(turn.status_label(), "处理中…");
        assert_eq!(turn.reply_text().as_deref(), Some("partial\n\n more"));

        let silent = BotTurn::from_value(&json!({
            "id": "t2", "conversationId": "c1", "messageId": "m2",
            "sequence": 2, "generation": 0, "text": "event",
            "status": "completed", "delivery": "delivered",
            "wake": {"notifications": [{"id": "n1", "kind": "agent_finished", "title": "done"}]},
            "silent": true, "reply": "NO_REPLY"
        }))
        .expect("silent wake");
        assert!(silent.has_wake());
        assert!(silent.reply_text().is_none());

        let pending_wake = BotTurn::from_value(&json!({
            "id": "t3", "conversationId": "c1", "messageId": "m3",
            "sequence": 3, "generation": 0, "text": "event",
            "status": "running", "delivery": "pending",
            "wake": {"notifications": [{"id": "n2", "kind": "agent_finished", "title": "done"}]},
            "messages": [{"id": "a", "text": "NO_", "status": "streaming"}]
        }))
        .expect("pending wake");
        assert!(pending_wake.reply_text().is_none());
    }

    #[test]
    fn parses_channels_and_conversations() {
        let channel = BotChannel::from_value(&json!({
            "id": "c1", "config": {"kind": "feishu", "appId": "a"}, "enabled": true
        }))
        .expect("channel");
        assert_eq!(channel.kind_label(), "飞书");
        assert_eq!(channel.access_label(), "与 Ait 相同");

        let conversation = BotConversation::from_value(&json!({
            "id": "conv1", "channelId": "c1", "peer": "owner", "generation": 2,
            "nextSequence": 5, "sessionAgentId": "agent-1", "channelKind": "builtin"
        }))
        .expect("conversation");
        assert_eq!(conversation.id, "conv1");
        assert_eq!(conversation.generation, 2);
        assert_eq!(conversation.session_agent_id.as_deref(), Some("agent-1"));
    }
}
