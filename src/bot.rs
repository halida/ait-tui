//! Workspace Bot protocol DTOs, derived state, and formatting.
//!
//! Mirrors the Workspace Bot feature of the ait desktop/mobile clients: a
//! single Bot per Workspace, configured with an execution (provider/model),
//! a built-in chat conversation, memory, permissions, and external channels.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::client::protocol::PendingPermission;

pub const BOT_GET_METHOD: &str = "bot.get.request";
pub const BOT_SETUP_METHOD: &str = "bot.setup.request";
pub const BOT_UPDATE_METHOD: &str = "bot.update.request";
pub const BOT_PERMISSIONS_UPDATE_METHOD: &str = "bot.permissions.update.request";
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
pub const BOT_NOTIFICATIONS_LIST_METHOD: &str = "bot.notifications.list.request";
pub const BOT_TICKET_LIST_METHOD: &str = "bot.ticket.list.request";
pub const BOT_TICKET_GET_METHOD: &str = "bot.ticket.get.request";
pub const BOT_TICKET_UPDATE_METHOD: &str = "bot.ticket.update.request";
pub const BOT_TICKET_ANSWER_METHOD: &str = "bot.ticket.answer.request";

/// Maximum number of turns returned by one `bot.history.get.request`.
pub const BOT_HISTORY_PAGE: u64 = 50;

pub const BOT_TICKET_OPEN_LIMIT: usize = 50;
pub const BOT_TICKET_WITH_CLOSED_LIMIT: usize = 64;
pub const BOT_TICKET_MAX_TEXT_CHARS: usize = 2048;

pub const BOT_TICKET_CAPABILITIES: [&str; 3] = [
    BOT_TICKET_LIST_METHOD,
    BOT_TICKET_GET_METHOD,
    BOT_TICKET_UPDATE_METHOD,
];

pub const BOT_AGENT_CONFIGS_FEATURE: &str = "workspace-bot-agent-configs-v1";
pub const PROVIDER_MODES_LIST_METHOD: &str = "provider.modes.list.request";
pub const PROVIDER_FEATURES_LIST_METHOD: &str = "provider.features.list.request";
pub const MAX_BOT_AGENT_CONFIGS: usize = 64;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BotWakeScope {
    #[default]
    Own,
    All,
}

impl BotWakeScope {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "own" => Some(Self::Own),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Own => "own",
            Self::All => "all",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            Self::Own => Self::All,
            Self::All => Self::Own,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Own => "仅自己的工作（默认）",
            Self::All => "此 Workspace 中的全部通知",
        }
    }

    pub fn display_label(raw: &str) -> &str {
        match Self::parse(raw) {
            Some(scope) => scope.label(),
            None => raw,
        }
    }
}

pub const BOT_WAKE_SCOPE_HINT: &str =
    "默认仅接收 Bot 启动的 Agent 和定时任务通知。全部通知会增加模型调用。";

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

fn is_valid_config_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id == id.trim() && !id.chars().any(char::is_control)
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum BotAgentFeatureValue {
    Bool(bool),
    String(String),
}

impl BotAgentFeatureValue {
    pub fn from_value(value: &Value) -> Option<Self> {
        if let Some(flag) = value.as_bool() {
            Some(Self::Bool(flag))
        } else {
            value.as_str().map(|s| Self::String(s.to_owned()))
        }
    }

    pub fn to_value(&self) -> Value {
        match self {
            Self::Bool(flag) => Value::Bool(*flag),
            Self::String(text) => Value::String(text.clone()),
        }
    }

    pub fn display(&self) -> String {
        match self {
            Self::Bool(flag) => flag.to_string(),
            Self::String(text) => text.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotAgentConfig {
    pub provider: String,
    pub model: String,
    pub mode_id: String,
    pub thinking_option_id: Option<String>,
    pub feature_values: BTreeMap<String, BotAgentFeatureValue>,
}

impl BotAgentConfig {
    pub fn from_value(value: &Value) -> Option<Self> {
        let provider = non_empty(str_at(value, "provider"))?;
        let model = non_empty(str_at(value, "model"))?;
        let mode_id = non_empty(str_at(value, "modeId"))?;
        let thinking_option_id = non_empty(str_at(value, "thinkingOptionId"));
        let feature_values = value
            .get("featureValues")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .filter_map(|(key, val)| {
                        BotAgentFeatureValue::from_value(val).map(|parsed| (key.clone(), parsed))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            provider,
            model,
            mode_id,
            thinking_option_id,
            feature_values,
        })
    }

    pub fn to_value(&self) -> Value {
        let mut features = Map::new();
        for (key, value) in &self.feature_values {
            features.insert(key.clone(), value.to_value());
        }
        json!({
            "provider": self.provider,
            "model": self.model,
            "modeId": self.mode_id,
            "thinkingOptionId": self.thinking_option_id,
            "featureValues": Value::Object(features),
        })
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if !is_valid_config_id(&self.provider) || self.provider.contains('/') {
            return Err("服务提供方标识无效");
        }
        if !is_valid_config_id(&self.model) {
            return Err("模型标识无效");
        }
        if !is_valid_config_id(&self.mode_id) {
            return Err("权限模式标识无效");
        }
        if let Some(thinking) = self.thinking_option_id.as_deref()
            && !is_valid_config_id(thinking)
        {
            return Err("推理选项标识无效");
        }
        if self.feature_values.len() > 64 {
            return Err("功能项数量超过上限（最多 64 项）");
        }
        for (key, value) in &self.feature_values {
            if !is_valid_config_id(key) {
                return Err("功能项键名无效");
            }
            if let BotAgentFeatureValue::String(text) = value
                && !is_valid_config_id(text)
            {
                return Err("功能项取值无效");
            }
        }
        Ok(())
    }

    pub fn title(&self) -> String {
        format!("{} / {}", self.provider, self.model)
    }

    pub fn details_summary(&self) -> String {
        let mut parts = Vec::new();
        parts.push(self.mode_id.clone());
        if let Some(thinking) = self.thinking_option_id.as_deref() {
            parts.push(thinking.to_owned());
        }
        for (key, value) in &self.feature_values {
            parts.push(format!("{key} = {}", value.display()));
        }
        parts.join(" · ")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotPermissions {
    pub groups: Vec<String>,
    pub manage_scope: Option<String>,
    pub modes: Vec<(String, Vec<String>)>,
    pub has_agent_configs: bool,
    pub agent_configs: Option<Vec<BotAgentConfig>>,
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
        let agent_configs = value
            .get("agentConfigs")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(BotAgentConfig::from_value)
                    .collect()
            });
        Some(Self {
            groups,
            manage_scope: non_empty(str_at(value, "manageScope")),
            modes,
            has_agent_configs: agent_configs.is_some(),
            agent_configs,
        })
    }

    pub fn agent_configs_slice(&self) -> &[BotAgentConfig] {
        self.agent_configs.as_deref().unwrap_or(&[])
    }

    /// Return an updated profile with the given exact `agentConfigs` list.
    /// Per `BotPermissionsSchema`, setting `agentConfigs` requires `modes` to be empty.
    pub fn with_agent_configs(&self, configs: Vec<BotAgentConfig>) -> Self {
        Self {
            groups: self.groups.clone(),
            manage_scope: self.manage_scope.clone(),
            modes: Vec::new(),
            has_agent_configs: true,
            agent_configs: Some(configs),
        }
    }

    pub fn to_value(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("groups".to_owned(), json!(self.groups));
        let mut modes = Map::new();
        if self.agent_configs.is_none() {
            for (provider, ids) in &self.modes {
                if !ids.is_empty() {
                    modes.insert(provider.clone(), json!(ids));
                }
            }
        }
        obj.insert("modes".to_owned(), Value::Object(modes));
        if let Some(scope) = self.manage_scope.as_deref() {
            obj.insert("manageScope".to_owned(), json!(scope));
        }
        if let Some(configs) = &self.agent_configs {
            obj.insert(
                "agentConfigs".to_owned(),
                Value::Array(configs.iter().map(BotAgentConfig::to_value).collect()),
            );
        }
        Value::Object(obj)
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

/// Keep the newer of two ISO-8601 activity timestamps.
///
/// Invalid or empty values are ignored so a malformed older daemon field can
/// never move the activity time backwards or make sorting unstable.
pub fn merge_activity_timestamp(current: Option<&str>, candidate: &str) -> Option<String> {
    let candidate = candidate.trim();
    if candidate.is_empty() {
        return current
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
    }
    let Some(current) = current.map(str::trim).filter(|text| !text.is_empty()) else {
        return Some(candidate.to_owned());
    };
    let newer = match (
        crate::schedules::parse_iso_ms(current),
        crate::schedules::parse_iso_ms(candidate),
    ) {
        (Some(current_ms), Some(candidate_ms)) => candidate_ms > current_ms,
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (None, None) => candidate > current,
    };
    Some(if newer {
        candidate.to_owned()
    } else {
        current.to_owned()
    })
}

/// Latest turn admission time across a `bot.conversation.list.request` result.
pub fn latest_conversation_activity(result: &Value) -> Option<String> {
    array_values(result.get("conversations"))
        .into_iter()
        .filter_map(BotConversation::from_value)
        .filter_map(|conversation| conversation.last_activity_at)
        .fold(None, |latest, timestamp| {
            merge_activity_timestamp(latest.as_deref(), &timestamp)
        })
}

/// Latest `updatedAt` across a `bot.ticket.list.request` result.
pub fn latest_ticket_activity(result: &Value) -> Option<String> {
    array_values(result.get("tickets"))
        .into_iter()
        .filter_map(BotTicketSummary::from_value)
        .map(|ticket| ticket.updated_at)
        .fold(None, |latest, timestamp| {
            merge_activity_timestamp(latest.as_deref(), &timestamp)
        })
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

    /// Exclusive cursor that fetches the newest history page.
    ///
    /// `next_sequence` is the next sequence to assign, so the newest turn is
    /// `next_sequence - 1`. The server starts at `afterSequence + 1`, hence a
    /// page of `BOT_HISTORY_PAGE` turns starts after `next_sequence - PAGE - 1`.
    pub fn latest_history_after(&self) -> u64 {
        self.next_sequence.saturating_sub(BOT_HISTORY_PAGE + 1)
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

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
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
    pub pending_permissions: Vec<PendingPermission>,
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
        let pending_permissions = array_values(value.get("pendingPermissions"))
            .into_iter()
            .filter_map(PendingPermission::from_value)
            .collect();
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
            pending_permissions,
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotTicketWaiting {
    pub reason: String,
    pub agent_id: String,
    pub since: String,
    pub question: Option<String>,
}

impl BotTicketWaiting {
    pub fn from_value(value: &Value) -> Option<Self> {
        let reason = str_at(value, "reason")?;
        let agent_id = str_at(value, "agentId")?;
        Some(Self {
            reason,
            agent_id,
            since: str_at(value, "since").unwrap_or_default(),
            question: non_empty(str_at(value, "question")),
        })
    }

    pub fn is_blocked(&self) -> bool {
        self.reason == "blocked"
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotTicketAssignment {
    pub agent_id: String,
    pub workspace_id: String,
    pub assigned_at: String,
}

impl BotTicketAssignment {
    pub fn from_value(value: &Value) -> Option<Self> {
        let agent_id = str_at(value, "agentId")?;
        Some(Self {
            agent_id,
            workspace_id: str_at(value, "workspaceId").unwrap_or_default(),
            assigned_at: str_at(value, "assignedAt").unwrap_or_default(),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotTicketPullChecks {
    pub failing: u64,
    pub pending: u64,
    pub total: u64,
}

impl BotTicketPullChecks {
    pub fn from_value(value: &Value) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        Some(Self {
            failing: value.get("failing").and_then(Value::as_u64).unwrap_or(0),
            pending: value.get("pending").and_then(Value::as_u64).unwrap_or(0),
            total: value.get("total").and_then(Value::as_u64).unwrap_or(0),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotTicketPull {
    pub number: u64,
    pub url: String,
    pub title: String,
    pub bound_by: String,
    pub agent_id: Option<String>,
    pub bound_at: String,
    pub state: String,
    pub checks: Option<BotTicketPullChecks>,
    pub polled_at: Option<String>,
    pub error: Option<String>,
}

impl BotTicketPull {
    pub fn from_value(value: &Value) -> Option<Self> {
        let number = value.get("number").and_then(Value::as_u64)?;
        Some(Self {
            number,
            url: str_at(value, "url").unwrap_or_default(),
            title: str_at(value, "title").unwrap_or_default(),
            bound_by: str_at(value, "boundBy").unwrap_or_default(),
            agent_id: non_empty(str_at(value, "agentId")),
            bound_at: str_at(value, "boundAt").unwrap_or_default(),
            state: str_at(value, "state").unwrap_or_default(),
            checks: value
                .get("checks")
                .and_then(BotTicketPullChecks::from_value),
            polled_at: non_empty(str_at(value, "polledAt")),
            error: non_empty(str_at(value, "error")),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotTicketReport {
    pub sequence: u64,
    pub at: String,
    pub source: String,
    pub kind: String,
    pub agent_id: Option<String>,
    pub text: String,
    pub status: Option<String>,
}

impl BotTicketReport {
    pub fn from_value(value: &Value) -> Option<Self> {
        let sequence = value.get("sequence").and_then(Value::as_u64)?;
        Some(Self {
            sequence,
            at: str_at(value, "at").unwrap_or_default(),
            source: str_at(value, "source").unwrap_or_default(),
            kind: str_at(value, "kind").unwrap_or_default(),
            agent_id: non_empty(str_at(value, "agentId")),
            text: str_at(value, "text").unwrap_or_default(),
            status: non_empty(str_at(value, "status")),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotTicketSummary {
    pub id: String,
    pub title: String,
    pub status: String,
    pub waiting: Option<BotTicketWaiting>,
    pub conversation_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub closed_at: Option<String>,
    pub outcome: Option<String>,
    pub assignments: Vec<BotTicketAssignment>,
    pub pulls: Vec<BotTicketPull>,
    pub latest_report: Option<BotTicketReport>,
}

impl BotTicketSummary {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = str_at(value, "id")?;
        Some(Self {
            id,
            title: str_at(value, "title").unwrap_or_default(),
            status: str_at(value, "status").unwrap_or_default(),
            waiting: value.get("waiting").and_then(BotTicketWaiting::from_value),
            conversation_id: non_empty(str_at(value, "conversationId")),
            created_at: str_at(value, "createdAt").unwrap_or_default(),
            updated_at: str_at(value, "updatedAt").unwrap_or_default(),
            closed_at: non_empty(str_at(value, "closedAt")),
            outcome: non_empty(str_at(value, "outcome")),
            assignments: array_values(value.get("assignments"))
                .into_iter()
                .filter_map(BotTicketAssignment::from_value)
                .collect(),
            pulls: array_values(value.get("pulls"))
                .into_iter()
                .filter_map(BotTicketPull::from_value)
                .collect(),
            latest_report: value
                .get("latestReport")
                .and_then(BotTicketReport::from_value),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotTicket {
    pub id: String,
    pub title: String,
    pub status: String,
    pub waiting: Option<BotTicketWaiting>,
    pub conversation_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub closed_at: Option<String>,
    pub outcome: Option<String>,
    pub assignments: Vec<BotTicketAssignment>,
    pub pulls: Vec<BotTicketPull>,
    pub request: String,
    pub reports: Vec<BotTicketReport>,
}

impl BotTicket {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = str_at(value, "id")?;
        Some(Self {
            id,
            title: str_at(value, "title").unwrap_or_default(),
            status: str_at(value, "status").unwrap_or_default(),
            waiting: value.get("waiting").and_then(BotTicketWaiting::from_value),
            conversation_id: non_empty(str_at(value, "conversationId")),
            created_at: str_at(value, "createdAt").unwrap_or_default(),
            updated_at: str_at(value, "updatedAt").unwrap_or_default(),
            closed_at: non_empty(str_at(value, "closedAt")),
            outcome: non_empty(str_at(value, "outcome")),
            assignments: array_values(value.get("assignments"))
                .into_iter()
                .filter_map(BotTicketAssignment::from_value)
                .collect(),
            pulls: array_values(value.get("pulls"))
                .into_iter()
                .filter_map(BotTicketPull::from_value)
                .collect(),
            request: str_at(value, "request").unwrap_or_default(),
            reports: array_values(value.get("reports"))
                .into_iter()
                .filter_map(BotTicketReport::from_value)
                .collect(),
        })
    }

    pub fn to_summary(&self) -> BotTicketSummary {
        BotTicketSummary {
            id: self.id.clone(),
            title: self.title.clone(),
            status: self.status.clone(),
            waiting: self.waiting.clone(),
            conversation_id: self.conversation_id.clone(),
            created_at: self.created_at.clone(),
            updated_at: self.updated_at.clone(),
            closed_at: self.closed_at.clone(),
            outcome: self.outcome.clone(),
            assignments: self.assignments.clone(),
            pulls: self.pulls.clone(),
            latest_report: self.reports.last().cloned(),
        }
    }

    /// True when the ticket is waiting on a blocked worker's question.
    pub fn is_waiting_blocked(&self) -> bool {
        self.status == "waiting"
            && self
                .waiting
                .as_ref()
                .is_some_and(BotTicketWaiting::is_blocked)
    }

    /// True when the owner can close/cancel this ticket (open or waiting).
    pub fn can_close(&self) -> bool {
        matches!(self.status.as_str(), "open" | "waiting")
    }
}

/// Whether the ticket is in a closed state (`done`, `failed`, or `cancelled`).
pub fn is_ticket_closed(status: &str) -> bool {
    matches!(status, "done" | "failed" | "cancelled")
}

fn ticket_status_rank(status: &str) -> u8 {
    if status == "waiting" {
        0
    } else if is_ticket_closed(status) {
        2
    } else {
        1
    }
}

/// Sort tickets with waiting first, then other open ones, then closed ones,
/// preserving the host's relative order within each bucket.
pub fn order_tickets(tickets: &[BotTicketSummary]) -> Vec<BotTicketSummary> {
    let mut indexed: Vec<(usize, BotTicketSummary)> =
        tickets.iter().cloned().enumerate().collect();
    indexed.sort_by_key(|(idx, ticket)| (ticket_status_rank(&ticket.status), *idx));
    indexed.into_iter().map(|(_, ticket)| ticket).collect()
}

/// Return `(open_count, waiting_count)` for the given ticket summaries.
pub fn count_open_tickets(tickets: &[BotTicketSummary]) -> (usize, usize) {
    let mut open = 0usize;
    let mut waiting = 0usize;
    for ticket in tickets {
        if !is_ticket_closed(&ticket.status) {
            open += 1;
            if ticket.status == "waiting" {
                waiting += 1;
            }
        }
    }
    (open, waiting)
}

pub fn ticket_status_symbol(status: &str) -> &'static str {
    match status {
        "waiting" => "!",
        "done" => "✓",
        "failed" => "✕",
        "cancelled" => "⊘",
        _ => "●",
    }
}

pub fn ticket_status_label(status: &str) -> &str {
    match status {
        "open" => "进行中",
        "waiting" => "等待处理",
        "done" => "已完成",
        "failed" => "失败",
        "cancelled" => "已取消",
        other if !other.is_empty() => other,
        _ => "其他",
    }
}

pub fn ticket_waiting_label(waiting: Option<&BotTicketWaiting>) -> &str {
    match waiting.map(|w| w.reason.as_str()) {
        Some("permission") => "等待权限审批",
        Some("blocked") => "等待回答问题",
        Some(other) if !other.is_empty() => other,
        _ => "等待处理",
    }
}

pub fn ticket_report_source_label(source: &str) -> &str {
    match source {
        "agent" => "Agent",
        "bot" => "Bot",
        "user" => "你",
        "system" => "系统",
        other if !other.is_empty() => other,
        _ => "其他",
    }
}

pub fn ticket_report_kind_label(kind: &str) -> &str {
    match kind {
        "progress" => "进展",
        "blocked" => "阻塞提问",
        "done" => "完成",
        "failed" => "失败",
        "agent_finished" => "Agent 已结束",
        "agent_failed" => "Agent 失败",
        "agent_permission" => "等待权限",
        "note" => "备注",
        "status" => "状态变更",
        "pull" => "PR 更新",
        "answer" => "已回答",
        other if !other.is_empty() => other,
        _ => "记录",
    }
}

pub fn ticket_pull_state_label(state: &str) -> &str {
    match state {
        "open" => "开放中",
        "merged" => "已合并",
        "closed" => "已关闭",
        other if !other.is_empty() => other,
        _ => "未知",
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

    #[test]
    fn parses_validates_and_serializes_bot_agent_configs() {
        let view = BotView::from_value(&json!({
            "workspaceId": "w1",
            "execution": {"provider": "codex", "model": "gpt-5", "modeId": null, "thinking": null},
            "builtinChannelId": "c1",
            "state": {"kind": "active"},
            "permissions": {
                "groups": ["observe", "create_agents"],
                "modes": {},
                "manageScope": "bot",
                "agentConfigs": [
                    {
                        "provider": "codex",
                        "model": "gpt-5.4",
                        "modeId": "auto",
                        "thinkingOptionId": "high",
                        "featureValues": {"fast_mode": true, "sandbox": "workspace-write"}
                    }
                ]
            }
        }))
        .expect("bot view");
        let permissions = view.permissions.expect("permissions");
        assert!(permissions.has_agent_configs);
        let configs = permissions.agent_configs_slice();
        assert_eq!(configs.len(), 1);
        assert_eq!(configs[0].title(), "codex / gpt-5.4");
        assert_eq!(
            configs[0].details_summary(),
            "auto · high · fast_mode = true · sandbox = workspace-write"
        );
        assert!(configs[0].validate().is_ok());

        // Invalid provider containing '/' or empty model must be rejected.
        let mut invalid = configs[0].clone();
        invalid.provider = "bad/provider".to_owned();
        assert!(invalid.validate().is_err());

        // Switching from legacy modes to agentConfigs must clear modes to {} per schema.
        let legacy = BotPermissions {
            groups: vec!["observe".to_owned(), "create_agents".to_owned()],
            manage_scope: Some("bot".to_owned()),
            modes: vec![("codex".to_owned(), vec!["auto".to_owned()])],
            has_agent_configs: false,
            agent_configs: None,
        };
        let updated = legacy.with_agent_configs(configs.to_vec());
        let serialized = updated.to_value();
        assert_eq!(serialized["modes"], json!({}));
        assert_eq!(serialized["manageScope"], json!("bot"));
        assert_eq!(serialized["agentConfigs"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn parses_bot_tickets_orders_waiting_first_and_counts_open() {
        let open_summary = BotTicketSummary::from_value(&json!({
            "id": "t-open",
            "title": "Build feature",
            "status": "open",
            "createdAt": "2026-12-21T01:00:00Z",
            "updatedAt": "2026-12-21T02:00:00Z",
            "assignments": [{"agentId": "a1", "workspaceId": "w1", "assignedAt": "2026-12-21T01:01:00Z"}],
            "pulls": [{
                "number": 42,
                "url": "https://github.com/org/repo/pull/42",
                "title": "feat: add tickets",
                "boundBy": "agent",
                "boundAt": "2026-12-21T01:30:00Z",
                "state": "open",
                "checks": {"failing": 1, "pending": 0, "total": 3},
                "error": "rate limited"
            }],
            "latestReport": {
                "sequence": 2,
                "at": "2026-12-21T02:00:00Z",
                "source": "agent",
                "kind": "progress",
                "agentId": "a1",
                "text": "Halfway done"
            }
        }))
        .expect("open summary");

        let waiting_summary = BotTicketSummary::from_value(&json!({
            "id": "t-wait",
            "title": "Need decision",
            "status": "waiting",
            "waiting": {
                "reason": "blocked",
                "agentId": "a2",
                "since": "2026-12-21T02:10:00Z",
                "question": "Should we keep backward compatibility?"
            },
            "createdAt": "2026-12-21T01:00:00Z",
            "updatedAt": "2026-12-21T02:10:00Z"
        }))
        .expect("waiting summary");

        let done_summary = BotTicketSummary::from_value(&json!({
            "id": "t-done",
            "title": "Old task",
            "status": "done",
            "outcome": "Shipped",
            "createdAt": "2026-12-20T01:00:00Z",
            "updatedAt": "2026-12-20T02:00:00Z",
            "closedAt": "2026-12-20T02:00:00Z"
        }))
        .expect("done summary");

        let ordered = order_tickets(&[
            done_summary.clone(),
            open_summary.clone(),
            waiting_summary.clone(),
        ]);
        let ids: Vec<&str> = ordered.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["t-wait", "t-open", "t-done"]);
        assert_eq!(count_open_tickets(&ordered), (2, 1));
        assert!(is_ticket_closed("done"));
        assert!(is_ticket_closed("cancelled"));
        assert!(is_ticket_closed("failed"));
        assert!(!is_ticket_closed("open"));
        assert!(!is_ticket_closed("future_status"));

        let detail = BotTicket::from_value(&json!({
            "id": "t-wait",
            "title": "Need decision",
            "status": "waiting",
            "waiting": {
                "reason": "blocked",
                "agentId": "a2",
                "since": "2026-12-21T02:10:00Z",
                "question": "Use SQLite or Postgres?"
            },
            "request": "Implement storage layer",
            "createdAt": "2026-12-21T01:00:00Z",
            "updatedAt": "2026-12-21T02:10:00Z",
            "reports": [
                {"sequence": 1, "at": "2026-12-21T02:10:00Z", "source": "agent", "kind": "blocked", "agentId": "a2", "text": "Need DB choice", "status": "waiting"}
            ]
        }))
        .expect("detail");
        assert!(detail.is_waiting_blocked());
        assert!(detail.can_close());
        assert_eq!(detail.reports.len(), 1);
        assert_eq!(detail.to_summary().latest_report.as_ref().unwrap().sequence, 1);
        assert_eq!(ticket_waiting_label(detail.waiting.as_ref()), "等待回答问题");
        assert_eq!(ticket_pull_state_label("merged"), "已合并");
    }

    #[test]
    fn conversation_latest_history_after_handles_page_boundaries() {
        let after = |next_sequence| {
            BotConversation {
                next_sequence,
                ..Default::default()
            }
            .latest_history_after()
        };
        assert_eq!(after(0), 0);
        assert_eq!(after(1), 0);
        assert_eq!(after(50), 0);
        assert_eq!(after(51), 0);
        assert_eq!(after(52), 1);
        assert_eq!(after(101), 50);
        assert_eq!(after(151), 100);
    }

    #[test]
    fn activity_timestamps_pick_newest_conversation_and_ticket_values() {
        assert_eq!(
            merge_activity_timestamp(Some("2026-12-22T10:00:00Z"), ""),
            Some("2026-12-22T10:00:00Z".to_owned())
        );
        assert_eq!(
            merge_activity_timestamp(None, " 2026-12-22T10:00:00Z "),
            Some("2026-12-22T10:00:00Z".to_owned())
        );
        assert_eq!(
            merge_activity_timestamp(Some("2026-12-22T10:00:00Z"), "2026-12-22T11:00:00+08:00"),
            Some("2026-12-22T10:00:00Z".to_owned()),
            "offset timestamps compare chronologically, not lexicographically"
        );
        assert_eq!(
            latest_conversation_activity(&json!({
                "conversations": [
                    {"id": "c1", "lastActivityAt": "2026-12-22T09:00:00Z"},
                    {"id": "c2", "lastActivityAt": null},
                    {"id": "c3", "lastActivityAt": "2026-12-22T18:00:00+08:00"}
                ]
            })),
            Some("2026-12-22T18:00:00+08:00".to_owned())
        );
        assert_eq!(
            latest_conversation_activity(&json!({"conversations": []})),
            None
        );
        assert_eq!(
            latest_ticket_activity(&json!({
                "tickets": [
                    {"id": "t1", "title": "A", "status": "open",
                     "createdAt": "2026-12-22T01:00:00Z", "updatedAt": "2026-12-22T08:00:00Z"},
                    {"id": "t2", "title": "B", "status": "done",
                     "createdAt": "2026-12-22T02:00:00Z", "updatedAt": "2026-12-22T09:30:00Z"}
                ]
            })),
            Some("2026-12-22T09:30:00Z".to_owned())
        );
    }

    #[test]
    fn wake_scope_parses_toggles_and_formats_labels() {
        assert_eq!(BotWakeScope::default(), BotWakeScope::Own);
        assert_eq!(BotWakeScope::parse("own"), Some(BotWakeScope::Own));
        assert_eq!(BotWakeScope::parse("all"), Some(BotWakeScope::All));
        assert_eq!(BotWakeScope::parse("future"), None);
        assert_eq!(BotWakeScope::Own.as_str(), "own");
        assert_eq!(BotWakeScope::All.as_str(), "all");
        assert_eq!(BotWakeScope::Own.toggled(), BotWakeScope::All);
        assert_eq!(BotWakeScope::All.toggled(), BotWakeScope::Own);
        assert_eq!(BotWakeScope::display_label("own"), "仅自己的工作（默认）");
        assert_eq!(
            BotWakeScope::display_label("all"),
            "此 Workspace 中的全部通知"
        );
        assert_eq!(BotWakeScope::display_label("future_scope"), "future_scope");
    }
}
