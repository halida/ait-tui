pub mod timeline;

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use crate::client::ClientEvent;
use crate::client::protocol::{
    AgentListResult, AgentSnapshot, LiveEvent, ModelInfo, ModelsResult, PendingPermission,
    ProviderInfo, ProvidersResult, TimelinePage, Workspace, WorkspaceListResult, parse_live_event,
};
use crate::ui::composer::Composer;

use self::timeline::Timeline;

#[derive(Debug, Clone)]
pub enum Action {
    Quit,
    Request {
        method: String,
        params: Value,
    },
    ReleaseSubscription(String),
    SendMessage {
        agent_id: String,
        text: String,
    },
    CancelAgent {
        agent_id: String,
    },
    ResolvePermission {
        agent_id: String,
        request_id: String,
        behavior: String,
        requesting_agent_id: Option<String>,
    },
    FetchTimeline {
        agent_id: String,
    },
    SubscribeTimeline {
        agent_id: String,
    },
    FetchProviders,
    FetchModels {
        provider: String,
    },
    CreateAgent {
        provider: String,
        model: Option<String>,
        prompt: String,
        workspace_id: Option<String>,
        cwd: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionStatus {
    Connecting,
    Connected { version: String },
    Disconnected { reason: String },
}

impl ConnectionStatus {
    pub fn short_label(&self) -> String {
        match self {
            Self::Connecting => "Connecting".to_owned(),
            Self::Connected { .. } => "Connected".to_owned(),
            Self::Disconnected { .. } => "Disconnected".to_owned(),
        }
    }

    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Timeline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Insert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModalFocus {
    #[default]
    Provider,
    Model,
    Prompt,
}

#[derive(Debug, Clone, Default)]
pub struct NewAgentModal {
    pub providers: Vec<ProviderInfo>,
    pub providers_loading: bool,
    pub provider_idx: usize,
    pub models: Vec<ModelInfo>,
    pub model_idx: usize,
    pub models_loading: bool,
    pub models_error: Option<String>,
    pub focus: ModalFocus,
    pub prompt: Composer,
    pub error: Option<String>,
}

impl NewAgentModal {
    pub fn selected_provider(&self) -> Option<&ProviderInfo> {
        self.providers.get(self.provider_idx)
    }

    pub fn selected_model(&self) -> Option<&ModelInfo> {
        self.models.get(self.model_idx)
    }

    pub fn move_provider(&mut self, delta: isize) -> Option<String> {
        if self.providers.is_empty() {
            return None;
        }
        let len = self.providers.len() as isize;
        let next = (self.provider_idx as isize + delta).rem_euclid(len) as usize;
        if next == self.provider_idx {
            return None;
        }
        self.provider_idx = next;
        self.models.clear();
        self.model_idx = 0;
        self.models_error = None;
        self.selected_provider()
            .filter(|p| p.available)
            .map(|p| p.provider.clone())
    }

    pub fn move_model(&mut self, delta: isize) {
        if self.models.is_empty() {
            return;
        }
        let len = self.models.len() as isize;
        self.model_idx = (self.model_idx as isize + delta).rem_euclid(len) as usize;
    }

    pub fn cycle_focus(&mut self, backward: bool) {
        self.focus = match (self.focus, backward) {
            (ModalFocus::Provider, false) => ModalFocus::Model,
            (ModalFocus::Model, false) => ModalFocus::Prompt,
            (ModalFocus::Prompt, false) => ModalFocus::Provider,
            (ModalFocus::Provider, true) => ModalFocus::Prompt,
            (ModalFocus::Model, true) => ModalFocus::Provider,
            (ModalFocus::Prompt, true) => ModalFocus::Model,
        };
    }

    pub fn set_providers(&mut self, providers: Vec<ProviderInfo>) -> Option<String> {
        self.providers = providers;
        self.providers_loading = false;
        self.provider_idx = 0;
        if !self
            .selected_provider()
            .is_some_and(|provider| provider.available)
            && let Some(index) = self.providers.iter().position(|p| p.available)
        {
            self.provider_idx = index;
        }
        self.models.clear();
        self.model_idx = 0;
        self.models_error = None;
        if self.selected_provider().is_some_and(|p| p.available) {
            self.models_loading = true;
            self.selected_provider().map(|p| p.provider.clone())
        } else {
            self.models_loading = false;
            None
        }
    }
}

#[derive(Debug, Clone)]
pub enum Modal {
    Help,
    NewAgent(NewAgentModal),
}

#[derive(Debug, Clone)]
pub struct TimelineView {
    pub scroll: usize,
    pub follow: bool,
    pub expanded: HashSet<String>,
    pub selected_entry: Option<usize>,
    pub height: usize,
    pub total_lines: usize,
}

impl Default for TimelineView {
    fn default() -> Self {
        Self {
            scroll: 0,
            follow: true,
            expanded: HashSet::new(),
            selected_entry: None,
            height: 10,
            total_lines: 0,
        }
    }
}

impl TimelineView {
    pub fn max_scroll(&self) -> usize {
        self.total_lines.saturating_sub(self.height)
    }

    pub fn scroll_up(&mut self, lines: usize) {
        self.follow = false;
        self.scroll = self.scroll.saturating_sub(lines);
    }

    pub fn scroll_down(&mut self, lines: usize) {
        let max = self.max_scroll();
        if self.follow {
            self.scroll = max;
            return;
        }
        self.scroll = (self.scroll + lines).min(max);
        if self.scroll >= max {
            self.follow = true;
        }
    }

    pub fn page_up(&mut self) {
        self.scroll_up(self.height.saturating_sub(1).max(1));
    }

    pub fn page_down(&mut self) {
        self.follow = false;
        let page = self.height.saturating_sub(1).max(1);
        let max = self.max_scroll();
        self.scroll = (self.scroll + page).min(max);
        if self.scroll >= max {
            self.follow = true;
        }
    }

    pub fn home(&mut self) {
        self.follow = false;
        self.scroll = 0;
    }

    pub fn end(&mut self) {
        self.follow = true;
        self.scroll = self.max_scroll();
    }
}

pub struct AppState {
    pub url: String,
    pub connection: ConnectionStatus,
    pub workspaces: Vec<Workspace>,
    pub agents: Vec<AgentSnapshot>,
    pub selected_agent: Option<String>,
    pub focus: Focus,
    pub mode: InputMode,
    pub sidebar_visible: bool,
    pub composer: Composer,
    pub timelines: HashMap<String, Timeline>,
    pub timeline_views: HashMap<String, TimelineView>,
    pub modal: Option<Modal>,
    pub status_message: String,
    pub workspace_subscription_id: Option<String>,
    pub agent_subscription_id: Option<String>,
    pub timeline_subscription_id: Option<String>,
    pub timeline_subscription_agent: Option<String>,
    pub should_quit: bool,
}

impl AppState {
    pub fn new(url: String) -> Self {
        Self {
            url,
            connection: ConnectionStatus::Connecting,
            workspaces: Vec::new(),
            agents: Vec::new(),
            selected_agent: None,
            focus: Focus::Sidebar,
            mode: InputMode::Normal,
            sidebar_visible: true,
            composer: Composer::default(),
            timelines: HashMap::new(),
            timeline_views: HashMap::new(),
            modal: None,
            status_message: "Connecting…".to_owned(),
            workspace_subscription_id: None,
            agent_subscription_id: None,
            timeline_subscription_id: None,
            timeline_subscription_agent: None,
            should_quit: false,
        }
    }

    pub fn ordered_agent_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for workspace in &self.workspaces {
            for agent in &self.agents {
                if agent.workspace_id.as_deref() == Some(workspace.id.as_str())
                    && seen.insert(agent.id.clone())
                {
                    out.push(agent.id.clone());
                }
            }
        }
        for agent in &self.agents {
            if seen.insert(agent.id.clone()) {
                out.push(agent.id.clone());
            }
        }
        out
    }

    pub fn agent_by_id(&self, id: &str) -> Option<&AgentSnapshot> {
        self.agents.iter().find(|agent| agent.id == id)
    }

    pub fn current_agent(&self) -> Option<&AgentSnapshot> {
        self.selected_agent
            .as_deref()
            .and_then(|id| self.agent_by_id(id))
    }

    pub fn current_workspace(&self) -> Option<&Workspace> {
        if let Some(agent) = self.current_agent()
            && let Some(workspace_id) = agent.workspace_id.as_deref()
            && let Some(workspace) = self.workspaces.iter().find(|w| w.id == workspace_id)
        {
            return Some(workspace);
        }
        if let Some(agent) = self.current_agent()
            && !agent.cwd.is_empty()
            && let Some(workspace) = self
                .workspaces
                .iter()
                .find(|w| w.workspace_directory == agent.cwd)
        {
            return Some(workspace);
        }
        self.workspaces.first()
    }

    pub fn current_timeline(&self) -> Option<&Timeline> {
        let id = self.selected_agent.as_deref()?;
        self.timelines.get(id)
    }

    pub fn view_mut(&mut self, agent_id: &str) -> &mut TimelineView {
        self.timeline_views.entry(agent_id.to_owned()).or_default()
    }

    pub fn current_view_mut(&mut self) -> Option<&mut TimelineView> {
        let id = self.selected_agent.clone()?;
        Some(self.view_mut(&id))
    }

    pub fn total_pending_permissions(&self) -> usize {
        self.agents.iter().map(AgentSnapshot::pending_count).sum()
    }

    pub fn pending_agent_ids(&self) -> Vec<String> {
        self.ordered_agent_ids()
            .into_iter()
            .filter(|id| {
                self.agent_by_id(id)
                    .is_some_and(AgentSnapshot::has_pending_permission)
            })
            .collect()
    }

    pub fn current_permission(&self) -> Option<(&AgentSnapshot, &PendingPermission)> {
        let agent = self.current_agent()?;
        let permission = agent.pending_permissions.first()?;
        Some((agent, permission))
    }

    pub fn current_agent_running(&self) -> bool {
        self.current_agent()
            .is_some_and(|agent| agent.status == "running")
    }

    pub fn on_client_event(&mut self, event: ClientEvent) -> Vec<Action> {
        match event {
            ClientEvent::Connecting { url, attempt } => {
                self.connection = ConnectionStatus::Connecting;
                self.status_message = format!("Connecting to {url} (attempt {attempt})…");
                Vec::new()
            }
            ClientEvent::Connected {
                url,
                server_info,
                connection_id,
                negotiated_capabilities,
            } => {
                self.url = url;
                let version = server_info
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_owned();
                let server_id = server_info
                    .get("server_id")
                    .and_then(Value::as_str)
                    .unwrap_or("-");
                self.connection = ConnectionStatus::Connected {
                    version: version.clone(),
                };
                self.status_message = format!(
                    "Connected to server {version} ({server_id}, conn {}, {} caps)",
                    short_id(&connection_id),
                    negotiated_capabilities.len()
                );
                self.workspace_subscription_id = None;
                self.agent_subscription_id = None;
                self.timeline_subscription_id = None;
                self.timeline_subscription_agent = None;
                let mut actions = vec![
                    Action::Request {
                        method: "workspace.list.request".to_owned(),
                        params: json!({ "subscribe": {} }),
                    },
                    Action::Request {
                        method: "agent.list.request".to_owned(),
                        params: json!({ "scope": "active", "subscribe": {} }),
                    },
                ];
                if let Some(agent_id) = self.selected_agent.clone() {
                    actions.push(Action::FetchTimeline {
                        agent_id: agent_id.clone(),
                    });
                    actions.push(Action::SubscribeTimeline { agent_id });
                }
                actions
            }
            ClientEvent::Disconnected { reason } => {
                self.connection = ConnectionStatus::Disconnected {
                    reason: reason.clone(),
                };
                self.workspace_subscription_id = None;
                self.agent_subscription_id = None;
                self.timeline_subscription_id = None;
                self.timeline_subscription_agent = None;
                self.status_message = format!("Disconnected: {reason}");
                Vec::new()
            }
            ClientEvent::RpcResult {
                method,
                request_id: _,
                result,
            } => self.on_rpc_result(&method, result),
            ClientEvent::RpcError {
                method,
                request_id: _,
                code,
                message,
            } => {
                let text = format!("{method} failed: {code}: {message}");
                if method.starts_with("provider.")
                    && let Some(Modal::NewAgent(modal)) = &mut self.modal
                {
                    modal.providers_loading = false;
                    modal.models_loading = false;
                    modal.error = Some(text.clone());
                }
                self.status_message = text;
                Vec::new()
            }
            ClientEvent::Event { method, params } => self.on_event(&method, &params),
        }
    }

    pub fn on_rpc_result(&mut self, method: &str, result: Value) -> Vec<Action> {
        match method {
            "workspace.list.request" => {
                let parsed = WorkspaceListResult::from_value(&result);
                self.workspaces = parsed.entries;
                if parsed.subscription_id.is_some() {
                    self.workspace_subscription_id = parsed.subscription_id;
                }
                Vec::new()
            }
            "agent.list.request" => {
                let parsed = AgentListResult::from_value(&result);
                self.agents = parsed.entries;
                if parsed.subscription_id.is_some() {
                    self.agent_subscription_id = parsed.subscription_id;
                }
                let mut actions = Vec::new();
                let still_selected = self
                    .selected_agent
                    .as_deref()
                    .is_some_and(|id| self.agents.iter().any(|agent| agent.id == id));
                if !still_selected {
                    if let Some(first) = self.ordered_agent_ids().first().cloned() {
                        actions.extend(self.select_agent(first));
                    } else {
                        self.selected_agent = None;
                    }
                }
                actions
            }
            "agent.timeline.get.request" => {
                let page = TimelinePage::from_value(&result);
                let agent_id = if page.agent_id.is_empty() {
                    self.selected_agent.clone().unwrap_or_default()
                } else {
                    page.agent_id.clone()
                };
                if agent_id.is_empty() {
                    return Vec::new();
                }
                if let Some(agent) = page.agent.clone() {
                    self.upsert_agent(agent);
                }
                match self.timelines.get_mut(&agent_id) {
                    Some(existing) => existing.apply_page(page),
                    None => {
                        self.timelines
                            .insert(agent_id.clone(), Timeline::from_page(page));
                    }
                }
                let len = self
                    .timelines
                    .get(&agent_id)
                    .map(|t| t.entries.len())
                    .unwrap_or(0);
                let view = self.view_mut(&agent_id);
                if len == 0 {
                    view.selected_entry = None;
                } else if view.selected_entry.is_none_or(|selected| selected >= len) {
                    view.selected_entry = Some(len - 1);
                }
                Vec::new()
            }
            "agent.timeline.set_subscription.request" => {
                if let Some(id) = result.get("subscriptionId").and_then(Value::as_str) {
                    self.timeline_subscription_id = Some(id.to_owned());
                }
                if let Some(first) = result
                    .get("agentIds")
                    .and_then(Value::as_array)
                    .and_then(|ids| ids.first())
                    .and_then(Value::as_str)
                {
                    self.timeline_subscription_agent = Some(first.to_owned());
                }
                Vec::new()
            }
            "provider.available.list.request" => {
                let parsed = ProvidersResult::from_value(&result);
                let mut actions = Vec::new();
                if let Some(Modal::NewAgent(modal)) = &mut self.modal
                    && let Some(provider) = modal.set_providers(parsed.providers)
                {
                    actions.push(Action::FetchModels { provider });
                }
                actions
            }
            "provider.models.list.request" => {
                let parsed = ModelsResult::from_value(&result);
                if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                    modal.models_loading = false;
                    if let Some(error) = parsed.error {
                        modal.models_error = Some(error);
                    }
                    modal.models = parsed.models;
                    modal.model_idx = 0;
                }
                Vec::new()
            }
            "agent.create.request" => {
                let mut actions = Vec::new();
                if let Some(agent) = result.get("agent").and_then(AgentSnapshot::from_value) {
                    self.upsert_agent(agent);
                }
                let agent_id = result
                    .get("agentId")
                    .or_else(|| result.get("agent").and_then(|a| a.get("id")))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if let Some(error) = result.get("error").and_then(Value::as_str) {
                    if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                        modal.error = Some(error.to_owned());
                    }
                    self.status_message = format!("Create agent failed: {error}");
                    return actions;
                }
                if let Some(id) = agent_id {
                    self.modal = None;
                    self.mode = InputMode::Normal;
                    self.status_message = format!("Created agent {}", short_id(&id));
                    actions.extend(self.select_agent(id));
                }
                actions
            }
            "agent.message.send.request" => {
                let accepted = result
                    .get("accepted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if accepted {
                    self.status_message = "Message sent".to_owned();
                } else {
                    let error = result
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("rejected");
                    self.status_message = format!("Send failed: {error}");
                }
                Vec::new()
            }
            "agent.cancel.request" => {
                self.status_message = "Cancel requested".to_owned();
                Vec::new()
            }
            "agent.permission.resolve.request" => {
                let request_id = result
                    .get("requestId")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let agent_id = result
                    .get("agentId")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if let (Some(agent_id), Some(request_id)) = (agent_id, request_id) {
                    self.remove_permission(&agent_id, &request_id);
                }
                self.status_message = "Permission resolved".to_owned();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    pub fn on_event(&mut self, method: &str, params: &Value) -> Vec<Action> {
        match method {
            "workspace.update" => {
                let kind = params
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("upsert");
                if kind == "remove" {
                    if let Some(id) = params.get("id").and_then(Value::as_str) {
                        self.workspaces.retain(|workspace| workspace.id != id);
                    }
                } else if let Some(workspace) =
                    params.get("workspace").and_then(Workspace::from_value)
                {
                    if let Some(existing) =
                        self.workspaces.iter_mut().find(|w| w.id == workspace.id)
                    {
                        *existing = workspace;
                    } else {
                        self.workspaces.push(workspace);
                    }
                }
                Vec::new()
            }
            "agent.update" => self.apply_agent_update(params),
            "agent_stream"
            | "agent.stream"
            | "agent.timeline.replacement"
            | "agent.timeline.append" => {
                let Some(event) = parse_live_event(method, params) else {
                    return Vec::new();
                };
                let mut actions = Vec::new();
                match event {
                    LiveEvent::TimelineItem {
                        agent_id,
                        epoch,
                        seq,
                        provider,
                        timestamp,
                        turn_id,
                        item,
                    } => {
                        let entry = crate::client::protocol::TimelineEntry::from_item(
                            provider, item, timestamp, turn_id, seq,
                        );
                        let timeline = self.timelines.entry(agent_id.clone()).or_default();
                        let reset = timeline.append_live(entry, epoch.as_deref());
                        let len = timeline.entries.len();
                        let view = self.view_mut(&agent_id);
                        if len == 0 {
                            view.selected_entry = None;
                        } else if view.selected_entry.is_none_or(|selected| selected >= len) {
                            view.selected_entry = Some(len - 1);
                        }
                        if reset && self.selected_agent.as_deref() == Some(agent_id.as_str()) {
                            actions.push(Action::FetchTimeline { agent_id });
                        }
                    }
                    LiveEvent::Replacement { agent_id, epoch } => {
                        let timeline = self.timelines.entry(agent_id.clone()).or_default();
                        timeline.replace_epoch(epoch.as_deref());
                        let view = self.view_mut(&agent_id);
                        view.selected_entry = None;
                        if self.selected_agent.as_deref() == Some(agent_id.as_str()) {
                            actions.push(Action::FetchTimeline { agent_id });
                        }
                    }
                    LiveEvent::PermissionRequested { agent_id, request } => {
                        if let Some(agent) = self.agents.iter_mut().find(|a| a.id == agent_id) {
                            agent.pending_permissions.retain(|p| p.id != request.id);
                            agent.pending_permissions.push(request);
                            agent.requires_attention = true;
                            agent.attention_reason = Some("permission".to_owned());
                        }
                    }
                    LiveEvent::PermissionResolved {
                        agent_id,
                        request_id,
                    } => {
                        self.remove_permission(&agent_id, &request_id);
                    }
                    LiveEvent::TurnStatus {
                        agent_id,
                        status,
                        error,
                    } => {
                        if let Some(agent) = self.agents.iter_mut().find(|a| a.id == agent_id) {
                            agent.status = status;
                            if let Some(error) = error {
                                agent.last_error = Some(error);
                            }
                        }
                    }
                }
                actions
            }
            _ => Vec::new(),
        }
    }

    fn apply_agent_update(&mut self, params: &Value) -> Vec<Action> {
        let kind = params
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("upsert");
        if kind == "remove" {
            let removed = params
                .get("agentId")
                .or_else(|| params.get("agent").and_then(|a| a.get("id")))
                .and_then(Value::as_str)
                .map(str::to_owned);
            if let Some(id) = removed {
                self.agents.retain(|agent| agent.id != id);
                if self.selected_agent.as_deref() == Some(id.as_str()) {
                    self.selected_agent = None;
                    if let Some(next) = self.ordered_agent_ids().first().cloned() {
                        return self.select_agent(next);
                    }
                }
            }
            return Vec::new();
        }
        let mut actions = Vec::new();
        let agent_value = params.get("agent");
        if let Some(agent) = agent_value.and_then(AgentSnapshot::from_value) {
            let was_selected = self.selected_agent.as_deref() == Some(agent.id.as_str());
            self.upsert_agent(agent.clone());
            if self.selected_agent.is_none() {
                actions.extend(self.select_agent(agent.id));
            } else if !was_selected && self.selected_agent.as_deref() == Some(agent.id.as_str()) {
                // Selection changed elsewhere; nothing extra needed.
            }
        }
        actions
    }

    fn upsert_agent(&mut self, agent: AgentSnapshot) {
        if let Some(existing) = self.agents.iter_mut().find(|a| a.id == agent.id) {
            *existing = agent;
        } else {
            self.agents.push(agent);
        }
    }

    fn remove_permission(&mut self, agent_id: &str, request_id: &str) {
        if let Some(agent) = self.agents.iter_mut().find(|a| a.id == agent_id) {
            if request_id.is_empty() {
                agent.pending_permissions.clear();
            } else {
                agent
                    .pending_permissions
                    .retain(|permission| permission.id != request_id);
            }
            if agent.pending_permissions.is_empty()
                && agent.attention_reason.as_deref() == Some("permission")
            {
                agent.requires_attention = false;
                agent.attention_reason = None;
            }
        }
    }

    pub fn select_agent(&mut self, agent_id: String) -> Vec<Action> {
        if self.selected_agent.as_deref() == Some(agent_id.as_str()) {
            return Vec::new();
        }
        self.selected_agent = Some(agent_id.clone());
        self.mode = InputMode::Normal;
        let mut actions = Vec::new();
        if let Some(old) = self.timeline_subscription_id.take() {
            actions.push(Action::ReleaseSubscription(old));
        }
        self.timeline_subscription_agent = None;
        actions.push(Action::FetchTimeline {
            agent_id: agent_id.clone(),
        });
        actions.push(Action::SubscribeTimeline { agent_id });
        actions
    }

    pub fn move_selection(&mut self, delta: isize) -> Vec<Action> {
        let ids = self.ordered_agent_ids();
        if ids.is_empty() {
            return Vec::new();
        }
        let current = self
            .selected_agent
            .as_deref()
            .and_then(|id| ids.iter().position(|item| item == id))
            .unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(ids.len() as isize) as usize;
        if ids[next] == ids[current] && self.selected_agent.is_some() {
            return Vec::new();
        }
        self.select_agent(ids[next].clone())
    }

    pub fn refresh_actions(&mut self) -> Vec<Action> {
        let mut actions = Vec::new();
        if let Some(id) = self.workspace_subscription_id.take() {
            actions.push(Action::ReleaseSubscription(id));
        }
        if let Some(id) = self.agent_subscription_id.take() {
            actions.push(Action::ReleaseSubscription(id));
        }
        if let Some(id) = self.timeline_subscription_id.take() {
            actions.push(Action::ReleaseSubscription(id));
        }
        self.timeline_subscription_agent = None;
        actions.push(Action::Request {
            method: "workspace.list.request".to_owned(),
            params: json!({ "subscribe": {} }),
        });
        actions.push(Action::Request {
            method: "agent.list.request".to_owned(),
            params: json!({ "scope": "active", "subscribe": {} }),
        });
        if let Some(agent_id) = self.selected_agent.clone() {
            actions.push(Action::FetchTimeline {
                agent_id: agent_id.clone(),
            });
            actions.push(Action::SubscribeTimeline { agent_id });
        }
        self.status_message = "Refreshed".to_owned();
        actions
    }

    pub fn select_next_pending(&mut self) -> Vec<Action> {
        let pending = self.pending_agent_ids();
        if pending.is_empty() {
            self.status_message = "No pending approvals".to_owned();
            return Vec::new();
        }
        let current_pos = self
            .selected_agent
            .as_deref()
            .and_then(|id| pending.iter().position(|item| item == id));
        let next = match current_pos {
            Some(index) => pending[(index + 1) % pending.len()].clone(),
            None => pending.first().cloned().unwrap_or_default(),
        };
        if self.selected_agent.as_deref() == Some(next.as_str()) {
            self.status_message = format!("Pending approval on current agent ({})", pending.len());
            return Vec::new();
        }
        self.select_agent(next)
    }

    pub fn cancel_current(&mut self) -> Vec<Action> {
        let Some(agent) = self.current_agent() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if agent.status != "running" {
            self.status_message = format!("Agent is {}; nothing to cancel", agent.status);
            return Vec::new();
        }
        let agent_id = agent.id.clone();
        self.status_message = "Cancelling agent…".to_owned();
        vec![Action::CancelAgent { agent_id }]
    }

    pub fn resolve_current_permission(&mut self, allow: bool) -> Vec<Action> {
        let Some((agent, permission)) = self.current_permission() else {
            self.status_message = "No pending permission on current agent".to_owned();
            return Vec::new();
        };
        let agent_id = permission.action_agent_id(&agent.id).to_owned();
        let request_id = permission.id.clone();
        let requesting_agent_id = permission.requesting_agent_id.clone();
        let behavior = if allow { "allow" } else { "deny" };
        self.status_message = format!(
            "{} permission {}",
            if allow { "Allowing" } else { "Denying" },
            short_id(&request_id)
        );
        vec![Action::ResolvePermission {
            agent_id,
            request_id,
            behavior: behavior.to_owned(),
            requesting_agent_id,
        }]
    }

    pub fn send_current_composer(&mut self) -> Vec<Action> {
        let Some(agent_id) = self.selected_agent.clone() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        let text = self.composer.take();
        if text.trim().is_empty() {
            self.status_message = "Empty message not sent".to_owned();
            return Vec::new();
        }
        self.status_message = "Sending message…".to_owned();
        vec![Action::SendMessage { agent_id, text }]
    }

    pub fn open_new_agent_modal(&mut self) -> Vec<Action> {
        self.modal = Some(Modal::NewAgent(NewAgentModal {
            providers_loading: true,
            ..Default::default()
        }));
        vec![Action::FetchProviders]
    }

    pub fn submit_new_agent_modal(&mut self) -> Vec<Action> {
        let Some(Modal::NewAgent(modal)) = &self.modal else {
            return Vec::new();
        };
        let Some(provider) = modal.selected_provider() else {
            if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                modal.error = Some("Select a provider first".to_owned());
            }
            return Vec::new();
        };
        let provider_name = provider.provider.clone();
        if !provider.available {
            if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                modal.error = Some(format!("Provider {provider_name} is unavailable"));
            }
            return Vec::new();
        }
        let model = modal.selected_model().map(|model| model.id.clone());
        let prompt = modal.prompt.text().to_owned();
        let workspace = self.current_workspace().cloned();
        let cwd = workspace
            .as_ref()
            .map(|w| w.workspace_directory.clone())
            .filter(|cwd| !cwd.is_empty())
            .or_else(|| {
                self.current_agent()
                    .map(|agent| agent.cwd.clone())
                    .filter(|cwd| !cwd.is_empty())
            });
        let Some(cwd) = cwd else {
            if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                modal.error = Some("No workspace directory available".to_owned());
            }
            return Vec::new();
        };
        let workspace_id = workspace.map(|w| w.id);
        if let Some(Modal::NewAgent(modal)) = &mut self.modal {
            modal.error = None;
        }
        self.status_message = format!("Creating agent with {provider_name}…");
        vec![Action::CreateAgent {
            provider: provider_name,
            model,
            prompt,
            workspace_id,
            cwd,
        }]
    }
}

pub fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn agent_list_and_events_update_pending_permissions() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        let actions = state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "codex", "status": "running",
                              "title": "fix bug", "pendingPermissions": []}
                }]
            }),
        );
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, Action::FetchTimeline { agent_id } if agent_id == "a1"))
        );

        let actions = state.on_event(
            "agent_stream",
            &json!({
                "agentId": "a1",
                "event": {"type": "permission_requested", "request": {
                    "id": "perm-1", "provider": "codex", "name": "bash", "kind": "tool",
                    "detail": {"type": "shell", "command": "cargo test"}
                }}
            }),
        );
        assert!(actions.is_empty());
        assert_eq!(state.total_pending_permissions(), 1);
        let resolve = state.resolve_current_permission(true);
        assert!(matches!(
            resolve.as_slice(),
            [Action::ResolvePermission { request_id, behavior, .. }]
                if request_id == "perm-1" && behavior == "allow"
        ));

        state.on_event(
            "agent_stream",
            &json!({"agentId":"a1","event":{"type":"permission_resolved","requestId":"perm-1"}}),
        );
        assert_eq!(state.total_pending_permissions(), 0);
        assert!(state.current_permission().is_none());
    }
}
