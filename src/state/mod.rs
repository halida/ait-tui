pub mod timeline;

mod schedules;
pub use schedules::*;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

use ratatui::layout::Rect;
use serde_json::{Value, json};

use crate::client::{ClientEvent, LOCAL_HOST_ID};
use crate::client::protocol::{
    AgentListResult, AgentSnapshot, LiveEvent, ModelInfo, ModelsResult, PendingPermission,
    ProviderInfo, ProvidersResult, SelectOption, TimelinePage, Workspace, WorkspaceListResult,
    parse_live_event,
};
use crate::online::{
    Entry as OnlineEntry, Phase as OnlinePhase, Snapshot as OnlineSnapshot,
    normalize as normalize_center,
};
use crate::ui::composer::Composer;
use crate::schedules::{
    SCHEDULE_CREATE_METHOD, SCHEDULE_DELETE_METHOD, SCHEDULE_INSPECT_METHOD,
    SCHEDULE_LIST_METHOD, SCHEDULE_LOGS_METHOD, SCHEDULE_METHODS, SCHEDULE_PAUSE_METHOD,
    SCHEDULE_RESUME_METHOD, SCHEDULE_RUN_ONCE_METHOD, SCHEDULE_UPDATE_METHOD,
};
use crate::usage::{
    self, UsageDisplayAs, UsageLedgerSummary, UsageListResult, UsageRange,
};

use self::timeline::{ProjectionCache, Timeline, TimelineMode};

#[derive(Debug, Clone)]
pub enum Action {
    Quit,
    Request {
        method: String,
        params: Value,
    },
    /// A request routed to a specific host (`local` or a Hub node id).
    RequestTo {
        host_id: String,
        method: String,
        params: Value,
    },
    ReleaseSubscription(String),
    SendMessage {
        agent_id: String,
        text: String,
        active_turn_behavior: Option<String>,
        /// Inline base64 images (`{data, mimeType}`) for image attachments.
        images: Vec<Value>,
        /// Uploaded-file attachments returned by `file.upload.request`.
        attachments: Vec<Value>,
    },
    /// Stream one local file to the daemon via `file.upload.request`.
    UploadFile {
        request_id: String,
        params: Value,
        path: PathBuf,
    },
    CancelAgent {
        agent_id: String,
    },
    ArchiveAgent {
        agent_id: String,
    },
    ArchiveWorkspace {
        workspace_id: String,
    },
    SetAgentModel {
        agent_id: String,
        model_id: String,
    },
    SetAgentThinking {
        agent_id: String,
        thinking_option_id: Option<String>,
    },
    SetAgentMode {
        agent_id: String,
        mode_id: String,
    },
    ResolvePermission {
        agent_id: String,
        request_id: String,
        behavior: String,
        requesting_agent_id: Option<String>,
    },
    FetchTimeline {
        agent_id: String,
        allow_cached: bool,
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

pub const OTHER_WORKSPACE_ID: &str = "__other__";

/// Untagged records belong to the local daemon.
pub fn effective_host_id(raw: &str) -> &str {
    if raw.is_empty() {
        LOCAL_HOST_ID
    } else {
        raw
    }
}

/// One daemon host whose workspaces can appear in the sidebar: the direct
/// local daemon (`local`) plus every online sibling host from the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostInfo {
    pub id: String,
    pub label: String,
    /// Daemon server id when known; the local daemon also appears in the
    /// online hosts list under its own node, so dedupe keys on this.
    pub server_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarGroupMode {
    #[default]
    Status,
    Project,
    Host,
}

impl SidebarGroupMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Status => Self::Project,
            Self::Project => Self::Host,
            Self::Host => Self::Status,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Status => "Status",
            Self::Project => "Project",
            Self::Host => "Host",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusBucket {
    NeedsInput,
    Failed,
    Attention,
    Running,
    Done,
}

impl StatusBucket {
    pub const ORDER: [Self; 5] = [
        Self::NeedsInput,
        Self::Failed,
        Self::Attention,
        Self::Running,
        Self::Done,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::NeedsInput => "status:needs_input",
            Self::Failed => "status:failed",
            Self::Attention => "status:attention",
            Self::Running => "status:running",
            Self::Done => "status:done",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsInput => "Needs input",
            Self::Failed => "Failed",
            Self::Attention => "Ready to review",
            Self::Running => "Working",
            Self::Done => "Done",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SidebarWorkspaceItem {
    pub workspace_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    /// Host name shown dim at the end of the row (empty in Host grouping,
    /// where the group header already names the host).
    pub host_label: String,
    pub bucket: StatusBucket,
    pub agent_count: usize,
    pub pending_count: usize,
}

#[derive(Debug, Clone)]
pub struct SidebarGroup {
    pub key: String,
    pub label: String,
    pub bucket: Option<StatusBucket>,
    pub pinned: bool,
    pub collapsed: bool,
    pub items: Vec<SidebarWorkspaceItem>,
}

#[derive(Debug, Clone, Default)]
pub struct ModalLayout {
    pub rect: Rect,
    pub provider_rows: Vec<(u16, usize)>,
    pub model_rows: Vec<(u16, usize)>,
    /// Global model search input line (click focuses search).
    pub search_area: Option<Rect>,
    /// Visible global model search result rows: `(y, match_idx)`.
    pub search_rows: Vec<(u16, usize)>,
    pub picker_rows: Vec<(u16, usize)>,
    pub prompt_area: Option<Rect>,
}

#[derive(Debug, Clone, Default)]
pub struct UiLayout {
    pub pending_badge: Option<Rect>,
    /// `[Connected vX]` header segment; clicking it opens the online service modal.
    pub header_status: Option<Rect>,
    /// Top online-service row (only present while signed in); clicking opens the same modal.
    pub online_header: Option<Rect>,
    pub sidebar: Option<Rect>,
    pub sidebar_header: Option<Rect>,
    pub sidebar_group_rows: Vec<(u16, String)>,
    pub sidebar_rows: Vec<(u16, String)>,
    pub tab_bar: Option<Rect>,
    pub tab_items: Vec<(Rect, String)>,
    pub tab_close_buttons: Vec<(Rect, String)>,
    pub tab_new_button: Option<Rect>,
    pub timeline: Option<Rect>,
    pub timeline_rows: Vec<(u16, usize, bool)>,
    /// Visible collapsed process rows: `(y, range_start, range_end_exclusive)`.
    pub timeline_collapsed_rows: Vec<(u16, usize, usize)>,
    pub permission_bar: Option<Rect>,
    pub permission_allow: Option<Rect>,
    pub permission_deny: Option<Rect>,
    pub permission_next: Option<Rect>,
    pub composer: Option<Rect>,
    pub composer_model: Option<Rect>,
    pub composer_thinking: Option<Rect>,
    pub composer_mode: Option<Rect>,
    pub modal: Option<ModalLayout>,
}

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
    pub providers: Vec<ProviderInfo>,
    pub providers_loading: bool,
    pub provider_idx: usize,
    pub models: Vec<ModelInfo>,
    pub model_idx: usize,
    pub models_loading: bool,
    pub models_error: Option<String>,
    pub focus: ModalFocus,
    /// Query typed in the global model search (matches across all available providers).
    pub search_filter: String,
    /// Selected index into `global_matches`.
    pub search_idx: usize,
    pub prompt: Composer,
    pub error: Option<String>,
    /// 默认/选中的 provider，列表返回前即可用于提交与展示。
    pub desired_provider: Option<String>,
    /// 默认/选中的 model，列表返回前即可用于提交与展示。
    pub desired_model: Option<String>,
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
        self.desired_provider = self
            .selected_provider()
            .map(|provider| provider.provider.clone());
        self.desired_model = None;
        self.models.clear();
        self.model_idx = 0;
        self.models_error = None;
        self.selected_provider()
            .filter(|p| p.available)
            .map(|p| p.provider.clone())
    }

    pub fn select_provider(&mut self, index: usize) -> Option<String> {
        if index >= self.providers.len() {
            return None;
        }
        self.focus = ModalFocus::Provider;
        if index == self.provider_idx {
            return None;
        }
        self.provider_idx = index;
        self.desired_provider = self
            .selected_provider()
            .map(|provider| provider.provider.clone());
        self.desired_model = None;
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
        self.desired_model = self
            .models
            .get(self.model_idx)
            .map(|model| model.id.clone());
    }

    pub fn select_model(&mut self, index: usize) {
        if index < self.models.len() {
            self.focus = ModalFocus::Model;
            self.model_idx = index;
            self.desired_model = self.models.get(index).map(|model| model.id.clone());
        }
    }

    pub fn cycle_focus(&mut self, backward: bool) {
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

    /// Models from every available provider, filtered by `search_filter` on
    /// provider id, model id or model label (case-insensitive).
    pub fn global_matches(
        &self,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Vec<(String, ModelInfo)> {
        let needle = self.search_filter.trim().to_lowercase();
        let mut matches = Vec::new();
        for provider in &self.providers {
            if !provider.available {
                continue;
            }
            let Some(models) = cache.get(&provider.provider) else {
                continue;
            };
            for model in models {
                let hit = needle.is_empty()
                    || provider.provider.to_lowercase().contains(&needle)
                    || model.id.to_lowercase().contains(&needle)
                    || model.label.to_lowercase().contains(&needle);
                if hit {
                    matches.push((provider.provider.clone(), model.clone()));
                }
            }
        }
        matches
    }

    pub fn move_search(&mut self, delta: isize, match_count: usize) {
        if match_count == 0 {
            self.search_idx = 0;
            return;
        }
        let len = match_count as isize;
        let current = self.search_idx.min(match_count - 1) as isize;
        self.search_idx = (current + delta).rem_euclid(len) as usize;
    }

    /// Apply a global search result: switch provider, select its cached model,
    /// and move focus to the Prompt field.
    pub fn choose_global_model(&mut self, provider: &str, model_id: &str, models: Vec<ModelInfo>) {
        let Some(provider_idx) = self
            .providers
            .iter()
            .position(|p| p.provider == provider && p.available)
        else {
            return;
        };
        let model_idx = models
            .iter()
            .position(|m| m.id == model_id)
            .unwrap_or(0);
        self.provider_idx = provider_idx;
        self.desired_provider = Some(provider.to_owned());
        self.models = models;
        self.model_idx = model_idx;
        self.desired_model = self
            .models
            .get(self.model_idx)
            .map(|model| model.id.clone());
        self.models_loading = false;
        self.models_error = None;
        self.search_idx = 0;
        self.search_filter.clear();
        self.focus = ModalFocus::Prompt;
    }

    pub fn set_providers(&mut self, providers: Vec<ProviderInfo>) -> Option<String> {
        self.providers = providers;
        self.providers_loading = false;
        // 优先保留默认/用户选中的 provider；不可用时回退到第一个可用项。
        let desired_idx = self.desired_provider.as_deref().and_then(|name| {
            self.providers
                .iter()
                .position(|p| p.provider == name && p.available)
        });
        self.provider_idx = desired_idx
            .or_else(|| self.providers.iter().position(|p| p.available))
            .unwrap_or(0);
        let chosen = self
            .selected_provider()
            .map(|provider| provider.provider.clone());
        if chosen != self.desired_provider {
            self.desired_provider = chosen.clone();
            self.desired_model = None;
            self.models.clear();
            self.model_idx = 0;
            self.models_error = None;
        }
        if self.selected_provider().is_some_and(|p| p.available) {
            self.models_loading = true;
            chosen
        } else {
            self.models_loading = false;
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKind {
    Model,
    Thinking,
    Mode,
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
}

#[derive(Debug, Clone, Default)]
pub struct UsageModal {
    pub supports_list: bool,
    pub supports_ledger: bool,
    pub list: Option<UsageListResult>,
    pub list_loading: bool,
    pub list_refreshing: bool,
    pub list_error: Option<String>,
    pub range: UsageRange,
    pub ledger: Option<UsageLedgerSummary>,
    pub ledger_loading: bool,
    pub ledger_error: Option<String>,
    pub ledger_inflight: Option<UsageRange>,
    pub ledger_from: Option<i64>,
    pub display_as: UsageDisplayAs,
    pub scroll: u16,
}


#[derive(Debug, Clone, Default)]
pub struct RenameAgentModal {
    pub agent_id: String,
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
        self.host_idx = (self.host_idx as isize + delta).rem_euclid(len) as usize;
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
        self.error = None;
    }

    pub fn toggle_kind(&mut self) {
        self.kind = match self.kind {
            WorkspaceKind::Directory => WorkspaceKind::Worktree,
            WorkspaceKind::Worktree => WorkspaceKind::Directory,
        };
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

/// One file attached to the current composer draft. Images are sent inline
/// as base64; other files upload first and reference the daemon-side path.
#[derive(Debug, Clone)]
pub struct DraftAttachment {
    pub path: PathBuf,
    pub file_name: String,
    pub mime_type: String,
    pub size: u64,
}

impl DraftAttachment {
    pub fn is_image(&self) -> bool {
        matches!(
            self.mime_type.as_str(),
            "image/png" | "image/jpeg" | "image/gif" | "image/webp"
        )
    }
}

/// MIME type by file extension; unknown types upload as octet-stream.
pub fn mime_for_path(path: &std::path::Path) -> String {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "txt" => "text/plain",
        "md" => "text/markdown",
        "json" => "application/json",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
    .to_owned()
}

pub fn format_file_size(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    if bytes >= MIB {
        format!("{:.1} MiB", bytes as f64 / MIB as f64)
    } else if bytes >= KIB {
        format!("{:.1} KiB", bytes as f64 / KIB as f64)
    } else {
        format!("{bytes} B")
    }
}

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
    candidate: Option<(PathBuf, u64)>,
    pub error: Option<String>,
}

/// A composer send waiting for file uploads to finish before the message
/// request goes out. On failure the taken text becomes the draft again.
#[derive(Debug, Clone)]
pub struct PendingSend {
    pub agent_id: String,
    pub text: String,
    pub active_turn_behavior: Option<String>,
    pub images: Vec<Value>,
    pub files: Vec<DraftAttachment>,
    pub uploaded: Vec<Value>,
    pub original: Vec<DraftAttachment>,
}

#[derive(Debug, Clone)]
pub enum Modal {
    Help,
    NewAgent(NewAgentModal),
    NewWorkspace(NewWorkspaceModal),
    ArchiveWorkspace(ArchiveWorkspaceModal),
    ShareFile(ShareFileModal),
    Picker(PickerModal),
    Online(OnlineModal),
    Usage(UsageModal),
    Schedules(Box<SchedulesModal>),
    RenameAgent(RenameAgentModal),
}

#[derive(Debug, Clone)]
pub struct TimelineView {
    pub scroll: usize,
    pub follow: bool,
    pub expanded: HashSet<String>,
    pub selected_entry: Option<usize>,
    /// When the selected row is a folded process segment header, its start index.
    pub selected_collapsed: Option<usize>,
    /// Original entry index at the top of the viewport (for mode-switch anchoring).
    pub top_entry: Option<usize>,
    /// Entry index to restore to the top on the next render after a mode switch.
    pub pending_scroll_entry: Option<usize>,
    pub projection: ProjectionCache,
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
            selected_collapsed: None,
            top_entry: None,
            pending_scroll_entry: None,
            projection: ProjectionCache::default(),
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
    pub selected_workspace: Option<String>,
    pub selected_agent: Option<String>,
    pub workspace_active_agent: HashMap<String, String>,
    pub focus: Focus,
    pub mode: InputMode,
    pub sidebar_visible: bool,
    pub sidebar_group_mode: SidebarGroupMode,
    pub collapsed_groups: HashSet<String>,
    pub timeline_mode: TimelineMode,
    pub composer: Composer,
    pub timelines: HashMap<String, Timeline>,
    pub timeline_views: HashMap<String, TimelineView>,
    pub provider_models_cache: HashMap<String, Vec<ModelInfo>>,
    /// 上一次新建 Agent 使用的 provider/model，无当前 Agent 时作为新建默认值。
    pub last_agent_selection: Option<(String, Option<String>)>,
    /// 用户手动调整后的 Tab 顺序，按 Workspace 记录 Agent id。
    pub workspace_tab_order: HashMap<String, Vec<String>>,
    pub server_features: Vec<String>,
    pub server_capabilities: Vec<String>,
    /// Negotiated/implemented capabilities for remote hosts keyed by Hub node id.
    pub host_capabilities: HashMap<String, Vec<String>>,
    /// Hosts whose first `agent.list.request` has returned (for target-gone checks).
    pub agents_loaded_hosts: HashSet<String>,
    pub online: OnlineSnapshot,
    pub online_active: bool,
    pub online_saved: crate::online::SavedEntry,
    /// Known hosts in display order: local daemon first, then online
    /// sibling hosts (id = Hub node id).
    pub hosts: Vec<HostInfo>,
    /// Server id of the directly connected local daemon, once known; used
    /// to dedupe its online-list twin.
    pub local_server_id: String,
    pub modal: Option<Modal>,
    /// Files attached to the current composer draft (sent with the next message).
    pub draft_attachments: Vec<DraftAttachment>,
    /// A send blocked on file uploads; resolved by the upload results.
    pub pending_send: Option<PendingSend>,
    pub status_message: String,
    pub workspace_subscription_id: Option<String>,
    pub agent_subscription_id: Option<String>,
    pub timeline_subscription_id: Option<String>,
    pub timeline_subscription_agent: Option<String>,
    pub layout: UiLayout,
    pub animation_tick: u64,
    pub should_quit: bool,
}

impl AppState {
    pub fn new(url: String) -> Self {
        Self {
            url,
            connection: ConnectionStatus::Connecting,
            workspaces: Vec::new(),
            agents: Vec::new(),
            selected_workspace: None,
            selected_agent: None,
            workspace_active_agent: HashMap::new(),
            focus: Focus::Sidebar,
            mode: InputMode::Normal,
            sidebar_visible: true,
            sidebar_group_mode: SidebarGroupMode::Status,
            collapsed_groups: HashSet::new(),
            timeline_mode: TimelineMode::All,
            composer: Composer::default(),
            timelines: HashMap::new(),
            timeline_views: HashMap::new(),
            provider_models_cache: HashMap::new(),
            last_agent_selection: None,
            workspace_tab_order: HashMap::new(),
            server_features: Vec::new(),
            server_capabilities: Vec::new(),
            host_capabilities: HashMap::new(),
            agents_loaded_hosts: HashSet::new(),
            online: OnlineSnapshot::default(),
            online_active: false,
            online_saved: crate::online::SavedEntry::default(),
            hosts: vec![HostInfo {
                id: LOCAL_HOST_ID.to_owned(),
                label: "Local".to_owned(),
                server_id: String::new(),
            }],
            local_server_id: String::new(),
            modal: None,
            draft_attachments: Vec::new(),
            pending_send: None,
            status_message: "Connecting…".to_owned(),
            workspace_subscription_id: None,
            agent_subscription_id: None,
            timeline_subscription_id: None,
            timeline_subscription_agent: None,
            layout: UiLayout::default(),
            animation_tick: 0,
            should_quit: false,
        }
    }

    pub fn supports_cached_timeline(&self) -> bool {
        self.server_features
            .iter()
            .any(|feature| feature == "agent-timeline-cached-reads-v1")
    }

    pub fn supports_method(&self, method: &str) -> bool {
        self.server_capabilities.iter().any(|item| item == method)
    }

    pub fn supports_usage_list(&self) -> bool {
        self.supports_method(usage::USAGE_LIST_METHOD)
    }

    pub fn supports_usage_ledger(&self) -> bool {
        self.supports_method(usage::USAGE_LEDGER_METHOD)
    }

    pub fn supports_file_upload(&self) -> bool {
        self.supports_method(FILE_UPLOAD_METHOD)
    }


    pub fn open_usage_modal(&mut self) -> Vec<Action> {
        if matches!(self.modal, Some(Modal::Usage(_))) {
            return Vec::new();
        }
        let supports_list = self.supports_usage_list();
        let supports_ledger = supports_list && self.supports_usage_ledger();
        let modal = UsageModal {
            supports_list,
            supports_ledger,
            list_loading: supports_list,
            ledger_loading: supports_ledger,
            ..Default::default()
        };
        self.modal = Some(Modal::Usage(modal));
        let mut actions = Vec::new();
        if supports_list {
            actions.push(Action::Request {
                method: usage::USAGE_LIST_METHOD.to_owned(),
                params: json!({}),
            });
            if supports_ledger {
                actions.extend(self.request_usage_ledger_action());
            }
        }
        actions
    }

    pub fn refresh_usage_modal(&mut self) -> Vec<Action> {
        let (supported, ledger_available) = match &self.modal {
            Some(Modal::Usage(modal)) => (
                modal.supports_list,
                modal.supports_ledger && modal.ledger_inflight.is_none(),
            ),
            _ => return Vec::new(),
        };
        if !supported {
            return Vec::new();
        }
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.list_refreshing = true;
            modal.list_error = None;
        }
        let mut actions = vec![Action::Request {
            method: usage::USAGE_LIST_METHOD.to_owned(),
            params: json!({ "forceRefresh": true }),
        }];
        if ledger_available {
            actions.extend(self.request_usage_ledger_action());
        }
        actions
    }

    pub fn set_usage_range(&mut self, range: UsageRange) -> Vec<Action> {
        let should_request = match &mut self.modal {
            Some(Modal::Usage(modal)) => {
                if modal.range == range {
                    return Vec::new();
                }
                modal.range = range;
                modal.ledger = None;
                modal.ledger_error = None;
                modal.scroll = 0;
                if !modal.supports_ledger {
                    return Vec::new();
                }
                if modal.ledger_inflight.is_some() {
                    modal.ledger_loading = true;
                    return Vec::new();
                }
                modal.ledger_loading = true;
                true
            }
            _ => return Vec::new(),
        };
        if should_request {
            self.request_usage_ledger_action().into_iter().collect()
        } else {
            Vec::new()
        }
    }

    pub fn cycle_usage_range(&mut self, forward: bool) -> Vec<Action> {
        let Some(Modal::Usage(modal)) = &self.modal else {
            return Vec::new();
        };
        let range = if forward {
            modal.range.next()
        } else {
            modal.range.previous()
        };
        self.set_usage_range(range)
    }

    pub fn toggle_usage_display(&mut self) {
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.display_as = modal.display_as.toggled();
        }
    }

    pub fn scroll_usage(&mut self, delta: isize) {
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.scroll = if delta < 0 {
                modal.scroll.saturating_sub(delta.unsigned_abs().min(u16::MAX as usize) as u16)
            } else {
                modal
                    .scroll
                    .saturating_add(delta.min(u16::MAX as isize) as u16)
            };
        }
    }

    pub fn usage_scroll_home(&mut self) {
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.scroll = 0;
        }
    }

    pub fn usage_scroll_end(&mut self) {
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.scroll = u16::MAX;
        }
    }

    fn request_usage_ledger_action(&mut self) -> Option<Action> {
        let range = match &mut self.modal {
            Some(Modal::Usage(modal)) if modal.supports_ledger => modal.range,
            _ => return None,
        };
        let now = chrono::Utc::now().timestamp_millis();
        let from = now - range.duration_ms();
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.ledger_loading = true;
            modal.ledger_error = None;
            modal.ledger_inflight = Some(range);
            modal.ledger_from = Some(from);
        }
        Some(Action::Request {
            method: usage::USAGE_LEDGER_METHOD.to_owned(),
            params: usage::ledger_params(range, now),
        })
    }

    fn fetch_timeline_action(&self, agent_id: String) -> Action {
        Action::FetchTimeline {
            agent_id,
            allow_cached: self.supports_cached_timeline(),
        }
    }

    pub fn open_online_modal(&mut self) {
        if let Some(Modal::Online(modal)) = &mut self.modal {
            modal.error = None;
            return;
        }
        self.modal = Some(Modal::Online(self.online_modal_from_saved()));
    }

    fn online_modal_from_saved(&self) -> OnlineModal {
        let saved = &self.online_saved;
        let mut modal = OnlineModal {
            manual: crate::online::prefer_manual_login(),
            ..Default::default()
        };
        match saved.mode.as_str() {
            "cn" => modal.choice = 1,
            "global" => modal.choice = 2,
            "custom" => {
                if let Some(center) = saved
                    .center
                    .as_deref()
                    .filter(|center| !center.trim().is_empty())
                {
                    modal.choice = 3;
                    modal.custom_url.set_text(center);
                }
            }
            _ => {}
        }
        modal
    }

    pub fn apply_online_snapshot(&mut self, snapshot: OnlineSnapshot) {
        if matches!(snapshot.phase, OnlinePhase::SignedOut) {
            self.online_active = false;
            self.online = OnlineSnapshot::default();
        } else {
            self.online_active = true;
            self.online = snapshot;
        }
        self.sync_online_hosts();
    }

    /// Rebuild the remote-host registry from the latest online snapshot:
    /// local daemon first, then every online sibling host except our own.
    fn sync_online_hosts(&mut self) {
        let local_label = self
            .hosts
            .iter()
            .find(|host| host.id == LOCAL_HOST_ID)
            .map(|host| host.label.clone())
            .unwrap_or_else(|| "Local".to_owned());
        let mut hosts = vec![HostInfo {
            id: LOCAL_HOST_ID.to_owned(),
            label: local_label,
            server_id: self.local_server_id.clone(),
        }];
        if self.online_active {
            for host in &self.online.hosts {
                if !host.online() {
                    continue;
                }
                let Some(node_id) = host.node_id.as_deref().filter(|id| !id.is_empty()) else {
                    continue;
                };
                if self.online.own_node.as_deref() == Some(node_id) {
                    continue;
                }
                // The local daemon also appears in the online list under its
                // own node; its server_id matches the direct connection.
                if !self.local_server_id.is_empty()
                    && host.server_id.as_deref() == Some(self.local_server_id.as_str())
                {
                    continue;
                }
                if hosts.iter().any(|known| known.id == node_id) {
                    continue;
                }
                hosts.push(HostInfo {
                    id: node_id.to_owned(),
                    label: host.label(),
                    server_id: host.server_id.clone().unwrap_or_default(),
                });
            }
        }
        self.hosts = hosts;
    }

    pub fn host_label(&self, host_id: &str) -> String {
        let effective = effective_host_id(host_id);
        self.hosts
            .iter()
            .find(|host| host.id == effective)
            .map(|host| host.label.clone())
            .unwrap_or_else(|| effective.to_owned())
    }

    /// True when `host_id` is the local daemon reached through the Hub
    /// (same server_id as the direct connection): its records duplicate
    /// the local ones and must never enter the merged lists.
    pub fn is_local_duplicate_host(&self, host_id: &str) -> bool {
        host_id != LOCAL_HOST_ID
            && !self.local_server_id.is_empty()
            && self.hosts.iter().any(|host| {
                host.id == host_id
                    && !host.server_id.is_empty()
                    && host.server_id == self.local_server_id
            })
    }

    /// Drop every workspace/agent record belonging to `host_id`, clearing
    /// dangling selections. Used on remote disconnect and task teardown.
    pub fn remove_host_records(&mut self, host_id: &str) {
        self.workspaces
            .retain(|workspace| effective_host_id(&workspace.host_id) != host_id);
        self.agents
            .retain(|agent| effective_host_id(&agent.host_id) != host_id);
        self.clear_schedule_host_state(host_id);
        if self
            .selected_agent
            .as_deref()
            .is_some_and(|id| self.agent_by_id(id).is_none())
        {
            self.selected_agent = None;
        }
        if self
            .selected_workspace
            .as_deref()
            .is_some_and(|id| !self.workspaces.iter().any(|w| w.id == id))
        {
            self.selected_workspace = None;
        }
    }

    /// Host that owns a workspace (local when unknown or untagged).
    pub fn host_for_workspace(&self, workspace_id: &str) -> String {
        self.workspaces
            .iter()
            .find(|workspace| workspace.id == workspace_id)
            .map(|workspace| effective_host_id(&workspace.host_id).to_owned())
            .unwrap_or_else(|| LOCAL_HOST_ID.to_owned())
    }

    /// Host that owns an agent (local when unknown or untagged).
    pub fn host_for_agent(&self, agent_id: &str) -> String {
        self.agent_by_id(agent_id)
            .map(|agent| effective_host_id(&agent.host_id).to_owned())
            .unwrap_or_else(|| LOCAL_HOST_ID.to_owned())
    }

    fn begin_online_login(&mut self, entry: OnlineEntry, manual: bool) -> Vec<Action> {
        let center = match &entry {
            OnlineEntry::Cn => crate::online::DEFAULT_CENTER.to_owned(),
            OnlineEntry::Global => crate::online::GLOBAL_CENTER.to_owned(),
            OnlineEntry::Custom(url) => url.clone(),
            OnlineEntry::Auto => String::new(),
        };
        self.online_active = true;
        self.online = OnlineSnapshot {
            center,
            phase: OnlinePhase::SigningIn,
            manual_callback: manual,
            ..Default::default()
        };
        if let Some(Modal::Online(modal)) = &mut self.modal {
            modal.error = None;
            modal.editing_custom = false;
            modal.callback_url = Composer::default();
        }
        self.status_message = "Opening browser for online service sign-in…".to_owned();
        vec![Action::OnlineLogin { entry, manual }]
    }

    pub fn online_toggle_manual(&mut self) {
        if self.online_active {
            return;
        }
        if let Some(Modal::Online(modal)) = &mut self.modal
            && !modal.editing_custom
        {
            modal.manual = !modal.manual;
        }
    }

    pub fn submit_online_callback(&mut self) -> Vec<Action> {
        let Some(Modal::Online(modal)) = self.modal.clone() else {
            return Vec::new();
        };
        if !self.online_active || !self.online.awaiting_callback {
            return Vec::new();
        }
        let url = modal.callback_url.text().trim().to_owned();
        if url.is_empty() {
            if let Some(Modal::Online(modal)) = &mut self.modal {
                modal.error = Some("Paste the redirected browser URL.".to_owned());
            }
            return Vec::new();
        }
        if let Some(Modal::Online(modal)) = &mut self.modal {
            modal.callback_url = Composer::default();
            modal.error = None;
        }
        self.online.callback_error = None;
        self.status_message = "Submitting sign-in callback…".to_owned();
        vec![Action::OnlineCallback { url }]
    }

    pub fn copy_online_url(&mut self) -> Vec<Action> {
        let Some(url) = self.online.browser_url.clone() else {
            return Vec::new();
        };
        self.status_message = "Login URL copied to clipboard".to_owned();
        vec![Action::CopyText { text: url }]
    }

    pub fn confirm_online_modal(&mut self) -> Vec<Action> {
        let Some(Modal::Online(modal)) = self.modal.clone() else {
            return Vec::new();
        };
        if self.online_active {
            return Vec::new();
        }
        if modal.editing_custom {
            let raw = modal.custom_url.text().trim().to_owned();
            if raw.is_empty() {
                if let Some(Modal::Online(modal)) = &mut self.modal {
                    modal.error = Some("Enter your service URL.".to_owned());
                }
                return Vec::new();
            }
            let center = match normalize_center(&raw) {
                Ok(center) => center,
                Err(message) => {
                    if let Some(Modal::Online(modal)) = &mut self.modal {
                        modal.error = Some(message);
                    }
                    return Vec::new();
                }
            };
            self.online_saved = crate::online::SavedEntry {
                mode: "custom".to_owned(),
                center: Some(center.clone()),
            };
            return self.begin_online_login(OnlineEntry::Custom(center), modal.manual);
        }
        let entry = match modal.choice {
            0 => OnlineEntry::Auto,
            1 => OnlineEntry::Cn,
            2 => OnlineEntry::Global,
            _ => {
                let raw = modal.custom_url.text().trim().to_owned();
                if raw.is_empty() {
                    if let Some(Modal::Online(modal)) = &mut self.modal {
                        modal.editing_custom = true;
                        modal.error = None;
                    }
                    return Vec::new();
                }
                let center = match normalize_center(&raw) {
                    Ok(center) => center,
                    Err(message) => {
                        if let Some(Modal::Online(modal)) = &mut self.modal {
                            modal.error = Some(message);
                        }
                        return Vec::new();
                    }
                };
                self.online_saved = crate::online::SavedEntry {
                    mode: "custom".to_owned(),
                    center: Some(center.clone()),
                };
                return self.begin_online_login(OnlineEntry::Custom(center), modal.manual);
            }
        };
        let (mode, center) = match &entry {
            OnlineEntry::Auto => ("auto", None),
            OnlineEntry::Cn => ("cn", None),
            OnlineEntry::Global => ("global", None),
            OnlineEntry::Custom(center) => ("custom", Some(center.clone())),
        };
        self.online_saved = crate::online::SavedEntry {
            mode: mode.to_owned(),
            center,
        };
        self.begin_online_login(entry, modal.manual)
    }

    pub fn edit_online_custom(&mut self) {
        if self.online_active {
            return;
        }
        if let Some(Modal::Online(modal)) = &mut self.modal {
            modal.choice = 3;
            modal.editing_custom = true;
            modal.error = None;
        }
    }

    pub fn online_back_or_close(&mut self) {
        if let Some(Modal::Online(modal)) = &mut self.modal
            && modal.editing_custom
        {
            modal.editing_custom = false;
            modal.error = None;
            return;
        }
        self.modal = None;
    }

    pub fn online_logout(&mut self) -> Vec<Action> {
        if !self.online_active {
            return Vec::new();
        }
        self.online_active = false;
        self.online = OnlineSnapshot::default();
        if matches!(self.modal, Some(Modal::Online(_))) {
            self.modal = Some(Modal::Online(self.online_modal_from_saved()));
        }
        self.status_message = "Signing out of online service…".to_owned();
        vec![Action::OnlineLogout]
    }

    pub fn move_online_choice(&mut self, delta: isize) {
        if self.online_active {
            return;
        }
        if let Some(Modal::Online(modal)) = &mut self.modal
            && !modal.editing_custom
        {
            modal.choice = (modal.choice as isize + delta).rem_euclid(4) as usize;
            modal.error = None;
        }
    }

    pub fn toggle_sidebar_group_mode(&mut self) {
        self.sidebar_group_mode = self.sidebar_group_mode.toggle();
        self.status_message = format!("Sidebar grouped by {}", self.sidebar_group_mode.label());
    }

    pub fn toggle_sidebar_group(&mut self, key: &str) {
        if !self.collapsed_groups.remove(key) {
            self.collapsed_groups.insert(key.to_owned());
        }
    }

    fn agent_workspace_id(&self, agent: &AgentSnapshot) -> String {
        if let Some(workspace_id) = agent.workspace_id.as_deref()
            && self.workspaces.iter().any(|w| w.id == workspace_id)
        {
            return workspace_id.to_owned();
        }
        if !agent.cwd.is_empty()
            && let Some(workspace) = self
                .workspaces
                .iter()
                .find(|w| w.workspace_directory == agent.cwd)
        {
            return workspace.id.clone();
        }
        OTHER_WORKSPACE_ID.to_owned()
    }

    pub fn agents_in_workspace(&self, workspace_id: &str) -> Vec<&AgentSnapshot> {
        let mut list: Vec<&AgentSnapshot> = self
            .agents
            .iter()
            .filter(|agent| self.agent_workspace_id(agent) == workspace_id)
            .collect();
        let order = self.workspace_tab_order.get(workspace_id);
        let rank =
            |agent: &AgentSnapshot| order.and_then(|ids| ids.iter().position(|id| id == &agent.id));
        list.sort_by(|a, b| {
            // 用户手动调整过顺序的 Tab 保持显式顺序；未记录的 Agent 按原规则排在后面。
            match (rank(a), rank(b)) {
                (Some(left), Some(right)) => return left.cmp(&right),
                (Some(_), None) => return std::cmp::Ordering::Less,
                (None, Some(_)) => return std::cmp::Ordering::Greater,
                (None, None) => {}
            }
            let a_closed = a.status == "closed";
            let b_closed = b.status == "closed";
            a_closed
                .cmp(&b_closed)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    pub fn current_workspace_agents(&self) -> Vec<&AgentSnapshot> {
        let Some(ws_id) = self.selected_workspace.as_deref() else {
            return Vec::new();
        };
        self.agents_in_workspace(ws_id)
    }

    fn workspace_bucket(
        &self,
        workspace: Option<&Workspace>,
        agents: &[&AgentSnapshot],
    ) -> StatusBucket {
        if agents.iter().any(|a| a.has_pending_permission())
            || workspace.is_some_and(|w| w.status == "needs_input")
        {
            return StatusBucket::NeedsInput;
        }
        if agents
            .iter()
            .any(|a| a.status == "error" || a.status == "failed")
            || workspace.is_some_and(|w| w.status == "failed" || w.status == "error")
        {
            return StatusBucket::Failed;
        }
        if agents
            .iter()
            .any(|a| a.status == "running" || a.status == "initializing")
            || workspace.is_some_and(|w| w.status == "running")
        {
            return StatusBucket::Running;
        }
        if agents.iter().any(|a| a.requires_attention)
            || workspace.is_some_and(|w| w.status == "attention")
        {
            return StatusBucket::Attention;
        }
        StatusBucket::Done
    }

    fn workspace_latest_ts(
        &self,
        workspace: Option<&Workspace>,
        agents: &[&AgentSnapshot],
    ) -> String {
        let mut best = workspace
            .map(|w| w.latest_timestamp().to_owned())
            .unwrap_or_default();
        for agent in agents {
            if let Some(ts) = agent.updated_at.as_deref()
                && ts > best.as_str()
            {
                best = ts.to_owned();
            }
        }
        best
    }

    pub fn sidebar_groups(&self) -> Vec<SidebarGroup> {
        struct WsEntry<'a> {
            id: String,
            workspace: Option<&'a Workspace>,
            title: String,
            project_key: String,
            project_label: String,
            host_id: String,
            host_label: String,
            bucket: StatusBucket,
            pinned_at: Option<String>,
            latest_ts: String,
            agent_count: usize,
            pending_count: usize,
        }

        let mut all_entries: Vec<WsEntry<'_>> = Vec::new();
        for ws in &self.workspaces {
            let agents = self.agents_in_workspace(&ws.id);
            let pending_count: usize = agents.iter().map(|a| a.pending_count()).sum();
            let bucket = self.workspace_bucket(Some(ws), &agents);
            let latest_ts = self.workspace_latest_ts(Some(ws), &agents);
            all_entries.push(WsEntry {
                id: ws.id.clone(),
                workspace: Some(ws),
                title: ws.display_name().to_owned(),
                project_key: ws.project_key(),
                project_label: ws.project_label().to_owned(),
                host_id: effective_host_id(&ws.host_id).to_owned(),
                host_label: self.host_label(&ws.host_id),
                bucket,
                pinned_at: ws.pinned_at.clone(),
                latest_ts,
                agent_count: agents.len(),
                pending_count,
            });
        }

        let orphans = self.agents_in_workspace(OTHER_WORKSPACE_ID);
        if !orphans.is_empty() {
            let pending_count: usize = orphans.iter().map(|a| a.pending_count()).sum();
            let bucket = self.workspace_bucket(None, &orphans);
            let latest_ts = self.workspace_latest_ts(None, &orphans);
            all_entries.push(WsEntry {
                id: OTHER_WORKSPACE_ID.to_owned(),
                workspace: None,
                title: "Other Agents".to_owned(),
                project_key: "__other__".to_owned(),
                project_label: "Other".to_owned(),
                host_id: LOCAL_HOST_ID.to_owned(),
                host_label: self.host_label(LOCAL_HOST_ID),
                bucket,
                pinned_at: None,
                latest_ts,
                agent_count: orphans.len(),
                pending_count,
            });
        }

        let to_item = |entry: &WsEntry<'_>, show_project: bool, show_host: bool| {
            SidebarWorkspaceItem {
                workspace_id: entry.id.clone(),
                title: entry.title.clone(),
                subtitle: if show_project && entry.workspace.is_some() {
                    Some(entry.project_label.clone())
                } else {
                    None
                },
                host_label: if show_host {
                    entry.host_label.clone()
                } else {
                    String::new()
                },
                bucket: entry.bucket,
                agent_count: entry.agent_count,
                pending_count: entry.pending_count,
            }
        };

        let mut groups = Vec::new();
        let mut pinned_indices: Vec<usize> = all_entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.pinned_at.is_some())
            .map(|(i, _)| i)
            .collect();
        pinned_indices.sort_by(|&a, &b| {
            all_entries[b]
                .pinned_at
                .cmp(&all_entries[a].pinned_at)
                .then_with(|| all_entries[b].latest_ts.cmp(&all_entries[a].latest_ts))
        });

        if !pinned_indices.is_empty() {
            let key = "pinned".to_owned();
            groups.push(SidebarGroup {
                collapsed: self.collapsed_groups.contains(&key),
                key,
                label: "Pinned".to_owned(),
                bucket: None,
                pinned: true,
                items: pinned_indices
                    .iter()
                    .map(|&i| to_item(&all_entries[i], true, true))
                    .collect(),
            });
        }

        match self.sidebar_group_mode {
            SidebarGroupMode::Status => {
                let mut buckets: HashMap<StatusBucket, Vec<usize>> = HashMap::new();
                for (i, entry) in all_entries.iter().enumerate() {
                    if entry.pinned_at.is_some() {
                        continue;
                    }
                    buckets.entry(entry.bucket).or_default().push(i);
                }
                for bucket in StatusBucket::ORDER {
                    let Some(mut indices) = buckets.remove(&bucket) else {
                        continue;
                    };
                    indices.sort_by(|&a, &b| {
                        all_entries[b]
                            .latest_ts
                            .cmp(&all_entries[a].latest_ts)
                            .then_with(|| {
                                all_entries[a]
                                    .title
                                    .to_lowercase()
                                    .cmp(&all_entries[b].title.to_lowercase())
                            })
                    });
                    let key = bucket.key().to_owned();
                    groups.push(SidebarGroup {
                        collapsed: self.collapsed_groups.contains(&key),
                        key,
                        label: bucket.label().to_owned(),
                        bucket: Some(bucket),
                        pinned: false,
                        items: indices
                            .into_iter()
                            .map(|i| to_item(&all_entries[i], true, true))
                            .collect(),
                    });
                }
            }
            SidebarGroupMode::Project => {
                struct ProjectBucket {
                    label: String,
                    latest_ts: String,
                    indices: Vec<usize>,
                }
                let mut by_project: HashMap<String, ProjectBucket> = HashMap::new();
                for (i, entry) in all_entries.iter().enumerate() {
                    let proj_key = format!("project:{}", entry.project_key);
                    let bucket = by_project.entry(proj_key).or_insert_with(|| ProjectBucket {
                        label: entry.project_label.clone(),
                        latest_ts: String::new(),
                        indices: Vec::new(),
                    });
                    if entry.latest_ts > bucket.latest_ts {
                        bucket.latest_ts = entry.latest_ts.clone();
                    }
                    bucket.indices.push(i);
                }
                let mut project_list: Vec<_> = by_project.into_iter().collect();
                project_list.sort_by(|(ka, ba), (kb, bb)| {
                    let a_other = ka == "project:__other__";
                    let b_other = kb == "project:__other__";
                    a_other
                        .cmp(&b_other)
                        .then_with(|| bb.latest_ts.cmp(&ba.latest_ts))
                        .then_with(|| ba.label.to_lowercase().cmp(&bb.label.to_lowercase()))
                });
                for (key, mut bucket) in project_list {
                    bucket.indices.sort_by(|&a, &b| {
                        let pa = all_entries[a].pinned_at.is_some();
                        let pb = all_entries[b].pinned_at.is_some();
                        pb.cmp(&pa)
                            .then_with(|| all_entries[b].latest_ts.cmp(&all_entries[a].latest_ts))
                            .then_with(|| {
                                all_entries[a]
                                    .title
                                    .to_lowercase()
                                    .cmp(&all_entries[b].title.to_lowercase())
                            })
                    });
                    groups.push(SidebarGroup {
                        collapsed: self.collapsed_groups.contains(&key),
                        key,
                        label: bucket.label,
                        bucket: None,
                        pinned: false,
                        items: bucket
                            .indices
                            .into_iter()
                            .map(|i| to_item(&all_entries[i], false, true))
                            .collect(),
                    });
                }
            }
            SidebarGroupMode::Host => {
                // Registry order first (local daemon, then online siblings);
                // hosts absent from the registry follow by label.
                let mut order: Vec<String> =
                    self.hosts.iter().map(|host| host.id.clone()).collect();
                let mut extra: Vec<String> = Vec::new();
                for entry in &all_entries {
                    if !order.contains(&entry.host_id) && !extra.contains(&entry.host_id) {
                        extra.push(entry.host_id.clone());
                    }
                }
                extra.sort_by(|a, b| {
                    self.host_label(a)
                        .to_lowercase()
                        .cmp(&self.host_label(b).to_lowercase())
                });
                order.extend(extra);
                for host_id in order {
                    let mut indices: Vec<usize> = all_entries
                        .iter()
                        .enumerate()
                        .filter(|(_, entry)| entry.host_id == host_id)
                        .map(|(i, _)| i)
                        .collect();
                    if indices.is_empty() {
                        continue;
                    }
                    indices.sort_by(|&a, &b| {
                        let pa = all_entries[a].pinned_at.is_some();
                        let pb = all_entries[b].pinned_at.is_some();
                        pb.cmp(&pa)
                            .then_with(|| {
                                all_entries[b].latest_ts.cmp(&all_entries[a].latest_ts)
                            })
                            .then_with(|| {
                                all_entries[a]
                                    .title
                                    .to_lowercase()
                                    .cmp(&all_entries[b].title.to_lowercase())
                            })
                    });
                    let key = format!("host:{host_id}");
                    groups.push(SidebarGroup {
                        collapsed: self.collapsed_groups.contains(&key),
                        key,
                        label: self.host_label(&host_id),
                        bucket: None,
                        pinned: false,
                        items: indices
                            .into_iter()
                            .map(|i| to_item(&all_entries[i], true, false))
                            .collect(),
                    });
                }
            }
        }

        groups
    }

    pub fn ordered_workspace_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for group in &self.sidebar_groups() {
            if group.collapsed {
                continue;
            }
            for item in &group.items {
                if seen.insert(item.workspace_id.clone()) {
                    out.push(item.workspace_id.clone());
                }
            }
        }
        if out.is_empty() {
            for ws in &self.workspaces {
                if seen.insert(ws.id.clone()) {
                    out.push(ws.id.clone());
                }
            }
        }
        out
    }

    pub fn ordered_agent_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for ws_id in self.ordered_workspace_ids() {
            for agent in self.agents_in_workspace(&ws_id) {
                if seen.insert(agent.id.clone()) {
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
        if let Some(workspace_id) = self.selected_workspace.as_deref()
            && let Some(workspace) = self.workspaces.iter().find(|w| w.id == workspace_id)
        {
            return Some(workspace);
        }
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

    /// Toggle 全部/对话 view. When not following the bottom, remember the
    /// original entry currently at the top so the next render keeps position.
    pub fn toggle_timeline_mode(&mut self) {
        self.timeline_mode = self.timeline_mode.toggle();
        if let Some(agent_id) = self.selected_agent.clone() {
            let view = self.view_mut(&agent_id);
            if !view.follow {
                view.pending_scroll_entry = view.top_entry.or(view.selected_entry);
            }
        }
        self.status_message = format!("Timeline view: {}", self.timeline_mode.label());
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
                    if !remote_server_id.is_empty()
                        && remote_server_id == self.local_server_id
                    {
                        // The local daemon reached through the Hub: its
                        // direct connection already lists these records.
                        return Vec::new();
                    }
                    if let Some(known) = self.hosts.iter_mut().find(|h| h.id == host_id) {
                        if !url.is_empty() {
                            known.label = url;
                        }
                        if known.server_id.is_empty() {
                            known.server_id = remote_server_id;
                        }
                    } else {
                        self.hosts.push(HostInfo {
                            id: host_id.clone(),
                            label: url,
                            server_id: remote_server_id,
                        });
                    }
                    let implemented = server_info
                        .get("implemented_capabilities")
                        .and_then(Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let caps = if implemented.is_empty() {
                        negotiated_capabilities.clone()
                    } else {
                        implemented
                    };
                    self.record_schedule_host_capabilities(host_id.clone(), caps);
                    return vec![
                        Action::RequestTo {
                            host_id: host_id.clone(),
                            method: "workspace.list.request".to_owned(),
                            params: json!({ "subscribe": {} }),
                        },
                        Action::RequestTo {
                            host_id,
                            method: "agent.list.request".to_owned(),
                            params: json!({ "scope": "active", "subscribe": {} }),
                        },
                    ];
                }
                self.url = url;
                self.server_features = server_info
                    .get("features")
                    .and_then(Value::as_array)
                    .map(|features| {
                        features
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let implemented = server_info
                    .get("implemented_capabilities")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                self.server_capabilities = if implemented.is_empty() {
                    negotiated_capabilities.clone()
                } else {
                    implemented
                };
                self.record_schedule_host_capabilities(
                    LOCAL_HOST_ID.to_owned(),
                    self.server_capabilities.clone(),
                );
                let version = server_info
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_owned();
                let server_id = server_info
                    .get("server_id")
                    .and_then(Value::as_str)
                    .unwrap_or("-");
                if server_id != "-" {
                    self.local_server_id = server_id.to_owned();
                    if let Some(local) =
                        self.hosts.iter_mut().find(|host| host.id == LOCAL_HOST_ID)
                    {
                        local.server_id = server_id.to_owned();
                    }
                }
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
                    actions.push(self.fetch_timeline_action(agent_id.clone()));
                    actions.push(Action::SubscribeTimeline { agent_id });
                }
                actions
            }
            ClientEvent::Disconnected { host_id, reason } => {
                if host_id != LOCAL_HOST_ID {
                    // Drop the remote host's records; reselect if needed.
                    self.remove_host_records(&host_id);
                    if let Some(first) = self.ordered_workspace_ids().first().cloned() {
                        return self.select_workspace(first);
                    }
                    return Vec::new();
                }
                self.connection = ConnectionStatus::Disconnected {
                    reason: reason.clone(),
                };
                self.workspace_subscription_id = None;
                self.agent_subscription_id = None;
                self.timeline_subscription_id = None;
                self.timeline_subscription_agent = None;
                self.server_capabilities.clear();
                self.clear_schedule_host_state(LOCAL_HOST_ID);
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
                request_id: _,
                result,
            } => self.on_rpc_result_for_host(&method, result, &host_id),
            ClientEvent::RpcError {
                host_id,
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
                if method.starts_with("provider.") {
                    self.handle_schedule_provider_error(&text);
                }
                if SCHEDULE_METHODS.contains(&method.as_str()) {
                    self.handle_schedule_rpc_error(&host_id, &method, &text);
                }
                if method == "agent.update.request"
                    && let Some(Modal::RenameAgent(modal)) = &mut self.modal
                {
                    modal.pending = false;
                    modal.error = Some(text.clone());
                }
                if method == "workspace.create.request"
                    && let Some(Modal::NewWorkspace(modal)) = &mut self.modal
                {
                    modal.pending = false;
                    modal.error = Some(text.clone());
                    modal.idempotency_key = uuid::Uuid::new_v4().to_string();
                }
                if method == "workspace.archive.request"
                    && let Some(Modal::ArchiveWorkspace(modal)) = &mut self.modal
                {
                    modal.pending = false;
                    modal.error = Some(text.clone());
                }
                let mut actions = Vec::new();
                if method == usage::USAGE_LIST_METHOD
                    && let Some(Modal::Usage(modal)) = &mut self.modal
                {
                    modal.list_loading = false;
                    modal.list_refreshing = false;
                    modal.list_error = Some(text.clone());
                }
                let mut rerequest_ledger = false;
                if method == usage::USAGE_LEDGER_METHOD
                    && let Some(Modal::Usage(modal)) = &mut self.modal
                {
                    let inflight = modal.ledger_inflight.take();
                    modal.ledger_from = None;
                    if inflight.is_some() && inflight != Some(modal.range) {
                        rerequest_ledger = true;
                    } else {
                        modal.ledger_loading = false;
                        modal.ledger_error = Some(text.clone());
                    }
                }
                if rerequest_ledger {
                    actions.extend(self.request_usage_ledger_action());
                }
                if method == FILE_UPLOAD_METHOD
                    && host_id == LOCAL_HOST_ID
                    && self.pending_send.is_some()
                {
                    self.fail_pending_send(format!(
                        "Attachment upload failed ({code}: {message}); draft restored"
                    ));
                    return actions;
                }
                self.status_message = text;
                actions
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

    pub fn on_rpc_result_for_host(
        &mut self,
        method: &str,
        result: Value,
        host_id: &str,
    ) -> Vec<Action> {
        if self.is_local_duplicate_host(host_id) {
            return Vec::new();
        }
        match method {
            "workspace.list.request" => {
                let mut parsed = WorkspaceListResult::from_value(&result);
                for workspace in &mut parsed.entries {
                    workspace.host_id = host_id.to_owned();
                }
                // Replace only this host's slice; other hosts' entries stay.
                self.workspaces
                    .retain(|w| effective_host_id(&w.host_id) != host_id);
                self.workspaces.extend(parsed.entries);
                if host_id == LOCAL_HOST_ID && parsed.subscription_id.is_some() {
                    self.workspace_subscription_id = parsed.subscription_id;
                }
                if self.selected_workspace.is_none()
                    && let Some(first) = self.ordered_workspace_ids().first().cloned()
                {
                    return self.select_workspace(first);
                }
                Vec::new()
            }
            "agent.list.request" => {
                let mut parsed = AgentListResult::from_value(&result);
                for agent in &mut parsed.entries {
                    agent.host_id = host_id.to_owned();
                }
                self.agents
                    .retain(|a| effective_host_id(&a.host_id) != host_id);
                self.agents.extend(parsed.entries);
                self.mark_schedule_agents_loaded(host_id);
                if host_id == LOCAL_HOST_ID && parsed.subscription_id.is_some() {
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
                let needs_refresh = page.history_needs_refresh == Some(true);
                if let Some(mut agent) = page.agent.clone() {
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
                    actions.push(Action::FetchTimeline {
                        agent_id,
                        allow_cached: false,
                    });
                }
                actions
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
                if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                    let selected = modal.set_providers(parsed.providers.clone());
                    // Prefetch models for every available provider so the New
                    // Agent window can search models globally by name.
                    for provider in &modal.providers {
                        if !provider.available
                            || actions.iter().any(|action| {
                                matches!(action, Action::FetchModels { provider: p } if p == &provider.provider)
                            })
                        {
                            continue;
                        }
                        if !self.provider_models_cache.contains_key(&provider.provider)
                            || selected.as_deref() == Some(provider.provider.as_str())
                        {
                            actions.push(Action::FetchModels {
                                provider: provider.provider.clone(),
                            });
                        }
                    }
                }
                actions.extend(self.apply_schedule_provider_list(parsed.providers));
                actions
            }
            "provider.models.list.request" => {
                let parsed = ModelsResult::from_value(&result);
                if !parsed.provider.is_empty() && !parsed.models.is_empty() {
                    self.provider_models_cache
                        .insert(parsed.provider.clone(), parsed.models.clone());
                }
                let picker_agent_model = match &self.modal {
                    Some(Modal::Picker(picker)) => self
                        .agent_by_id(&picker.agent_id)
                        .and_then(|a| a.model.clone()),
                    _ => None,
                };
                self.apply_schedule_models_result(&parsed);
                match &mut self.modal {
                    Some(Modal::NewAgent(modal)) => {
                        let is_current = match modal.selected_provider() {
                            Some(provider) => provider.provider == parsed.provider,
                            None => modal.desired_provider.as_deref() == Some(parsed.provider.as_str()),
                        };
                        if is_current {
                            modal.models_loading = false;
                            if let Some(error) = parsed.error {
                                modal.models_error = Some(error);
                                if modal.models.is_empty() {
                                    modal.model_idx = 0;
                                }
                            } else {
                                modal.models = parsed.models;
                                modal.model_idx = modal
                                    .desired_model
                                    .as_deref()
                                    .and_then(|id| modal.models.iter().position(|m| m.id == id))
                                    .unwrap_or(0);
                                if let Some(model) = modal.models.get(modal.model_idx) {
                                    modal.desired_model = Some(model.id.clone());
                                }
                            }
                        }
                    }
                    Some(Modal::Picker(picker))
                        if picker.provider == parsed.provider
                            && matches!(picker.kind, PickerKind::Model | PickerKind::Thinking) =>
                    {
                        picker.loading = false;
                        if let Some(error) = parsed.error {
                            picker.error = Some(error);
                        } else {
                            picker.options = match picker.kind {
                                PickerKind::Model => parsed
                                    .models
                                    .iter()
                                    .map(|m| SelectOption {
                                        id: m.id.clone(),
                                        label: m.label.clone(),
                                    })
                                    .collect(),
                                PickerKind::Thinking => thinking_options_for_model(
                                    &parsed.models,
                                    picker_agent_model.as_deref(),
                                ),
                                PickerKind::Mode => picker.options.clone(),
                            };
                            picker.select_current_if_present();
                        }
                    }
                    _ => {}
                }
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
                    if let Some((agent_id, name)) = renamed.filter(|(_, name)| !name.is_empty())
                        && let Some(agent) = self.agents.iter_mut().find(|a| a.id == agent_id)
                    {
                        agent.title = Some(name);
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
            "agent.model.set.request" | "agent.thinking.set.request" | "agent.mode.set.request" => {
                if let Some(agent) = result.get("agent").and_then(AgentSnapshot::from_value) {
                    self.upsert_agent(agent);
                }
                self.status_message = match method {
                    "agent.model.set.request" => "Model updated".to_owned(),
                    "agent.thinking.set.request" => "Thinking updated".to_owned(),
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
                let Some(mut workspace) =
                    result.get("workspace").and_then(Workspace::from_value)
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
                let mut actions = Vec::new();
                if let Some(agent_id) = result.get("agentId").and_then(Value::as_str) {
                    actions.extend(self.remove_agent_and_reselect(agent_id));
                }
                self.status_message = "Tab closed".to_owned();
                actions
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
                if let Some(Modal::Usage(modal)) = &mut self.modal {
                    modal.list = Some(UsageListResult::from_value(&result));
                    modal.list_loading = false;
                    modal.list_refreshing = false;
                    modal.list_error = None;
                }
                Vec::new()
            }
            usage::USAGE_LEDGER_METHOD => {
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
            SCHEDULE_LIST_METHOD => {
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
                self.handle_schedule_delete_result(host_id, &result);
                Vec::new()
            }
            SCHEDULE_CREATE_METHOD
            | SCHEDULE_UPDATE_METHOD
            | SCHEDULE_PAUSE_METHOD
            | SCHEDULE_RESUME_METHOD
            | SCHEDULE_RUN_ONCE_METHOD => {
                self.handle_schedule_mutation_result(host_id, method, &result);
                Vec::new()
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

    fn apply_agent_update(&mut self, params: &Value, host_id: &str) -> Vec<Action> {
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
        if let Some(mut agent) = agent_value.and_then(AgentSnapshot::from_value) {
            agent.host_id = host_id.to_owned();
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
        let mut agent = agent;
        if let Some(existing) = self.agents.iter_mut().find(|a| a.id == agent.id) {
            if agent.host_id.is_empty() {
                agent.host_id = existing.host_id.clone();
            }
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

    pub fn select_workspace(&mut self, workspace_id: String) -> Vec<Action> {
        self.selected_workspace = Some(workspace_id.clone());
        self.mode = InputMode::Normal;
        let ws_agents = self.agents_in_workspace(&workspace_id);
        let preferred = self
            .workspace_active_agent
            .get(&workspace_id)
            .filter(|id| ws_agents.iter().any(|a| &a.id == *id))
            .cloned()
            .or_else(|| ws_agents.first().map(|a| a.id.clone()));
        if let Some(agent_id) = preferred {
            self.select_agent(agent_id)
        } else {
            self.selected_agent = None;
            let mut actions = Vec::new();
            if let Some(old) = self.timeline_subscription_id.take() {
                actions.push(Action::ReleaseSubscription(old));
            }
            self.timeline_subscription_agent = None;
            actions
        }
    }

    pub fn select_agent(&mut self, agent_id: String) -> Vec<Action> {
        if let Some(agent) = self.agent_by_id(&agent_id).cloned() {
            let ws_id = self.agent_workspace_id(&agent);
            self.selected_workspace = Some(ws_id.clone());
            self.workspace_active_agent.insert(ws_id, agent_id.clone());
        }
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
        actions.push(self.fetch_timeline_action(agent_id.clone()));
        actions.push(Action::SubscribeTimeline { agent_id });
        actions
    }

    pub fn move_selection(&mut self, delta: isize) -> Vec<Action> {
        let ids = self.ordered_workspace_ids();
        if ids.is_empty() {
            return Vec::new();
        }
        let current = self
            .selected_workspace
            .as_deref()
            .and_then(|id| ids.iter().position(|item| item == id))
            .unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(ids.len() as isize) as usize;
        if ids[next] == ids[current] && self.selected_workspace.is_some() {
            return Vec::new();
        }
        self.select_workspace(ids[next].clone())
    }

    pub fn move_agent_tab(&mut self, delta: isize) -> Vec<Action> {
        let ids: Vec<String> = self
            .current_workspace_agents()
            .into_iter()
            .map(|a| a.id.clone())
            .collect();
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

    /// 将当前 Agent Tab 在当前 Workspace 内左/右移动一位（`delta` 为 -1 / 1）。
    pub fn move_current_tab(&mut self, delta: isize) -> Vec<Action> {
        let Some(agent_id) = self.selected_agent.clone() else {
            self.status_message = "No agent tab to move".to_owned();
            return Vec::new();
        };
        let Some(workspace_id) = self
            .agent_by_id(&agent_id)
            .map(|agent| self.agent_workspace_id(agent))
        else {
            self.status_message = "No agent tab to move".to_owned();
            return Vec::new();
        };
        let ids: Vec<String> = self
            .agents_in_workspace(&workspace_id)
            .into_iter()
            .map(|agent| agent.id.clone())
            .collect();
        let Some(pos) = ids.iter().position(|id| id == &agent_id) else {
            return Vec::new();
        };
        let target = pos as isize + delta;
        if target < 0 {
            self.status_message = "Tab is already first".to_owned();
            return Vec::new();
        }
        if target >= ids.len() as isize {
            self.status_message = "Tab is already last".to_owned();
            return Vec::new();
        }
        let mut order = ids;
        let moved = order.remove(pos);
        order.insert(target as usize, moved);
        self.workspace_tab_order.insert(workspace_id, order);
        self.status_message = "Tab moved".to_owned();
        Vec::new()
    }

    pub fn select_agent_tab_index(&mut self, index: usize) -> Vec<Action> {
        let agent_id = self
            .current_workspace_agents()
            .get(index)
            .map(|a| a.id.clone());
        match agent_id {
            Some(id) => self.select_agent(id),
            None => Vec::new(),
        }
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
            actions.push(self.fetch_timeline_action(agent_id.clone()));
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

    pub fn archive_current(&mut self) -> Vec<Action> {
        let Some(agent_id) = self.selected_agent.clone() else {
            self.status_message = "No agent tab to close".to_owned();
            return Vec::new();
        };
        self.archive_agent(agent_id)
    }

    pub fn archive_agent(&mut self, agent_id: String) -> Vec<Action> {
        self.status_message = format!("Closing tab {}…", short_id(&agent_id));
        vec![Action::ArchiveAgent { agent_id }]
    }

    /// Open the share-file window: prepare a one-shot drop directory on this
    /// host and hand the user a command to run in their local terminal.
    /// The command is also returned as `CopyText` for OSC 52 delivery.
    pub fn open_share_file_modal(&mut self) -> Vec<Action> {
        if matches!(self.modal, Some(Modal::ShareFile(_))) {
            return Vec::new();
        }
        let short_id = &uuid::Uuid::new_v4().simple().to_string()[..8];
        let drop_dir = std::env::temp_dir()
            .join("ait-tui-share")
            .join(short_id);
        if let Err(error) = std::fs::create_dir_all(&drop_dir) {
            self.status_message = format!("Failed to prepare share folder: {error}");
            return Vec::new();
        }
        let user = std::env::var("USER").unwrap_or_else(|_| "user".to_owned());
        let host = std::fs::read_to_string("/proc/sys/kernel/hostname")
            .ok()
            .and_then(|text| {
                let host = text.trim().to_owned();
                (!host.is_empty()).then_some(host)
            })
            .or_else(|| std::env::var("HOSTNAME").ok())
            .unwrap_or_else(|| "HOST".to_owned());
        let target = format!("{user}@{host}:{}", drop_dir.display());
        let generic_command = format!("scp '<local file path>' {target}");
        let command = format!(
            "f=$(wl-paste 2>/dev/null|head -1);test -z \"$f\"&&f=$(pbpaste 2>/dev/null);f=$(echo \"$f\"|sed 's|^file://||;s/%20/ /g');scp \"$f\" {target}/\"$(basename \"$f\")\""
        );
        self.modal = Some(Modal::ShareFile(ShareFileModal {
            drop_dir,
            command: command.clone(),
            generic_command,
            received: None,
            candidate: None,
            error: None,
        }));
        self.status_message = "Share command copied to clipboard; run it in your local terminal".to_owned();
        vec![Action::CopyText { text: command }]
    }

    /// Close the share window and delete its drop directory.
    pub fn close_share_file_modal(&mut self) -> Vec<Action> {
        if let Some(Modal::ShareFile(modal)) = self.modal.take() {
            let _ = std::fs::remove_dir_all(&modal.drop_dir);
        }
        Vec::new()
    }

    /// Called on every UI tick while the share window is open: a file in the
    /// drop directory counts as received once its size stops changing.
    pub fn poll_share_file(&mut self) {
        let Some(Modal::ShareFile(modal)) = &mut self.modal else {
            return;
        };
        if modal.received.is_some() {
            return;
        }
        let mut found: Option<(PathBuf, u64)> = None;
        if let Ok(entries) = std::fs::read_dir(&modal.drop_dir) {
            let mut paths: Vec<PathBuf> = entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.is_file())
                .collect();
            paths.sort();
            if let Some(path) = paths.into_iter().next() {
                let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                found = Some((path, size));
            }
        }
        match found {
            Some((path, size)) if modal.candidate.as_ref() == Some(&(path.clone(), size)) => {
                modal.received = Some(DraftAttachment {
                    file_name: path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "file".to_owned()),
                    mime_type: mime_for_path(&path),
                    path,
                    size,
                });
                modal.error = None;
            }
            other => {
                modal.candidate = other;
            }
        }
    }

    /// Attach the received file to the current draft and close the window.
    pub fn confirm_share_file_modal(&mut self) -> Vec<Action> {
        let Some(Modal::ShareFile(modal)) = &self.modal else {
            return Vec::new();
        };
        let Some(received) = modal.received.clone() else {
            if let Some(Modal::ShareFile(modal)) = &mut self.modal {
                modal.error =
                    Some("No file received yet — run the command in your local terminal first".to_owned());
            }
            return Vec::new();
        };
        let error = if received.size > MAX_ATTACHMENT_BYTES {
            Some(format!(
                "File too large: {} (max 256 MiB)",
                format_file_size(received.size)
            ))
        } else if received.is_image() && received.size > MAX_IMAGE_ATTACHMENT_BYTES {
            Some(format!(
                "Image too large: {} (max 24 MiB)",
                format_file_size(received.size)
            ))
        } else if !received.is_image() && !self.supports_file_upload() {
            Some("This host does not support file upload — update the host to share files".to_owned())
        } else if self.draft_attachments.len() >= MAX_DRAFT_ATTACHMENTS {
            Some(format!("At most {MAX_DRAFT_ATTACHMENTS} attachments per message"))
        } else {
            None
        };
        if let Some(error) = error {
            if let Some(Modal::ShareFile(modal)) = &mut self.modal {
                modal.error = Some(error);
            }
            return Vec::new();
        }
        let name = received.file_name.clone();
        let size = received.size;
        // Move the file out of the drop dir first: closing the modal deletes
        // the drop dir. Same-filesystem rename, copy as fallback.
        let store_dir = std::env::temp_dir()
            .join("ait-tui-drafts")
            .join(&uuid::Uuid::new_v4().simple().to_string()[..8]);
        let mut received = received;
        let dest = store_dir.join(&received.file_name);
        let stored = std::fs::create_dir_all(&store_dir)
            .and_then(|()| std::fs::rename(&received.path, &dest))
            .or_else(|_| std::fs::copy(&received.path, &dest).map(|_| ()));
        if let Err(error) = stored {
            if let Some(Modal::ShareFile(modal)) = &mut self.modal {
                modal.error = Some(format!("Failed to keep the received file: {error}"));
            }
            return Vec::new();
        }
        received.path = dest;
        self.draft_attachments.push(received);
        self.close_share_file_modal();
        self.status_message = format!(
            "Attached {name} ({}) — it is sent with your next message",
            format_file_size(size)
        );
        Vec::new()
    }

    pub fn remove_last_draft_attachment(&mut self) {
        match self.draft_attachments.pop() {
            Some(removed) => {
                let _ = std::fs::remove_file(&removed.path);
                self.status_message = format!("Removed attachment {}", removed.file_name);
            }
            None => {
                self.status_message = "No attachment to remove".to_owned();
            }
        }
    }

    pub fn clear_draft_attachments(&mut self) {
        for attachment in self.draft_attachments.drain(..) {
            let _ = std::fs::remove_file(&attachment.path);
        }
    }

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
        vec![Action::ArchiveWorkspace { workspace_id }]
    }

    fn remove_workspace_and_reselect(&mut self, workspace_id: &str) -> Vec<Action> {
        if workspace_id == OTHER_WORKSPACE_ID {
            return Vec::new();
        }
        let was_selected = self.selected_workspace.as_deref() == Some(workspace_id);
        let ordered_before = self.ordered_workspace_ids();
        let closed_idx = ordered_before.iter().position(|id| id == workspace_id);
        let removed_agents: Vec<String> = self
            .agents_in_workspace(workspace_id)
            .iter()
            .map(|agent| agent.id.clone())
            .collect();
        self.workspaces.retain(|ws| ws.id != workspace_id);
        for agent_id in &removed_agents {
            self.agents.retain(|agent| &agent.id != agent_id);
            self.timelines.remove(agent_id);
            self.timeline_views.remove(agent_id);
        }
        self.workspace_active_agent.remove(workspace_id);
        self.workspace_tab_order.remove(workspace_id);
        if !was_selected {
            return Vec::new();
        }
        let remaining: Vec<String> = ordered_before
            .into_iter()
            .filter(|id| id != workspace_id)
            .collect();
        if let Some(next_id) = closed_idx
            .and_then(|idx| {
                remaining
                    .get(idx)
                    .or_else(|| idx.checked_sub(1).and_then(|p| remaining.get(p)))
            })
            .or_else(|| remaining.first())
            .cloned()
            .or_else(|| self.workspaces.first().map(|ws| ws.id.clone()))
        {
            return self.select_workspace(next_id);
        }
        self.selected_workspace = None;
        self.selected_agent = None;
        let mut actions = Vec::new();
        if let Some(old) = self.timeline_subscription_id.take() {
            actions.push(Action::ReleaseSubscription(old));
        }
        self.timeline_subscription_agent = None;
        actions
    }

    pub fn open_model_picker(&mut self) -> Vec<Action> {
        let Some(agent) = self.current_agent().cloned() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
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
            vec![Action::FetchModels {
                provider: agent.provider,
            }]
        } else {
            Vec::new()
        }
    }

    pub fn open_thinking_picker(&mut self) -> Vec<Action> {
        let Some(agent) = self.current_agent().cloned() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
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
            vec![Action::FetchModels {
                provider: agent.provider,
            }]
        } else {
            Vec::new()
        }
    }

    pub fn open_mode_picker(&mut self) -> Vec<Action> {
        let Some(agent) = self.current_agent().cloned() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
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
                if let Some(agent) = self.agents.iter_mut().find(|a| a.id == picker.agent_id) {
                    agent.model = Some(option.id.clone());
                }
                self.status_message = format!("Switching model to {}…", option.label);
                vec![Action::SetAgentModel {
                    agent_id: picker.agent_id,
                    model_id: option.id,
                }]
            }
            PickerKind::Thinking => {
                let value = if option.id == "__default__" {
                    None
                } else {
                    Some(option.id.clone())
                };
                if let Some(agent) = self.agents.iter_mut().find(|a| a.id == picker.agent_id) {
                    agent.thinking = value.clone();
                }
                self.status_message = format!("Switching thinking to {}…", option.label);
                vec![Action::SetAgentThinking {
                    agent_id: picker.agent_id,
                    thinking_option_id: value,
                }]
            }
            PickerKind::Mode => {
                if let Some(agent) = self.agents.iter_mut().find(|a| a.id == picker.agent_id) {
                    agent.mode_id = Some(option.id.clone());
                    agent.mode = Some(option.label.clone());
                }
                self.status_message = format!("Switching mode to {}…", option.label);
                vec![Action::SetAgentMode {
                    agent_id: picker.agent_id,
                    mode_id: option.id,
                }]
            }
        }
    }

    fn remove_agent_and_reselect(&mut self, agent_id: &str) -> Vec<Action> {
        let was_selected = self.selected_agent.as_deref() == Some(agent_id);
        let ws_id = self
            .agent_by_id(agent_id)
            .map(|a| self.agent_workspace_id(a))
            .or_else(|| self.selected_workspace.clone());
        let prev_neighbors: Vec<String> = ws_id
            .as_deref()
            .map(|id| {
                self.agents_in_workspace(id)
                    .into_iter()
                    .map(|a| a.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        let closed_idx = prev_neighbors.iter().position(|id| id == agent_id);

        self.agents.retain(|a| a.id != agent_id);
        self.timelines.remove(agent_id);
        self.timeline_views.remove(agent_id);
        self.workspace_active_agent.retain(|_, v| v != agent_id);

        if !was_selected {
            return Vec::new();
        }

        let remaining: Vec<String> = prev_neighbors
            .into_iter()
            .filter(|id| id != agent_id)
            .collect();
        if let Some(next_id) = closed_idx
            .and_then(|idx| {
                remaining
                    .get(idx)
                    .or_else(|| idx.checked_sub(1).and_then(|p| remaining.get(p)))
            })
            .or_else(|| remaining.first())
            .cloned()
        {
            return self.select_agent(next_id);
        }

        self.selected_agent = None;
        let mut actions = Vec::new();
        if let Some(old) = self.timeline_subscription_id.take() {
            actions.push(Action::ReleaseSubscription(old));
        }
        self.timeline_subscription_agent = None;
        actions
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
        self.send_composer_with_behavior(None)
    }

    /// Ctrl+Enter: queue the draft behind the active turn when the agent is running.
    pub fn queue_current_composer(&mut self) -> Vec<Action> {
        let behavior = self
            .current_agent_running()
            .then_some("queue")
            .map(str::to_owned);
        self.send_composer_with_behavior(behavior)
    }

    fn send_composer_with_behavior(&mut self, active_turn_behavior: Option<String>) -> Vec<Action> {
        let Some(agent_id) = self.selected_agent.clone() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if self.pending_send.is_some() {
            self.status_message = "Waiting for the previous upload to finish…".to_owned();
            return Vec::new();
        }
        let text = self.composer.text().to_owned();
        if text.trim().is_empty() && self.draft_attachments.is_empty() {
            self.status_message = "Empty message not sent".to_owned();
            return Vec::new();
        }
        // Images go inline as base64; other files upload first and the
        // returned `uploaded_file` attachments ride along with the message.
        let mut images: Vec<Value> = Vec::new();
        let mut files: Vec<DraftAttachment> = Vec::new();
        for attachment in &self.draft_attachments {
            if attachment.is_image() {
                match std::fs::read(&attachment.path) {
                    Ok(bytes) => images.push(json!({
                        "data": BASE64.encode(bytes),
                        "mimeType": attachment.mime_type,
                    })),
                    Err(error) => {
                        self.status_message =
                            format!("Cannot read attached file {}: {error}", attachment.file_name);
                        return Vec::new();
                    }
                }
            } else {
                files.push(attachment.clone());
            }
        }
        if !files.is_empty() && self.host_for_agent(&agent_id) != LOCAL_HOST_ID {
            // Uploaded files land on the local daemon; a remote-host agent
            // could not read them back by path. Images (inline) still work.
            self.status_message =
                "File attachments only work with local agents; remove the file or pick a local agent"
                    .to_owned();
            return Vec::new();
        }
        let original = self.draft_attachments.clone();
        let text = self.composer.take();
        let queued = active_turn_behavior.as_deref() == Some("queue");
        let verb = if queued { "Message queued" } else { "Sending message…" };
        if files.is_empty() {
            self.clear_draft_attachments();
            self.status_message = verb.to_owned();
            return vec![Action::SendMessage {
                agent_id,
                text,
                active_turn_behavior,
                images,
                attachments: Vec::new(),
            }];
        }
        self.draft_attachments.clear();
        self.pending_send = Some(PendingSend {
            agent_id,
            text,
            active_turn_behavior,
            images,
            files,
            uploaded: Vec::new(),
            original,
        });
        self.status_message = "Uploading attachment…".to_owned();
        self.next_upload_action().into_iter().collect()
    }

    fn next_upload_action(&mut self) -> Option<Action> {
        let pending = self.pending_send.as_mut()?;
        let file = pending.files.first()?.clone();
        let request_id = uuid::Uuid::new_v4().to_string();
        let action = Action::UploadFile {
            request_id,
            params: json!({
                "fileName": file.file_name,
                "mimeType": file.mime_type,
                "size": file.size,
                "modifiedAt": chrono::Utc::now().to_rfc3339(),
            }),
            path: file.path.clone(),
        };
        if let Some(pending) = self.pending_send.as_mut() {
            pending.files.remove(0);
        }
        Some(action)
    }

    fn finalize_pending_send(&mut self) -> Vec<Action> {
        let Some(pending) = self.pending_send.take() else {
            return Vec::new();
        };
        for attachment in &pending.original {
            let _ = std::fs::remove_file(&attachment.path);
        }
        let queued = pending.active_turn_behavior.as_deref() == Some("queue");
        self.status_message = if queued {
            "Message queued".to_owned()
        } else {
            "Sending message…".to_owned()
        };
        vec![Action::SendMessage {
            agent_id: pending.agent_id,
            text: pending.text,
            active_turn_behavior: pending.active_turn_behavior,
            images: pending.images,
            attachments: pending.uploaded,
        }]
    }

    fn fail_pending_send(&mut self, message: String) {
        let Some(pending) = self.pending_send.take() else {
            return;
        };
        self.composer.set_text(pending.text);
        self.draft_attachments = pending.original;
        self.status_message = message;
    }

    pub fn open_rename_agent_modal(&mut self) -> Vec<Action> {
        let Some(agent) = self.current_agent().cloned() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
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
        vec![Action::Request {
            method: "agent.update.request".to_owned(),
            params: json!({ "agentId": agent_id, "name": name }),
        }]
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
            modal.path.set_text(path);
        }
        modal.hosts = self.hosts.clone();
        if modal.hosts.is_empty() {
            modal.hosts.push(HostInfo {
                id: LOCAL_HOST_ID.to_owned(),
                label: "Local".to_owned(),
                server_id: self.local_server_id.clone(),
            });
        }
        // Default to the host owning the currently selected workspace.
        let current_host = self
            .selected_workspace
            .as_deref()
            .map(|workspace_id| self.host_for_workspace(workspace_id));
        modal.host_idx = current_host
            .and_then(|host_id| {
                modal
                    .hosts
                    .iter()
                    .position(|host| host.id == host_id)
            })
            .unwrap_or(0);
        self.modal = Some(Modal::NewWorkspace(modal));
        self.mode = InputMode::Normal;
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
        }
        self.status_message = "Creating workspace…".to_owned();
        if host_id == LOCAL_HOST_ID {
            vec![Action::Request {
                method: "workspace.create.request".to_owned(),
                params,
            }]
        } else {
            vec![Action::RequestTo {
                host_id,
                method: "workspace.create.request".to_owned(),
                params,
            }]
        }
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
        self.modal = Some(Modal::NewAgent(NewAgentModal {
            providers_loading: true,
            // 默认聚焦全局模型搜索：打开即可按名称搜索模型；Tab 进入 Prompt。
            focus: ModalFocus::Search,
            desired_provider,
            desired_model,
            models: cached_models,
            model_idx,
            models_loading,
            ..Default::default()
        }));
        vec![Action::FetchProviders]
    }

    pub fn move_new_agent_search(&mut self, delta: isize) {
        if let Some(Modal::NewAgent(modal)) = &mut self.modal {
            let count = modal.global_matches(&self.provider_models_cache).len();
            modal.move_search(delta, count);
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

    pub fn submit_new_agent_modal(&mut self) -> Vec<Action> {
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
            None => match desired_provider.filter(|name| !name.trim().is_empty()) {
                Some(name) => name,
                None => {
                    if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                        modal.error = Some("Select a provider first".to_owned());
                    }
                    return Vec::new();
                }
            },
        };
        let model = modal
            .selected_model()
            .map(|model| model.id.clone())
            .or_else(|| modal.desired_model.clone());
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
        self.last_agent_selection = Some((provider_name.clone(), model.clone()));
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

fn thinking_options_for_model(
    models: &[ModelInfo],
    current_model: Option<&str>,
) -> Vec<SelectOption> {
    if let Some(model_id) = current_model
        && let Some(model) = models.iter().find(|m| m.id == model_id)
        && !model.thinking_options.is_empty()
    {
        return model.thinking_options.clone();
    }
    if let Some(model) = models.iter().find(|m| !m.thinking_options.is_empty()) {
        return model.thinking_options.clone();
    }
    vec![SelectOption {
        id: "__default__".to_owned(),
        label: "Default".to_owned(),
    }]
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
        assert!(actions.iter().any(
            |a| matches!(a, Action::FetchTimeline { agent_id, allow_cached } if agent_id == "a1" && !allow_cached)
        ));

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

    #[test]
    fn cached_timeline_page_is_shown_then_revalidated() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "0.3.21",
                "features": ["agent-timeline-cached-reads-v1"]
            }),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: Vec::new(),
        });
        assert!(state.supports_cached_timeline());

        let actions = state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "opencode", "status": "idle",
                              "title": "cached", "pendingPermissions": []}
                }]
            }),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::FetchTimeline { agent_id, allow_cached: true } if agent_id == "a1"
        )));

        let actions = state.on_rpc_result(
            "agent.timeline.get.request",
            json!({
                "agentId": "a1",
                "epoch": "e1",
                "historyNeedsRefresh": true,
                "entries": [{
                    "provider": "opencode", "timestamp": "t1",
                    "seqStart": 1, "seqEnd": 1,
                    "item": {"type": "user_message", "text": "history"}
                }]
            }),
        );
        assert_eq!(state.current_timeline().unwrap().entries.len(), 1);
        assert!(matches!(
            actions.as_slice(),
            [Action::FetchTimeline { agent_id, allow_cached: false }] if agent_id == "a1"
        ));

        let actions = state.on_rpc_result(
            "agent.timeline.get.request",
            json!({
                "agentId": "a1",
                "epoch": "e1",
                "entries": [{
                    "provider": "opencode", "timestamp": "t1",
                    "seqStart": 1, "seqEnd": 1,
                    "item": {"type": "user_message", "text": "history"}
                }]
            }),
        );
        assert!(actions.is_empty());
        assert_eq!(state.current_timeline().unwrap().entries.len(), 1);
    }

    #[test]
    fn online_modal_selects_entry_and_handles_custom_url() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.open_online_modal();
        assert!(matches!(state.modal, Some(Modal::Online(_))));
        state.move_online_choice(2);
        let actions = state.confirm_online_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::OnlineLogin {
                entry: OnlineEntry::Global,
                manual: false
            }]
        ));
        assert!(state.online_active);
        assert_eq!(state.online.phase, OnlinePhase::SigningIn);
        let actions = state.online_logout();
        assert!(matches!(actions.as_slice(), [Action::OnlineLogout]));
        assert!(!state.online_active);

        state.open_online_modal();
        if let Some(Modal::Online(modal)) = &mut state.modal {
            modal.choice = 3;
            modal.editing_custom = false;
            modal.custom_url = Composer::default();
            modal.error = None;
        }
        assert!(state.confirm_online_modal().is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::Online(modal)) if modal.editing_custom
        ));
        for ch in "https://example.org/api".chars() {
            if let Some(Modal::Online(modal)) = &mut state.modal {
                modal.custom_url.insert_char(ch);
            }
        }
        let actions = state.confirm_online_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::OnlineLogin { entry: OnlineEntry::Custom(center), manual: false }]
                if center == "https://example.org/api"
        ));

        state.online_logout();
        state.apply_online_snapshot(OnlineSnapshot {
            center: "https://aitapp.cn/api".to_owned(),
            name: "User".to_owned(),
            phase: OnlinePhase::Online,
            ..Default::default()
        });
        assert!(state.online_active);
        assert_eq!(state.online.name, "User");
        state.apply_online_snapshot(OnlineSnapshot::default());
        assert!(!state.online_active);
    }

    #[test]
    fn new_agent_defaults_to_last_selected_agent_and_keeps_selection_after_lists_load() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "opencode", "model": "m2",
                              "cwd": "/tmp/w", "status": "idle",
                              "title": "current", "pendingPermissions": []}
                }]
            }),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        state.provider_models_cache.insert(
            "opencode".to_owned(),
            vec![
                ModelInfo {
                    id: "m1".to_owned(),
                    label: "M1".to_owned(),
                    thinking_options: vec![],
                },
                ModelInfo {
                    id: "m2".to_owned(),
                    label: "M2".to_owned(),
                    thinking_options: vec![],
                },
            ],
        );

        let actions = state.open_new_agent_modal();
        assert!(matches!(actions.as_slice(), [Action::FetchProviders]));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.focus, ModalFocus::Search);
        assert_eq!(modal.desired_provider.as_deref(), Some("opencode"));
        assert_eq!(modal.desired_model.as_deref(), Some("m2"));
        assert_eq!(modal.model_idx, 1);
        assert_eq!(modal.models.len(), 2);

        // providers 到达后仍定位到上次的 provider，并为全部可用 provider
        // 拉取模型（未缓存的 codex + 当前选中的 opencode 刷新）。
        let actions = state.on_rpc_result(
            "provider.available.list.request",
            json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true}
            ]}),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::FetchModels { provider: first }, Action::FetchModels { provider: second }]
                if first == "codex" && second == "opencode"
        ));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.provider_idx, 1);
        assert_eq!(modal.desired_model.as_deref(), Some("m2"));
        assert_eq!(modal.focus, ModalFocus::Search);

        // 最新模型列表返回后按 id 保持上次模型选中。
        state.on_rpc_result(
            "provider.models.list.request",
            json!({
                "provider": "opencode",
                "models": [
                    {"id": "m0", "label": "M0"},
                    {"id": "m1", "label": "M1"},
                    {"id": "m2", "label": "M2"}
                ]
            }),
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.model_idx, 2);
        assert_eq!(modal.desired_model.as_deref(), Some("m2"));
    }

    #[test]
    fn new_agent_global_model_search_matches_across_providers_and_applies_selection() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "opencode", "model": "m1",
                              "cwd": "/tmp/w", "status": "idle",
                              "title": "current", "pendingPermissions": []}
                }]
            }),
        );
        state.provider_models_cache.insert(
            "codex".to_owned(),
            vec![ModelInfo {
                id: "gpt-5".to_owned(),
                label: "GPT-5".to_owned(),
                thinking_options: vec![],
            }],
        );
        state.provider_models_cache.insert(
            "opencode".to_owned(),
            vec![ModelInfo {
                id: "m1".to_owned(),
                label: "Model One".to_owned(),
                thinking_options: vec![],
            }],
        );
        state.open_new_agent_modal();
        state.on_rpc_result(
            "provider.available.list.request",
            json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true}
            ]}),
        );
        // 其他 provider 的模型响应不应覆盖当前选中 provider 的模型列表。
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [{"id": "gpt-5", "label": "GPT-5"}]}),
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.models.first().map(|m| m.id.as_str()), Some("m1"));
        let all = modal.global_matches(&state.provider_models_cache);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].0, "codex");
        assert_eq!(all[1].0, "opencode");

        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.focus = ModalFocus::Search;
            modal.search_filter = "gpt".to_owned();
        }
        state.move_new_agent_search(1);
        assert!(state.choose_new_agent_search_match());
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.focus, ModalFocus::Prompt);
        assert_eq!(modal.desired_provider.as_deref(), Some("codex"));
        assert_eq!(modal.desired_model.as_deref(), Some("gpt-5"));
        assert_eq!(modal.models.first().map(|m| m.id.as_str()), Some("gpt-5"));
        assert!(modal.search_filter.is_empty());

        let actions = state.submit_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::CreateAgent { provider, model, .. }]
                if provider == "codex" && model.as_deref() == Some("gpt-5")
        ));
    }

    #[test]
    fn new_agent_can_submit_with_last_agent_before_provider_lists_load() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "codex", "model": "gpt-5",
                              "cwd": "/tmp/w", "status": "idle",
                              "title": "current", "pendingPermissions": []}
                }]
            }),
        );
        state.open_new_agent_modal();
        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.prompt.set_text("fix login");
        }
        // providers/models 列表都还没返回，直接提交也应使用上次 Agent 的配置。
        let actions = state.submit_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::CreateAgent { provider, model, prompt, .. }]
                if provider == "codex" && model.as_deref() == Some("gpt-5") && prompt == "fix login"
        ));
        assert_eq!(
            state.last_agent_selection,
            Some(("codex".to_owned(), Some("gpt-5".to_owned())))
        );
    }

    #[test]
    fn move_current_tab_reorders_tabs_and_keeps_explicit_order() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        }];
        let agent = |id: &str, updated_at: &str| AgentSnapshot {
            id: id.to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            updated_at: Some(updated_at.to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        };
        state.agents = vec![
            agent("a1", "2026-12-19T10:00:03Z"),
            agent("a2", "2026-12-19T10:00:02Z"),
            agent("a3", "2026-12-19T10:00:01Z"),
        ];
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("a1".to_owned());

        let ids = |state: &AppState| -> Vec<String> {
            state
                .agents_in_workspace("w1")
                .into_iter()
                .map(|agent| agent.id.clone())
                .collect()
        };
        assert_eq!(ids(&state), ["a1", "a2", "a3"]);

        // 向右移动 a1 一位，再右移一次到末尾。
        state.move_current_tab(1);
        assert_eq!(ids(&state), ["a2", "a1", "a3"]);
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        state.move_current_tab(1);
        assert_eq!(ids(&state), ["a2", "a3", "a1"]);

        // 到边界后保持顺序并提示。
        state.move_current_tab(1);
        assert_eq!(ids(&state), ["a2", "a3", "a1"]);
        assert_eq!(state.status_message, "Tab is already last");

        // 向左移动。
        state.move_current_tab(-1);
        assert_eq!(ids(&state), ["a2", "a1", "a3"]);
        state.move_current_tab(-1);
        assert_eq!(ids(&state), ["a1", "a2", "a3"]);
        state.move_current_tab(-1);
        assert_eq!(ids(&state), ["a1", "a2", "a3"]);
        assert_eq!(state.status_message, "Tab is already first");

        // 某个 Agent 的 updated_at 变新也不会打乱用户排序。
        state.move_current_tab(1);
        if let Some(agent) = state.agents.iter_mut().find(|agent| agent.id == "a3") {
            agent.updated_at = Some("2026-12-19T11:00:00Z".to_owned());
        }
        assert_eq!(ids(&state), ["a2", "a1", "a3"]);
    }

    #[test]
    fn rename_agent_modal_submits_update_and_applies_result() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        }];
        state.agents = vec![AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            title: Some("old title".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("a1".to_owned());

        state.open_rename_agent_modal();
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameAgent(modal)) if modal.name.text() == "old title"
        ));
        if let Some(Modal::RenameAgent(modal)) = &mut state.modal {
            modal.name.set_text("new title");
        }
        let actions = state.submit_rename_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == "agent.update.request"
                    && params["agentId"] == "a1"
                    && params["name"] == "new title"
        ));
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameAgent(modal)) if modal.pending
        ));
        // pending 期间重复提交无效果。
        assert!(state.submit_rename_agent_modal().is_empty());

        state.on_rpc_result(
            "agent.update.request",
            json!({"agentId": "a1", "accepted": true}),
        );
        assert!(state.modal.is_none());
        assert_eq!(
            state.agent_by_id("a1").unwrap().title.as_deref(),
            Some("new title")
        );
        assert_eq!(state.status_message, "Tab renamed");
    }

    #[test]
    fn rename_agent_modal_rejects_empty_name_and_shows_failure() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        }];
        state.agents = vec![AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            title: Some("old".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("a1".to_owned());

        state.open_rename_agent_modal();
        if let Some(Modal::RenameAgent(modal)) = &mut state.modal {
            modal.name.set_text("   ");
        }
        assert!(state.submit_rename_agent_modal().is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameAgent(modal))
                if modal.error.as_deref() == Some("Tab name cannot be empty")
        ));

        if let Some(Modal::RenameAgent(modal)) = &mut state.modal {
            modal.name.set_text("new");
        }
        state.submit_rename_agent_modal();
        state.on_rpc_result(
            "agent.update.request",
            json!({"agentId": "a1", "accepted": false, "error": "Agent not found"}),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameAgent(modal))
                if !modal.pending && modal.error.as_deref() == Some("Agent not found")
        ));
        assert_eq!(
            state.agent_by_id("a1").unwrap().title.as_deref(),
            Some("old")
        );
    }

    #[test]
    fn online_modal_restores_saved_custom_service_entry() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.online_saved = crate::online::SavedEntry {
            mode: "custom".to_owned(),
            center: Some("https://ait.example.com/api".to_owned()),
        };
        state.open_online_modal();
        let Some(Modal::Online(modal)) = &state.modal else {
            panic!("online modal");
        };
        assert_eq!(modal.choice, 3);
        assert_eq!(modal.custom_url.text(), "https://ait.example.com/api");
        let actions = state.confirm_online_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::OnlineLogin { entry: OnlineEntry::Custom(center), .. }]
                if center == "https://ait.example.com/api"
        ));
        state.online_logout();
        state.online_saved = crate::online::SavedEntry::default();
        state.open_online_modal();
        state.edit_online_custom();
        assert!(matches!(
            &state.modal,
            Some(Modal::Online(modal)) if modal.editing_custom && modal.choice == 3
        ));
    }

    #[test]
    fn online_manual_mode_pastes_callback_and_copies_url() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.open_online_modal();
        if let Some(Modal::Online(modal)) = &mut state.modal {
            modal.manual = false;
        }
        state.online_toggle_manual();
        assert!(matches!(
            &state.modal,
            Some(Modal::Online(modal)) if modal.manual
        ));
        let actions = state.confirm_online_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::OnlineLogin {
                entry: OnlineEntry::Auto,
                manual: true
            }]
        ));
        state.apply_online_snapshot(OnlineSnapshot {
            center: "https://aitapp.cn/api".to_owned(),
            phase: OnlinePhase::SigningIn,
            browser_url: Some("https://aitapp.cn/api/v1/auth/authorize?x=1".to_owned()),
            manual_callback: true,
            awaiting_callback: true,
            ..Default::default()
        });
        let actions = state.copy_online_url();
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text.contains("/v1/auth/authorize")
        ));
        for ch in "https://aitapp.cn/dash?code=abc&state=s".chars() {
            if let Some(Modal::Online(modal)) = &mut state.modal {
                modal.callback_url.insert_char(ch);
            }
        }
        let actions = state.submit_online_callback();
        assert!(matches!(
            actions.as_slice(),
            [Action::OnlineCallback { url }] if url.contains("code=abc")
        ));
    }

    #[test]
    fn cancel_current_stops_running_agent_and_applies_response() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(
            AgentSnapshot::from_value(&json!({
                "id": "a1",
                "provider": "opencode",
                "status": "running",
                "title": "working",
                "pendingPermissions": []
            }))
            .unwrap(),
        );
        state.selected_agent = Some("a1".to_owned());

        let actions = state.cancel_current();
        assert!(matches!(
            actions.as_slice(),
            [Action::CancelAgent { agent_id }] if agent_id == "a1"
        ));
        assert_eq!(state.status_message, "Cancelling agent…");

        state.on_rpc_result(
            "agent.cancel.request",
            json!({
                "agentId": "a1",
                "error": null,
                "agent": {
                    "id": "a1",
                    "provider": "opencode",
                    "status": "idle",
                    "title": "working",
                    "pendingPermissions": []
                }
            }),
        );
        assert_eq!(state.current_agent().unwrap().status, "idle");
        assert_eq!(state.status_message, "Agent stopped");
        assert!(state.cancel_current().is_empty());
        assert_eq!(state.status_message, "Agent is idle; nothing to cancel");
    }

    #[test]
    fn usage_modal_requests_quota_and_ledger_and_handles_results() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "0.3.21",
                "features": [],
                "implemented_capabilities": [
                    "provider.usage.list.request",
                    "provider.usage.ledger.request"
                ]
            }),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: vec![],
        });
        assert!(state.supports_usage_list());
        assert!(state.supports_usage_ledger());

        let actions = state.open_usage_modal();
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            Action::Request { method, params }
                if method == "provider.usage.list.request" && params == &json!({})
        ));
        assert!(matches!(
            &actions[1],
            Action::Request { method, params }
                if method == "provider.usage.ledger.request"
                    && params["groupBy"] == json!(["provider", "model", "day"])
                    && params["from"].as_i64().unwrap() < params["to"].as_i64().unwrap()
        ));

        state.on_rpc_result(
            "provider.usage.list.request",
            json!({
                "fetchedAt": "2026-12-19T11:34:42Z",
                "providers": [{
                    "providerId": "minimax-code",
                    "displayName": "MiniMax Code",
                    "status": "available",
                    "planLabel": "Go",
                    "windows": [{
                        "id": "five_hour", "label": "5 hours", "shortLabel": "5h",
                        "usedPct": 27.7
                    }]
                }, {
                    "providerId": "hidden",
                    "displayName": "Hidden",
                    "status": "unavailable"
                }]
            }),
        );
        let Some(Modal::Usage(modal)) = &state.modal else {
            panic!("usage modal closed");
        };
        assert!(!modal.list_loading);
        assert_eq!(modal.list.as_ref().unwrap().reports.len(), 1);

        // Switching range while the default request is still in flight is deferred: no second
        // request goes out until the in-flight one is answered.
        let deferred = state.set_usage_range(UsageRange::Hours24);
        assert!(deferred.is_empty());
        // The in-flight request for the previous range is answered first: its result is dropped
        // and a fresh request for the newly selected range is issued.
        let refetch = state.on_rpc_result(
            "provider.usage.ledger.request",
            json!({
                "rows": [{
                    "key": {"provider": "codex", "model": "gpt-5", "day": "2026-12-18"},
                    "calls": 1, "requests": 1, "inputTokens": 10, "outputTokens": 5
                }],
                "since": 1_700_000_000_000i64
            }),
        );
        assert!(matches!(
            refetch.as_slice(),
            [Action::Request { method, params }]
                if method == "provider.usage.ledger.request"
                    && params["to"].as_i64().unwrap() - params["from"].as_i64().unwrap()
                        == UsageRange::Hours24.duration_ms()
        ));
        state.on_rpc_result(
            "provider.usage.ledger.request",
            json!({
                "rows": [{
                    "key": {"provider": "codex", "model": "gpt-5", "day": "2026-12-18"},
                    "calls": 1, "requests": 1, "inputTokens": 10, "outputTokens": 5
                }],
                "since": 1_700_000_000_000i64
            }),
        );
        let Some(Modal::Usage(modal)) = &state.modal else {
            panic!("usage modal closed");
        };
        assert!(!modal.ledger_loading);
        let history = modal.ledger.as_ref().unwrap().history();
        assert_eq!(history.totals.total_tokens(), 15);
        assert_eq!(history.by_model.len(), 1);
    }

    #[test]
    fn usage_modal_requires_host_usage_capability() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "0.3.21",
                "features": [],
                "implemented_capabilities": ["workspace.list.request"]
            }),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: vec![],
        });
        assert!(state.open_usage_modal().is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::Usage(modal)) if !modal.supports_list
        ));
        assert!(state.refresh_usage_modal().is_empty());
        assert!(state.set_usage_range(UsageRange::Days30).is_empty());
    }

    #[test]
    fn remote_host_lists_merge_and_group_by_host() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "workspace.list.request",
            json!({"entries": [{
                "id": "wks-local", "name": "local-proj",
                "workspaceDirectory": "/tmp/local", "status": "done"
            }]}),
        );
        let status_before = state.status_message.clone();
        let actions = state.on_client_event(ClientEvent::Connected {
            host_id: "node-1".to_owned(),
            url: "t14".to_owned(),
            server_info: json!({"version": "0.3.21"}),
            connection_id: "conn-remote".to_owned(),
            negotiated_capabilities: Vec::new(),
        });
        // Remote bootstrap is routed to that host and leaves local status alone.
        assert_eq!(state.status_message, status_before);
        assert_eq!(actions.len(), 2);
        assert!(actions.iter().all(|action| matches!(
            action,
            Action::RequestTo { host_id, .. } if host_id == "node-1"
        )));

        state.on_rpc_result_for_host(
            "workspace.list.request",
            json!({"entries": [{
                "id": "wks-remote", "name": "remote-proj",
                "workspaceDirectory": "/tmp/remote", "status": "done"
            }]}),
            "node-1",
        );
        assert_eq!(state.workspaces.len(), 2, "local entries survive remote list");
        let remote = state
            .workspaces
            .iter()
            .find(|workspace| workspace.id == "wks-remote")
            .expect("remote workspace");
        assert_eq!(remote.host_id, "node-1");

        // Status grouping tags each row with its host name for the sidebar.
        state.sidebar_group_mode = SidebarGroupMode::Status;
        let status_groups = state.sidebar_groups();
        let status_rows: Vec<(String, String)> = status_groups
            .iter()
            .flat_map(|group| group.items.iter())
            .map(|item| (item.workspace_id.clone(), item.host_label.clone()))
            .collect();
        assert!(status_rows.contains(&("wks-local".to_owned(), "Local".to_owned())));
        assert!(status_rows.contains(&("wks-remote".to_owned(), "t14".to_owned())));

        state.sidebar_group_mode = SidebarGroupMode::Host;
        let groups = state.sidebar_groups();
        let labels: Vec<&str> = groups.iter().map(|group| group.label.as_str()).collect();
        assert_eq!(labels, ["Local", "t14"]);
        assert_eq!(groups[0].items[0].workspace_id, "wks-local");
        assert_eq!(groups[1].items[0].workspace_id, "wks-remote");
        // Host grouping's header already names the host; rows stay clean.
        assert!(groups[1].items[0].host_label.is_empty());
        assert_eq!(SidebarGroupMode::Project.toggle(), SidebarGroupMode::Host);
        assert_eq!(SidebarGroupMode::Host.toggle(), SidebarGroupMode::Status);
    }

    #[test]
    fn local_daemon_online_twin_is_deduped_by_server_id() {
        use crate::online::{Host as OnlineHost, Snapshot as OnlineSnapshot};

        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({"version": "0.3.21", "server_id": "srv-local"}),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: Vec::new(),
        });
        let mk_host = |name: &str, node: &str, server: &str| OnlineHost {
            host_id: format!("host-{name}"),
            name: name.to_owned(),
            node_id: Some(node.to_owned()),
            server_id: Some(server.to_owned()),
            instance_id: Some("inst".to_owned()),
            state: "online".to_owned(),
            ..Default::default()
        };
        state.apply_online_snapshot(OnlineSnapshot {
            phase: crate::online::Phase::Online,
            own_node: Some("node-tui".to_owned()),
            hosts: vec![
                mk_host("t14-daemon", "node-dup", "srv-local"),
                mk_host("e490", "node-1", "srv-remote"),
            ],
            ..Default::default()
        });
        let ids: Vec<&str> = state.hosts.iter().map(|host| host.id.as_str()).collect();
        assert_eq!(ids, ["local", "node-1"], "local twin node-dup excluded");

        // Even if a duplicate session slips through, its lists are dropped.
        state.hosts.push(HostInfo {
            id: "node-dup".to_owned(),
            label: "t14-daemon".to_owned(),
            server_id: "srv-local".to_owned(),
        });
        assert!(state.is_local_duplicate_host("node-dup"));
        state.on_rpc_result_for_host(
            "workspace.list.request",
            json!({"entries": [{
                "id": "wks-dup", "name": "dup-proj",
                "workspaceDirectory": "/tmp/dup", "status": "done"
            }]}),
            "node-dup",
        );
        assert!(
            !state.workspaces.iter().any(|w| w.id == "wks-dup"),
            "duplicate host list must not enter the sidebar"
        );

        // Teardown of a remote task drops its records (abort path).
        state.on_rpc_result_for_host(
            "workspace.list.request",
            json!({"entries": [{
                "id": "wks-remote", "name": "remote-proj",
                "workspaceDirectory": "/tmp/remote", "status": "done"
            }]}),
            "node-1",
        );
        assert!(state.workspaces.iter().any(|w| w.id == "wks-remote"));
        state.remove_host_records("node-1");
        assert!(!state.workspaces.iter().any(|w| w.id == "wks-remote"));
    }

    #[test]
    fn send_with_image_attachment_inlines_base64() {
        use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

        let dir = std::env::temp_dir().join(format!("ait-tui-attach-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shot.png");
        std::fs::write(&path, b"\x89PNGdata").unwrap();

        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        state.agents.push(AgentSnapshot::from_value(&json!({
            "id": "agent-1", "provider": "codex", "status": "idle", "title": "t"
        })).unwrap());
        state.draft_attachments.push(DraftAttachment {
            path: path.clone(),
            file_name: "shot.png".to_owned(),
            mime_type: "image/png".to_owned(),
            size: 8,
        });
        state.composer.set_text("看图");

        let actions = state.send_current_composer();
        assert_eq!(actions.len(), 1);
        match &actions[0] {
            Action::SendMessage { text, images, attachments, .. } => {
                assert_eq!(text, "看图");
                assert_eq!(images.len(), 1);
                assert_eq!(images[0]["mimeType"], "image/png");
                assert_eq!(images[0]["data"], BASE64.encode(b"\x89PNGdata"));
                assert!(attachments.is_empty());
            }
            other => panic!("expected SendMessage, got {other:?}"),
        }
        assert!(state.draft_attachments.is_empty());
        assert!(state.pending_send.is_none());
        assert!(!path.exists(), "attachment file cleaned after send");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn send_with_file_attachment_uploads_then_sends_and_restores_on_failure() {
        let dir = std::env::temp_dir().join(format!("ait-tui-attach-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("log.txt");
        std::fs::write(&path, b"hello log").unwrap();

        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        state.agents.push(AgentSnapshot::from_value(&json!({
            "id": "agent-1", "provider": "codex", "status": "idle", "title": "t"
        })).unwrap());
        state.draft_attachments.push(DraftAttachment {
            path: path.clone(),
            file_name: "log.txt".to_owned(),
            mime_type: "text/plain".to_owned(),
            size: 9,
        });
        state.composer.set_text("看日志");

        // First send only starts the upload; the message waits.
        let actions = state.send_current_composer();
        assert!(matches!(
            actions.as_slice(),
            [Action::UploadFile { params, path: upload_path, .. }]
                if params["fileName"] == "log.txt" && params["mimeType"] == "text/plain"
                    && params["size"] == 9 && upload_path == &path
        ));
        assert!(state.pending_send.is_some());
        assert!(state.draft_attachments.is_empty());
        assert!(state.composer.is_empty());

        // Upload failure restores text and attachments.
        let actions = state.on_rpc_result_for_host(
            FILE_UPLOAD_METHOD,
            json!({"file": null, "error": "boom"}),
            LOCAL_HOST_ID,
        );
        assert!(actions.is_empty());
        assert!(state.pending_send.is_none());
        assert_eq!(state.composer.text(), "看日志");
        assert_eq!(state.draft_attachments.len(), 1);
        assert!(state.status_message.contains("boom"));

        // Retry: upload again, then success finalizes into SendMessage.
        let actions = state.send_current_composer();
        assert!(matches!(actions.as_slice(), [Action::UploadFile { .. }]));
        let actions = state.on_rpc_result_for_host(
            FILE_UPLOAD_METHOD,
            json!({
                "file": {
                    "type": "uploaded_file", "id": "f1", "fileName": "log.txt",
                    "mimeType": "text/plain", "size": 9, "path": "/tmp/uploaded/log.txt"
                },
                "error": null
            }),
            LOCAL_HOST_ID,
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::SendMessage { text, attachments, .. }]
                if text == "看日志"
                    && attachments.len() == 1
                    && attachments[0]["type"] == "uploaded_file"
                    && attachments[0]["path"] == "/tmp/uploaded/log.txt"
        ));
        assert!(state.pending_send.is_none());
        assert!(!path.exists(), "attachment file cleaned after send");
        let _ = std::fs::remove_dir_all(&dir);
    }

}
