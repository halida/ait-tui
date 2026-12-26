use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Required hello capability enabling the single-socket daemon transport
/// (`ait-rust-single-v1`), raising the offered capabilities limit from 64 to 512.
pub const SINGLE_CONNECTION_CAPABILITY: &str = "connection.single.v1";
pub const AGENT_CONFIG_APPLY_METHOD: &str = "agent.config.apply.request";
pub const AGENT_STATISTICS_GET_METHOD: &str = "agent.statistics.get.request";
pub const AGENT_QUEUE_UPDATE_METHOD: &str = "agent.queue.update.request";

pub const CAPABILITIES: &[&str] = &[
    "server.info",
    "connection.ping",
    "server.status.subscribe",
    "subscription.release.request",
    "workspace.list.request",
    "workspace.create.request",
    "workspace.archive.request",
    "workspace.title.set.request",
    "agent.list.request",
    "agent.history.get.request",
    "agent.subagents.list.request",
    "agent.get.request",
    "agent.create.request",
    "agent.update.request",
    "agent.refresh.request",
    "agent.message.send.request",
    "agent.cancel.request",
    AGENT_QUEUE_UPDATE_METHOD,
    "agent.archive.request",
    crate::task_board::AGENT_ATTENTION_CLEAR_METHOD,
    crate::rewind::AGENT_REWIND_METHOD,
    crate::fork::AGENT_FORK_CONTEXT_METHOD,
    "agent.model.set.request",
    "agent.thinking.set.request",
    "agent.mode.set.request",
    AGENT_CONFIG_APPLY_METHOD,
    AGENT_STATISTICS_GET_METHOD,
    "agent.permission.resolve.request",
    "agent.timeline.get.request",
    "agent.timeline.set_subscription.request",
    crate::autocomplete::AGENT_COMMANDS_LIST_METHOD,
    crate::autocomplete::AGENT_COMMANDS_LIST_V2_METHOD,
    crate::side_questions::SIDE_QUESTION_ASK_METHOD,
    crate::side_questions::SIDE_QUESTION_CANCEL_METHOD,
    crate::side_questions::SIDE_QUESTION_HISTORY_METHOD,
    crate::side_questions::SIDE_QUESTION_TRANSFER_METHOD,
    "provider.available.list.request",
    "provider.models.list.request",
    crate::bot::PROVIDER_MODES_LIST_METHOD,
    crate::bot::PROVIDER_FEATURES_LIST_METHOD,
    "provider.usage.list.request",
    "provider.usage.ledger.request",
    // P1 host settings (Worker H): provider snapshot / refresh and diagnostic.
    "provider.snapshot.get.request",
    "provider.snapshot.refresh.request",
    "provider.diagnostic.request",
    "directory.suggestions.request",
    "fs.explorer.request",
    "fs.file.subscribe.request",
    "fs.file.unsubscribe.request",
    "file.upload.request",
    crate::git_diff::CHECKOUT_STATUS_GET_METHOD,
    crate::git_diff::CHECKOUT_DIFF_GET_METHOD,
    "schedule.list.request",
    "schedule.inspect.request",
    "schedule.logs.request",
    "schedule.pause.request",
    "schedule.resume.request",
    "schedule.run_once.request",
    "schedule.delete.request",
    "schedule.create.request",
    "schedule.update.request",
    crate::bot::BOT_GET_METHOD,
    crate::bot::BOT_SETUP_METHOD,
    crate::bot::BOT_UPDATE_METHOD,
    crate::bot::BOT_PERMISSIONS_UPDATE_METHOD,
    crate::bot::BOT_PAUSE_METHOD,
    crate::bot::BOT_RESUME_METHOD,
    crate::bot::BOT_REMOVE_METHOD,
    crate::bot::BOT_CONVERSATION_OPEN_METHOD,
    crate::bot::BOT_CONVERSATION_LIST_METHOD,
    crate::bot::BOT_CONVERSATION_RESET_METHOD,
    crate::bot::BOT_CONTEXT_RESET_METHOD,
    crate::bot::BOT_MESSAGE_SEND_METHOD,
    crate::bot::BOT_HISTORY_GET_METHOD,
    crate::bot::BOT_TURN_GET_METHOD,
    crate::bot::BOT_TURN_CANCEL_METHOD,
    crate::bot::BOT_MEMORY_GET_METHOD,
    crate::bot::BOT_MEMORY_UPDATE_METHOD,
    crate::bot::BOT_CHANNEL_LIST_METHOD,
    "bot.channel.status.request",
    crate::bot::BOT_NOTIFICATIONS_LIST_METHOD,
    crate::bot::BOT_TICKET_LIST_METHOD,
    crate::bot::BOT_TICKET_GET_METHOD,
    crate::bot::BOT_TICKET_UPDATE_METHOD,
    crate::bot::BOT_TICKET_ANSWER_METHOD,
    // P1 host settings (daemon config / diagnostics / lifecycle) and realtime
    // `status.daemon_config_changed` session event subscription.
    "daemon.config.get.request",
    "daemon.config.set.request",
    "daemon.config.reload.request",
    "daemon.get_status.request",
    "diagnostics.request",
    "server.restart.request",
    "session.events.set_subscription.request",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionOffer {
    pub major: u16,
    pub min_minor: u16,
    pub max_minor: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Hello {
        protocol: VersionOffer,
        client_id: String,
        capabilities: Vec<String>,
        required_capabilities: Vec<String>,
    },
    Request {
        request_id: String,
        method: String,
        #[serde(default)]
        params: Value,
    },
    Event {
        method: String,
        #[serde(default)]
        params: Value,
    },
}

impl ClientMessage {
    pub fn hello(client_id: &str) -> Self {
        Self::Hello {
            protocol: VersionOffer {
                major: 1,
                min_minor: 0,
                max_minor: 0,
            },
            client_id: client_id.to_owned(),
            capabilities: CAPABILITIES.iter().map(|s| (*s).to_owned()).collect(),
            required_capabilities: vec![SINGLE_CONNECTION_CAPABILITY.to_owned()],
        }
    }

    pub fn request(request_id: &str, method: &str, params: Value) -> Self {
        Self::Request {
            request_id: request_id.to_owned(),
            method: method.to_owned(),
            params,
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum ServerMessage {
    ServerInfo {
        info: Value,
        connection_id: String,
        negotiated_capabilities: Vec<String>,
    },
    Response {
        request_id: String,
        result: Value,
    },
    Error {
        request_id: Option<String>,
        code: String,
        message: String,
        retryable: bool,
    },
    Status {
        subscription_id: String,
        lifecycle: String,
    },
    Event {
        method: String,
        params: Value,
    },
    Unknown(Value),
}

impl ServerMessage {
    pub fn from_value(value: Value) -> Self {
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        match kind.as_str() {
            "server_info" => Self::ServerInfo {
                info: value.get("info").cloned().unwrap_or(Value::Null),
                connection_id: str_at(&value, "connection_id").unwrap_or_default(),
                negotiated_capabilities: string_array(value.get("negotiated_capabilities")),
            },
            "response" => Self::Response {
                request_id: str_at(&value, "request_id").unwrap_or_default(),
                result: value.get("result").cloned().unwrap_or(Value::Null),
            },
            "error" => Self::Error {
                request_id: value
                    .get("request_id")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                code: str_at(&value, "code").unwrap_or_else(|| "unknown_error".to_owned()),
                message: str_at(&value, "message").unwrap_or_default(),
                retryable: value
                    .get("retryable")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            },
            "status" => Self::Status {
                subscription_id: str_at(&value, "subscription_id").unwrap_or_default(),
                lifecycle: str_at(&value, "lifecycle").unwrap_or_default(),
            },
            "event" => Self::Event {
                method: str_at(&value, "method").unwrap_or_default(),
                params: value.get("params").cloned().unwrap_or(Value::Null),
            },
            _ => Self::Unknown(value),
        }
    }

    pub fn from_slice(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let value: Value = serde_json::from_slice(bytes)?;
        Ok(Self::from_value(value))
    }
}

fn str_at(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn val_str(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn val_bool(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn val_u64(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(Value::as_u64)
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workspace {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub title: Option<String>,
    pub project_display_name: String,
    pub project_custom_name: Option<String>,
    pub workspace_directory: String,
    pub status: String,
    pub pinned_at: Option<String>,
    pub status_entered_at: Option<String>,
    pub activity_at: Option<String>,
    pub labels: Vec<String>,
    /// Host this workspace belongs to (`local` for the direct daemon, the
    /// Hub node id for remote hosts); empty until tagged on receipt.
    pub host_id: String,
}

impl Workspace {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = val_str(value, "id")?;
        let name = val_str(value, "name")
            .or_else(|| val_str(value, "title"))
            .unwrap_or_else(|| id.clone());
        Some(Self {
            id,
            project_id: val_str(value, "projectId").unwrap_or_default(),
            name,
            title: val_str(value, "title"),
            project_display_name: val_str(value, "projectDisplayName").unwrap_or_default(),
            project_custom_name: val_str(value, "projectCustomName"),
            workspace_directory: val_str(value, "workspaceDirectory")
                .or_else(|| val_str(value, "cwd"))
                .unwrap_or_default(),
            status: val_str(value, "status").unwrap_or_else(|| "done".to_owned()),
            pinned_at: val_str(value, "pinnedAt"),
            status_entered_at: val_str(value, "statusEnteredAt"),
            activity_at: val_str(value, "activityAt"),
            labels: string_array(value.get("labels")),
            host_id: String::new(),
        })
    }

    pub fn display_name(&self) -> &str {
        self.title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.name)
    }

    pub fn project_label(&self) -> &str {
        self.project_custom_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                let s = self.project_display_name.as_str();
                (!s.trim().is_empty()).then_some(s)
            })
            .or_else(|| {
                let s = self.project_id.as_str();
                (!s.trim().is_empty()).then_some(s)
            })
            .unwrap_or("Other")
    }

    pub fn project_key(&self) -> String {
        if !self.project_id.trim().is_empty() {
            self.project_id.clone()
        } else {
            self.project_label().to_owned()
        }
    }

    pub fn latest_timestamp(&self) -> &str {
        match (
            self.activity_at.as_deref(),
            self.status_entered_at.as_deref(),
        ) {
            (Some(a), Some(b)) => {
                if a >= b {
                    a
                } else {
                    b
                }
            }
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => "",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct WorkspaceListResult {
    pub entries: Vec<Workspace>,
    pub subscription_id: Option<String>,
}

impl WorkspaceListResult {
    pub fn from_value(value: &Value) -> Self {
        let entries = value
            .get("entries")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Workspace::from_value).collect())
            .unwrap_or_default();
        Self {
            entries,
            subscription_id: val_str(value, "subscriptionId"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionAction {
    pub id: String,
    pub label: String,
    pub behavior: String,
    pub variant: Option<String>,
    pub intent: Option<String>,
}

impl PermissionAction {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = val_str(value, "id").filter(|id| !id.trim().is_empty())?;
        let behavior = val_str(value, "behavior")?;
        if !matches!(behavior.as_str(), "allow" | "deny") {
            return None;
        }
        Some(Self {
            id,
            label: val_str(value, "label").unwrap_or_default(),
            behavior,
            variant: val_str(value, "variant"),
            intent: val_str(value, "intent"),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PendingPermission {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub kind: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub detail: Option<Value>,
    pub owner_agent_id: Option<String>,
    pub requesting_agent_id: Option<String>,
    pub question_form: Option<crate::question::QuestionForm>,
    pub raw: Value,
}

impl PendingPermission {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = val_str(value, "id")?;
        let kind = val_str(value, "kind").unwrap_or_else(|| "other".to_owned());
        let question_form = if kind == "question" {
            value
                .get("input")
                .and_then(crate::question::QuestionForm::parse)
        } else {
            None
        };
        Some(Self {
            id,
            provider: val_str(value, "provider").unwrap_or_default(),
            name: val_str(value, "name").unwrap_or_default(),
            kind,
            title: val_str(value, "title"),
            description: val_str(value, "description"),
            detail: value.get("detail").cloned(),
            owner_agent_id: val_str(value, "ownerAgentId"),
            requesting_agent_id: val_str(value, "requestingAgentId"),
            question_form,
            raw: value.clone(),
        })
    }

    pub fn input(&self) -> &Value {
        self.raw.get("input").unwrap_or(&Value::Null)
    }

    pub fn question_form(&self) -> Option<&crate::question::QuestionForm> {
        self.question_form.as_ref()
    }

    pub fn is_plan(&self) -> bool {
        self.kind == "plan"
    }

    /// Extract Plan Markdown text following ait `PermissionRequestCard` precedence:
    /// `metadata.planText` -> `input.plan` -> `detail.text` (when detail.type == "plan").
    pub fn plan_markdown(&self) -> Option<String> {
        if let Some(plan) = self
            .raw
            .get("metadata")
            .and_then(|meta| val_str(meta, "planText"))
            .filter(|text| !text.trim().is_empty())
        {
            return Some(plan);
        }
        if let Some(plan) = val_str(self.input(), "plan").filter(|text| !text.trim().is_empty()) {
            return Some(plan);
        }
        if let Some(detail) = &self.detail
            && val_str(detail, "type").as_deref() == Some("plan")
            && let Some(plan) = val_str(detail, "text").filter(|text| !text.trim().is_empty())
        {
            return Some(plan);
        }
        None
    }

    /// Resolve effective structured detail, synthesizing a `shell` detail for
    /// `commandExecution` requests whose input only carries shell metadata keys.
    pub fn effective_detail(&self) -> Option<Value> {
        if self.name == "commandExecution"
            && let Some(obj) = self.input().as_object()
            && let Some(command) = obj.get("command").and_then(Value::as_str)
            && obj
                .keys()
                .all(|key| matches!(key.as_str(), "command" | "cwd" | "threadId" | "turnId" | "itemId"))
        {
            let mut synthesized = serde_json::Map::new();
            synthesized.insert("type".to_owned(), Value::String("shell".to_owned()));
            synthesized.insert("command".to_owned(), Value::String(command.to_owned()));
            if let Some(cwd) = obj.get("cwd").and_then(Value::as_str) {
                synthesized.insert("cwd".to_owned(), Value::String(cwd.to_owned()));
            }
            return Some(Value::Object(synthesized));
        }
        self.detail.clone()
    }

    /// Human-friendly title for cards and modals.
    pub fn header_title(&self) -> String {
        if self.is_plan() {
            return self
                .title
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Plan approval")
                .to_owned();
        }
        if self.name == "commandExecution"
            && self
                .title
                .as_deref()
                .is_none_or(|t| t.trim().is_empty() || t == self.name)
        {
            return "Run command".to_owned();
        }
        self.display_title()
    }

    pub fn display_title(&self) -> String {
        if let Some(title) = self.title.as_deref().filter(|s| !s.trim().is_empty()) {
            return title.to_owned();
        }
        let detail = self.detail_summary();
        if !detail.is_empty() {
            format!("{} `{}`", self.name, detail)
        } else if !self.name.is_empty() {
            self.name.clone()
        } else {
            self.id.clone()
        }
    }

    pub fn detail_summary(&self) -> String {
        let effective = self.effective_detail();
        let Some(detail) = effective.as_ref() else {
            return self.description.clone().unwrap_or_default();
        };
        let kind = val_str(detail, "type").unwrap_or_default();
        match kind.as_str() {
            "shell" => val_str(detail, "command").unwrap_or_default(),
            "read" | "edit" | "write" => val_str(detail, "filePath").unwrap_or_default(),
            "search" => {
                let query = val_str(detail, "query").unwrap_or_default();
                let path = val_str(detail, "path").unwrap_or_default();
                format!("{query} {path}").trim().to_owned()
            }
            "fetch" => val_str(detail, "url").unwrap_or_default(),
            "plan" | "plain_text" => val_str(detail, "text").unwrap_or_default(),
            _ => self.description.clone().unwrap_or_default(),
        }
    }

    /// Compact summary for the bottom permission approval bar, prioritizing the
    /// actual action target (shell command + cwd, file path, URL, query) over
    /// generic provider titles like "Run Bash command on host".
    pub fn bar_summary(&self) -> String {
        if self.is_plan() {
            return self.header_title();
        }
        let effective = self.effective_detail();
        if let Some(detail) = effective.as_ref() {
            let kind = val_str(detail, "type").unwrap_or_default();
            match kind.as_str() {
                "shell" => {
                    if let Some(cmd) = val_str(detail, "command").map(|s| collapse_ws(&s)).filter(|s| !s.is_empty()) {
                        let cwd = val_str(detail, "cwd")
                            .map(|s| collapse_ws(&s))
                            .filter(|s| !s.is_empty());
                        return match cwd {
                            Some(cwd) => format!("{cmd} (in {cwd})"),
                            None => cmd,
                        };
                    }
                }
                "read" | "edit" | "write" => {
                    if let Some(path) = val_str(detail, "filePath").map(|s| collapse_ws(&s)).filter(|s| !s.is_empty()) {
                        return format!("{kind}: {path}");
                    }
                }
                "search" => {
                    let query = val_str(detail, "query").map(|s| collapse_ws(&s)).unwrap_or_default();
                    let path = val_str(detail, "path").map(|s| collapse_ws(&s)).unwrap_or_default();
                    let combined = format!("{query} {path}").trim().to_owned();
                    if !combined.is_empty() {
                        return format!("search: {combined}");
                    }
                }
                "fetch" => {
                    if let Some(url) = val_str(detail, "url").map(|s| collapse_ws(&s)).filter(|s| !s.is_empty()) {
                        return format!("fetch: {url}");
                    }
                }
                "plain_text" => {
                    if let Some(text) = val_str(detail, "text").map(|s| collapse_ws(&s)).filter(|s| !s.is_empty()) {
                        return text;
                    }
                }
                _ => {}
            }
        }
        // Fallback to raw input fields when structured `detail` is absent or unknown.
        let input = self.input();
        if let Some(cmd) = val_str(input, "command")
            .map(|s| collapse_ws(&s))
            .filter(|s| !s.is_empty())
        {
            let cwd = val_str(input, "cwd")
                .map(|s| collapse_ws(&s))
                .filter(|s| !s.is_empty());
            return match cwd {
                Some(cwd) => format!("{cmd} (in {cwd})"),
                None => cmd,
            };
        }
        for key in ["filePath", "file_path", "path", "url", "query", "text"] {
            if let Some(val) = val_str(input, key)
                .map(|s| collapse_ws(&s))
                .filter(|s| !s.is_empty())
            {
                return val;
            }
        }
        if let Some(desc) = self
            .description
            .as_deref()
            .map(collapse_ws)
            .filter(|s| !s.is_empty())
        {
            return desc;
        }
        self.header_title()
    }

    pub fn action_agent_id<'a>(&'a self, fallback: &'a str) -> &'a str {
        self.owner_agent_id.as_deref().unwrap_or(fallback)
    }

    pub fn actions(&self) -> Vec<PermissionAction> {
        self.raw
            .get("actions")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(PermissionAction::from_value)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Pick the action for a yes/continue (`allow = true`) or no/deny
    /// (`allow = false`) decision. The review UI offers provider-specific
    /// actions (for example a plan's primary `Implement` versus `Dismiss`);
    /// keyboard shortcuts should resolve to the same action a click would.
    pub fn preferred_action(&self, allow: bool) -> Option<PermissionAction> {
        let behavior = if allow { "allow" } else { "deny" };
        let mut best: Option<(i32, PermissionAction)> = None;
        for action in self.actions() {
            if action.behavior != behavior {
                continue;
            }
            let score = if allow {
                let mut score = 0;
                if action.variant.as_deref() == Some("primary") {
                    score += 8;
                }
                if matches!(
                    action.intent.as_deref(),
                    Some("implement" | "implement_resume")
                ) {
                    score += 4;
                }
                score
            } else {
                let mut score = 0;
                if action.intent.as_deref() == Some("dismiss") {
                    score += 8;
                }
                if action.variant.as_deref() == Some("danger") {
                    score += 4;
                }
                score
            };
            if best.as_ref().is_none_or(|(best_score, _)| score > *best_score) {
                best = Some((score, action));
            }
        }
        best.map(|(_, action)| action)
    }

    /// Count actions beyond the single preferred allow and deny shortcuts.
    pub fn extra_action_count(&self) -> usize {
        let actions = self.actions();
        if actions.is_empty() {
            return 0;
        }
        let allow_id = self.preferred_action(true).map(|a| a.id);
        let deny_id = self.preferred_action(false).map(|a| a.id);
        actions
            .iter()
            .filter(|action| {
                Some(&action.id) != allow_id.as_ref() && Some(&action.id) != deny_id.as_ref()
            })
            .count()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SelectOption {
    pub id: String,
    pub label: String,
}

impl SelectOption {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = val_str(value, "id")?;
        let label = val_str(value, "label")
            .or_else(|| val_str(value, "name"))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| id.clone());
        Some(Self { id, label })
    }

    pub fn display(&self) -> String {
        if self.label.trim().is_empty() || self.label == self.id {
            self.id.clone()
        } else {
            format!("{} ({})", self.label, self.id)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextWindowLevel {
    Normal,
    High,
    Critical,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentUsage {
    pub input_tokens: Option<u64>,
    pub cached_input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub total_cost_usd: Option<f64>,
    pub context_window_max_tokens: Option<u64>,
    pub context_window_used_tokens: Option<u64>,
}

impl AgentUsage {
    pub fn from_value(value: &Value) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        let usage = Self {
            input_tokens: val_non_neg_u64(value, "inputTokens"),
            cached_input_tokens: val_non_neg_u64(value, "cachedInputTokens"),
            output_tokens: val_non_neg_u64(value, "outputTokens"),
            total_cost_usd: val_non_neg_f64(value, "totalCostUsd"),
            context_window_max_tokens: val_non_neg_u64(value, "contextWindowMaxTokens"),
            context_window_used_tokens: val_non_neg_u64(value, "contextWindowUsedTokens"),
        };
        if usage.input_tokens.is_none()
            && usage.cached_input_tokens.is_none()
            && usage.output_tokens.is_none()
            && usage.total_cost_usd.is_none()
            && usage.context_window_max_tokens.is_none()
            && usage.context_window_used_tokens.is_none()
        {
            return None;
        }
        Some(usage)
    }

    pub fn context_window_percentage(&self) -> Option<f64> {
        let max = self.context_window_max_tokens.filter(|&v| v > 0)?;
        let used = self.context_window_used_tokens?;
        Some((used as f64 / max as f64) * 100.0)
    }

    pub fn context_window_level(&self) -> Option<ContextWindowLevel> {
        let pct = self.context_window_percentage()?;
        Some(if pct > 90.0 {
            ContextWindowLevel::Critical
        } else if pct >= 70.0 {
            ContextWindowLevel::High
        } else {
            ContextWindowLevel::Normal
        })
    }

    pub fn positive_cost_usd(&self) -> Option<f64> {
        self.total_cost_usd.filter(|v| v.is_finite() && *v > 0.0)
    }

    pub fn has_any_detail(&self) -> bool {
        self.context_window_percentage().is_some()
            || self.positive_cost_usd().is_some()
            || self.input_tokens.is_some()
            || self.cached_input_tokens.is_some()
            || self.output_tokens.is_some()
    }
}

fn val_non_neg_u64(value: &Value, key: &str) -> Option<u64> {
    let field = value.get(key)?;
    if let Some(n) = field.as_u64() {
        return Some(n);
    }
    let f = field.as_f64()?;
    if f.is_finite() && f >= 0.0 {
        Some(f.round() as u64)
    } else {
        None
    }
}

fn val_non_neg_f64(value: &Value, key: &str) -> Option<f64> {
    let f = value.get(key)?.as_f64()?;
    if f.is_finite() && f >= 0.0 {
        Some(f)
    } else {
        None
    }
}

/// Generation speed sample from `agent.statistics.get.response`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GenerationSample {
    pub tokens: u64,
    pub elapsed_ms: u64,
    pub content_only: bool,
    pub requests: u64,
}

impl GenerationSample {
    pub fn from_value(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        if obj.is_empty() {
            return None;
        }
        Some(Self {
            tokens: val_non_neg_u64(value, "tokens")?,
            elapsed_ms: val_non_neg_u64(value, "elapsedMs")?,
            content_only: val_bool(value, "contentOnly"),
            requests: val_non_neg_u64(value, "requests").unwrap_or(0),
        })
    }
}

/// Parsed `agent.statistics.get.response` payload (aligned with `ait` #1171).
/// Missing / `null` counters stay `None` instead of collapsing to `0`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentStatistics {
    pub turn_id: Option<String>,
    pub running: bool,
    pub calls: u64,
    pub partial: bool,
    pub requests: Option<u64>,
    pub input_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    pub cache_write_1h_tokens: Option<u64>,
    pub child_tokens: Option<u64>,
    pub child_partial: bool,
    pub output_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
    pub reported_cost_usd: Option<f64>,
    pub turn_requests: Option<u64>,
    pub turn_output_tokens: Option<u64>,
    pub duration_ms: Option<u64>,
    pub first_text_ms: Option<u64>,
    pub first_token_ms: Option<u64>,
    pub request_duration_ms: Option<u64>,
    pub generation: Option<GenerationSample>,
}

impl AgentStatistics {
    pub fn from_value(value: &Value) -> Self {
        let turn_id = val_str(value, "turnId")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        Self {
            turn_id,
            running: val_bool(value, "running"),
            calls: val_non_neg_u64(value, "calls").unwrap_or(0),
            partial: val_bool(value, "partial"),
            requests: val_non_neg_u64(value, "requests"),
            input_tokens: val_non_neg_u64(value, "inputTokens"),
            cache_read_tokens: val_non_neg_u64(value, "cacheReadTokens"),
            cache_write_tokens: val_non_neg_u64(value, "cacheWriteTokens"),
            cache_write_1h_tokens: val_non_neg_u64(value, "cacheWrite1hTokens"),
            child_tokens: val_non_neg_u64(value, "childTokens"),
            child_partial: val_bool(value, "childPartial"),
            output_tokens: val_non_neg_u64(value, "outputTokens"),
            reasoning_tokens: val_non_neg_u64(value, "reasoningTokens"),
            reported_cost_usd: val_non_neg_f64(value, "reportedCostUsd"),
            turn_requests: val_non_neg_u64(value, "turnRequests"),
            turn_output_tokens: val_non_neg_u64(value, "turnOutputTokens"),
            duration_ms: val_non_neg_u64(value, "durationMs"),
            first_text_ms: val_non_neg_u64(value, "firstTextMs"),
            first_token_ms: val_non_neg_u64(value, "firstTokenMs"),
            request_duration_ms: val_non_neg_u64(value, "requestDurationMs"),
            generation: value.get("generation").and_then(GenerationSample::from_value),
        }
    }

    pub fn total_prompt_tokens(&self) -> Option<u64> {
        let input = self.input_tokens?;
        let read = self.cache_read_tokens?;
        let write = self.cache_write_tokens?;
        input.checked_add(read)?.checked_add(write)
    }

    pub fn cache_hit_rate(&self) -> Option<f64> {
        if self.partial {
            return None;
        }
        let total = self.total_prompt_tokens()?;
        if total == 0 {
            return None;
        }
        let read = self.cache_read_tokens?;
        Some(read as f64 / total as f64)
    }

    pub fn generation_tok_per_sec(&self) -> Option<f64> {
        let sample = self.generation.as_ref()?;
        if sample.elapsed_ms == 0 {
            return None;
        }
        Some((sample.tokens as f64 * 1000.0) / sample.elapsed_ms as f64)
    }

    pub fn request_tok_per_sec(&self) -> Option<f64> {
        let duration_ms = self.request_duration_ms.filter(|&ms| ms > 0)?;
        let output = self.turn_output_tokens?;
        if !self.turn_requests.is_some_and(|r| r > 0) {
            return None;
        }
        Some((output as f64 * 1000.0) / duration_ms as f64)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentQueuedInput {
    pub message_id: String,
    pub text: String,
    pub image_count: usize,
    pub attachment_count: usize,
    pub created_at: Option<String>,
}

impl AgentQueuedInput {
    pub fn from_value(value: &Value) -> Option<Self> {
        let message_id = val_str(value, "messageId")?;
        let created_at = val_str(value, "createdAt").filter(|text| !text.trim().is_empty());
        Some(Self {
            message_id,
            text: val_str(value, "text").unwrap_or_default(),
            image_count: val_u64(value, "imageCount").unwrap_or(0) as usize,
            attachment_count: val_u64(value, "attachmentCount").unwrap_or(0) as usize,
            created_at,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentInputQueue {
    pub next_turn: Vec<AgentQueuedInput>,
    pub next_step: Vec<AgentQueuedInput>,
}

impl AgentInputQueue {
    pub fn from_value(value: &Value) -> Self {
        let parse = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(AgentQueuedInput::from_value)
                        .collect()
                })
                .unwrap_or_default()
        };
        Self {
            next_turn: parse("nextTurn"),
            next_step: parse("nextStep"),
        }
    }

    pub fn contains_message(&self, message_id: &str) -> bool {
        self.next_turn
            .iter()
            .chain(self.next_step.iter())
            .any(|item| item.message_id == message_id)
    }
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct AgentSnapshot {
    pub id: String,
    pub provider: String,
    pub cwd: String,
    pub workspace_id: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub mode: Option<String>,
    pub mode_id: Option<String>,
    pub available_modes: Vec<SelectOption>,
    pub status: String,
    pub title: Option<String>,
    pub pending_permissions: Vec<PendingPermission>,
    pub requires_attention: bool,
    pub attention_reason: Option<String>,
    pub updated_at: Option<String>,
    pub last_error: Option<String>,
    pub active_turn: Option<Value>,
    /// Host this agent belongs to; empty until tagged on receipt.
    pub host_id: String,
    /// Parent agent id for subagents (top-level `parentAgentId`, with label fallbacks).
    pub parent_agent_id: Option<String>,
    /// Bot root workspace id from daemon-reserved `labels["ait.bot.scope"]`, if any.
    pub bot_scope: Option<String>,
    /// Whether this agent carries any daemon-reserved `ait.bot.*` label
    /// (`ait.bot.scope`, `ait.bot.ticket`, `ait.bot.conversation`, etc.).
    pub bot_dispatched: bool,
    /// Archived timestamp; history still lists archived Agents with this set.
    pub archived_at: Option<String>,
    /// Host-owned input queue projection (`agent.get.request` / `queue_updated`).
    /// `None` when an older daemon does not report queue snapshots.
    pub input_queue: Option<AgentInputQueue>,
    /// Last reported token usage / context window / session cost from daemon.
    pub last_usage: Option<AgentUsage>,
    /// Follow-up prompt predicted by the provider (`runtimeInfo.extra.promptSuggestion`).
    pub prompt_suggestion: Option<String>,
    /// Durable subscription-quota interruption fact (`runtimeInfo.extra.quotaFailure`).
    /// Older daemons omit this; malformed facts are ignored so the resume bar
    /// stays hidden instead of offering an invalid continuation.
    pub quota_failure: Option<crate::quota::QuotaFailure>,
    /// Rewind capability flags from `capabilities.supportsRewind*`.
    pub rewind: crate::rewind::RewindCapabilities,
    /// Realtime Side Questions (`/btw`) state pushed via `providerUi.sideQuestions`.
    pub side_questions: Option<crate::side_questions::SideQuestionsState>,
}

impl AgentSnapshot {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = val_str(value, "id")?;
        let pending_permissions = value
            .get("pendingPermissions")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(PendingPermission::from_value)
                    .collect()
            })
            .unwrap_or_default();
        // Configured next-turn selection wins over the last native runtime value:
        // after a switch the daemon reports the new `thinkingOptionId` before the
        // provider refreshes `effectiveThinkingOptionId` (for example Antigravity
        // ACP `thought_level` only updates on the next turn/reconnect). Fall back
        // to the effective value for older daemons and provider-default configs.
        let thinking = val_str(value, "thinkingOptionId")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                val_str(value, "effectiveThinkingOptionId").filter(|s| !s.trim().is_empty())
            })
            .or_else(|| {
                value
                    .get("runtimeInfo")
                    .and_then(|info| val_str(info, "thinkingOptionId"))
                    .filter(|s| !s.trim().is_empty())
            });
        let available_modes: Vec<SelectOption> = value
            .get("availableModes")
            .and_then(Value::as_array)
            .map(|modes| modes.iter().filter_map(SelectOption::from_value).collect())
            .unwrap_or_default();
        let mode_id = val_str(value, "currentModeId").filter(|s| !s.trim().is_empty());
        let mode = mode_id.as_ref().map(|id| {
            available_modes
                .iter()
                .find(|m| &m.id == id)
                .map(|m| m.label.clone())
                .unwrap_or_else(|| id.clone())
        });
        let labels = value.get("labels").and_then(Value::as_object);
        let parent_agent_id = val_str(value, "parentAgentId")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                let labels = labels?;
                ["ait.agent.parent-id", "paseo.parent-agent-id"]
                    .into_iter()
                    .find_map(|key| {
                        labels
                            .get(key)
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .map(str::to_owned)
                    })
            });
        let bot_scope = labels
            .and_then(|map| map.get("ait.bot.scope"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let bot_dispatched = labels.is_some_and(|map| {
            map.iter().any(|(key, val)| {
                key.starts_with("ait.bot.")
                    && val.as_str().is_some_and(|s| !s.trim().is_empty())
            })
        });
        let prompt_suggestion = value
            .get("runtimeInfo")
            .and_then(|ri| ri.get("extra"))
            .and_then(|extra| extra.get("promptSuggestion"))
            .and_then(crate::autocomplete::read_prompt_suggestion);
        let quota_failure = value
            .get("runtimeInfo")
            .and_then(|ri| ri.get("extra"))
            .and_then(|extra| extra.get("quotaFailure"))
            .filter(|failure| failure.is_object())
            .and_then(crate::quota::QuotaFailure::from_value);
        let side_questions = value
            .pointer("/providerUi/sideQuestions")
            .and_then(crate::side_questions::SideQuestionsState::from_value);
        Some(Self {
            id,
            provider: val_str(value, "provider").unwrap_or_default(),
            cwd: val_str(value, "cwd").unwrap_or_default(),
            workspace_id: val_str(value, "workspaceId"),
            model: val_str(value, "model").filter(|s| !s.trim().is_empty()),
            thinking,
            mode,
            mode_id,
            available_modes,
            status: val_str(value, "status").unwrap_or_else(|| "idle".to_owned()),
            title: val_str(value, "title"),
            pending_permissions,
            requires_attention: val_bool(value, "requiresAttention"),
            attention_reason: val_str(value, "attentionReason"),
            updated_at: val_str(value, "updatedAt"),
            last_error: val_str(value, "lastError"),
            active_turn: value.get("activeTurn").cloned().filter(|v| !v.is_null()),
            host_id: String::new(),
            parent_agent_id,
            bot_scope,
            bot_dispatched,
            archived_at: val_str(value, "archivedAt").filter(|value| !value.trim().is_empty()),
            input_queue: value
                .get("inputQueue")
                .filter(|queue| queue.is_object())
                .map(AgentInputQueue::from_value),
            last_usage: value.get("lastUsage").and_then(AgentUsage::from_value),
            prompt_suggestion,
            quota_failure,
            rewind: crate::rewind::RewindCapabilities::from_agent_value(value),
            side_questions,
        })
    }

    pub fn is_bot_dispatched(&self) -> bool {
        self.bot_dispatched || self.bot_scope.is_some()
    }

    /// Whether the daemon reports a live provider process owning this
    /// snapshot. `closed` and `error` snapshots have no live session;
    /// `idle`, `running` and `initializing` each own one provider process.
    pub fn has_live_process(&self) -> bool {
        matches!(self.status.as_str(), "initializing" | "idle" | "running")
    }

    /// Whether the live provider process is working on an active turn.
    /// Daemon snapshots use `running` (or an active `activeTurn`) while a
    /// turn is in progress.
    pub fn is_working(&self) -> bool {
        self.has_live_process() && (self.status == "running" || self.active_turn.is_some())
    }

    pub fn is_archived(&self) -> bool {
        self.archived_at
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
    }

    pub fn display_title(&self) -> String {
        self.title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let suffix: String = self.id.chars().take(8).collect();
                format!("agent-{suffix}")
            })
    }

    pub fn has_pending_permission(&self) -> bool {
        !self.pending_permissions.is_empty()
            || (self.requires_attention && self.attention_reason.as_deref() == Some("permission"))
    }

    pub fn pending_count(&self) -> usize {
        let from_list = self.pending_permissions.len();
        if from_list == 0 && self.has_pending_permission() {
            1
        } else {
            from_list
        }
    }
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct AgentListResult {
    pub entries: Vec<AgentSnapshot>,
    pub subscription_id: Option<String>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

impl AgentListResult {
    pub fn from_value(value: &Value) -> Self {
        let entries = value
            .get("entries")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|entry| {
                        entry
                            .get("agent")
                            .and_then(AgentSnapshot::from_value)
                            .or_else(|| AgentSnapshot::from_value(entry))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            entries,
            subscription_id: val_str(value, "subscriptionId"),
            next_cursor: value
                .get("pageInfo")
                .and_then(|page| val_str(page, "nextCursor")),
            has_more: value
                .get("pageInfo")
                .map(|page| val_bool(page, "hasMore"))
                .unwrap_or(false),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TimelineEntry {
    pub provider: String,
    pub item: Value,
    pub timestamp: String,
    pub turn_id: Option<String>,
    pub seq_start: u64,
    pub seq_end: u64,
}

impl TimelineEntry {
    pub fn from_value(value: &Value) -> Option<Self> {
        let item = value.get("item")?.clone();
        let seq_start = val_u64(value, "seqStart")
            .or_else(|| val_u64(value, "seq"))
            .unwrap_or(0);
        let seq_end = val_u64(value, "seqEnd").unwrap_or(seq_start);
        Some(Self {
            provider: val_str(value, "provider").unwrap_or_default(),
            item,
            timestamp: val_str(value, "timestamp").unwrap_or_default(),
            turn_id: val_str(value, "turnId"),
            seq_start,
            seq_end,
        })
    }

    pub fn from_item(
        provider: String,
        item: Value,
        timestamp: String,
        turn_id: Option<String>,
        seq: u64,
    ) -> Self {
        Self {
            provider,
            item,
            timestamp,
            turn_id,
            seq_start: seq,
            seq_end: seq,
        }
    }

    pub fn item_type(&self) -> &str {
        self.item
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
    }

    pub fn entry_key(&self) -> String {
        if let Some(call_id) = self.item.get("callId").and_then(Value::as_str) {
            return format!("tool:{call_id}");
        }
        format!("seq:{}", self.seq_start)
    }

    pub fn call_id(&self) -> Option<&str> {
        self.item.get("callId").and_then(Value::as_str)
    }

    pub fn message_id(&self) -> Option<&str> {
        self.item
            .get("messageId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    /// Quota interruption identity carried by a terminal error entry.
    pub fn quota_failure_id(&self) -> Option<&str> {
        if self.item_type() != "error" {
            return None;
        }
        crate::quota::item_quota_failure_id(&self.item)
    }
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct TimelinePage {
    pub agent_id: String,
    pub agent: Option<AgentSnapshot>,
    pub epoch: String,
    pub reset: bool,
    pub stale_cursor: bool,
    pub gap: bool,
    pub has_older: bool,
    pub has_newer: bool,
    pub history_needs_refresh: Option<bool>,
    pub entries: Vec<TimelineEntry>,
}

impl TimelinePage {
    pub fn from_value(value: &Value) -> Self {
        let entries = value
            .get("entries")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(TimelineEntry::from_value).collect())
            .unwrap_or_default();
        Self {
            agent_id: val_str(value, "agentId").unwrap_or_default(),
            agent: value
                .get("agent")
                .filter(|agent| agent.is_object())
                .and_then(AgentSnapshot::from_value),
            epoch: val_str(value, "epoch").unwrap_or_default(),
            reset: val_bool(value, "reset"),
            stale_cursor: val_bool(value, "staleCursor"),
            gap: val_bool(value, "gap"),
            has_older: val_bool(value, "hasOlder"),
            has_newer: val_bool(value, "hasNewer"),
            history_needs_refresh: value.get("historyNeedsRefresh").and_then(Value::as_bool),
            entries,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderInfo {
    pub provider: String,
    pub available: bool,
    pub error: Option<String>,
}

impl ProviderInfo {
    pub fn from_value(value: &Value) -> Option<Self> {
        let provider = val_str(value, "provider")?;
        Some(Self {
            provider,
            available: val_bool(value, "available"),
            error: val_str(value, "error"),
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProvidersResult {
    pub providers: Vec<ProviderInfo>,
}

impl ProvidersResult {
    pub fn from_value(value: &Value) -> Self {
        let providers = value
            .get("providers")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(ProviderInfo::from_value).collect())
            .unwrap_or_default();
        Self { providers }
    }
}

/// One model entry inside a provider snapshot (`provider.snapshot.get` /
/// `provider.snapshot.update` response entries).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderSnapshotModel {
    pub id: String,
    pub label: String,
    pub is_default: bool,
    pub is_selectable: bool,
}

impl ProviderSnapshotModel {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = val_str(value, "id")?;
        let label = val_str(value, "label").unwrap_or_else(|| id.clone());
        Some(Self {
            id,
            label,
            is_default: val_bool(value, "isDefault"),
            is_selectable: value
                .get("isSelectable")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        })
    }

    pub fn display(&self) -> String {
        if self.label.trim().is_empty() || self.label == self.id {
            self.id.clone()
        } else {
            self.label.clone()
        }
    }
}

/// One per-provider entry returned by `provider.snapshot.get.request` or
/// pushed via `provider.snapshot.update`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderSnapshotEntry {
    pub provider: String,
    pub status: String,
    pub enabled: bool,
    pub label: Option<String>,
    pub description: Option<String>,
    pub source: Option<String>,
    pub error: Option<String>,
    pub models: Vec<ProviderSnapshotModel>,
    pub supports_prompt_suggestions: Option<bool>,
}

impl ProviderSnapshotEntry {
    pub fn from_value(value: &Value) -> Option<Self> {
        let provider = val_str(value, "provider")?;
        let models = value
            .get("models")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(ProviderSnapshotModel::from_value)
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            provider,
            status: val_str(value, "status").unwrap_or_else(|| "unavailable".to_owned()),
            enabled: value
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            label: val_str(value, "label").filter(|text| !text.trim().is_empty()),
            description: val_str(value, "description")
                .filter(|text| !text.trim().is_empty()),
            source: val_str(value, "source"),
            error: val_str(value, "error").filter(|text| !text.trim().is_empty()),
            models,
            supports_prompt_suggestions: value
                .get("supportsPromptSuggestions")
                .and_then(Value::as_bool),
        })
    }

    pub fn display_name(&self) -> &str {
        self.label
            .as_deref()
            .filter(|text| !text.trim().is_empty())
            .unwrap_or(&self.provider)
    }

    pub fn selectable_models(&self) -> Vec<&ProviderSnapshotModel> {
        self.models
            .iter()
            .filter(|model| model.is_selectable)
            .collect()
    }

    pub fn default_model(&self) -> Option<&ProviderSnapshotModel> {
        let selectable = self.selectable_models();
        selectable
            .iter()
            .copied()
            .find(|model| model.is_default)
            .or_else(|| self.models.iter().find(|model| model.is_default))
            .or_else(|| selectable.first().copied())
    }
}

/// Parsed `provider.snapshot.get.response` / `provider.snapshot.update`
/// payload. Accepts either the payload object itself or a response wrapper
/// containing `payload`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderSnapshotResult {
    pub entries: Vec<ProviderSnapshotEntry>,
    pub revision: Option<u64>,
    pub generation: Option<String>,
    pub not_modified: bool,
}

fn provider_payload(value: &Value) -> &Value {
    value
        .get("payload")
        .filter(|payload| payload.is_object())
        .unwrap_or(value)
}

impl ProviderSnapshotResult {
    pub fn from_value(value: &Value) -> Option<Self> {
        let payload = provider_payload(value);
        if !payload.is_object() {
            return None;
        }
        let entries_value = payload.get("entries");
        let entries = entries_value
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(ProviderSnapshotEntry::from_value)
                    .collect()
            })
            .unwrap_or_default();
        let not_modified = val_bool(payload, "notModified");
        if entries_value.is_none() && !not_modified {
            return None;
        }
        Some(Self {
            entries,
            revision: payload.get("revision").and_then(Value::as_u64),
            generation: val_str(payload, "generation"),
            not_modified,
        })
    }
}

/// Parsed `provider.diagnostic.response` payload.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderDiagnosticResult {
    pub provider: Option<String>,
    pub diagnostic: String,
}

impl ProviderDiagnosticResult {
    pub fn from_value(value: &Value) -> Option<Self> {
        if let Some(text) = value.as_str() {
            return (!text.trim().is_empty()).then(|| Self {
                provider: None,
                diagnostic: text.to_owned(),
            });
        }
        let payload = provider_payload(value);
        let diagnostic = payload
            .get("diagnostic")
            .and_then(Value::as_str)
            .or_else(|| value.get("diagnostic").and_then(Value::as_str))?
            .to_owned();
        Some(Self {
            provider: val_str(payload, "provider")
                .or_else(|| val_str(value, "provider")),
            diagnostic,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    pub thinking_options: Vec<SelectOption>,
    pub default_thinking_option_id: Option<String>,
}

impl ModelInfo {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = val_str(value, "id")?;
        let label = val_str(value, "label").unwrap_or_else(|| id.clone());
        let thinking_options = value
            .get("thinkingOptions")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(SelectOption::from_value).collect())
            .unwrap_or_default();
        let default_thinking_option_id = value
            .get("defaultThinkingOptionId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        Some(Self {
            id,
            label,
            thinking_options,
            default_thinking_option_id,
        })
    }

    pub fn display(&self) -> String {
        if self.label.trim().is_empty() || self.label == self.id {
            self.id.clone()
        } else {
            format!("{} ({})", self.label, self.id)
        }
    }
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct ModelsResult {
    pub provider: String,
    pub models: Vec<ModelInfo>,
    pub error: Option<String>,
}

impl ModelsResult {
    pub fn from_value(value: &Value) -> Self {
        let models = value
            .get("models")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(ModelInfo::from_value).collect())
            .unwrap_or_default();
        Self {
            provider: val_str(value, "provider").unwrap_or_default(),
            models,
            error: val_str(value, "error"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderModeInfo {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
}

impl ProviderModeInfo {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = val_str(value, "id")?;
        let label = val_str(value, "label").unwrap_or_else(|| id.clone());
        let description = val_str(value, "description").filter(|s| !s.trim().is_empty());
        Some(Self {
            id,
            label,
            description,
        })
    }

    pub fn display(&self) -> String {
        if self.label.trim().is_empty() || self.label == self.id {
            self.id.clone()
        } else {
            format!("{} ({})", self.label, self.id)
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ModesResult {
    pub provider: String,
    pub modes: Vec<ProviderModeInfo>,
    pub error: Option<String>,
}

impl ModesResult {
    pub fn from_value(value: &Value) -> Self {
        let modes = value
            .get("modes")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(ProviderModeInfo::from_value)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            provider: val_str(value, "provider").unwrap_or_default(),
            modes,
            error: val_str(value, "error"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderFeatureKind {
    Toggle {
        default: bool,
    },
    Select {
        default: Option<String>,
        options: Vec<SelectOption>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderFeatureInfo {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub kind: ProviderFeatureKind,
}

impl ProviderFeatureInfo {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = val_str(value, "id")?;
        let label = val_str(value, "label")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| id.clone());
        let description = val_str(value, "description").filter(|s| !s.trim().is_empty());
        let kind = match val_str(value, "type").as_deref() {
            Some("toggle") => ProviderFeatureKind::Toggle {
                default: value.get("value").and_then(Value::as_bool).unwrap_or(false),
            },
            Some("select") => {
                let options: Vec<SelectOption> = value
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(SelectOption::from_value).collect())
                    .unwrap_or_default();
                let default = value
                    .get("value")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .filter(|id| options.iter().any(|opt| opt.id == *id))
                    .or_else(|| options.first().map(|opt| opt.id.clone()));
                ProviderFeatureKind::Select { default, options }
            }
            _ => return None,
        };
        Some(Self {
            id,
            label,
            description,
            kind,
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct FeaturesResult {
    pub provider: String,
    pub features: Vec<ProviderFeatureInfo>,
    pub error: Option<String>,
}

impl FeaturesResult {
    pub fn from_value(value: &Value) -> Self {
        let features = value
            .get("features")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(ProviderFeatureInfo::from_value)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            provider: val_str(value, "provider").unwrap_or_default(),
            features,
            error: val_str(value, "error"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    TimelineItem {
        agent_id: String,
        epoch: Option<String>,
        seq: u64,
        provider: String,
        timestamp: String,
        turn_id: Option<String>,
        item: Value,
    },
    Replacement {
        agent_id: String,
        epoch: Option<String>,
    },
    PermissionRequested {
        agent_id: String,
        request: PendingPermission,
    },
    PermissionResolved {
        agent_id: String,
        request_id: String,
    },
    TurnStatus {
        agent_id: String,
        status: String,
        error: Option<String>,
    },
    QueueUpdated {
        agent_id: String,
        queue: AgentInputQueue,
    },
}

/// Parse daemon push events. Real daemon emits timeline updates via `agent_stream`
/// (`event.type == "timeline"`) and generation resets via `agent.timeline.replacement`.
pub fn parse_live_event(method: &str, params: &Value) -> Option<LiveEvent> {
    match method {
        "agent_stream" | "agent.stream" => {
            let agent_id = val_str(params, "agentId")?;
            let event = params.get("event")?;
            let kind = val_str(event, "type")?;
            match kind.as_str() {
                "timeline" => {
                    let seq = val_u64(params, "seq")?;
                    Some(LiveEvent::TimelineItem {
                        agent_id,
                        epoch: val_str(params, "epoch"),
                        seq,
                        provider: val_str(event, "provider").unwrap_or_default(),
                        timestamp: val_str(params, "timestamp").unwrap_or_default(),
                        turn_id: val_str(event, "turnId"),
                        item: event.get("item").cloned()?,
                    })
                }
                "permission_requested" => {
                    let request = event
                        .get("request")
                        .and_then(PendingPermission::from_value)?;
                    Some(LiveEvent::PermissionRequested { agent_id, request })
                }
                "permission_resolved" => {
                    let request_id = val_str(event, "requestId").unwrap_or_default();
                    Some(LiveEvent::PermissionResolved {
                        agent_id,
                        request_id,
                    })
                }
                "turn_started" => Some(LiveEvent::TurnStatus {
                    agent_id,
                    status: "running".to_owned(),
                    error: None,
                }),
                "turn_completed" => Some(LiveEvent::TurnStatus {
                    agent_id,
                    status: "idle".to_owned(),
                    error: None,
                }),
                "turn_canceled" => Some(LiveEvent::TurnStatus {
                    agent_id,
                    status: "idle".to_owned(),
                    error: None,
                }),
                "turn_failed" => Some(LiveEvent::TurnStatus {
                    agent_id,
                    status: "error".to_owned(),
                    error: val_str(event, "error"),
                }),
                "queue_updated" => {
                    let queue = event.get("queue").map(AgentInputQueue::from_value)?;
                    Some(LiveEvent::QueueUpdated { agent_id, queue })
                }
                _ => None,
            }
        }
        "agent.timeline.replacement" => {
            let agent_id = val_str(params, "agentId")?;
            Some(LiveEvent::Replacement {
                agent_id,
                epoch: val_str(params, "epoch"),
            })
        }
        "agent.timeline.append" => {
            let agent_id = val_str(params, "agentId")?;
            let entry = params.get("entry").unwrap_or(params);
            let item = entry.get("item")?.clone();
            let seq = val_u64(entry, "seq")
                .or_else(|| val_u64(entry, "seqStart"))
                .or_else(|| val_u64(params, "seq"))?;
            Some(LiveEvent::TimelineItem {
                agent_id,
                epoch: val_str(entry, "epoch").or_else(|| val_str(params, "epoch")),
                seq,
                provider: val_str(entry, "provider").unwrap_or_default(),
                timestamp: val_str(entry, "timestamp").unwrap_or_default(),
                turn_id: val_str(entry, "turnId"),
                item,
            })
        }
        _ => None,
    }
}

pub fn hello_json(client_id: &str) -> Value {
    serde_json::to_value(ClientMessage::hello(client_id)).unwrap_or_else(|_| json!({}))
}

/// Capability list for daemons that predate the single-connection transport
/// (their hello budget is 64 capabilities and they reject required
/// `connection.single.v1`). Keep the modern client compatible by retrying with
/// this bounded, optional hello when the first handshake is rejected.
pub const LEGACY_CAPABILITY_LIMIT: usize = 64;

pub fn legacy_hello_json(client_id: &str) -> Value {
    let hello = ClientMessage::Hello {
        protocol: VersionOffer {
            major: 1,
            min_minor: 0,
            max_minor: 0,
        },
        client_id: client_id.to_owned(),
        capabilities: CAPABILITIES
            .iter()
            .take(LEGACY_CAPABILITY_LIMIT)
            .map(|s| (*s).to_owned())
            .collect(),
        required_capabilities: Vec::new(),
    };
    serde_json::to_value(hello).unwrap_or_else(|_| json!({}))
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_serializes_exact_capability_names() {
        let msg = ClientMessage::hello("ait-tui");
        let value = serde_json::to_value(&msg).unwrap();
        assert_eq!(value["type"], "hello");
        assert_eq!(value["protocol"]["major"], 1);
        assert_eq!(value["protocol"]["min_minor"], 0);
        assert_eq!(value["client_id"], "ait-tui");
        let caps = value["capabilities"].as_array().unwrap();
        assert_eq!(caps.len(), CAPABILITIES.len());
        assert!(caps.iter().any(|c| c == "workspace.create.request"));
        assert!(caps.iter().any(|c| c == "workspace.archive.request"));
        assert!(caps.iter().any(|c| c == "workspace.title.set.request"));
        assert!(caps.iter().any(|c| c == "agent.permission.resolve.request"));
        assert!(caps.iter().any(|c| c == "file.upload.request"));
        assert!(caps.iter().any(|c| c == "schedule.list.request"));
        assert!(caps.iter().any(|c| c == "schedule.create.request"));
        assert!(caps.iter().any(|c| c == "agent.subagents.list.request"));
        assert!(caps.iter().any(|c| c == "daemon.config.get.request"));
        assert!(caps.iter().any(|c| c == "daemon.config.set.request"));
        assert!(caps.iter().any(|c| c == "daemon.config.reload.request"));
        assert!(caps.iter().any(|c| c == "daemon.get_status.request"));
        assert!(caps.iter().any(|c| c == "diagnostics.request"));
        assert!(caps.iter().any(|c| c == "server.restart.request"));
        assert!(caps.iter().any(|c| c == "session.events.set_subscription.request"));
        assert!(caps.iter().any(|c| c == "provider.snapshot.get.request"));
        assert!(caps.iter().any(|c| c == "provider.snapshot.refresh.request"));
        assert!(caps.iter().any(|c| c == "provider.diagnostic.request"));
        assert!(caps.len() <= 512);
        assert_eq!(
            value["required_capabilities"],
            json!([SINGLE_CONNECTION_CAPABILITY])
        );
        let roundtrip: ClientMessage = serde_json::from_value(value).unwrap();
        assert_eq!(roundtrip, msg);
    }

    #[test]
    fn legacy_hello_respects_old_daemon_capability_budget() {
        let value = legacy_hello_json("ait-tui");
        let caps = value["capabilities"].as_array().unwrap();
        assert!(caps.len() <= LEGACY_CAPABILITY_LIMIT);
        assert_eq!(value["required_capabilities"], json!([]));
        assert_eq!(value["protocol"]["major"], 1);
    }

    #[test]
    fn request_roundtrip_and_server_envelopes() {
        let req = ClientMessage::request("req-1", "agent.list.request", json!({"scope":"active"}));
        let value = serde_json::to_value(&req).unwrap();
        assert_eq!(value["type"], "request");
        assert_eq!(value["request_id"], "req-1");
        assert_eq!(value["method"], "agent.list.request");
        let back: ClientMessage = serde_json::from_value(value).unwrap();
        assert_eq!(back, req);

        let response = ServerMessage::from_value(json!({
            "type": "response", "request_id": "req-1", "result": {"entries": []}
        }));
        match response {
            ServerMessage::Response { request_id, result } => {
                assert_eq!(request_id, "req-1");
                assert_eq!(result["entries"], json!([]));
            }
            other => panic!("unexpected {other:?}"),
        }

        let error = ServerMessage::from_value(json!({
            "type": "error", "request_id": "req-2",
            "code": "unsupported_capability", "message": "Capability was not negotiated",
            "retryable": false
        }));
        match error {
            ServerMessage::Error {
                request_id, code, ..
            } => {
                assert_eq!(request_id.as_deref(), Some("req-2"));
                assert_eq!(code, "unsupported_capability");
            }
            other => panic!("unexpected {other:?}"),
        }

        let event = ServerMessage::from_value(json!({
            "type": "event", "method": "agent_stream",
            "params": {"agentId": "a1", "event": {"type": "turn_started"}}
        }));
        match event {
            ServerMessage::Event { method, params } => {
                assert_eq!(method, "agent_stream");
                assert_eq!(params["agentId"], "a1");
            }
            other => panic!("unexpected {other:?}"),
        }

        assert!(matches!(
            ServerMessage::from_value(json!({"type":"future_variant","x":1})),
            ServerMessage::Unknown(_)
        ));
    }

    #[test]
    fn dto_parsing_is_lenient_with_unknown_fields() {
        let workspace: Workspace = Workspace::from_value(&json!({
            "id": "wks_1", "projectId": "prj_1", "name": "ait", "title": "Ait",
            "projectDisplayName": "ait project", "workspaceDirectory": "/tmp/ait",
            "status": "done", "labels": ["pending"], "futureField": {"x": 1}
        }))
        .unwrap();
        assert_eq!(workspace.id, "wks_1");
        assert_eq!(workspace.display_name(), "Ait");
        assert_eq!(workspace.labels, vec!["pending"]);

        let agent = AgentSnapshot::from_value(&json!({
            "id": "agent-1", "provider": "codex", "cwd": "/tmp/ait",
            "workspaceId": "wks_1", "model": "gpt-5", "status": "running",
            "title": "fix-login-bug", "requiresAttention": true,
            "attentionReason": "permission",
            "pendingPermissions": [{
                "id": "perm-1", "provider": "codex", "name": "bash",
                "kind": "tool", "detail": {"type": "shell", "command": "cargo test"},
                "futureField": true
            }],
            "unknownField": 42
        }))
        .unwrap();
        assert_eq!(agent.display_title(), "fix-login-bug");
        assert!(agent.has_pending_permission());
        assert_eq!(agent.pending_permissions[0].id, "perm-1");
        assert_eq!(agent.pending_permissions[0].detail_summary(), "cargo test");
    }

    #[test]
    fn agent_snapshot_parses_parent_agent_id_and_label_fallbacks() {
        let top = AgentSnapshot::from_value(&json!({
            "id": "child-top",
            "parentAgentId": "parent-top",
            "labels": {"ait.agent.parent-id": "label-ignored"}
        }))
        .unwrap();
        assert_eq!(top.parent_agent_id.as_deref(), Some("parent-top"));

        let ait_label = AgentSnapshot::from_value(&json!({
            "id": "child-ait",
            "labels": {
                "ait.agent.parent-id": "parent-ait",
                "paseo.parent-agent-id": "parent-legacy"
            }
        }))
        .unwrap();
        assert_eq!(ait_label.parent_agent_id.as_deref(), Some("parent-ait"));

        let legacy_label = AgentSnapshot::from_value(&json!({
            "id": "child-legacy",
            "labels": {"paseo.parent-agent-id": "parent-legacy"}
        }))
        .unwrap();
        assert_eq!(legacy_label.parent_agent_id.as_deref(), Some("parent-legacy"));

        let root = AgentSnapshot::from_value(&json!({
            "id": "root",
            "parentAgentId": "  ",
            "labels": {"ait.agent.parent-id": ""}
        }))
        .unwrap();
        assert_eq!(root.parent_agent_id, None);
    }

    #[test]
    fn agent_snapshot_parses_bot_dispatched_labels() {
        let ticket_task = AgentSnapshot::from_value(&json!({
            "id": "bot-task-1",
            "workspaceId": "wks_1",
            "labels": {
                "ait.bot.scope": "wks_1",
                "ait.bot.conversation": "conv-1",
                "ait.bot.ticket": "ticket-1"
            }
        }))
        .unwrap();
        assert_eq!(ticket_task.parent_agent_id, None);
        assert_eq!(ticket_task.bot_scope.as_deref(), Some("wks_1"));
        assert!(ticket_task.is_bot_dispatched());

        let ticket_only = AgentSnapshot::from_value(&json!({
            "id": "bot-task-2",
            "labels": {
                "ait.bot.ticket": "ticket-2"
            }
        }))
        .unwrap();
        assert_eq!(ticket_only.bot_scope, None);
        assert!(ticket_only.is_bot_dispatched());

        let empty_bot_label = AgentSnapshot::from_value(&json!({
            "id": "normal-1",
            "labels": {
                "ait.bot.scope": "   ",
                "team": "web"
            }
        }))
        .unwrap();
        assert_eq!(empty_bot_label.bot_scope, None);
        assert!(!empty_bot_label.is_bot_dispatched());

        let plain = AgentSnapshot::from_value(&json!({
            "id": "normal-2",
            "labels": {}
        }))
        .unwrap();
        assert!(!plain.is_bot_dispatched());
    }

    #[test]
    fn timeline_and_live_event_parsing() {
        let page = TimelinePage::from_value(&json!({
            "agentId": "a1", "epoch": "e1", "reset": false, "hasOlder": true,
            "historyNeedsRefresh": true,
            "entries": [
                {"provider": "codex", "timestamp": "t", "seqStart": 3, "seqEnd": 4,
                 "item": {"type": "permission...", "text": "ignored"}},
                {"provider": "codex", "timestamp": "t2", "seqStart": 5, "seqEnd": 5,
                 "item": {"type": "assistant_message", "text": "hello"}}
            ]
        }));
        assert_eq!(page.agent_id, "a1");
        assert_eq!(page.history_needs_refresh, Some(true));
        assert_eq!(page.entries.len(), 2);
        assert_eq!(page.entries[1].item_type(), "assistant_message");

        let live = parse_live_event(
            "agent_stream",
            &json!({
                "subscriptionId": "sub", "agentId": "a1", "seq": 7, "epoch": "e1",
                "timestamp": "2026-01-01T00:00:00Z",
                "event": {"type": "timeline", "provider": "codex", "turnId": "t1",
                          "item": {"type": "tool_call", "callId": "c1", "name": "shell",
                                   "status": "completed", "detail": {"type": "shell", "command": "ls"}}}
            }),
        )
        .unwrap();
        match live {
            LiveEvent::TimelineItem {
                agent_id,
                seq,
                item,
                ..
            } => {
                assert_eq!(agent_id, "a1");
                assert_eq!(seq, 7);
                assert_eq!(item["type"], "tool_call");
            }
            other => panic!("unexpected {other:?}"),
        }

        let replacement = parse_live_event(
            "agent.timeline.replacement",
            &json!({"agentId":"a1","epoch":"e2"}),
        )
        .unwrap();
        assert!(matches!(replacement, LiveEvent::Replacement { epoch: Some(e), .. } if e == "e2"));
    }

    #[test]
    fn provider_and_model_parsing() {
        let providers = ProvidersResult::from_value(&json!({
            "providers": [
                {"provider": "codex", "available": true, "error": null},
                {"provider": "claude", "available": false, "error": "missing"}
            ]
        }));
        assert_eq!(providers.providers.len(), 2);
        assert!(providers.providers[0].available);
        assert_eq!(providers.providers[1].error.as_deref(), Some("missing"));
        let models = ModelsResult::from_value(&json!({
            "provider": "codex",
            "models": [
                {"id": "gpt-5", "label": "GPT-5", "defaultThinkingOptionId": "  medium  ", "future": 1},
                {"id": "gpt-5-blank", "label": "Blank", "defaultThinkingOptionId": "   "},
                {"id": "gpt-5-none", "label": "None"}
            ]
        }));
        assert_eq!(models.models[0].id, "gpt-5");
        assert_eq!(models.models[0].display(), "GPT-5 (gpt-5)");
        assert_eq!(
            models.models[0].default_thinking_option_id.as_deref(),
            Some("medium")
        );
        assert_eq!(models.models[1].default_thinking_option_id, None);
        assert_eq!(models.models[2].default_thinking_option_id, None);
        assert!(CAPABILITIES.contains(&AGENT_CONFIG_APPLY_METHOD));
    }

    #[test]
    fn pending_permission_prefers_review_actions_for_yes_and_no() {
        let permission = PendingPermission::from_value(&json!({
            "id": "perm-1",
            "provider": "codex",
            "name": "CodexPlanApproval",
            "kind": "plan",
            "actions": [
                {"id": "dismiss", "label": "Dismiss", "behavior": "deny",
                 "variant": "danger", "intent": "dismiss"},
                {"id": "implement", "label": "Implement", "behavior": "allow",
                 "variant": "primary", "intent": "implement"}
            ]
        }))
        .expect("permission");
        assert_eq!(
            permission.preferred_action(true).map(|a| a.id),
            Some("implement".to_owned())
        );
        assert_eq!(
            permission.preferred_action(false).map(|a| a.id),
            Some("dismiss".to_owned())
        );

        // Providers without actions fall back to plain behavior; malformed
        // actions are ignored and never selected.
        let plain = PendingPermission::from_value(&json!({
            "id": "perm-2", "provider": "codex", "name": "bash", "kind": "tool"
        }))
        .expect("permission");
        assert!(plain.preferred_action(true).is_none());
        assert!(plain.preferred_action(false).is_none());

        let misc = PendingPermission::from_value(&json!({
            "id": "perm-3",
            "provider": "claude",
            "name": "bash",
            "kind": "tool",
            "actions": [
                {"id": "always", "label": "Always allow", "behavior": "allow"},
                {"id": "allow", "label": "Allow once", "behavior": "allow",
                 "variant": "primary"},
                {"id": "bogus", "label": "Bogus", "behavior": "maybe"}
            ]
        }))
        .expect("permission");
        assert_eq!(
            misc.preferred_action(true).map(|a| a.id),
            Some("allow".to_owned())
        );
        assert!(misc.preferred_action(false).is_none());
    }

    #[test]
    fn agent_snapshot_parses_last_usage_and_handles_missing_or_invalid_values() {
        let full = AgentSnapshot::from_value(&json!({
            "id": "agent-usage-1",
            "provider": "claude",
            "cwd": "/tmp/repo",
            "status": "idle",
            "lastUsage": {
                "inputTokens": 48000,
                "cachedInputTokens": 30000,
                "outputTokens": 4200,
                "totalCostUsd": 0.184,
                "contextWindowMaxTokens": 200000,
                "contextWindowUsedTokens": 84000
            }
        }))
        .expect("agent");
        let usage = full.last_usage.as_ref().expect("lastUsage parsed");
        assert_eq!(usage.input_tokens, Some(48_000));
        assert_eq!(usage.cached_input_tokens, Some(30_000));
        assert_eq!(usage.output_tokens, Some(4_200));
        assert_eq!(usage.context_window_max_tokens, Some(200_000));
        assert_eq!(usage.context_window_used_tokens, Some(84_000));
        assert_eq!(usage.positive_cost_usd(), Some(0.184));
        assert!((usage.context_window_percentage().unwrap() - 42.0).abs() < 1e-6);
        assert_eq!(usage.context_window_level(), Some(ContextWindowLevel::Normal));
        assert!(usage.has_any_detail());

        // Threshold boundaries: >= 70 High, > 90 Critical.
        let high = AgentUsage::from_value(&json!({
            "contextWindowUsedTokens": 140000,
            "contextWindowMaxTokens": 200000
        }))
        .unwrap();
        assert_eq!(high.context_window_level(), Some(ContextWindowLevel::High));
        let critical = AgentUsage::from_value(&json!({
            "contextWindowUsedTokens": 182000,
            "contextWindowMaxTokens": 200000
        }))
        .unwrap();
        assert_eq!(
            critical.context_window_level(),
            Some(ContextWindowLevel::Critical)
        );

        // Zero max tokens avoids division by zero; zero cost is not shown as positive.
        let zero_max = AgentUsage::from_value(&json!({
            "contextWindowUsedTokens": 100,
            "contextWindowMaxTokens": 0,
            "totalCostUsd": 0.0
        }))
        .unwrap();
        assert_eq!(zero_max.context_window_percentage(), None);
        assert_eq!(zero_max.positive_cost_usd(), None);
        assert!(!zero_max.has_any_detail());

        // Missing / null / empty / malformed lastUsage degrades cleanly for old daemons.
        for payload in [
            json!({"id": "a1", "provider": "codex", "cwd": "/tmp", "status": "idle"}),
            json!({"id": "a2", "provider": "codex", "cwd": "/tmp", "status": "idle", "lastUsage": null}),
            json!({"id": "a3", "provider": "codex", "cwd": "/tmp", "status": "idle", "lastUsage": {}}),
            json!({"id": "a4", "provider": "codex", "cwd": "/tmp", "status": "idle", "lastUsage": {"contextWindowUsedTokens": -5, "totalCostUsd": "bad"}}),
        ] {
            let agent = AgentSnapshot::from_value(&payload).expect("agent");
            assert!(agent.last_usage.is_none(), "expected None for {payload}");
        }
    }

    #[test]
    fn agent_snapshot_parses_prompt_suggestion_and_capabilities_include_commands() {
        assert!(CAPABILITIES.contains(&crate::autocomplete::AGENT_COMMANDS_LIST_METHOD));
        assert!(CAPABILITIES.contains(&crate::autocomplete::AGENT_COMMANDS_LIST_V2_METHOD));
        assert!(CAPABILITIES.contains(&crate::command_center::DIRECTORY_SUGGESTIONS_METHOD));

        let with_suggestion = AgentSnapshot::from_value(&json!({
            "id": "a1",
            "provider": "claude",
            "cwd": "/repo",
            "status": "idle",
            "runtimeInfo": {
                "extra": {
                    "promptSuggestion": "  Run cargo test next  "
                }
            }
        }))
        .expect("agent");
        assert_eq!(
            with_suggestion.prompt_suggestion.as_deref(),
            Some("Run cargo test next")
        );

        let blank = AgentSnapshot::from_value(&json!({
            "id": "a2",
            "provider": "claude",
            "cwd": "/repo",
            "status": "idle",
            "runtimeInfo": {
                "extra": {
                    "promptSuggestion": "   "
                }
            }
        }))
        .expect("agent");
        assert!(blank.prompt_suggestion.is_none());
    }

    #[test]
    fn pending_permission_resolves_plan_markdown_shell_fallback_and_extra_actions() {
        let cmd = PendingPermission::from_value(&json!({
            "id": "p-cmd",
            "provider": "codex",
            "name": "commandExecution",
            "kind": "tool",
            "input": {"command": "git status", "cwd": "/repo", "threadId": "t1"}
        }))
        .expect("cmd");
        assert_eq!(cmd.header_title(), "Run command");
        let detail = cmd.effective_detail().expect("shell detail");
        assert_eq!(detail["type"], "shell");
        assert_eq!(detail["command"], "git status");
        assert_eq!(detail["cwd"], "/repo");

        // Unrecognized keys keep raw input instead of synthesizing shell detail.
        let cmd_extra = PendingPermission::from_value(&json!({
            "id": "p-cmd-2",
            "provider": "codex",
            "name": "commandExecution",
            "kind": "tool",
            "input": {"command": "git status", "extraFlag": true}
        }))
        .expect("cmd_extra");
        assert!(cmd_extra.effective_detail().is_none());

        // Plan markdown precedence: metadata.planText -> input.plan -> detail.text.
        let plan_meta = PendingPermission::from_value(&json!({
            "id": "p-plan-1",
            "provider": "codex",
            "name": "Plan",
            "kind": "plan",
            "metadata": {"planText": "# From meta"},
            "input": {"plan": "# From input"}
        }))
        .expect("plan_meta");
        assert_eq!(plan_meta.plan_markdown().as_deref(), Some("# From meta"));
        assert_eq!(plan_meta.header_title(), "Plan approval");

        let plan_input = PendingPermission::from_value(&json!({
            "id": "p-plan-2",
            "provider": "claude",
            "name": "ExitPlanMode",
            "kind": "plan",
            "input": {"plan": "# From input"}
        }))
        .expect("plan_input");
        assert_eq!(plan_input.plan_markdown().as_deref(), Some("# From input"));

        let multi = PendingPermission::from_value(&json!({
            "id": "p-multi",
            "provider": "claude",
            "name": "Bash",
            "kind": "tool",
            "actions": [
                {"id": "deny", "label": "Deny", "behavior": "deny", "intent": "dismiss"},
                {"id": "once", "label": "Allow once", "behavior": "allow", "variant": "primary"},
                {"id": "session", "label": "Allow session", "behavior": "allow", "variant": "outline"},
                {"id": "always", "label": "Allow always", "behavior": "allow", "variant": "outline"}
            ]
        }))
        .expect("multi");
        assert_eq!(multi.extra_action_count(), 2);
    }

    #[test]
    fn agent_snapshot_parses_rewind_capabilities_and_entry_message_id() {
        assert!(CAPABILITIES.contains(&crate::rewind::AGENT_REWIND_METHOD));
        assert!(CAPABILITIES.contains(&crate::fork::AGENT_FORK_CONTEXT_METHOD));

        let with_caps = AgentSnapshot::from_value(&json!({
            "id": "a1",
            "provider": "claude",
            "capabilities": {
                "supportsRewindConversation": true,
                "supportsRewindFiles": false,
                "supportsRewindBoth": true
            }
        }))
        .expect("agent");
        assert!(with_caps.rewind.conversation);
        assert!(!with_caps.rewind.files);
        assert!(with_caps.rewind.both);
        assert_eq!(
            with_caps.rewind.available_modes(),
            vec![
                crate::rewind::RewindMode::Conversation,
                crate::rewind::RewindMode::Both
            ]
        );

        let legacy = AgentSnapshot::from_value(&json!({
            "id": "a2",
            "provider": "codex"
        }))
        .expect("legacy agent");
        assert!(!legacy.rewind.any());

        let entry = TimelineEntry::from_value(&json!({
            "provider": "claude",
            "seq": 3,
            "item": {
                "type": "user_message",
                "text": "hello",
                "messageId": "msg-123"
            }
        }))
        .expect("entry");
        assert_eq!(entry.message_id(), Some("msg-123"));

        let no_id = TimelineEntry::from_value(&json!({
            "provider": "claude",
            "seq": 4,
            "item": {
                "type": "user_message",
                "text": "hello",
                "messageId": "  "
            }
        }))
        .expect("entry");
        assert_eq!(no_id.message_id(), None);
    }

    #[test]
    fn agent_snapshot_parses_quota_failure_fact_and_timeline_quota_failure_id() {
        let failure_id = "22222222-2222-4222-8222-222222222222";
        let with_failure = AgentSnapshot::from_value(&json!({
            "id": "a1",
            "provider": "claude",
            "cwd": "/repo",
            "status": "error",
            "runtimeInfo": {
                "extra": {
                    "quotaFailure": {
                        "id": failure_id,
                        "resetsAt": "2030-01-01T09:00:12Z",
                        "window": "5h"
                    }
                }
            }
        }))
        .expect("agent");
        let failure = with_failure.quota_failure.expect("quota failure");
        assert_eq!(failure.id, failure_id);
        assert_eq!(failure.window.as_deref(), Some("5h"));
        assert_eq!(
            failure.reset_ms(),
            Some(crate::schedules::parse_iso_ms("2030-01-01T09:00:12Z").unwrap())
        );

        let no_reset = AgentSnapshot::from_value(&json!({
            "id": "a2",
            "provider": "codex",
            "cwd": "/repo",
            "status": "error",
            "runtimeInfo": {"extra": {"quotaFailure": {"id": failure_id}}}
        }))
        .expect("agent");
        assert!(no_reset.quota_failure.unwrap().reset_ms().is_none());

        // Old daemons omit the fact; malformed facts are ignored safely.
        for payload in [
            json!({"id": "a3", "provider": "codex", "cwd": "/repo", "status": "error"}),
            json!({"id": "a4", "provider": "codex", "cwd": "/repo", "status": "error",
                   "runtimeInfo": {"extra": {"quotaFailure": {"id": "bad"}}}}),
            json!({"id": "a5", "provider": "codex", "cwd": "/repo", "status": "error",
                   "runtimeInfo": {"extra": {"quotaFailure": {"id": failure_id, "resetsAt": "soon"}}}}),
            json!({"id": "a6", "provider": "codex", "cwd": "/repo", "status": "error",
                   "runtimeInfo": {"extra": {"quotaFailure": {"id": failure_id, "window": "123456789"}}}}),
        ] {
            let agent = AgentSnapshot::from_value(&payload).expect("agent");
            assert!(agent.quota_failure.is_none(), "payload: {payload}");
        }

        let entry = TimelineEntry::from_item(
            "claude".to_owned(),
            json!({"type": "error", "message": "You've hit your session limit", "quotaFailureId": failure_id}),
            "2030-01-01T09:00:00Z".to_owned(),
            Some("turn-1".to_owned()),
            7,
        );
        assert_eq!(entry.quota_failure_id(), Some(failure_id));
        let ordinary = TimelineEntry::from_item(
            "claude".to_owned(),
            json!({"type": "error", "message": "boom"}),
            "2030-01-01T09:00:00Z".to_owned(),
            None,
            8,
        );
        assert_eq!(ordinary.quota_failure_id(), None);
        let non_error = TimelineEntry::from_item(
            "claude".to_owned(),
            json!({"type": "assistant_message", "text": "ok", "quotaFailureId": failure_id}),
            "2030-01-01T09:00:00Z".to_owned(),
            None,
            9,
        );
        assert_eq!(non_error.quota_failure_id(), None);
    }

    #[test]
    fn agent_snapshot_live_and_working_process_classification() {
        let snapshot = |status: &str, active_turn: Option<Value>| AgentSnapshot {
            status: status.to_owned(),
            active_turn,
            ..Default::default()
        };
        assert!(snapshot("running", None).has_live_process());
        assert!(snapshot("running", None).is_working());
        assert!(snapshot("idle", None).has_live_process());
        assert!(!snapshot("idle", None).is_working());
        assert!(snapshot("initializing", None).has_live_process());
        assert!(!snapshot("initializing", None).is_working());
        let idle_turn = snapshot("idle", Some(json!({"turnId": "t1"})));
        assert!(idle_turn.has_live_process());
        assert!(idle_turn.is_working());
        for status in ["closed", "error"] {
            assert!(!snapshot(status, None).has_live_process());
            let stale_turn = snapshot(status, Some(json!({"turnId": "t1"})));
            assert!(!stale_turn.is_working());
        }
    }

    #[test]
    fn pending_permission_bar_summary_prioritizes_real_command_and_cwd() {
        let bash = PendingPermission::from_value(&json!({
            "id": "p-bash",
            "provider": "claude",
            "name": "Bash",
            "kind": "tool",
            "title": "Run Bash command on host",
            "description": "Review carefully before approving",
            "detail": {
                "type": "shell",
                "command": "rm -rf\n  /tmp/demo",
                "cwd": "/repo/app"
            }
        }))
        .expect("bash");
        assert_eq!(bash.bar_summary(), "rm -rf /tmp/demo (in /repo/app)");
        assert_eq!(bash.detail_summary(), "rm -rf\n  /tmp/demo");

        let cmd_exec = PendingPermission::from_value(&json!({
            "id": "p-cmd-exec",
            "provider": "codex",
            "name": "commandExecution",
            "kind": "tool",
            "input": {"command": "git status", "cwd": "/repo"}
        }))
        .expect("cmd_exec");
        assert_eq!(cmd_exec.detail_summary(), "git status");
        assert_eq!(cmd_exec.bar_summary(), "git status (in /repo)");

        let edit = PendingPermission::from_value(&json!({
            "id": "p-edit",
            "provider": "claude",
            "name": "Edit",
            "kind": "tool",
            "title": "Edit file",
            "detail": {"type": "edit", "filePath": "src/main.rs"}
        }))
        .expect("edit");
        assert_eq!(edit.bar_summary(), "edit: src/main.rs");
    }

    #[test]
    fn provider_snapshot_and_diagnostic_payloads_parse_tolerantly() {
        let snapshot = ProviderSnapshotResult::from_value(&json!({
            "payload": {
                "revision": 12,
                "generation": "gen-9",
                "entries": [
                    {
                        "provider": "codex",
                        "label": "Codex",
                        "status": "ready",
                        "models": [
                            {"id": "gpt-5", "label": "GPT-5", "isDefault": true},
                            {"id": "hidden", "label": "Hidden", "isSelectable": false}
                        ]
                    },
                    {
                        "provider": "claude",
                        "status": "error",
                        "enabled": false,
                        "error": "not logged in"
                    }
                ]
            }
        }))
        .expect("snapshot");
        assert_eq!(snapshot.revision, Some(12));
        assert_eq!(snapshot.generation.as_deref(), Some("gen-9"));
        assert!(!snapshot.not_modified);
        assert_eq!(snapshot.entries.len(), 2);
        let codex = &snapshot.entries[0];
        assert!(codex.enabled, "enabled defaults to true when absent");
        assert_eq!(codex.selectable_models().len(), 1);
        assert_eq!(codex.default_model().unwrap().id, "gpt-5");
        let claude = &snapshot.entries[1];
        assert!(!claude.enabled);
        assert_eq!(claude.error.as_deref(), Some("not logged in"));
        assert!(claude.default_model().is_none());

        let not_modified = ProviderSnapshotResult::from_value(&json!({"notModified": true}))
            .expect("not modified");
        assert!(not_modified.not_modified && not_modified.entries.is_empty());
        assert!(ProviderSnapshotResult::from_value(&json!({"foo": 1})).is_none());

        let diag = ProviderDiagnosticResult::from_value(&json!({
            "payload": {"provider": "codex", "diagnostic": "all good"}
        }))
        .expect("diag");
        assert_eq!(diag.provider.as_deref(), Some("codex"));
        assert_eq!(diag.diagnostic, "all good");
        assert_eq!(
            ProviderDiagnosticResult::from_value(&json!("plain text"))
                .unwrap()
                .diagnostic,
            "plain text"
        );
        assert!(ProviderDiagnosticResult::from_value(&json!({"diagnostic": 1})).is_none());
    }

    #[test]
    fn agent_statistics_parsing_calculations_and_capability() {
        assert!(CAPABILITIES.contains(&AGENT_STATISTICS_GET_METHOD));
        assert!(CAPABILITIES.contains(&AGENT_QUEUE_UPDATE_METHOD));

        let full = AgentStatistics::from_value(&json!({
            "turnId": "turn-1",
            "running": false,
            "calls": 4,
            "partial": false,
            "requests": 6,
            "inputTokens": 2000,
            "cacheReadTokens": 8000,
            "cacheWriteTokens": 0,
            "cacheWrite1hTokens": 0,
            "childTokens": 500,
            "childPartial": false,
            "outputTokens": 1200,
            "reasoningTokens": 300,
            "reportedCostUsd": 0.1234,
            "turnRequests": 2,
            "turnOutputTokens": 400,
            "durationMs": 5000,
            "firstTextMs": 800,
            "firstTokenMs": 450,
            "requestDurationMs": 4000,
            "generation": {
                "tokens": 300,
                "elapsedMs": 2000,
                "contentOnly": true,
                "requests": 1
            }
        }));
        assert_eq!(full.turn_id.as_deref(), Some("turn-1"));
        assert_eq!(full.calls, 4);
        assert_eq!(full.cache_write_tokens, Some(0));
        assert_eq!(full.total_prompt_tokens(), Some(10_000));
        assert!((full.cache_hit_rate().unwrap() - 0.8).abs() < 1e-9);
        assert!((full.generation_tok_per_sec().unwrap() - 150.0).abs() < 1e-9);
        assert!((full.request_tok_per_sec().unwrap() - 100.0).abs() < 1e-9);

        // null values stay None rather than 0, and partial disables cache hit rate.
        let partial = AgentStatistics::from_value(&json!({
            "turnId": null,
            "running": true,
            "calls": 2,
            "partial": true,
            "inputTokens": 100,
            "cacheReadTokens": 900,
            "cacheWriteTokens": 0,
            "outputTokens": null,
            "turnRequests": 0,
            "turnOutputTokens": 200,
            "requestDurationMs": 1000,
            "generation": { "tokens": 100, "elapsedMs": 0, "contentOnly": false, "requests": 1 }
        }));
        assert_eq!(partial.turn_id, None);
        assert_eq!(partial.output_tokens, None);
        assert_eq!(partial.total_prompt_tokens(), Some(1000));
        assert_eq!(partial.cache_hit_rate(), None);
        assert_eq!(partial.generation_tok_per_sec(), None);
        assert_eq!(partial.request_tok_per_sec(), None);

        let missing = AgentStatistics::from_value(&json!({
            "calls": 1,
            "inputTokens": 100,
            "cacheReadTokens": null,
            "cacheWriteTokens": 0
        }));
        assert_eq!(missing.total_prompt_tokens(), None);
        assert_eq!(missing.cache_hit_rate(), None);
    }

}
