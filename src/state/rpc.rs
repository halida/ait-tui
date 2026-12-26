use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcRequest {
    pub request_id: String,
    pub host_id: String,
    pub method: String,
    pub params: Value,
}

/// Strongly-typed routing/callback metadata captured when a request is issued.
///
/// Responses and failures are routed from the `PendingRequest` entry keyed by
/// (state-generated) `request_id`, never inferred from the current modal shape
/// or FIFO ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestKind {
    Generic,
    ModelCatalogRefresh,
    ModelCatalogModels {
        provider: String,
    },
    ForkContext,
    ForkCreate,
    NewAgentCreate {
        tab_id: String,
    },
    ForkModels {
        provider: String,
    },
    ResolvePermission {
        agent_id: String,
        permission_id: String,
    },
    SendMessage {
        agent_id: String,
        message_id: String,
        queued: bool,
    },
    RenameAgent {
        agent_id: String,
    },
    AgentThinkingSet {
        agent_id: String,
    },
    AgentStatistics {
        host_id: String,
        agent_id: String,
    },
    AgentQueueUpdate {
        host_id: String,
        agent_id: String,
        action: String,
    },
    SideQuestionAsk {
        host_id: String,
        agent_id: String,
    },
    SideQuestionCancel {
        host_id: String,
        agent_id: String,
    },
    SideQuestionHistory {
        host_id: String,
        agent_id: String,
    },
    NewWorkspace,
    ArchiveWorkspace {
        workspace_id: String,
    },
    RenameWorkspace {
        workspace_id: String,
    },
    Rewind {
        agent_id: String,
    },
    BotDirectoryGet {
        workspace_id: String,
        generation: u64,
    },
    BotDirectoryConversations {
        workspace_id: String,
        generation: u64,
    },
    BotDirectoryTickets {
        workspace_id: String,
        generation: u64,
    },
    BotTab {
        workspace_id: String,
    },
    BotSessionSnapshot {
        workspace_id: String,
    },
    BotThinkingUpdate {
        workspace_id: String,
    },
    BotWakeScopeUpdate {
        workspace_id: String,
    },
    FileExplorer {
        tab_id: String,
    },
    FileSubscribe {
        tab_id: String,
    },
    ComposerFileSearch {
        cwd: String,
        query: String,
    },
    CommandCenterFileSearch {
        cwd: String,
        query: String,
    },
    NewWorkspaceDirectorySuggestions {
        cwd: String,
        query: String,
        generation: u64,
    },
    GitDiff {
        seq: u64,
    },
    GitDiffStatus,
    HostEventsSubscribe,
    HostConfigGet,
    HostConfigSet {
        seq: u64,
    },
    HostConfigReload,
    HostStatusGet,
    HostDiagnostics,
    HostRestart,
    SettingsProviderSnapshotGet,
    SettingsProviderSnapshotRefresh,
    SettingsProviderDiagnostic {
        provider: String,
    },
    SettingsProviderCatalogList,
    SettingsProviderCatalogModels {
        provider: String,
    },
    SettingsHostUsageList,
    SettingsHostUsageLedger {
        range: crate::usage::UsageRange,
        from: i64,
    },
    QuotaResumeList {
        workspace_id: String,
    },
    QuotaResumeCreate {
        workspace_id: String,
        failure_id: String,
    },
    QuotaResumeDelete {
        failure_id: String,
        schedule_id: String,
    },
}

impl RequestKind {
    /// Best-effort kind recovery for legacy error envelopes that omit the
    /// request id (e.g. server-side errors without a matching in-flight entry).
    fn fallback_for_method(method: &str, params: &Value) -> Self {
        let agent_id = params
            .get("agentId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        match method {
            crate::fork::AGENT_FORK_CONTEXT_METHOD => Self::ForkContext,
            crate::fork::AGENT_CREATE_METHOD => Self::ForkCreate,
            "agent.permission.resolve.request" => Self::ResolvePermission {
                agent_id,
                permission_id: params
                    .get("requestId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            },
            "agent.update.request" => Self::RenameAgent { agent_id },
            "workspace.create.request" => Self::NewWorkspace,
            "workspace.archive.request" => Self::ArchiveWorkspace {
                workspace_id: params
                    .get("workspaceId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            },
            "workspace.title.set.request" => Self::RenameWorkspace {
                workspace_id: params
                    .get("workspaceId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            },
            crate::rewind::AGENT_REWIND_METHOD => Self::Rewind { agent_id },
            crate::state::settings::host::DAEMON_CONFIG_GET => Self::HostConfigGet,
            crate::state::settings::host::DAEMON_CONFIG_RELOAD => Self::HostConfigReload,
            crate::state::settings::host::DAEMON_GET_STATUS => Self::HostStatusGet,
            crate::state::settings::host::DIAGNOSTICS_REQUEST => Self::HostDiagnostics,
            crate::state::settings::host::SERVER_RESTART => Self::HostRestart,
            crate::state::settings::host::SESSION_EVENTS_SUBSCRIBE
            | crate::state::settings::host::SERVER_STATUS_SUBSCRIBE => Self::HostEventsSubscribe,
            crate::state::settings::providers::PROVIDER_SNAPSHOT_GET => {
                Self::SettingsProviderSnapshotGet
            }
            crate::state::settings::providers::PROVIDER_SNAPSHOT_REFRESH => {
                Self::SettingsProviderSnapshotRefresh
            }
            crate::state::settings::providers::PROVIDER_DIAGNOSTIC => {
                Self::SettingsProviderDiagnostic {
                    provider: params
                        .get("provider")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                }
            }
            _ => Self::Generic,
        }
    }
}

fn parse_server_features(server_info: &Value) -> Vec<String> {
    match server_info.get("features") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Some(Value::Object(map)) => map
            .iter()
            .filter_map(|(name, enabled)| match enabled.as_bool() {
                Some(true) => Some(name.clone()),
                Some(false) => Some(format!("{name}=false")),
                None => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn resolve_host_capabilities(negotiated: &[String], server_info: &Value) -> Vec<String> {
    if !negotiated.is_empty() {
        return negotiated.to_vec();
    }
    server_info
        .get("implemented_capabilities")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone)]
pub struct PendingRequest {
    pub request_id: String,
    pub host_id: String,
    pub method: String,
    pub workspace_id: Option<String>,
    pub agent_id: Option<String>,
    pub kind: RequestKind,
}

/// Optimistic Agent thinking selection awaiting the `agent.thinking.set.request`
/// acknowledgement. Keeps the user's choice visible while stale `agent.update`
/// snapshots (old configured or effective value) arrive, and restores the previous
/// value when the daemon rejects or the request fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingThinking {
    pub request_id: String,
    pub previous: Option<String>,
    pub desired: Option<String>,
}

/// Input for `AppState::resolve_permission_action`: shared by direct
/// permission resolution, PermissionDetail and Question submission.
pub(crate) struct PermissionResolve {
    pub agent_id: String,
    pub host_id: String,
    pub request_id: String,
    pub behavior: String,
    pub selected_action_id: Option<String>,
    pub requesting_agent_id: Option<String>,
    pub updated_input: Option<Value>,
    pub message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PreservedPermissionDetail {
    pub submitting: bool,
    pub submitting_action_id: Option<String>,
    pub submitted_at: Option<Instant>,
    pub slow: bool,
    pub uncertain: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Action {
    Quit,
    /// A ready-to-send RPC whose and routing metadata were created in the
    /// state layer.
    Rpc(RpcRequest),
    /// Stream one local file to the daemon via `file.upload.request`.
    UploadFile {
        request_id: String,
        params: Value,
        path: PathBuf,
    },
    OnlineLogin {
        entry: OnlineEntry,
        manual: bool,
    },
    OnlineCallback {
        url: String,
    },
    OnlineLogout,
    CopyText {
        text: String,
    },
    /// Suspend TUI and open a local file in an external editor.
    OpenExternalEditor {
        tab_id: String,
        path: PathBuf,
        line: Option<usize>,
    },
    /// Emit a terminal-native notification (BEL / OSC 9 / OSC 777).
    Notify {
        method: crate::notify::NotifyMethod,
        title: String,
        body: String,
    },
}

impl Action {
    pub fn rpc_method(&self) -> Option<&str> {
        match self {
            Action::Rpc(request) => Some(request.method.as_str()),
            _ => None,
        }
    }

    pub fn rpc_params(&self) -> Option<&Value> {
        match self {
            Action::Rpc(request) => Some(&request.params),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn rpc_request_id(&self) -> Option<&str> {
        match self {
            Action::Rpc(request) => Some(request.request_id.as_str()),
            _ => None,
        }
    }
}

impl AppState {
    /// Issue an outgoing RPC: generate its request id, register strong
    /// routing/callback metadata, and return a ready-to-dispatch action.
    pub fn issue_rpc(
        &mut self,
        host_id: &str,
        method: impl Into<String>,
        params: Value,
        kind: RequestKind,
    ) -> Action {
        let host_id = effective_host_id(host_id).to_owned();
        let method = method.into();
        let request_id = uuid::Uuid::new_v4().to_string();
        let workspace_id = params
            .get("workspaceId")
            .or_else(|| params.get("workspace_id"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let agent_id = params
            .get("agentId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.pending_requests.insert(
            request_id.clone(),
            PendingRequest {
                request_id: request_id.clone(),
                host_id: host_id.clone(),
                method: method.clone(),
                workspace_id,
                agent_id,
                kind,
            },
        );
        Action::Rpc(RpcRequest {
            request_id,
            host_id,
            method,
            params,
        })
    }

    pub fn issue_local_rpc(
        &mut self,
        method: impl Into<String>,
        params: Value,
        kind: RequestKind,
    ) -> Action {
        self.issue_rpc(LOCAL_HOST_ID, method, params, kind)
    }

    pub fn issue_host_rpc(
        &mut self,
        host_id: &str,
        method: impl Into<String>,
        params: Value,
        kind: RequestKind,
    ) -> Action {
        self.issue_rpc(host_id, method, params, kind)
    }

    pub fn take_pending_request(&mut self, request_id: &str) -> Option<PendingRequest> {
        self.pending_requests.remove(request_id)
    }

    /// Remove and return every in-flight request bound to `host_id`.
    pub fn drain_pending_requests_for_host(&mut self, host_id: &str) -> Vec<PendingRequest> {
        let host = effective_host_id(host_id);
        let ids: Vec<String> = self
            .pending_requests
            .iter()
            .filter(|(_, pending)| effective_host_id(&pending.host_id) == host)
            .map(|(id, _)| id.clone())
            .collect();
        ids.into_iter()
            .filter_map(|id| self.pending_requests.remove(&id))
            .collect()
    }

    pub fn on_request_send_failed(&mut self, request_id: &str) {
        let Some(pending) = self.take_pending_request(request_id) else {
            return;
        };
        let host = effective_host_id(&pending.host_id).to_owned();
        let text = format!("Host {host} is not connected");
        let _ = self.fail_pending_request(pending, &text);
    }

    /// Unified failure cleanup shared by `RpcError`, `on_request_send_failed`
    /// and `Disconnected`: unlock the exact pending/loading state tied to the
    /// failed request without touching other hosts' in-flight requests.
    pub fn fail_pending_request(&mut self, pending: PendingRequest, error: &str) -> Vec<Action> {
        self.fail_pending_request_with_code(pending, error, "", error)
    }

    pub(crate) fn fail_pending_request_with_code(
        &mut self,
        pending: PendingRequest,
        error: &str,
        code: &str,
        message: &str,
    ) -> Vec<Action> {
        let host = effective_host_id(&pending.host_id).to_owned();
        let method = pending.method.clone();
        let context = Some(&pending);
        let mut actions = Vec::new();
        let quota_resume_request = matches!(
            pending.kind,
            RequestKind::QuotaResumeList { .. }
                | RequestKind::QuotaResumeCreate { .. }
                | RequestKind::QuotaResumeDelete { .. }
        );
        if quota_resume_request {
            self.handle_quota_request_error(&pending, error, code, message);
        }

        match &pending.kind {
            RequestKind::ForkContext | RequestKind::ForkCreate => {
                if let Some(pending) = self.pending_fork.take() {
                    actions.extend(self.remove_pending_agent_tab(&pending.tab_id, true));
                }
                self.status_message = error.to_owned();
            }
            RequestKind::ForkModels { provider } => {
                if let Some(Modal::NewAgent(modal)) = &mut self.modal
                    && let Some(fork) = &modal.fork
                    && effective_host_id(&fork.host_id) == host
                    && modal.desired_provider == provider.as_str()
                {
                    modal.models_loading = false;
                    modal.models_error = Some(error.to_owned());
                }
            }
            RequestKind::Rewind { .. } => {
                if let Some(Modal::Rewind(modal)) = &mut self.modal
                    && modal.pending
                    && effective_host_id(&modal.host_id) == host
                {
                    modal.pending = false;
                    modal.error = Some(error.to_owned());
                }
            }
            RequestKind::NewAgentCreate { tab_id } => {
                self.pending_new_agent_fallback.retain(|id| id != tab_id);
                actions.extend(self.remove_pending_agent_tab(tab_id, true));
            }
            RequestKind::ResolvePermission { .. } => {
                self.handle_question_rpc_error(error.to_owned());
                self.handle_permission_detail_rpc_error(error.to_owned());
            }
            RequestKind::NewWorkspace => {
                if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
                    modal.pending = false;
                    modal.error = Some(error.to_owned());
                    modal.idempotency_key = uuid::Uuid::new_v4().to_string();
                }
            }
            RequestKind::ArchiveWorkspace { workspace_id } => {
                if let Some(Modal::ArchiveWorkspace(modal)) = &mut self.modal
                    && (workspace_id.is_empty() || modal.workspace_id == *workspace_id)
                {
                    modal.pending = false;
                    modal.error = Some(error.to_owned());
                }
            }
            RequestKind::RenameWorkspace { workspace_id } => {
                if let Some(Modal::RenameWorkspace(modal)) = &mut self.modal
                    && (workspace_id.is_empty() || modal.workspace_id == *workspace_id)
                {
                    modal.pending = false;
                    modal.error = Some(error.to_owned());
                }
            }
            RequestKind::RenameAgent { agent_id } => {
                if let Some(Modal::RenameAgent(modal)) = &mut self.modal
                    && (agent_id.is_empty() || modal.agent_id == *agent_id)
                {
                    modal.pending = false;
                    modal.error = Some(error.to_owned());
                }
            }
            RequestKind::AgentThinkingSet { agent_id } => {
                let matches_current = self
                    .pending_thinking
                    .get(agent_id)
                    .is_some_and(|entry| entry.request_id == pending.request_id);
                if matches_current
                    && let Some(entry) = self.pending_thinking.remove(agent_id)
                    && let Some(agent) = self.agents.iter_mut().find(|a| a.id == *agent_id)
                {
                    agent.thinking = entry.previous;
                }
            }
            RequestKind::AgentStatistics { host_id, agent_id } => {
                if let Some(Modal::ContextUsage(modal)) = &mut self.modal
                    && effective_host_id(&modal.host_id) == effective_host_id(host_id)
                    && modal.target_agent_id.as_deref() == Some(agent_id.as_str())
                {
                    modal.loading = false;
                    modal.error = Some(error.to_owned());
                }
            }
            RequestKind::AgentQueueUpdate { .. } => {
                self.handle_queue_update_error(&pending.host_id, error, context);
            }
            RequestKind::SideQuestionAsk { .. }
            | RequestKind::SideQuestionCancel { .. }
            | RequestKind::SideQuestionHistory { .. } => {
                self.handle_side_question_error(&pending.host_id, error, context);
            }
            RequestKind::SendMessage {
                queued, message_id, ..
            } => {
                if *queued {
                    self.remove_local_queued_send(message_id);
                }
            }
            RequestKind::BotDirectoryGet { .. }
            | RequestKind::BotDirectoryConversations { .. }
            | RequestKind::BotDirectoryTickets { .. }
            | RequestKind::BotTab { .. }
            | RequestKind::BotSessionSnapshot { .. }
            | RequestKind::BotThinkingUpdate { .. }
            | RequestKind::BotWakeScopeUpdate { .. } => {}
            RequestKind::FileExplorer { tab_id } => {
                let mapped = friendly_file_error(error);
                let mut display = None;
                if let Some(tab) = self.file_tabs.get_mut(tab_id)
                    && effective_host_id(&tab.host_id) == host
                    && tab.request_inflight
                {
                    tab.request_inflight = false;
                    tab.load_state = FileLoadState::Error(mapped.clone());
                    tab.bump_revision();
                    display = Some(tab.rel_path.clone());
                }
                if let Some(display) = display
                    && self.selected_agent.as_deref() == Some(tab_id.as_str())
                {
                    self.status_message = format!("无法预览文件 {display}：{mapped}");
                }
                self.sync_synthetic_agents();
            }
            RequestKind::FileSubscribe { tab_id } => {
                if let Some(tab) = self.file_tabs.get_mut(tab_id)
                    && effective_host_id(&tab.host_id) == host
                    && tab.subscription_id.is_none()
                {
                    tab.subscribe_supported = false;
                }
            }
            RequestKind::ComposerFileSearch { .. } => {
                if self
                    .composer_autocomplete
                    .file_inflight
                    .as_ref()
                    .is_some_and(|inflight| effective_host_id(&inflight.0) == host)
                {
                    self.composer_autocomplete.file_inflight = None;
                    self.composer_autocomplete.file_loading = false;
                    self.composer_autocomplete.file_entries.clear();
                    self.composer_autocomplete.file_error = Some(error.to_owned());
                }
            }
            RequestKind::CommandCenterFileSearch { .. } => {
                if let Some(Modal::CommandCenter(modal)) = &mut self.modal
                    && effective_host_id(&modal.file_host_id) == host
                {
                    modal.inflight_query = None;
                    modal.file_loading = false;
                    modal.file_entries.clear();
                    modal.file_error = Some(error.to_owned());
                }
            }
            RequestKind::NewWorkspaceDirectorySuggestions { .. } => {}
            RequestKind::GitDiff { seq } => {
                if let Some(Modal::GitDiff(modal)) = self.modal.as_mut()
                    && effective_host_id(&modal.host_id) == host
                    && *seq == modal.diff_request_seq
                {
                    modal.diff_loading = false;
                    modal.diff_error = Some(error.to_owned());
                    modal.bump_revision();
                }
            }
            RequestKind::GitDiffStatus => {
                if let Some(Modal::GitDiff(modal)) = self.modal.as_mut()
                    && effective_host_id(&modal.host_id) == host
                {
                    modal.status_loading = false;
                    modal.status_error = Some(error.to_owned());
                    modal.bump_revision();
                }
            }
            RequestKind::Generic
            | RequestKind::ModelCatalogRefresh
            | RequestKind::ModelCatalogModels { .. }
            | RequestKind::HostEventsSubscribe
            | RequestKind::HostConfigGet
            | RequestKind::HostConfigSet { .. }
            | RequestKind::HostConfigReload
            | RequestKind::HostStatusGet
            | RequestKind::HostDiagnostics
            | RequestKind::HostRestart
            | RequestKind::SettingsProviderSnapshotGet
            | RequestKind::SettingsProviderSnapshotRefresh
            | RequestKind::SettingsProviderDiagnostic { .. }
            | RequestKind::SettingsProviderCatalogList
            | RequestKind::SettingsProviderCatalogModels { .. }
            | RequestKind::SettingsHostUsageList
            | RequestKind::SettingsHostUsageLedger { .. }
            | RequestKind::QuotaResumeList { .. }
            | RequestKind::QuotaResumeCreate { .. }
            | RequestKind::QuotaResumeDelete { .. } => {}
        }

        if method.starts_with("provider.") {
            if effective_host_id(&pending.host_id) == LOCAL_HOST_ID
                && let Some(Modal::NewAgent(modal)) = &mut self.modal
                && modal.fork.is_none()
            {
                modal.providers_loading = false;
                modal.models_loading = false;
                if method == "provider.available.list.request" {
                    modal.providers_refreshing = false;
                } else if method == "provider.models.list.request" {
                    modal.models_refreshing = false;
                } else {
                    modal.providers_refreshing = false;
                    modal.models_refreshing = false;
                }
                if modal.providers.is_empty() && modal.models.is_empty() {
                    modal.error = Some(error.to_owned());
                } else if modal.models.is_empty() {
                    modal.models_error = Some(error.to_owned());
                }
            }
            if let Some(Modal::NewAgent(modal)) = &mut self.modal
                && let Some(fork) = &modal.fork
                && effective_host_id(&fork.host_id) == effective_host_id(&pending.host_id)
                && method == "provider.models.list.request"
                && modal.models_loading
            {
                modal.models_loading = false;
                modal.models_error = Some(error.to_owned());
            }
            self.handle_schedule_provider_error(&pending.host_id, error);
            self.handle_bot_provider_error(&pending.host_id, &method, error);
            self.handle_bot_agent_config_provider_error(&pending.host_id, &method, error);
        }
        if SCHEDULE_METHODS.contains(&method.as_str()) && !quota_resume_request {
            self.handle_schedule_rpc_error(&pending.host_id, &method, error);
        }
        self.handle_history_rpc_error(&pending.host_id, &method, error);
        if method == crate::command_center::DIRECTORY_SUGGESTIONS_METHOD {
            if matches!(
                pending.kind,
                RequestKind::NewWorkspaceDirectorySuggestions { .. }
            ) {
                self.on_new_workspace_directory_suggestions_error(&pending.host_id, error, context);
            } else if matches!(pending.kind, RequestKind::CommandCenterFileSearch { .. }) {
                self.on_directory_suggestions_error(&pending.host_id, error.to_owned(), context);
            } else if matches!(pending.kind, RequestKind::ComposerFileSearch { .. }) {
                self.on_composer_directory_suggestions_error(
                    &pending.host_id,
                    error.to_owned(),
                    context,
                );
            } else if matches!(self.modal, Some(Modal::NewWorkspace(_))) {
                self.on_new_workspace_directory_suggestions_error(&pending.host_id, error, context);
            } else if matches!(self.modal, Some(Modal::CommandCenter(_))) {
                self.on_directory_suggestions_error(&pending.host_id, error.to_owned(), context);
            } else {
                self.on_composer_directory_suggestions_error(
                    &pending.host_id,
                    error.to_owned(),
                    context,
                );
            }
        }
        if crate::autocomplete::is_agent_commands_list_method(&method) {
            self.on_agent_commands_list_error(&pending.host_id, code, error.to_owned());
        }
        if method.starts_with("bot.") {
            actions.extend(self.handle_bot_rpc_error(
                &pending.host_id,
                &method,
                code,
                message,
                error,
                context,
            ));
        }
        if matches!(
            method.as_str(),
            "agent.cancel.request"
                | "agent.archive.request"
                | crate::task_board::AGENT_ATTENTION_CLEAR_METHOD
        ) {
            self.handle_task_board_rpc_error(&method, error);
        }
        let host_settings_error = crate::state::settings::host::is_host_config_method(&method);
        if host_settings_error {
            actions.extend(crate::state::settings::host::handle_rpc_error(
                self,
                &method,
                error,
                code,
                message,
                &pending.host_id,
                &pending.kind,
            ));
        }
        let provider_settings_usage = crate::state::settings::providers::is_settings_usage_kind(
            Some(&pending.kind),
        );
        let provider_catalog =
            crate::state::settings::providers::is_settings_catalog_kind(&pending.kind);
        let provider_settings_error = crate::state::settings::providers::is_provider_settings_result_method(&method)
            || provider_settings_usage
            || provider_catalog;
        if crate::state::settings::providers::is_provider_settings_result_method(&method)
            || provider_settings_usage
        {
            actions.extend(crate::state::settings::providers::handle_rpc_error(
                self,
                &method,
                error,
                code,
                message,
                &pending.host_id,
                &pending.kind,
            ));
        }
        if provider_catalog {
            crate::state::settings::providers::handle_catalog_error(
                self,
                &pending.host_id,
                &method,
                &pending.kind,
                error,
                code,
                message,
            );
        }
        if method == usage::USAGE_LIST_METHOD && !provider_settings_usage {
            self.usage.list_loading = false;
            self.usage.list_refreshing = false;
            self.usage.list_inflight = false;
            self.usage.list_error = Some(error.to_owned());
        }
        let mut rerequest_ledger = false;
        if method == usage::USAGE_LEDGER_METHOD
            && !provider_settings_usage
            && let Some(Modal::Usage(modal)) = &mut self.modal
        {
            let inflight = modal.ledger_inflight.take();
            modal.ledger_from = None;
            if inflight.is_some() && inflight != Some(modal.range) {
                rerequest_ledger = true;
            } else {
                modal.ledger_loading = false;
                modal.ledger_error = Some(error.to_owned());
            }
        }
        if rerequest_ledger {
            actions.extend(self.request_usage_ledger_action());
        }
        if method == FILE_UPLOAD_METHOD
            && effective_host_id(&pending.host_id) == LOCAL_HOST_ID
            && self.pending_send.is_some()
        {
            self.fail_pending_send(format!(
                "Attachment upload failed ({error}); draft restored"
            ));
        }
        if !matches!(
            pending.kind,
            RequestKind::BotSessionSnapshot { .. }
                | RequestKind::BotDirectoryConversations { .. }
                | RequestKind::BotDirectoryTickets { .. }
                | RequestKind::FileExplorer { .. }
        ) && !host_settings_error
            && !provider_settings_error
        {
            if matches!(pending.kind, RequestKind::NewAgentCreate { .. }) {
                self.status_message = format!("Create agent failed: {error}");
            } else {
                self.status_message = error.to_owned();
            }
        }
        actions
    }

}

impl AppState {
    pub(crate) fn release_subscription_action(&mut self, id: String) -> Action {
        self.release_subscription_for_host_action(LOCAL_HOST_ID, id)
    }

    pub(crate) fn release_subscription_for_host_action(&mut self, host_id: &str, id: String) -> Action {
        self.issue_host_rpc(
            host_id,
            "subscription.release.request",
            json!({ "subscriptionId": id }),
            RequestKind::Generic,
        )
    }

    pub(crate) fn take_timeline_subscription_action(&mut self, host_hint: Option<&str>) -> Option<Action> {
        let host = host_hint
            .map(|host_id| effective_host_id(host_id).to_owned())
            .or_else(|| self.host_registry.timeline_subscription_host())?;
        let id = {
            let state = self.host_registry.ensure(&host);
            let id = state.timeline_subscription_id.take()?;
            state.timeline_subscription_agent = None;
            id
        };
        Some(self.release_subscription_for_host_action(&host, id))
    }

    pub(crate) fn subscribe_timeline_action(&mut self, agent_id: String) -> Action {
        let host_id = self.host_for_agent(&agent_id);
        self.issue_host_rpc(
            &host_id,
            "agent.timeline.set_subscription.request",
            json!({ "agentIds": [agent_id] }),
            RequestKind::Generic,
        )
    }

    pub(crate) fn fetch_timeline_request(&mut self, agent_id: String, allow_cached: bool) -> Action {
        let host_id = self.host_for_agent(&agent_id);
        let mut params = json!({
            "agentId": agent_id,
            "direction": "tail",
            "limit": 200,
        });
        if allow_cached {
            params["allowCached"] = Value::Bool(true);
        }
        self.issue_host_rpc(
            &host_id,
            "agent.timeline.get.request",
            params,
            RequestKind::Generic,
        )
    }

    pub(crate) fn fetch_timeline_action(&mut self, agent_id: String) -> Action {
        let allow_cached = self.supports_cached_timeline();
        self.fetch_timeline_request(agent_id, allow_cached)
    }

    pub(crate) fn fetch_models_action(&mut self, provider: String) -> Action {
        let kind = RequestKind::ModelCatalogModels {
            provider: provider.clone(),
        };
        self.issue_local_rpc(
            "provider.models.list.request",
            json!({ "provider": provider }),
            kind,
        )
    }

    pub(crate) fn fetch_providers_action(&mut self) -> Action {
        self.issue_local_rpc(
            "provider.available.list.request",
            json!({}),
            RequestKind::ModelCatalogRefresh,
        )
    }

    pub(crate) fn send_message_action(
        &mut self,
        agent_id: String,
        text: String,
        active_turn_behavior: Option<String>,
        images: Vec<Value>,
        attachments: Vec<Value>,
    ) -> Action {
        let host_id = self.host_for_agent(&agent_id);
        let queued = active_turn_behavior.as_deref() == Some("queue");
        let image_count = images.len();
        let attachment_count = attachments.len();
        let message_id = uuid::Uuid::new_v4().to_string();
        let mut params = json!({
            "agentId": agent_id,
            "text": text,
            "messageId": message_id,
        });
        if let Some(behavior) = active_turn_behavior {
            params["activeTurnBehavior"] = json!(behavior);
        }
        if !images.is_empty() {
            params["images"] = json!(images);
        }
        if !attachments.is_empty() {
            params["attachments"] = json!(attachments);
        }
        if queued {
            self.record_local_queued_send(
                &host_id,
                &agent_id,
                &message_id,
                &text,
                image_count,
                attachment_count,
            );
        }
        self.issue_host_rpc(
            &host_id,
            "agent.message.send.request",
            params,
            RequestKind::SendMessage {
                agent_id,
                message_id,
                queued,
            },
        )
    }

    pub(crate) fn resolve_permission_action(&mut self, resolve: PermissionResolve) -> Action {
        let params = permission_resolve_params(
            &resolve.agent_id,
            &resolve.request_id,
            &resolve.behavior,
            resolve.selected_action_id.as_deref(),
            resolve.requesting_agent_id.as_deref(),
            resolve.updated_input.as_ref(),
            resolve.message.as_deref(),
        );
        let kind = RequestKind::ResolvePermission {
            agent_id: resolve.agent_id,
            permission_id: resolve.request_id,
        };
        self.issue_host_rpc(
            &resolve.host_id,
            "agent.permission.resolve.request",
            params,
            kind,
        )
    }

}

impl AppState {
    pub fn on_client_event(&mut self, event: ClientEvent) -> Vec<Action> {
        match event {
            ClientEvent::Connecting {
                host_id,
                url,
                attempt,
            } => {
                if host_id == LOCAL_HOST_ID {
                    self.connection = ConnectionStatus::Connecting;
                    self.status_message = format!("Connecting to {url} (attempt {attempt})…");
                }
                Vec::new()
            }
            ClientEvent::Connected {
                host_id,
                url,
                server_info,
                connection_id,
                negotiated_capabilities,
            } => {
                if host_id != LOCAL_HOST_ID {
                    // Remote host: register it and bootstrap its lists without
                    // touching the local connection status.
                    let remote_server_id = server_info
                        .get("server_id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    if !remote_server_id.is_empty() && remote_server_id == self.local_server_id {
                        // The local daemon reached through the Hub: its
                        // direct connection already lists these records.
                        return Vec::new();
                    }
                    let remote_version = server_info
                        .get("version")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    if let Some(known) = self.hosts.iter_mut().find(|h| h.id == host_id) {
                        if !url.is_empty() {
                            known.label = url;
                        }
                        if known.server_id.is_empty() {
                            known.server_id = remote_server_id;
                        }
                        if let Some(version) = remote_version {
                            known.version = Some(version);
                        }
                    } else {
                        self.hosts.push(HostInfo {
                            id: host_id.clone(),
                            label: url,
                            server_id: remote_server_id,
                            version: remote_version,
                        });
                    }
                    let remote_features = parse_server_features(&server_info);
                    self.host_registry.set_features(&host_id, remote_features);
                    self.clear_bot_catalog_cache_for_host(&host_id);
                    let caps = resolve_host_capabilities(&negotiated_capabilities, &server_info);
                    self.record_schedule_host_capabilities(host_id.clone(), caps);
                    {
                        let host_state = self.host_registry.ensure(&host_id);
                        host_state.workspace_subscription_id = None;
                        host_state.agent_subscription_id = None;
                        host_state.timeline_subscription_id = None;
                        host_state.timeline_subscription_agent = None;
                    }
                    self.bump_directory_rev();
                    let mut actions = vec![
                        self.issue_host_rpc(
                            &host_id,
                            "workspace.list.request",
                            json!({ "subscribe": {} }),
                            RequestKind::Generic,
                        ),
                        self.issue_host_rpc(
                            &host_id,
                            "agent.list.request",
                            json!({ "scope": "active", "subscribe": {} }),
                            RequestKind::Generic,
                        ),
                    ];
                    actions.extend(crate::state::settings::host::on_host_connected(
                        self, &host_id,
                    ));
                    return actions;
                }
                self.url = url;
                let local_features = parse_server_features(&server_info);
                self.host_registry
                    .set_features(LOCAL_HOST_ID, local_features);
                let local_capabilities =
                    resolve_host_capabilities(&negotiated_capabilities, &server_info);
                self.clear_bot_catalog_cache_for_host(LOCAL_HOST_ID);
                self.catalog_providers_fresh = false;
                self.catalog_models_fresh.clear();
                self.pending_cached_model_checks.clear();
                self.record_schedule_host_capabilities(LOCAL_HOST_ID.to_owned(), local_capabilities);
                let version = server_info
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_owned();
                if let Some(local) = self.hosts.iter_mut().find(|host| host.id == LOCAL_HOST_ID)
                {
                    local.version = Some(version.clone());
                }
                let server_id = server_info
                    .get("server_id")
                    .and_then(Value::as_str)
                    .unwrap_or("-");
                if server_id != "-" {
                    self.local_server_id = server_id.to_owned();
                    if let Some(local) = self.hosts.iter_mut().find(|host| host.id == LOCAL_HOST_ID)
                    {
                        local.server_id = server_id.to_owned();
                    }
                    self.bump_directory_rev();
                }
                self.connection = ConnectionStatus::Connected {
                    version: version.clone(),
                };
                self.status_message = format!(
                    "Connected to server {version} ({server_id}, conn {}, {} caps)",
                    short_id(&connection_id),
                    negotiated_capabilities.len()
                );
                {
                    let host_state = self.host_registry.ensure(LOCAL_HOST_ID);
                    host_state.workspace_subscription_id = None;
                    host_state.agent_subscription_id = None;
                    host_state.timeline_subscription_id = None;
                    host_state.timeline_subscription_agent = None;
                }
                let mut actions = vec![
                    self.issue_local_rpc(
                        "workspace.list.request",
                        json!({ "subscribe": {} }),
                        RequestKind::Generic,
                    ),
                    self.issue_local_rpc(
                        "agent.list.request",
                        json!({ "scope": "active", "subscribe": {} }),
                        RequestKind::Generic,
                    ),
                ];
                // Seed the shared quota snapshot for the status-bar indicator.
                self.usage.list_inflight = false;
                self.usage.list_loading = false;
                self.usage.list_refreshing = false;
                self.usage.last_request_tick = None;
                if let Some(action) = self.request_usage_list(false) {
                    actions.push(action);
                }
                if self.supports_method_for_host(LOCAL_HOST_ID, "provider.available.list.request") {
                    actions.push(self.fetch_providers_action());
                }
                let local_file_tabs: Vec<String> = self
                    .file_tabs
                    .values()
                    .filter(|tab| effective_host_id(&tab.host_id) == LOCAL_HOST_ID)
                    .map(|tab| tab.id.clone())
                    .collect();
                for tab_id in local_file_tabs {
                    actions.extend(self.refresh_file_tab(&tab_id));
                }
                if let Some(agent_id) = self.selected_agent.clone()
                    && !is_file_tab_id(&agent_id)
                    && !is_bot_tab_id(&agent_id)
                    && !is_pending_agent_tab_id(&agent_id)
                {
                    actions.push(self.fetch_timeline_action(agent_id.clone()));
                    actions.push(self.subscribe_timeline_action(agent_id));
                }
                actions.extend(crate::state::settings::host::on_host_connected(
                    self, LOCAL_HOST_ID,
                ));
                actions
            }
            ClientEvent::Disconnected { host_id, reason } => {
                let disconnected_host = effective_host_id(&host_id).to_owned();
                let disconnected_message = format!("Host disconnected: {reason}");
                self.on_workspace_directory_host_disconnected(&host_id);
                self.handle_question_host_disconnected(&host_id, &reason);
                self.handle_permission_detail_host_disconnected(&host_id, &reason);
                let pending = self.drain_pending_requests_for_host(&host_id);
                for pending in pending {
                    let _ = self.fail_pending_request(pending, &disconnected_message);
                }
                crate::state::settings::host::on_host_disconnected(self, &host_id);
                self.clear_bot_catalog_cache_for_host(&disconnected_host);
                self.clear_autocomplete_cache_for_host(&host_id);
                self.clear_queued_state_for_host(&disconnected_host);
                if host_id != LOCAL_HOST_ID {
                    // Drop the remote host's records; only reselect when the
                    // user's current workspace/tab belonged to that host.
                    let had_agent = self.selected_agent.is_some();
                    let had_workspace = self.selected_workspace.is_some();
                    self.remove_host_records(&host_id);
                    self.reconcile_question_modal();
                    self.reconcile_permission_detail_modal();
                    self.reconcile_rewind_modal();
                    let selection_removed = (had_agent && self.selected_agent.is_none())
                        || (had_workspace && self.selected_workspace.is_none());
                    if selection_removed {
                        if let Some(workspace_id) = self.selected_workspace.clone() {
                            return self.select_workspace(workspace_id);
                        }
                        if let Some(first) = self.ordered_workspace_ids().first().cloned() {
                            return self.select_workspace(first);
                        }
                    }
                    return Vec::new();
                }
                self.connection = ConnectionStatus::Disconnected {
                    reason: reason.clone(),
                };
                for modal in self.bot_tabs.values_mut() {
                    if effective_host_id(&modal.host_id) == LOCAL_HOST_ID {
                        modal.loading = false;
                        modal.pending = false;
                        modal.tickets.loading = false;
                        modal.tickets.action_pending = false;
                        modal.tickets.detail_loading = false;
                        modal.session_usage = None;
                        modal.session_prompt_suggestion = None;
                        modal.session_pending_permissions.clear();
                    }
                }
                self.sync_synthetic_agents();
                if let Some(dir) = self.bot_directory_mut() {
                    dir.pending.clear();
                    dir.inflight.clear();
                    for entry in &mut dir.rows {
                        entry.activity_pending = 0;
                    }
                    dir.loading = false;
                    dir.loaded = true;
                }
                let display_as = self.usage.display_as;
                self.usage = UsageState {
                    display_as,
                    ..Default::default()
                };
                self.clear_schedule_host_state(LOCAL_HOST_ID);
                self.prune_history_host(LOCAL_HOST_ID);
                self.clear_local_file_subscriptions();
                if self.pending_send.is_some() {
                    // The upload will never be answered; put the draft back.
                    self.fail_pending_send("Disconnected during upload; draft restored".to_owned());
                }
                self.status_message = format!("Disconnected: {reason}");
                Vec::new()
            }
            ClientEvent::RpcResult {
                host_id,
                method,
                request_id,
                result,
            } => {
                let pending = self.take_pending_request(&request_id);
                self.on_rpc_result_for_host_with_context(
                    &method,
                    result,
                    &host_id,
                    pending.as_ref(),
                )
            }
            ClientEvent::RpcError {
                host_id,
                method,
                request_id,
                code,
                message,
            } => {
                let text = format!("{method} failed: {code}: {message}");
                let fallback_request_id = request_id.clone().unwrap_or_default();
                let pending = request_id
                    .as_deref()
                    .and_then(|id| self.take_pending_request(id))
                    .unwrap_or_else(|| {
                        let host_id = effective_host_id(&host_id).to_owned();
                        PendingRequest {
                            request_id: fallback_request_id,
                            host_id,
                            workspace_id: None,
                            agent_id: None,
                            kind: RequestKind::fallback_for_method(
                                &method,
                                &serde_json::Value::Null,
                            ),
                            method: method.clone(),
                        }
                    });
                self.fail_pending_request_with_code(pending, &text, &code, &message)
            }
            ClientEvent::Event {
                host_id,
                method,
                params,
            } => self.on_event_for_host(&method, &params, &host_id),
        }
    }

    #[cfg(test)]
    pub fn on_rpc_result(&mut self, method: &str, result: Value) -> Vec<Action> {
        self.on_rpc_result_for_host(method, result, LOCAL_HOST_ID)
    }

    #[cfg(test)]
    pub fn on_rpc_result_for_host(
        &mut self,
        method: &str,
        result: Value,
        host_id: &str,
    ) -> Vec<Action> {
        self.on_rpc_result_for_host_with_context(method, result, host_id, None)
    }

    pub(crate) fn on_rpc_result_for_host_with_context(
        &mut self,
        method: &str,
        result: Value,
        host_id: &str,
        context: Option<&PendingRequest>,
    ) -> Vec<Action> {
        if self.is_local_duplicate_host(host_id) {
            return Vec::new();
        }
        if crate::state::settings::host::is_host_config_method(method) {
            return crate::state::settings::host::handle_rpc_result(
                self, method, &result, host_id, context,
            );
        }
        if crate::state::settings::providers::is_provider_settings_result_method(method) {
            return crate::state::settings::providers::handle_rpc_result(
                self, method, &result, host_id, context,
            );
        }
        match method {
            crate::fork::AGENT_FORK_CONTEXT_METHOD => {
                self.handle_fork_context_result(host_id, &result)
            }
            "workspace.list.request" => {
                let mut parsed = WorkspaceListResult::from_value(&result);
                for workspace in &mut parsed.entries {
                    workspace.host_id = host_id.to_owned();
                }
                // Replace only this host's slice; other hosts' entries stay.
                self.workspaces
                    .retain(|w| effective_host_id(&w.host_id) != host_id);
                self.workspaces.extend(parsed.entries);
                self.bump_directory_rev();
                if parsed.subscription_id.is_some() {
                    self.host_registry
                        .ensure(host_id)
                        .workspace_subscription_id = parsed.subscription_id;
                }
                if self.selected_workspace.is_none()
                    && let Some(first) = self.ordered_workspace_ids().first().cloned()
                {
                    return self.select_workspace(first);
                }
                Vec::new()
            }
            "agent.list.request" => {
                let previous_selected = self.selected_agent.clone();
                let previous_tab_context = previous_selected.as_deref().map(|id| {
                    let workspace_id = if is_file_tab_id(id) {
                        self.file_tabs.get(id).map(|tab| tab.workspace_id.clone())
                    } else if let Some(workspace_id) = bot_tab_workspace(id) {
                        Some(workspace_id.to_owned())
                    } else {
                        self.agent_by_id(id)
                            .map(|agent| self.agent_workspace_id(agent))
                    };
                    let closed_idx = workspace_id.as_deref().and_then(|workspace_id| {
                        self.tab_agents_in_workspace(workspace_id)
                            .into_iter()
                            .position(|agent| agent.id == id)
                    });
                    (workspace_id, closed_idx)
                });
                let mut parsed = AgentListResult::from_value(&result);
                for agent in &mut parsed.entries {
                    agent.host_id = host_id.to_owned();
                    self.apply_pending_thinking(agent);
                }
                let removed_agents: Vec<String> = self
                    .agents
                    .iter()
                    .filter(|agent| {
                        effective_host_id(&agent.host_id) == host_id
                            && !parsed.entries.iter().any(|entry| entry.id == agent.id)
                    })
                    .map(|agent| agent.id.clone())
                    .collect();
                self.agents
                    .retain(|a| effective_host_id(&a.host_id) != host_id);
                self.agents.extend(parsed.entries);
                for agent_id in &removed_agents {
                    self.pending_thinking.remove(agent_id);
                }
                self.bump_directory_rev();
                self.prune_local_queued_sends(true);
                self.reconcile_queued_messages_modal();
                for agent_id in &removed_agents {
                    self.open_subagent_tabs.remove(agent_id);
                    self.discard_agent_draft(agent_id);
                }
                self.mark_schedule_agents_loaded(host_id);
                if parsed.subscription_id.is_some() {
                    self.host_registry
                        .ensure(host_id)
                        .agent_subscription_id = parsed.subscription_id;
                }
                self.sync_synthetic_agents();
                let mut actions = Vec::new();
                if !self.selected_tab_is_available() {
                    let (workspace_id, closed_idx) = previous_tab_context
                        .unwrap_or((None, None));
                    if let Some(old) = self.selected_agent.clone() {
                        self.discard_agent_draft(&old);
                    }
                    actions.extend(self.select_neighbor_after_removal(
                        workspace_id.as_deref(),
                        closed_idx,
                        true,
                    ));
                }
                self.reconcile_question_modal();
                self.reconcile_permission_detail_modal();
                actions
            }
            "agent.get.request" => {
                if let Some(mut agent) = result
                    .get("agent")
                    .and_then(AgentSnapshot::from_value)
                    .or_else(|| AgentSnapshot::from_value(&result))
                {
                    if agent.host_id.is_empty() {
                        agent.host_id = host_id.to_owned();
                    }
                    let kind_workspace = match context.map(|ctx| &ctx.kind) {
                        Some(RequestKind::BotSessionSnapshot { workspace_id }) => {
                            Some(workspace_id.clone())
                        }
                        _ => None,
                    };
                    let is_hidden_session = kind_workspace.is_some()
                        || self.is_bot_session_agent(&agent.id);
                    if is_hidden_session {
                        let target_workspace = kind_workspace.or_else(|| {
                            self.bot_tabs
                                .iter()
                                .find(|(_, modal)| {
                                    modal
                                        .conversation
                                        .as_ref()
                                        .and_then(|conversation| {
                                            conversation.session_agent_id.as_deref()
                                        })
                                        == Some(agent.id.as_str())
                                })
                                .map(|(workspace_id, _)| workspace_id.clone())
                        });
                        if let Some(workspace_id) = target_workspace
                            && let Some(modal) = self.bot_tabs.get_mut(&workspace_id)
                            && modal
                                .conversation
                                .as_ref()
                                .and_then(|conversation| conversation.session_agent_id.as_deref())
                                == Some(agent.id.as_str())
                        {
                            modal.session_usage = agent.last_usage.clone();
                            modal.session_prompt_suggestion = agent.prompt_suggestion.clone();
                            modal.session_pending_permissions =
                                agent.pending_permissions.clone();
                        }
                        self.sync_synthetic_agents();
                    } else {
                        self.upsert_agent(agent);
                    }
                }
                self.reconcile_question_modal();
                self.reconcile_permission_detail_modal();
                Vec::new()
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
                let needs_refresh = page.history_needs_refresh == Some(true);
                if let Some(mut agent) = page.agent.clone()
                    && !self.is_bot_session_agent(&agent.id)
                {
                    if agent.host_id.is_empty() {
                        agent.host_id = host_id.to_owned();
                    }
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
                let mut actions = Vec::new();
                if needs_refresh {
                    actions.push(self.fetch_timeline_request(agent_id, false));
                }
                actions
            }
            "agent.timeline.set_subscription.request" => {
                let state = self.host_registry.ensure(host_id);
                if let Some(id) = result.get("subscriptionId").and_then(Value::as_str) {
                    state.timeline_subscription_id = Some(id.to_owned());
                }
                if let Some(first) = result
                    .get("agentIds")
                    .and_then(Value::as_array)
                    .and_then(|ids| ids.first())
                    .and_then(Value::as_str)
                {
                    state.timeline_subscription_agent = Some(first.to_owned());
                }
                Vec::new()
            }
            "provider.available.list.request" => {
                let parsed = ProvidersResult::from_value(&result);
                let local = effective_host_id(host_id) == LOCAL_HOST_ID;
                let is_catalog_refresh = matches!(
                    context.map(|pending| &pending.kind),
                    Some(RequestKind::ModelCatalogRefresh)
                );
                if local {
                    self.catalog_providers_fresh = true;
                    if !parsed.providers.is_empty() {
                        let changed =
                            self.provider_list_cache.as_deref() != Some(parsed.providers.as_slice());
                        self.provider_list_cache = Some(parsed.providers.clone());
                        if changed {
                            self.persist_model_catalog_cache();
                        }
                    }
                }
                let mut actions: Vec<Action> = Vec::new();
                let mut new_agent_open_non_fork = false;
                if local
                    && let Some(Modal::NewAgent(modal)) = &mut self.modal
                    && modal.fork.is_none()
                {
                    new_agent_open_non_fork = true;
                    let had_cached_providers = !modal.providers.is_empty();
                    let prev_provider = modal.desired_provider.clone();
                    modal.set_providers(parsed.providers.clone(), &self.provider_models_cache);
                    modal.providers_refreshing = false;
                    if had_cached_providers
                        && !prev_provider.is_empty()
                        && !parsed
                            .providers
                            .iter()
                            .any(|p| p.provider == prev_provider && p.available)
                    {
                        modal.error = Some(format!(
                            "缓存中的 Provider {prev_provider} 已不可用或不存在"
                        ));
                    }
                    if !modal.models.is_empty()
                        && parsed
                            .providers
                            .iter()
                            .any(|p| p.provider == modal.desired_provider && p.available)
                    {
                        modal.models_refreshing = true;
                    }
                }
                if local
                    && (new_agent_open_non_fork
                        || is_catalog_refresh
                        || !self.pending_cached_model_checks.is_empty())
                {
                    // Background-refresh models for every available provider
                    // so global search, disk cache, and post-submit checks
                    // stay fresh; cached lists remain visible until replaced.
                    let providers_to_fetch: Vec<String> = parsed
                        .providers
                        .iter()
                        .filter(|provider| provider.available)
                        .map(|provider| provider.provider.clone())
                        .collect();
                    for provider in providers_to_fetch {
                        if actions.iter().any(|action| {
                            action.rpc_method() == Some("provider.models.list.request")
                                && action
                                    .rpc_params()
                                    .and_then(|params| params.get("provider"))
                                    .and_then(Value::as_str)
                                    == Some(provider.as_str())
                        }) {
                            continue;
                        }
                        actions.push(self.fetch_models_action(provider));
                    }
                }
                if local {
                    let mut missing_provider: Option<String> = None;
                    let mut remaining =
                        Vec::with_capacity(self.pending_cached_model_checks.len());
                    for mut check in std::mem::take(&mut self.pending_cached_model_checks) {
                        let available = parsed
                            .providers
                            .iter()
                            .any(|p| p.provider == check.provider && p.available);
                        if !available {
                            missing_provider = Some(check.provider);
                            continue;
                        }
                        check.provider_checked = true;
                        if check.model.is_some() {
                            remaining.push(check);
                        }
                    }
                    self.pending_cached_model_checks = remaining;
                    if let Some(provider) = missing_provider {
                        self.status_message = format!(
                            "提示：所选 Provider {provider} 在最新列表中已缺失或不可用"
                        );
                    }
                }
                actions.extend(self.apply_bot_provider_list(host_id, &parsed.providers));
                actions.extend(self.apply_bot_agent_config_providers(host_id, &parsed.providers));
                actions.extend(self.apply_schedule_provider_list(host_id, parsed.providers.clone()));
                if matches!(
                    context.map(|pending| &pending.kind),
                    Some(RequestKind::SettingsProviderCatalogList)
                ) {
                    actions.extend(
                        crate::state::settings::providers::on_catalog_providers_result(
                            self,
                            host_id,
                            &parsed.providers,
                        ),
                    );
                }
                actions
            }
            "provider.models.list.request" => {
                let parsed = ModelsResult::from_value(&result);
                let local = effective_host_id(host_id) == LOCAL_HOST_ID;
                if local && parsed.error.is_none() && !parsed.provider.is_empty() {
                    let changed =
                        self.provider_models_cache.get(&parsed.provider) != Some(&parsed.models);
                    self.provider_models_cache
                        .insert(parsed.provider.clone(), parsed.models.clone());
                    self.catalog_models_fresh.insert(parsed.provider.clone());
                    if changed {
                        self.persist_model_catalog_cache();
                    }
                    let mut missing_model: Option<(String, String)> = None;
                    let mut remaining =
                        Vec::with_capacity(self.pending_cached_model_checks.len());
                    for check in std::mem::take(&mut self.pending_cached_model_checks) {
                        if check.provider == parsed.provider {
                            if let Some(model_id) = check.model
                                && !parsed.models.iter().any(|m| m.id == model_id)
                            {
                                missing_model = Some((check.provider, model_id));
                            }
                            continue;
                        }
                        remaining.push(check);
                    }
                    self.pending_cached_model_checks = remaining;
                    if let Some((provider, model_id)) = missing_model {
                        self.status_message = format!(
                            "提示：所选模型 {provider}/{model_id} 在最新模型列表中已缺失"
                        );
                    }
                }
                let picker_agent_model = match &self.modal {
                    Some(Modal::Picker(picker)) => self
                        .agent_by_id(&picker.agent_id)
                        .and_then(|a| a.model.clone())
                        .or_else(|| {
                            if is_bot_tab_id(&picker.agent_id) {
                                bot_tab_workspace(&picker.agent_id)
                                    .and_then(|ws| self.bot_tabs.get(ws))
                                    .and_then(|modal| modal.bot.as_ref())
                                    .and_then(|bot| bot.execution.model.clone())
                            } else {
                                None
                            }
                        }),
                    _ => None,
                };
                let picker_host_matches = match &self.modal {
                    Some(Modal::Picker(picker)) => {
                        let picker_host = if is_bot_tab_id(&picker.agent_id) {
                            bot_tab_workspace(&picker.agent_id)
                                .and_then(|ws| self.bot_tabs.get(ws))
                                .map(|modal| effective_host_id(&modal.host_id).to_owned())
                                .unwrap_or_else(|| LOCAL_HOST_ID.to_owned())
                        } else {
                            effective_host_id(&self.host_for_agent(&picker.agent_id)).to_owned()
                        };
                        picker_host == effective_host_id(host_id)
                            && picker.provider == parsed.provider
                    }
                    _ => false,
                };
                let picker_is_bot = matches!(
                    &self.modal,
                    Some(Modal::Picker(picker)) if is_bot_tab_id(&picker.agent_id)
                );
                self.apply_schedule_models_result(host_id, &parsed);
                self.apply_bot_models_result(host_id, &parsed);
                if matches!(
                    context.map(|pending| &pending.kind),
                    Some(RequestKind::SettingsProviderCatalogModels { .. })
                ) {
                    crate::state::settings::providers::on_catalog_models_result(
                        self, host_id, &parsed,
                    );
                }
                let bot_agent_actions = self.apply_bot_agent_config_models(host_id, &parsed);
                match &mut self.modal {
                    Some(Modal::NewAgent(modal)) if modal.fork.is_some() => {
                        let fork_host = modal
                            .fork
                            .as_ref()
                            .map(|fork| effective_host_id(&fork.host_id).to_owned())
                            .unwrap_or_else(|| LOCAL_HOST_ID.to_owned());
                        let is_current = match modal.selected_provider() {
                            Some(provider) => provider.provider == parsed.provider,
                            None => modal.desired_provider == parsed.provider,
                        };
                        if fork_host == effective_host_id(host_id) && is_current {
                            modal.models_loading = false;
                            if let Some(error) = parsed.error {
                                if modal.models.is_empty() {
                                    modal.models_error = Some(error);
                                    modal.model_idx = 0;
                                }
                            } else {
                                modal.models_error = None;
                                modal.models = parsed.models;
                                modal.model_idx = modal
                                    .models
                                    .iter()
                                    .position(|m| m.id == modal.desired_model)
                                    .unwrap_or(0);
                                if let Some(model) = modal.models.get(modal.model_idx) {
                                    modal.desired_model = model.id.clone();
                                }
                            }
                        }
                    }
                    Some(Modal::NewAgent(modal)) if local && modal.fork.is_none() => {
                        let is_current = match modal.selected_provider() {
                            Some(provider) => provider.provider == parsed.provider,
                            None => modal.desired_provider == parsed.provider,
                        };
                        if is_current {
                            modal.models_loading = false;
                            modal.models_refreshing = false;
                            if let Some(error) = parsed.error {
                                // A failed background refresh keeps the
                                // cached list visible; only surface the error
                                // when there is no cached data to show.
                                if modal.models.is_empty() {
                                    modal.models_error = Some(error);
                                    modal.model_idx = 0;
                                }
                            } else {
                                let had_models = !modal.models.is_empty();
                                let prev_model = modal.desired_model.clone();
                                let missing_cached_model = had_models
                                    && !prev_model.is_empty()
                                    && !parsed.models.iter().any(|m| m.id == prev_model);
                                modal.models = parsed.models;
                                modal.model_idx = modal
                                    .models
                                    .iter()
                                    .position(|m| m.id == modal.desired_model)
                                    .unwrap_or(0);
                                if let Some(model) = modal.models.get(modal.model_idx) {
                                    modal.desired_model = model.id.clone();
                                }
                                modal.models_error = missing_cached_model.then(|| {
                                    format!("缓存中的模型 {prev_model} 已不存在，请重新选择")
                                });
                            }
                        }
                    }
                    Some(Modal::Picker(picker))
                        if picker_host_matches
                            && matches!(&picker.kind, PickerKind::Model | PickerKind::Thinking) =>
                    {
                        picker.loading = false;
                        if let Some(error) = parsed.error {
                            picker.error = Some(error);
                        } else {
                            let options = match &picker.kind {
                                PickerKind::Model => parsed
                                    .models
                                    .iter()
                                    .map(|m| SelectOption {
                                        id: m.id.clone(),
                                        label: m.label.clone(),
                                    })
                                    .collect(),
                                PickerKind::Thinking if picker_is_bot => {
                                    bot_thinking_options_for_model(
                                        &parsed.models,
                                        picker_agent_model.as_deref(),
                                    )
                                }
                                PickerKind::Thinking => thinking_options_for_model(
                                    &parsed.models,
                                    picker_agent_model.as_deref(),
                                ),
                                _ => picker.options.clone(),
                            };
                            picker.options = options;
                            picker.select_current_if_present();
                        }
                    }
                    _ => {}
                }
                bot_agent_actions
            }
            PROVIDER_MODES_LIST_METHOD => {
                let parsed = ModesResult::from_value(&result);
                self.apply_bot_agent_config_modes(host_id, &parsed)
            }
            PROVIDER_FEATURES_LIST_METHOD => {
                let parsed = FeaturesResult::from_value(&result);
                self.apply_bot_agent_config_features(host_id, &parsed);
                Vec::new()
            }
            "agent.update.request" => {
                let accepted = result
                    .get("accepted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if accepted {
                    let renamed = match &self.modal {
                        Some(Modal::RenameAgent(modal)) => {
                            Some((modal.agent_id.clone(), modal.name.text().trim().to_owned()))
                        }
                        _ => None,
                    };
                    let mut agent_renamed = false;
                    if let Some((agent_id, name)) = renamed.filter(|(_, name)| !name.is_empty())
                        && let Some(agent) = self.agents.iter_mut().find(|a| a.id == agent_id)
                    {
                        agent.title = Some(name);
                        agent_renamed = true;
                    }
                    if agent_renamed {
                        self.bump_directory_rev();
                    }
                    if matches!(self.modal, Some(Modal::RenameAgent(_))) {
                        self.modal = None;
                    }
                    self.status_message = "Tab renamed".to_owned();
                } else {
                    let error = result
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("rename rejected")
                        .to_owned();
                    if let Some(Modal::RenameAgent(modal)) = &mut self.modal {
                        modal.pending = false;
                        modal.error = Some(error);
                    }
                    self.status_message = "Rename failed".to_owned();
                }
                Vec::new()
            }
            "workspace.title.set.request" => {
                let accepted = result
                    .get("accepted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let error = result
                    .get("error")
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty())
                    .map(str::to_owned);
                if accepted && error.is_none() {
                    let renamed = match &self.modal {
                        Some(Modal::RenameWorkspace(modal)) => Some((
                            modal.workspace_id.clone(),
                            modal.name.text().trim().to_owned(),
                        )),
                        _ => None,
                    };
                    let mut workspace_renamed = false;
                    if let Some((workspace_id, name)) = renamed.filter(|(_, name)| !name.is_empty())
                        && let Some(workspace) =
                            self.workspaces.iter_mut().find(|w| w.id == workspace_id)
                    {
                        workspace.title = Some(name);
                        workspace_renamed = true;
                    }
                    if workspace_renamed {
                        self.bump_directory_rev();
                    }
                    if matches!(self.modal, Some(Modal::RenameWorkspace(_))) {
                        self.modal = None;
                    }
                    self.status_message = "Workspace renamed".to_owned();
                } else {
                    let error = error.unwrap_or_else(|| "rename rejected".to_owned());
                    if let Some(Modal::RenameWorkspace(modal)) = &mut self.modal {
                        modal.pending = false;
                        modal.error = Some(error);
                    }
                    self.status_message = "Rename failed".to_owned();
                }
                Vec::new()
            }
            "agent.model.set.request"
            | "agent.thinking.set.request"
            | "agent.mode.set.request"
            | crate::client::protocol::AGENT_CONFIG_APPLY_METHOD => {
                let error = result
                    .get("error")
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty())
                    .map(str::to_owned);
                let rejected = result.get("accepted").and_then(Value::as_bool) == Some(false)
                    || error.is_some();
                if let Some(agent) = result.get("agent").and_then(AgentSnapshot::from_value) {
                    self.upsert_agent(agent);
                }
                if method == "agent.thinking.set.request" {
                    self.settle_pending_thinking(context, !rejected);
                    self.status_message = if rejected {
                        error.unwrap_or_else(|| "Thinking update failed".to_owned())
                    } else {
                        "Thinking updated".to_owned()
                    };
                    return Vec::new();
                }
                if method == crate::client::protocol::AGENT_CONFIG_APPLY_METHOD {
                    self.settle_pending_thinking(context, !rejected);
                    self.status_message = if rejected {
                        error.unwrap_or_else(|| "Model update failed".to_owned())
                    } else {
                        "Model updated".to_owned()
                    };
                    return Vec::new();
                }
                self.status_message = match method {
                    "agent.model.set.request" => "Model updated".to_owned(),
                    _ => "Mode updated".to_owned(),
                };
                Vec::new()
            }
            "workspace.create.request" => {
                let mut actions = Vec::new();
                let error = result
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if let Some(error) = error {
                    if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
                        modal.pending = false;
                        modal.error = Some(error.clone());
                        modal.idempotency_key = uuid::Uuid::new_v4().to_string();
                    }
                    self.status_message = format!("Create workspace failed: {error}");
                    return actions;
                }
                let Some(mut workspace) = result.get("workspace").and_then(Workspace::from_value)
                else {
                    if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
                        modal.pending = false;
                        modal.error = Some("Workspace was not returned".to_owned());
                        modal.idempotency_key = uuid::Uuid::new_v4().to_string();
                    }
                    self.status_message = "Create workspace failed: empty response".to_owned();
                    return actions;
                };
                workspace.host_id = host_id.to_owned();
                let workspace_id = workspace.id.clone();
                let workspace_name = workspace.display_name().to_owned();
                if let Some(existing) = self
                    .workspaces
                    .iter_mut()
                    .find(|existing| existing.id == workspace_id)
                {
                    *existing = workspace;
                } else {
                    self.workspaces.push(workspace);
                }
                self.bump_directory_rev();
                if matches!(self.modal, Some(Modal::NewWorkspace(_))) {
                    self.modal = None;
                }
                self.mode = InputMode::Normal;
                self.status_message = format!("Created workspace {workspace_name}");
                actions.extend(self.select_workspace(workspace_id));
                actions
            }
            "workspace.archive.request" => {
                let mut actions = Vec::new();
                let workspace_id = result
                    .get("workspaceId")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let archived = result
                    .get("archivedAt")
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.is_empty());
                let error = result
                    .get("error")
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty())
                    .map(str::to_owned);
                if let Some(error) = error {
                    if let Some(Modal::ArchiveWorkspace(modal)) = &mut self.modal {
                        modal.pending = false;
                        modal.error = Some(error.clone());
                    }
                    self.status_message = format!("Archive workspace failed: {error}");
                    return actions;
                }
                if !archived {
                    if let Some(Modal::ArchiveWorkspace(modal)) = &mut self.modal {
                        modal.pending = false;
                        modal.error = Some("Workspace was not archived".to_owned());
                    }
                    self.status_message = "Archive workspace failed: not archived".to_owned();
                    return actions;
                }
                let Some(workspace_id) = workspace_id else {
                    if let Some(Modal::ArchiveWorkspace(modal)) = &mut self.modal {
                        modal.pending = false;
                        modal.error = Some("Workspace was not returned".to_owned());
                    }
                    self.status_message = "Archive workspace failed: empty response".to_owned();
                    return actions;
                };
                if matches!(self.modal, Some(Modal::ArchiveWorkspace(_))) {
                    self.modal = None;
                }
                actions.extend(self.remove_workspace_and_reselect(&workspace_id));
                self.status_message = "Workspace archived".to_owned();
                actions
            }
            crate::rewind::AGENT_REWIND_METHOD => {
                let mut actions = Vec::new();
                if let Err(err) = crate::rewind::parse_rewind_response(&result) {
                    if let Some(Modal::Rewind(modal)) = &mut self.modal {
                        modal.pending = false;
                        modal.error = Some(err.clone());
                    }
                    self.status_message = format!("回退失败: {err}");
                    return actions;
                }
                let modal_info = match self.modal.take() {
                    Some(Modal::Rewind(modal)) => {
                        let mode = modal
                            .selected_mode()
                            .unwrap_or(crate::rewind::RewindMode::Conversation);
                        Some((modal.agent_id, mode, modal.rewound_text))
                    }
                    other => {
                        self.modal = other;
                        None
                    }
                };
                let agent_id = modal_info
                    .as_ref()
                    .map(|(id, _, _)| id.clone())
                    .or_else(|| {
                        result
                            .get("agentId")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    });
                let mode = modal_info
                    .as_ref()
                    .map(|(_, mode, _)| *mode)
                    .unwrap_or(crate::rewind::RewindMode::Conversation);
                let rewound_text = modal_info.map(|(_, _, text)| text).unwrap_or_default();

                if let Some(agent_id) = agent_id {
                    if mode.restores_composer() {
                        if let Some(tl) = self.timelines.get_mut(&agent_id) {
                            tl.epoch = None;
                            tl.entries.clear();
                            tl.revision = tl.revision.wrapping_add(1);
                        }
                        if let Some(view) = self.timeline_views.get_mut(&agent_id) {
                            view.selected_entry = None;
                            view.selected_collapsed = None;
                            view.lines_cache = None;
                            view.follow = true;
                        }
                        let restored =
                            self.restore_rewound_draft_if_empty(&agent_id, &rewound_text);
                        self.status_message = if restored {
                            format!("已{}，原消息已放回草稿", mode.label())
                        } else {
                            format!("已{}", mode.label())
                        };
                    } else {
                        self.status_message = format!("已{}", mode.label());
                    }
                    actions.push(self.fetch_timeline_request(agent_id, false));
                } else {
                    self.status_message = format!("已{}", mode.label());
                }
                actions
            }
            "agent.create.request" => {
                let fork_create = match context {
                    Some(ctx) => ctx.kind == RequestKind::ForkCreate,
                    None => self.pending_fork.as_ref().is_some_and(|pending| {
                        pending.stage == crate::fork::ForkStage::CreatingAgent
                    }),
                };
                if fork_create {
                    return self.handle_fork_create_result(host_id, &result);
                }
                let new_agent_tab = match context.map(|ctx| &ctx.kind) {
                    Some(RequestKind::NewAgentCreate { tab_id }) => {
                        self.pending_new_agent_fallback.retain(|id| id != tab_id);
                        Some(tab_id.clone())
                    }
                    None => self.pending_new_agent_fallback.pop_front(),
                    Some(_) => None,
                };
                if let Some(tab_id) = new_agent_tab {
                    return self.handle_new_agent_create_result(host_id, &result, &tab_id);
                }
                let actions = Vec::new();
                if let Some(agent) = result.get("agent").and_then(AgentSnapshot::from_value) {
                    self.upsert_agent(agent);
                }
                let agent_id = result
                    .get("agentId")
                    .or_else(|| result.get("agent").and_then(|a| a.get("id")))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if let Some(error) = result.get("error").and_then(Value::as_str) {
                    self.status_message = format!("Create agent failed: {error}");
                    return actions;
                }
                if let Some(id) = agent_id {
                    self.status_message = format!("Created agent {}", short_id(&id));
                } else {
                    self.status_message = "Create agent failed: missing agent id".to_owned();
                }
                actions
            }
            "agent.message.send.request" => {
                let send_kind = context.and_then(|ctx| match &ctx.kind {
                    RequestKind::SendMessage { message_id, queued, .. } => {
                        Some((message_id.clone(), *queued))
                    }
                    _ => None,
                });
                let queued = send_kind.as_ref().is_some_and(|(_, queued)| *queued);
                let accepted = result
                    .get("accepted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if accepted {
                    if queued && let Some((message_id, _)) = &send_kind {
                        self.accept_local_queued_send(
                            message_id,
                            result.get("placement").and_then(Value::as_str),
                        );
                    }
                    let agent_id = context.and_then(|ctx| ctx.agent_id.clone()).or_else(|| {
                        result
                            .get("agentId")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    });
                    if let Some(agent_id) = agent_id {
                        self.pending_fork_contexts.remove(&agent_id);
                    }
                    self.status_message = if queued {
                        "Message queued".to_owned()
                    } else {
                        "Message sent".to_owned()
                    };
                } else {
                    if queued && let Some((message_id, _)) = &send_kind {
                        self.remove_local_queued_send(message_id);
                    }
                    let error = result
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("rejected");
                    self.status_message = format!("Send failed: {error}");
                }
                self.prune_local_queued_sends(false);
                self.reconcile_queued_messages_modal();
                Vec::new()
            }
            "agent.cancel.request" => {
                let mut still_running = true;
                if let Some(agent) = result.get("agent").and_then(AgentSnapshot::from_value) {
                    still_running = matches!(agent.status.as_str(), "running" | "initializing");
                    self.upsert_agent(agent);
                }
                if let Some(error) = result.get("error").and_then(Value::as_str) {
                    self.status_message = format!("Cancel failed: {error}");
                } else if still_running {
                    self.status_message = "Cancel requested".to_owned();
                } else {
                    self.status_message = "Agent stopped".to_owned();
                }
                Vec::new()
            }
            "agent.archive.request" => {
                if let Some(actions) = self.handle_history_archive_result(host_id, &result) {
                    return actions;
                }
                let mut actions = Vec::new();
                if let Some(agent_id) = result.get("agentId").and_then(Value::as_str) {
                    actions.extend(self.remove_agent_and_reselect(agent_id));
                }
                self.status_message = "Tab closed".to_owned();
                actions
            }
            "agent.attention.clear.request" => {
                self.handle_task_board_attention_result(host_id, &result);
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
                    self.permission_detail_preserved
                        .remove(&(agent_id, request_id));
                }
                self.reconcile_question_modal();
                self.reconcile_permission_detail_modal();
                self.status_message = "Permission resolved".to_owned();
                Vec::new()
            }
            FILE_UPLOAD_METHOD => {
                if host_id != LOCAL_HOST_ID || self.pending_send.is_none() {
                    return Vec::new();
                }
                let error = result
                    .get("error")
                    .and_then(Value::as_str)
                    .filter(|error| !error.trim().is_empty())
                    .map(str::to_owned);
                let file = result.get("file").filter(|file| file.is_object()).cloned();
                if let Some(error) = error {
                    self.fail_pending_send(format!(
                        "Attachment upload failed: {error}; draft restored"
                    ));
                    return Vec::new();
                }
                let Some(file) = file else {
                    self.fail_pending_send(
                        "Attachment upload failed: empty response; draft restored".to_owned(),
                    );
                    return Vec::new();
                };
                if let Some(pending) = &mut self.pending_send {
                    pending.uploaded.push(file);
                }
                let remaining = self
                    .pending_send
                    .as_ref()
                    .map(|pending| pending.files.len())
                    .unwrap_or(0);
                if remaining == 0 {
                    self.status_message = "Upload complete".to_owned();
                    self.finalize_pending_send()
                } else {
                    self.status_message = "Uploading attachment…".to_owned();
                    self.next_upload_action().into_iter().collect()
                }
            }
            usage::USAGE_LIST_METHOD => {
                if crate::state::settings::providers::is_settings_usage_kind(
                    context.map(|pending| &pending.kind),
                ) {
                    return crate::state::settings::providers::handle_rpc_result(
                        self, method, &result, host_id, context,
                    );
                }
                self.usage.list = Some(UsageListResult::from_value(&result));
                self.usage.list_loading = false;
                self.usage.list_refreshing = false;
                self.usage.list_inflight = false;
                self.usage.list_error = None;
                if matches!(self.modal, Some(Modal::Usage(_))) {
                    self.sync_usage_selection();
                }
                Vec::new()
            }
            usage::USAGE_LEDGER_METHOD => {
                if crate::state::settings::providers::is_settings_usage_kind(
                    context.map(|pending| &pending.kind),
                ) {
                    return crate::state::settings::providers::handle_rpc_result(
                        self, method, &result, host_id, context,
                    );
                }
                let parsed = UsageLedgerSummary::from_value(&result, 0);
                let mut rerequest = false;
                if let Some(Modal::Usage(modal)) = &mut self.modal {
                    let inflight = modal.ledger_inflight.take();
                    let from = modal.ledger_from.take().unwrap_or(0);
                    if inflight == Some(modal.range) {
                        let mut summary = parsed;
                        summary.from = from;
                        modal.ledger = Some(summary);
                        modal.ledger_loading = false;
                        modal.ledger_error = None;
                    } else if modal.supports_ledger {
                        rerequest = true;
                    }
                }
                if rerequest {
                    return self.request_usage_ledger_action().into_iter().collect();
                }
                Vec::new()
            }
            crate::history::AGENT_HISTORY_METHOD => {
                self.handle_history_result(host_id, &result);
                Vec::new()
            }
            crate::client::protocol::AGENT_QUEUE_UPDATE_METHOD => {
                self.handle_queue_update_result(host_id, &result, context);
                Vec::new()
            }
            crate::side_questions::SIDE_QUESTION_ASK_METHOD => {
                self.handle_side_question_ask_result(host_id, &result, context)
            }
            crate::side_questions::SIDE_QUESTION_CANCEL_METHOD => {
                self.handle_side_question_cancel_result(host_id, &result, context)
            }
            crate::side_questions::SIDE_QUESTION_HISTORY_METHOD => {
                self.handle_side_question_history_result(host_id, &result, context);
                Vec::new()
            }
            crate::client::protocol::AGENT_STATISTICS_GET_METHOD => {
                let req_agent_id = context.and_then(|ctx| match &ctx.kind {
                    RequestKind::AgentStatistics { agent_id, .. } => Some(agent_id.as_str()),
                    _ => None,
                });
                if let Some(Modal::ContextUsage(modal)) = &mut self.modal
                    && effective_host_id(&modal.host_id) == effective_host_id(host_id)
                    && match req_agent_id {
                        Some(req_id) => modal.target_agent_id.as_deref() == Some(req_id),
                        None => true,
                    }
                {
                    modal.data =
                        Some(crate::client::protocol::AgentStatistics::from_value(&result));
                    modal.loading = false;
                    modal.error = None;
                }
                Vec::new()
            }
            crate::command_center::DIRECTORY_SUGGESTIONS_METHOD => {
                match context.map(|ctx| &ctx.kind) {
                    Some(RequestKind::CommandCenterFileSearch { .. }) => {
                        self.on_directory_suggestions_result(host_id, result, context);
                    }
                    Some(RequestKind::ComposerFileSearch { .. }) => {
                        self.on_composer_directory_suggestions_result(host_id, result, context);
                    }
                    Some(RequestKind::NewWorkspaceDirectorySuggestions { .. }) => {
                        self.on_new_workspace_directory_suggestions_result(
                            host_id, result, context,
                        );
                    }
                    _ if matches!(self.modal, Some(Modal::NewWorkspace(_))) => {
                        self.on_new_workspace_directory_suggestions_result(
                            host_id, result, context,
                        );
                    }
                    _ if matches!(self.modal, Some(Modal::CommandCenter(_))) => {
                        self.on_directory_suggestions_result(host_id, result, context);
                    }
                    _ => {
                        self.on_composer_directory_suggestions_result(host_id, result, context);
                    }
                }
                Vec::new()
            }
            method if crate::autocomplete::is_agent_commands_list_method(method) => {
                self.on_agent_commands_list_result(host_id, result);
                Vec::new()
            }
            crate::file_tab::FS_EXPLORER_METHOD => {
                self.handle_file_explorer_result(host_id, &result, context);
                Vec::new()
            }
            crate::file_tab::FS_FILE_SUBSCRIBE_METHOD => {
                self.handle_file_subscribe_result(host_id, &result, context)
            }
            crate::file_tab::FS_FILE_UNSUBSCRIBE_METHOD => Vec::new(),
            crate::git_diff::CHECKOUT_STATUS_GET_METHOD => {
                self.handle_checkout_status_result(host_id, &result);
                Vec::new()
            }
            crate::git_diff::CHECKOUT_DIFF_GET_METHOD => {
                self.handle_checkout_diff_result(host_id, &result, context);
                Vec::new()
            }
            crate::history::AGENT_REFRESH_METHOD => {
                self.handle_agent_refresh_result(host_id, &result)
            }
            SCHEDULE_LIST_METHOD => {
                if let Some(RequestKind::QuotaResumeList { workspace_id }) =
                    context.map(|ctx| &ctx.kind)
                {
                    let workspace_id = workspace_id.clone();
                    return self.handle_quota_list_result(host_id, &workspace_id, &result);
                }
                self.handle_schedule_list_result(host_id, &result);
                Vec::new()
            }
            SCHEDULE_INSPECT_METHOD => {
                self.handle_schedule_inspect_result(host_id, &result);
                Vec::new()
            }
            SCHEDULE_LOGS_METHOD => {
                self.handle_schedule_logs_result(host_id, &result);
                Vec::new()
            }
            SCHEDULE_DELETE_METHOD => {
                if let Some(RequestKind::QuotaResumeDelete {
                    failure_id,
                    schedule_id,
                }) = context.map(|ctx| &ctx.kind)
                {
                    let failure_id = failure_id.clone();
                    let schedule_id = schedule_id.clone();
                    return self.handle_quota_delete_result(
                        host_id,
                        &failure_id,
                        &schedule_id,
                        &result,
                    );
                }
                self.handle_schedule_delete_result(host_id, &result);
                Vec::new()
            }
            SCHEDULE_CREATE_METHOD => {
                if let Some(RequestKind::QuotaResumeCreate {
                    workspace_id,
                    failure_id,
                }) = context.map(|ctx| &ctx.kind)
                {
                    let workspace_id = workspace_id.clone();
                    let failure_id = failure_id.clone();
                    return self.handle_quota_create_result(
                        host_id,
                        &workspace_id,
                        &failure_id,
                        &result,
                    );
                }
                self.handle_schedule_mutation_result(host_id, method, &result);
                Vec::new()
            }
            SCHEDULE_UPDATE_METHOD
            | SCHEDULE_PAUSE_METHOD
            | SCHEDULE_RESUME_METHOD
            | SCHEDULE_RUN_ONCE_METHOD => {
                self.handle_schedule_mutation_result(host_id, method, &result);
                Vec::new()
            }
            BOT_GET_METHOD
            | BOT_SETUP_METHOD
            | BOT_UPDATE_METHOD
            | BOT_PERMISSIONS_UPDATE_METHOD
            | BOT_PAUSE_METHOD
            | BOT_RESUME_METHOD
            | BOT_REMOVE_METHOD
            | BOT_CONVERSATION_OPEN_METHOD
            | BOT_CONVERSATION_LIST_METHOD
            | BOT_CONVERSATION_RESET_METHOD
            | BOT_CONTEXT_RESET_METHOD
            | BOT_MESSAGE_SEND_METHOD
            | BOT_HISTORY_GET_METHOD
            | BOT_TURN_GET_METHOD
            | BOT_TURN_CANCEL_METHOD
            | BOT_MEMORY_GET_METHOD
            | BOT_MEMORY_UPDATE_METHOD
            | BOT_CHANNEL_LIST_METHOD
            | BOT_TICKET_LIST_METHOD
            | BOT_TICKET_GET_METHOD
            | BOT_TICKET_UPDATE_METHOD
            | BOT_TICKET_ANSWER_METHOD => {
                self.handle_bot_rpc_result(host_id, method, &result, context)
            }
            _ => Vec::new(),
        }
    }

    #[cfg(test)]
    pub fn on_event(&mut self, method: &str, params: &Value) -> Vec<Action> {
        self.on_event_for_host(method, params, LOCAL_HOST_ID)
    }

    pub fn on_event_for_host(
        &mut self,
        method: &str,
        params: &Value,
        host_id: &str,
    ) -> Vec<Action> {
        if self.is_local_duplicate_host(host_id) {
            return Vec::new();
        }
        if let Some(actions) = self.maybe_refresh_schedules_on_event(method, params) {
            return actions;
        }
        match method {
            crate::state::settings::host::DAEMON_CONFIG_CHANGED_EVENT => {
                crate::state::settings::host::handle_config_changed_event(self, host_id, params)
            }
            crate::state::settings::providers::PROVIDER_SNAPSHOT_UPDATE_EVENT => {
                crate::state::settings::providers::handle_snapshot_update_event(
                    self, host_id, params,
                )
            }
            crate::file_tab::FS_FILE_UPDATE_EVENT => self.handle_file_update_event(host_id, params),
            "workspace.update" => {
                let kind = params
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("upsert");
                if kind == "remove" {
                    if let Some(id) = params.get("id").and_then(Value::as_str) {
                        return self.remove_workspace_and_reselect(id);
                    }
                } else if let Some(mut workspace) =
                    params.get("workspace").and_then(Workspace::from_value)
                {
                    workspace.host_id = host_id.to_owned();
                    if let Some(existing) = self
                        .workspaces
                        .iter_mut()
                        .find(|w| w.id == workspace.id && effective_host_id(&w.host_id) == host_id)
                    {
                        *existing = workspace;
                    } else {
                        self.workspaces.push(workspace);
                    }
                    self.bump_directory_rev();
                }
                Vec::new()
            }
            "agent.update" => self.apply_agent_update(params, host_id),
            "agent_stream"
            | "agent.stream"
            | "agent.timeline.replacement"
            | "agent.timeline.append" => {
                let Some(event) = parse_live_event(method, params) else {
                    return Vec::new();
                };
                let mut actions = Vec::new();
                let mut queue_authoritative = false;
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
                            actions.push(self.fetch_timeline_action(agent_id));
                        }
                    }
                    LiveEvent::Replacement { agent_id, epoch } => {
                        let timeline = self.timelines.entry(agent_id.clone()).or_default();
                        timeline.replace_epoch(epoch.as_deref());
                        let view = self.view_mut(&agent_id);
                        view.selected_entry = None;
                        if self.selected_agent.as_deref() == Some(agent_id.as_str()) {
                            actions.push(self.fetch_timeline_action(agent_id));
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
                        self.reconcile_question_modal();
                        self.reconcile_permission_detail_modal();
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
                    LiveEvent::QueueUpdated { agent_id, queue } => {
                        if let Some(agent) = self.agents.iter_mut().find(|a| a.id == agent_id) {
                            agent.input_queue = Some(queue);
                        }
                        queue_authoritative = true;
                    }
                }
                self.prune_local_queued_sends(queue_authoritative);
                self.reconcile_queued_messages_modal();
                actions
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn apply_agent_update(&mut self, params: &Value, host_id: &str) -> Vec<Action> {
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
                let was_selected = self.selected_agent.as_deref() == Some(id.as_str());
                let previous_tab_context = if was_selected {
                    let workspace_id = self
                        .agent_by_id(&id)
                        .map(|agent| self.agent_workspace_id(agent));
                    let closed_idx = workspace_id.as_deref().and_then(|workspace_id| {
                        self.tab_agents_in_workspace(workspace_id)
                            .into_iter()
                            .position(|agent| agent.id == id)
                    });
                    Some((workspace_id, closed_idx))
                } else {
                    None
                };
                self.agents.retain(|agent| agent.id != id);
                self.pending_thinking.remove(&id);
                self.open_subagent_tabs.remove(&id);
                self.discard_agent_draft(&id);
                self.prune_local_queued_sends(false);
                self.reconcile_queued_messages_modal();
                if was_selected {
                    let (workspace_id, closed_idx) = previous_tab_context.unwrap_or((None, None));
                    let actions = self.select_neighbor_after_removal(
                        workspace_id.as_deref(),
                        closed_idx,
                        true,
                    );
                    self.reconcile_question_modal();
                    self.reconcile_permission_detail_modal();
                    return actions;
                }
            }
            self.reconcile_question_modal();
            self.reconcile_permission_detail_modal();
            return Vec::new();
        }
        let mut actions = Vec::new();
        let agent_value = params.get("agent");
        if let Some(mut agent) = agent_value.and_then(AgentSnapshot::from_value) {
            agent.host_id = host_id.to_owned();
            let opens_tab_by_default = self.is_workspace_root_agent(&agent);
            let agent_id = agent.id.clone();
            self.upsert_agent(agent);
            if self.selected_agent.is_none() && opens_tab_by_default && self.modal.is_none() {
                actions.extend(self.select_agent(agent_id));
            }
        }
        self.reconcile_question_modal();
        self.reconcile_permission_detail_modal();
        actions
    }

    fn apply_pending_thinking(&self, agent: &mut AgentSnapshot) {
        if let Some(pending) = self.pending_thinking.get(&agent.id) {
            agent.thinking = pending.desired.clone();
        }
    }

    fn settle_pending_thinking(
        &mut self,
        context: Option<&PendingRequest>,
        accepted: bool,
    ) -> bool {
        let Some(pending) = context else {
            return false;
        };
        let RequestKind::AgentThinkingSet { agent_id } = &pending.kind else {
            return false;
        };
        if !self
            .pending_thinking
            .get(agent_id)
            .is_some_and(|entry| entry.request_id == pending.request_id)
        {
            return false;
        }
        let Some(entry) = self.pending_thinking.remove(agent_id) else {
            return false;
        };
        if let Some(agent) = self.agents.iter_mut().find(|agent| agent.id == *agent_id) {
            agent.thinking = if accepted {
                entry.desired
            } else {
                entry.previous
            };
        }
        true
    }

    pub(crate) fn upsert_agent(&mut self, mut agent: AgentSnapshot) {
        self.apply_pending_thinking(&mut agent);
        let agent_id = agent.id.clone();
        if let Some(existing) = self.agents.iter_mut().find(|a| a.id == agent.id) {
            if agent.host_id.is_empty() {
                agent.host_id = existing.host_id.clone();
            }
            *existing = agent;
        } else {
            self.agents.push(agent);
        }
        self.prune_local_queued_sends(true);
        self.reconcile_queued_messages_modal();
        self.sync_side_questions_modal_from_agent(&agent_id);
    }

    pub(crate) fn remove_permission(&mut self, agent_id: &str, request_id: &str) {
        let mut matched_ids: Vec<String> = Vec::new();
        for agent in &mut self.agents {
            let matches_agent = agent.id == agent_id
                || (!request_id.is_empty()
                    && agent
                        .pending_permissions
                        .iter()
                        .any(|p| p.id == request_id && p.action_agent_id(&agent.id) == agent_id));
            if !matches_agent {
                continue;
            }
            matched_ids.push(agent.id.clone());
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
        for matched_id in matched_ids {
            if request_id.is_empty() {
                self.question_drafts
                    .retain(|(aid, _), _| aid != &matched_id);
                self.pending_permission_offsets.remove(&matched_id);
            } else {
                self.question_drafts
                    .remove(&(matched_id.clone(), request_id.to_owned()));
                if let Some(agent) = self.agents.iter().find(|a| a.id == matched_id) {
                    if agent.pending_permissions.is_empty() {
                        self.pending_permission_offsets.remove(&matched_id);
                    } else if let Some(offset) =
                        self.pending_permission_offsets.get_mut(&matched_id)
                    {
                        *offset %= agent.pending_permissions.len();
                    }
                }
            }
        }

        // Bot tabs hold pending permissions from the hidden session snapshot and
        // active turns; clear them too so the bar/modals disappear immediately.
        let mut bot_matched_ids: Vec<String> = Vec::new();
        let mut bot_changed = false;
        for (workspace_id, modal) in &mut self.bot_tabs {
            let tab_id = bot_tab_id(workspace_id);
            let session_id = modal
                .conversation
                .as_ref()
                .and_then(|conversation| conversation.session_agent_id.clone());
            let matches_agent = tab_id == agent_id
                || session_id.as_deref() == Some(agent_id);
            let permission_matches = |permission: &PendingPermission| {
                if request_id.is_empty() {
                    matches_agent
                } else {
                    permission.id == request_id
                        && (matches_agent
                            || permission.action_agent_id(&tab_id) == agent_id
                            || session_id.as_deref().is_some_and(|session_id| {
                                permission.action_agent_id(session_id) == agent_id
                            }))
                }
            };
            if request_id.is_empty() {
                if !matches_agent {
                    continue;
                }
            } else {
                let any_match = matches_agent
                    || modal
                        .session_pending_permissions
                        .iter()
                        .any(permission_matches)
                    || modal
                        .turns
                        .iter()
                        .any(|turn| turn.pending_permissions.iter().any(permission_matches));
                if !any_match {
                    continue;
                }
            }
            let before = modal.session_pending_permissions.len()
                + modal
                    .turns
                    .iter()
                    .map(|turn| turn.pending_permissions.len())
                    .sum::<usize>();
            if request_id.is_empty() {
                modal.session_pending_permissions.clear();
                for turn in &mut modal.turns {
                    turn.pending_permissions.clear();
                }
            } else {
                modal
                    .session_pending_permissions
                    .retain(|permission| permission.id != request_id);
                for turn in &mut modal.turns {
                    turn.pending_permissions
                        .retain(|permission| permission.id != request_id);
                }
            }
            let after = modal.session_pending_permissions.len()
                + modal
                    .turns
                    .iter()
                    .map(|turn| turn.pending_permissions.len())
                    .sum::<usize>();
            if after != before {
                bot_changed = true;
            }
            if !bot_matched_ids.contains(&tab_id) {
                bot_matched_ids.push(tab_id);
            }
            if let Some(session_id) = session_id
                && !bot_matched_ids.contains(&session_id)
            {
                bot_matched_ids.push(session_id);
            }
        }
        if bot_changed {
            self.sync_synthetic_agents();
        }
        for matched_id in bot_matched_ids {
            if request_id.is_empty() {
                self.question_drafts
                    .retain(|(aid, _), _| aid != &matched_id);
                self.pending_permission_offsets.remove(&matched_id);
            } else {
                self.question_drafts
                    .remove(&(matched_id.clone(), request_id.to_owned()));
                if let Some(agent) = self.agent_by_id(&matched_id).cloned() {
                    if agent.pending_permissions.is_empty() {
                        self.pending_permission_offsets.remove(&matched_id);
                    } else if let Some(offset) =
                        self.pending_permission_offsets.get_mut(&matched_id)
                    {
                        *offset %= agent.pending_permissions.len();
                    }
                } else {
                    self.pending_permission_offsets.remove(&matched_id);
                }
            }
        }
    }

}

