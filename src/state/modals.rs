use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModalFocus {
    #[default]
    Provider,
    Model,
    Search,
    Prompt,
}

#[derive(Debug, Clone, Default)]
pub struct NewAgentModal {
    pub selector: ModelSelectorState,
    pub models_error: Option<String>,
    pub providers_refreshing: bool,
    pub models_refreshing: bool,
    pub focus: ModalFocus,
    pub prompt: Composer,
    pub error: Option<String>,
    /// Present when this modal is opened for Fork (F / `[F 分叉]`).
    pub fork: Option<crate::fork::ForkDraft>,
    /// Selectable target workspace Ait Agents in fork mode.
    pub fork_agents: Vec<crate::fork::ForkTargetAgent>,
    pub fork_agent_idx: usize,
}

impl Deref for NewAgentModal {
    type Target = ModelSelectorState;

    fn deref(&self) -> &Self::Target {
        &self.selector
    }
}

impl DerefMut for NewAgentModal {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.selector
    }
}

impl NewAgentModal {
    pub fn move_provider(
        &mut self,
        delta: isize,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Option<String> {
        self.models_error = None;
        self.selector.move_provider_by(delta, true, cache)
    }

    pub fn move_provider_page(
        &mut self,
        delta: isize,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Option<String> {
        self.models_error = None;
        self.selector.move_provider_by(delta, false, cache)
    }

    pub fn select_provider(
        &mut self,
        index: usize,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Option<String> {
        if index >= self.providers.len() {
            return None;
        }
        self.focus = ModalFocus::Provider;
        if index == self.provider_idx {
            return None;
        }
        self.models_error = None;
        self.selector.select_provider_index(index, cache)
    }

    pub fn move_model(&mut self, delta: isize) {
        self.selector.move_model_by(delta, true);
    }

    pub fn move_model_page(&mut self, delta: isize) {
        self.selector.move_model_by(delta, false);
    }

    pub fn select_model(&mut self, index: usize) {
        if index < self.models.len() {
            self.focus = ModalFocus::Model;
            self.selector.select_model_index(index);
        }
    }

    pub fn cycle_focus(&mut self, backward: bool) {
        if self.fork.is_some() {
            self.focus = match (self.focus, backward) {
                (ModalFocus::Provider, false) => ModalFocus::Model,
                (ModalFocus::Model, false) => ModalFocus::Search,
                (ModalFocus::Search, false) | (ModalFocus::Prompt, false) => ModalFocus::Provider,
                (ModalFocus::Provider, true) => ModalFocus::Search,
                (ModalFocus::Search, true) => ModalFocus::Model,
                (ModalFocus::Model, true) | (ModalFocus::Prompt, true) => ModalFocus::Provider,
            };
            return;
        }
        self.focus = match (self.focus, backward) {
            (ModalFocus::Provider, false) => ModalFocus::Model,
            (ModalFocus::Model, false) => ModalFocus::Search,
            (ModalFocus::Search, false) => ModalFocus::Prompt,
            (ModalFocus::Prompt, false) => ModalFocus::Provider,
            (ModalFocus::Provider, true) => ModalFocus::Prompt,
            (ModalFocus::Model, true) => ModalFocus::Provider,
            (ModalFocus::Search, true) => ModalFocus::Model,
            (ModalFocus::Prompt, true) => ModalFocus::Search,
        };
    }

    pub fn selected_fork_agent(&self) -> Option<&crate::fork::ForkTargetAgent> {
        self.fork_agents.get(self.fork_agent_idx)
    }

    /// Switch the fork target Ait Agent and reconfigure the shared model
    /// selector for its provider/model, loading cached provider models.
    pub fn select_fork_agent(
        &mut self,
        index: usize,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Option<(String, String)> {
        self.fork.as_ref()?;
        let agent = self.fork_agents.get(index)?.clone();
        self.fork_agent_idx = index;
        self.selector.providers = vec![ProviderInfo {
            provider: agent.provider.clone(),
            available: true,
            error: None,
        }];
        self.selector.provider_idx = 0;
        self.selector.providers_loading = false;
        self.selector.desired_provider = agent.provider.clone();
        self.selector.models = cache.get(&agent.provider).cloned().unwrap_or_default();
        self.selector.model_idx = agent
            .model
            .as_deref()
            .and_then(|id| self.selector.models.iter().position(|model| model.id == id))
            .unwrap_or(0);
        self.selector.desired_model = self
            .selector
            .models
            .get(self.selector.model_idx)
            .map(|model| model.id.clone())
            .or_else(|| agent.model.clone())
            .unwrap_or_default();
        self.selector.models_loading = self.selector.models.is_empty();
        self.selector.clear_search();
        self.models_error = None;
        Some((agent.provider, agent.cwd))
    }

    /// Apply a global search result: switch provider, select its cached model,
    /// and move focus to the Prompt field.
    pub fn choose_global_model(&mut self, provider: &str, model_id: &str, models: Vec<ModelInfo>) {
        if self.selector.choose_global_match(provider, model_id, models) {
            self.models_error = None;
            self.focus = if self.fork.is_some() {
                ModalFocus::Model
            } else {
                ModalFocus::Prompt
            };
        }
    }

    pub fn set_providers(
        &mut self,
        providers: Vec<ProviderInfo>,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Option<String> {
        let selected = self.selector.set_providers_prefer_desired(providers, cache);
        self.models_error = None;
        selected
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerKind {
    Model,
    Thinking,
    Mode,
    Subagent { parent_agent_id: String },
}

#[derive(Debug, Clone)]
pub struct PickerModal {
    pub kind: PickerKind,
    pub agent_id: String,
    pub provider: String,
    pub current_id: Option<String>,
    pub title: String,
    pub options: Vec<SelectOption>,
    pub selected_idx: usize,
    pub loading: bool,
    pub filter: String,
    pub error: Option<String>,
}

impl PickerModal {
    pub fn filtered_indices(&self) -> Vec<usize> {
        let needle = self.filter.trim().to_lowercase();
        if needle.is_empty() {
            return (0..self.options.len()).collect();
        }
        self.options
            .iter()
            .enumerate()
            .filter(|(_, opt)| {
                opt.id.to_lowercase().contains(&needle)
                    || opt.label.to_lowercase().contains(&needle)
            })
            .map(|(idx, _)| idx)
            .collect()
    }

    pub fn move_selection(&mut self, delta: isize) {
        let filtered = self.filtered_indices();
        if filtered.is_empty() {
            self.selected_idx = 0;
            return;
        }
        let len = filtered.len() as isize;
        let current = self.selected_idx.min(filtered.len() - 1) as isize;
        self.selected_idx = (current + delta).rem_euclid(len) as usize;
    }

    /// PageUp/PageDown moves the selection by `delta` and clamps at both ends.
    pub fn move_selection_page(&mut self, delta: isize) {
        let filtered = self.filtered_indices();
        if filtered.is_empty() {
            self.selected_idx = 0;
            return;
        }
        self.selected_idx = page_selection(self.selected_idx, delta, filtered.len());
    }

    pub fn selected_option(&self) -> Option<&SelectOption> {
        let filtered = self.filtered_indices();
        let &orig_idx = filtered.get(self.selected_idx)?;
        self.options.get(orig_idx)
    }

    pub fn select_current_if_present(&mut self) {
        if let Some(current) = self.current_id.as_deref()
            && let Some(pos) = self.options.iter().position(|o| o.id == current)
        {
            self.selected_idx = pos;
        } else {
            self.selected_idx = 0;
        }
    }
}

pub const ONLINE_ENTRY_LABELS: [&str; 4] = ["自动", "中国大陆", "海外", "自定义地址…"];

#[derive(Debug, Clone, Default)]
pub struct OnlineModal {
    pub choice: usize,
    pub manual: bool,
    pub editing_custom: bool,
    pub custom_url: Composer,
    pub callback_url: Composer,
    pub error: Option<String>,
    /// Top line of the online-service body (logged-in host list / long URL).
    pub scroll: u16,
}

#[derive(Debug, Clone, Default)]
pub struct ContextUsageModal {
    pub host_id: String,
    pub target_agent_id: Option<String>,
    pub supported: bool,
    pub loading: bool,
    pub data: Option<crate::client::protocol::AgentStatistics>,
    pub error: Option<String>,
    pub scroll: u16,
}

#[derive(Debug, Clone, Default)]
pub struct UsageModal {
    pub supports_list: bool,
    pub supports_ledger: bool,
    pub range: UsageRange,
    pub ledger: Option<UsageLedgerSummary>,
    pub ledger_loading: bool,
    pub ledger_error: Option<String>,
    pub ledger_inflight: Option<UsageRange>,
    pub ledger_from: Option<i64>,
    pub scroll: u16,
    pub follow_selection: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RenameAgentModal {
    pub agent_id: String,
    pub name: Composer,
    pub error: Option<String>,
    pub pending: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RenameWorkspaceModal {
    pub workspace_id: String,
    pub name: Composer,
    pub error: Option<String>,
    pub pending: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkspaceKind {
    #[default]
    Directory,
    Worktree,
}

impl WorkspaceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Directory => "Directory",
            Self::Worktree => "Worktree",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorktreeAction {
    #[default]
    BranchOff,
    Checkout,
}

impl WorktreeAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::BranchOff => "Branch off",
            Self::Checkout => "Checkout",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkspaceField {
    Host,
    Kind,
    #[default]
    Path,
    Title,
    Action,
    Branch,
    BaseBranch,
}

#[derive(Debug, Clone, Default)]
pub struct NewWorkspaceModal {
    pub kind: WorkspaceKind,
    pub action: WorktreeAction,
    pub field: WorkspaceField,
    /// Hosts offered at open time (local first); the choice routes creation.
    pub hosts: Vec<HostInfo>,
    pub host_idx: usize,
    pub path: Composer,
    pub title: Composer,
    pub branch: Composer,
    pub base_branch: Composer,
    pub error: Option<String>,
    pub pending: bool,
    pub idempotency_key: String,
    /// Directory Path suggestions (Directory kind only).
    pub dir_entries: Vec<WorkspaceDirectorySuggestion>,
    pub dir_selected: usize,
    pub dir_scroll: usize,
    pub dir_visible_rows: usize,
    pub dir_loading: bool,
    pub dir_error: Option<String>,
    pub dir_notice: Option<String>,
    pub dir_generation: u64,
    pub dir_query_key: Option<WorkspaceDirectoryQueryKey>,
    pub dir_last_requested: Option<WorkspaceDirectoryQueryKey>,
    pub dir_inflight: Option<WorkspaceDirectoryInFlight>,
    pub dir_debounce_ticks: Option<u8>,
    /// Prefilled existing directory path on modal open: browse it as a
    /// directory until the user edits Path (instead of matching a partial name).
    pub dir_prefilled_path: Option<String>,
}

impl NewWorkspaceModal {
    pub fn selected_host_id(&self) -> String {
        self.hosts
            .get(self.host_idx)
            .map(|host| host.id.clone())
            .unwrap_or_else(|| LOCAL_HOST_ID.to_owned())
    }

    pub fn selected_host_label(&self) -> String {
        self.hosts
            .get(self.host_idx)
            .map(|host| host.label.clone())
            .unwrap_or_else(|| "Local".to_owned())
    }

    pub fn cycle_host(&mut self, delta: isize) {
        if self.hosts.is_empty() {
            return;
        }
        let len = self.hosts.len() as isize;
        let next = (self.host_idx as isize + delta).rem_euclid(len) as usize;
        if next != self.host_idx {
            self.host_idx = next;
            self.reset_directory_suggestions();
        }
        self.error = None;
    }

    pub fn fields(&self) -> Vec<WorkspaceField> {
        match self.kind {
            WorkspaceKind::Directory => vec![
                WorkspaceField::Host,
                WorkspaceField::Kind,
                WorkspaceField::Path,
                WorkspaceField::Title,
            ],
            WorkspaceKind::Worktree => {
                let mut fields = vec![
                    WorkspaceField::Host,
                    WorkspaceField::Kind,
                    WorkspaceField::Path,
                    WorkspaceField::Action,
                    WorkspaceField::Branch,
                ];
                if self.action == WorktreeAction::BranchOff {
                    fields.push(WorkspaceField::BaseBranch);
                }
                fields.push(WorkspaceField::Title);
                fields
            }
        }
    }

    pub fn cycle_field(&mut self, backward: bool) {
        let fields = self.fields();
        let current = fields
            .iter()
            .position(|field| *field == self.field)
            .unwrap_or(0);
        let next = if backward {
            (current + fields.len() - 1) % fields.len()
        } else {
            (current + 1) % fields.len()
        };
        self.field = fields[next];
        if self.kind == WorkspaceKind::Directory && self.field != WorkspaceField::Path {
            self.dir_debounce_ticks = None;
            if self.dir_inflight.is_none() {
                self.dir_loading = false;
            }
        }
        self.error = None;
    }

    pub fn toggle_kind(&mut self) {
        let next = match self.kind {
            WorkspaceKind::Directory => WorkspaceKind::Worktree,
            WorkspaceKind::Worktree => WorkspaceKind::Directory,
        };
        if next != self.kind {
            self.kind = next;
            self.reset_directory_suggestions();
        }
        if !self.fields().contains(&self.field) {
            self.field = WorkspaceField::Path;
        }
        self.error = None;
    }

    pub fn toggle_action(&mut self) {
        self.action = match self.action {
            WorktreeAction::BranchOff => WorktreeAction::Checkout,
            WorktreeAction::Checkout => WorktreeAction::BranchOff,
        };
        if !self.fields().contains(&self.field) {
            self.field = WorkspaceField::Action;
        }
        self.error = None;
    }

    pub fn active_composer_mut(&mut self) -> &mut Composer {
        match self.field {
            WorkspaceField::Path => &mut self.path,
            WorkspaceField::Title => &mut self.title,
            WorkspaceField::Branch => &mut self.branch,
            WorkspaceField::BaseBranch => &mut self.base_branch,
            WorkspaceField::Host | WorkspaceField::Kind | WorkspaceField::Action => &mut self.path,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ArchiveWorkspaceModal {
    pub workspace_id: String,
    pub title: String,
    pub agent_count: usize,
    pub error: Option<String>,
    pub pending: bool,
}

pub const FILE_UPLOAD_METHOD: &str = "file.upload.request";
/// Same 256MiB cap the web/mobile clients apply before upload.
pub const MAX_ATTACHMENT_BYTES: u64 = 256 * 1024 * 1024;
/// Raw image bytes whose base64 form stays under the 32MiB wire limit.
pub const MAX_IMAGE_ATTACHMENT_BYTES: u64 = 24 * 1024 * 1024;
pub const MAX_DRAFT_ATTACHMENTS: usize = 50;

/// Local-to-this-host file sharing: the modal shows a command for the
/// user's local terminal; whatever lands in `drop_dir` becomes an attachment.
#[derive(Debug, Clone)]
pub struct ShareFileModal {
    pub drop_dir: PathBuf,
    /// Ready-to-paste command for the local terminal (also OSC 52-copied).
    pub command: String,
    /// Generic command when the clipboard does not hold a Finder-copied file.
    pub generic_command: String,
    pub received: Option<DraftAttachment>,
    /// (path, size) seen on the previous poll; a file counts as received
    /// only once its size is stable across polls (transfer finished).
    pub(crate) candidate: Option<(PathBuf, u64)>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Modal {
    Help,
    Settings(Box<crate::state::SettingsModal>),
    NewAgent(NewAgentModal),
    NewWorkspace(NewWorkspaceModal),
    ArchiveWorkspace(ArchiveWorkspaceModal),
    ShareFile(ShareFileModal),
    Picker(PickerModal),
    Online(OnlineModal),
    Usage(UsageModal),
    ContextUsage(ContextUsageModal),
    QueuedMessages(QueuedMessagesModal),
    CommandCenter(Box<CommandCenterModal>),
    RenameAgent(RenameAgentModal),
    RenameWorkspace(RenameWorkspaceModal),
    Question(Box<QuestionModal>),
    PermissionDetail(Box<PermissionDetailModal>),
    Rewind(crate::rewind::RewindModal),
    GitDiff(Box<GitDiffModal>),
    SideQuestions(Box<SideQuestionsModal>),
}

impl AppState {
    pub fn open_archive_workspace_modal(&mut self) -> Vec<Action> {
        let Some(workspace) = self
            .selected_workspace
            .as_deref()
            .filter(|id| *id != OTHER_WORKSPACE_ID)
            .and_then(|id| self.workspaces.iter().find(|ws| ws.id == id).cloned())
        else {
            self.status_message = "No workspace selected to archive".to_owned();
            return Vec::new();
        };
        let agent_count = self.agents_in_workspace(&workspace.id).len();
        self.modal = Some(Modal::ArchiveWorkspace(ArchiveWorkspaceModal {
            workspace_id: workspace.id.clone(),
            title: workspace.display_name().to_owned(),
            agent_count,
            ..Default::default()
        }));
        Vec::new()
    }

    pub fn submit_archive_workspace_modal(&mut self) -> Vec<Action> {
        let Some(Modal::ArchiveWorkspace(modal)) = &self.modal else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let workspace_id = modal.workspace_id.clone();
        if let Some(Modal::ArchiveWorkspace(modal)) = &mut self.modal {
            modal.pending = true;
            modal.error = None;
        }
        self.status_message = "Archiving workspace…".to_owned();
        let host_id = self.host_for_workspace(&workspace_id);
        let kind = RequestKind::ArchiveWorkspace {
            workspace_id: workspace_id.clone(),
        };
        vec![self.issue_host_rpc(
            &host_id,
            "workspace.archive.request",
            json!({ "workspaceId": workspace_id }),
            kind,
        )]
    }

}

impl AppState {
    pub fn open_model_picker(&mut self) -> Vec<Action> {
        if self.is_bot_tab_active() {
            return self.open_bot_model_editor();
        }
        let Some(agent) = self.current_agent().cloned() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if is_pending_agent_tab_id(&agent.id) {
            self.status_message = "Agent 正在启动中，请等待创建完成…".to_owned();
            return Vec::new();
        }
        let cached = self.provider_models_cache.get(&agent.provider).cloned();
        let (options, loading) = match cached {
            Some(models) if !models.is_empty() => (
                models
                    .into_iter()
                    .map(|m| SelectOption {
                        id: m.id,
                        label: m.label,
                    })
                    .collect(),
                false,
            ),
            _ => (Vec::new(), true),
        };
        let mut modal = PickerModal {
            kind: PickerKind::Model,
            agent_id: agent.id.clone(),
            provider: agent.provider.clone(),
            current_id: agent.model.clone(),
            title: format!("Select Model ({})", agent.provider),
            options,
            selected_idx: 0,
            loading,
            filter: String::new(),
            error: None,
        };
        modal.select_current_if_present();
        self.modal = Some(Modal::Picker(modal));
        if loading {
            vec![self.fetch_models_action(agent.provider)]
        } else {
            Vec::new()
        }
    }

    pub fn open_thinking_picker(&mut self) -> Vec<Action> {
        if self.is_bot_tab_active() {
            let Some(modal) = self.active_bot() else {
                self.status_message = "No agent selected".to_owned();
                return Vec::new();
            };
            let Some(bot) = modal.bot.as_ref() else {
                self.status_message = "请先设置 Bot".to_owned();
                return Vec::new();
            };
            let execution = bot.execution.clone();
            let workspace_id = modal.workspace_id.clone();
            let host_id = effective_host_id(&modal.host_id).to_owned();
            let tab_id = bot_tab_id(&workspace_id);
            let cached_models = self
                .bot_catalog_models_for_host(&host_id)
                .get(&execution.provider)
                .cloned()
                .unwrap_or_default();
            let (options, loading) = if !cached_models.is_empty() {
                (
                    bot_thinking_options_for_model(
                        &cached_models,
                        execution.model.as_deref(),
                    ),
                    false,
                )
            } else {
                (Vec::new(), true)
            };
            let mut modal = PickerModal {
                kind: PickerKind::Thinking,
                agent_id: tab_id,
                provider: execution.provider.clone(),
                current_id: execution.thinking.clone(),
                title: format!("Select Thinking ({})", execution.provider),
                options,
                selected_idx: 0,
                loading,
                filter: String::new(),
                error: None,
            };
            modal.select_current_if_present();
            self.modal = Some(Modal::Picker(modal));
            if loading {
                return vec![
                    self.bot_fetch_models_action(&host_id, execution.provider),
                ];
            }
            return Vec::new();
        }
        let Some(agent) = self.current_agent().cloned() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if is_pending_agent_tab_id(&agent.id) {
            self.status_message = "Agent 正在启动中，请等待创建完成…".to_owned();
            return Vec::new();
        }
        let cached = self.provider_models_cache.get(&agent.provider).cloned();
        let (options, loading) = match cached {
            Some(models) if !models.is_empty() => (
                thinking_options_for_model(&models, agent.model.as_deref()),
                false,
            ),
            _ => (Vec::new(), true),
        };
        let mut modal = PickerModal {
            kind: PickerKind::Thinking,
            agent_id: agent.id.clone(),
            provider: agent.provider.clone(),
            current_id: agent.thinking.clone(),
            title: format!("Select Thinking ({})", agent.provider),
            options,
            selected_idx: 0,
            loading,
            filter: String::new(),
            error: None,
        };
        modal.select_current_if_present();
        self.modal = Some(Modal::Picker(modal));
        if loading {
            vec![self.fetch_models_action(agent.provider)]
        } else {
            Vec::new()
        }
    }

    pub fn open_mode_picker(&mut self) -> Vec<Action> {
        if self.is_bot_tab_active() {
            self.status_message =
                "Bot 权限由 Bot 设置管理，不支持切换 provider Mode".to_owned();
            return Vec::new();
        }
        let Some(agent) = self.current_agent().cloned() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if is_pending_agent_tab_id(&agent.id) {
            self.status_message = "Agent 正在启动中，请等待创建完成…".to_owned();
            return Vec::new();
        }
        if agent.available_modes.is_empty() {
            self.status_message = "No modes available for this agent".to_owned();
            return Vec::new();
        }
        let mut modal = PickerModal {
            kind: PickerKind::Mode,
            agent_id: agent.id.clone(),
            provider: agent.provider.clone(),
            current_id: agent.mode_id.clone(),
            title: format!("Select Mode ({})", agent.provider),
            options: agent.available_modes,
            selected_idx: 0,
            loading: false,
            filter: String::new(),
            error: None,
        };
        modal.select_current_if_present();
        self.modal = Some(Modal::Picker(modal));
        Vec::new()
    }

    pub fn confirm_picker_selection(&mut self) -> Vec<Action> {
        let Some(Modal::Picker(picker)) = self.modal.clone() else {
            return Vec::new();
        };
        let Some(option) = picker.selected_option().cloned() else {
            self.modal = None;
            return Vec::new();
        };
        self.modal = None;
        match picker.kind {
            PickerKind::Model => {
                let host_id = self.host_for_agent(&picker.agent_id);
                let previous_thinking = self
                    .pending_thinking
                    .get(&picker.agent_id)
                    .map(|pending| pending.previous.clone())
                    .unwrap_or_else(|| {
                        self.agents
                            .iter()
                            .find(|a| a.id == picker.agent_id)
                            .and_then(|agent| agent.thinking.clone())
                    });
                let current_thinking = self
                    .pending_thinking
                    .get(&picker.agent_id)
                    .map(|pending| pending.desired.clone())
                    .unwrap_or_else(|| {
                        self.agents
                            .iter()
                            .find(|a| a.id == picker.agent_id)
                            .and_then(|agent| agent.thinking.clone())
                    });
                let reset_thinking = if self.supports_method_for_host(
                    &host_id,
                    crate::client::protocol::AGENT_CONFIG_APPLY_METHOD,
                ) && let Some(current) = current_thinking.as_deref()
                    && let Some(target) = self
                        .provider_models_cache
                        .get(&picker.provider)
                        .and_then(|models| models.iter().find(|m| m.id == option.id))
                    && !target
                        .thinking_options
                        .iter()
                        .any(|opt| opt.id == current)
                {
                    let desired = target
                        .default_thinking_option_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|id| {
                            !id.is_empty()
                                && target.thinking_options.iter().any(|opt| opt.id == *id)
                        })
                        .map(str::to_owned);
                    Some(desired)
                } else {
                    None
                };

                self.status_message = format!("Switching model to {}…", option.label);
                if let Some(desired_thinking) = reset_thinking {
                    if let Some(agent) = self.agents.iter_mut().find(|a| a.id == picker.agent_id) {
                        agent.model = Some(option.id.clone());
                        agent.thinking = desired_thinking.clone();
                    }
                    let agent_id = picker.agent_id.clone();
                    let action = self.issue_host_rpc(
                        &host_id,
                        crate::client::protocol::AGENT_CONFIG_APPLY_METHOD,
                        json!({
                            "agentId": agent_id,
                            "config": {
                                "modelId": option.id,
                                "thinkingOptionId": desired_thinking,
                            }
                        }),
                        RequestKind::AgentThinkingSet {
                            agent_id: agent_id.clone(),
                        },
                    );
                    if let Action::Rpc(request) = &action {
                        self.pending_thinking.insert(
                            agent_id,
                            PendingThinking {
                                request_id: request.request_id.clone(),
                                previous: previous_thinking,
                                desired: desired_thinking,
                            },
                        );
                    }
                    vec![action]
                } else {
                    if let Some(agent) = self.agents.iter_mut().find(|a| a.id == picker.agent_id) {
                        agent.model = Some(option.id.clone());
                    }
                    vec![self.issue_host_rpc(
                        &host_id,
                        "agent.model.set.request",
                        json!({ "agentId": picker.agent_id, "modelId": option.id }),
                        RequestKind::Generic,
                    )]
                }
            }
            PickerKind::Thinking => {
                let value = if option.id == "__default__" {
                    None
                } else {
                    Some(option.id.clone())
                };
                if is_bot_tab_id(&picker.agent_id) {
                    let Some(workspace_id) = bot_tab_workspace(&picker.agent_id).map(str::to_owned)
                    else {
                        return Vec::new();
                    };
                    let Some((host_id, execution)) = self.bot_tabs.get_mut(&workspace_id).and_then(
                        |modal| {
                            let host_id = modal.host_id.clone();
                            let bot = modal.bot.as_mut()?;
                            bot.execution.thinking = value.clone();
                            Some((host_id, bot.execution.clone()))
                        },
                    ) else {
                        return Vec::new();
                    };
                    self.status_message =
                        format!("Switching thinking to {}…", option.label);
                    let kind = RequestKind::BotThinkingUpdate {
                        workspace_id: workspace_id.clone(),
                    };
                    let action = self.bot_request_action_kind(
                        &host_id,
                        BOT_UPDATE_METHOD,
                        json!({
                            "workspaceId": workspace_id,
                            "execution": execution.to_value(),
                        }),
                        kind,
                    );
                    self.sync_synthetic_agents();
                    return vec![action];
                }
                let previous_thinking = self
                    .pending_thinking
                    .get(&picker.agent_id)
                    .map(|pending| pending.previous.clone())
                    .unwrap_or_else(|| {
                        self.agents
                            .iter()
                            .find(|a| a.id == picker.agent_id)
                            .and_then(|agent| agent.thinking.clone())
                    });
                if let Some(agent) = self.agents.iter_mut().find(|a| a.id == picker.agent_id) {
                    agent.thinking = value.clone();
                }
                self.status_message = format!("Switching thinking to {}…", option.label);
                let host_id = self.host_for_agent(&picker.agent_id);
                let agent_id = picker.agent_id.clone();
                let action = self.issue_host_rpc(
                    &host_id,
                    "agent.thinking.set.request",
                    json!({ "agentId": agent_id, "thinkingOptionId": value }),
                    RequestKind::AgentThinkingSet {
                        agent_id: agent_id.clone(),
                    },
                );
                if let Action::Rpc(request) = &action {
                    self.pending_thinking.insert(
                        agent_id,
                        PendingThinking {
                            request_id: request.request_id.clone(),
                            previous: previous_thinking,
                            desired: value,
                        },
                    );
                }
                vec![action]
            }
            PickerKind::Mode => {
                if let Some(agent) = self.agents.iter_mut().find(|a| a.id == picker.agent_id) {
                    agent.mode_id = Some(option.id.clone());
                    agent.mode = Some(option.label.clone());
                }
                self.status_message = format!("Switching mode to {}…", option.label);
                let host_id = self.host_for_agent(&picker.agent_id);
                vec![self.issue_host_rpc(
                    &host_id,
                    "agent.mode.set.request",
                    json!({ "agentId": picker.agent_id, "modeId": option.id }),
                    RequestKind::Generic,
                )]
            }
            PickerKind::Subagent { .. } => self.open_subagent(option.id),
        }
    }

}

impl AppState {
    pub fn open_rename_agent_modal(&mut self) -> Vec<Action> {
        if self.is_bot_tab_active() {
            self.status_message = "Bot Tab 不支持重命名".to_owned();
            return Vec::new();
        }
        let Some(agent) = self.current_agent().cloned() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if is_pending_agent_tab_id(&agent.id) {
            self.status_message = "Agent 正在启动中，请等待创建完成…".to_owned();
            return Vec::new();
        }
        let mut name = Composer::default();
        name.set_text(agent.title.as_deref().unwrap_or(""));
        self.modal = Some(Modal::RenameAgent(RenameAgentModal {
            agent_id: agent.id,
            name,
            ..Default::default()
        }));
        Vec::new()
    }

    pub fn submit_rename_agent_modal(&mut self) -> Vec<Action> {
        let Some(Modal::RenameAgent(modal)) = &self.modal else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let name = modal.name.text().trim().to_owned();
        if name.is_empty() {
            if let Some(Modal::RenameAgent(modal)) = &mut self.modal {
                modal.error = Some("Tab name cannot be empty".to_owned());
            }
            return Vec::new();
        }
        let agent_id = modal.agent_id.clone();
        if let Some(Modal::RenameAgent(modal)) = &mut self.modal {
            modal.error = None;
            modal.pending = true;
        }
        self.status_message = format!("Renaming tab to {name}…");
        let kind = RequestKind::RenameAgent {
            agent_id: agent_id.clone(),
        };
        vec![self.issue_local_rpc(
            "agent.update.request",
            json!({ "agentId": agent_id, "name": name }),
            kind,
        )]
    }

    pub fn open_rename_workspace_modal(&mut self) -> Vec<Action> {
        let Some(workspace) = self
            .selected_workspace
            .as_deref()
            .filter(|id| *id != OTHER_WORKSPACE_ID)
            .and_then(|id| self.workspaces.iter().find(|ws| ws.id == id).cloned())
        else {
            self.status_message = "No workspace selected to rename".to_owned();
            return Vec::new();
        };
        let mut name = Composer::default();
        name.set_text(workspace.display_name());
        self.modal = Some(Modal::RenameWorkspace(RenameWorkspaceModal {
            workspace_id: workspace.id,
            name,
            ..Default::default()
        }));
        Vec::new()
    }

    pub fn submit_rename_workspace_modal(&mut self) -> Vec<Action> {
        let Some(Modal::RenameWorkspace(modal)) = &self.modal else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let name = modal.name.text().trim().to_owned();
        if name.is_empty() {
            if let Some(Modal::RenameWorkspace(modal)) = &mut self.modal {
                modal.error = Some("Workspace name cannot be empty".to_owned());
            }
            return Vec::new();
        }
        let workspace_id = modal.workspace_id.clone();
        if let Some(Modal::RenameWorkspace(modal)) = &mut self.modal {
            modal.error = None;
            modal.pending = true;
        }
        let host_id = self.host_for_workspace(&workspace_id);
        self.status_message = format!("Renaming workspace to {name}…");
        let kind = RequestKind::RenameWorkspace {
            workspace_id: workspace_id.clone(),
        };
        vec![self.issue_host_rpc(
            &host_id,
            "workspace.title.set.request",
            json!({ "workspaceId": workspace_id, "title": name }),
            kind,
        )]
    }

    pub fn open_new_workspace_modal(&mut self) -> Vec<Action> {
        let mut modal = NewWorkspaceModal {
            idempotency_key: uuid::Uuid::new_v4().to_string(),
            ..Default::default()
        };
        let path = self
            .current_workspace()
            .map(|workspace| workspace.workspace_directory.clone())
            .filter(|path| !path.trim().is_empty())
            .or_else(|| {
                self.current_agent()
                    .map(|agent| agent.cwd.clone())
                    .filter(|cwd| !cwd.trim().is_empty())
            })
            .unwrap_or_default();
        if !path.is_empty() {
            modal.path.set_text(path.clone());
            modal.dir_prefilled_path = Some(path);
        }
        modal.hosts = self.hosts.clone();
        if modal.hosts.is_empty() {
            modal.hosts.push(HostInfo {
                id: LOCAL_HOST_ID.to_owned(),
                label: "Local".to_owned(),
                server_id: self.local_server_id.clone(),
                version: None,
            });
        }
        // Default to the host owning the currently selected workspace.
        let current_host = self
            .selected_workspace
            .as_deref()
            .map(|workspace_id| self.host_for_workspace(workspace_id));
        modal.host_idx = current_host
            .and_then(|host_id| modal.hosts.iter().position(|host| host.id == host_id))
            .unwrap_or(0);
        self.modal = Some(Modal::NewWorkspace(modal));
        self.mode = InputMode::Normal;
        let _ = self.sync_new_workspace_directory_suggestions();
        Vec::new()
    }

    pub fn submit_new_workspace_modal(&mut self) -> Vec<Action> {
        let Some(Modal::NewWorkspace(modal)) = self.modal.clone() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let path = modal.path.text().trim().to_owned();
        if path.is_empty() {
            let message = match modal.kind {
                WorkspaceKind::Directory => "Enter a directory path",
                WorkspaceKind::Worktree => "Enter a repository path",
            };
            if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
                modal.error = Some(message.to_owned());
            }
            return Vec::new();
        }
        let host_id = modal.selected_host_id();
        if !self.hosts.iter().any(|host| host.id == host_id) {
            if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
                modal.error = Some("Selected host is not online".to_owned());
            }
            return Vec::new();
        }
        let title = modal.title.text().trim().to_owned();
        let mut params = json!({
            "idempotencyKey": modal.idempotency_key,
        });
        if !title.is_empty() {
            params["title"] = json!(title);
        }
        match modal.kind {
            WorkspaceKind::Directory => {
                params["source"] = json!({
                    "kind": "directory",
                    "path": path,
                });
            }
            WorkspaceKind::Worktree => {
                let branch = modal.branch.text().trim().to_owned();
                let base = modal.base_branch.text().trim().to_owned();
                let mut source = json!({
                    "kind": "worktree",
                    "cwd": path,
                });
                match modal.action {
                    WorktreeAction::BranchOff => {
                        source["action"] = json!("branch-off");
                        if !branch.is_empty() {
                            source["branchName"] = json!(branch);
                        }
                        if !base.is_empty() {
                            source["baseBranch"] = json!(base);
                        }
                    }
                    WorktreeAction::Checkout => {
                        if branch.is_empty() {
                            if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
                                modal.error = Some("Enter an existing branch name".to_owned());
                            }
                            return Vec::new();
                        }
                        source["action"] = json!("checkout");
                        source["refName"] = json!(branch);
                    }
                }
                params["source"] = source;
            }
        }
        if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
            modal.pending = true;
            modal.error = None;
            modal.dir_debounce_ticks = None;
        }
        self.status_message = "Creating workspace…".to_owned();
        vec![self.issue_host_rpc(
            &host_id,
            "workspace.create.request",
            params,
            RequestKind::NewWorkspace,
        )]
    }

    pub fn open_new_agent_modal(&mut self) -> Vec<Action> {
        // 默认沿用上次选中的 Agent 的 provider/model；没有当前 Agent 时回退到上次新建选项。
        let selection = self
            .current_agent()
            .map(|agent| (agent.provider.clone(), agent.model.clone()))
            .filter(|(provider, _)| !provider.trim().is_empty())
            .or_else(|| self.last_agent_selection.clone());
        let desired_provider = selection.as_ref().map(|(provider, _)| provider.clone());
        let requested_model = selection.and_then(|(_, model)| model);
        let cached_models = desired_provider
            .as_deref()
            .and_then(|provider| self.provider_models_cache.get(provider).cloned())
            .unwrap_or_default();
        let model_idx = requested_model
            .as_deref()
            .and_then(|id| cached_models.iter().position(|m| m.id == id))
            .unwrap_or(0);
        // 有缓存时按缓存里实际选中的模型提交，避免使用过期 id。
        let desired_model = cached_models
            .get(model_idx)
            .map(|model| model.id.clone())
            .or(requested_model);
        let models_loading = desired_provider.is_some() && cached_models.is_empty();
        let has_cached_providers = self.provider_list_cache.is_some();
        let mut modal = NewAgentModal {
            selector: ModelSelectorState {
                providers_loading: !has_cached_providers,
                desired_provider: desired_provider.unwrap_or_default(),
                desired_model: desired_model.unwrap_or_default(),
                models: cached_models,
                model_idx,
                models_loading,
                ..Default::default()
            },
            providers_refreshing: has_cached_providers,
            // 默认聚焦全局模型搜索：打开即可按名称搜索模型；Tab 进入 Prompt。
            focus: ModalFocus::Search,
            ..Default::default()
        };
        if let Some(providers) = self.provider_list_cache.clone() {
            modal.set_providers(providers, &self.provider_models_cache);
        }
        modal.models_refreshing = !modal.models.is_empty();
        self.modal = Some(Modal::NewAgent(modal));
        // Always refresh providers in the background; the cached list stays
        // on screen until the response replaces it.
        vec![self.fetch_providers_action()]
    }

    pub fn new_agent_move_provider(&mut self, delta: isize) -> Vec<Action> {
        if matches!(&self.modal, Some(Modal::NewAgent(modal)) if modal.fork.is_some()) {
            return self.new_agent_fork_move_agent(delta, false);
        }
        let provider = match &mut self.modal {
            Some(Modal::NewAgent(modal)) => modal.move_provider(delta, &self.provider_models_cache),
            _ => None,
        };
        provider
            .map(|provider| vec![self.fetch_models_action(provider)])
            .unwrap_or_default()
    }

    pub fn new_agent_move_provider_page(&mut self, delta: isize) -> Vec<Action> {
        if matches!(&self.modal, Some(Modal::NewAgent(modal)) if modal.fork.is_some()) {
            return self.new_agent_fork_move_agent(delta, true);
        }
        let provider = match &mut self.modal {
            Some(Modal::NewAgent(modal)) => {
                modal.move_provider_page(delta, &self.provider_models_cache)
            }
            _ => None,
        };
        provider
            .map(|provider| vec![self.fetch_models_action(provider)])
            .unwrap_or_default()
    }

    pub fn new_agent_move_model_page(&mut self, delta: isize) {
        if let Some(Modal::NewAgent(modal)) = &mut self.modal {
            modal.move_model_page(delta);
        }
    }

    pub fn new_agent_select_provider(&mut self, index: usize) -> Vec<Action> {
        if matches!(&self.modal, Some(Modal::NewAgent(modal)) if modal.fork.is_some()) {
            return self.new_agent_fork_select_agent(index);
        }
        let provider = match &mut self.modal {
            Some(Modal::NewAgent(modal)) => {
                modal.select_provider(index, &self.provider_models_cache)
            }
            _ => None,
        };
        provider
            .map(|provider| vec![self.fetch_models_action(provider)])
            .unwrap_or_default()
    }

    pub fn move_new_agent_search(&mut self, delta: isize) {
        if let Some(Modal::NewAgent(modal)) = &mut self.modal {
            let count = modal.global_matches(&self.provider_models_cache).len();
            modal.move_search(delta, count);
        }
    }

    pub fn move_new_agent_search_page(&mut self, delta: isize) {
        if let Some(Modal::NewAgent(modal)) = &mut self.modal {
            let count = modal.global_matches(&self.provider_models_cache).len();
            modal.move_search_page(delta, count);
        }
    }

    /// Choose the highlighted global model search result (across providers).
    /// Returns true when a result was applied to the modal.
    pub fn choose_new_agent_search_match(&mut self) -> bool {
        let selected = match &self.modal {
            Some(Modal::NewAgent(modal)) => {
                let matches = modal.global_matches(&self.provider_models_cache);
                if matches.is_empty() {
                    None
                } else {
                    let idx = modal.search_idx.min(matches.len() - 1);
                    matches.get(idx).cloned()
                }
            }
            _ => None,
        };
        let Some((provider, model)) = selected else {
            return false;
        };
        let models = self
            .provider_models_cache
            .get(&provider)
            .cloned()
            .unwrap_or_default();
        if let Some(Modal::NewAgent(modal)) = &mut self.modal {
            modal.choose_global_model(&provider, &model.id, models);
            true
        } else {
            false
        }
    }

}

impl AppState {
    pub fn submit_new_agent_modal(&mut self) -> Vec<Action> {
        if matches!(&self.modal, Some(Modal::NewAgent(modal)) if modal.fork.is_some()) {
            return self.submit_fork_new_agent_modal();
        }
        let Some(Modal::NewAgent(modal)) = &self.modal else {
            return Vec::new();
        };
        let selected_provider = modal
            .selected_provider()
            .map(|provider| (provider.provider.clone(), provider.available));
        let desired_provider = modal.desired_provider.clone();
        let provider_name = match selected_provider {
            Some((name, true)) => name,
            Some((name, false)) => {
                if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                    modal.error = Some(format!("Provider {name} is unavailable"));
                }
                return Vec::new();
            }
            // provider 列表还没返回时，直接用默认/上次选择的 provider 提交。
            None => {
                if desired_provider.trim().is_empty() {
                    if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                        modal.error = Some("Select a provider first".to_owned());
                    }
                    return Vec::new();
                }
                desired_provider
            }
        };
        let model = modal.selected_model().map(|model| model.id.clone()).or_else(|| {
            (!modal.desired_model.trim().is_empty()).then(|| modal.desired_model.clone())
        });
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
        self.last_agent_selection = Some((provider_name.clone(), model.clone()));
        // Close the modal immediately on submit and open a placeholder tab so
        // the user enters the new Agent window right away while creation runs
        // in the background.
        self.modal = None;
        self.mode = InputMode::Normal;
        let tab_id = format!(
            "{PENDING_AGENT_TAB_PREFIX}{}",
            uuid::Uuid::new_v4().simple()
        );
        let pending = PendingNewAgent {
            tab_id: tab_id.clone(),
            host_id: LOCAL_HOST_ID.to_owned(),
            workspace_id: workspace_id.clone(),
            provider: provider_name.clone(),
            model: model.clone(),
            cwd: cwd.clone(),
        };
        let pending_tab_id = self.add_pending_new_agent(pending);
        let mut actions = self.select_agent(pending_tab_id.clone());
        self.focus = Focus::Timeline;
        self.status_message = format!("Creating agent with {provider_name}…");
        let mut config = json!({ "provider": provider_name, "cwd": cwd });
        if let Some(model_id) = model.as_deref().filter(|m| !m.trim().is_empty()) {
            config["model"] = Value::String(model_id.to_owned());
        }
        let mut params = json!({
            "config": config,
            "idempotencyKey": uuid::Uuid::new_v4().to_string(),
        });
        if let Some(workspace_id) = workspace_id {
            params["workspaceId"] = Value::String(workspace_id);
        }
        if !prompt.trim().is_empty() {
            params["initialPrompt"] = Value::String(prompt);
            params["clientMessageId"] = Value::String(uuid::Uuid::new_v4().to_string());
        }
        let needs_provider_check = !self.catalog_providers_fresh;
        let normalized_model = model
            .filter(|m| !m.trim().is_empty());
        let needs_model_check =
            normalized_model.is_some() && !self.catalog_models_fresh.contains(&provider_name);
        if needs_provider_check || needs_model_check {
            self.pending_cached_model_checks.push(PendingCachedModelCheck {
                tab_id: pending_tab_id.clone(),
                provider: provider_name.clone(),
                model: normalized_model,
                provider_checked: self.catalog_providers_fresh,
            });
            if self.catalog_providers_fresh
                && needs_model_check
                && !self.has_inflight_models_request(&provider_name)
            {
                actions.push(self.fetch_models_action(provider_name.clone()));
            }
        }
        self.pending_new_agent_fallback.push_back(pending_tab_id.clone());
        actions.push(self.issue_local_rpc(
            "agent.create.request",
            params,
            RequestKind::NewAgentCreate {
                tab_id: pending_tab_id,
            },
        ));
        actions
    }
}

