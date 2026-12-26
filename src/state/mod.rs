pub mod timeline;

mod autocomplete;
mod bot;
mod bot_agents;
mod bot_tickets;
mod command_center;
mod drafts;
mod file_tab;
mod git_diff;
mod history;
mod hosts;
mod layout;
mod modals;
mod navigation;
mod notifications;
mod online_usage;
mod pending_agent;
mod permission;
mod queued_messages;
mod question;
mod quota_resume;
mod reply_copy;
mod model_selector;
mod rpc;
mod schedules;
mod scroll;
mod settings;
mod side_questions;
mod task_board;
mod workspace_directory;
#[cfg(test)]
mod refactor_guard_tests;
#[cfg(test)]
mod tests;

pub use autocomplete::*;
pub use bot::*;
pub use bot_agents::*;
pub use bot_tickets::*;
pub use command_center::*;
pub use drafts::*;
pub use file_tab::*;
pub use git_diff::*;
pub use history::*;
pub use hosts::*;
pub use layout::*;
pub use modals::*;
pub use navigation::*;
pub use notifications::NotificationRuntime;
pub use online_usage::*;
pub use pending_agent::*;
pub use permission::*;
pub use queued_messages::*;
pub use question::*;
pub use quota_resume::*;
pub use model_selector::*;
pub use rpc::*;
pub use schedules::*;
pub use scroll::*;
pub use settings::*;
pub use side_questions::*;
pub use task_board::*;
pub use workspace_directory::*;

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::time::Instant;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

use ratatui::layout::{Position, Rect};
use serde_json::{Value, json};

use crate::bot::{
    BOT_CHANNEL_LIST_METHOD, BOT_CONTEXT_RESET_METHOD, BOT_CONVERSATION_LIST_METHOD,
    BOT_CONVERSATION_OPEN_METHOD, BOT_CONVERSATION_RESET_METHOD, BOT_CORE_CAPABILITIES,
    BOT_GET_METHOD, BOT_HISTORY_GET_METHOD, BOT_HISTORY_PAGE, BOT_MEMORY_GET_METHOD,
    BOT_MEMORY_UPDATE_METHOD,
    BOT_MESSAGE_SEND_METHOD, BOT_NOTIFICATIONS_LIST_METHOD, BOT_PAUSE_METHOD,
    BOT_PERMISSIONS_UPDATE_METHOD, BOT_REMOVE_METHOD, BOT_RESUME_METHOD, BOT_SETUP_METHOD,
    BOT_TICKET_ANSWER_METHOD, BOT_TICKET_GET_METHOD, BOT_TICKET_LIST_METHOD,
    BOT_TICKET_UPDATE_METHOD, BOT_TICKET_WITH_CLOSED_LIMIT, BOT_TURN_CANCEL_METHOD,
    BOT_TURN_GET_METHOD, BOT_UPDATE_METHOD,
    BotChannel, BotConversation, BotExecution, BotTurn, BotView, BotWakeScope,
    PROVIDER_FEATURES_LIST_METHOD, PROVIDER_MODES_LIST_METHOD,
};
use crate::client::protocol::{
    AgentListResult, AgentSnapshot, AgentUsage, FeaturesResult, LiveEvent, ModelInfo, ModelsResult,
    ModesResult, PendingPermission, ProviderInfo, ProvidersResult, SelectOption, TimelinePage,
    Workspace, WorkspaceListResult, parse_live_event,
};
use crate::client::{ClientEvent, LOCAL_HOST_ID};
use crate::online::{
    Entry as OnlineEntry, Phase as OnlinePhase, Snapshot as OnlineSnapshot,
    normalize as normalize_center,
};
use crate::schedules::{
    SCHEDULE_CREATE_METHOD, SCHEDULE_DELETE_METHOD, SCHEDULE_INSPECT_METHOD, SCHEDULE_LIST_METHOD,
    SCHEDULE_LOGS_METHOD, SCHEDULE_METHODS, SCHEDULE_PAUSE_METHOD, SCHEDULE_RESUME_METHOD,
    SCHEDULE_RUN_ONCE_METHOD, SCHEDULE_UPDATE_METHOD,
};
use crate::ui::composer::Composer;
use crate::usage::{
    self, UsageDisplayAs, UsageLedgerSummary, UsageListResult, UsagePin, UsageRange,
};

use self::timeline::{ProjectionCache, Timeline, TimelineMode};

/// Default page step (rows or list items) for PageUp/PageDown in fixed-size views.
pub const PAGE_SCROLL_LINES: usize = 10;

pub fn page_scroll_offset(current: usize, delta: isize) -> usize {
    scroll_usize(current, delta)
}

/// Move a clamped list selection by `delta` without wrapping around.
pub(crate) fn page_selection(current: usize, delta: isize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    (current.min(len - 1) as isize + delta).clamp(0, len as isize - 1) as usize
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

/// Synthetic tab id of a Workspace Bot. The Bot tab shares the same tab and
/// AgentSnapshot model as ordinary Agent tabs; `bot_tabs` keeps only the
/// Bot-specific data behind it.
pub const BOT_TAB_ID_PREFIX: &str = "bot-tab:";

pub fn bot_tab_id(workspace_id: &str) -> String {
    format!("{BOT_TAB_ID_PREFIX}{workspace_id}")
}

pub fn bot_tab_workspace(tab_id: &str) -> Option<&str> {
    tab_id.strip_prefix(BOT_TAB_ID_PREFIX)
}

pub fn is_bot_tab_id(tab_id: &str) -> bool {
    bot_tab_workspace(tab_id).is_some()
}

/// Untagged records belong to the local daemon.
pub fn effective_host_id(raw: &str) -> &str {
    if raw.is_empty() { LOCAL_HOST_ID } else { raw }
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
    /// Daemon version reported by `server_info.version` on connect.
    pub version: Option<String>,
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
    /// Cached wrapped timeline lines; reused across hover/scroll/animation frames.
    pub lines_cache: Option<crate::ui::timeline::TimelineLinesCache>,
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
            lines_cache: None,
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
    /// Persistent local user settings (`~/.config/ait-tui/settings.json`).
    pub settings: crate::settings::UserSettings,
    /// `None` in tests / before startup init so tests never touch real config.
    pub settings_path: Option<PathBuf>,
    /// Last local settings write error; memory changes stay active.
    pub settings_save_error: Option<String>,
    /// Per-Agent notification detection baseline + global throttle timestamp.
    pub notification_runtime: NotificationRuntime,
    /// Incremented whenever workspace / agent / host directory entries change.
    pub directory_rev: u64,
    collapsed_groups_rev: u64,
    sidebar_groups_cache: RefCell<Option<SidebarGroupsCache>>,
    pub timeline_mode: TimelineMode,
    pub composer: Composer,
    pub composer_autocomplete: ComposerAutocompleteState,
    /// Whether the last draw actually rendered the composer autocomplete overlay
    /// (false when there was not enough room above the composer).
    pub composer_autocomplete_overlay_visible: bool,
    /// Unsent drafts saved for non-active agents, keyed by agent id.
    pub agent_drafts: HashMap<String, AgentDraft>,
    /// Saved question form drafts keyed by `(agent_id, request_id)`.
    pub question_drafts: HashMap<(String, String), QuestionDraft>,
    /// Rotation index for agents that have multiple pending permissions.
    pub pending_permission_offsets: HashMap<String, usize>,
    pub timelines: HashMap<String, Timeline>,
    pub timeline_views: HashMap<String, TimelineView>,
    /// Workspace Bot data keyed by workspace id; presented as a regular tab
    /// whose AgentSnapshot is synthesized into `synthetic_agents`.
    pub bot_tabs: HashMap<String, BotModal>,
    /// Open read-only File Preview tabs keyed by `file-tab:<ws_id>:<rel_path>`.
    pub file_tabs: HashMap<String, FileTabState>,
    /// In-flight New Agent placeholders keyed by synthetic `pending-agent:<uuid>` tab id.
    pub pending_new_agents: HashMap<String, PendingNewAgent>,
    /// Instance-owned file-tab highlight/search render caches.
    pub file_tab_caches: crate::ui::file_tab::FileTabRenderCaches,
    /// Cached workspace diff stats (`workspace_id -> stats`), populated when viewing Git Changes.
    pub workspace_diff_stats: HashMap<String, WorkspaceDiffStats>,
    /// Data-adapter snapshots for non-directory agents: the synthetic tab of
    /// each open Workspace Bot, its hidden conversation session, and open file tabs.
    pub synthetic_agents: HashMap<String, AgentSnapshot>,
    /// Cached provider availability for the New Agent window, refreshed in
    /// the background and replaced only after a new list arrives.
    pub provider_list_cache: Option<Vec<ProviderInfo>>,
    pub provider_models_cache: HashMap<String, Vec<ModelInfo>>,
    /// Disk cache path for persisting provider/model catalogs across restarts.
    pub model_catalog_cache_path: Option<PathBuf>,
    /// Whether `provider.available.list` has returned at least once on the current local connection.
    pub(crate) catalog_providers_fresh: bool,
    /// Providers whose `provider.models.list` has returned on the current local connection.
    pub(crate) catalog_models_fresh: HashSet<String>,
    /// Pending checks for agents created from cached provider/model selections.
    pub(crate) pending_cached_model_checks: Vec<PendingCachedModelCheck>,
    /// Host- and capability-scoped provider/model/mode catalog cache for the
    /// Bot launchable-Agent editor (remote hosts never share local entries).
    pub bot_catalog_cache: BotCatalogCache,
    /// 上一次新建 Agent 使用的 provider/model，无当前 Agent 时作为新建默认值。
    pub last_agent_selection: Option<(String, Option<String>)>,
    /// 用户手动调整后的 Tab 顺序，按 Workspace 记录 Agent id。
    pub workspace_tab_order: HashMap<String, Vec<String>>,
    /// 用户显式打开为 Tab 的子 Agent ID（默认不在 Tab 栏占位）。
    pub open_subagent_tabs: HashSet<String>,
    /// Per-host capabilities / features / directory-loaded flags / subscriptions.
    pub host_registry: HostRegistry,
    /// P1 host settings cache (selected host, daemon config/status/diagnostics).
    pub host_settings: crate::state::settings::host::HostSettingsState,
    /// P1 provider/metadata/multi-host usage settings cache.
    pub provider_settings: crate::state::settings::providers::ProviderSettingsState,
    pub online: OnlineSnapshot,
    pub online_active: bool,
    pub online_saved: crate::online::SavedEntry,
    /// Known hosts in display order: local daemon first, then online
    /// sibling hosts (id = Hub node id).
    pub hosts: Vec<HostInfo>,
    /// Server id of the directly connected local daemon, once known; used
    /// to dedupe its online-list twin.
    pub local_server_id: String,
    /// Cached provider quota data shared by the Usage modal and status badge.
    pub usage: UsageState,
    /// Quota-exhaustion continuation card state (per failure fact).
    pub quota_resume: QuotaResumeState,
    /// Mutually-exclusive left sidebar panel (Workspaces / TaskBoard / History
    /// / Schedules / BotDirectory).
    pub sidebar_panel: SidebarPanel,
    /// Recently selected Command Center items (persisted locally without secrets).
    pub command_center_recent: crate::command_center::RecentHistory,
    pub modal: Option<Modal>,
    /// Top line of the Help modal (PageUp/PageDown scroll).
    pub help_scroll: u16,
    /// Visible Help body rows, used to cap PageUp/PageDown steps on short terminals.
    pub help_page_rows: u16,
    /// Files attached to the current composer draft (sent with the next message).
    pub draft_attachments: Vec<DraftAttachment>,
    /// Fork chat-history attachments waiting for the forked Agent's first message.
    pub pending_fork_contexts: HashMap<String, crate::fork::PendingForkContext>,
    /// In-flight fork operation after the New Agent modal has been submitted.
    pub pending_fork: Option<crate::fork::PendingFork>,
    /// A send blocked on file uploads; resolved by the upload results.
    pub pending_send: Option<PendingSend>,
    /// Optimistically tracked queued sends waiting for the daemon queue snapshot.
    pub(crate) local_queued_sends: Vec<LocalQueuedSend>,
    /// Outgoing RPCs keyed by request id, used to route responses and failures precisely.
    pending_requests: HashMap<String, PendingRequest>,
    /// Optimistic Agent thinking selections awaiting confirmation, keyed by agent id.
    pub(crate) pending_thinking: HashMap<String, PendingThinking>,
    /// Monotonic sequence for Git Diff compare-mode requests.
    git_diff_request_seq: u64,
    /// Monotonic sequence for Workspace Directory suggestion generations.
    workspace_directory_seq: u64,
    /// Preserved in-flight PermissionDetail state keyed by `(agent_id, request_id)`.
    permission_detail_preserved: HashMap<(String, String), PreservedPermissionDetail>,
    pub status_message: String,
    pub layout: UiLayout,
    /// Last known mouse position, used to resolve the hovered click target.
    pub hover_pos: Option<Position>,
    /// Clickable region currently under the mouse, resolved from `layout.hit_map`.
    pub hover_target: Option<ClickKind>,
    pub animation_tick: u64,
    /// Monotonic token for each Bot directory open/refresh so stale responses
    /// from an earlier pull cannot overwrite the current rows/activity.
    bot_directory_generation: u64,
    /// Monotonic counter bumped on active user input (key/paste/click/scroll);
    /// lets background responses avoid stealing focus after the user moved on.
    pub user_input_rev: u64,
    /// Fallback placeholder queue for context-less legacy/test `agent.create.request` results.
    pub(crate) pending_new_agent_fallback: VecDeque<String>,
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
            settings: crate::settings::UserSettings::default(),
            settings_path: None,
            settings_save_error: None,
            notification_runtime: NotificationRuntime::default(),
            directory_rev: 0,
            collapsed_groups_rev: 0,
            sidebar_groups_cache: RefCell::new(None),
            timeline_mode: TimelineMode::All,
            composer: Composer::default(),
            composer_autocomplete: ComposerAutocompleteState::default(),
            composer_autocomplete_overlay_visible: true,
            agent_drafts: HashMap::new(),
            question_drafts: HashMap::new(),
            pending_permission_offsets: HashMap::new(),
            timelines: HashMap::new(),
            timeline_views: HashMap::new(),
            bot_tabs: HashMap::new(),
            file_tabs: HashMap::new(),
            pending_new_agents: HashMap::new(),
            file_tab_caches: crate::ui::file_tab::FileTabRenderCaches::default(),
            workspace_diff_stats: HashMap::new(),
            synthetic_agents: HashMap::new(),
            provider_list_cache: None,
            provider_models_cache: HashMap::new(),
            model_catalog_cache_path: None,
            catalog_providers_fresh: false,
            catalog_models_fresh: HashSet::new(),
            pending_cached_model_checks: Vec::new(),
            bot_catalog_cache: BotCatalogCache::default(),
            last_agent_selection: None,
            workspace_tab_order: HashMap::new(),
            open_subagent_tabs: HashSet::new(),
            host_registry: HostRegistry::default(),
            host_settings: crate::state::settings::host::HostSettingsState::default(),
            provider_settings:
                crate::state::settings::providers::ProviderSettingsState::default(),
            online: OnlineSnapshot::default(),
            online_active: false,
            online_saved: crate::online::SavedEntry::default(),
            hosts: vec![HostInfo {
                id: LOCAL_HOST_ID.to_owned(),
                label: "Local".to_owned(),
                server_id: String::new(),
                version: None,
            }],
            local_server_id: String::new(),
            usage: UsageState::default(),
            quota_resume: QuotaResumeState::default(),
            sidebar_panel: SidebarPanel::Workspaces,
            command_center_recent: crate::command_center::RecentHistory::default(),
            modal: None,
            help_scroll: 0,
            help_page_rows: 0,
            draft_attachments: Vec::new(),
            pending_fork_contexts: HashMap::new(),
            pending_fork: None,
            pending_send: None,
            local_queued_sends: Vec::new(),
            pending_requests: HashMap::new(),
            pending_thinking: HashMap::new(),
            git_diff_request_seq: 0,
            workspace_directory_seq: 0,
            permission_detail_preserved: HashMap::new(),
            status_message: "Connecting…".to_owned(),
            layout: UiLayout::default(),
            hover_pos: None,
            hover_target: None,
            animation_tick: 0,
            bot_directory_generation: 0,
            user_input_rev: 0,
            pending_new_agent_fallback: VecDeque::new(),
            should_quit: false,
        }
    }

    /// Load `~/.config/ait-tui/settings.json` and apply runtime mirrors at
    /// startup. Missing files keep defaults; corrupt/invalid fields fall back
    /// with a warning recorded in `status_message`.
    pub fn init_user_settings_from_default_path(&mut self) {
        if let Some(path) = crate::settings::default_settings_path() {
            self.init_user_settings_from_path(path);
        }
    }

    /// Load settings from an explicit path (used by startup and tests).
    pub fn init_user_settings_from_path(&mut self, path: PathBuf) {
        let loaded = crate::settings::load_settings(&path);
        self.settings = loaded.settings;
        self.settings_path = Some(path);
        if let Some(warning) = loaded.warning {
            self.status_message = warning;
        }
        self.sync_runtime_from_settings();
    }

    /// Mirror persisted preference fields into their runtime state mirrors.
    fn sync_runtime_from_settings(&mut self) {
        self.sidebar_group_mode = match self.settings.general.sidebar_group_mode.as_str() {
            "project" => SidebarGroupMode::Project,
            "host" => SidebarGroupMode::Host,
            _ => SidebarGroupMode::Status,
        };
        self.timeline_mode = match self.settings.general.default_timeline_mode.as_str() {
            "conversation" => TimelineMode::Conversation,
            _ => TimelineMode::All,
        };
        self.usage.display_as = match self.settings.usage.display_as.as_str() {
            "remaining" => UsageDisplayAs::Remaining,
            _ => UsageDisplayAs::Used,
        };
        self.usage.pins = self.settings.usage.pins.clone();
    }

    /// Single write path for all local preference changes: mutate `settings`,
    /// immediately mirror runtime state, then atomically persist when a path
    /// is configured (tests leave `settings_path = None`).
    #[allow(dead_code)] // Wave 1 workers use this as the only local-settings write path.
    pub fn update_user_settings<F: FnOnce(&mut crate::settings::UserSettings)>(&mut self, mutate: F) {
        mutate(&mut self.settings);
        self.sync_runtime_from_settings();
        if let Some(path) = self.settings_path.clone() {
            match crate::settings::save_settings_atomic(&path, &self.settings) {
                Ok(()) => self.settings_save_error = None,
                Err(error) => {
                    self.settings_save_error =
                        Some(format!("无法写入 {}：{error}", path.display()));
                }
            }
        } else {
            self.settings_save_error = None;
        }
    }

    pub fn supports_cached_timeline(&self) -> bool {
        self.host_registry
            .features(LOCAL_HOST_ID)
            .iter()
            .any(|feature| feature == "agent-timeline-cached-reads-v1")
    }

    pub fn supports_method(&self, method: &str) -> bool {
        self.supports_method_for_host(LOCAL_HOST_ID, method)
    }

    pub fn supports_method_for_host(&self, host_id: &str, method: &str) -> bool {
        self.host_registry
            .capabilities(host_id)
            .iter()
            .any(|item| item == method)
    }

    pub fn supports_bot_for_host(&self, host_id: &str) -> bool {
        let capabilities = self.host_registry.capabilities(host_id);
        !capabilities.is_empty()
            && BOT_CORE_CAPABILITIES
                .iter()
                .all(|method| capabilities.iter().any(|item| item == method))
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

    /// Number of loaded active Agent snapshots (across hosts) that own a live
    /// provider process: `initializing`, `idle` or `running` in daemon terms.
    /// `closed`/`error` records and synthetic file/Bot tabs are excluded.
    pub fn live_agent_process_count(&self) -> usize {
        self.agents
            .iter()
            .filter(|agent| agent.has_live_process())
            .count()
    }

    /// Number of live Agent processes currently working on an active turn
    /// (daemon status `running` or a non-null `activeTurn`).
    pub fn working_agent_process_count(&self) -> usize {
        self.agents.iter().filter(|agent| agent.is_working()).count()
    }

    /// Process counters shown in the header, or `None` while disconnected /
    /// before the initial Agent list has loaded (shown as `-`).
    pub fn header_process_counts(&self) -> Option<(usize, usize)> {
        if !self.connection.is_connected() {
            return None;
        }
        if self.agents.is_empty() && !self.host_registry.agents_loaded(LOCAL_HOST_ID) {
            return None;
        }
        Some((
            self.live_agent_process_count(),
            self.working_agent_process_count(),
        ))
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

/// Build the `agent.permission.resolve.request` payload from a resolved
/// permission action. Shared by direct permission resolution, Question forms
/// and the PermissionDetail modal.
pub(super) fn permission_resolve_params(
    agent_id: &str,
    request_id: &str,
    behavior: &str,
    selected_action_id: Option<&str>,
    requesting_agent_id: Option<&str>,
    updated_input: Option<&Value>,
    message: Option<&str>,
) -> Value {
    let mut response = json!({ "behavior": behavior });
    if let Some(selected) = selected_action_id {
        response["selectedActionId"] = Value::String(selected.to_owned());
    }
    if let Some(updated_input) = updated_input {
        response["updatedInput"] = updated_input.clone();
    }
    if let Some(message) = message {
        response["message"] = Value::String(message.to_owned());
    }
    let mut params = json!({
        "agentId": agent_id,
        "requestId": request_id,
        "response": response,
    });
    if let Some(requesting) = requesting_agent_id {
        params["requestingAgentId"] = Value::String(requesting.to_owned());
    }
    params
}

pub fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingCachedModelCheck {
    pub tab_id: String,
    pub provider: String,
    pub model: Option<String>,
    pub provider_checked: bool,
}

impl AppState {
    pub fn init_model_catalog_cache(&mut self, path: PathBuf) {
        if let Some(cache) = crate::model_catalog_cache::load_model_catalog_cache(&path) {
            if !cache.providers.is_empty() {
                self.provider_list_cache = Some(cache.providers);
            }
            if !cache.models.is_empty() {
                self.provider_models_cache = cache.models;
            }
        }
        self.model_catalog_cache_path = Some(path);
    }

    pub fn persist_model_catalog_cache(&self) {
        let Some(path) = self.model_catalog_cache_path.as_deref() else {
            return;
        };
        let cache = crate::model_catalog_cache::ModelCatalogCache {
            version: crate::model_catalog_cache::MODEL_CATALOG_CACHE_VERSION,
            providers: self.provider_list_cache.clone().unwrap_or_default(),
            models: self.provider_models_cache.clone(),
        };
        let _ = crate::model_catalog_cache::save_model_catalog_cache_atomic(path, &cache);
    }

    pub(crate) fn has_inflight_models_request(&self, provider: &str) -> bool {
        self.pending_requests.values().any(|pending| {
            effective_host_id(&pending.host_id) == LOCAL_HOST_ID
                && matches!(
                    &pending.kind,
                    RequestKind::ModelCatalogModels { provider: p } if p == provider
                )
        })
    }
}

