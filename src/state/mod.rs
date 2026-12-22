pub mod timeline;

mod autocomplete;
mod bot_agents;
mod bot_tickets;
mod command_center;
mod file_tab;
mod git_diff;
mod history;
mod permission;
mod question;
mod schedules;
mod task_board;
pub use autocomplete::*;
pub use bot_agents::*;
pub use bot_tickets::*;
pub use command_center::*;
pub use file_tab::*;
pub use git_diff::*;
pub use history::*;
pub use permission::*;
pub use question::*;
pub use schedules::*;
pub use task_board::*;

use std::collections::{HashMap, HashSet, VecDeque};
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
    BOT_MESSAGE_SEND_METHOD, BOT_PAUSE_METHOD, BOT_PERMISSIONS_UPDATE_METHOD, BOT_REMOVE_METHOD,
    BOT_RESUME_METHOD, BOT_SETUP_METHOD, BOT_TICKET_ANSWER_METHOD, BOT_TICKET_GET_METHOD,
    BOT_TICKET_LIST_METHOD, BOT_TICKET_UPDATE_METHOD, BOT_TURN_CANCEL_METHOD, BOT_TURN_GET_METHOD,
    BOT_UPDATE_METHOD, BotChannel, BotConversation, BotExecution, BotTurn, BotView,
    PROVIDER_FEATURES_LIST_METHOD, PROVIDER_MODES_LIST_METHOD,
};
use crate::client::protocol::{
    AgentListResult, AgentSnapshot, FeaturesResult, LiveEvent, ModelInfo, ModelsResult,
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

/// Move a page cursor up/down by `delta` without wrapping around.
pub fn page_scroll_offset(current: usize, delta: isize) -> usize {
    if delta < 0 {
        current.saturating_sub(delta.unsigned_abs())
    } else {
        current.saturating_add(delta as usize)
    }
}

/// Move a clamped list selection by `delta` without wrapping around.
pub(crate) fn page_selection(current: usize, delta: isize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    (current.min(len - 1) as isize + delta).clamp(0, len as isize - 1) as usize
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestOrigin {
    Generic,
    ForkCreate,
    BotDirectoryGet { workspace_id: String },
    BotTab { workspace_id: String },
    FileExplorer { tab_id: String },
    FileSubscribe { tab_id: String },
    ComposerFileSearch { cwd: String, query: String },
    CommandCenterFileSearch { cwd: String, query: String },
    GitDiff { seq: u64 },
}

#[derive(Debug, Clone)]
pub struct RequestContext {
    pub host_id: String,
    pub workspace_id: Option<String>,
    pub agent_id: Option<String>,
    pub origin: RequestOrigin,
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
struct RequestHint {
    host_id: String,
    method: String,
    params_key: String,
    origin: RequestOrigin,
}

fn request_params_key(method: &str, params: &Value) -> String {
    format!(
        "{method}:{}",
        serde_json::to_string(params).unwrap_or_else(|_| params.to_string())
    )
}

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
        host_id: String,
    },
    ArchiveAgent {
        agent_id: String,
        host_id: String,
    },
    ArchiveWorkspace {
        workspace_id: String,
    },
    RewindAgent {
        agent_id: String,
        host_id: String,
        message_id: String,
        mode: crate::rewind::RewindMode,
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
        host_id: String,
        request_id: String,
        behavior: String,
        selected_action_id: Option<String>,
        requesting_agent_id: Option<String>,
        updated_input: Option<Value>,
        message: Option<String>,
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
    /// Suspend TUI and open a local file in an external editor.
    OpenExternalEditor {
        tab_id: String,
        path: PathBuf,
        line: Option<usize>,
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
        Self::Running,
        Self::Attention,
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
    /// Visible Command Center rows: `(y, flat_item_index)`.
    pub command_center_rows: Vec<(u16, usize)>,
    pub command_center_scope: Option<Rect>,
    pub prompt_area: Option<Rect>,
    /// Question modal click regions.
    pub question_tabs: Vec<(Rect, usize)>,
    pub question_options: Vec<(Rect, usize)>,
    pub question_other_input: Option<Rect>,
    pub question_dismiss: Option<Rect>,
    pub question_primary: Option<Rect>,
    /// Permission detail modal click regions.
    pub permission_prev: Option<Rect>,
    pub permission_next: Option<Rect>,
    pub permission_plan_toggle: Option<Rect>,
    pub permission_check_status: Option<Rect>,
    pub permission_actions: Vec<(Rect, usize)>,
    /// Rewind modal click regions.
    pub rewind_rows: Vec<(u16, usize)>,
    pub rewind_confirm: Option<Rect>,
    pub rewind_back: Option<Rect>,
    pub rewind_cancel: Option<Rect>,
    /// Fork modal click regions.
    pub fork_confirm: Option<Rect>,
    pub fork_cancel: Option<Rect>,
    /// Git Changes / Diff modal click & scroll regions.
    pub git_diff_files_area: Option<Rect>,
    pub git_diff_content_area: Option<Rect>,
    pub git_diff_file_rows: Vec<(u16, usize)>,
    pub git_diff_mode_btn: Option<Rect>,
    pub git_diff_refresh_btn: Option<Rect>,
}

/// A clickable region and the action it triggers. Produced by `ui::draw` once
/// per frame; click dispatch and hover styling both consume this same list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClickKind {
    SidebarTasks,
    SidebarSearch,
    SidebarHistory,
    SidebarSchedules,
    SidebarBot,
    BotSettingsButton,
    BotTicketsButton,
    BotSettingsTickets,
    AgentIdCopy(String),
    BotTicketRow(usize),
    BotTicketToggleClosed,
    BotTicketAgent(String),
    BotAgentConfigRow(usize),
    BotAgentConfigAdd,
    BotAgentConfigEdit(usize),
    BotAgentConfigRemove(usize),
    BotAgentConfigClearLegacy,
    BotAgentConfigSearchArea,
    BotAgentConfigSearchRow(usize),
    BotAgentConfigProviderRow(usize),
    BotAgentConfigModelRow(usize),
    BotSelfModelSearchArea,
    BotSelfModelSearchRow(usize),
    BotSelfModelProviderRow(usize),
    BotSelfModelModelRow(usize),
    HeaderStatus,
    OnlineHeader,
    StatusUsageBadge,
    PendingBadge,
    PermissionAllow,
    PermissionDeny,
    PermissionDetails,
    PermissionNext,
    PermissionQuestionOpen,
    PermissionModalPrev,
    PermissionModalNext,
    PermissionModalPlanToggle,
    PermissionModalCheckStatus,
    PermissionModalAction(usize),
    ComposerModel,
    ComposerThinking,
    ComposerMode,
    ComposerSubagents,
    ComposerContextUsage,
    ComposerAutocompleteRow(usize),
    Composer,
    TabNew,
    TabClose(String),
    TabSelect(String),
    SidebarHeader,
    SidebarGroup(String),
    SidebarWorkspace(String),
    SidebarBotEntry(usize),
    HistoryRow(usize),
    HistorySearch,
    ScheduleRow(usize),
    ScheduleRunRow(usize),
    TaskBoardSearch,
    TaskBoardRow(String),
    TimelineCollapsed { start: usize, end: usize },
    TimelineEntry { index: usize, is_tool: bool },
    TimelineRewind(usize),
    TimelineFork(usize),
    /// Clickable file link in conversation text; indexes `UiLayout::file_links`.
    FileLink(usize),
    OnlineChoice(usize),
    PickerChoice(usize),
    CommandCenterSearch,
    CommandCenterScope,
    CommandCenterRow(usize),
    NewAgentSearchArea,
    NewAgentSearchRow(usize),
    NewAgentProviderRow(usize),
    NewAgentModelRow(usize),
    NewAgentPrompt,
    ShareFileConfirm,
    QuestionTab(usize),
    QuestionOption(usize),
    QuestionOtherInput,
    QuestionDismiss,
    QuestionPrimary,
    RewindOption(usize),
    RewindConfirm,
    RewindBack,
    RewindCancel,
    ForkConfirm,
    ForkCancel,
    GitDiffFileRow(usize),
    GitDiffContent,
    GitDiffMode,
    GitDiffRefresh,
}

impl ClickKind {
    /// Whether hovering this target paints hover feedback. Plain timeline
    /// entries stay clickable (to select the message) but do not repaint on
    /// hover, so moving the mouse over the conversation is cheap.
    pub fn shows_hover_highlight(&self) -> bool {
        !matches!(self, ClickKind::TimelineEntry { is_tool: false, .. })
    }

    /// Keyboard shortcut for the action triggered by clicking this target.
    /// `None` when the item is mouse-only or the shortcut depends on typing.
    pub fn shortcut_hint(&self) -> Option<&'static str> {
        Some(match self {
            ClickKind::SidebarTasks => "K",
            ClickKind::SidebarSearch => "/",
            ClickKind::SidebarHistory => "Ctrl+H",
            ClickKind::SidebarGroup(_) => return None,
            ClickKind::SidebarSchedules => "S",
            ClickKind::SidebarBot => "B",
            ClickKind::BotSettingsButton => "s",
            ClickKind::BotTicketsButton | ClickKind::BotSettingsTickets => "t",
            ClickKind::AgentIdCopy(_) => "Ctrl+Y",
            ClickKind::BotTicketRow(_) => "Enter",
            ClickKind::BotTicketAgent(_) => return None,
            ClickKind::BotTicketToggleClosed => "c",
            ClickKind::BotAgentConfigRow(_) => "Enter",
            ClickKind::BotAgentConfigAdd => "a",
            ClickKind::BotAgentConfigEdit(_) => "E",
            ClickKind::BotAgentConfigRemove(_) => "x",
            ClickKind::BotAgentConfigClearLegacy => "X",
            ClickKind::BotAgentConfigSearchArea => return None,
            ClickKind::BotAgentConfigSearchRow(_)
            | ClickKind::BotAgentConfigProviderRow(_)
            | ClickKind::BotAgentConfigModelRow(_) => "Enter",
            ClickKind::BotSelfModelSearchArea => return None,
            ClickKind::BotSelfModelSearchRow(_)
            | ClickKind::BotSelfModelProviderRow(_)
            | ClickKind::BotSelfModelModelRow(_) => "Enter",
            ClickKind::HeaderStatus | ClickKind::OnlineHeader => "o",
            ClickKind::StatusUsageBadge => "u",
            ClickKind::PendingBadge | ClickKind::PermissionNext => "p",
            ClickKind::PermissionAllow => "y",
            ClickKind::PermissionDeny => "d",
            ClickKind::PermissionDetails => "Enter",
            ClickKind::PermissionQuestionOpen => "y",
            ClickKind::PermissionModalPrev => "P",
            ClickKind::PermissionModalNext => "p",
            ClickKind::PermissionModalPlanToggle => "Space",
            ClickKind::PermissionModalCheckStatus => "r",
            ClickKind::PermissionModalAction(_) => "Enter / 1-9",
            ClickKind::ComposerModel => "m",
            ClickKind::ComposerThinking => "t",
            ClickKind::ComposerMode => "M",
            ClickKind::ComposerSubagents => "c",
            ClickKind::ComposerContextUsage => "C",
            ClickKind::ComposerAutocompleteRow(_) => "Enter",
            ClickKind::Composer => "i",
            ClickKind::TabNew => "n",
            ClickKind::TabClose(_) => "Ctrl+W",
            ClickKind::TabSelect(_) => "1-9",
            ClickKind::SidebarHeader => "s",
            ClickKind::SidebarWorkspace(_) => return None,
            ClickKind::SidebarBotEntry(_) => "Enter",
            ClickKind::HistoryRow(_) => "Enter",
            ClickKind::HistorySearch => "/",
            ClickKind::ScheduleRow(_) | ClickKind::ScheduleRunRow(_) => "Enter",
            ClickKind::TaskBoardSearch => "/",
            ClickKind::TaskBoardRow(_) => "Enter",
            ClickKind::TimelineCollapsed { .. } => "Enter / Space",
            ClickKind::TimelineEntry { is_tool, .. } => {
                if *is_tool {
                    "Enter / Space"
                } else {
                    return None;
                }
            }
            ClickKind::TimelineRewind(_) => "z",
            ClickKind::TimelineFork(_) => "F",
            ClickKind::FileLink(_) => return None,
            ClickKind::OnlineChoice(_) | ClickKind::PickerChoice(_) => "Enter",
            ClickKind::CommandCenterScope => "Tab",
            ClickKind::CommandCenterRow(_) => "Enter",
            ClickKind::CommandCenterSearch
            | ClickKind::NewAgentSearchArea
            | ClickKind::NewAgentPrompt
            | ClickKind::QuestionOtherInput => return None,
            ClickKind::NewAgentSearchRow(_)
            | ClickKind::NewAgentProviderRow(_)
            | ClickKind::NewAgentModelRow(_) => "Enter",
            ClickKind::ShareFileConfirm => "Enter",
            ClickKind::QuestionTab(_) => "Tab",
            ClickKind::QuestionOption(_) => "Space / 1-9",
            ClickKind::QuestionDismiss => "d",
            ClickKind::QuestionPrimary => "Enter",
            ClickKind::RewindOption(_) => "Enter / 1-3",
            ClickKind::RewindConfirm => "Enter",
            ClickKind::RewindBack => "Backspace",
            ClickKind::RewindCancel => "Esc",
            ClickKind::ForkConfirm => "Enter",
            ClickKind::ForkCancel => "Esc",
            ClickKind::GitDiffFileRow(_) => "Enter",
            ClickKind::GitDiffContent => "Tab",
            ClickKind::GitDiffMode => "m",
            ClickKind::GitDiffRefresh => "r",
        })
    }
}

#[derive(Debug, Clone)]
pub struct ClickTarget {
    pub kind: ClickKind,
    pub rect: Rect,
}

#[derive(Debug, Clone, Default)]
pub struct UiLayout {
    pub pending_badge: Option<Rect>,
    /// `[Connected vX]` header segment; clicking it opens the online service modal.
    pub header_status: Option<Rect>,
    /// Top online-service row (only present while signed in); clicking opens the same modal.
    pub online_header: Option<Rect>,
    /// Bottom-right usage badge; clicking opens the Usage modal.
    pub status_usage_badge: Option<Rect>,
    pub sidebar: Option<Rect>,
    pub sidebar_header: Option<Rect>,
    /// Sidebar top menu buttons: click opens Tasks / Search / History / Schedules / global Bot.
    pub sidebar_tasks: Option<Rect>,
    pub sidebar_search: Option<Rect>,
    pub sidebar_history: Option<Rect>,
    pub sidebar_schedules: Option<Rect>,
    pub sidebar_bot: Option<Rect>,
    pub sidebar_group_rows: Vec<(u16, String)>,
    pub sidebar_rows: Vec<(u16, String)>,
    pub sidebar_bot_rows: Vec<(u16, usize)>,
    pub sidebar_history_search: Option<Rect>,
    pub sidebar_history_rows: Vec<(u16, usize)>,
    pub sidebar_schedule_rows: Vec<(u16, usize)>,
    pub sidebar_schedule_run_rows: Vec<(u16, usize)>,
    pub sidebar_task_search: Option<Rect>,
    /// Visible Task Board rows: `(y, task key)`.
    pub sidebar_task_rows: Vec<(u16, String)>,
    pub tab_bar: Option<Rect>,
    pub tab_items: Vec<(Rect, String)>,
    pub tab_close_buttons: Vec<(Rect, String)>,
    pub tab_new_button: Option<Rect>,
    pub timeline: Option<Rect>,
    /// Top-right `[设置]` button on the Bot Chat conversation frame.
    pub bot_settings_button: Option<Rect>,
    /// Top-right `[任务]` button on the Bot Chat conversation frame.
    pub bot_tickets_button: Option<Rect>,
    /// Top-right `[<agent id>]` copy button on an Agent conversation frame.
    pub agent_id_button: Option<Rect>,
    /// Bot Settings `[查看任务]` button.
    pub bot_settings_tickets: Option<Rect>,
    /// Bot Tickets list rows & closed-toggle row.
    pub bot_ticket_rows: Vec<(Rect, usize)>,
    pub bot_ticket_toggle_closed: Option<Rect>,
    /// Bot Ticket detail clickable assigned Agent links.
    pub bot_ticket_agent_links: Vec<(Rect, String)>,
    /// Bot Settings launchable Agent config rows & action buttons.
    pub bot_agent_config_rows: Vec<(Rect, usize)>,
    pub bot_agent_config_add: Option<Rect>,
    pub bot_agent_config_edit_btns: Vec<(Rect, usize)>,
    pub bot_agent_config_remove_btns: Vec<(Rect, usize)>,
    pub bot_agent_config_clear_legacy: Option<Rect>,
    /// Bot launchable-Agent editor search input/results and provider/model rows.
    pub bot_agent_config_search_area: Option<Rect>,
    pub bot_agent_config_search_rows: Vec<(Rect, usize)>,
    pub bot_agent_config_provider_rows: Vec<(Rect, usize)>,
    pub bot_agent_config_model_rows: Vec<(Rect, usize)>,
    /// Bot self-model editor search input/results and provider/model rows.
    pub bot_self_model_search_area: Option<Rect>,
    pub bot_self_model_search_rows: Vec<(Rect, usize)>,
    pub bot_self_model_provider_rows: Vec<(Rect, usize)>,
    pub bot_self_model_model_rows: Vec<(Rect, usize)>,
    pub timeline_rows: Vec<(u16, usize, bool)>,
    /// Visible collapsed process rows: `(y, range_start, range_end_exclusive)`.
    pub timeline_collapsed_rows: Vec<(u16, usize, usize)>,
    /// Inline `[z 回退]` button on the currently selected rewindable user message.
    pub timeline_rewind_button: Option<(Rect, usize)>,
    /// Inline `[F 分叉]` button on the currently selected forkable assistant message.
    pub timeline_fork_button: Option<(Rect, usize)>,
    /// Clickable file links detected in the rendered conversation area.
    pub file_links: Vec<(Rect, crate::file_links::FileLinkTarget)>,
    pub permission_bar: Option<Rect>,
    pub permission_allow: Option<Rect>,
    pub permission_deny: Option<Rect>,
    pub permission_details: Option<Rect>,
    pub permission_next: Option<Rect>,
    pub permission_question_open: Option<Rect>,
    pub composer: Option<Rect>,
    pub composer_autocomplete_rect: Option<Rect>,
    pub composer_autocomplete_rows: Vec<(u16, usize)>,
    pub composer_model: Option<Rect>,
    pub composer_thinking: Option<Rect>,
    pub composer_mode: Option<Rect>,
    pub composer_subagents: Option<Rect>,
    pub composer_context_usage: Option<Rect>,
    pub modal: Option<ModalLayout>,
    pub click_targets: Vec<ClickTarget>,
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

    fn load_cached_models_for_selected_provider(
        &mut self,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) {
        let provider = self.selected_provider().cloned();
        let available = provider.as_ref().is_some_and(|p| p.available);
        self.models.clear();
        self.model_idx = 0;
        self.desired_model = None;
        self.models_error = None;
        if available
            && let Some(provider) = provider.as_ref()
            && let Some(models) = cache.get(&provider.provider)
        {
            self.models = models.clone();
            self.desired_model = self.models.first().map(|m| m.id.clone());
        }
        self.models_loading = available && self.models.is_empty();
    }

    pub fn move_provider(
        &mut self,
        delta: isize,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Option<String> {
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
        self.load_cached_models_for_selected_provider(cache);
        self.selected_provider()
            .filter(|p| p.available)
            .map(|p| p.provider.clone())
    }

    /// Clamped PageUp/PageDown movement for the provider list.
    pub fn move_provider_page(
        &mut self,
        delta: isize,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Option<String> {
        if self.providers.is_empty() {
            return None;
        }
        let next = page_selection(self.provider_idx, delta, self.providers.len());
        if next == self.provider_idx {
            return None;
        }
        self.provider_idx = next;
        self.desired_provider = self
            .selected_provider()
            .map(|provider| provider.provider.clone());
        self.load_cached_models_for_selected_provider(cache);
        self.selected_provider()
            .filter(|p| p.available)
            .map(|p| p.provider.clone())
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
        self.provider_idx = index;
        self.desired_provider = self
            .selected_provider()
            .map(|provider| provider.provider.clone());
        self.load_cached_models_for_selected_provider(cache);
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

    /// Clamped PageUp/PageDown movement for the model list.
    pub fn move_model_page(&mut self, delta: isize) {
        if self.models.is_empty() {
            return;
        }
        self.model_idx = page_selection(self.model_idx, delta, self.models.len());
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

    /// Clamped PageUp/PageDown movement for global model search results.
    pub fn move_search_page(&mut self, delta: isize, match_count: usize) {
        if match_count == 0 {
            self.search_idx = 0;
            return;
        }
        self.search_idx = page_selection(self.search_idx, delta, match_count);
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
        let model_idx = models.iter().position(|m| m.id == model_id).unwrap_or(0);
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

    pub fn set_providers(
        &mut self,
        providers: Vec<ProviderInfo>,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Option<String> {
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
            self.load_cached_models_for_selected_provider(cache);
        } else if self.models.is_empty()
            && let Some(provider) = self.selected_provider().filter(|p| p.available)
            && let Some(models) = cache.get(&provider.provider)
        {
            self.models = models.clone();
            self.model_idx = self
                .desired_model
                .as_deref()
                .and_then(|id| self.models.iter().position(|m| m.id == id))
                .unwrap_or(0);
            if let Some(model) = self.models.get(self.model_idx) {
                self.desired_model = Some(model.id.clone());
            }
        }
        if self.selected_provider().is_some_and(|p| p.available) {
            self.models_loading = self.models.is_empty();
            chosen
        } else {
            self.models_loading = false;
            None
        }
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

/// Shared provider quota snapshot and refresh state for both the Usage modal
/// and the compact status-bar indicator (one request path, no duplicate fetch).
#[derive(Debug, Clone, Default)]
pub struct UsageState {
    pub list: Option<UsageListResult>,
    pub list_loading: bool,
    pub list_refreshing: bool,
    pub list_error: Option<String>,
    pub list_inflight: bool,
    pub last_request_tick: Option<u64>,
    pub display_as: UsageDisplayAs,
    /// Explicit user pin selection; `None` follows ait defaults.
    pub pins: Option<Vec<UsagePin>>,
    /// Selected usage window for pin toggling in the Usage modal.
    pub selected_window: Option<UsagePin>,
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

/// Unsent composer text and attachments owned by one agent. Switching tabs
/// stashes the active draft under the old agent and restores the new one.
#[derive(Debug, Clone, Default)]
pub struct AgentDraft {
    pub composer: Composer,
    pub attachments: Vec<DraftAttachment>,
}

impl AgentDraft {
    fn is_empty(&self) -> bool {
        self.composer.is_empty() && self.attachments.is_empty()
    }
}

fn remove_attachment_files(attachments: &[DraftAttachment]) {
    for attachment in attachments {
        let _ = std::fs::remove_file(&attachment.path);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BotPane {
    #[default]
    Chat,
    Setup,
    Settings,
    Tickets,
    TicketDetail,
    AgentConfigEdit,
    ConfirmRemove,
    ConfirmReset,
    MemoryEdit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BotEditorField {
    #[default]
    Provider,
    Model,
    Search,
}

#[derive(Debug, Clone, Default)]
pub struct BotEditor {
    /// True when editing an existing Bot (`bot.update.request`), false for setup.
    pub editing: bool,
    pub providers: Vec<ProviderInfo>,
    pub providers_loading: bool,
    pub provider_idx: usize,
    pub desired_provider: String,
    pub desired_model: String,
    pub models: Vec<ModelInfo>,
    pub model_idx: usize,
    pub models_loading: bool,
    pub error: Option<String>,
    pub field: BotEditorField,
    /// Query typed in the cross-provider model search (multi-word, case-insensitive).
    pub search_filter: String,
    /// Selected index into `global_matches`.
    pub search_idx: usize,
}

impl BotEditor {
    pub fn selected_provider(&self) -> Option<&ProviderInfo> {
        self.providers.get(self.provider_idx)
    }

    pub fn selected_model(&self) -> Option<&ModelInfo> {
        self.models.get(self.model_idx)
    }

    /// Models from every available provider, filtered by `search_filter` on
    /// provider id, model id or model label. Uses the same matcher as the
    /// launchable-Agent editor.
    pub fn global_matches(
        &self,
        models_by_provider: &HashMap<String, Vec<ModelInfo>>,
    ) -> Vec<(String, ModelInfo)> {
        filter_global_models(&self.providers, models_by_provider, &self.search_filter)
    }

    pub fn move_search(&mut self, delta: isize, match_count: usize) {
        self.search_idx = move_search_index(self.search_idx, delta, match_count);
    }

    pub fn move_search_page(&mut self, delta: isize, match_count: usize) {
        self.search_idx = move_search_page_index(self.search_idx, delta, match_count);
    }
}

/// Reconcile a cached/fresh provider list into the Bot self-model editor,
/// loading cached models immediately and reporting the providers whose model
/// list still needs a network fetch. Extra available providers are prefetched
/// so cross-provider search can match models that were never selected.
fn reconcile_bot_self_editor_providers(
    editor: &mut BotEditor,
    providers: &[ProviderInfo],
    models_cache: &HashMap<String, Vec<ModelInfo>>,
) -> (Option<String>, Vec<String>) {
    editor.providers = providers.to_vec();
    editor.providers_loading = false;
    let idx = editor
        .providers
        .iter()
        .position(|p| p.available && p.provider == editor.desired_provider)
        .or_else(|| editor.providers.iter().position(|p| p.available))
        .unwrap_or(0);
    editor.provider_idx = idx;
    let selected = editor
        .providers
        .get(idx)
        .filter(|p| p.available)
        .map(|p| p.provider.clone());
    let Some(provider) = selected else {
        editor.models.clear();
        editor.model_idx = 0;
        editor.desired_model.clear();
        editor.models_loading = false;
        return (None, Vec::new());
    };
    let changed = editor.desired_provider != provider;
    if changed {
        editor.desired_provider = provider.clone();
        editor.models.clear();
        editor.model_idx = 0;
        editor.desired_model.clear();
    }
    let mut selected_models = None;
    if changed || editor.models.is_empty() {
        if let Some(models) = models_cache.get(&provider) {
            editor.models = models.clone();
            editor.model_idx = editor
                .models
                .iter()
                .position(|m| m.id == editor.desired_model)
                .unwrap_or(0);
            editor.desired_model = editor
                .models
                .get(editor.model_idx)
                .map(|m| m.id.clone())
                .unwrap_or_default();
            editor.models_loading = false;
        } else if changed || !editor.models_loading {
            editor.models.clear();
            editor.model_idx = 0;
            editor.models_loading = true;
            selected_models = Some(provider.clone());
        }
    }
    let selected_in_flight = editor.models_loading && selected_models.is_none();
    let mut extra_models = Vec::new();
    for item in providers {
        if !item.available || models_cache.contains_key(&item.provider) {
            continue;
        }
        if selected_models.as_deref() == Some(item.provider.as_str()) {
            continue;
        }
        if item.provider == provider && selected_in_flight {
            continue;
        }
        extra_models.push(item.provider.clone());
    }
    (selected_models, extra_models)
}

/// Switch the Bot self-model editor to another provider row, loading cached
/// models when available and requesting a fetch otherwise.
fn apply_bot_self_editor_provider_selection(
    editor: &mut BotEditor,
    next_idx: usize,
    models_cache: &HashMap<String, Vec<ModelInfo>>,
) -> Option<String> {
    editor.provider_idx = next_idx;
    let provider = editor
        .providers
        .get(next_idx)
        .filter(|p| p.available)
        .map(|p| p.provider.clone());
    editor.desired_provider = provider.clone().unwrap_or_default();
    editor.models.clear();
    editor.model_idx = 0;
    editor.desired_model.clear();
    let Some(provider) = provider else {
        editor.models_loading = false;
        return None;
    };
    if let Some(models) = models_cache.get(&provider) {
        editor.models = models.clone();
        editor.model_idx = 0;
        editor.desired_model = editor
            .models
            .first()
            .map(|m| m.id.clone())
            .unwrap_or_default();
        editor.models_loading = false;
        None
    } else {
        editor.models_loading = true;
        Some(provider)
    }
}

#[derive(Debug, Clone, Default)]
pub struct BotModal {
    pub host_id: String,
    pub workspace_id: String,
    pub workspace_title: String,
    pub supported: bool,
    pub view: BotPane,
    pub previous_view: BotPane,
    /// Loading the Bot itself (`bot.get.request` in flight).
    pub loading: bool,
    pub loaded: bool,
    pub bot: Option<BotView>,
    pub error: Option<String>,
    pub pending: bool,
    pub conversation: Option<BotConversation>,
    pub turns: Vec<BotTurn>,
    pub history_loaded: bool,
    pub history_loading: bool,
    /// Top line of the chat/settings scroll view; ignored while `follow` is true.
    pub scroll: usize,
    pub follow: bool,
    /// Retry identity for the pending send; kept until the host accepts it.
    pub message_id: Option<String>,
    pub pending_send_text: Option<String>,
    pub editor: Option<BotEditor>,
    pub selected_agent_config: usize,
    pub agent_config_editor: Option<BotAgentConfigEditor>,
    pub channels: Vec<BotChannel>,
    /// `(text, revision)` loaded via `bot.memory.get.request`.
    pub memory: Option<(String, String)>,
    pub memory_draft: Composer,
    pub tickets: BotTicketsState,
    pub last_poll_tick: u64,
    pub markdown_cache: crate::ui::markdown::MarkdownCache,
}

#[derive(Debug, Clone)]
pub struct BotDirectoryEntry {
    pub host_label: String,
    pub workspace_id: String,
    pub workspace_title: String,
    pub bot: BotView,
}

#[derive(Debug, Clone, Default)]
pub struct BotDirectoryState {
    pub rows: Vec<BotDirectoryEntry>,
    pub selected: usize,
    pub loading: bool,
    pub loaded: bool,
    /// Workspaces waiting to be asked for their Bot, one in flight per host.
    pub pending: VecDeque<(String, String)>,
    pub inflight: HashMap<String, String>,
    pub errors: Vec<String>,
    pub queried_workspaces: usize,
}

impl BotModal {
    fn upsert_turn(&mut self, turn: BotTurn) {
        self.turns.retain(|existing| existing.id != turn.id);
        self.turns.push(turn);
        self.turns.sort_by_key(|turn| turn.sequence);
    }

    fn active_turn(&self) -> Option<&BotTurn> {
        self.turns.iter().find(|turn| turn.is_pending())
    }

    /// Incremental polling cursor: after the loaded turns, or after the
    /// conversation's latest-page cursor when nothing is loaded yet (so an
    /// empty view never starts by paging in the oldest history).
    fn history_poll_after(&self) -> u64 {
        self.turns
            .iter()
            .map(|turn| turn.sequence)
            .max()
            .unwrap_or_else(|| {
                self.conversation
                    .as_ref()
                    .map_or(0, BotConversation::latest_history_after)
            })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarPanelKind {
    Workspaces,
    TaskBoard,
    History,
    Schedules,
    BotDirectory,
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
    ContextUsage,
    CommandCenter(Box<CommandCenterModal>),
    RenameAgent(RenameAgentModal),
    RenameWorkspace(RenameWorkspaceModal),
    Question(Box<QuestionModal>),
    PermissionDetail(Box<PermissionDetailModal>),
    Rewind(crate::rewind::RewindModal),
    Fork(crate::fork::ForkModal),
    GitDiff(Box<GitDiffModal>),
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
    pub lines_cache: Option<crate::state::timeline::TimelineLinesCache>,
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
    /// Cached workspace diff stats (`workspace_id -> stats`), populated when viewing Git Changes.
    pub workspace_diff_stats: HashMap<String, WorkspaceDiffStats>,
    /// Data-adapter snapshots for non-directory agents: the synthetic tab of
    /// each open Workspace Bot, its hidden conversation session, and open file tabs.
    pub synthetic_agents: HashMap<String, AgentSnapshot>,
    /// Cached provider availability for the New Agent window, refreshed in
    /// the background and replaced only after a new list arrives.
    pub provider_list_cache: Option<Vec<ProviderInfo>>,
    pub provider_models_cache: HashMap<String, Vec<ModelInfo>>,
    /// Host- and capability-scoped provider/model/mode catalog cache for the
    /// Bot launchable-Agent editor (remote hosts never share local entries).
    pub bot_catalog_cache: BotCatalogCache,
    /// 上一次新建 Agent 使用的 provider/model，无当前 Agent 时作为新建默认值。
    pub last_agent_selection: Option<(String, Option<String>)>,
    /// 用户手动调整后的 Tab 顺序，按 Workspace 记录 Agent id。
    pub workspace_tab_order: HashMap<String, Vec<String>>,
    /// 用户显式打开为 Tab 的子 Agent ID（默认不在 Tab 栏占位）。
    pub open_subagent_tabs: HashSet<String>,
    pub server_features: Vec<String>,
    /// Server feature flags for remote hosts keyed by Hub node id.
    pub host_features: HashMap<String, Vec<String>>,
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
    /// Cached provider quota data shared by the Usage modal and status badge.
    pub usage: UsageState,
    /// Global Bot directory shown in the left sidebar when toggled via `B` or the sidebar `Bot` button.
    pub bot_directory: Option<BotDirectoryState>,
    /// History panel shown in the left sidebar when toggled via the sidebar `历史` button or Command Center.
    pub history_panel: Option<Box<HistoryModal>>,
    /// Schedules panel shown in the left sidebar when toggled via `S` or the sidebar `计划` button.
    pub schedules_panel: Option<Box<SchedulesModal>>,
    /// Task Board panel shown in the left sidebar when toggled via `K` / `任务` menu.
    pub task_board_panel: Option<Box<TaskBoardModal>>,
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
    /// A send blocked on file uploads; resolved by the upload results.
    pub pending_send: Option<PendingSend>,
    /// Tracks whether each in-flight `agent.message.send.request` was queued (`activeTurnBehavior: "queue"`).
    in_flight_send_queued: std::collections::VecDeque<bool>,
    /// Outgoing RPCs keyed by request id, used to route responses precisely.
    pending_requests: HashMap<String, RequestContext>,
    /// Exact contexts recorded while producing actions whose params alone cannot
    /// identify the owning UI target (file tabs, bot directory vs bot tab).
    request_hints: Vec<RequestHint>,
    /// Monotonic sequence for Git Diff compare-mode requests.
    git_diff_request_seq: u64,
    /// Preserved in-flight PermissionDetail state keyed by `(agent_id, request_id)`.
    permission_detail_preserved: HashMap<(String, String), PreservedPermissionDetail>,
    pub status_message: String,
    pub workspace_subscription_id: Option<String>,
    pub agent_subscription_id: Option<String>,
    pub timeline_subscription_id: Option<String>,
    pub timeline_subscription_agent: Option<String>,
    pub layout: UiLayout,
    /// Last known mouse position, used to resolve the hovered click target.
    pub hover_pos: Option<Position>,
    /// Clickable region currently under the mouse, resolved from `layout.click_targets`.
    pub hover_target: Option<ClickKind>,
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
            composer_autocomplete: ComposerAutocompleteState::default(),
            composer_autocomplete_overlay_visible: true,
            agent_drafts: HashMap::new(),
            question_drafts: HashMap::new(),
            pending_permission_offsets: HashMap::new(),
            timelines: HashMap::new(),
            timeline_views: HashMap::new(),
            bot_tabs: HashMap::new(),
            file_tabs: HashMap::new(),
            workspace_diff_stats: HashMap::new(),
            synthetic_agents: HashMap::new(),
            provider_list_cache: None,
            provider_models_cache: HashMap::new(),
            bot_catalog_cache: BotCatalogCache::default(),
            last_agent_selection: None,
            workspace_tab_order: HashMap::new(),
            open_subagent_tabs: HashSet::new(),
            server_features: Vec::new(),
            host_features: HashMap::new(),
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
            usage: UsageState::default(),
            bot_directory: None,
            history_panel: None,
            schedules_panel: None,
            task_board_panel: None,
            command_center_recent: crate::command_center::RecentHistory::default(),
            modal: None,
            help_scroll: 0,
            help_page_rows: 0,
            draft_attachments: Vec::new(),
            pending_fork_contexts: HashMap::new(),
            pending_send: None,
            in_flight_send_queued: std::collections::VecDeque::new(),
            pending_requests: HashMap::new(),
            request_hints: Vec::new(),
            git_diff_request_seq: 0,
            permission_detail_preserved: HashMap::new(),
            status_message: "Connecting…".to_owned(),
            workspace_subscription_id: None,
            agent_subscription_id: None,
            timeline_subscription_id: None,
            timeline_subscription_agent: None,
            layout: UiLayout::default(),
            hover_pos: None,
            hover_target: None,
            animation_tick: 0,
            should_quit: false,
        }
    }

    pub fn queue_request_hint(
        &mut self,
        host_id: &str,
        method: &str,
        params: &Value,
        origin: RequestOrigin,
    ) {
        self.request_hints.push(RequestHint {
            host_id: effective_host_id(host_id).to_owned(),
            method: method.to_owned(),
            params_key: request_params_key(method, params),
            origin,
        });
    }

    fn take_request_hint(
        &mut self,
        host_id: &str,
        method: &str,
        params: &Value,
    ) -> Option<RequestOrigin> {
        let host = effective_host_id(host_id);
        let key = request_params_key(method, params);
        let index = self.request_hints.iter().position(|hint| {
            hint.host_id == host && hint.method == method && hint.params_key == key
        })?;
        Some(self.request_hints.remove(index).origin)
    }

    /// Record a newly-created outgoing request id and derive its routing context.
    /// Called by the main loop before the request is handed to the client task.
    pub fn register_request(
        &mut self,
        host_id: &str,
        request_id: &str,
        method: &str,
        params: &Value,
    ) -> RequestContext {
        let host_id = effective_host_id(host_id).to_owned();
        let workspace_id = params
            .get("workspaceId")
            .or_else(|| params.get("workspace_id"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let agent_id = params
            .get("agentId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let hinted = self.take_request_hint(&host_id, method, params);
        let origin = if let Some(origin) = hinted {
            origin
        } else if method == crate::fork::AGENT_CREATE_METHOD
            && matches!(
                &self.modal,
                Some(Modal::Fork(modal))
                    if modal.pending
                        && modal.stage == crate::fork::ForkStage::CreatingAgent
                        && effective_host_id(&modal.host_id) == host_id
            )
        {
            RequestOrigin::ForkCreate
        } else if method == crate::command_center::DIRECTORY_SUGGESTIONS_METHOD {
            let cwd = params
                .get("cwd")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let query = params
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            if matches!(self.modal, Some(Modal::CommandCenter(_))) {
                RequestOrigin::CommandCenterFileSearch { cwd, query }
            } else {
                RequestOrigin::ComposerFileSearch { cwd, query }
            }
        } else if method == crate::git_diff::CHECKOUT_DIFF_GET_METHOD {
            self.git_diff_request_seq = self.git_diff_request_seq.wrapping_add(1);
            let seq = self.git_diff_request_seq;
            if let Some(Modal::GitDiff(modal)) = &mut self.modal
                && effective_host_id(&modal.host_id) == host_id
            {
                modal.diff_request_seq = seq;
            }
            RequestOrigin::GitDiff { seq }
        } else if method == BOT_GET_METHOD {
            if let Some(workspace_id) = workspace_id.clone() {
                let is_directory = self
                    .bot_directory
                    .as_ref()
                    .is_some_and(|dir| dir.inflight.get(&host_id) == Some(&workspace_id));
                if is_directory {
                    RequestOrigin::BotDirectoryGet { workspace_id }
                } else if self
                    .bot_tabs
                    .get(&workspace_id)
                    .is_some_and(|modal| effective_host_id(&modal.host_id) == host_id)
                {
                    RequestOrigin::BotTab { workspace_id }
                } else {
                    RequestOrigin::Generic
                }
            } else {
                RequestOrigin::Generic
            }
        } else {
            RequestOrigin::Generic
        };
        let context = RequestContext {
            host_id,
            workspace_id,
            agent_id,
            origin,
        };
        self.pending_requests
            .insert(request_id.to_owned(), context.clone());
        context
    }

    pub fn take_pending_request(&mut self, request_id: &str) -> Option<RequestContext> {
        self.pending_requests.remove(request_id)
    }

    pub fn clear_pending_requests_for_host(&mut self, host_id: &str) {
        let host = effective_host_id(host_id);
        self.pending_requests
            .retain(|_, context| effective_host_id(&context.host_id) != host);
        self.request_hints
            .retain(|hint| effective_host_id(&hint.host_id) != host);
    }

    pub fn on_request_send_failed(&mut self, host_id: &str, method: &str, _params: &Value) {
        let host = effective_host_id(host_id).to_owned();
        let text = format!("Host {host} is not connected");
        if method == "agent.message.send.request" {
            self.in_flight_send_queued.pop_front();
        }
        match method {
            crate::fork::AGENT_FORK_CONTEXT_METHOD | crate::fork::AGENT_CREATE_METHOD => {
                if let Some(Modal::Fork(modal)) = &mut self.modal
                    && modal.pending
                    && effective_host_id(&modal.host_id) == host
                {
                    modal.pending = false;
                    modal.stage = crate::fork::ForkStage::Confirm;
                    modal.error = Some(text.clone());
                    modal.idempotency_key = uuid::Uuid::new_v4().to_string();
                }
            }
            crate::rewind::AGENT_REWIND_METHOD => {
                if let Some(Modal::Rewind(modal)) = &mut self.modal
                    && modal.pending
                    && effective_host_id(&modal.host_id) == host
                {
                    modal.pending = false;
                    modal.error = Some(text.clone());
                }
            }
            "agent.permission.resolve.request" => {
                self.handle_question_rpc_error(text.clone());
                self.handle_permission_detail_rpc_error(text.clone());
            }
            "workspace.create.request" => {
                if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
                    modal.pending = false;
                    modal.error = Some(text.clone());
                    modal.idempotency_key = uuid::Uuid::new_v4().to_string();
                }
            }
            "workspace.archive.request" => {
                if let Some(Modal::ArchiveWorkspace(modal)) = &mut self.modal {
                    modal.pending = false;
                    modal.error = Some(text.clone());
                }
            }
            "workspace.title.set.request" => {
                if let Some(Modal::RenameWorkspace(modal)) = &mut self.modal {
                    modal.pending = false;
                    modal.error = Some(text.clone());
                }
            }
            _ => {}
        }
        self.status_message = text;
    }

    pub fn is_hovered(&self, kind: &ClickKind) -> bool {
        if self.hover_target.as_ref() != Some(kind) {
            return false;
        }
        let modal_target = matches!(
            kind,
            ClickKind::OnlineChoice(_)
                | ClickKind::PickerChoice(_)
                | ClickKind::NewAgentSearchArea
                | ClickKind::NewAgentSearchRow(_)
                | ClickKind::NewAgentProviderRow(_)
                | ClickKind::NewAgentModelRow(_)
                | ClickKind::NewAgentPrompt
                | ClickKind::ShareFileConfirm
                | ClickKind::QuestionTab(_)
                | ClickKind::QuestionOption(_)
                | ClickKind::QuestionOtherInput
                | ClickKind::QuestionDismiss
                | ClickKind::QuestionPrimary
        );
        match &self.modal {
            None => !modal_target,
            Some(_) => modal_target,
        }
    }

    /// Re-hit-test the last mouse position against the recorded click targets,
    /// ignoring targets that have no hover feedback.
    pub fn refresh_hover_target(&mut self) {
        self.hover_target = self.hover_pos.and_then(|pos| {
            self.layout
                .click_targets
                .iter()
                .find(|target| target.kind.shows_hover_highlight() && target.rect.contains(pos))
                .map(|target| target.kind.clone())
        });
    }

    pub fn supports_cached_timeline(&self) -> bool {
        self.server_features
            .iter()
            .any(|feature| feature == "agent-timeline-cached-reads-v1")
    }

    pub fn supports_method(&self, method: &str) -> bool {
        self.server_capabilities.iter().any(|item| item == method)
    }

    pub fn supports_bot_for_host(&self, host_id: &str) -> bool {
        let capabilities = if host_id == LOCAL_HOST_ID {
            &self.server_capabilities
        } else {
            match self.host_capabilities.get(host_id) {
                Some(capabilities) => capabilities,
                None => return false,
            }
        };
        BOT_CORE_CAPABILITIES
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

    pub fn open_context_usage_modal(&mut self) {
        if self.current_agent().is_none() {
            self.status_message = "No agent selected".to_owned();
            return;
        }
        self.modal = Some(Modal::ContextUsage);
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
            ledger_loading: supports_ledger,
            ..Default::default()
        };
        self.modal = Some(Modal::Usage(modal));
        self.sync_usage_selection();
        let mut actions = Vec::new();
        if supports_list {
            if let Some(action) = self.request_usage_list(false) {
                actions.push(action);
            }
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
        let mut actions = Vec::new();
        if let Some(action) = self.request_usage_list(true) {
            actions.push(action);
        }
        if ledger_available {
            actions.extend(self.request_usage_ledger_action());
        }
        actions
    }

    /// Single shared path for requesting the provider quota list. Concurrent
    /// callers (badge poll, modal open, modal refresh) share one in-flight request.
    pub fn request_usage_list(&mut self, force: bool) -> Option<Action> {
        if !self.connection.is_connected() || !self.supports_usage_list() {
            return None;
        }
        if self.usage.list_inflight && !force {
            return None;
        }
        self.usage.list_inflight = true;
        self.usage.last_request_tick = Some(self.animation_tick);
        self.usage.list_error = None;
        if self.usage.list.is_some() {
            self.usage.list_refreshing = true;
        } else {
            self.usage.list_loading = true;
        }
        Some(Action::Request {
            method: usage::USAGE_LIST_METHOD.to_owned(),
            params: if force {
                json!({ "forceRefresh": true })
            } else {
                json!({})
            },
        })
    }

    /// Periodic refresh on the UI tick, matching ait's 60s usage stale window.
    pub fn poll_usage(&mut self) -> Vec<Action> {
        const REFRESH_TICKS: u64 = 500;
        if !self.connection.is_connected()
            || !self.supports_usage_list()
            || self.usage.list_inflight
        {
            return Vec::new();
        }
        if self
            .usage
            .last_request_tick
            .is_some_and(|tick| self.animation_tick.saturating_sub(tick) < REFRESH_TICKS)
        {
            return Vec::new();
        }
        self.request_usage_list(false).into_iter().collect()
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
        if matches!(self.modal, Some(Modal::Usage(_))) {
            self.usage.display_as = self.usage.display_as.toggled();
        }
    }

    pub fn usage_items(&self) -> Vec<UsagePin> {
        self.usage
            .list
            .as_ref()
            .map(usage::usage_items)
            .unwrap_or_default()
    }

    fn sync_usage_selection(&mut self) {
        let items = self.usage_items();
        if self
            .usage
            .selected_window
            .as_ref()
            .is_some_and(|selected| items.contains(selected))
        {
            return;
        }
        self.usage.selected_window = items.first().cloned();
    }

    pub fn move_usage_selection(&mut self, delta: isize) {
        if !matches!(self.modal, Some(Modal::Usage(_))) {
            return;
        }
        let items = self.usage_items();
        if items.is_empty() {
            self.usage.selected_window = None;
            return;
        }
        let current = self
            .usage
            .selected_window
            .as_ref()
            .and_then(|selected| items.iter().position(|item| item == selected));
        let next = match current {
            Some(index) => (index as isize + delta).clamp(0, items.len() as isize - 1) as usize,
            None if delta >= 0 => 0,
            None => items.len() - 1,
        };
        self.usage.selected_window = Some(items[next].clone());
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.follow_selection = true;
        }
    }

    pub fn toggle_usage_pin(&mut self) {
        if !matches!(self.modal, Some(Modal::Usage(_))) {
            return;
        }
        self.sync_usage_selection();
        let Some(selected) = self.usage.selected_window.clone() else {
            return;
        };
        let Some(list) = self.usage.list.as_ref() else {
            return;
        };
        let mut pins =
            usage::effective_usage_pins(list, self.usage.pins.as_deref(), self.usage.display_as);
        if let Some(index) = pins.iter().position(|pin| pin == &selected) {
            pins.remove(index);
        } else {
            pins.push(selected);
        }
        self.usage.pins = Some(pins);
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.follow_selection = true;
        }
    }

    pub fn scroll_usage(&mut self, delta: isize) {
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.follow_selection = false;
            modal.scroll = if delta < 0 {
                modal
                    .scroll
                    .saturating_sub(delta.unsigned_abs().min(u16::MAX as usize) as u16)
            } else {
                modal
                    .scroll
                    .saturating_add(delta.min(u16::MAX as isize) as u16)
            };
        }
    }

    pub fn usage_scroll_home(&mut self) {
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.follow_selection = false;
            modal.scroll = 0;
        }
    }

    pub fn usage_scroll_end(&mut self) {
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.follow_selection = false;
            modal.scroll = u16::MAX;
        }
    }

    /// Scroll the Help modal content by `delta` lines (clamped again on render).
    pub fn scroll_help(&mut self, delta: isize) {
        self.help_scroll = if delta < 0 {
            self.help_scroll
                .saturating_sub(delta.unsigned_abs().min(u16::MAX as usize) as u16)
        } else {
            self.help_scroll
                .saturating_add(delta.min(u16::MAX as isize) as u16)
        };
    }

    /// Scroll the Online Service modal body by `delta` lines.
    pub fn scroll_online(&mut self, delta: isize) {
        if let Some(Modal::Online(modal)) = &mut self.modal {
            modal.scroll = if delta < 0 {
                modal
                    .scroll
                    .saturating_sub(delta.unsigned_abs().min(u16::MAX as usize) as u16)
            } else {
                modal
                    .scroll
                    .saturating_add(delta.min(u16::MAX as isize) as u16)
            };
        }
    }

    /// Scroll the Question modal body by `delta` lines.
    pub fn scroll_question(&mut self, delta: isize) {
        if let Some(Modal::Question(modal)) = &mut self.modal {
            modal.scroll = page_scroll_offset(modal.scroll, delta);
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
        let removed_agents: Vec<String> = self
            .agents
            .iter()
            .filter(|agent| effective_host_id(&agent.host_id) == host_id)
            .map(|agent| agent.id.clone())
            .collect();
        let removed_workspaces: Vec<String> = self
            .workspaces
            .iter()
            .filter(|workspace| effective_host_id(&workspace.host_id) == host_id)
            .map(|workspace| workspace.id.clone())
            .collect();
        self.workspaces
            .retain(|workspace| effective_host_id(&workspace.host_id) != host_id);
        self.agents
            .retain(|agent| effective_host_id(&agent.host_id) != host_id);
        for agent_id in &removed_agents {
            self.open_subagent_tabs.remove(agent_id);
            self.discard_agent_draft(agent_id);
        }
        let removed_bot_tabs: Vec<String> = self
            .bot_tabs
            .iter()
            .filter(|(workspace_id, modal)| {
                modal.host_id == host_id || removed_workspaces.contains(workspace_id)
            })
            .map(|(workspace_id, _)| workspace_id.clone())
            .collect();
        for workspace_id in &removed_bot_tabs {
            if let Some(modal) = self.bot_tabs.get(workspace_id)
                && let Some(session_id) = modal
                    .conversation
                    .as_ref()
                    .and_then(|conversation| conversation.session_agent_id.as_deref())
            {
                self.open_subagent_tabs.remove(session_id);
            }
            self.discard_agent_draft(&bot_tab_id(workspace_id));
        }
        self.bot_tabs.retain(|workspace_id, modal| {
            modal.host_id != host_id && !removed_workspaces.contains(workspace_id)
        });
        self.remove_file_tabs_for_host(host_id);
        self.sync_synthetic_agents();
        self.clear_schedule_host_state(host_id);
        self.prune_history_host(host_id);
        self.clear_bot_catalog_cache_for_host(host_id);
        self.host_features.remove(host_id);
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

    pub fn copy_agent_id(&mut self, agent_id: &str) -> Vec<Action> {
        let agent_id = agent_id.trim();
        if agent_id.is_empty() {
            return Vec::new();
        }
        self.status_message = format!("Agent ID 已复制到剪贴板: {agent_id}");
        vec![Action::CopyText {
            text: agent_id.to_owned(),
        }]
    }

    pub fn copy_current_agent_id(&mut self) -> Vec<Action> {
        let Some(agent_id) = self.current_agent().map(|agent| agent.id.clone()) else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        self.copy_agent_id(&agent_id)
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

    #[allow(dead_code)]
    pub fn current_workspace_agents(&self) -> Vec<&AgentSnapshot> {
        let Some(ws_id) = self.selected_workspace.as_deref() else {
            return Vec::new();
        };
        self.agents_in_workspace(ws_id)
    }

    /// Whether `agent` is a workspace root that opens a tab by default.
    /// Only agents without a parent and not dispatched by a Workspace Bot
    /// (`ait.bot.*` labels) are roots; every subagent (same workspace,
    /// cross-workspace, orphaned, or spawned by a hidden Bot session) and every
    /// Bot-dispatched task stays out of the tab bar until the user explicitly
    /// opens it.
    pub fn is_workspace_root_agent(&self, agent: &AgentSnapshot) -> bool {
        agent.parent_agent_id.is_none() && !agent.is_bot_dispatched()
    }

    fn bot_agent_owner_workspace(&self, agent: &AgentSnapshot) -> String {
        if let Some(scope) = agent.bot_scope.as_deref()
            && !scope.trim().is_empty()
        {
            return scope.to_owned();
        }
        self.agent_workspace_id(agent)
    }

    /// Whether `agent` occupies a workspace tab: root agents, explicitly
    /// opened subagents, and the synthetic Workspace Bot tab.
    pub fn is_visible_tab_agent(&self, agent: &AgentSnapshot) -> bool {
        is_bot_tab_id(&agent.id)
            || is_file_tab_id(&agent.id)
            || self.is_workspace_root_agent(agent)
            || self.open_subagent_tabs.contains(&agent.id)
    }

    /// Agent id whose children the active view presents as subagents.
    /// Every tab (normal Agent or Workspace Bot) uses the same selected tab id.
    pub fn subagent_parent_id(&self) -> Option<String> {
        self.selected_agent.clone()
    }

    /// Whether `id` is the hidden session agent of any open Workspace Bot.
    /// The daemon excludes these internal Agents from `agent.list.request`, so
    /// they never exist in `self.agents`; other endpoints still address them by
    /// full id (ADR-221).
    pub fn is_bot_session_agent(&self, id: &str) -> bool {
        self.bot_tabs.values().any(|modal| {
            modal
                .conversation
                .as_ref()
                .and_then(|conversation| conversation.session_agent_id.as_deref())
                == Some(id)
        })
    }

    /// A Bot turn creates the hidden session only when it starts running, and
    /// reset rotates it. Mirror `ait`, which exposes the session row only after
    /// a started (non-queued) turn of the current conversation generation.
    fn bot_session_started(modal: &BotModal) -> bool {
        let Some(conversation) = modal.conversation.as_ref() else {
            return false;
        };
        if conversation.session_agent_id.is_none() {
            return false;
        }
        modal
            .turns
            .iter()
            .any(|turn| turn.generation == conversation.generation && turn.status != "queued")
    }

    /// Data adapter: synthesize the AgentSnapshot behind a Workspace Bot tab
    /// so the common tab, composer, subagent and input paths can treat it as
    /// an ordinary Agent tab.
    fn bot_tab_snapshot(&self, modal: &BotModal) -> AgentSnapshot {
        let execution = modal.bot.as_ref().map(|bot| &bot.execution);
        let running = modal.turns.iter().any(|turn| turn.is_pending());
        let status = if modal.loading && !modal.loaded {
            "initializing"
        } else if running {
            "running"
        } else if modal.error.is_some() && modal.bot.is_none() {
            "error"
        } else {
            "idle"
        };
        let provider = execution
            .map(|execution| execution.provider.clone())
            .filter(|provider| !provider.trim().is_empty())
            .unwrap_or_else(|| "bot".to_owned());
        let cwd = self
            .workspaces
            .iter()
            .find(|workspace| workspace.id == modal.workspace_id)
            .map(|workspace| workspace.workspace_directory.clone())
            .unwrap_or_default();
        let updated_at = modal
            .turns
            .iter()
            .filter_map(|turn| (!turn.created_at.is_empty()).then_some(turn.created_at.clone()))
            .max();
        AgentSnapshot {
            id: bot_tab_id(&modal.workspace_id),
            provider,
            cwd,
            workspace_id: Some(modal.workspace_id.clone()),
            model: execution.and_then(|execution| execution.model.clone()),
            thinking: execution.and_then(|execution| execution.thinking.clone()),
            mode: execution.and_then(|execution| execution.mode_id.clone()),
            mode_id: execution.and_then(|execution| execution.mode_id.clone()),
            status: status.to_owned(),
            title: Some("🤖 Bot".to_owned()),
            last_error: modal.error.clone(),
            updated_at,
            host_id: modal.host_id.clone(),
            ..Default::default()
        }
    }

    fn bot_session_snapshot_for(&self, modal: &BotModal) -> Option<AgentSnapshot> {
        if !Self::bot_session_started(modal) {
            return None;
        }
        let conversation = modal.conversation.as_ref()?;
        let session_id = conversation.session_agent_id.clone()?;
        let provider = modal
            .bot
            .as_ref()
            .map(|bot| bot.execution.provider.clone())
            .filter(|provider| !provider.trim().is_empty())
            .unwrap_or_else(|| "bot".to_owned());
        let cwd = self
            .workspaces
            .iter()
            .find(|workspace| workspace.id == modal.workspace_id)
            .map(|workspace| workspace.workspace_directory.clone())
            .unwrap_or_default();
        let running = modal.turns.iter().any(|turn| turn.is_pending());
        let updated_at = modal
            .turns
            .iter()
            .filter_map(|turn| (!turn.created_at.is_empty()).then_some(turn.created_at.clone()))
            .max();
        Some(AgentSnapshot {
            id: session_id,
            provider,
            cwd,
            workspace_id: Some(modal.workspace_id.clone()),
            status: if running { "running" } else { "idle" }.to_owned(),
            title: Some("Bot session".to_owned()),
            updated_at,
            host_id: modal.host_id.clone(),
            parent_agent_id: Some(bot_tab_id(&modal.workspace_id)),
            ..Default::default()
        })
    }

    /// Rebuild the data-adapter AgentSnapshots from the open Bot tabs: one
    /// synthetic snapshot per Bot tab and one for its hidden conversation
    /// session (a child of the Bot tab, listed as its subagent).
    pub fn sync_synthetic_agents(&mut self) {
        let mut snapshots = HashMap::new();
        for modal in self.bot_tabs.values() {
            let tab = self.bot_tab_snapshot(modal);
            snapshots.insert(tab.id.clone(), tab);
            if let Some(session) = self.bot_session_snapshot_for(modal) {
                snapshots.insert(session.id.clone(), session);
            }
        }
        for tab in self.file_tab_snapshots() {
            snapshots.insert(tab.id.clone(), tab);
        }
        self.synthetic_agents = snapshots;
    }

    /// Subagent rows of the active tab.
    pub fn current_subagents(&self) -> Vec<&AgentSnapshot> {
        let Some(parent_id) = self.selected_agent.as_deref() else {
            return Vec::new();
        };
        self.subagents_of(parent_id)
    }

    /// Direct children of `parent_agent_id` (and for a Workspace Bot tab,
    /// top-level tasks dispatched by that Bot), active/running/needs-input
    /// first, closed last, then newest `updated_at` and id ascending.
    pub fn subagents_of(&self, parent_agent_id: &str) -> Vec<&AgentSnapshot> {
        let bot_workspace = bot_tab_workspace(parent_agent_id);
        let mut seen = HashSet::new();
        let mut list: Vec<&AgentSnapshot> = self
            .agents
            .iter()
            .chain(self.synthetic_agents.values())
            .filter(|agent| {
                agent.parent_agent_id.as_deref() == Some(parent_agent_id)
                    || bot_workspace.is_some_and(|ws_id| {
                        agent.parent_agent_id.is_none()
                            && agent.is_bot_dispatched()
                            && self.bot_agent_owner_workspace(agent) == ws_id
                    })
            })
            .filter(|agent| seen.insert(agent.id.as_str()))
            .collect();
        let rank = |agent: &AgentSnapshot| -> u8 {
            if agent.status == "closed" {
                3
            } else if agent.has_pending_permission() || agent.status == "needs_input" {
                0
            } else if matches!(agent.status.as_str(), "running" | "initializing") {
                1
            } else {
                2
            }
        };
        list.sort_by(|a, b| {
            rank(a)
                .cmp(&rank(b))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    /// Tabs shown for `workspace_id`: workspace root agents, explicitly opened
    /// subagents (including a Bot's hidden session) and the Workspace Bot tab.
    pub fn tab_agents_in_workspace(&self, workspace_id: &str) -> Vec<AgentSnapshot> {
        let mut list: Vec<AgentSnapshot> = self
            .agents_in_workspace(workspace_id)
            .into_iter()
            .filter(|agent| self.is_visible_tab_agent(agent))
            .cloned()
            .collect();
        for snapshot in self.synthetic_agents.values() {
            if snapshot.workspace_id.as_deref() != Some(workspace_id) {
                continue;
            }
            if !self.is_visible_tab_agent(snapshot) {
                continue;
            }
            if !self.agents.iter().any(|agent| agent.id == snapshot.id) {
                list.push(snapshot.clone());
            }
        }
        let order = self.workspace_tab_order.get(workspace_id);
        let rank =
            |agent: &AgentSnapshot| order.and_then(|ids| ids.iter().position(|id| id == &agent.id));
        list.sort_by(|a, b| {
            match (rank(a), rank(b)) {
                (Some(left), Some(right)) => return left.cmp(&right),
                (Some(_), None) => return std::cmp::Ordering::Less,
                (None, Some(_)) => return std::cmp::Ordering::Greater,
                (None, None) => {}
            }
            let a_closed = a.status == "closed";
            let b_closed = b.status == "closed";
            let a_bot = is_bot_tab_id(&a.id);
            let b_bot = is_bot_tab_id(&b.id);
            let a_file = is_file_tab_id(&a.id);
            let b_file = is_file_tab_id(&b.id);
            a_closed
                .cmp(&b_closed)
                .then_with(|| a_bot.cmp(&b_bot))
                .then_with(|| a_file.cmp(&b_file))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    pub fn current_workspace_tabs(&self) -> Vec<AgentSnapshot> {
        let Some(ws_id) = self.selected_workspace.as_deref() else {
            return Vec::new();
        };
        self.tab_agents_in_workspace(ws_id)
    }

    #[allow(dead_code)]
    pub fn has_bot_tab(&self, workspace_id: &str) -> bool {
        self.bot_tabs.contains_key(workspace_id)
    }

    pub fn is_bot_tab_active(&self) -> bool {
        self.selected_bot_workspace().is_some()
    }

    fn selected_bot_workspace(&self) -> Option<&str> {
        let ws_id = self.selected_agent.as_deref().and_then(bot_tab_workspace)?;
        (self.selected_workspace.as_deref() == Some(ws_id) && self.bot_tabs.contains_key(ws_id))
            .then_some(ws_id)
    }

    pub fn active_bot(&self) -> Option<&BotModal> {
        let ws_id = self.selected_bot_workspace()?;
        self.bot_tabs.get(ws_id)
    }

    pub fn active_bot_mut(&mut self) -> Option<&mut BotModal> {
        let ws_id = self.selected_bot_workspace()?.to_owned();
        self.bot_tabs.get_mut(&ws_id)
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
        if agents.iter().any(|a| {
            a.status == "error"
                || a.status == "failed"
                || a.attention_reason.as_deref() == Some("error")
        }) || workspace.is_some_and(|w| w.status == "failed" || w.status == "error")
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

        let to_item =
            |entry: &WsEntry<'_>, show_project: bool, show_host: bool| SidebarWorkspaceItem {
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
                            .then_with(|| all_entries[b].latest_ts.cmp(&all_entries[a].latest_ts))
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

    /// First visible tab across ordered workspaces, falling back to any agent.
    fn first_tab_agent_id(&self) -> Option<String> {
        for ws_id in self.ordered_workspace_ids() {
            if let Some(agent) = self.tab_agents_in_workspace(&ws_id).into_iter().next() {
                return Some(agent.id);
            }
        }
        self.ordered_agent_ids().into_iter().find(|id| {
            self.agent_by_id(id)
                .is_some_and(|agent| self.is_visible_tab_agent(agent))
        })
    }

    pub fn agent_by_id(&self, id: &str) -> Option<&AgentSnapshot> {
        self.agents
            .iter()
            .find(|agent| agent.id == id)
            .or_else(|| self.synthetic_agents.get(id))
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

    /// Unified content scrolling for Agent and Bot tabs.
    pub fn scroll_current_up(&mut self, lines: usize) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.scroll_up(lines.min(u16::MAX as usize) as u16);
        } else if self.is_bot_tab_active() {
            self.bot_scroll(-(lines as isize));
        } else if let Some(view) = self.current_view_mut() {
            view.scroll_up(lines);
        }
    }

    pub fn scroll_current_down(&mut self, lines: usize) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.scroll_down(lines.min(u16::MAX as usize) as u16);
        } else if self.is_bot_tab_active() {
            self.bot_scroll(lines as isize);
        } else if let Some(view) = self.current_view_mut() {
            view.scroll_down(lines);
        }
    }

    pub fn page_up_current(&mut self) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.page_up();
        } else if self.is_bot_tab_active() {
            self.bot_scroll(-(PAGE_SCROLL_LINES as isize));
        } else if let Some(view) = self.current_view_mut() {
            view.page_up();
        }
    }

    pub fn page_down_current(&mut self) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.page_down();
        } else if self.is_bot_tab_active() {
            self.bot_scroll(PAGE_SCROLL_LINES as isize);
        } else if let Some(view) = self.current_view_mut() {
            view.page_down();
        }
    }

    pub fn home_current(&mut self) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.home();
        } else if self.is_bot_tab_active() {
            self.bot_scroll_home();
        } else if let Some(view) = self.current_view_mut() {
            view.home();
        }
    }

    pub fn end_current(&mut self) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.end();
        } else if self.is_bot_tab_active() {
            self.bot_scroll_end();
        } else if let Some(view) = self.current_view_mut() {
            view.end();
        }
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
        if agent.pending_permissions.is_empty() {
            return None;
        }
        let offset = self
            .pending_permission_offsets
            .get(&agent.id)
            .copied()
            .unwrap_or(0)
            % agent.pending_permissions.len();
        let permission = agent.pending_permissions.get(offset)?;
        Some((agent, permission))
    }

    /// 1-based position and total count of the active permission on the current agent.
    pub fn current_permission_position(&self) -> Option<(usize, usize)> {
        let agent = self.current_agent()?;
        let len = agent.pending_permissions.len();
        if len == 0 {
            return None;
        }
        let offset = self
            .pending_permission_offsets
            .get(&agent.id)
            .copied()
            .unwrap_or(0)
            % len;
        Some((offset + 1, len))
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
                    if !remote_server_id.is_empty() && remote_server_id == self.local_server_id {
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
                    let remote_features = server_info
                        .get("features")
                        .and_then(Value::as_array)
                        .map(|features| {
                            features
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    self.host_features.insert(host_id.clone(), remote_features);
                    self.clear_bot_catalog_cache_for_host(&host_id);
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
                self.clear_bot_catalog_cache_for_host(LOCAL_HOST_ID);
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
                    if let Some(local) = self.hosts.iter_mut().find(|host| host.id == LOCAL_HOST_ID)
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
                // Seed the shared quota snapshot for the status-bar indicator.
                self.usage.list_inflight = false;
                self.usage.list_loading = false;
                self.usage.list_refreshing = false;
                self.usage.last_request_tick = None;
                if let Some(action) = self.request_usage_list(false) {
                    actions.push(action);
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
                {
                    actions.push(self.fetch_timeline_action(agent_id.clone()));
                    actions.push(Action::SubscribeTimeline { agent_id });
                }
                actions
            }
            ClientEvent::Disconnected { host_id, reason } => {
                let disconnected_host = effective_host_id(&host_id).to_owned();
                self.clear_pending_requests_for_host(&host_id);
                self.clear_bot_catalog_cache_for_host(&disconnected_host);
                if let Some(Modal::Fork(modal)) = &mut self.modal
                    && modal.pending
                    && effective_host_id(&modal.host_id) == disconnected_host
                {
                    modal.pending = false;
                    modal.stage = crate::fork::ForkStage::Confirm;
                    modal.error = Some(format!("Host disconnected: {reason}"));
                    modal.idempotency_key = uuid::Uuid::new_v4().to_string();
                }
                if let Some(Modal::Rewind(modal)) = &mut self.modal
                    && modal.pending
                    && effective_host_id(&modal.host_id) == disconnected_host
                {
                    modal.pending = false;
                    modal.error = Some(format!("Host disconnected: {reason}"));
                }
                self.handle_question_host_disconnected(&host_id, &reason);
                self.clear_autocomplete_cache_for_host(&host_id);
                self.handle_permission_detail_host_disconnected(&host_id, &reason);
                if host_id != LOCAL_HOST_ID {
                    // Drop the remote host's records; reselect if needed.
                    self.remove_host_records(&host_id);
                    self.reconcile_question_modal();
                    self.reconcile_permission_detail_modal();
                    self.reconcile_rewind_modal();
                    if let Some(first) = self.ordered_workspace_ids().first().cloned() {
                        return self.select_workspace(first);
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
                    }
                }
                if let Some(dir) = self.bot_directory.as_mut() {
                    dir.pending.clear();
                    dir.inflight.clear();
                    dir.loading = false;
                    dir.loaded = true;
                }
                self.workspace_subscription_id = None;
                self.agent_subscription_id = None;
                self.timeline_subscription_id = None;
                self.timeline_subscription_agent = None;
                self.server_capabilities.clear();
                self.server_features.clear();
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
                self.in_flight_send_queued.clear();
                self.status_message = format!("Disconnected: {reason}");
                Vec::new()
            }
            ClientEvent::RpcResult {
                host_id,
                method,
                request_id,
                result,
            } => {
                let context = self.take_pending_request(&request_id);
                self.on_rpc_result_for_host_with_context(
                    &method,
                    result,
                    &host_id,
                    context.as_ref(),
                )
            }
            ClientEvent::RpcError {
                host_id,
                method,
                request_id,
                code,
                message,
            } => {
                let context = request_id
                    .as_deref()
                    .and_then(|id| self.take_pending_request(id));
                let text = format!("{method} failed: {code}: {message}");
                if method.starts_with("provider.")
                    && effective_host_id(&host_id) == LOCAL_HOST_ID
                    && let Some(Modal::NewAgent(modal)) = &mut self.modal
                {
                    modal.providers_loading = false;
                    modal.models_loading = false;
                    if modal.providers.is_empty() && modal.models.is_empty() {
                        modal.error = Some(text.clone());
                    } else if modal.models.is_empty() {
                        modal.models_error = Some(text.clone());
                    }
                }
                if method.starts_with("provider.") {
                    self.handle_schedule_provider_error(&host_id, &text);
                    self.handle_bot_provider_error(&host_id, &method, &text);
                    self.handle_bot_agent_config_provider_error(&host_id, &method, &text);
                }
                if SCHEDULE_METHODS.contains(&method.as_str()) {
                    self.handle_schedule_rpc_error(&host_id, &method, &text);
                }
                self.handle_history_rpc_error(&host_id, &method, &text);
                if method == crate::command_center::DIRECTORY_SUGGESTIONS_METHOD {
                    match context.as_ref().map(|ctx| &ctx.origin) {
                        Some(RequestOrigin::CommandCenterFileSearch { .. }) => {
                            self.on_directory_suggestions_error(
                                &host_id,
                                text.clone(),
                                context.as_ref(),
                            );
                        }
                        Some(RequestOrigin::ComposerFileSearch { .. }) => {
                            self.on_composer_directory_suggestions_error(
                                &host_id,
                                text.clone(),
                                context.as_ref(),
                            );
                        }
                        _ if matches!(self.modal, Some(Modal::CommandCenter(_))) => {
                            self.on_directory_suggestions_error(
                                &host_id,
                                text.clone(),
                                context.as_ref(),
                            );
                        }
                        _ => {
                            self.on_composer_directory_suggestions_error(
                                &host_id,
                                text.clone(),
                                context.as_ref(),
                            );
                        }
                    }
                }
                if method == crate::autocomplete::AGENT_COMMANDS_LIST_METHOD {
                    self.on_agent_commands_list_error(&host_id, text.clone());
                }
                self.handle_file_rpc_error(&host_id, &method, &text, context.as_ref());
                self.handle_git_diff_rpc_error(&host_id, &method, &text, context.as_ref());
                let mut bot_actions = Vec::new();
                if method.starts_with("bot.") {
                    bot_actions = self.handle_bot_rpc_error(
                        &host_id,
                        &method,
                        &code,
                        &message,
                        &text,
                        context.as_ref(),
                    );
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
                if method == "workspace.title.set.request"
                    && let Some(Modal::RenameWorkspace(modal)) = &mut self.modal
                {
                    modal.pending = false;
                    modal.error = Some(text.clone());
                }
                if method == crate::rewind::AGENT_REWIND_METHOD
                    && let Some(Modal::Rewind(modal)) = &mut self.modal
                {
                    modal.pending = false;
                    modal.error = Some(text.clone());
                }
                if matches!(
                    method.as_str(),
                    "agent.cancel.request"
                        | "agent.archive.request"
                        | crate::task_board::AGENT_ATTENTION_CLEAR_METHOD
                ) {
                    self.handle_task_board_rpc_error(&method, &text.clone());
                }
                let fork_error = match method.as_str() {
                    crate::fork::AGENT_FORK_CONTEXT_METHOD => true,
                    crate::fork::AGENT_CREATE_METHOD => match context.as_ref() {
                        Some(ctx) => ctx.origin == RequestOrigin::ForkCreate,
                        None => true,
                    },
                    _ => false,
                };
                if fork_error
                    && let Some(Modal::Fork(modal)) = &mut self.modal
                    && modal.pending
                {
                    modal.pending = false;
                    modal.stage = crate::fork::ForkStage::Confirm;
                    modal.error = Some(text.clone());
                    modal.idempotency_key = uuid::Uuid::new_v4().to_string();
                }
                if method == "agent.permission.resolve.request" {
                    self.handle_question_rpc_error(text.clone());
                    self.handle_permission_detail_rpc_error(text.clone());
                }
                let mut actions = bot_actions;
                if method == usage::USAGE_LIST_METHOD {
                    self.usage.list_loading = false;
                    self.usage.list_refreshing = false;
                    self.usage.list_inflight = false;
                    self.usage.list_error = Some(text.clone());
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
                if method == "agent.message.send.request" {
                    self.in_flight_send_queued.pop_front();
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

    #[cfg(test)]
    pub fn on_rpc_result_for_host(
        &mut self,
        method: &str,
        result: Value,
        host_id: &str,
    ) -> Vec<Action> {
        self.on_rpc_result_for_host_with_context(method, result, host_id, None)
    }

    fn on_rpc_result_for_host_with_context(
        &mut self,
        method: &str,
        result: Value,
        host_id: &str,
        context: Option<&RequestContext>,
    ) -> Vec<Action> {
        if self.is_local_duplicate_host(host_id) {
            return Vec::new();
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
                    self.open_subagent_tabs.remove(agent_id);
                    self.discard_agent_draft(agent_id);
                }
                self.mark_schedule_agents_loaded(host_id);
                if host_id == LOCAL_HOST_ID && parsed.subscription_id.is_some() {
                    self.agent_subscription_id = parsed.subscription_id;
                }
                let mut actions = Vec::new();
                let still_selected = self.selected_agent.as_deref().is_some_and(|id| {
                    self.agent_by_id(id)
                        .is_some_and(|agent| self.is_visible_tab_agent(agent))
                });
                if !still_selected {
                    if let Some(first) = self.first_tab_agent_id() {
                        actions.extend(self.select_agent(first));
                    } else {
                        if let Some(old) = self.selected_agent.clone() {
                            self.discard_agent_draft(&old);
                        }
                        self.selected_agent = None;
                    }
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
                    self.upsert_agent(agent);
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
                let local = effective_host_id(host_id) == LOCAL_HOST_ID;
                if local && !parsed.providers.is_empty() {
                    self.provider_list_cache = Some(parsed.providers.clone());
                }
                let mut actions = Vec::new();
                if local && let Some(Modal::NewAgent(modal)) = &mut self.modal {
                    modal.set_providers(parsed.providers.clone(), &self.provider_models_cache);
                    // Background-refresh models for every available provider
                    // so global search and the model list stay fresh; cached
                    // lists remain visible until each response replaces them.
                    for provider in &modal.providers {
                        if !provider.available
                            || actions.iter().any(|action| {
                                matches!(action, Action::FetchModels { provider: p } if p == &provider.provider)
                            })
                        {
                            continue;
                        }
                        actions.push(Action::FetchModels {
                            provider: provider.provider.clone(),
                        });
                    }
                }
                actions.extend(self.apply_bot_provider_list(host_id, &parsed.providers));
                actions.extend(self.apply_bot_agent_config_providers(host_id, &parsed.providers));
                actions.extend(self.apply_schedule_provider_list(host_id, parsed.providers.clone()));
                actions
            }
            "provider.models.list.request" => {
                let parsed = ModelsResult::from_value(&result);
                let local = effective_host_id(host_id) == LOCAL_HOST_ID;
                if local && parsed.error.is_none() && !parsed.provider.is_empty() {
                    self.provider_models_cache
                        .insert(parsed.provider.clone(), parsed.models.clone());
                }
                let picker_agent_model = match &self.modal {
                    Some(Modal::Picker(picker)) => self
                        .agent_by_id(&picker.agent_id)
                        .and_then(|a| a.model.clone()),
                    _ => None,
                };
                self.apply_schedule_models_result(host_id, &parsed);
                self.apply_bot_models_result(host_id, &parsed);
                let bot_agent_actions = self.apply_bot_agent_config_models(host_id, &parsed);
                match &mut self.modal {
                    Some(Modal::NewAgent(modal)) if local => {
                        let is_current = match modal.selected_provider() {
                            Some(provider) => provider.provider == parsed.provider,
                            None => {
                                modal.desired_provider.as_deref() == Some(parsed.provider.as_str())
                            }
                        };
                        if is_current {
                            modal.models_loading = false;
                            if let Some(error) = parsed.error {
                                // A failed background refresh keeps the
                                // cached list visible; only surface the error
                                // when there is no cached data to show.
                                if modal.models.is_empty() {
                                    modal.models_error = Some(error);
                                    modal.model_idx = 0;
                                }
                            } else {
                                modal.models_error = None;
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
                        if local
                            && picker.provider == parsed.provider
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
                    if let Some((workspace_id, name)) = renamed.filter(|(_, name)| !name.is_empty())
                        && let Some(workspace) =
                            self.workspaces.iter_mut().find(|w| w.id == workspace_id)
                    {
                        workspace.title = Some(name);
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
                    actions.push(Action::FetchTimeline {
                        agent_id,
                        allow_cached: false,
                    });
                } else {
                    self.status_message = format!("已{}", mode.label());
                }
                actions
            }
            "agent.create.request" => {
                let fork_create = match context {
                    Some(ctx) => ctx.origin == RequestOrigin::ForkCreate,
                    None => matches!(
                        &self.modal,
                        Some(Modal::Fork(modal))
                            if modal.pending
                                && modal.stage == crate::fork::ForkStage::CreatingAgent
                    ),
                };
                if fork_create {
                    return self.handle_fork_create_result(host_id, &result);
                }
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
                    self.status_message = format!("Create agent failed: {error}");
                    return actions;
                }
                if let Some(id) = agent_id {
                    self.status_message = format!("Created agent {}", short_id(&id));
                    actions.extend(self.select_agent(id));
                } else {
                    self.status_message = "Create agent failed: missing agent id".to_owned();
                }
                actions
            }
            "agent.message.send.request" => {
                let queued = self.in_flight_send_queued.pop_front().unwrap_or(false);
                let accepted = result
                    .get("accepted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if accepted {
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
            crate::command_center::DIRECTORY_SUGGESTIONS_METHOD => {
                match context.map(|ctx| &ctx.origin) {
                    Some(RequestOrigin::CommandCenterFileSearch { .. }) => {
                        self.on_directory_suggestions_result(host_id, result, context);
                    }
                    Some(RequestOrigin::ComposerFileSearch { .. }) => {
                        self.on_composer_directory_suggestions_result(host_id, result, context);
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
            crate::autocomplete::AGENT_COMMANDS_LIST_METHOD => {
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
                self.open_subagent_tabs.remove(&id);
                self.discard_agent_draft(&id);
                if self.selected_agent.as_deref() == Some(id.as_str()) {
                    self.selected_agent = None;
                    if let Some(next) = self.first_tab_agent_id() {
                        let actions = self.select_agent(next);
                        self.reconcile_question_modal();
                        self.reconcile_permission_detail_modal();
                        return actions;
                    }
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
            if self.selected_agent.is_none() && opens_tab_by_default {
                actions.extend(self.select_agent(agent_id));
            }
        }
        self.reconcile_question_modal();
        self.reconcile_permission_detail_modal();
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
    }

    pub fn select_workspace(&mut self, workspace_id: String) -> Vec<Action> {
        self.selected_workspace = Some(workspace_id.clone());
        self.mode = InputMode::Normal;
        let ws_tabs: Vec<String> = self
            .tab_agents_in_workspace(&workspace_id)
            .into_iter()
            .map(|agent| agent.id)
            .filter(|id| !is_bot_tab_id(id))
            .collect();
        let preferred = self
            .workspace_active_agent
            .get(&workspace_id)
            .filter(|id| ws_tabs.iter().any(|tab| tab == *id))
            .cloned()
            .or_else(|| ws_tabs.first().cloned());
        if let Some(agent_id) = preferred {
            self.select_agent(agent_id)
        } else {
            self.clear_selected_agent()
        }
    }

    fn clear_selected_agent(&mut self) -> Vec<Action> {
        self.stash_active_draft();
        self.selected_agent = None;
        let mut actions = Vec::new();
        if let Some(old) = self.timeline_subscription_id.take() {
            actions.push(Action::ReleaseSubscription(old));
        }
        self.timeline_subscription_agent = None;
        actions
    }

    pub fn select_agent(&mut self, agent_id: String) -> Vec<Action> {
        if is_file_tab_id(&agent_id) {
            let Some((ws_id, is_stale)) = self
                .file_tabs
                .get(&agent_id)
                .map(|tab| (tab.workspace_id.clone(), tab.stale))
            else {
                return Vec::new();
            };
            self.selected_workspace = Some(ws_id);
            let mut actions = Vec::new();
            if self.selected_agent.as_deref() != Some(agent_id.as_str()) {
                self.stash_active_draft();
                self.selected_agent = Some(agent_id.clone());
                self.mode = InputMode::Normal;
                if let Some(old) = self.timeline_subscription_id.take() {
                    actions.push(Action::ReleaseSubscription(old));
                }
                self.timeline_subscription_agent = None;
            }
            if is_stale {
                actions.extend(self.refresh_file_tab(&agent_id));
            }
            return actions;
        }
        if is_bot_tab_id(&agent_id) {
            let Some(ws_id) = bot_tab_workspace(&agent_id).map(str::to_owned) else {
                return Vec::new();
            };
            if !self.bot_tabs.contains_key(&ws_id) {
                return Vec::new();
            }
            self.selected_workspace = Some(ws_id);
            if self.selected_agent.as_deref() == Some(agent_id.as_str()) {
                return Vec::new();
            }
            self.stash_active_draft();
            self.selected_agent = Some(agent_id.clone());
            self.restore_agent_draft(&agent_id);
            self.mode = InputMode::Normal;
            let mut actions = Vec::new();
            if let Some(old) = self.timeline_subscription_id.take() {
                actions.push(Action::ReleaseSubscription(old));
            }
            self.timeline_subscription_agent = None;
            return actions;
        }
        if let Some(agent) = self.agent_by_id(&agent_id).cloned() {
            let ws_id = self.agent_workspace_id(&agent);
            self.selected_workspace = Some(ws_id.clone());
            self.workspace_active_agent.insert(ws_id, agent_id.clone());
        }
        if self.selected_agent.as_deref() == Some(agent_id.as_str()) {
            return Vec::new();
        }
        self.stash_active_draft();
        self.selected_agent = Some(agent_id.clone());
        self.restore_agent_draft(&agent_id);
        self.reset_composer_autocomplete_ui();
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

    /// Open a subagent as a tab (even in another workspace) and focus its timeline.
    pub fn open_subagent(&mut self, agent_id: String) -> Vec<Action> {
        self.open_subagent_tabs.insert(agent_id.clone());
        if let Some(workspace_id) = self
            .agent_by_id(&agent_id)
            .map(|agent| self.agent_workspace_id(agent))
        {
            self.selected_workspace = Some(workspace_id);
        }
        let actions = self.select_agent(agent_id);
        self.focus = Focus::Timeline;
        actions
    }

    /// Moves the live composer/attachments into `agent_drafts` under the
    /// currently selected agent, dropping empty drafts.
    fn stash_active_draft(&mut self) {
        let Some(agent_id) = self.selected_agent.clone() else {
            self.reset_active_draft();
            return;
        };
        let draft = AgentDraft {
            composer: std::mem::take(&mut self.composer),
            attachments: std::mem::take(&mut self.draft_attachments),
        };
        if draft.is_empty() {
            if let Some(old) = self.agent_drafts.remove(&agent_id) {
                remove_attachment_files(&old.attachments);
            }
        } else if let Some(old) = self.agent_drafts.insert(agent_id, draft) {
            remove_attachment_files(&old.attachments);
        }
    }

    /// Loads the saved draft for `agent_id` into the live composer fields.
    fn restore_agent_draft(&mut self, agent_id: &str) {
        if let Some(draft) = self.agent_drafts.remove(agent_id) {
            self.composer = draft.composer;
            self.draft_attachments = draft.attachments;
        } else {
            self.reset_active_draft();
        }
    }

    /// Clears the live draft and removes its staged attachment files.
    fn reset_active_draft(&mut self) {
        self.composer = Composer::default();
        self.reset_composer_autocomplete_ui();
        remove_attachment_files(&std::mem::take(&mut self.draft_attachments));
    }

    /// Drops an agent's draft, live or saved, including attachment files.
    fn discard_agent_draft(&mut self, agent_id: &str) {
        self.pending_fork_contexts.remove(agent_id);
        self.clear_autocomplete_cache_for_agent(agent_id);
        if self.selected_agent.as_deref() == Some(agent_id) {
            self.reset_active_draft();
        }
        if let Some(draft) = self.agent_drafts.remove(agent_id) {
            remove_attachment_files(&draft.attachments);
        }
    }

    /// Restores a failed upload to the draft of the agent that started it,
    /// even when another tab is currently active.
    fn restore_pending_draft(
        &mut self,
        agent_id: &str,
        text: String,
        attachments: Vec<DraftAttachment>,
    ) {
        if self.selected_agent.as_deref() == Some(agent_id) {
            self.composer.set_text(text);
            remove_attachment_files(&std::mem::replace(&mut self.draft_attachments, attachments));
        } else {
            let mut composer = Composer::default();
            composer.set_text(text);
            if let Some(old) = self.agent_drafts.insert(
                agent_id.to_owned(),
                AgentDraft {
                    composer,
                    attachments,
                },
            ) {
                remove_attachment_files(&old.attachments);
            }
        }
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

    /// Clamped PageUp/PageDown movement for the workspace list (no wrap).
    pub fn move_selection_page(&mut self, delta: isize) -> Vec<Action> {
        let ids = self.ordered_workspace_ids();
        if ids.is_empty() {
            return Vec::new();
        }
        let current = self
            .selected_workspace
            .as_deref()
            .and_then(|id| ids.iter().position(|item| item == id))
            .unwrap_or(0);
        let next = page_selection(current, delta, ids.len());
        if next == current {
            return Vec::new();
        }
        self.select_workspace(ids[next].clone())
    }

    pub fn move_agent_tab(&mut self, delta: isize) -> Vec<Action> {
        let ids: Vec<String> = self
            .current_workspace_tabs()
            .into_iter()
            .map(|a| a.id)
            .collect();
        let total = ids.len();
        if total == 0 {
            return Vec::new();
        }
        let current = self
            .selected_agent
            .as_deref()
            .and_then(|id| ids.iter().position(|item| item == id))
            .unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(total as isize) as usize;
        if next == current && self.selected_agent.as_deref() == Some(ids[next].as_str()) {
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
            .tab_agents_in_workspace(&workspace_id)
            .into_iter()
            .map(|agent| agent.id)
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
        let Some(agent_id) = self
            .current_workspace_tabs()
            .get(index)
            .map(|a| a.id.clone())
        else {
            return Vec::new();
        };
        self.select_agent(agent_id)
    }

    pub fn refresh_actions(&mut self) -> Vec<Action> {
        if self.is_file_tab_active() {
            return self.refresh_active_file_tab();
        }
        if self.is_bot_tab_active() {
            self.status_message = "Refreshing Bot…".to_owned();
            return self.refresh_bot_modal();
        }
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
        if let Some(current_id) = self.selected_agent.clone()
            && let Some(agent) = self.agent_by_id(&current_id)
            && agent.pending_permissions.len() > 1
        {
            let count = agent.pending_permissions.len();
            let current_offset = self
                .pending_permission_offsets
                .get(&current_id)
                .copied()
                .unwrap_or(0)
                % count;
            if current_offset + 1 < count {
                let next_offset = current_offset + 1;
                self.pending_permission_offsets
                    .insert(current_id, next_offset);
                self.status_message = format!(
                    "Pending approval {}/{} on current agent",
                    next_offset + 1,
                    count
                );
                return Vec::new();
            } else if pending.len() == 1 {
                self.pending_permission_offsets.insert(current_id, 0);
                self.status_message = format!("Pending approval 1/{count} on current agent");
                return Vec::new();
            } else {
                self.pending_permission_offsets.insert(current_id, 0);
            }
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
        if self
            .agent_by_id(&next)
            .is_some_and(|agent| !self.is_workspace_root_agent(agent))
        {
            self.open_subagent_tabs.insert(next.clone());
        }
        self.select_agent(next)
    }

    pub fn cancel_current(&mut self) -> Vec<Action> {
        if self.is_file_tab_active() {
            self.status_message = "文件预览 Tab 无需停止运行".to_owned();
            return Vec::new();
        }
        if self.is_bot_tab_active() {
            return self.cancel_bot_turn();
        }
        let Some(agent) = self.current_agent() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if agent.status != "running" {
            self.status_message = format!("Agent is {}; nothing to cancel", agent.status);
            return Vec::new();
        }
        let agent_id = agent.id.clone();
        let host_id = effective_host_id(&agent.host_id).to_owned();
        self.status_message = "Cancelling agent…".to_owned();
        vec![Action::CancelAgent { agent_id, host_id }]
    }

    pub fn archive_current(&mut self) -> Vec<Action> {
        let Some(agent_id) = self.selected_agent.clone() else {
            self.status_message = "No agent tab to close".to_owned();
            return Vec::new();
        };
        self.close_agent_tab(agent_id)
    }

    /// Close an agent tab: the Workspace Bot tab only closes its view, a
    /// subagent only loses its tab view (layout-only), root agents are archived
    /// through the daemon.
    pub fn close_agent_tab(&mut self, agent_id: String) -> Vec<Action> {
        if is_file_tab_id(&agent_id) {
            return self.close_file_tab(&agent_id);
        }
        if let Some(workspace_id) = bot_tab_workspace(&agent_id).map(str::to_owned) {
            return self.close_bot_tab_for(&workspace_id);
        }
        let Some(agent) = self.agent_by_id(&agent_id).cloned() else {
            return self.archive_agent(agent_id);
        };
        if self.is_workspace_root_agent(&agent) {
            return self.archive_agent(agent_id);
        }
        self.open_subagent_tabs.remove(&agent_id);
        let mut actions = Vec::new();
        if self.selected_agent.as_deref() == Some(agent_id.as_str()) {
            let ws_id = self.agent_workspace_id(&agent);
            let tabs: Vec<String> = self
                .tab_agents_in_workspace(&ws_id)
                .into_iter()
                .map(|a| a.id)
                .filter(|id| id != &agent_id)
                .collect();
            let preferred_parent = agent.parent_agent_id.clone().or_else(|| {
                agent
                    .is_bot_dispatched()
                    .then(|| bot_tab_id(&self.bot_agent_owner_workspace(&agent)))
            });
            let parent = preferred_parent
                .as_deref()
                .filter(|parent_id| tabs.iter().any(|id| id == parent_id))
                .map(str::to_owned);
            let target = parent.or_else(|| tabs.first().cloned());
            actions = match target {
                Some(target) => self.select_agent(target),
                None => self.clear_selected_agent(),
            };
            self.focus = Focus::Timeline;
            self.mode = InputMode::Normal;
        }
        self.status_message = format!("Closed subagent tab {}", short_id(&agent_id));
        actions
    }

    pub fn archive_agent(&mut self, agent_id: String) -> Vec<Action> {
        let host_id = self.host_for_agent(&agent_id);
        self.status_message = format!("Closing tab {}…", short_id(&agent_id));
        vec![Action::ArchiveAgent { agent_id, host_id }]
    }

    /// Open the share-file window: prepare a one-shot drop directory on this
    /// host and hand the user a command to run in their local terminal.
    /// The command is also returned as `CopyText` for OSC 52 delivery.
    pub fn open_share_file_modal(&mut self) -> Vec<Action> {
        if matches!(self.modal, Some(Modal::ShareFile(_))) {
            return Vec::new();
        }
        let short_id = &uuid::Uuid::new_v4().simple().to_string()[..8];
        let drop_dir = std::env::temp_dir().join("ait-tui-share").join(short_id);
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
        self.status_message =
            "Share command copied to clipboard; run it in your local terminal".to_owned();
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
                modal.error = Some(
                    "No file received yet — run the command in your local terminal first"
                        .to_owned(),
                );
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
            Some(
                "This host does not support file upload — update the host to share files"
                    .to_owned(),
            )
        } else if self.draft_attachments.len() >= MAX_DRAFT_ATTACHMENTS {
            Some(format!(
                "At most {MAX_DRAFT_ATTACHMENTS} attachments per message"
            ))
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
        remove_attachment_files(&std::mem::take(&mut self.draft_attachments));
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

    pub fn can_rewind_agent(&self, agent: &AgentSnapshot) -> bool {
        !is_bot_tab_id(&agent.id)
            && !is_file_tab_id(&agent.id)
            && self.host_supports_method(&agent.host_id, crate::rewind::AGENT_REWIND_METHOD)
            && agent.rewind.any()
    }

    pub fn open_rewind_modal(&mut self) -> Vec<Action> {
        let Some(agent) = self.current_agent().cloned() else {
            return Vec::new();
        };
        if is_bot_tab_id(&agent.id) || is_file_tab_id(&agent.id) {
            return Vec::new();
        }
        if !self.can_rewind_agent(&agent) {
            self.status_message = "当前 Agent 或主机不支持 Rewind".to_owned();
            return Vec::new();
        }
        let selected = self
            .timeline_views
            .get(&agent.id)
            .and_then(|view| view.selected_entry);
        let Some(index) = selected else {
            self.status_message = "请先用 [ / ] 或点击选中一条用户消息".to_owned();
            return Vec::new();
        };
        self.open_rewind_modal_for_entry(index)
    }

    pub fn open_rewind_modal_for_entry(&mut self, index: usize) -> Vec<Action> {
        let Some(agent) = self.current_agent().cloned() else {
            return Vec::new();
        };
        if !self.can_rewind_agent(&agent) {
            self.status_message = "当前 Agent 或主机不支持 Rewind".to_owned();
            return Vec::new();
        }
        let Some(entry) = self
            .timelines
            .get(&agent.id)
            .and_then(|tl| tl.entries.get(index))
            .cloned()
        else {
            self.status_message = "请先用 [ / ] 或点击选中一条用户消息".to_owned();
            return Vec::new();
        };
        if entry.item_type() != "user_message" {
            self.status_message = "只能回退到用户消息（You）".to_owned();
            return Vec::new();
        }
        let Some(message_id) = entry.message_id().map(str::to_owned) else {
            self.status_message = "该消息缺少 messageId，无法回退".to_owned();
            return Vec::new();
        };
        let options = agent.rewind.available_modes();
        if options.is_empty() {
            self.status_message = "当前 Agent 或主机不支持 Rewind".to_owned();
            return Vec::new();
        }
        let rewound_text = timeline::item_text(&entry.item);
        let host_id = self.host_for_agent(&agent.id);
        self.modal = Some(Modal::Rewind(crate::rewind::RewindModal::new(
            agent.id,
            host_id,
            message_id,
            rewound_text,
            options,
        )));
        Vec::new()
    }

    pub fn rewind_enter_confirm(&mut self) {
        if let Some(Modal::Rewind(modal)) = &mut self.modal
            && !modal.pending
            && modal.selected_mode().is_some()
        {
            modal.step = crate::rewind::RewindStep::Confirm;
            modal.error = None;
        }
    }

    pub fn rewind_back_to_select(&mut self) {
        if let Some(Modal::Rewind(modal)) = &mut self.modal
            && !modal.pending
        {
            modal.step = crate::rewind::RewindStep::SelectMode;
            modal.error = None;
        }
    }

    pub fn reconcile_rewind_modal(&mut self) {
        if let Some(Modal::Rewind(modal)) = &self.modal
            && self.agent_by_id(&modal.agent_id).is_none()
        {
            self.modal = None;
        }
    }

    pub fn submit_rewind_modal(&mut self) -> Vec<Action> {
        let Some(Modal::Rewind(modal)) = &self.modal else {
            return Vec::new();
        };
        if modal.pending || modal.step != crate::rewind::RewindStep::Confirm {
            return Vec::new();
        }
        let Some(mode) = modal.selected_mode() else {
            return Vec::new();
        };
        let agent_id = modal.agent_id.clone();
        let host_id = modal.host_id.clone();
        let message_id = modal.message_id.clone();
        if let Some(Modal::Rewind(modal)) = &mut self.modal {
            modal.pending = true;
            modal.error = None;
        }
        self.status_message = format!("正在{}…", mode.label());
        vec![Action::RewindAgent {
            agent_id,
            host_id,
            message_id,
            mode,
        }]
    }

    fn restore_rewound_draft_if_empty(&mut self, agent_id: &str, rewound_text: &str) -> bool {
        if self.selected_agent.as_deref() == Some(agent_id) {
            if let Some(next) =
                crate::rewind::restore_composer_text_if_empty(self.composer.text(), rewound_text)
            {
                self.composer.set_text(next);
                return true;
            }
            return false;
        }
        let current = self
            .agent_drafts
            .get(agent_id)
            .map(|draft| draft.composer.text())
            .unwrap_or("");
        let Some(next) = crate::rewind::restore_composer_text_if_empty(current, rewound_text)
        else {
            return false;
        };
        let entry = self.agent_drafts.entry(agent_id.to_owned()).or_default();
        entry.composer.set_text(next);
        true
    }

    pub fn can_fork_agent(&self, agent: &AgentSnapshot) -> bool {
        !is_bot_tab_id(&agent.id)
            && !is_file_tab_id(&agent.id)
            && self.host_supports_method(&agent.host_id, crate::fork::AGENT_FORK_CONTEXT_METHOD)
    }

    pub fn current_fork_context(&self) -> Option<&crate::fork::PendingForkContext> {
        self.selected_agent
            .as_deref()
            .and_then(|id| self.pending_fork_contexts.get(id))
    }

    pub fn open_fork_modal(&mut self) -> Vec<Action> {
        let Some(agent) = self.current_agent().cloned() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if is_bot_tab_id(&agent.id) || is_file_tab_id(&agent.id) {
            self.status_message = "当前 Tab 不支持 Fork".to_owned();
            return Vec::new();
        }
        if !self.can_fork_agent(&agent) {
            self.status_message = "当前 Agent 或主机不支持 Fork 消息".to_owned();
            return Vec::new();
        }
        let selected = self
            .timeline_views
            .get(&agent.id)
            .and_then(|view| view.selected_entry);
        let Some(index) = selected else {
            self.status_message = "请先用 [ / ] 或点击选中一条 Assistant 消息".to_owned();
            return Vec::new();
        };
        self.open_fork_modal_for_entry(index)
    }

    pub fn open_fork_modal_for_entry(&mut self, index: usize) -> Vec<Action> {
        let Some(agent) = self.current_agent().cloned() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if is_bot_tab_id(&agent.id) || is_file_tab_id(&agent.id) {
            self.status_message = "当前 Tab 不支持 Fork".to_owned();
            return Vec::new();
        }
        if !self.can_fork_agent(&agent) {
            self.status_message = "当前 Agent 或主机不支持 Fork 消息".to_owned();
            return Vec::new();
        }
        if agent.provider.trim().is_empty() || agent.cwd.trim().is_empty() {
            self.status_message = "当前 Agent 缺少 provider 或工作目录，无法分叉".to_owned();
            return Vec::new();
        }
        let Some(entry) = self
            .timelines
            .get(&agent.id)
            .and_then(|timeline| timeline.entries.get(index))
            .cloned()
        else {
            self.status_message = "请先用 [ / ] 或点击选中一条 Assistant 消息".to_owned();
            return Vec::new();
        };
        if entry.item_type() != "assistant_message" {
            self.status_message = "只能分叉 Assistant 消息".to_owned();
            return Vec::new();
        }
        let Some(message_id) = entry.message_id().map(str::to_owned) else {
            self.status_message = "该消息缺少 messageId，无法分叉".to_owned();
            return Vec::new();
        };
        let host_id = self.host_for_agent(&agent.id);
        let preview = crate::fork::compact_preview(&timeline::item_text(&entry.item), 120);
        self.modal = Some(Modal::Fork(crate::fork::ForkModal::new(
            &agent, host_id, message_id, preview,
        )));
        Vec::new()
    }

    pub fn submit_fork_modal(&mut self) -> Vec<Action> {
        let Some(Modal::Fork(modal)) = &self.modal else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let host_id = modal.host_id.clone();
        if modal.attachment.is_some() {
            let params = crate::fork::build_fork_create_params(modal);
            if let Some(Modal::Fork(modal)) = &mut self.modal {
                modal.pending = true;
                modal.stage = crate::fork::ForkStage::CreatingAgent;
                modal.error = None;
            }
            self.status_message = crate::fork::ForkStage::CreatingAgent.label().to_owned();
            return vec![Action::RequestTo {
                host_id,
                method: crate::fork::AGENT_CREATE_METHOD.to_owned(),
                params,
            }];
        }
        let agent_id = modal.agent_id.clone();
        let boundary_message_id = modal.boundary_message_id.clone();
        if let Some(Modal::Fork(modal)) = &mut self.modal {
            modal.pending = true;
            modal.stage = crate::fork::ForkStage::RequestingContext;
            modal.error = None;
        }
        self.status_message = crate::fork::ForkStage::RequestingContext.label().to_owned();
        vec![Action::RequestTo {
            host_id,
            method: crate::fork::AGENT_FORK_CONTEXT_METHOD.to_owned(),
            params: crate::fork::build_fork_context_params(&agent_id, &boundary_message_id),
        }]
    }

    fn handle_fork_context_result(&mut self, _host_id: &str, result: &Value) -> Vec<Action> {
        let Some(Modal::Fork(modal)) = &self.modal else {
            return Vec::new();
        };
        if !modal.pending || modal.stage != crate::fork::ForkStage::RequestingContext {
            return Vec::new();
        }
        match crate::fork::parse_fork_context_response(result) {
            Err(error) => {
                if let Some(Modal::Fork(modal)) = &mut self.modal {
                    modal.pending = false;
                    modal.stage = crate::fork::ForkStage::Confirm;
                    modal.error = Some(error.clone());
                    modal.idempotency_key = uuid::Uuid::new_v4().to_string();
                }
                self.status_message = error;
                Vec::new()
            }
            Ok(payload) => {
                let params = match &mut self.modal {
                    Some(Modal::Fork(modal)) => {
                        modal.attachment = Some(payload.attachment);
                        modal.item_count = payload.item_count;
                        modal.stage = crate::fork::ForkStage::CreatingAgent;
                        modal.error = None;
                        (
                            modal.host_id.clone(),
                            crate::fork::build_fork_create_params(modal),
                        )
                    }
                    _ => return Vec::new(),
                };
                self.status_message = crate::fork::ForkStage::CreatingAgent.label().to_owned();
                vec![Action::RequestTo {
                    host_id: params.0,
                    method: crate::fork::AGENT_CREATE_METHOD.to_owned(),
                    params: params.1,
                }]
            }
        }
    }

    fn handle_fork_create_result(&mut self, host_id: &str, result: &Value) -> Vec<Action> {
        let Some(Modal::Fork(modal)) = &self.modal else {
            return Vec::new();
        };
        let modal = modal.clone();
        match crate::fork::parse_create_agent_response(result) {
            Err(error) => {
                if let Some(Modal::Fork(modal)) = &mut self.modal {
                    modal.pending = false;
                    modal.stage = crate::fork::ForkStage::Confirm;
                    modal.error = Some(error.clone());
                    modal.idempotency_key = uuid::Uuid::new_v4().to_string();
                }
                self.status_message = error;
                Vec::new()
            }
            Ok(created) => {
                let mut agent = created.agent.unwrap_or_else(|| AgentSnapshot {
                    id: created.agent_id.clone(),
                    provider: modal.provider.clone(),
                    cwd: modal.cwd.clone(),
                    workspace_id: modal.workspace_id.clone(),
                    model: modal.model.clone(),
                    thinking: modal.thinking_option_id.clone(),
                    mode: modal.mode_id.clone(),
                    mode_id: modal.mode_id.clone(),
                    status: "idle".to_owned(),
                    title: Some(modal.new_title.clone()),
                    host_id: modal.host_id.clone(),
                    ..Default::default()
                });
                if agent.host_id.is_empty() {
                    agent.host_id = if modal.host_id.is_empty() {
                        host_id.to_owned()
                    } else {
                        modal.host_id.clone()
                    };
                }
                if agent.workspace_id.is_none() {
                    agent.workspace_id = modal.workspace_id.clone();
                }
                if agent.title.is_none() {
                    agent.title = Some(modal.new_title.clone());
                }
                let agent_id = agent.id.clone();
                let Some(attachment) = modal.attachment.clone() else {
                    let error = "分叉失败：缺少对话上下文附件".to_owned();
                    if let Some(Modal::Fork(modal)) = &mut self.modal {
                        modal.pending = false;
                        modal.stage = crate::fork::ForkStage::Confirm;
                        modal.error = Some(error.clone());
                        modal.idempotency_key = uuid::Uuid::new_v4().to_string();
                    }
                    self.status_message = error;
                    return Vec::new();
                };
                self.upsert_agent(agent);
                self.pending_fork_contexts.insert(
                    agent_id.clone(),
                    crate::fork::PendingForkContext {
                        attachment,
                        item_count: modal.item_count,
                        source_agent_id: modal.agent_id.clone(),
                    },
                );
                self.modal = None;
                self.mode = InputMode::Normal;
                self.status_message = format!(
                    "已分叉到新 Tab（{} 条上下文将在下一条消息附带）",
                    modal.item_count
                );
                let actions = self.select_agent(agent_id);
                self.focus = Focus::Timeline;
                actions
            }
        }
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
        let removed_bot_session = self.bot_tabs.remove(workspace_id).and_then(|modal| {
            modal
                .conversation
                .as_ref()
                .and_then(|conversation| conversation.session_agent_id.clone())
        });
        if let Some(session_id) = removed_bot_session.as_deref() {
            let retired: Vec<String> = self
                .synthetic_agents
                .values()
                .filter(|agent| {
                    agent.id == session_id || agent.parent_agent_id.as_deref() == Some(session_id)
                })
                .map(|agent| agent.id.clone())
                .collect();
            for id in retired {
                self.open_subagent_tabs.remove(&id);
                self.discard_agent_draft(&id);
            }
        }
        let bot_draft_id = bot_tab_id(workspace_id);
        self.discard_agent_draft(&bot_draft_id);
        let mut unsub_actions = self.remove_file_tabs_for_workspace(workspace_id);
        self.sync_synthetic_agents();
        for agent_id in &removed_agents {
            self.agents.retain(|agent| &agent.id != agent_id);
            self.open_subagent_tabs.remove(agent_id);
            self.timelines.remove(agent_id);
            self.timeline_views.remove(agent_id);
            self.discard_agent_draft(agent_id);
        }
        self.workspace_active_agent.remove(workspace_id);
        self.workspace_tab_order.remove(workspace_id);
        if !was_selected {
            return unsub_actions;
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
            unsub_actions.extend(self.select_workspace(next_id));
            return unsub_actions;
        }
        self.selected_workspace = None;
        self.selected_agent = None;
        if let Some(old) = self.timeline_subscription_id.take() {
            unsub_actions.push(Action::ReleaseSubscription(old));
        }
        self.timeline_subscription_agent = None;
        unsub_actions
    }

    pub fn open_subagents_picker(&mut self) -> Vec<Action> {
        self.sync_synthetic_agents();
        let Some(parent_agent_id) = self.subagent_parent_id() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        let subagents: Vec<AgentSnapshot> = self
            .subagents_of(&parent_agent_id)
            .into_iter()
            .cloned()
            .collect();
        if subagents.is_empty() {
            self.status_message = "No subagents for current agent".to_owned();
            return Vec::new();
        }
        let options: Vec<SelectOption> = subagents
            .iter()
            .map(|subagent| {
                let (symbol, _) = crate::ui::sidebar::status_symbol(subagent);
                let open = if self.open_subagent_tabs.contains(&subagent.id) {
                    " [open]"
                } else {
                    ""
                };
                let pending = if subagent.has_pending_permission() {
                    " [!]"
                } else {
                    ""
                };
                SelectOption {
                    id: subagent.id.clone(),
                    label: format!(
                        "{symbol} {} [{} · {}]{open}{pending}",
                        subagent.display_title(),
                        subagent.status,
                        subagent.provider
                    ),
                }
            })
            .collect();
        let title = format!("Subagents ({})", options.len());
        self.modal = Some(Modal::Picker(PickerModal {
            kind: PickerKind::Subagent {
                parent_agent_id: parent_agent_id.clone(),
            },
            agent_id: parent_agent_id,
            provider: String::new(),
            current_id: None,
            title,
            options,
            selected_idx: 0,
            loading: false,
            filter: String::new(),
            error: None,
        }));
        Vec::new()
    }

    /// Close layout-only tabs of a retired Bot session (the hidden session tab
    /// itself and any visible child tabs spawned from it).
    fn retire_bot_session_subagent_tabs(&mut self, session_agent_id: &str) -> Vec<Action> {
        let mut retired_ids: Vec<String> = self
            .agents
            .iter()
            .chain(self.synthetic_agents.values())
            .filter(|agent| {
                (agent.id == session_agent_id
                    || agent.parent_agent_id.as_deref() == Some(session_agent_id))
                    && (self.open_subagent_tabs.contains(&agent.id)
                        || self.selected_agent.as_deref() == Some(agent.id.as_str()))
            })
            .map(|agent| agent.id.clone())
            .collect();
        if retired_ids.is_empty() && self.open_subagent_tabs.contains(session_agent_id) {
            retired_ids.push(session_agent_id.to_owned());
        }
        retired_ids.sort();
        retired_ids.dedup();
        for retired_id in &retired_ids {
            self.open_subagent_tabs.remove(retired_id);
        }
        let mut actions = Vec::new();
        if let Some(selected) = self.selected_agent.clone()
            && retired_ids.contains(&selected)
        {
            let next = self.selected_workspace.as_deref().and_then(|workspace_id| {
                self.tab_agents_in_workspace(workspace_id)
                    .into_iter()
                    .find(|agent| !retired_ids.contains(&agent.id))
                    .map(|agent| agent.id)
            });
            actions = match next {
                Some(agent_id) => self.select_agent(agent_id),
                None => self.clear_selected_agent(),
            };
        }
        for retired_id in &retired_ids {
            self.discard_agent_draft(retired_id);
        }
        actions
    }

    pub fn open_model_picker(&mut self) -> Vec<Action> {
        if self.is_bot_tab_active() {
            return self.open_bot_model_editor();
        }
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
        if self.is_bot_tab_active() {
            self.status_message = "Bot 的 Thinking 请在 Bot 设置中修改".to_owned();
            return Vec::new();
        }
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
        if self.is_bot_tab_active() {
            self.status_message = "Bot 的 Mode 请在 Bot 设置中修改".to_owned();
            return Vec::new();
        }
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
            PickerKind::Subagent { .. } => self.open_subagent(option.id),
        }
    }

    fn remove_agent_and_reselect(&mut self, agent_id: &str) -> Vec<Action> {
        let was_selected = self.selected_agent.as_deref() == Some(agent_id);
        let ws_id = self
            .agent_by_id(agent_id)
            .map(|a| self.agent_workspace_id(a))
            .or_else(|| self.selected_workspace.clone());
        let closed_idx = ws_id.as_deref().and_then(|id| {
            self.tab_agents_in_workspace(id)
                .into_iter()
                .position(|agent| agent.id == agent_id)
        });

        self.agents.retain(|a| a.id != agent_id);
        self.open_subagent_tabs.remove(agent_id);
        self.timelines.remove(agent_id);
        self.timeline_views.remove(agent_id);
        self.workspace_active_agent.retain(|_, v| v != agent_id);
        self.discard_agent_draft(agent_id);

        if !was_selected {
            return Vec::new();
        }

        let remaining: Vec<String> = ws_id
            .as_deref()
            .map(|id| {
                self.tab_agents_in_workspace(id)
                    .into_iter()
                    .map(|agent| agent.id.clone())
                    .collect()
            })
            .unwrap_or_default();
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

    /// Whether the current Agent Tab is waiting for the user's confirmation
    /// (a finished turn with no pending permission review).
    pub fn current_agent_awaiting_confirmation(&self) -> bool {
        if self.is_file_tab_active() {
            return false;
        }
        let Some(agent) = self.current_agent() else {
            return false;
        };
        if agent.has_pending_permission() {
            return false;
        }
        !matches!(
            agent.status.as_str(),
            "running" | "initializing" | "error" | "failed" | "closed"
        )
    }

    /// Quick reply from the Agent Tab Normal mode: `y` sends "yes, continue"
    /// and `d` sends "no, deny" without entering Insert mode.
    pub fn quick_reply_current(&mut self, affirmative: bool) -> Vec<Action> {
        let Some(agent_id) = self.selected_agent.clone() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        let Some(agent) = self.agent_by_id(&agent_id) else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if agent.has_pending_permission() {
            return self.resolve_current_permission(affirmative);
        }
        if matches!(agent.status.as_str(), "running" | "initializing") {
            self.status_message = "Agent is still running".to_owned();
            return Vec::new();
        }
        if matches!(agent.status.as_str(), "error" | "failed" | "closed") {
            self.status_message = "Agent is not waiting for confirmation".to_owned();
            return Vec::new();
        }
        let text = if affirmative {
            "yes, continue"
        } else {
            "no, deny"
        };
        if self.is_bot_tab_active() {
            return self.send_bot_text(text.to_owned());
        }
        if self.pending_send.is_some() {
            self.status_message = "Waiting for the previous upload to finish…".to_owned();
            return Vec::new();
        }
        let attachments = self
            .pending_fork_contexts
            .get(&agent_id)
            .map(|context| vec![context.attachment.clone()])
            .unwrap_or_default();
        self.in_flight_send_queued.push_back(false);
        self.status_message = "Sending message…".to_owned();
        vec![Action::SendMessage {
            agent_id,
            text: text.to_owned(),
            active_turn_behavior: None,
            images: Vec::new(),
            attachments,
        }]
    }

    pub fn resolve_current_permission(&mut self, allow: bool) -> Vec<Action> {
        let Some((agent, permission)) = self.current_permission() else {
            self.status_message = "No pending permission on current agent".to_owned();
            return Vec::new();
        };
        if permission.question_form().is_some() {
            if allow {
                self.open_question_modal();
            } else {
                self.status_message =
                    "Question requires form — press y to answer or dismiss inside".to_owned();
            }
            return Vec::new();
        }
        let agent_id = permission.action_agent_id(&agent.id).to_owned();
        let host_id = effective_host_id(&agent.host_id).to_owned();
        let request_id = permission.id.clone();
        let requesting_agent_id = permission.requesting_agent_id.clone();
        let behavior = if allow { "allow" } else { "deny" };
        let selected_action_id = permission.preferred_action(allow).map(|action| action.id);
        self.status_message = format!(
            "{} permission {}",
            if allow { "Allowing" } else { "Denying" },
            short_id(&request_id)
        );
        vec![Action::ResolvePermission {
            agent_id,
            host_id,
            request_id,
            behavior: behavior.to_owned(),
            selected_action_id,
            requesting_agent_id,
            updated_input: None,
            message: None,
        }]
    }

    pub fn send_current_composer(&mut self) -> Vec<Action> {
        self.send_composer_with_behavior(None)
    }

    /// Ctrl+J: queue the draft behind the active turn when the agent is running.
    pub fn queue_current_composer(&mut self) -> Vec<Action> {
        let behavior = self
            .current_agent_running()
            .then_some("queue")
            .map(str::to_owned);
        self.send_composer_with_behavior(behavior)
    }

    fn send_composer_with_behavior(&mut self, active_turn_behavior: Option<String>) -> Vec<Action> {
        if self.is_bot_tab_active() {
            return self.send_bot_message();
        }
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
                        self.status_message = format!(
                            "Cannot read attached file {}: {error}",
                            attachment.file_name
                        );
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
        self.reset_composer_autocomplete_ui();
        let queued = active_turn_behavior.as_deref() == Some("queue");
        let verb = if queued {
            "Message queued"
        } else {
            "Sending message…"
        };
        if files.is_empty() {
            self.clear_draft_attachments();
            self.in_flight_send_queued.push_back(queued);
            self.status_message = verb.to_owned();
            let attachments = self
                .pending_fork_contexts
                .get(&agent_id)
                .map(|context| vec![context.attachment.clone()])
                .unwrap_or_default();
            return vec![Action::SendMessage {
                agent_id,
                text,
                active_turn_behavior,
                images,
                attachments,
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
        self.in_flight_send_queued.push_back(queued);
        self.status_message = if queued {
            "Message queued".to_owned()
        } else {
            "Sending message…".to_owned()
        };
        let mut attachments = pending.uploaded;
        if let Some(context) = self.pending_fork_contexts.get(&pending.agent_id) {
            attachments.push(context.attachment.clone());
        }
        vec![Action::SendMessage {
            agent_id: pending.agent_id,
            text: pending.text,
            active_turn_behavior: pending.active_turn_behavior,
            images: pending.images,
            attachments,
        }]
    }

    fn fail_pending_send(&mut self, message: String) {
        let Some(pending) = self.pending_send.take() else {
            return;
        };
        self.restore_pending_draft(&pending.agent_id, pending.text, pending.original);
        self.status_message = message;
    }

    pub fn open_rename_agent_modal(&mut self) -> Vec<Action> {
        if self.is_bot_tab_active() {
            self.status_message = "Bot Tab 不支持重命名".to_owned();
            return Vec::new();
        }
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
        vec![Action::RequestTo {
            host_id,
            method: "workspace.title.set.request".to_owned(),
            params: json!({ "workspaceId": workspace_id, "title": name }),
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
            .and_then(|host_id| modal.hosts.iter().position(|host| host.id == host_id))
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
        let has_cached_providers = self.provider_list_cache.is_some();
        let mut modal = NewAgentModal {
            providers_loading: !has_cached_providers,
            // 默认聚焦全局模型搜索：打开即可按名称搜索模型；Tab 进入 Prompt。
            focus: ModalFocus::Search,
            desired_provider,
            desired_model,
            models: cached_models,
            model_idx,
            models_loading,
            ..Default::default()
        };
        if let Some(providers) = self.provider_list_cache.clone() {
            modal.set_providers(providers, &self.provider_models_cache);
        }
        self.modal = Some(Modal::NewAgent(modal));
        // Always refresh providers in the background; the cached list stays
        // on screen until the response replaces it.
        vec![Action::FetchProviders]
    }

    pub fn new_agent_move_provider(&mut self, delta: isize) -> Vec<Action> {
        let provider = match &mut self.modal {
            Some(Modal::NewAgent(modal)) => modal.move_provider(delta, &self.provider_models_cache),
            _ => None,
        };
        provider
            .map(|provider| vec![Action::FetchModels { provider }])
            .unwrap_or_default()
    }

    pub fn new_agent_move_provider_page(&mut self, delta: isize) -> Vec<Action> {
        let provider = match &mut self.modal {
            Some(Modal::NewAgent(modal)) => {
                modal.move_provider_page(delta, &self.provider_models_cache)
            }
            _ => None,
        };
        provider
            .map(|provider| vec![Action::FetchModels { provider }])
            .unwrap_or_default()
    }

    pub fn new_agent_move_model_page(&mut self, delta: isize) {
        if let Some(Modal::NewAgent(modal)) = &mut self.modal {
            modal.move_model_page(delta);
        }
    }

    pub fn new_agent_select_provider(&mut self, index: usize) -> Vec<Action> {
        let provider = match &mut self.modal {
            Some(Modal::NewAgent(modal)) => {
                modal.select_provider(index, &self.provider_models_cache)
            }
            _ => None,
        };
        provider
            .map(|provider| vec![Action::FetchModels { provider }])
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

    fn bot_request_action(&self, host_id: &str, method: &str, params: Value) -> Action {
        if host_id == LOCAL_HOST_ID {
            Action::Request {
                method: method.to_owned(),
                params,
            }
        } else {
            Action::RequestTo {
                host_id: host_id.to_owned(),
                method: method.to_owned(),
                params,
            }
        }
    }

    fn bot_fetch_providers_action(&self, host_id: &str) -> Action {
        let host = effective_host_id(host_id);
        if host == LOCAL_HOST_ID {
            Action::FetchProviders
        } else {
            Action::RequestTo {
                host_id: host.to_owned(),
                method: "provider.available.list.request".to_owned(),
                params: json!({}),
            }
        }
    }

    fn bot_fetch_models_action(&self, host_id: &str, provider: String) -> Action {
        let host = effective_host_id(host_id);
        if host == LOCAL_HOST_ID {
            Action::FetchModels { provider }
        } else {
            Action::RequestTo {
                host_id: host.to_owned(),
                method: "provider.models.list.request".to_owned(),
                params: json!({ "provider": provider }),
            }
        }
    }

    fn bot_host_supports(&self, host_id: &str, method: &str) -> bool {
        let capabilities = if host_id == LOCAL_HOST_ID {
            &self.server_capabilities
        } else {
            match self.host_capabilities.get(host_id) {
                Some(capabilities) => capabilities,
                None => return false,
            }
        };
        capabilities.iter().any(|item| item == method)
    }

    pub fn open_bot_tab(&mut self) -> Vec<Action> {
        let Some(workspace) = self.current_workspace().cloned() else {
            self.status_message = "No workspace selected".to_owned();
            return Vec::new();
        };
        if workspace.id == OTHER_WORKSPACE_ID {
            self.status_message = "No workspace selected".to_owned();
            return Vec::new();
        }
        let ws_id = workspace.id.clone();
        if let Some(existing) = self.bot_tabs.get(&ws_id) {
            let needs_refresh = existing.supported
                && !existing.loading
                && (!existing.loaded
                    || (existing.bot.is_none()
                        && existing.error.is_some()
                        && existing.view == BotPane::Chat));
            let mut actions = self.select_bot_tab();
            if !needs_refresh {
                return actions;
            }
            let Some(modal) = self.bot_tabs.get_mut(&ws_id) else {
                return actions;
            };
            modal.error = None;
            modal.loading = modal.bot.is_none();
            let host_id = modal.host_id.clone();
            let workspace_id = modal.workspace_id.clone();
            let params = json!({ "workspaceId": workspace_id.clone() });
            self.queue_request_hint(
                &host_id,
                BOT_GET_METHOD,
                &params,
                RequestOrigin::BotTab {
                    workspace_id: workspace_id.clone(),
                },
            );
            actions.push(self.bot_request_action(&host_id, BOT_GET_METHOD, params));
            self.sync_synthetic_agents();
            return actions;
        }
        let host_id = effective_host_id(&workspace.host_id).to_owned();
        let supported = self.supports_bot_for_host(&host_id);
        let modal = BotModal {
            host_id: host_id.clone(),
            workspace_id: ws_id.clone(),
            workspace_title: workspace.display_name().to_owned(),
            supported,
            loading: supported,
            follow: true,
            ..Default::default()
        };
        self.bot_tabs.insert(ws_id.clone(), modal);
        self.sync_synthetic_agents();
        let mut actions = self.select_bot_tab();
        self.focus = Focus::Timeline;
        self.mode = InputMode::Normal;
        if !supported {
            return actions;
        }
        let params = json!({ "workspaceId": workspace.id.clone() });
        self.queue_request_hint(
            &host_id,
            BOT_GET_METHOD,
            &params,
            RequestOrigin::BotTab {
                workspace_id: workspace.id.clone(),
            },
        );
        actions.push(self.bot_request_action(&host_id, BOT_GET_METHOD, params));
        actions
    }

    pub fn select_bot_tab(&mut self) -> Vec<Action> {
        let Some(ws_id) = self.selected_workspace.clone() else {
            return Vec::new();
        };
        if !self.bot_tabs.contains_key(&ws_id) {
            return Vec::new();
        }
        self.sync_synthetic_agents();
        let actions = self.select_agent(bot_tab_id(&ws_id));
        self.focus = Focus::Timeline;
        self.mode = InputMode::Normal;
        actions
    }

    /// Close the current workspace's Bot tab view only; the Bot itself is
    /// untouched (no `bot.remove.request`).
    pub fn close_bot_tab(&mut self) -> Vec<Action> {
        let Some(ws_id) = self.selected_workspace.clone() else {
            return Vec::new();
        };
        self.close_bot_tab_for(&ws_id)
    }

    fn close_bot_tab_for(&mut self, workspace_id: &str) -> Vec<Action> {
        let Some(modal) = self.bot_tabs.remove(workspace_id) else {
            return Vec::new();
        };
        let session_id = modal
            .conversation
            .as_ref()
            .and_then(|conversation| conversation.session_agent_id.clone());
        let bot_id = bot_tab_id(workspace_id);
        let mut retired_ids = vec![bot_id.clone()];
        if let Some(session_id) = session_id.as_deref() {
            retired_ids.extend(
                self.agents
                    .iter()
                    .chain(self.synthetic_agents.values())
                    .filter(|agent| {
                        agent.id == session_id
                            || agent.parent_agent_id.as_deref() == Some(session_id)
                    })
                    .filter(|agent| {
                        self.open_subagent_tabs.contains(&agent.id)
                            || self.selected_agent.as_deref() == Some(agent.id.as_str())
                    })
                    .map(|agent| agent.id.clone()),
            );
            if self.open_subagent_tabs.contains(session_id)
                || self.selected_agent.as_deref() == Some(session_id)
            {
                retired_ids.push(session_id.to_owned());
            }
        }
        retired_ids.sort();
        retired_ids.dedup();
        for retired_id in &retired_ids {
            self.open_subagent_tabs.remove(retired_id);
        }
        let was_selected = self
            .selected_agent
            .as_deref()
            .is_some_and(|selected| retired_ids.iter().any(|id| id == selected));
        for retired_id in &retired_ids {
            self.discard_agent_draft(retired_id);
        }
        self.sync_synthetic_agents();
        if !was_selected {
            return Vec::new();
        }
        self.mode = InputMode::Normal;
        self.focus = Focus::Timeline;
        let tabs: Vec<String> = self
            .tab_agents_in_workspace(workspace_id)
            .into_iter()
            .map(|agent| agent.id)
            .filter(|id| !is_bot_tab_id(id) && !retired_ids.contains(id))
            .collect();
        let preferred = self
            .workspace_active_agent
            .get(workspace_id)
            .filter(|id| tabs.iter().any(|tab| tab == *id))
            .cloned()
            .or_else(|| tabs.first().cloned());
        match preferred {
            Some(agent_id) => self.select_agent(agent_id),
            None => self.clear_selected_agent(),
        }
    }

    pub fn host_display_label(&self, host_id: &str) -> String {
        self.hosts
            .iter()
            .find(|host| host.id == host_id)
            .map(|host| host.label.clone())
            .unwrap_or_else(|| {
                if host_id == LOCAL_HOST_ID {
                    "Local".to_owned()
                } else {
                    host_id.to_owned()
                }
            })
    }

    pub fn active_sidebar_panel(&self) -> SidebarPanelKind {
        if self.bot_directory.is_some() {
            SidebarPanelKind::BotDirectory
        } else if self.history_panel.is_some() {
            SidebarPanelKind::History
        } else if self.schedules_panel.is_some() {
            SidebarPanelKind::Schedules
        } else if self.task_board_panel.is_some() {
            SidebarPanelKind::TaskBoard
        } else {
            SidebarPanelKind::Workspaces
        }
    }

    pub fn is_bot_directory_open(&self) -> bool {
        self.bot_directory.is_some()
    }

    pub fn is_history_open(&self) -> bool {
        self.history_panel.is_some()
    }

    pub fn is_schedules_open(&self) -> bool {
        self.schedules_panel.is_some()
    }

    pub fn close_bot_directory(&mut self) {
        self.bot_directory = None;
    }

    pub fn close_history_panel(&mut self) {
        self.history_panel = None;
    }

    pub fn close_schedules_panel(&mut self) {
        self.schedules_panel = None;
    }

    pub fn toggle_bot_directory(&mut self) -> Vec<Action> {
        if self.bot_directory.is_some() {
            self.close_bot_directory();
            Vec::new()
        } else {
            self.open_bot_directory()
        }
    }

    pub fn open_bot_directory(&mut self) -> Vec<Action> {
        self.history_panel = None;
        self.schedules_panel = None;
        self.task_board_panel = None;
        let mut dir = BotDirectoryState::default();
        let mut host_order: Vec<String> = vec![LOCAL_HOST_ID.to_owned()];
        for host in &self.hosts {
            if !host_order.contains(&host.id) {
                host_order.push(host.id.clone());
            }
        }
        for workspace in &self.workspaces {
            if workspace.id == OTHER_WORKSPACE_ID {
                continue;
            }
            let host_id = effective_host_id(&workspace.host_id).to_owned();
            if !host_order.contains(&host_id) {
                host_order.push(host_id);
            }
        }
        for host_id in host_order {
            let workspace_ids: Vec<String> = self
                .workspaces
                .iter()
                .filter(|workspace| {
                    workspace.id != OTHER_WORKSPACE_ID
                        && effective_host_id(&workspace.host_id) == host_id
                })
                .map(|workspace| workspace.id.clone())
                .collect();
            if workspace_ids.is_empty() {
                continue;
            }
            if !self.supports_bot_for_host(&host_id) {
                dir.errors.push(format!(
                    "{}: 此主机不支持 Bot（需更新主机或连接支持 Bot 的 Host）",
                    self.host_display_label(&host_id)
                ));
                continue;
            }
            dir.queried_workspaces += workspace_ids.len();
            for workspace_id in workspace_ids {
                dir.pending.push_back((host_id.clone(), workspace_id));
            }
        }
        dir.loading = !dir.pending.is_empty();
        dir.loaded = dir.pending.is_empty();
        self.sidebar_visible = true;
        self.focus = Focus::Sidebar;
        self.bot_directory = Some(dir);
        self.bot_directory_next_actions()
    }

    pub fn refresh_bot_directory(&mut self) -> Vec<Action> {
        self.open_bot_directory()
    }

    fn bot_directory_next_actions(&mut self) -> Vec<Action> {
        let mut actions = Vec::new();
        let mut hints = Vec::new();
        if let Some(dir) = &mut self.bot_directory {
            let mut index = 0;
            while index < dir.pending.len() {
                let (host_id, workspace_id) = dir.pending[index].clone();
                if dir.inflight.contains_key(&host_id) {
                    index += 1;
                    continue;
                }
                dir.pending.remove(index);
                dir.inflight.insert(host_id.clone(), workspace_id.clone());
                let params = json!({ "workspaceId": workspace_id.clone() });
                hints.push((
                    host_id.clone(),
                    params.clone(),
                    RequestOrigin::BotDirectoryGet {
                        workspace_id: workspace_id.clone(),
                    },
                ));
                if host_id == LOCAL_HOST_ID {
                    actions.push(Action::Request {
                        method: BOT_GET_METHOD.to_owned(),
                        params,
                    });
                } else {
                    actions.push(Action::RequestTo {
                        host_id,
                        method: BOT_GET_METHOD.to_owned(),
                        params,
                    });
                }
            }
            dir.loading = !(dir.pending.is_empty() && dir.inflight.is_empty());
            dir.loaded = !dir.loading;
        }
        for (host_id, params, origin) in hints {
            self.queue_request_hint(&host_id, BOT_GET_METHOD, &params, origin);
        }
        actions
    }

    pub fn move_bot_directory_selection(&mut self, delta: isize) {
        if let Some(dir) = &mut self.bot_directory {
            let len = dir.rows.len() as isize;
            if len == 0 {
                dir.selected = 0;
                return;
            }
            let next = (dir.selected as isize + delta).clamp(0, len - 1);
            dir.selected = next as usize;
        }
    }

    pub fn bot_directory_home(&mut self) {
        if let Some(dir) = &mut self.bot_directory {
            dir.selected = 0;
        }
    }

    pub fn bot_directory_end(&mut self) {
        if let Some(dir) = &mut self.bot_directory {
            dir.selected = dir.rows.len().saturating_sub(1);
        }
    }

    pub fn select_bot_directory_entry(&mut self, index: usize) -> Vec<Action> {
        let Some(dir) = &mut self.bot_directory else {
            return Vec::new();
        };
        if index >= dir.rows.len() {
            return Vec::new();
        }
        dir.selected = index;
        self.open_selected_bot_directory_entry()
    }

    pub fn open_selected_bot_directory_entry(&mut self) -> Vec<Action> {
        let workspace_id = self
            .bot_directory
            .as_ref()
            .and_then(|dir| dir.rows.get(dir.selected))
            .map(|entry| entry.workspace_id.clone());
        let Some(workspace_id) = workspace_id else {
            return Vec::new();
        };
        let mut actions = self.select_workspace(workspace_id);
        actions.extend(self.open_bot_tab());
        actions
    }

    fn handle_bot_directory_get_result(
        &mut self,
        host_id: &str,
        result: &Value,
        context: Option<&RequestContext>,
    ) -> Vec<Action> {
        let context_workspace = context.and_then(|ctx| ctx.workspace_id.clone());
        let workspace_id = self.bot_directory.as_mut().and_then(|dir| {
            if let Some(workspace_id) = context_workspace {
                if dir.inflight.get(host_id) == Some(&workspace_id) {
                    dir.inflight.remove(host_id)
                } else {
                    None
                }
            } else {
                dir.inflight.remove(host_id)
            }
        });
        let bot = result
            .get("bot")
            .filter(|bot| bot.is_object())
            .and_then(BotView::from_value);
        let Some(workspace_id) = workspace_id else {
            return self.bot_directory_next_actions();
        };
        let workspace = self
            .workspaces
            .iter()
            .find(|workspace| workspace.id == workspace_id)
            .cloned();
        let host_label = self.host_display_label(host_id);
        let entry = bot.map(|bot| BotDirectoryEntry {
            host_label,
            workspace_title: workspace
                .as_ref()
                .map(|workspace| workspace.display_name().to_owned())
                .unwrap_or_else(|| workspace_id.clone()),
            workspace_id,
            bot,
        });
        if let Some(dir) = &mut self.bot_directory {
            if let Some(entry) = entry {
                dir.rows.push(entry);
                dir.rows.sort_by(|left, right| {
                    let left_paused = !left.bot.state.is_active();
                    let right_paused = !right.bot.state.is_active();
                    left_paused
                        .cmp(&right_paused)
                        .then_with(|| left.host_label.cmp(&right.host_label))
                        .then_with(|| left.workspace_title.cmp(&right.workspace_title))
                        .then_with(|| left.workspace_id.cmp(&right.workspace_id))
                });
                if dir.selected >= dir.rows.len() {
                    dir.selected = dir.rows.len().saturating_sub(1);
                }
            }
            dir.loading = !(dir.pending.is_empty() && dir.inflight.is_empty());
            dir.loaded = !dir.loading;
        }
        self.bot_directory_next_actions()
    }

    pub fn refresh_bot_modal(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if !modal.supported {
            return Vec::new();
        }
        modal.error = None;
        modal.loading = modal.bot.is_none();
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        let params = json!({ "workspaceId": workspace_id.clone() });
        self.queue_request_hint(
            &host_id,
            BOT_GET_METHOD,
            &params,
            RequestOrigin::BotTab { workspace_id },
        );
        vec![self.bot_request_action(&host_id, BOT_GET_METHOD, params)]
    }

    pub fn open_bot_settings(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if modal.view != BotPane::Settings {
            modal.scroll = 0;
            modal.follow = false;
        }
        modal.view = BotPane::Settings;
        modal.error = None;
        modal.previous_view = BotPane::Settings;
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        let bot_exists = modal.bot.is_some();
        if !bot_exists {
            return self.open_bot_editor(false);
        }
        let mut actions = Vec::new();
        if self.bot_host_supports(&host_id, BOT_CHANNEL_LIST_METHOD) {
            actions.push(self.bot_request_action(
                &host_id,
                BOT_CHANNEL_LIST_METHOD,
                json!({ "workspaceId": workspace_id }),
            ));
        }
        if self.bot_host_supports(&host_id, BOT_MEMORY_GET_METHOD) {
            actions.push(self.bot_request_action(
                &host_id,
                BOT_MEMORY_GET_METHOD,
                json!({ "workspaceId": workspace_id }),
            ));
        }
        if self.bot_supports_tickets(&host_id) {
            let include_closed = self
                .bot_tabs
                .get(&workspace_id)
                .is_some_and(|modal| modal.tickets.include_closed);
            let tick = self.animation_tick;
            if let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
                modal.tickets.loading = true;
                modal.tickets.last_list_poll_tick = tick;
            }
            actions.push(self.bot_ticket_list_action(&host_id, &workspace_id, include_closed));
        }
        actions
    }

    pub fn open_bot_chat(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.view = BotPane::Chat;
            modal.error = None;
        }
    }

    fn open_bot_editor(&mut self, editing: bool) -> Vec<Action> {
        let Some(workspace_id) = self.selected_bot_workspace().map(str::to_owned) else {
            return Vec::new();
        };
        self.open_bot_editor_for(&workspace_id, editing)
    }

    fn open_bot_editor_for(&mut self, workspace_id: &str, editing: bool) -> Vec<Action> {
        let host_id = self
            .bot_tabs
            .get(workspace_id)
            .map(|modal| effective_host_id(&modal.host_id).to_owned())
            .unwrap_or_else(|| LOCAL_HOST_ID.to_owned());
        let bot_execution = self
            .bot_tabs
            .get(workspace_id)
            .and_then(|modal| modal.bot.as_ref().map(|bot| bot.execution.clone()));
        let selection = if editing {
            bot_execution.map(|execution| (execution.provider, execution.model))
        } else if self.is_bot_tab_active() {
            self.last_agent_selection.clone()
        } else {
            self.current_agent()
                .map(|agent| (agent.provider.clone(), agent.model.clone()))
                .filter(|(provider, _)| !provider.trim().is_empty())
                .or_else(|| self.last_agent_selection.clone())
        };
        let desired_provider = selection
            .as_ref()
            .map(|(provider, _)| provider.clone())
            .unwrap_or_default();
        let requested_model = selection.and_then(|(_, model)| model).unwrap_or_default();
        let cache_key = self.bot_catalog_cache_key(&host_id);
        let cached_providers = self
            .bot_catalog_cache
            .providers
            .get(&cache_key)
            .cloned()
            .unwrap_or_default();
        let cached_models = self
            .bot_catalog_cache
            .models
            .get(&cache_key)
            .cloned()
            .unwrap_or_default();
        let mut editor = BotEditor {
            editing,
            providers_loading: true,
            desired_provider: desired_provider.clone(),
            desired_model: requested_model.clone(),
            ..Default::default()
        };
        let mut actions = Vec::new();
        if !cached_providers.is_empty() {
            let (selected_models, extra_models) =
                reconcile_bot_self_editor_providers(&mut editor, &cached_providers, &cached_models);
            if let Some(provider) = selected_models {
                actions.push(self.bot_fetch_models_action(&host_id, provider));
            }
            for provider in extra_models {
                actions.push(self.bot_fetch_models_action(&host_id, provider));
            }
        } else {
            let cached = cached_models.get(&desired_provider).cloned().unwrap_or_default();
            let model_idx = cached
                .iter()
                .position(|model| model.id == requested_model)
                .unwrap_or(0);
            let models_loading = !desired_provider.is_empty() && cached.is_empty();
            editor.desired_model = cached
                .get(model_idx)
                .map(|model| model.id.clone())
                .unwrap_or(requested_model);
            editor.models = cached;
            editor.model_idx = model_idx;
            editor.models_loading = models_loading;
            actions.push(self.bot_fetch_providers_action(&host_id));
            if models_loading {
                actions.push(self.bot_fetch_models_action(&host_id, desired_provider));
            }
        }
        if let Some(modal) = self.bot_tabs.get_mut(workspace_id) {
            modal.view = BotPane::Setup;
            modal.previous_view = BotPane::Setup;
            modal.error = None;
            modal.editor = Some(editor);
        }
        actions
    }

    pub fn open_bot_model_editor(&mut self) -> Vec<Action> {
        self.open_bot_editor(true)
    }

    pub fn open_bot_memory_edit(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        modal.view = BotPane::MemoryEdit;
        modal.error = None;
        modal.scroll = 0;
        modal.follow = true;
        if let Some((text, _)) = &modal.memory {
            modal.memory_draft.set_text(text.clone());
            Vec::new()
        } else {
            let host_id = modal.host_id.clone();
            let workspace_id = modal.workspace_id.clone();
            if self.bot_host_supports(&host_id, BOT_MEMORY_GET_METHOD) {
                vec![self.bot_request_action(
                    &host_id,
                    BOT_MEMORY_GET_METHOD,
                    json!({ "workspaceId": workspace_id }),
                )]
            } else {
                Vec::new()
            }
        }
    }

    pub fn save_bot_memory(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some((_, revision)) = modal.memory.clone() else {
            modal.error = Some("记忆尚未加载".to_owned());
            return Vec::new();
        };
        let text = modal.memory_draft.text().to_owned();
        if text.len() > 32 * 1024 {
            modal.error = Some("记忆不能超过 32 KiB".to_owned());
            return Vec::new();
        }
        modal.pending = true;
        modal.error = None;
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        vec![self.bot_request_action(
            &host_id,
            BOT_MEMORY_UPDATE_METHOD,
            json!({
                "workspaceId": workspace_id,
                "text": text,
                "expected": revision,
            }),
        )]
    }

    pub fn open_bot_confirm_reset(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.previous_view = modal.view;
            modal.view = BotPane::ConfirmReset;
            modal.error = None;
        }
    }

    pub fn open_bot_confirm_remove(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.previous_view = modal.view;
            modal.view = BotPane::ConfirmRemove;
            modal.error = None;
        }
    }

    pub fn bot_confirm_back(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            let previous = modal.previous_view;
            modal.view = match previous {
                BotPane::ConfirmRemove | BotPane::ConfirmReset => BotPane::Settings,
                other => other,
            };
            modal.error = None;
        }
    }

    pub fn confirm_bot_reset(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        if modal.active_turn().is_some() {
            if let Some(modal) = self.active_bot_mut() {
                modal.error = Some("Bot 正在运行，无法重置对话".to_owned());
            }
            return Vec::new();
        }
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        let conversation_id = modal.conversation.as_ref().map(|c| c.id.clone());
        let params = if self.bot_host_supports(&host_id, BOT_CONTEXT_RESET_METHOD) {
            (
                BOT_CONTEXT_RESET_METHOD,
                json!({ "workspaceId": workspace_id }),
            )
        } else if let Some(conversation_id) = conversation_id {
            (
                BOT_CONVERSATION_RESET_METHOD,
                json!({ "workspaceId": workspace_id, "conversationId": conversation_id }),
            )
        } else {
            if let Some(modal) = self.active_bot_mut() {
                modal.error = Some("没有可重置的 Bot 对话".to_owned());
            }
            return Vec::new();
        };
        if let Some(modal) = self.active_bot_mut() {
            modal.pending = true;
            modal.error = None;
        }
        vec![self.bot_request_action(&host_id, params.0, params.1)]
    }

    pub fn confirm_bot_remove(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        modal.pending = true;
        modal.error = None;
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        vec![self.bot_request_action(
            &host_id,
            BOT_REMOVE_METHOD,
            json!({ "workspaceId": workspace_id }),
        )]
    }

    pub fn toggle_bot_pause(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some(bot) = &modal.bot else {
            return Vec::new();
        };
        let method = if bot.state.is_active() {
            BOT_PAUSE_METHOD
        } else if bot.state.is_paused() {
            BOT_RESUME_METHOD
        } else {
            return Vec::new();
        };
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        modal.pending = true;
        modal.error = None;
        vec![self.bot_request_action(&host_id, method, json!({ "workspaceId": workspace_id }))]
    }

    pub fn cancel_bot_turn(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        let Some(turn_id) = modal.active_turn().map(|turn| turn.id.clone()) else {
            modal.error = Some("当前没有运行中的 Bot 回合".to_owned());
            return Vec::new();
        };
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        modal.error = None;
        vec![self.bot_request_action(
            &host_id,
            BOT_TURN_CANCEL_METHOD,
            json!({ "workspaceId": workspace_id, "turnId": turn_id }),
        )]
    }

    fn send_bot_text(&mut self, text: String) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some(bot) = &modal.bot else {
            modal.error = Some("请先设置 Bot".to_owned());
            return Vec::new();
        };
        if !bot.state.is_active() {
            modal.error = Some("Bot 已暂停，按 Space 恢复".to_owned());
            return Vec::new();
        }
        if text.trim().is_empty() {
            return Vec::new();
        }
        if text.len() > 16 * 1024 {
            modal.error = Some("消息不能超过 16 KiB".to_owned());
            return Vec::new();
        }
        let Some(conversation_id) = modal.conversation.as_ref().map(|c| c.id.clone()) else {
            modal.error = Some("Bot 对话尚未就绪，请稍候".to_owned());
            return Vec::new();
        };
        if modal.message_id.is_none() || modal.pending_send_text.as_deref() != Some(text.as_str()) {
            modal.message_id = Some(uuid::Uuid::new_v4().to_string());
            modal.pending_send_text = Some(text.clone());
        }
        let message_id = modal.message_id.clone().unwrap_or_default();
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        modal.pending = true;
        modal.error = None;
        self.status_message = "Sending message…".to_owned();
        vec![self.bot_request_action(
            &host_id,
            BOT_MESSAGE_SEND_METHOD,
            json!({
                "workspaceId": workspace_id,
                "conversationId": conversation_id,
                "messageId": message_id,
                "text": text,
            }),
        )]
    }

    pub fn send_bot_message(&mut self) -> Vec<Action> {
        if !self.draft_attachments.is_empty() {
            self.status_message = "Bot 消息暂不支持附件".to_owned();
            return Vec::new();
        }
        let text = self.composer.text().to_owned();
        if text.trim().is_empty() {
            self.status_message = "Empty message not sent".to_owned();
            return Vec::new();
        }
        let actions = self.send_bot_text(text);
        if !actions.is_empty() {
            self.composer.take();
            self.reset_composer_autocomplete_ui();
        }
        actions
    }

    fn restore_tab_text(&mut self, tab_id: &str, text: String) {
        if self.selected_agent.as_deref() == Some(tab_id) {
            self.composer.set_text(text);
            return;
        }
        let draft = self
            .agent_drafts
            .entry(tab_id.to_owned())
            .or_insert(AgentDraft {
                composer: Composer::default(),
                attachments: Vec::new(),
            });
        draft.composer.set_text(text);
    }

    pub fn bot_editor_cycle_field(&mut self, backwards: bool) {
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.field = match (editor.field, backwards) {
                (BotEditorField::Provider, false) => BotEditorField::Model,
                (BotEditorField::Provider, true) => BotEditorField::Search,
                (BotEditorField::Model, false) => BotEditorField::Search,
                (BotEditorField::Model, true) => BotEditorField::Provider,
                (BotEditorField::Search, false) => BotEditorField::Provider,
                (BotEditorField::Search, true) => BotEditorField::Model,
            };
        }
    }

    pub fn bot_editor_focus_search(&mut self) {
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.field = BotEditorField::Search;
        }
    }

    pub fn bot_editor_search_push(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.search_filter.push(ch);
            editor.search_idx = 0;
        }
    }

    pub fn bot_editor_search_paste(&mut self, text: &str) {
        let cleaned: String = text.chars().filter(|ch| !ch.is_control()).collect();
        if cleaned.is_empty() {
            return;
        }
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.search_filter.push_str(&cleaned);
            editor.search_idx = 0;
        }
    }

    pub fn bot_editor_search_backspace(&mut self) {
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.search_filter.pop();
            editor.search_idx = 0;
        }
    }

    pub fn bot_editor_search_clear(&mut self) {
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.search_filter.clear();
            editor.search_idx = 0;
        }
    }

    pub fn bot_editor_move_search(&mut self, delta: isize) {
        let Some(host_id) = self
            .active_bot()
            .map(|modal| effective_host_id(&modal.host_id).to_owned())
        else {
            return;
        };
        let models = self.bot_catalog_models_for_host(&host_id);
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = modal.editor.as_mut()
        {
            let count = editor.global_matches(&models).len();
            editor.move_search(delta, count);
        }
    }

    pub fn bot_editor_move_search_page(&mut self, delta: isize) {
        let Some(host_id) = self
            .active_bot()
            .map(|modal| effective_host_id(&modal.host_id).to_owned())
        else {
            return;
        };
        let models = self.bot_catalog_models_for_host(&host_id);
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = modal.editor.as_mut()
        {
            let count = editor.global_matches(&models).len();
            editor.move_search_page(delta, count);
        }
    }

    pub fn bot_editor_choose_search_match(&mut self) -> Vec<Action> {
        if self.active_bot().is_some_and(|modal| modal.pending) {
            return Vec::new();
        }
        let Some(host_id) = self
            .active_bot()
            .map(|modal| effective_host_id(&modal.host_id).to_owned())
        else {
            return Vec::new();
        };
        let cached_models = self.bot_catalog_models_for_host(&host_id);
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        let Some(editor) = modal.editor.as_mut() else {
            return Vec::new();
        };
        let matches = editor.global_matches(&cached_models);
        if matches.is_empty() {
            return Vec::new();
        }
        let idx = editor.search_idx.min(matches.len() - 1);
        let (provider, model) = matches[idx].clone();
        let Some(provider_idx) = editor
            .providers
            .iter()
            .position(|p| p.provider == provider && p.available)
        else {
            return Vec::new();
        };
        let models = cached_models.get(&provider).cloned().unwrap_or_default();
        let model_idx = models.iter().position(|m| m.id == model.id).unwrap_or(0);
        editor.provider_idx = provider_idx;
        editor.desired_provider = provider;
        editor.models = models;
        editor.model_idx = model_idx;
        editor.desired_model = editor
            .models
            .get(model_idx)
            .map(|m| m.id.clone())
            .unwrap_or_else(|| model.id.clone());
        editor.models_loading = false;
        editor.error = None;
        editor.field = BotEditorField::Model;
        editor.search_idx = 0;
        editor.search_filter.clear();
        Vec::new()
    }

    pub fn bot_editor_move_provider(&mut self, delta: isize) -> Vec<Action> {
        self.bot_editor_move_provider_by(delta, true)
    }

    pub fn bot_editor_move_provider_page(&mut self, delta: isize) -> Vec<Action> {
        self.bot_editor_move_provider_by(delta, false)
    }

    fn bot_editor_move_provider_by(&mut self, delta: isize, wrap: bool) -> Vec<Action> {
        let Some(modal) = self.active_bot() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some(editor) = &modal.editor else {
            return Vec::new();
        };
        if editor.providers.is_empty() {
            return Vec::new();
        }
        let len = editor.providers.len();
        let next = if wrap {
            (editor.provider_idx as isize + delta).rem_euclid(len as isize) as usize
        } else {
            page_selection(editor.provider_idx, delta, len)
        };
        if next == editor.provider_idx {
            return Vec::new();
        }
        self.bot_editor_switch_provider_to(next)
    }

    pub fn bot_editor_select_provider(&mut self, index: usize) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some(editor) = &mut modal.editor else {
            return Vec::new();
        };
        if index >= editor.providers.len() {
            return Vec::new();
        }
        editor.field = BotEditorField::Provider;
        editor.error = None;
        if index == editor.provider_idx {
            return Vec::new();
        }
        self.bot_editor_switch_provider_to(index)
    }

    fn bot_editor_switch_provider_to(&mut self, next_idx: usize) -> Vec<Action> {
        let Some(host_id) = self
            .active_bot()
            .map(|modal| effective_host_id(&modal.host_id).to_owned())
        else {
            return Vec::new();
        };
        let cache_key = self.bot_catalog_cache_key(&host_id);
        let cached_models = self
            .bot_catalog_cache
            .models
            .get(&cache_key)
            .cloned()
            .unwrap_or_default();
        let need_models = {
            let Some(modal) = self.active_bot_mut() else {
                return Vec::new();
            };
            let Some(editor) = modal.editor.as_mut() else {
                return Vec::new();
            };
            if next_idx >= editor.providers.len() {
                return Vec::new();
            }
            editor.error = None;
            apply_bot_self_editor_provider_selection(editor, next_idx, &cached_models)
        };
        need_models
            .map(|provider| vec![self.bot_fetch_models_action(&host_id, provider)])
            .unwrap_or_default()
    }

    pub fn bot_editor_move_model(&mut self, delta: isize) {
        self.bot_editor_move_model_by(delta, true);
    }

    pub fn bot_editor_move_model_page(&mut self, delta: isize) {
        self.bot_editor_move_model_by(delta, false);
    }

    fn bot_editor_move_model_by(&mut self, delta: isize, wrap: bool) {
        let Some(modal) = self.active_bot_mut() else {
            return;
        };
        if modal.pending {
            return;
        }
        let Some(editor) = modal.editor.as_mut() else {
            return;
        };
        if editor.models.is_empty() {
            return;
        }
        let len = editor.models.len();
        editor.model_idx = if wrap {
            (editor.model_idx as isize + delta).rem_euclid(len as isize) as usize
        } else {
            page_selection(editor.model_idx, delta, len)
        };
        editor.desired_model = editor
            .selected_model()
            .map(|model| model.id.clone())
            .unwrap_or_default();
        editor.error = None;
    }

    pub fn bot_editor_select_model(&mut self, index: usize) {
        if let Some(modal) = self.active_bot_mut()
            && !modal.pending
            && let Some(editor) = &mut modal.editor
        {
            if index >= editor.models.len() {
                return;
            }
            editor.field = BotEditorField::Model;
            editor.error = None;
            if index != editor.model_idx {
                editor.model_idx = index;
                editor.desired_model = editor
                    .models
                    .get(index)
                    .map(|model| model.id.clone())
                    .unwrap_or_default();
            }
        }
    }

    pub fn bot_editor_submit(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some(editor) = &modal.editor else {
            return Vec::new();
        };
        if editor.models_loading {
            if let Some(modal) = self.active_bot_mut()
                && let Some(editor) = &mut modal.editor
            {
                editor.error = Some("模型列表仍在加载…".to_owned());
            }
            return Vec::new();
        }
        let Some(provider) = editor.selected_provider().filter(|p| p.available) else {
            if let Some(modal) = self.active_bot_mut()
                && let Some(editor) = &mut modal.editor
            {
                editor.error = Some("请选择可用的 Provider".to_owned());
            }
            return Vec::new();
        };
        let provider_name = provider.provider.clone();
        let model = editor.selected_model().map(|model| model.id.clone());
        let editing = editor.editing;
        let existing_mode = if editing {
            modal
                .bot
                .as_ref()
                .filter(|bot| bot.execution.provider == provider_name)
                .map(|bot| {
                    (
                        bot.execution.mode_id.clone(),
                        bot.execution.thinking.clone(),
                    )
                })
        } else {
            None
        };
        let (mode_id, thinking) = existing_mode.unwrap_or((None, None));
        let execution = BotExecution {
            provider: provider_name,
            model,
            mode_id,
            thinking,
        };
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        if let Some(modal) = self.active_bot_mut() {
            modal.pending = true;
            modal.error = None;
            if let Some(editor) = &mut modal.editor {
                editor.error = None;
            }
        }
        let (method, params) = if editing {
            (
                BOT_UPDATE_METHOD,
                json!({ "workspaceId": workspace_id, "execution": execution.to_value() }),
            )
        } else {
            (
                BOT_SETUP_METHOD,
                json!({ "workspaceId": workspace_id, "execution": execution.to_value() }),
            )
        };
        self.status_message = if editing {
            "保存 Bot 设置…".to_owned()
        } else {
            "创建 Bot…".to_owned()
        };
        vec![self.bot_request_action(&host_id, method, params)]
    }

    pub fn bot_scroll(&mut self, delta: isize) {
        if let Some(modal) = self.active_bot_mut() {
            match modal.view {
                BotPane::Tickets => {
                    let step = if delta > 0 {
                        1
                    } else if delta < 0 {
                        -1
                    } else {
                        0
                    };
                    let len = modal.tickets.summaries.len();
                    if len == 0 {
                        modal.tickets.selected = 0;
                    } else {
                        let next =
                            (modal.tickets.selected as isize + step).clamp(0, (len - 1) as isize);
                        modal.tickets.selected = next as usize;
                    }
                }
                BotPane::TicketDetail => {
                    if delta < 0 {
                        modal.tickets.detail_scroll = modal
                            .tickets
                            .detail_scroll
                            .saturating_sub((-delta) as usize);
                    } else if delta > 0 {
                        modal.tickets.detail_scroll =
                            modal.tickets.detail_scroll.saturating_add(delta as usize);
                    }
                }
                _ => {
                    if delta < 0 {
                        modal.follow = false;
                        modal.scroll = modal.scroll.saturating_sub((-delta) as usize);
                    } else if delta > 0 {
                        modal.scroll = modal.scroll.saturating_add(delta as usize);
                    }
                }
            }
        }
    }

    pub fn bot_scroll_home(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.follow = false;
            modal.scroll = 0;
        }
    }

    pub fn bot_scroll_end(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.follow = true;
        }
    }

    pub fn poll_bot(&mut self) -> Vec<Action> {
        let mut actions = Vec::new();
        let tick = self.animation_tick;
        for modal in self.bot_tabs.values_mut() {
            if !modal.supported || modal.loading || modal.pending {
                continue;
            }
            if !modal.bot.as_ref().is_some_and(|bot| bot.state.is_active()) {
                continue;
            }
            let Some(conversation_id) = modal.conversation.as_ref().map(|c| c.id.clone()) else {
                continue;
            };
            let pending_ids: Vec<String> = modal
                .turns
                .iter()
                .filter(|turn| turn.is_pending())
                .map(|turn| turn.id.clone())
                .collect();
            let interval = if pending_ids.is_empty() { 25 } else { 8 };
            if tick.saturating_sub(modal.last_poll_tick) < interval {
                continue;
            }
            let after_sequence = modal.history_poll_after();
            let host_id = modal.host_id.clone();
            let workspace_id = modal.workspace_id.clone();
            modal.last_poll_tick = tick;
            let request = |method: &str, params: Value| {
                if host_id == LOCAL_HOST_ID {
                    Action::Request {
                        method: method.to_owned(),
                        params,
                    }
                } else {
                    Action::RequestTo {
                        host_id: host_id.clone(),
                        method: method.to_owned(),
                        params,
                    }
                }
            };
            for turn_id in pending_ids {
                actions.push(request(
                    BOT_TURN_GET_METHOD,
                    json!({ "workspaceId": workspace_id, "turnId": turn_id }),
                ));
            }
            actions.push(request(
                BOT_HISTORY_GET_METHOD,
                json!({
                    "workspaceId": workspace_id,
                    "conversationId": conversation_id,
                    "afterSequence": after_sequence,
                    "limit": BOT_HISTORY_PAGE,
                }),
            ));
        }
        actions.extend(self.bot_tickets_poll_tick(tick));
        actions
    }

    fn ordered_bot_tab_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.bot_tabs.keys().cloned().collect();
        keys.sort();
        if let Some(active) = self
            .selected_bot_workspace()
            .filter(|key| self.bot_tabs.contains_key(*key))
            && let Some(pos) = keys.iter().position(|key| key == active)
        {
            let active = keys.remove(pos);
            keys.insert(0, active);
        }
        keys
    }

    fn bot_tab_key_for_response(
        &self,
        host_id: &str,
        method: &str,
        result: Option<&Value>,
    ) -> Option<String> {
        let result_workspace = result
            .and_then(|result| {
                result
                    .get("workspaceId")
                    .and_then(Value::as_str)
                    .or_else(|| result.get("workspace_id").and_then(Value::as_str))
                    .or_else(|| {
                        result
                            .get("bot")
                            .and_then(|bot| bot.get("workspaceId"))
                            .and_then(Value::as_str)
                    })
                    .or_else(|| {
                        result
                            .get("turn")
                            .and_then(|turn| turn.get("workspaceId"))
                            .and_then(Value::as_str)
                    })
                    .or_else(|| {
                        result
                            .get("conversation")
                            .and_then(|conversation| conversation.get("workspaceId"))
                            .and_then(Value::as_str)
                    })
            })
            .map(str::to_owned);
        if let Some(workspace_id) = result_workspace
            && self
                .bot_tabs
                .get(&workspace_id)
                .is_some_and(|modal| modal.host_id == host_id)
        {
            return Some(workspace_id);
        }
        let host_keys: Vec<String> = self
            .ordered_bot_tab_keys()
            .into_iter()
            .filter(|key| {
                self.bot_tabs
                    .get(key)
                    .is_some_and(|modal| modal.host_id == host_id)
            })
            .collect();
        if host_keys.is_empty() {
            return None;
        }
        let result_turn_id = result
            .and_then(|result| {
                result
                    .get("turn")
                    .and_then(|turn| turn.get("id"))
                    .and_then(Value::as_str)
            })
            .map(str::to_owned);
        if let Some(turn_id) = result_turn_id
            && let Some(key) = host_keys.iter().find(|key| {
                self.bot_tabs
                    .get(*key)
                    .is_some_and(|modal| modal.turns.iter().any(|turn| turn.id == turn_id))
            })
        {
            return Some(key.clone());
        }
        let result_conversation_id = result
            .and_then(|result| {
                result
                    .get("conversationId")
                    .and_then(Value::as_str)
                    .or_else(|| {
                        result
                            .get("turn")
                            .and_then(|turn| turn.get("conversationId"))
                            .and_then(Value::as_str)
                    })
                    .or_else(|| {
                        result
                            .get("conversation")
                            .and_then(|conversation| conversation.get("id"))
                            .and_then(Value::as_str)
                    })
                    .or_else(|| {
                        result
                            .get("turns")
                            .and_then(Value::as_array)
                            .and_then(|turns| turns.first())
                            .and_then(|turn| turn.get("conversationId"))
                            .and_then(Value::as_str)
                    })
            })
            .map(str::to_owned);
        if let Some(conversation_id) = result_conversation_id
            && let Some(key) = host_keys.iter().find(|key| {
                self.bot_tabs.get(*key).is_some_and(|modal| {
                    modal
                        .conversation
                        .as_ref()
                        .is_some_and(|conversation| conversation.id == conversation_id)
                })
            })
        {
            return Some(key.clone());
        }
        let result_ticket_id = result
            .and_then(|result| {
                result
                    .get("ticket")
                    .and_then(|ticket| ticket.get("id"))
                    .and_then(Value::as_str)
            })
            .map(str::to_owned);
        if let Some(ticket_id) = result_ticket_id
            && let Some(key) = host_keys.iter().find(|key| {
                self.bot_tabs.get(*key).is_some_and(|modal| {
                    modal.tickets.detail_ticket_id.as_deref() == Some(ticket_id.as_str())
                        || modal
                            .tickets
                            .summaries
                            .iter()
                            .any(|item| item.id == ticket_id)
                })
            })
        {
            return Some(key.clone());
        }
        let wants_response = |modal: &BotModal| match method {
            BOT_GET_METHOD => modal.loading || !modal.loaded,
            BOT_SETUP_METHOD
            | BOT_UPDATE_METHOD
            | BOT_PERMISSIONS_UPDATE_METHOD
            | BOT_PAUSE_METHOD
            | BOT_RESUME_METHOD
            | BOT_REMOVE_METHOD
            | BOT_MEMORY_UPDATE_METHOD
            | BOT_MESSAGE_SEND_METHOD => modal.pending || modal.history_loading,
            BOT_CONVERSATION_OPEN_METHOD
            | BOT_CONVERSATION_RESET_METHOD
            | BOT_CONTEXT_RESET_METHOD
            | BOT_CONVERSATION_LIST_METHOD
            | BOT_HISTORY_GET_METHOD => modal.history_loading || modal.pending,
            BOT_TURN_GET_METHOD | BOT_TURN_CANCEL_METHOD => {
                modal.turns.iter().any(|turn| turn.is_pending())
            }
            BOT_MEMORY_GET_METHOD | BOT_CHANNEL_LIST_METHOD => {
                matches!(modal.view, BotPane::Settings | BotPane::MemoryEdit)
            }
            BOT_TICKET_LIST_METHOD => {
                modal.tickets.loading
                    || matches!(modal.view, BotPane::Tickets | BotPane::TicketDetail)
            }
            BOT_TICKET_GET_METHOD => {
                modal.tickets.detail_loading || modal.view == BotPane::TicketDetail
            }
            BOT_TICKET_UPDATE_METHOD | BOT_TICKET_ANSWER_METHOD => {
                modal.tickets.action_pending || modal.view == BotPane::TicketDetail
            }
            _ => false,
        };
        if let Some(key) = host_keys
            .iter()
            .find(|key| self.bot_tabs.get(*key).is_some_and(wants_response))
        {
            return Some(key.clone());
        }
        if let Some(active) = self.selected_bot_workspace()
            && host_keys.iter().any(|key| key == active)
        {
            return Some(active.to_owned());
        }
        if let Some(selected) = self.selected_workspace.as_deref()
            && host_keys.iter().any(|key| key == selected)
        {
            return Some(selected.to_owned());
        }
        host_keys.into_iter().next()
    }

    fn bot_after_loaded(&mut self, workspace_id: &str) -> Vec<Action> {
        let (host_id, workspace_id, active, has_bot) = match self.bot_tabs.get(workspace_id) {
            Some(modal) => (
                modal.host_id.clone(),
                modal.workspace_id.clone(),
                modal.bot.as_ref().is_some_and(|bot| bot.state.is_active()),
                modal.bot.is_some(),
            ),
            None => return Vec::new(),
        };
        if !has_bot {
            return Vec::new();
        }
        let mut actions = Vec::new();
        let mut history_loading = false;
        if active {
            history_loading = true;
            actions.push(self.bot_request_action(
                &host_id,
                BOT_CONVERSATION_OPEN_METHOD,
                json!({ "workspaceId": workspace_id }),
            ));
        } else if self.bot_host_supports(&host_id, BOT_CONVERSATION_LIST_METHOD) {
            history_loading = true;
            actions.push(self.bot_request_action(
                &host_id,
                BOT_CONVERSATION_LIST_METHOD,
                json!({ "workspaceId": workspace_id }),
            ));
        }
        if self.bot_host_supports(&host_id, BOT_CHANNEL_LIST_METHOD) {
            actions.push(self.bot_request_action(
                &host_id,
                BOT_CHANNEL_LIST_METHOD,
                json!({ "workspaceId": workspace_id }),
            ));
        }
        if self.bot_host_supports(&host_id, BOT_MEMORY_GET_METHOD) {
            actions.push(self.bot_request_action(
                &host_id,
                BOT_MEMORY_GET_METHOD,
                json!({ "workspaceId": workspace_id }),
            ));
        }
        if self.bot_supports_tickets(&host_id) {
            let include_closed = self
                .bot_tabs
                .get(&workspace_id)
                .is_some_and(|modal| modal.tickets.include_closed);
            let tick = self.animation_tick;
            if let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
                modal.tickets.loading = true;
                modal.tickets.last_list_poll_tick = tick;
            }
            actions.push(self.bot_ticket_list_action(&host_id, &workspace_id, include_closed));
        }
        if history_loading && let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
            modal.history_loading = true;
        }
        actions
    }

    fn bot_editor_tab_key_for_host(&self, host_id: &str) -> Option<String> {
        let host = effective_host_id(host_id);
        self.ordered_bot_tab_keys().into_iter().find(|key| {
            self.bot_tabs.get(key).is_some_and(|modal| {
                modal.editor.is_some() && effective_host_id(&modal.host_id) == host
            })
        })
    }

    fn apply_bot_provider_list(
        &mut self,
        host_id: &str,
        providers: &[ProviderInfo],
    ) -> Vec<Action> {
        let host = effective_host_id(host_id).to_owned();
        let cache_key = self.bot_catalog_cache_key(&host);
        if !providers.is_empty() {
            self.bot_catalog_cache
                .providers
                .insert(cache_key.clone(), providers.to_vec());
        }
        let cached_models = self
            .bot_catalog_cache
            .models
            .get(&cache_key)
            .cloned()
            .unwrap_or_default();
        let Some(key) = self.bot_editor_tab_key_for_host(&host) else {
            return Vec::new();
        };
        let (selected_models, extra_models) = {
            let Some(modal) = self.bot_tabs.get_mut(&key) else {
                return Vec::new();
            };
            let Some(editor) = &mut modal.editor else {
                return Vec::new();
            };
            reconcile_bot_self_editor_providers(editor, providers, &cached_models)
        };
        let mut actions = Vec::new();
        if let Some(provider) = selected_models {
            actions.push(self.bot_fetch_models_action(&host, provider));
        }
        for provider in extra_models {
            actions.push(self.bot_fetch_models_action(&host, provider));
        }
        actions
    }

    fn apply_bot_models_result(&mut self, host_id: &str, parsed: &ModelsResult) {
        let host = effective_host_id(host_id).to_owned();
        let cache_key = self.bot_catalog_cache_key(&host);
        if parsed.error.is_none() && !parsed.provider.is_empty() {
            self.bot_catalog_cache
                .models
                .entry(cache_key)
                .or_default()
                .insert(parsed.provider.clone(), parsed.models.clone());
        }
        let keys = self.ordered_bot_tab_keys();
        let Some(key) = keys.into_iter().find(|key| {
            let Some(modal) = self.bot_tabs.get(key) else {
                return false;
            };
            if effective_host_id(&modal.host_id) != host {
                return false;
            }
            modal.editor.as_ref().is_some_and(|editor| {
                let current = editor
                    .selected_provider()
                    .map(|provider| provider.provider.clone())
                    .or_else(|| {
                        (!editor.desired_provider.is_empty())
                            .then(|| editor.desired_provider.clone())
                    });
                current.as_deref() == Some(parsed.provider.as_str())
            })
        }) else {
            return;
        };
        let Some(modal) = self.bot_tabs.get_mut(&key) else {
            return;
        };
        let Some(editor) = &mut modal.editor else {
            return;
        };
        editor.models_loading = false;
        if let Some(error) = &parsed.error {
            editor.error = Some(error.clone());
            return;
        }
        editor.models = parsed.models.clone();
        editor.model_idx = editor
            .models
            .iter()
            .position(|model| model.id == editor.desired_model)
            .unwrap_or(0);
        editor.desired_model = editor
            .models
            .get(editor.model_idx)
            .map(|model| model.id.clone())
            .unwrap_or_default();
    }

    fn handle_bot_provider_error(&mut self, host_id: &str, method: &str, text: &str) {
        let Some(key) = self.bot_editor_tab_key_for_host(host_id) else {
            return;
        };
        let Some(modal) = self.bot_tabs.get_mut(&key) else {
            return;
        };
        let Some(editor) = &mut modal.editor else {
            return;
        };
        if method == "provider.available.list.request" {
            editor.providers_loading = false;
            editor.error = Some(text.to_owned());
        } else if method == "provider.models.list.request" {
            editor.models_loading = false;
            editor.error = Some(text.to_owned());
        }
    }

    fn handle_bot_rpc_error(
        &mut self,
        host_id: &str,
        method: &str,
        code: &str,
        message: &str,
        text: &str,
        context: Option<&RequestContext>,
    ) -> Vec<Action> {
        let directory_get = method == BOT_GET_METHOD
            && (context
                .is_some_and(|ctx| matches!(ctx.origin, RequestOrigin::BotDirectoryGet { .. }))
                || (context.is_none()
                    && self
                        .bot_directory
                        .as_ref()
                        .is_some_and(|dir| dir.inflight.contains_key(host_id))));
        if directory_get {
            let context_workspace = context.and_then(|ctx| ctx.workspace_id.clone());
            let workspace_id = self.bot_directory.as_mut().and_then(|dir| {
                if let Some(workspace_id) = context_workspace {
                    if dir.inflight.get(host_id) == Some(&workspace_id) {
                        dir.inflight.remove(host_id)
                    } else {
                        None
                    }
                } else {
                    dir.inflight.remove(host_id)
                }
            });
            if let Some(workspace_id) = workspace_id
                && let Some(dir) = &mut self.bot_directory
            {
                dir.errors
                    .push(format!("{workspace_id}: 加载 Bot 失败（{text}）"));
                dir.loading = !(dir.pending.is_empty() && dir.inflight.is_empty());
                dir.loaded = !dir.loading;
            }
            return self.bot_directory_next_actions();
        }
        let context_key = context
            .and_then(|ctx| ctx.workspace_id.as_deref())
            .filter(|workspace_id| {
                self.bot_tabs
                    .get(*workspace_id)
                    .is_some_and(|modal| modal.host_id == host_id)
            })
            .map(str::to_owned);
        let Some(key) =
            context_key.or_else(|| self.bot_tab_key_for_response(host_id, method, None))
        else {
            return Vec::new();
        };
        if matches!(
            method,
            BOT_TICKET_LIST_METHOD
                | BOT_TICKET_GET_METHOD
                | BOT_TICKET_UPDATE_METHOD
                | BOT_TICKET_ANSWER_METHOD
        ) {
            if self.bot_tabs.get(&key).is_some_and(|modal| modal.bot.is_none()) {
                return Vec::new();
            }
            return self.handle_bot_ticket_rpc_error(&key, method, code, message, text);
        }
        let rejected_text = if method == BOT_MESSAGE_SEND_METHOD {
            self.bot_tabs
                .get(&key)
                .and_then(|modal| modal.pending_send_text.clone())
        } else {
            None
        };
        {
            let Some(modal) = self.bot_tabs.get_mut(&key) else {
                return Vec::new();
            };
            modal.loading = false;
            modal.pending = false;
            modal.history_loading = false;
            modal.error = Some(text.to_owned());
            if method == BOT_PERMISSIONS_UPDATE_METHOD
                && let Some(editor) = modal.agent_config_editor.as_mut()
            {
                editor.error = Some(text.to_owned());
            }
            if method == BOT_GET_METHOD {
                modal.loaded = true;
            }
            if method.starts_with("provider.")
                && let Some(editor) = &mut modal.editor
            {
                editor.providers_loading = false;
                editor.models_loading = false;
                editor.error = Some(text.to_owned());
            }
        }
        if let Some(text) = rejected_text {
            self.restore_tab_text(&bot_tab_id(&key), text);
        }
        Vec::new()
    }

    fn handle_bot_rpc_result(
        &mut self,
        host_id: &str,
        method: &str,
        result: &Value,
        context: Option<&RequestContext>,
    ) -> Vec<Action> {
        let actions = self.handle_bot_rpc_result_inner(host_id, method, result, context);
        self.sync_synthetic_agents();
        actions
    }

    fn handle_bot_rpc_result_inner(
        &mut self,
        host_id: &str,
        method: &str,
        result: &Value,
        context: Option<&RequestContext>,
    ) -> Vec<Action> {
        let directory_get = method == BOT_GET_METHOD
            && (context
                .is_some_and(|ctx| matches!(ctx.origin, RequestOrigin::BotDirectoryGet { .. }))
                || (context.is_none()
                    && self
                        .bot_directory
                        .as_ref()
                        .is_some_and(|dir| dir.inflight.contains_key(host_id))));
        if directory_get {
            return self.handle_bot_directory_get_result(host_id, result, context);
        }
        let context_key = context
            .and_then(|ctx| ctx.workspace_id.as_deref())
            .filter(|workspace_id| {
                self.bot_tabs
                    .get(*workspace_id)
                    .is_some_and(|modal| modal.host_id == host_id)
            })
            .map(str::to_owned);
        let Some(key) =
            context_key.or_else(|| self.bot_tab_key_for_response(host_id, method, Some(result)))
        else {
            return Vec::new();
        };
        let (workspace_id, modal_host) = match self.bot_tabs.get(&key) {
            Some(modal) => (modal.workspace_id.clone(), modal.host_id.clone()),
            None => return Vec::new(),
        };
        match method {
            BOT_GET_METHOD => {
                let bot = result
                    .get("bot")
                    .filter(|bot| bot.is_object())
                    .and_then(BotView::from_value);
                let has_bot = bot.is_some();
                let was_loaded = self.bot_tabs.get(&key).is_some_and(|modal| modal.loaded);
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.loading = false;
                    modal.loaded = true;
                    modal.error = None;
                    if has_bot {
                        modal.bot = bot;
                        clamp_bot_agent_selection(modal);
                        if !was_loaded {
                            modal.view = BotPane::Chat;
                            modal.scroll = 0;
                            modal.follow = true;
                        }
                    }
                }
                if !has_bot {
                    return self.open_bot_editor_for(&key, false);
                }
                self.bot_after_loaded(&key)
            }
            BOT_SETUP_METHOD | BOT_UPDATE_METHOD => {
                let bot = result.get("bot").and_then(BotView::from_value);
                let setup = method == BOT_SETUP_METHOD;
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.pending = false;
                    modal.error = None;
                    modal.editor = None;
                    if let Some(bot) = bot {
                        modal.bot = Some(bot);
                    }
                    modal.view = if setup {
                        BotPane::Chat
                    } else {
                        BotPane::Settings
                    };
                    if setup {
                        modal.conversation = None;
                        modal.turns.clear();
                        modal.history_loaded = false;
                    }
                }
                self.status_message = if setup {
                    "Bot 已创建".to_owned()
                } else {
                    "Bot 设置已保存".to_owned()
                };
                if setup {
                    self.bot_after_loaded(&key)
                } else {
                    Vec::new()
                }
            }
            BOT_PERMISSIONS_UPDATE_METHOD => {
                self.handle_bot_permissions_update_result(&key, result);
                Vec::new()
            }
            BOT_PAUSE_METHOD | BOT_RESUME_METHOD => {
                let bot = result.get("bot").and_then(BotView::from_value);
                let resume = method == BOT_RESUME_METHOD;
                let active = bot.as_ref().is_some_and(|b| b.state.is_active());
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.pending = false;
                    modal.error = None;
                    if let Some(bot) = bot {
                        modal.bot = Some(bot);
                    }
                }
                self.status_message = if resume {
                    "Bot 已恢复".to_owned()
                } else {
                    "Bot 已暂停".to_owned()
                };
                if resume && active {
                    self.bot_after_loaded(&key)
                } else {
                    Vec::new()
                }
            }
            BOT_REMOVE_METHOD => {
                let retired_session = self
                    .bot_tabs
                    .get(&key)
                    .and_then(|modal| modal.conversation.as_ref())
                    .and_then(|conversation| conversation.session_agent_id.clone());
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.pending = false;
                    modal.error = None;
                    modal.bot = None;
                    modal.conversation = None;
                    modal.turns.clear();
                    modal.channels.clear();
                    modal.memory = None;
                    modal.editor = None;
                    modal.tickets = BotTicketsState::default();
                    modal.message_id = None;
                    modal.pending_send_text = None;
                    modal.loaded = true;
                    modal.loading = false;
                    modal.view = BotPane::Settings;
                }
                let mut actions = Vec::new();
                if let Some(session_id) = retired_session {
                    actions.extend(self.retire_bot_session_subagent_tabs(&session_id));
                }
                self.status_message = "Bot 已移除".to_owned();
                actions
            }
            BOT_CONVERSATION_OPEN_METHOD
            | BOT_CONVERSATION_RESET_METHOD
            | BOT_CONTEXT_RESET_METHOD => {
                let reset = method != BOT_CONVERSATION_OPEN_METHOD;
                let conversation = result
                    .get("conversation")
                    .and_then(BotConversation::from_value);
                let conversation_id = conversation.as_ref().map(|c| c.id.clone());
                let history_after = conversation
                    .as_ref()
                    .map_or(0, BotConversation::latest_history_after);
                let session_agent_id = conversation
                    .as_ref()
                    .and_then(|c| c.session_agent_id.clone());
                let previous_session = self
                    .bot_tabs
                    .get(&key)
                    .and_then(|modal| modal.conversation.as_ref())
                    .and_then(|conversation| conversation.session_agent_id.clone());
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.pending = false;
                    modal.error = None;
                    modal.history_loading = conversation_id.is_some();
                    modal.history_loaded = conversation_id.is_none();
                    if reset {
                        modal.turns.clear();
                        modal.scroll = 0;
                        modal.follow = true;
                        modal.view = BotPane::Chat;
                    }
                    if let Some(conversation) = conversation {
                        modal.conversation = Some(conversation);
                    }
                }
                let mut actions = Vec::new();
                if let Some(previous) = previous_session
                    && session_agent_id.as_deref() != Some(previous.as_str())
                {
                    actions.extend(self.retire_bot_session_subagent_tabs(&previous));
                }
                if reset {
                    self.status_message = "Bot 对话已重置".to_owned();
                }
                if let Some(conversation_id) = conversation_id {
                    actions.push(self.bot_request_action(
                        &modal_host,
                        BOT_HISTORY_GET_METHOD,
                        json!({
                            "workspaceId": workspace_id,
                            "conversationId": conversation_id,
                            "afterSequence": history_after,
                            "limit": BOT_HISTORY_PAGE,
                        }),
                    ));
                }
                actions
            }
            BOT_CONVERSATION_LIST_METHOD => {
                let conversations: Vec<BotConversation> = result
                    .get("conversations")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(BotConversation::from_value)
                            .collect()
                    })
                    .unwrap_or_default();
                let builtin = self
                    .bot_tabs
                    .get(&key)
                    .and_then(|modal| modal.bot.as_ref())
                    .map(|bot| bot.builtin_channel_id.clone())
                    .unwrap_or_default();
                let conversation = conversations
                    .into_iter()
                    .find(|conversation| conversation.channel_id == builtin);
                let conversation_id = conversation.as_ref().map(|c| c.id.clone());
                let history_after = conversation
                    .as_ref()
                    .map_or(0, BotConversation::latest_history_after);
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.history_loading = conversation_id.is_some();
                    modal.history_loaded = conversation_id.is_none();
                    modal.conversation = conversation;
                }
                conversation_id
                    .map(|conversation_id| {
                        vec![self.bot_request_action(
                            &modal_host,
                            BOT_HISTORY_GET_METHOD,
                            json!({
                                "workspaceId": workspace_id,
                                "conversationId": conversation_id,
                                "afterSequence": history_after,
                                "limit": BOT_HISTORY_PAGE,
                            }),
                        )]
                    })
                    .unwrap_or_default()
            }
            BOT_HISTORY_GET_METHOD => {
                let turns = result
                    .get("turns")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(BotTurn::from_value)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    for turn in turns {
                        modal.upsert_turn(turn);
                    }
                    modal.history_loading = false;
                    modal.history_loaded = true;
                    modal.error = None;
                }
                Vec::new()
            }
            BOT_TURN_GET_METHOD => {
                if let Some(turn) = result.get("turn").and_then(BotTurn::from_value)
                    && let Some(modal) = self.bot_tabs.get_mut(&key)
                {
                    modal.upsert_turn(turn);
                }
                Vec::new()
            }
            BOT_TURN_CANCEL_METHOD => {
                if let Some(turn) = result.get("turn").and_then(BotTurn::from_value)
                    && let Some(modal) = self.bot_tabs.get_mut(&key)
                {
                    modal.upsert_turn(turn);
                }
                self.status_message = "已请求取消 Bot 回合".to_owned();
                Vec::new()
            }
            BOT_MESSAGE_SEND_METHOD => {
                let accepted = result
                    .get("accepted")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let turn = result.get("turn").and_then(BotTurn::from_value);
                let mut rejected_text = None;
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.pending = false;
                    if !accepted {
                        modal.error = Some("Bot 未接受消息".to_owned());
                        rejected_text = modal.pending_send_text.clone();
                    } else {
                        modal.error = None;
                        if let Some(turn) = turn {
                            modal.upsert_turn(turn);
                        }
                        modal.message_id = None;
                        modal.pending_send_text = None;
                        modal.follow = true;
                    }
                }
                if let Some(text) = rejected_text {
                    self.restore_tab_text(&bot_tab_id(&key), text);
                }
                self.status_message = if accepted {
                    "消息已发送".to_owned()
                } else {
                    "Bot 未接受消息".to_owned()
                };
                Vec::new()
            }
            BOT_MEMORY_GET_METHOD => {
                let text = result
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let revision = result
                    .get("revision")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.memory = Some((text.clone(), revision));
                    if modal.view == BotPane::MemoryEdit {
                        modal.memory_draft.set_text(text);
                    }
                }
                Vec::new()
            }
            BOT_MEMORY_UPDATE_METHOD => {
                let revision = result
                    .get("revision")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.pending = false;
                    modal.error = None;
                    let text = modal.memory_draft.text().to_owned();
                    modal.memory = Some((text, revision));
                    modal.view = BotPane::Settings;
                }
                self.status_message = "Bot 记忆已保存".to_owned();
                Vec::new()
            }
            BOT_CHANNEL_LIST_METHOD => {
                let channels = result
                    .get("channels")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(BotChannel::from_value).collect())
                    .unwrap_or_default();
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.channels = channels;
                }
                Vec::new()
            }
            BOT_TICKET_LIST_METHOD
            | BOT_TICKET_GET_METHOD
            | BOT_TICKET_UPDATE_METHOD
            | BOT_TICKET_ANSWER_METHOD => {
                if self.bot_tabs.get(&key).is_some_and(|modal| modal.bot.is_none()) {
                    return Vec::new();
                }
                self.handle_bot_ticket_rpc_result(&key, method, result)
            }
            _ => Vec::new(),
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
        self.last_agent_selection = Some((provider_name.clone(), model.clone()));
        self.status_message = format!("Creating agent with {provider_name}…");
        // Close the modal immediately on submit; creation runs in the
        // background and reports success/failure through the status line.
        self.modal = None;
        self.mode = InputMode::Normal;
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
    fn resolve_permission_selects_allow_and_deny_review_actions() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "codex", "status": "running",
                              "title": "plan", "pendingPermissions": []}
                }]
            }),
        );
        state.selected_agent = Some("a1".to_owned());
        state.on_event(
            "agent_stream",
            &json!({
                "agentId": "a1",
                "event": {"type": "permission_requested", "request": {
                    "id": "perm-plan", "provider": "codex", "name": "CodexPlanApproval",
                    "kind": "plan",
                    "actions": [
                        {"id": "dismiss", "label": "Dismiss", "behavior": "deny",
                         "variant": "danger", "intent": "dismiss"},
                        {"id": "implement", "label": "Implement", "behavior": "allow",
                         "variant": "primary", "intent": "implement"}
                    ]
                }}
            }),
        );
        let allow = state.resolve_current_permission(true);
        assert!(matches!(
            allow.as_slice(),
            [Action::ResolvePermission { behavior, selected_action_id, .. }]
                if behavior == "allow" && selected_action_id.as_deref() == Some("implement")
        ));
        let deny = state.resolve_current_permission(false);
        assert!(matches!(
            deny.as_slice(),
            [Action::ResolvePermission { behavior, selected_action_id, .. }]
                if behavior == "deny" && selected_action_id.as_deref() == Some("dismiss")
        ));
    }

    #[test]
    fn quick_reply_sends_yes_continue_and_no_deny_without_touching_draft() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        let mut agent = AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            status: "idle".to_owned(),
            ..Default::default()
        };
        state.agents.push(agent.clone());
        state.selected_agent = Some("a1".to_owned());
        state.composer.set_text("unsent draft");
        assert!(state.current_agent_awaiting_confirmation());

        let yes = state.quick_reply_current(true);
        assert!(matches!(
            yes.as_slice(),
            [Action::SendMessage { agent_id, text, .. }]
                if agent_id == "a1" && text == "yes, continue"
        ));
        let no = state.quick_reply_current(false);
        assert!(matches!(
            no.as_slice(),
            [Action::SendMessage { agent_id, text, .. }]
                if agent_id == "a1" && text == "no, deny"
        ));
        assert_eq!(state.composer.text(), "unsent draft");

        // Pending permission review still takes precedence in quick_reply_current.
        agent.pending_permissions.push(
            PendingPermission::from_value(&json!({
                "id": "perm-1", "provider": "codex", "name": "bash", "kind": "tool",
                "actions": [{"id": "allow", "label": "Allow", "behavior": "allow",
                             "variant": "primary"}]
            }))
            .expect("permission"),
        );
        state.agents[0] = agent;
        assert!(!state.current_agent_awaiting_confirmation());
        let review = state.quick_reply_current(true);
        assert!(matches!(
            review.as_slice(),
            [Action::ResolvePermission { request_id, behavior, .. }]
                if request_id == "perm-1" && behavior == "allow"
        ));

        // Running agents are not waiting for confirmation.
        state.agents[0].pending_permissions.clear();
        state.agents[0].status = "running".to_owned();
        assert!(!state.current_agent_awaiting_confirmation());
        let running = state.quick_reply_current(true);
        assert!(running.is_empty());
        assert_eq!(state.status_message, "Agent is still running");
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
        assert!(
            state.modal.is_none(),
            "submit must close the modal immediately"
        );
    }

    #[test]
    fn new_agent_submit_closes_modal_immediately_and_reports_result_via_status() {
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
        let actions = state.submit_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::CreateAgent { provider, prompt, .. }]
                if provider == "codex" && prompt == "fix login"
        ));
        assert!(state.modal.is_none(), "modal closes before create response");
        assert_eq!(state.status_message, "Creating agent with codex…");

        let actions = state.on_rpc_result(
            "agent.create.request",
            json!({
                "agentId": "a2",
                "agent": {"id": "a2", "provider": "codex", "cwd": "/tmp/w",
                          "status": "idle", "title": "new", "pendingPermissions": []},
                "error": null
            }),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        assert_eq!(state.status_message, "Created agent a2");
        assert!(actions.iter().any(
            |action| matches!(action, Action::FetchTimeline { agent_id, .. } if agent_id == "a2")
        ));

        // Failure still reports through the status line, and an older create
        // response must not close or mutate a newly reopened modal.
        state.open_new_agent_modal();
        let _ = state.submit_new_agent_modal();
        assert!(state.modal.is_none());
        state.open_new_agent_modal();
        state.on_rpc_result("agent.create.request", json!({"error": "boom"}));
        assert_eq!(state.status_message, "Create agent failed: boom");
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("reopened modal must stay open");
        };
        assert!(modal.error.is_none());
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
        assert!(
            state.modal.is_none(),
            "submit must close the modal immediately"
        );
    }

    fn subagent_test_state() -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![
            Workspace {
                id: "w1".to_owned(),
                workspace_directory: "/tmp/w1".to_owned(),
                ..Default::default()
            },
            Workspace {
                id: "w2".to_owned(),
                workspace_directory: "/tmp/w2".to_owned(),
                ..Default::default()
            },
        ];
        state.agents = vec![
            AgentSnapshot {
                id: "parent".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w1".to_owned()),
                status: "idle".to_owned(),
                title: Some("parent".to_owned()),
                updated_at: Some("2026-12-20T10:00:00Z".to_owned()),
                ..Default::default()
            },
            AgentSnapshot {
                id: "child".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w1".to_owned()),
                parent_agent_id: Some("parent".to_owned()),
                status: "running".to_owned(),
                title: Some("child-task".to_owned()),
                updated_at: Some("2026-12-20T10:01:00Z".to_owned()),
                ..Default::default()
            },
        ];
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("parent".to_owned());
        state
    }

    #[test]
    fn subagent_parsing_fallbacks_and_tab_visibility() {
        // Same-workspace subagent stays out of tabs but still drives sidebar status.
        let mut state = subagent_test_state();
        let tab_ids = |state: &AppState| -> Vec<String> {
            state
                .current_workspace_tabs()
                .into_iter()
                .map(|agent| agent.id.clone())
                .collect()
        };
        assert_eq!(tab_ids(&state), ["parent"]);
        let item = state
            .sidebar_groups()
            .into_iter()
            .flat_map(|group| group.items)
            .find(|item| item.workspace_id == "w1")
            .expect("w1 sidebar item");
        assert_eq!(item.bucket, StatusBucket::Running);
        assert_eq!(item.agent_count, 2);

        // Pending permission on the hidden child still surfaces needs-input.
        if let Some(child) = state.agents.iter_mut().find(|agent| agent.id == "child") {
            child.requires_attention = true;
            child.attention_reason = Some("permission".to_owned());
        }
        let item = state
            .sidebar_groups()
            .into_iter()
            .flat_map(|group| group.items)
            .find(|item| item.workspace_id == "w1")
            .expect("w1 sidebar item");
        assert_eq!(item.bucket, StatusBucket::NeedsInput);
        assert_eq!(item.pending_count, 1);
        assert_eq!(tab_ids(&state), ["parent"]);

        // Cross-workspace, orphan, and workspace-unresolved children are all
        // still subagents: none auto-opens a tab in any workspace.
        state.agents.push(AgentSnapshot {
            id: "cross".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w2".to_owned()),
            parent_agent_id: Some("parent".to_owned()),
            status: "idle".to_owned(),
            title: Some("cross-ws".to_owned()),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "orphan".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            parent_agent_id: Some("missing-parent".to_owned()),
            status: "idle".to_owned(),
            title: Some("orphan".to_owned()),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "worktree-child".to_owned(),
            provider: "codex".to_owned(),
            cwd: "/tmp/child-worktree".to_owned(),
            parent_agent_id: Some("parent".to_owned()),
            status: "idle".to_owned(),
            title: Some("worktree-child".to_owned()),
            ..Default::default()
        });
        assert!(
            state.tab_agents_in_workspace(OTHER_WORKSPACE_ID).is_empty(),
            "unresolved child workspace must not create an orphan tab"
        );
        state.select_workspace("w1".to_owned());
        assert_eq!(tab_ids(&state), ["parent"]);
        state.select_workspace("w2".to_owned());
        assert!(tab_ids(&state).is_empty());
        assert!(!state.is_workspace_root_agent(&state.agent_by_id("orphan").unwrap().clone()));
        assert!(!state.is_workspace_root_agent(&state.agent_by_id("cross").unwrap().clone()));
        assert!(
            !state.is_workspace_root_agent(&state.agent_by_id("worktree-child").unwrap().clone())
        );
    }

    #[test]
    fn new_subagent_update_does_not_auto_select_or_open_tab() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": "parent", "provider": "codex", "workspaceId": "w1",
                    "status": "idle", "title": "parent"
                }
            }),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("parent"));

        // A root agent arriving while nothing is selected still gets selected.
        let mut fresh = AppState::new("ws://test/v1/ws".to_owned());
        fresh.workspaces = state.workspaces.clone();
        fresh.selected_workspace = Some("w1".to_owned());
        fresh.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": "sub", "provider": "codex", "workspaceId": "w1",
                    "parentAgentId": "parent", "status": "running", "title": "sub"
                }
            }),
        );
        assert_eq!(fresh.selected_agent, None);
        assert!(fresh.current_workspace_tabs().is_empty());
        fresh.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": "root", "provider": "codex", "workspaceId": "w1",
                    "status": "idle", "title": "root"
                }
            }),
        );
        assert_eq!(fresh.selected_agent.as_deref(), Some("root"));
        let tabs: Vec<String> = fresh
            .current_workspace_tabs()
            .into_iter()
            .map(|agent| agent.id)
            .collect();
        assert_eq!(tabs, ["root"]);
    }

    #[test]
    fn subagents_picker_opens_selected_child_as_tab() {
        let mut state = subagent_test_state();
        let actions = state.open_subagents_picker();
        assert!(actions.is_empty());
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(matches!(
                    &picker.kind,
                    PickerKind::Subagent { parent_agent_id } if parent_agent_id == "parent"
                ));
                assert_eq!(picker.title, "Subagents (1)");
                assert_eq!(picker.options[0].id, "child");
                assert!(picker.options[0].label.contains("child-task"));
                assert!(picker.options[0].label.contains("[running · codex]"));
                assert!(!picker.options[0].label.contains("[open]"));
            }
            other => panic!("expected subagent picker, got {other:?}"),
        }
        state.confirm_picker_selection();
        assert!(state.open_subagent_tabs.contains("child"));
        assert_eq!(state.selected_agent.as_deref(), Some("child"));
        assert_eq!(state.focus, Focus::Timeline);
        let tabs: Vec<String> = state
            .current_workspace_tabs()
            .into_iter()
            .map(|agent| agent.id.clone())
            .collect();
        assert_eq!(tabs.len(), 2);
        assert!(tabs.contains(&"parent".to_owned()));
        assert!(tabs.contains(&"child".to_owned()));

        // Selecting the parent again marks the already-open child as [open].
        state.select_agent("parent".to_owned());
        state.open_subagents_picker();
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(picker.options[0].label.contains("[open]"));
            }
            other => panic!("expected subagent picker, got {other:?}"),
        }
        state.modal = None;

        // A child without subagents only sets a status hint.
        state.select_agent("child".to_owned());
        assert!(state.open_subagents_picker().is_empty());
        assert_eq!(state.status_message, "No subagents for current agent");
    }

    #[test]
    fn pending_jump_to_subagent_opens_its_tab() {
        let mut state = subagent_test_state();
        if let Some(child) = state.agents.iter_mut().find(|agent| agent.id == "child") {
            child.requires_attention = true;
            child.attention_reason = Some("permission".to_owned());
        }
        assert_eq!(state.selected_agent.as_deref(), Some("parent"));
        state.select_next_pending();
        assert_eq!(state.selected_agent.as_deref(), Some("child"));
        assert!(state.open_subagent_tabs.contains("child"));
        let tabs: Vec<String> = state
            .current_workspace_tabs()
            .into_iter()
            .map(|agent| agent.id.clone())
            .collect();
        assert_eq!(tabs.len(), 2);
        assert!(tabs.contains(&"parent".to_owned()));
        assert!(tabs.contains(&"child".to_owned()));
    }

    #[test]
    fn closing_subagent_tab_is_layout_only_while_root_tab_archives() {
        let mut state = subagent_test_state();
        state.open_subagent_tabs.insert("child".to_owned());
        state.select_agent("child".to_owned());

        // Root-close entry (Ctrl+W) on a subagent only removes the tab view.
        let actions = state.archive_current();
        assert!(
            !actions
                .iter()
                .any(|action| matches!(action, Action::ArchiveAgent { .. })),
            "closing a subagent tab must not archive: {actions:?}"
        );
        assert!(!state.open_subagent_tabs.contains("child"));
        assert_eq!(state.selected_agent.as_deref(), Some("parent"));
        assert_eq!(
            state.status_message,
            format!("Closed subagent tab {}", short_id("child"))
        );

        // Tab close button / middle click path behaves the same.
        state.open_subagent_tabs.insert("child".to_owned());
        state.select_agent("child".to_owned());
        let actions = state.close_agent_tab("child".to_owned());
        assert!(
            !actions
                .iter()
                .any(|action| matches!(action, Action::ArchiveAgent { .. })),
            "closing a subagent tab must not archive: {actions:?}"
        );
        assert!(!state.open_subagent_tabs.contains("child"));
        assert_eq!(state.selected_agent.as_deref(), Some("parent"));

        // Root agent tabs still emit ArchiveAgent.
        let actions = state.close_agent_tab("parent".to_owned());
        assert!(matches!(
            actions.as_slice(),
            [Action::ArchiveAgent { agent_id, .. }] if agent_id == "parent"
        ));
    }

    #[test]
    fn cross_workspace_subagent_stays_hidden_until_opened_and_closes_layout_only() {
        let mut state = subagent_test_state();
        state.workspaces.push(Workspace {
            id: "w3".to_owned(),
            workspace_directory: "/tmp/w3".to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "w3-root".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w3".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "w3-child".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w3".to_owned()),
            parent_agent_id: Some("parent".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        });
        let ids: Vec<String> = state
            .tab_agents_in_workspace("w3")
            .into_iter()
            .map(|agent| agent.id.clone())
            .collect();
        assert_eq!(ids, ["w3-root"]);

        // The parent's picker opens the cross-workspace child on demand only.
        state.open_subagents_picker();
        let cross_idx = match &state.modal {
            Some(Modal::Picker(picker)) => picker
                .options
                .iter()
                .position(|option| option.id == "w3-child")
                .unwrap(),
            other => panic!("expected subagent picker, got {other:?}"),
        };
        if let Some(Modal::Picker(picker)) = &mut state.modal {
            picker.selected_idx = cross_idx;
        }
        state.confirm_picker_selection();
        assert_eq!(state.selected_workspace.as_deref(), Some("w3"));
        assert_eq!(state.selected_agent.as_deref(), Some("w3-child"));
        assert!(state.open_subagent_tabs.contains("w3-child"));

        // Closing a subagent tab is layout-only; it returns to a sibling tab.
        let actions = state.close_agent_tab("w3-child".to_owned());
        assert!(
            !actions
                .iter()
                .any(|action| matches!(action, Action::ArchiveAgent { .. })),
            "closing a subagent tab must not archive: {actions:?}"
        );
        assert!(!state.open_subagent_tabs.contains("w3-child"));
        assert_eq!(state.selected_agent.as_deref(), Some("w3-root"));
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
    fn rename_workspace_modal_submits_title_and_applies_result() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            name: "old".to_owned(),
            title: Some("old".to_owned()),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());

        state.open_rename_workspace_modal();
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameWorkspace(modal)) if modal.name.text() == "old"
        ));
        if let Some(Modal::RenameWorkspace(modal)) = &mut state.modal {
            modal.name.set_text("new workspace");
        }
        let actions = state.submit_rename_workspace_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::RequestTo { host_id, method, params }]
                if host_id == "local"
                    && method == "workspace.title.set.request"
                    && params["workspaceId"] == "w1"
                    && params["title"] == "new workspace"
        ));
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameWorkspace(modal)) if modal.pending
        ));
        assert!(state.submit_rename_workspace_modal().is_empty());

        state.on_rpc_result(
            "workspace.title.set.request",
            json!({"workspaceId": "w1", "accepted": true, "title": "new workspace"}),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.workspaces[0].title.as_deref(), Some("new workspace"));
        assert_eq!(state.workspaces[0].display_name(), "new workspace");
        assert_eq!(state.status_message, "Workspace renamed");
    }

    #[test]
    fn rename_workspace_modal_rejects_empty_name_and_shows_failure() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            name: "old".to_owned(),
            title: Some("old".to_owned()),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());

        state.open_rename_workspace_modal();
        if let Some(Modal::RenameWorkspace(modal)) = &mut state.modal {
            modal.name.set_text("   ");
        }
        assert!(state.submit_rename_workspace_modal().is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameWorkspace(modal))
                if modal.error.as_deref() == Some("Workspace name cannot be empty")
        ));

        if let Some(Modal::RenameWorkspace(modal)) = &mut state.modal {
            modal.name.set_text("new");
        }
        state.submit_rename_workspace_modal();
        state.on_rpc_result(
            "workspace.title.set.request",
            json!({"workspaceId": "w1", "accepted": false, "error": "Workspace not found"}),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameWorkspace(modal))
                if !modal.pending && modal.error.as_deref() == Some("Workspace not found")
        ));
        assert_eq!(state.workspaces[0].title.as_deref(), Some("old"));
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
            [Action::CancelAgent { agent_id, .. }] if agent_id == "a1"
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
        let connected = state.on_client_event(ClientEvent::Connected {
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
        // Connect seeds the shared quota snapshot for the status badge.
        assert!(connected.iter().any(|action| matches!(
            action,
            Action::Request { method, params }
                if method == "provider.usage.list.request" && params == &json!({})
        )));
        assert!(state.usage.list_inflight);
        assert!(state.usage.list_loading);
        // Concurrent badge/modal requests share the in-flight list fetch;
        // explicit force refresh still goes out.
        assert!(state.request_usage_list(false).is_none());
        assert!(matches!(
            state.request_usage_list(true),
            Some(Action::Request { method, params })
                if method == "provider.usage.list.request"
                    && params == json!({ "forceRefresh": true })
        ));
        assert!(state.poll_usage().is_empty());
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
                }]
            }),
        );
        assert!(!state.usage.list_loading);
        assert_eq!(state.usage.list.as_ref().unwrap().reports.len(), 1);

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
        assert!(!state.usage.list_loading);
        assert_eq!(state.usage.list.as_ref().unwrap().reports.len(), 1);
        let Some(Modal::Usage(modal)) = &state.modal else {
            panic!("usage modal closed");
        };
        assert!(modal.ledger_loading);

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
    fn usage_badge_refreshes_on_tick_without_duplicate_requests() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        let connected = state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "0.3.21",
                "implemented_capabilities": ["provider.usage.list.request"]
            }),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: vec![],
        });
        assert_eq!(
            connected
                .iter()
                .filter(|action| matches!(
                    action,
                    Action::Request { method, .. } if method == "provider.usage.list.request"
                ))
                .count(),
            1
        );
        state.on_rpc_result(
            "provider.usage.list.request",
            json!({
                "fetchedAt": "2026-12-19T11:34:42Z",
                "providers": [{
                    "providerId": "codex", "displayName": "Codex", "status": "available",
                    "windows": [{"id": "5h", "label": "5h", "shortLabel": "5h", "usedPct": 10.0}]
                }]
            }),
        );
        assert!(!state.usage.list_inflight);

        state.animation_tick = 499;
        assert!(state.poll_usage().is_empty());
        state.animation_tick = 500;
        let actions = state.poll_usage();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == "provider.usage.list.request" && params == &json!({})
        ));
        assert!(
            state.poll_usage().is_empty(),
            "no duplicate while in flight"
        );

        // A failed refresh keeps the last good snapshot for the indicator.
        state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "provider.usage.list.request".to_owned(),
            request_id: Some("req-1".to_owned()),
            code: "unavailable".to_owned(),
            message: "offline".to_owned(),
        });
        assert!(!state.usage.list_inflight);
        assert!(state.usage.list_error.is_some());
        assert_eq!(state.usage.list.as_ref().unwrap().reports.len(), 1);
    }

    #[test]
    fn usage_pin_selection_space_toggles_and_feeds_badge_order() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "0.3.21",
                "implemented_capabilities": ["provider.usage.list.request"]
            }),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: vec![],
        });
        state.on_rpc_result(
            "provider.usage.list.request",
            json!({
                "fetchedAt": "2026-12-19T11:34:42Z",
                "providers": [{
                    "providerId": "codex", "displayName": "Codex", "status": "available",
                    "windows": [
                        {"id": "5h", "label": "5-hour", "shortLabel": "5h", "usedPct": 27.7},
                        {"id": "weekly", "label": "Weekly", "shortLabel": "wk",
                         "usedPct": 43.0, "summary": true}
                    ]
                }]
            }),
        );
        state.open_usage_modal();
        let five_hour = UsagePin {
            provider_id: "codex".to_owned(),
            window_id: "5h".to_owned(),
        };
        let weekly = UsagePin {
            provider_id: "codex".to_owned(),
            window_id: "weekly".to_owned(),
        };
        assert_eq!(state.usage.selected_window.as_ref(), Some(&five_hour));
        assert!(state.usage.pins.is_none());
        let default_badges = usage::resolve_usage_badges(
            state.usage.list.as_ref().unwrap(),
            state.usage.display_as,
            state.usage.pins.as_deref(),
        );
        assert_eq!(default_badges.len(), 1);
        assert_eq!(default_badges[0].percent, 43.0);

        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char('j')));
        assert_eq!(state.usage.selected_window.as_ref(), Some(&weekly));
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char('k')));
        assert_eq!(state.usage.selected_window.as_ref(), Some(&five_hour));
        crate::ui::input::handle_key(&mut state, key(KeyCode::Up));
        assert_eq!(state.usage.selected_window.as_ref(), Some(&five_hour));
        crate::ui::input::handle_key(&mut state, key(KeyCode::Down));
        assert_eq!(state.usage.selected_window.as_ref(), Some(&weekly));

        // First toggle snapshots the default pin and removes the selected one.
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char(' ')));
        assert_eq!(state.usage.pins, Some(vec![]));
        assert!(
            usage::resolve_usage_badges(
                state.usage.list.as_ref().unwrap(),
                state.usage.display_as,
                state.usage.pins.as_deref(),
            )
            .is_empty()
        );

        // Toggling again pins it explicitly; pinning 5h keeps selection order.
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char(' ')));
        assert_eq!(state.usage.pins, Some(vec![weekly.clone()]));
        crate::ui::input::handle_key(&mut state, key(KeyCode::Up));
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char(' ')));
        assert_eq!(
            state.usage.pins,
            Some(vec![weekly.clone(), five_hour.clone()])
        );
        let badges = usage::resolve_usage_badges(
            state.usage.list.as_ref().unwrap(),
            state.usage.display_as,
            state.usage.pins.as_deref(),
        );
        assert_eq!(
            badges
                .iter()
                .map(|badge| (badge.percent, badge.period.as_deref()))
                .collect::<Vec<_>>(),
            vec![(43.0, Some("wk")), (27.7, Some("5h"))]
        );

        // Closing/reopening the modal keeps the explicit pins and selection.
        state.modal = None;
        state.open_usage_modal();
        assert_eq!(state.usage.pins, Some(vec![weekly, five_hour.clone()]));
        assert_eq!(state.usage.selected_window.as_ref(), Some(&five_hour));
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
        assert_eq!(
            state.workspaces.len(),
            2,
            "local entries survive remote list"
        );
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

        let dir =
            std::env::temp_dir().join(format!("ait-tui-attach-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shot.png");
        std::fs::write(&path, b"\x89PNGdata").unwrap();

        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        state.agents.push(
            AgentSnapshot::from_value(&json!({
                "id": "agent-1", "provider": "codex", "status": "idle", "title": "t"
            }))
            .unwrap(),
        );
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
            Action::SendMessage {
                text,
                images,
                attachments,
                ..
            } => {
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
        let dir =
            std::env::temp_dir().join(format!("ait-tui-attach-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("log.txt");
        std::fs::write(&path, b"hello log").unwrap();

        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        state.agents.push(
            AgentSnapshot::from_value(&json!({
                "id": "agent-1", "provider": "codex", "status": "idle", "title": "t"
            }))
            .unwrap(),
        );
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

    fn bot_test_state() -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            name: "bot-workspace".to_owned(),
            workspace_directory: "/tmp/bot".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.server_capabilities = crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .chain(
                [
                    crate::bot::BOT_CONVERSATION_LIST_METHOD,
                    crate::bot::BOT_CONVERSATION_RESET_METHOD,
                    crate::bot::BOT_CONTEXT_RESET_METHOD,
                    crate::bot::BOT_MEMORY_GET_METHOD,
                    crate::bot::BOT_MEMORY_UPDATE_METHOD,
                    crate::bot::BOT_CHANNEL_LIST_METHOD,
                ]
                .into_iter()
                .map(str::to_owned),
            )
            .collect();
        state
    }

    fn bot_view_json(state: &str) -> Value {
        json!({
            "workspaceId": "w1",
            "execution": {"provider": "codex", "model": "gpt-5", "modeId": "auto", "thinking": "high"},
            "builtinChannelId": "chan-1",
            "state": {"kind": state},
            "permissions": {
                "groups": ["observe", "create_agents", "manage_agents", "stop", "schedules"],
                "modes": {}
            },
            "wakeScope": "own",
            "createdAt": "t"
        })
    }

    fn bot_conversation_json(next_sequence: u64) -> Value {
        json!({
            "conversation": {
                "id": "conv-1", "channelId": "chan-1", "peer": "owner",
                "sender": "owner", "generation": 0, "nextSequence": next_sequence
            }
        })
    }

    fn bot_turns_json(conversation_id: &str, first: u64, last: u64) -> Value {
        let turns: Vec<Value> = (first..=last)
            .map(|sequence| {
                json!({
                    "id": format!("turn-{sequence}"),
                    "conversationId": conversation_id,
                    "messageId": format!("m-{sequence}"),
                    "sequence": sequence,
                    "generation": 0,
                    "text": format!("message {sequence}"),
                    "reply": format!("reply {sequence}"),
                    "status": "completed",
                    "delivery": "delivered",
                    "createdAt": "t"
                })
            })
            .collect();
        json!({"turns": turns, "nextSequence": last})
    }

    fn history_request_after(actions: &[Action]) -> Option<u64> {
        actions.iter().find_map(|action| match action {
            Action::Request { method, params } if method == BOT_HISTORY_GET_METHOD => {
                params["afterSequence"].as_u64()
            }
            _ => None,
        })
    }

    #[test]
    fn bot_modal_requires_host_support_and_setup_creates_active_bot() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/bot".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        assert!(state.open_bot_tab().is_empty());
        assert!(matches!(
            state.active_bot(),
            Some(modal) if !modal.supported
        ));

        let mut state = bot_test_state();
        let actions = state.open_bot_tab();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_GET_METHOD && params["workspaceId"] == "w1"
        ));
        assert!(matches!(state.active_bot(), Some(modal) if modal.loading));

        // No Bot yet: bot.get returns null and opens the setup editor.
        let actions = state.on_rpc_result(BOT_GET_METHOD, json!({"bot": null}));
        assert!(matches!(actions.as_slice(), [Action::FetchProviders]));
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert_eq!(modal.view, BotPane::Setup);
        assert_eq!(modal.editor.as_ref().map(|e| e.editing), Some(false));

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
        ), "expected selected + cross-provider prefetch, got {actions:?}");
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [
                {"id": "gpt-5", "label": "GPT-5"},
                {"id": "gpt-4", "label": "GPT-4"}
            ]}),
        );
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert_eq!(modal.editor.as_ref().map(|e| e.models.len()), Some(2));

        // Switch to Model field and submit setup.
        state.bot_editor_cycle_field(false);
        let actions = state.bot_editor_submit();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_SETUP_METHOD
                    && params["workspaceId"] == "w1"
                    && params["execution"]["provider"] == "codex"
                    && params["execution"]["model"] == "gpt-5"
                    && params["execution"]["modeId"].is_null()
        ));

        let actions = state.on_rpc_result(
            BOT_SETUP_METHOD,
            json!({"bot": bot_view_json("active"), "created": true}),
        );
        assert_eq!(state.status_message, "Bot 已创建");
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, .. } if method == BOT_CONVERSATION_OPEN_METHOD
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, .. } if method == BOT_CHANNEL_LIST_METHOD
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, .. } if method == BOT_MEMORY_GET_METHOD
        )));
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert_eq!(modal.view, BotPane::Chat);
        assert!(modal.bot.as_ref().is_some_and(|bot| bot.state.is_active()));
        assert!(!modal.pending);
    }

    #[test]
    fn bot_chat_history_send_poll_save_memory_reset_and_remove() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions = state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "peer": "owner",
                "sender": "owner", "generation": 0, "nextSequence": 1
            }}),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_HISTORY_GET_METHOD && params["conversationId"] == "conv-1"
        ));
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [{
                "id": "turn-1", "conversationId": "conv-1", "messageId": "m1",
                "sequence": 1, "generation": 0, "text": "hi", "reply": "hello",
                "status": "completed", "delivery": "delivered", "createdAt": "t"
            }], "nextSequence": 1}),
        );
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert_eq!(modal.turns.len(), 1);
        assert_eq!(modal.turns[0].reply.as_deref(), Some("hello"));
        assert!(modal.history_loaded);

        // Type and send a message; retry identity is kept until accepted.
        state.composer.set_text("next task");
        state.mode = InputMode::Insert;
        let actions = state.send_bot_message();
        let message_id = match actions.as_slice() {
            [Action::Request { method, params }]
                if method == BOT_MESSAGE_SEND_METHOD
                    && params["workspaceId"] == "w1"
                    && params["conversationId"] == "conv-1"
                    && params["text"] == "next task" =>
            {
                params["messageId"].as_str().unwrap().to_owned()
            }
            other => panic!("unexpected send action: {other:?}"),
        };
        assert!(
            state.send_bot_message().is_empty(),
            "pending send blocks retry click"
        );
        state.on_rpc_result(
            BOT_MESSAGE_SEND_METHOD,
            json!({"accepted": true, "duplicate": false, "turn": {
                "id": "turn-2", "conversationId": "conv-1", "messageId": message_id,
                "sequence": 2, "generation": 0, "text": "next task",
                "status": "queued", "delivery": "pending", "createdAt": "t"
            }}),
        );
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert!(state.composer.is_empty());
        assert!(modal.message_id.is_none());
        assert_eq!(modal.turns.len(), 2);
        assert!(modal.turns[1].is_pending());

        // Polling asks for the pending turn and only newer history.
        state.animation_tick = 8;
        let actions = state.poll_bot();
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, params }
                if method == BOT_TURN_GET_METHOD && params["turnId"] == "turn-2"
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, params }
                if method == BOT_HISTORY_GET_METHOD && params["afterSequence"] == 2
        )));
        state.on_rpc_result(
            BOT_TURN_GET_METHOD,
            json!({"turn": {
                "id": "turn-2", "conversationId": "conv-1", "messageId": "m2",
                "sequence": 2, "generation": 0, "text": "next task",
                "messages": [{"id": "a1", "text": "done", "status": "completed"}],
                "status": "completed", "delivery": "delivered", "createdAt": "t"
            }}),
        );
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert!(!modal.turns[1].is_pending());
        assert_eq!(modal.turns[1].visible_messages()[0].text, "done");

        // Settings loads channels and memory; memory edits use revision conflict protection.
        let actions = state.open_bot_settings();
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, .. } if method == BOT_MEMORY_GET_METHOD
        )));
        state.on_rpc_result(
            BOT_MEMORY_GET_METHOD,
            json!({"text": "old memory", "revision": "rev-1"}),
        );
        state.on_rpc_result(
            BOT_CHANNEL_LIST_METHOD,
            json!({"channels": [
                {"id": "chan-1", "config": {"kind": "builtin"}, "enabled": true},
                {"id": "chan-2", "config": {"kind": "telegram"}, "enabled": true, "access": "observe"}
            ]}),
        );
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert_eq!(modal.channels.len(), 2);
        assert_eq!(modal.channels[1].access_label(), "只查看");
        state.open_bot_memory_edit();
        if let Some(modal) = state.active_bot_mut() {
            modal.memory_draft.set_text("new memory");
        }
        let actions = state.save_bot_memory();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_MEMORY_UPDATE_METHOD
                    && params["expected"] == "rev-1"
                    && params["text"] == "new memory"
        ));
        state.on_rpc_result(BOT_MEMORY_UPDATE_METHOD, json!({"revision": "rev-2"}));
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert_eq!(modal.view, BotPane::Settings);
        assert_eq!(
            modal
                .memory
                .as_ref()
                .map(|(text, rev)| (text.as_str(), rev.as_str())),
            Some(("new memory", "rev-2"))
        );

        // Pause / resume and context reset.
        let actions = state.toggle_bot_pause();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, .. }] if method == BOT_PAUSE_METHOD
        ));
        state.on_rpc_result(BOT_PAUSE_METHOD, json!({"bot": bot_view_json("paused")}));
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.bot.as_ref().is_some_and(|b| b.state.is_paused())
        ));
        let actions = state.toggle_bot_pause();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, .. }] if method == BOT_RESUME_METHOD
        ));
        let actions =
            state.on_rpc_result(BOT_RESUME_METHOD, json!({"bot": bot_view_json("active")}));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, .. } if method == BOT_CONVERSATION_OPEN_METHOD
        )));

        state.open_bot_confirm_reset();
        let actions = state.confirm_bot_reset();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_CONTEXT_RESET_METHOD && params["workspaceId"] == "w1"
        ));
        let actions = state.on_rpc_result(
            BOT_CONTEXT_RESET_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 1, "nextSequence": 1
            }}),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, .. }] if method == BOT_HISTORY_GET_METHOD
        ));
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.turns.is_empty() && modal.view == BotPane::Chat
        ));

        // Remove flow confirms and clears the Bot.
        state.open_bot_settings();
        state.open_bot_confirm_remove();
        let actions = state.confirm_bot_remove();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, .. }] if method == BOT_REMOVE_METHOD
        ));
        state.on_rpc_result(BOT_REMOVE_METHOD, json!({"removed": true}));
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert!(modal.bot.is_none());
        assert_eq!(state.status_message, "Bot 已移除");
    }

    #[test]
    fn bot_model_editor_updates_existing_bot_and_preserves_mode_for_same_provider() {
        let mut state = bot_test_state();
        let cache_key = state.bot_catalog_cache_key(LOCAL_HOST_ID);
        state.bot_catalog_cache.providers.insert(
            cache_key.clone(),
            vec![ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            }],
        );
        state.bot_catalog_cache.models.entry(cache_key).or_default().insert(
            "codex".to_owned(),
            vec![ModelInfo {
                id: "gpt-5-mini".to_owned(),
                label: "GPT-5 mini".to_owned(),
                thinking_options: vec![],
            }],
        );
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions = state.open_bot_model_editor();
        assert!(
            !actions.iter().any(|action| matches!(
                action,
                Action::FetchProviders | Action::FetchModels { .. }
            )),
            "cached self-model editor must not refetch catalogs: {actions:?}"
        );
        let editor = state
            .active_bot()
            .unwrap()
            .editor
            .as_ref()
            .expect("editor");
        assert!(!editor.providers_loading);
        assert!(!editor.models_loading);
        assert_eq!(editor.providers.len(), 1);
        assert_eq!(editor.models.len(), 1);
        assert_eq!(editor.desired_model, "gpt-5-mini");
        let actions = state.bot_editor_submit();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_UPDATE_METHOD
                    && params["execution"]["provider"] == "codex"
                    && params["execution"]["model"] == "gpt-5-mini"
                    && params["execution"]["modeId"] == "auto"
                    && params["execution"]["thinking"] == "high"
        ));
        state.on_rpc_result(
            BOT_UPDATE_METHOD,
            json!({"bot": {
                "workspaceId": "w1",
                "execution": {"provider": "codex", "model": "gpt-5-mini", "modeId": "auto", "thinking": "high"},
                "builtinChannelId": "chan-1",
                "state": {"kind": "active"},
                "createdAt": "t"
            }}),
        );
        assert!(matches!(
            state.active_bot(),
            Some(modal)
                if modal.view == BotPane::Settings
                    && modal.bot.as_ref().unwrap().execution.model.as_deref() == Some("gpt-5-mini")
        ));
    }

    #[test]
    fn bot_self_model_editor_reuses_shared_catalog_cache() {
        let mut state = bot_test_state();
        let actions = state.open_bot_tab();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, .. }] if method == BOT_GET_METHOD
        ));
        let actions = state.on_rpc_result(BOT_GET_METHOD, json!({"bot": null}));
        assert!(matches!(actions.as_slice(), [Action::FetchProviders]));

        // Fresh open fetches providers, then selected + cross-provider models.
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
        ), "expected selected + prefetch, got {actions:?}");
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [
                {"id": "gpt-5.4", "label": "GPT-5.4"},
                {"id": "gpt-4o", "label": "GPT-4o"}
            ]}),
        );
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "opencode", "models": [
                {"id": "claude-x", "label": "Claude X"}
            ]}),
        );
        let cache_key = state.bot_catalog_cache_key(LOCAL_HOST_ID);
        assert_eq!(
            state.bot_catalog_cache.providers.get(&cache_key).map(Vec::len),
            Some(2)
        );
        let cached_models = state.bot_catalog_cache.models.get(&cache_key).unwrap();
        assert_eq!(cached_models["codex"].len(), 2);
        assert_eq!(cached_models["opencode"][0].id, "claude-x");

        // Reopening hits the shared catalog cache and sends no duplicate fetch.
        let actions = state.open_bot_model_editor();
        assert!(actions.is_empty(), "cache hit must not refetch: {actions:?}");
        let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
        assert!(!editor.providers_loading);
        assert!(!editor.models_loading);
        assert_eq!(editor.providers.len(), 2);
        assert_eq!(editor.desired_provider, "codex");
        assert_eq!(editor.models.len(), 2);
    }

    #[test]
    fn bot_self_model_search_applies_match_and_keeps_editor_on_save_failure() {
        let mut state = bot_test_state();
        let key = state.bot_catalog_cache_key(LOCAL_HOST_ID);
        state.bot_catalog_cache.providers.insert(
            key.clone(),
            vec![
                ProviderInfo {
                    provider: "codex".to_owned(),
                    available: true,
                    error: None,
                },
                ProviderInfo {
                    provider: "opencode".to_owned(),
                    available: true,
                    error: None,
                },
            ],
        );
        {
            let models = state.bot_catalog_cache.models.entry(key).or_default();
            models.insert(
                "codex".to_owned(),
                vec![ModelInfo {
                    id: "gpt-5.4".to_owned(),
                    label: "GPT-5.4".to_owned(),
                    thinking_options: vec![],
                }],
            );
            models.insert(
                "opencode".to_owned(),
                vec![ModelInfo {
                    id: "claude-x".to_owned(),
                    label: "Claude X".to_owned(),
                    thinking_options: vec![],
                }],
            );
        }
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions = state.open_bot_model_editor();
        assert!(actions.is_empty(), "cache hit: {actions:?}");

        // Search selects the matching provider/model from cache.
        state.bot_editor_focus_search();
        state.bot_editor_search_paste("CLAUDE");
        let actions = state.bot_editor_choose_search_match();
        assert!(actions.is_empty());
        let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
        assert_eq!(editor.field, BotEditorField::Model);
        assert_eq!(editor.desired_provider, "opencode");
        assert_eq!(editor.desired_model, "claude-x");
        assert!(editor.search_filter.is_empty());
        assert_eq!(editor.models[0].id, "claude-x");

        // Save failure keeps the editor open with its edited selection.
        let actions = state.bot_editor_submit();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, .. }] if method == BOT_UPDATE_METHOD
        ));
        state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_UPDATE_METHOD.to_owned(),
            request_id: None,
            code: "invalid_message".to_owned(),
            message: "denied".to_owned(),
        });
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.view, BotPane::Setup);
        assert!(!modal.pending);
        assert!(modal.error.is_some());
        let editor = modal.editor.as_ref().expect("editor kept");
        assert_eq!(editor.desired_provider, "opencode");
        assert_eq!(editor.desired_model, "claude-x");

        // Retry succeeds and returns to Settings with the new model.
        let actions = state.bot_editor_submit();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_UPDATE_METHOD
                    && params["execution"]["provider"] == "opencode"
                    && params["execution"]["model"] == "claude-x"
        ));
        state.on_rpc_result(
            BOT_UPDATE_METHOD,
            json!({"bot": {
                "workspaceId": "w1",
                "execution": {"provider": "opencode", "model": "claude-x", "modeId": null, "thinking": null},
                "builtinChannelId": "chan-1",
                "state": {"kind": "active"},
                "createdAt": "t"
            }}),
        );
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.view, BotPane::Settings);
        assert_eq!(
            modal.bot.as_ref().unwrap().execution.model.as_deref(),
            Some("claude-x")
        );
    }

    #[test]
    fn bot_directory_queries_all_hosts_lists_bots_and_opens_selected() {
        let mut state = bot_test_state();
        state.workspaces.push(Workspace {
            id: "w2".to_owned(),
            name: "remote-workspace".to_owned(),
            host_id: "node-1".to_owned(),
            workspace_directory: "/tmp/remote".to_owned(),
            ..Default::default()
        });
        state.workspaces.push(Workspace {
            id: "w3".to_owned(),
            name: "empty-workspace".to_owned(),
            workspace_directory: "/tmp/empty".to_owned(),
            ..Default::default()
        });
        state.hosts.push(HostInfo {
            id: "node-1".to_owned(),
            label: "Remote".to_owned(),
            server_id: "srv-remote".to_owned(),
        });
        state.host_capabilities.insert(
            "node-1".to_owned(),
            crate::bot::BOT_CORE_CAPABILITIES
                .iter()
                .map(|method| (*method).to_owned())
                .collect(),
        );

        let actions = state.open_bot_directory();
        assert_eq!(
            actions.len(),
            2,
            "one in-flight request per host: {actions:?}"
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, params }
                if method == BOT_GET_METHOD && params["workspaceId"] == "w1"
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::RequestTo { host_id, method, params }
                if host_id == "node-1" && method == BOT_GET_METHOD && params["workspaceId"] == "w2"
        )));
        assert!(
            state.modal.is_none(),
            "bot directory lives in sidebar, not modal"
        );
        assert!(matches!(&state.bot_directory, Some(dir) if dir.loading));
        assert!(state.sidebar_visible);
        assert_eq!(state.focus, Focus::Sidebar);

        // Local active bot response queues the next local workspace.
        let actions = state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_GET_METHOD && params["workspaceId"] == "w3"
        ));
        // Remote paused bot response.
        let actions = state.on_rpc_result_for_host(
            BOT_GET_METHOD,
            json!({"bot": {
                "workspaceId": "w2",
                "execution": {"provider": "opencode", "model": "m1", "modeId": null, "thinking": null},
                "builtinChannelId": "chan-2",
                "state": {"kind": "paused", "reason": "user"},
                "createdAt": "t"
            }}),
            "node-1",
        );
        assert!(actions.is_empty());
        // Empty workspace response finishes loading.
        let actions = state.on_rpc_result(BOT_GET_METHOD, json!({"bot": null}));
        assert!(actions.is_empty());
        let Some(dir) = &state.bot_directory else {
            panic!("directory state");
        };
        assert!(dir.loaded && !dir.loading);
        assert_eq!(dir.rows.len(), 2);
        assert_eq!(dir.rows[0].workspace_id, "w1");
        assert_eq!(dir.rows[0].host_label, "Local");
        assert_eq!(dir.rows[1].workspace_id, "w2");
        assert_eq!(dir.rows[1].host_label, "Remote");
        assert_eq!(dir.rows[1].workspace_title, "remote-workspace");
        assert!(dir.rows[1].bot.state.is_paused());

        state.move_bot_directory_selection(1);
        let actions = state.open_selected_bot_directory_entry();
        assert!(
            state.is_bot_directory_open(),
            "opening a bot keeps the left directory open"
        );
        assert!(matches!(state.active_bot(), Some(modal) if modal.workspace_id == "w2"));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::RequestTo { host_id, method, params }
                if host_id == "node-1" && method == BOT_GET_METHOD && params["workspaceId"] == "w2"
        )));

        // Bot Tab RPC responses still reach the active Bot tab while the sidebar directory is open.
        let _ = state.on_rpc_result_for_host(
            BOT_GET_METHOD,
            json!({"bot": {
                "workspaceId": "w2",
                "execution": {"provider": "opencode", "model": "m1", "modeId": null, "thinking": null},
                "builtinChannelId": "chan-2",
                "state": {"kind": "paused", "reason": "user"},
                "createdAt": "t"
            }}),
            "node-1",
        );
        assert!(matches!(state.active_bot(), Some(modal) if modal.loaded && modal.bot.is_some()));

        // Toggle closes the directory and restores workspaces sidebar.
        assert!(state.toggle_bot_directory().is_empty());
        assert!(!state.is_bot_directory_open());
    }
    #[test]
    fn bot_tab_is_preserved_per_workspace_and_routes_responses_after_switching() {
        let mut state = bot_test_state();
        state.workspaces.push(Workspace {
            id: "w2".to_owned(),
            workspace_directory: "/tmp/w2".to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());

        let actions = state.open_bot_tab();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_GET_METHOD && params["workspaceId"] == "w1"
        ));
        assert!(state.is_bot_tab_active());
        assert!(state.has_bot_tab("w1"));
        assert_eq!(state.focus, Focus::Timeline);
        assert_eq!(state.mode, InputMode::Normal);

        // Switch workspace while the GET is in flight: the response still lands
        // in w1's Bot tab instead of being dropped.
        state.select_workspace("w2".to_owned());
        assert!(!state.is_bot_tab_active());
        assert!(state.has_bot_tab("w1"));
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        assert!(state.active_bot().is_none());
        let w1 = state.bot_tabs.get("w1").expect("w1 bot tab");
        assert!(w1.loaded);
        assert!(w1.bot.is_some());
        state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "peer": "owner",
                "sender": "owner", "generation": 0, "nextSequence": 1
            }}),
        );
        assert_eq!(
            state
                .bot_tabs
                .get("w1")
                .and_then(|modal| modal.conversation.as_ref())
                .map(|conversation| conversation.id.as_str()),
            Some("conv-1")
        );

        // Mutate local Bot tab state, leave, and reopen with `b`: the tab is
        // reused (singleton) and chat/scroll/draft state is preserved.
        state.select_workspace("w1".to_owned());
        let actions = state.open_bot_tab();
        assert!(
            actions.is_empty(),
            "already loaded Bot tab should just activate"
        );
        assert!(state.is_bot_tab_active());
        {
            let modal = state.bot_tabs.get_mut("w1").unwrap();
            modal.scroll = 7;
            modal.follow = false;
        }
        state.composer.set_text("draft message");
        state.mode = InputMode::Insert;
        state.select_workspace("w2".to_owned());
        assert!(!state.is_bot_tab_active());
        state.select_workspace("w1".to_owned());
        assert!(!state.is_bot_tab_active());
        let actions = state.open_bot_tab();
        assert!(
            actions.is_empty(),
            "already loaded Bot tab should just activate"
        );
        assert!(state.is_bot_tab_active());
        let modal = state.active_bot().expect("active bot");
        assert_eq!(state.composer.text(), "draft message");
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(modal.scroll, 7);
        assert!(!modal.follow);
        assert_eq!(state.bot_tabs.len(), 1);
        assert!(state.open_bot_tab().is_empty());
        assert_eq!(state.bot_tabs.len(), 1);
    }

    #[test]
    fn bot_tab_navigation_includes_bot_tab_and_close_is_view_only() {
        let mut state = bot_test_state();
        for id in ["a1", "a2"] {
            state.agents.push(AgentSnapshot {
                id: id.to_owned(),
                workspace_id: Some("w1".to_owned()),
                status: "idle".to_owned(),
                ..Default::default()
            });
        }
        state.select_agent("a1".to_owned());
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        assert!(state.is_bot_tab_active());

        // From Bot (last tab), l wraps to the first Agent tab; h wraps back.
        state.move_agent_tab(1);
        assert!(!state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        state.move_agent_tab(-1);
        assert!(state.is_bot_tab_active());

        // Numeric selection covers Agent tabs then the Bot tab.
        state.select_agent_tab_index(0);
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        assert!(!state.is_bot_tab_active());
        state.select_agent_tab_index(1);
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        state.select_agent_tab_index(2);
        assert!(state.is_bot_tab_active());

        // Closing the Bot tab returns to a workspace Agent tab and never
        // sends bot.remove.request.
        let actions = state.close_bot_tab();
        assert!(
            !actions.iter().any(|action| matches!(
                action,
                Action::Request { method, .. }
                    | Action::RequestTo { method, .. }
                    if method == BOT_REMOVE_METHOD
            )),
            "closing Bot tab must not remove the Bot itself: {actions:?}"
        );
        assert!(!state.has_bot_tab("w1"));
        assert!(!state.is_bot_tab_active());
        assert!(state.selected_agent.is_some());
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(state.focus, Focus::Timeline);

        // Workspace switch clears the active Bot view, but the Bot tab remains
        // available in the target workspace's tab bar.
        state.open_bot_tab();
        assert!(state.is_bot_tab_active());
        state.select_agent("a2".to_owned());
        assert!(!state.is_bot_tab_active());
        assert!(state.has_bot_tab("w1"));
        state.open_bot_tab();
        assert!(state.is_bot_tab_active());
        state.select_workspace("w1".to_owned());
        assert!(!state.is_bot_tab_active());
        assert!(state.has_bot_tab("w1"));
    }

    fn bot_turn_json(generation: u64, status: &str) -> Value {
        json!({
            "id": "turn-1",
            "conversationId": "conv-1",
            "sequence": 1,
            "generation": generation,
            "status": status,
            "createdAt": "2026-12-20T10:00:00Z"
        })
    }

    #[test]
    fn bot_tab_lists_hidden_session_as_subagent_and_opens_it_without_archive() {
        let mut state = bot_test_state();
        state.agents.push(AgentSnapshot {
            id: "root".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            title: Some("root".to_owned()),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "root-child".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            parent_agent_id: Some("root".to_owned()),
            status: "idle".to_owned(),
            title: Some("root-child-task".to_owned()),
            ..Default::default()
        });
        state.select_agent("root".to_owned());
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        let actions = state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "peer": "owner",
                "sender": "owner", "generation": 0, "nextSequence": 1,
                "sessionAgentId": "bot-session"
            }}),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, .. }] if method == BOT_HISTORY_GET_METHOD
        ));
        assert_eq!(
            state
                .bot_tabs
                .get("w1")
                .and_then(|modal| modal.conversation.as_ref())
                .and_then(|conversation| conversation.session_agent_id.as_deref()),
            Some("bot-session")
        );
        let bot_tab = bot_tab_id("w1");
        assert_eq!(
            state.subagent_parent_id().as_deref(),
            Some(bot_tab.as_str())
        );

        // The daemon excludes the hidden Bot session from agent.list.request,
        // and before a started turn it has no snapshot or subagent row yet.
        let tab_ids = |state: &AppState| -> Vec<String> {
            state
                .current_workspace_tabs()
                .into_iter()
                .map(|agent| agent.id.clone())
                .collect()
        };
        assert_eq!(tab_ids(&state), ["root", bot_tab.as_str()]);
        assert!(state.current_subagents().is_empty());
        assert!(state.open_subagents_picker().is_empty());
        assert_eq!(state.status_message, "No subagents for current agent");

        // History for the current generation proves the hidden session exists.
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [bot_turn_json(0, "running")]}),
        );
        let current: Vec<String> = state
            .current_subagents()
            .into_iter()
            .map(|agent| agent.id.clone())
            .collect();
        assert_eq!(current, ["bot-session"]);
        let snapshot = state.synthetic_agents.get("bot-session").unwrap();
        assert_eq!(snapshot.status, "running");
        assert_eq!(snapshot.provider, "codex");
        assert_eq!(snapshot.display_title(), "Bot session");
        assert_eq!(snapshot.parent_agent_id.as_deref(), Some(bot_tab.as_str()));
        assert_eq!(tab_ids(&state), ["root", bot_tab.as_str()]);

        // Same picker as an Agent Tab, listing the hidden session itself.
        assert!(state.open_subagents_picker().is_empty());
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(matches!(
                    &picker.kind,
                    PickerKind::Subagent { parent_agent_id } if *parent_agent_id == bot_tab
                ));
                assert_eq!(picker.title, "Subagents (1)");
                assert_eq!(picker.options[0].id, "bot-session");
                assert!(picker.options[0].label.contains("Bot session"));
                assert!(picker.options[0].label.contains("[running · codex]"));
            }
            other => panic!("expected subagent picker, got {other:?}"),
        }
        state.confirm_picker_selection();
        assert!(state.open_subagent_tabs.contains("bot-session"));
        assert_eq!(state.selected_agent.as_deref(), Some("bot-session"));
        assert!(!state.is_bot_tab_active());
        assert_eq!(state.focus, Focus::Timeline);
        assert!(tab_ids(&state).contains(&"bot-session".to_owned()));
        assert!(tab_ids(&state).contains(&bot_tab));

        // Directory refresh excludes the hidden session, but the opened tab and
        // selection survive because the snapshot is tracked separately.
        state.on_rpc_result(
            "agent.list.request",
            json!({"entries": [
                {"agent": {"id": "root", "provider": "codex", "workspaceId": "w1", "status": "idle"}},
                {"agent": {"id": "root-child", "provider": "codex", "workspaceId": "w1",
                    "parentAgentId": "root", "status": "idle"}}
            ]}),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("bot-session"));
        assert!(state.open_subagent_tabs.contains("bot-session"));
        assert!(!state.agents.iter().any(|agent| agent.id == "bot-session"));

        // Timeline responses carrying the hidden snapshot must not inject it into
        // the public Agent list.
        state.on_rpc_result(
            "agent.timeline.get.request",
            json!({
                "agentId": "bot-session",
                "agent": {"id": "bot-session", "provider": "codex", "workspaceId": "w1", "status": "running"},
                "entries": []
            }),
        );
        assert!(!state.agents.iter().any(|agent| agent.id == "bot-session"));

        // Closing the hidden session tab is layout-only and returns to the Bot Tab.
        let actions = state.close_agent_tab("bot-session".to_owned());
        assert!(
            !actions
                .iter()
                .any(|action| matches!(action, Action::ArchiveAgent { .. }))
        );
        assert!(!state.open_subagent_tabs.contains("bot-session"));
        assert!(state.is_bot_tab_active());
        assert_eq!(state.selected_workspace.as_deref(), Some("w1"));

        // Switching back to a normal Agent Tab uses that Agent as the subagent parent.
        state.select_agent("root".to_owned());
        assert_eq!(state.subagent_parent_id().as_deref(), Some("root"));
        state.open_subagents_picker();
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(matches!(
                    &picker.kind,
                    PickerKind::Subagent { parent_agent_id } if parent_agent_id == "root"
                ));
                assert_eq!(picker.options[0].id, "root-child");
            }
            other => panic!("expected root subagent picker, got {other:?}"),
        }
        state.modal = None;
    }

    #[test]
    fn bot_session_subagent_waits_for_started_turn_of_current_generation() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 0,
                "sessionAgentId": "bot-session"
            }}),
        );
        // A queued receipt has not created/started the hidden session yet.
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [bot_turn_json(0, "queued")]}),
        );
        assert!(state.current_subagents().is_empty());
        assert!(!state.synthetic_agents.contains_key("bot-session"));

        // Once the turn starts running the row appears and reports running.
        state.on_rpc_result(
            BOT_TURN_GET_METHOD,
            json!({"turn": {
                "id": "turn-1", "conversationId": "conv-1", "sequence": 1,
                "generation": 0, "status": "running", "createdAt": "2026-12-20T10:00:00Z"
            }}),
        );
        let snapshot = state
            .synthetic_agents
            .get("bot-session")
            .expect("running snapshot");
        assert_eq!(snapshot.status, "running");
        assert_eq!(state.current_subagents().len(), 1);

        // Completing the turn keeps the row visible but idle.
        state.on_rpc_result(
            BOT_TURN_GET_METHOD,
            json!({"turn": {
                "id": "turn-1", "conversationId": "conv-1", "sequence": 1,
                "generation": 0, "status": "completed", "createdAt": "2026-12-20T10:00:00Z"
            }}),
        );
        assert_eq!(
            state.synthetic_agents.get("bot-session").unwrap().status,
            "idle"
        );
        // A turn from another generation does not prove the new session exists.
        state.on_rpc_result(
            BOT_CONVERSATION_RESET_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 1,
                "sessionAgentId": "session-new"
            }}),
        );
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [
                {"id": "turn-old", "generation": 0, "status": "completed"},
                {"id": "turn-new", "generation": 1, "status": "queued"}
            ]}),
        );
        assert!(state.current_subagents().is_empty());
        assert!(!state.synthetic_agents.contains_key("session-new"));
    }

    #[test]
    fn bot_session_change_retires_old_subagent_tabs_and_tracks_new_session() {
        let mut state = bot_test_state();
        state.agents.push(AgentSnapshot {
            id: "root".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            title: Some("root".to_owned()),
            ..Default::default()
        });
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 0,
                "sessionAgentId": "session-old"
            }}),
        );
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [bot_turn_json(0, "completed")]}),
        );
        state.open_subagents_picker();
        state.confirm_picker_selection();
        assert!(state.open_subagent_tabs.contains("session-old"));
        assert_eq!(state.selected_agent.as_deref(), Some("session-old"));
        state.select_bot_tab();

        // Reset rotates the hidden session: the old session tab is retired and
        // the picker follows the new session only after its first started turn.
        state.open_bot_confirm_reset();
        state.confirm_bot_reset();
        state.on_rpc_result(
            BOT_CONTEXT_RESET_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 1,
                "sessionAgentId": "session-new"
            }}),
        );
        assert!(!state.open_subagent_tabs.contains("session-old"));
        assert!(!state.synthetic_agents.contains_key("session-old"));
        assert!(!state.synthetic_agents.contains_key("session-new"));
        let bot_tab = bot_tab_id("w1");
        assert_eq!(
            state.subagent_parent_id().as_deref(),
            Some(bot_tab.as_str())
        );
        state.open_subagents_picker();
        assert!(!matches!(state.modal, Some(Modal::Picker(_))));
        assert_eq!(state.status_message, "No subagents for current agent");

        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [{
                "id": "turn-2", "conversationId": "conv-1", "sequence": 1,
                "generation": 1, "status": "idle", "createdAt": "2026-12-20T11:00:00Z"
            }]}),
        );
        state.open_subagents_picker();
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert_eq!(picker.title, "Subagents (1)");
                assert_eq!(picker.options[0].id, "session-new");
            }
            other => panic!("expected new session subagent picker, got {other:?}"),
        }
    }

    #[test]
    fn bot_created_subagent_stays_hidden_until_picked_but_opens_on_demand() {
        let mut state = bot_test_state();
        state.agents.push(AgentSnapshot {
            id: "root".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            title: Some("root".to_owned()),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "bot-child".to_owned(),
            provider: "codex".to_owned(),
            cwd: "/tmp/bot-child-worktree".to_owned(),
            parent_agent_id: Some("bot-session".to_owned()),
            status: "running".to_owned(),
            title: Some("bot-child-task".to_owned()),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "bot-same-child".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            parent_agent_id: Some("bot-session".to_owned()),
            status: "idle".to_owned(),
            title: Some("bot-same-child".to_owned()),
            ..Default::default()
        });
        state.select_agent("root".to_owned());
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 0,
                "sessionAgentId": "bot-session"
            }}),
        );
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [bot_turn_json(0, "running")]}),
        );
        let bot_tab = bot_tab_id("w1");
        let tab_ids = |state: &AppState| -> Vec<String> {
            state
                .current_workspace_tabs()
                .into_iter()
                .map(|agent| agent.id.clone())
                .collect()
        };
        assert_eq!(tab_ids(&state), ["root", bot_tab.as_str()]);
        assert!(
            state.tab_agents_in_workspace(OTHER_WORKSPACE_ID).is_empty(),
            "Bot-created subagent in an unresolved workspace must not create a tab"
        );

        // Picking the hidden Bot session opens its tab on demand.
        state.open_subagents_picker();
        state.confirm_picker_selection();
        assert!(state.open_subagent_tabs.contains("bot-session"));
        assert_eq!(state.selected_agent.as_deref(), Some("bot-session"));
        assert_eq!(state.subagent_parent_id().as_deref(), Some("bot-session"));

        // Its native Bot-created children are listed and open only on demand.
        state.open_subagents_picker();
        let bot_child_idx = match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert_eq!(picker.title, "Subagents (2)");
                picker
                    .options
                    .iter()
                    .position(|option| option.id == "bot-child")
                    .expect("bot-child in picker")
            }
            other => panic!("expected Bot session subagent picker, got {other:?}"),
        };
        if let Some(Modal::Picker(picker)) = &mut state.modal {
            picker.selected_idx = bot_child_idx;
        }
        state.confirm_picker_selection();
        assert!(state.open_subagent_tabs.contains("bot-child"));
        assert_eq!(state.selected_agent.as_deref(), Some("bot-child"));
        let child_workspace = state.selected_workspace.clone().unwrap();
        let child_tabs: Vec<String> = state
            .tab_agents_in_workspace(&child_workspace)
            .into_iter()
            .map(|agent| agent.id.clone())
            .collect();
        assert_eq!(child_tabs, ["bot-child"]);
    }

    #[test]
    fn bot_dispatched_tasks_do_not_auto_open_tabs_and_open_on_demand() {
        let mut state = bot_test_state();
        state.workspaces.push(Workspace {
            id: "w2".to_owned(),
            name: "worktree-2".to_owned(),
            workspace_directory: "/tmp/w2".to_owned(),
            status: "done".to_owned(),
            ..Default::default()
        });
        let tab_ids = |state: &AppState, ws_id: &str| -> Vec<String> {
            state
                .tab_agents_in_workspace(ws_id)
                .into_iter()
                .map(|agent| agent.id)
                .collect()
        };

        // 1. Initial agent.list containing ONLY Bot-dispatched tasks (real payload:
        // no parentAgentId, daemon-reserved ait.bot.* labels) must not auto-open or
        // auto-select any tab.
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [
                    {
                        "id": "bot-task-1",
                        "title": "Bot dispatched task 1",
                        "provider": "antigravity",
                        "cwd": "/tmp/w1",
                        "workspaceId": "w1",
                        "status": "running",
                        "labels": {
                            "ait.bot.scope": "w1",
                            "ait.bot.conversation": "conv-1",
                            "ait.bot.ticket": "ticket-1"
                        },
                        "updatedAt": "2026-12-21T06:13:10Z"
                    },
                    {
                        "id": "bot-task-wt",
                        "title": "Bot worktree task",
                        "provider": "antigravity",
                        "cwd": "/tmp/w2",
                        "workspaceId": "w2",
                        "status": "idle",
                        "labels": {
                            "ait.bot.scope": "w1",
                            "ait.bot.conversation": "conv-1",
                            "ait.bot.ticket": "ticket-2"
                        },
                        "updatedAt": "2026-12-21T06:12:00Z"
                    }
                ]
            }),
        );
        assert!(tab_ids(&state, "w1").is_empty());
        assert!(tab_ids(&state, "w2").is_empty());
        assert_eq!(state.selected_agent, None);
        state.select_workspace("w1".to_owned());
        assert_eq!(state.selected_agent, None);

        // 2. Subsequent agent.update for a new Bot-dispatched task must also stay
        // hidden and not auto-select, even when selected_agent is None.
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": "bot-task-2",
                    "title": "Bot dispatched task 2",
                    "provider": "codex",
                    "cwd": "/tmp/w1",
                    "workspaceId": "w1",
                    "status": "running",
                    "labels": {
                        "ait.bot.scope": "w1",
                        "ait.bot.ticket": "ticket-3"
                    },
                    "pendingPermissions": [{
                        "id": "perm-bot-2",
                        "provider": "codex",
                        "name": "bash",
                        "kind": "tool"
                    }],
                    "updatedAt": "2026-12-21T06:14:00Z"
                }
            }),
        );
        assert!(tab_ids(&state, "w1").is_empty());
        assert_eq!(state.selected_agent, None);

        // 3. Normal user-created agent arriving via agent.update still opens and selects.
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": "user-root",
                    "title": "User root agent",
                    "provider": "antigravity",
                    "cwd": "/tmp/w1",
                    "workspaceId": "w1",
                    "status": "idle",
                    "labels": {},
                    "updatedAt": "2026-12-21T06:10:00Z"
                }
            }),
        );
        assert_eq!(tab_ids(&state, "w1"), ["user-root"]);
        assert_eq!(state.selected_agent.as_deref(), Some("user-root"));

        // 4. Bot Tab lists Bot-dispatched tasks in its Subagents picker (c key),
        // and explicitly opening one shows its tab and survives agent.list refreshes.
        state.open_bot_tab();
        let bot_tab = bot_tab_id("w1");
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        state.open_subagents_picker();
        let task1_idx = match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert_eq!(picker.title, "Subagents (3)");
                picker
                    .options
                    .iter()
                    .position(|option| option.id == "bot-task-1")
                    .expect("bot-task-1 in Bot picker")
            }
            other => panic!("expected Bot subagent picker, got {other:?}"),
        };
        if let Some(Modal::Picker(picker)) = &mut state.modal {
            picker.selected_idx = task1_idx;
        }
        state.confirm_picker_selection();
        assert!(state.open_subagent_tabs.contains("bot-task-1"));
        assert_eq!(state.selected_agent.as_deref(), Some("bot-task-1"));
        assert!(tab_ids(&state, "w1").contains(&"bot-task-1".to_owned()));

        // Refreshing agent.list keeps the explicitly opened Bot task tab and keeps
        // unopened Bot tasks hidden.
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [
                    {
                        "id": "user-root",
                        "title": "User root agent",
                        "provider": "antigravity",
                        "cwd": "/tmp/w1",
                        "workspaceId": "w1",
                        "status": "idle",
                        "labels": {}
                    },
                    {
                        "id": "bot-task-1",
                        "title": "Bot dispatched task 1",
                        "provider": "antigravity",
                        "cwd": "/tmp/w1",
                        "workspaceId": "w1",
                        "status": "running",
                        "labels": {
                            "ait.bot.scope": "w1",
                            "ait.bot.ticket": "ticket-1"
                        }
                    },
                    {
                        "id": "bot-task-2",
                        "title": "Bot dispatched task 2",
                        "provider": "codex",
                        "cwd": "/tmp/w1",
                        "workspaceId": "w1",
                        "status": "running",
                        "labels": {
                            "ait.bot.scope": "w1",
                            "ait.bot.ticket": "ticket-3"
                        },
                        "pendingPermissions": [{
                            "id": "perm-bot-2",
                            "provider": "codex",
                            "name": "bash",
                            "kind": "tool"
                        }]
                    }
                ]
            }),
        );
        let tabs_after_refresh = tab_ids(&state, "w1");
        assert!(tabs_after_refresh.contains(&"user-root".to_owned()));
        assert!(tabs_after_refresh.contains(&"bot-task-1".to_owned()));
        assert!(tabs_after_refresh.contains(&bot_tab));
        assert!(!tabs_after_refresh.contains(&"bot-task-2".to_owned()));
        assert_eq!(state.selected_agent.as_deref(), Some("bot-task-1"));

        // 5. Closing an explicitly opened Bot task tab only closes the view (no
        // ArchiveAgent) and returns focus to its Bot tab.
        let close_actions = state.close_agent_tab("bot-task-1".to_owned());
        assert!(
            !close_actions
                .iter()
                .any(|action| matches!(action, Action::ArchiveAgent { .. })),
            "closing a Bot task tab must not archive the agent"
        );
        assert!(!state.open_subagent_tabs.contains("bot-task-1"));
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));

        // 6. Explicit pending-approval jump opens a hidden Bot task tab on demand.
        state.select_next_pending();
        assert_eq!(state.selected_agent.as_deref(), Some("bot-task-2"));
        assert!(state.open_subagent_tabs.contains("bot-task-2"));
        assert!(tab_ids(&state, "w1").contains(&"bot-task-2".to_owned()));
    }

    #[test]
    fn bot_tab_shares_agent_tab_selection_composer_and_quick_reply() {
        let mut state = bot_test_state();
        state.agents.push(AgentSnapshot {
            id: "root".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            title: Some("root".to_owned()),
            ..Default::default()
        });
        state.select_agent("root".to_owned());
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 0,
                "sessionAgentId": "bot-session"
            }}),
        );
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [bot_turn_json(0, "completed")]}),
        );

        // The Bot tab is a normal selected AgentSnapshot-backed tab.
        let bot_tab = bot_tab_id("w1");
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        let tabs: Vec<String> = state
            .current_workspace_tabs()
            .into_iter()
            .map(|agent| agent.id)
            .collect();
        assert_eq!(tabs, ["root", bot_tab.as_str()]);
        let current = state.current_agent().expect("synthetic Bot agent");
        assert_eq!(current.id, bot_tab);
        assert_eq!(current.provider, "codex");
        assert_eq!(current.model.as_deref(), Some("gpt-5"));
        assert_eq!(current.status, "idle");
        assert_eq!(
            state
                .current_subagents()
                .into_iter()
                .map(|agent| agent.id.as_str())
                .collect::<Vec<_>>(),
            ["bot-session"]
        );

        // y / d use the unified quick-reply path and send Bot messages without
        // touching the shared composer draft.
        state.composer.set_text("draft keeps");
        let actions = state.quick_reply_current(true);
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_MESSAGE_SEND_METHOD
                    && params["workspaceId"] == "w1"
                    && params["conversationId"] == "conv-1"
                    && params["text"] == "yes, continue"
        ));
        assert_eq!(state.composer.text(), "draft keeps");
        state.on_rpc_result(BOT_MESSAGE_SEND_METHOD, json!({"accepted": true}));
        let actions = state.quick_reply_current(false);
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_MESSAGE_SEND_METHOD && params["text"] == "no, deny"
        ));
        assert_eq!(state.composer.text(), "draft keeps");
        state.on_rpc_result(BOT_MESSAGE_SEND_METHOD, json!({"accepted": true}));

        // Sending uses the same live composer/draft storage as Agent tabs.
        state.composer.set_text("next task");
        let actions = state.send_current_composer();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_MESSAGE_SEND_METHOD && params["text"] == "next task"
        ));
        assert!(state.composer.is_empty());

        // Tab reordering includes the Bot tab through the shared operation.
        state.move_current_tab(-1);
        let tabs: Vec<String> = state
            .current_workspace_tabs()
            .into_iter()
            .map(|agent| agent.id)
            .collect();
        assert_eq!(tabs, [bot_tab.as_str(), "root"]);
    }

    #[test]
    fn archive_or_host_removal_cleans_up_bot_tabs() {
        let mut state = bot_test_state();
        state.workspaces.push(Workspace {
            id: "w2".to_owned(),
            name: "remote".to_owned(),
            host_id: "node-1".to_owned(),
            workspace_directory: "/tmp/remote".to_owned(),
            ..Default::default()
        });
        state.host_capabilities.insert(
            "node-1".to_owned(),
            crate::bot::BOT_CORE_CAPABILITIES
                .iter()
                .map(|method| (*method).to_owned())
                .collect(),
        );
        state.open_bot_tab();
        assert!(state.has_bot_tab("w1"));
        state.remove_host_records("node-1");
        assert!(state.has_bot_tab("w1"));
        assert!(state.is_bot_tab_active());

        state.select_workspace("w1".to_owned());
        state.open_bot_tab();
        let actions = state.remove_workspace_and_reselect("w1");
        assert!(!state.has_bot_tab("w1"));
        assert!(!state.is_bot_tab_active());
        assert!(actions.is_empty() || !state.is_bot_tab_active());
    }

    fn draft_test_state() -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![
            Workspace {
                id: "w1".to_owned(),
                workspace_directory: "/tmp/w1".to_owned(),
                ..Default::default()
            },
            Workspace {
                id: "w2".to_owned(),
                workspace_directory: "/tmp/w2".to_owned(),
                ..Default::default()
            },
        ];
        state.agents = vec![
            AgentSnapshot {
                id: "a1".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w1".to_owned()),
                status: "idle".to_owned(),
                ..Default::default()
            },
            AgentSnapshot {
                id: "a2".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w1".to_owned()),
                status: "idle".to_owned(),
                ..Default::default()
            },
            AgentSnapshot {
                id: "a3".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w2".to_owned()),
                status: "idle".to_owned(),
                ..Default::default()
            },
        ];
        state
    }

    #[test]
    fn unsent_drafts_are_kept_per_agent_across_tabs() {
        let mut state = draft_test_state();
        state.select_agent("a1".to_owned());
        state.composer.set_text("draft for a1");

        // 切到另一个 Tab 不应看到 a1 的草稿。
        state.move_agent_tab(1);
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        assert!(state.composer.is_empty());
        state.composer.set_text("draft for a2");

        // 切回来各自恢复，互不串台。
        state.select_agent("a1".to_owned());
        assert_eq!(state.composer.text(), "draft for a1");
        state.select_agent("a2".to_owned());
        assert_eq!(state.composer.text(), "draft for a2");

        // 跨 Workspace 切换也保持各自的草稿。
        state.select_workspace("w2".to_owned());
        assert_eq!(state.selected_agent.as_deref(), Some("a3"));
        assert!(state.composer.is_empty());
        state.composer.set_text("draft for a3");
        state.select_workspace("w1".to_owned());
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        assert_eq!(state.composer.text(), "draft for a2");
        state.select_agent("a1".to_owned());
        assert_eq!(state.composer.text(), "draft for a1");
        state.select_agent("a3".to_owned());
        assert_eq!(state.composer.text(), "draft for a3");
    }

    #[test]
    fn draft_attachments_follow_agent_and_are_removed_with_agent() {
        let dir = std::env::temp_dir().join(format!("ait-tui-draft-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("note.txt");
        std::fs::write(&path, b"note").unwrap();

        let mut state = draft_test_state();
        state.select_agent("a1".to_owned());
        state.composer.set_text("with file");
        state.draft_attachments.push(DraftAttachment {
            path: path.clone(),
            file_name: "note.txt".to_owned(),
            mime_type: "text/plain".to_owned(),
            size: 4,
        });

        state.select_agent("a2".to_owned());
        assert!(state.draft_attachments.is_empty());
        assert!(path.exists());
        state.select_agent("a1".to_owned());
        assert_eq!(state.draft_attachments.len(), 1);
        assert_eq!(state.composer.text(), "with file");

        // 归档当前 Agent：草稿附件文件也随之清理，不会恢复到别人身上。
        state.select_agent("a2".to_owned());
        state.on_event("agent.update", &json!({"kind": "remove", "agentId": "a1"}));
        assert!(!path.exists(), "attachment removed with its agent draft");
        assert!(!state.agent_drafts.contains_key("a1"));
        assert!(!state.agents.iter().any(|agent| agent.id == "a1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_upload_restores_draft_to_original_agent_after_tab_switch() {
        let dir = std::env::temp_dir().join(format!("ait-tui-draft-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("log.txt");
        std::fs::write(&path, b"hello log").unwrap();

        let mut state = draft_test_state();
        state.select_agent("a1".to_owned());
        state.composer.set_text("看日志");
        state.draft_attachments.push(DraftAttachment {
            path: path.clone(),
            file_name: "log.txt".to_owned(),
            mime_type: "text/plain".to_owned(),
            size: 9,
        });

        let actions = state.send_current_composer();
        assert!(matches!(actions.as_slice(), [Action::UploadFile { .. }]));
        assert!(state.pending_send.is_some());

        // 上传期间切到另一个 Tab 并输入新草稿。
        state.select_agent("a2".to_owned());
        state.composer.set_text("draft for a2");

        state.on_rpc_result_for_host(
            FILE_UPLOAD_METHOD,
            json!({"file": null, "error": "boom"}),
            LOCAL_HOST_ID,
        );
        assert_eq!(state.composer.text(), "draft for a2");
        assert!(state.draft_attachments.is_empty());

        // 回到 a1：恢复失败的消息和附件。
        state.select_agent("a1".to_owned());
        assert_eq!(state.composer.text(), "看日志");
        assert_eq!(state.draft_attachments.len(), 1);
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_agent_provider_and_model_lists_cache_and_background_refresh() {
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

        // 首次打开：无缓存，先进入加载态并请求 provider 列表。
        let actions = state.open_new_agent_modal();
        assert!(matches!(actions.as_slice(), [Action::FetchProviders]));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert!(modal.providers_loading);
        assert!(modal.providers.is_empty());
        assert!(modal.models.is_empty());
        assert!(modal.models_loading);

        // provider 响应写入缓存，并为全部可用 provider 后台刷新模型。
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
        assert_eq!(
            state
                .provider_list_cache
                .as_ref()
                .map(|providers| providers.len()),
            Some(2)
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert!(!modal.providers_loading);
        assert_eq!(modal.providers.len(), 2);

        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [
                {"id": "gpt-5", "label": "GPT-5"},
                {"id": "gpt-4", "label": "GPT-4"}
            ]}),
        );
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "opencode", "models": [{"id": "m1", "label": "M1"}]}),
        );
        assert_eq!(
            state
                .provider_models_cache
                .get("codex")
                .map(|models| models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>()),
            Some(vec!["gpt-5", "gpt-4"])
        );

        // 再次打开：先用缓存立即展示，不等后台刷新。
        state.modal = None;
        let actions = state.open_new_agent_modal();
        assert!(matches!(actions.as_slice(), [Action::FetchProviders]));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert!(!modal.providers_loading);
        assert_eq!(modal.providers.len(), 2);
        assert!(!modal.models_loading);
        assert_eq!(modal.models.len(), 2);
        assert_eq!(modal.desired_model.as_deref(), Some("gpt-5"));

        // 后台 provider 刷新返回前，缓存保持旧数据。
        assert_eq!(state.provider_list_cache.as_ref().map(|p| p.len()), Some(2));
        let actions = state.on_rpc_result(
            "provider.available.list.request",
            json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true},
                {"provider": "claude", "available": true}
            ]}),
        );
        assert_eq!(
            state.provider_list_cache.as_ref().map(|p| p.len()),
            Some(3),
            "provider cache replaced after refresh response"
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::FetchModels { provider } if provider == "claude"
        )));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.providers.len(), 3);
        assert_eq!(modal.desired_provider.as_deref(), Some("codex"));
        assert_eq!(
            modal.models.len(),
            2,
            "old model list still shown before refresh"
        );
        assert_eq!(
            state
                .provider_models_cache
                .get("codex")
                .and_then(|models| models.first())
                .map(|model| model.id.as_str()),
            Some("gpt-5")
        );

        // 后台模型刷新返回后替换缓存与当前列表，并按 id 保持选中的模型。
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [
                {"id": "gpt-6", "label": "GPT-6"},
                {"id": "gpt-5", "label": "GPT-5"}
            ]}),
        );
        assert_eq!(
            state
                .provider_models_cache
                .get("codex")
                .map(|models| models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>()),
            Some(vec!["gpt-6", "gpt-5"])
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(
            modal
                .models
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["gpt-6", "gpt-5"]
        );
        assert_eq!(modal.model_idx, 1);
        assert_eq!(modal.desired_model.as_deref(), Some("gpt-5"));

        // 后台刷新失败时保留缓存列表，不被空错误结果覆盖。
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [], "error": "boom"}),
        );
        assert_eq!(
            state
                .provider_models_cache
                .get("codex")
                .map(|models| models.len()),
            Some(2)
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.models.len(), 2);
        assert!(modal.models_error.is_none());
    }

    #[test]
    fn new_agent_switching_provider_uses_cached_models_immediately() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.last_agent_selection = Some(("codex".to_owned(), Some("gpt-5".to_owned())));
        state.provider_list_cache = Some(vec![
            ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            },
            ProviderInfo {
                provider: "opencode".to_owned(),
                available: true,
                error: None,
            },
        ]);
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

        let _ = state.open_new_agent_modal();
        {
            let Some(Modal::NewAgent(modal)) = &state.modal else {
                panic!("new agent modal");
            };
            assert!(!modal.providers_loading);
            assert!(!modal.models_loading);
            assert_eq!(modal.models.len(), 1);
            assert_eq!(modal.desired_model.as_deref(), Some("gpt-5"));
        }

        // 切换 provider：立刻显示缓存的模型列表，同时后台刷新该 provider。
        let actions = state.new_agent_move_provider(1);
        assert!(matches!(
            actions.as_slice(),
            [Action::FetchModels { provider }] if provider == "opencode"
        ));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.desired_provider.as_deref(), Some("opencode"));
        assert_eq!(
            modal
                .models
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["m1", "m2"]
        );
        assert!(!modal.models_loading);
        assert_eq!(modal.desired_model.as_deref(), Some("m1"));

        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.move_model(1);
        }
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "opencode", "models": [
                {"id": "m0", "label": "M0"},
                {"id": "m2", "label": "M2"},
                {"id": "m3", "label": "M3"}
            ]}),
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(
            modal
                .models
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["m0", "m2", "m3"]
        );
        assert_eq!(modal.desired_model.as_deref(), Some("m2"));
        assert_eq!(modal.model_idx, 1);
    }

    #[test]
    fn rewind_state_flow_capabilities_confirm_response_and_draft_restore() {
        use crate::client::protocol::{TimelineEntry, Workspace};
        use crate::rewind::{AGENT_REWIND_METHOD, RewindCapabilities, RewindMode, RewindStep};

        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            title: Some("Repo".to_owned()),
            workspace_directory: "/repo".to_owned(),
            ..Default::default()
        });
        let mut agent = AgentSnapshot {
            id: "a1".to_owned(),
            provider: "claude".to_owned(),
            cwd: "/repo".to_owned(),
            workspace_id: Some("ws-1".to_owned()),
            status: "idle".to_owned(),
            rewind: RewindCapabilities {
                conversation: true,
                files: true,
                both: true,
            },
            ..Default::default()
        };
        let agent2 = AgentSnapshot {
            id: "a2".to_owned(),
            provider: "claude".to_owned(),
            cwd: "/repo".to_owned(),
            workspace_id: Some("ws-1".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        };
        state.agents = vec![agent.clone(), agent2];
        state.selected_workspace = Some("ws-1".to_owned());
        state.selected_agent = Some("a1".to_owned());
        state.timelines.insert(
            "a1".to_owned(),
            Timeline {
                epoch: Some("ep-1".to_owned()),
                entries: vec![
                    TimelineEntry::from_item(
                        "claude".to_owned(),
                        json!({"type": "user_message", "text": "fix bug", "messageId": "m-1"}),
                        String::new(),
                        None,
                        1,
                    ),
                    TimelineEntry::from_item(
                        "claude".to_owned(),
                        json!({"type": "assistant_message", "text": "done"}),
                        String::new(),
                        None,
                        2,
                    ),
                    TimelineEntry::from_item(
                        "claude".to_owned(),
                        json!({"type": "user_message", "text": "no id"}),
                        String::new(),
                        None,
                        3,
                    ),
                ],
                ..Default::default()
            },
        );
        let view = TimelineView {
            selected_entry: Some(0),
            ..Default::default()
        };
        state.timeline_views.insert("a1".to_owned(), view);

        // 1) 旧 daemon 无 agent.rewind.request 能力时隐藏且不弹窗。
        assert!(!state.can_rewind_agent(&agent));
        let _ = state.open_rewind_modal();
        assert!(state.modal.is_none());

        // 2) 开启能力后，选中非 user_message 或缺 messageId 的消息均拒绝打开。
        state.server_capabilities = vec![AGENT_REWIND_METHOD.to_owned()];
        assert!(state.can_rewind_agent(&agent));
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(1);
        let _ = state.open_rewind_modal();
        assert!(state.modal.is_none());
        assert!(state.status_message.contains("用户消息"));

        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(2);
        let _ = state.open_rewind_modal();
        assert!(state.modal.is_none());
        assert!(state.status_message.contains("messageId"));

        // 3) 选中合法 user_message 打开 RewindModal，进入二次确认并提交。
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(0);
        let _ = state.open_rewind_modal();
        let Some(Modal::Rewind(modal)) = &mut state.modal else {
            panic!("expected rewind modal");
        };
        assert_eq!(modal.step, RewindStep::SelectMode);
        assert_eq!(
            modal.options,
            vec![
                RewindMode::Conversation,
                RewindMode::Files,
                RewindMode::Both
            ]
        );
        // 选择 Both (index 2)
        modal.select_index(2);
        state.rewind_enter_confirm();
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if m.step == RewindStep::Confirm && m.selected_mode() == Some(RewindMode::Both)
        ));

        let actions = state.submit_rewind_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::RewindAgent { agent_id, message_id, mode, .. }]
                if agent_id == "a1" && message_id == "m-1" && *mode == RewindMode::Both
        ));
        assert!(matches!(&state.modal, Some(Modal::Rewind(m)) if m.pending));
        // pending 期间重复提交被忽略。
        assert!(state.submit_rewind_modal().is_empty());

        // 4) 失败响应解除 pending 并保留弹窗显示错误。
        let _ = state.on_rpc_result(
            AGENT_REWIND_METHOD,
            json!({"agentId": "a1", "ok": false, "error": "cannot rewind files"}),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if !m.pending && m.error.as_deref() == Some("cannot rewind files")
        ));

        // 5) 重新提交并成功（Both）：关闭弹窗、清空旧 timeline、刷新 tail、恢复原消息到空草稿。
        let _ = state.submit_rewind_modal();
        let actions = state.on_rpc_result(
            AGENT_REWIND_METHOD,
            json!({"agentId": "a1", "ok": true, "error": null}),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.composer.text(), "fix bug");
        assert!(state.timelines.get("a1").unwrap().entries.is_empty());
        assert!(matches!(
            actions.as_slice(),
            [Action::FetchTimeline { agent_id, allow_cached: false }] if agent_id == "a1"
        ));

        // 6) 若当前草稿非空，conversation 回退不覆盖现有草稿；files 回退也不修改草稿。
        state.composer.set_text("in-progress draft".to_owned());
        state
            .timelines
            .get_mut("a1")
            .unwrap()
            .entries
            .push(TimelineEntry::from_item(
                "claude".to_owned(),
                json!({"type": "user_message", "text": "earlier", "messageId": "m-0"}),
                String::new(),
                None,
                1,
            ));
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(0);
        let _ = state.open_rewind_modal();
        state.rewind_enter_confirm();
        let _ = state.submit_rewind_modal();
        let _ = state.on_rpc_result(
            AGENT_REWIND_METHOD,
            json!({"agentId": "a1", "ok": true, "error": null}),
        );
        assert_eq!(state.composer.text(), "in-progress draft");

        // 7) 切到别的 Tab 后，rewind 成功仍按 Tab 隔离恢复到原 Agent 草稿。
        state.composer.set_text(String::new());
        state
            .timelines
            .get_mut("a1")
            .unwrap()
            .entries
            .push(TimelineEntry::from_item(
                "claude".to_owned(),
                json!({"type": "user_message", "text": "isolated prompt", "messageId": "m-9"}),
                String::new(),
                None,
                1,
            ));
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(0);
        let _ = state.open_rewind_modal();
        state.rewind_enter_confirm();
        let _ = state.submit_rewind_modal();
        let _ = state.select_agent("a2".to_owned());
        let _ = state.on_rpc_result(
            AGENT_REWIND_METHOD,
            json!({"agentId": "a1", "ok": true, "error": null}),
        );
        assert_eq!(state.composer.text(), "");
        assert_eq!(
            state.agent_drafts.get("a1").map(|d| d.composer.text()),
            Some("isolated prompt")
        );

        // 8) Agent 无 rewind 能力时 can_rewind_agent 为 false。
        agent.rewind = RewindCapabilities::default();
        assert!(!state.can_rewind_agent(&agent));
    }

    #[test]
    fn fork_state_flow_capabilities_requests_errors_create_and_first_message_attachment() {
        use crate::client::protocol::{TimelineEntry, Workspace};
        use crate::fork::{
            AGENT_CREATE_METHOD, AGENT_FORK_CONTEXT_METHOD, ForkStage, PendingForkContext,
        };

        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            title: Some("Repo".to_owned()),
            workspace_directory: "/repo".to_owned(),
            ..Default::default()
        });
        let agent = AgentSnapshot {
            id: "a1".to_owned(),
            provider: "claude".to_owned(),
            cwd: "/repo".to_owned(),
            workspace_id: Some("ws-1".to_owned()),
            model: Some("sonnet".to_owned()),
            thinking: Some("high".to_owned()),
            mode_id: Some("plan".to_owned()),
            mode: Some("Plan".to_owned()),
            status: "idle".to_owned(),
            title: Some("Fix login".to_owned()),
            ..Default::default()
        };
        state.agents = vec![agent.clone()];
        state.selected_workspace = Some("ws-1".to_owned());
        state.selected_agent = Some("a1".to_owned());
        state.timelines.insert(
            "a1".to_owned(),
            Timeline {
                epoch: Some("ep-1".to_owned()),
                entries: vec![
                    TimelineEntry::from_item(
                        "claude".to_owned(),
                        json!({"type": "assistant_message", "text": "no id"}),
                        String::new(),
                        None,
                        1,
                    ),
                    TimelineEntry::from_item(
                        "claude".to_owned(),
                        json!({"type": "user_message", "text": "hello", "messageId": "u-1"}),
                        String::new(),
                        None,
                        2,
                    ),
                    TimelineEntry::from_item(
                        "claude".to_owned(),
                        json!({"type": "assistant_message", "text": "done analyzing login", "messageId": "msg-a1"}),
                        String::new(),
                        None,
                        3,
                    ),
                ],
                ..Default::default()
            },
        );
        state.timeline_views.insert(
            "a1".to_owned(),
            TimelineView {
                selected_entry: Some(2),
                ..Default::default()
            },
        );

        // 1) Old daemon without agent.fork_context.request hides/rejects the action.
        assert!(!state.can_fork_agent(&agent));
        let _ = state.open_fork_modal();
        assert!(state.modal.is_none());
        assert!(state.status_message.contains("不支持 Fork"));

        // 2) Capability enabled: only assistant messages with messageId can be forked.
        state.server_capabilities = vec![AGENT_FORK_CONTEXT_METHOD.to_owned()];
        assert!(state.can_fork_agent(&agent));
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(0);
        let _ = state.open_fork_modal();
        assert!(state.modal.is_none());
        assert!(state.status_message.contains("messageId"));
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(1);
        let _ = state.open_fork_modal();
        assert!(state.modal.is_none());
        assert!(state.status_message.contains("Assistant"));

        // 3) Valid assistant message opens the confirm modal.
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(2);
        let _ = state.open_fork_modal();
        let (idempotency_key, boundary_preview) = match &state.modal {
            Some(Modal::Fork(modal)) => {
                assert_eq!(modal.agent_id, "a1");
                assert_eq!(modal.host_id, LOCAL_HOST_ID);
                assert_eq!(modal.boundary_message_id, "msg-a1");
                assert_eq!(modal.source_title, "Fix login");
                assert_eq!(modal.provider, "claude");
                assert_eq!(modal.model.as_deref(), Some("sonnet"));
                assert_eq!(modal.workspace_id.as_deref(), Some("ws-1"));
                assert_eq!(modal.mode_id.as_deref(), Some("plan"));
                assert_eq!(modal.thinking_option_id.as_deref(), Some("high"));
                assert_eq!(modal.new_title, "Fork · Fix login");
                assert!(!modal.pending);
                assert_eq!(modal.stage, ForkStage::Confirm);
                (
                    modal.idempotency_key.clone(),
                    modal.boundary_preview.clone(),
                )
            }
            other => panic!("expected fork modal, got {other:?}"),
        };
        assert_eq!(boundary_preview, "done analyzing login");
        let mut expected_key = idempotency_key.clone();

        // 4) Submit requests fork context, locks duplicate submits, and surfaces errors.
        let actions = state.submit_fork_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::RequestTo { host_id, method, params }]
                if host_id == LOCAL_HOST_ID
                    && method == AGENT_FORK_CONTEXT_METHOD
                    && params == &json!({"agentId": "a1", "boundaryMessageId": "msg-a1"})
        ));
        assert!(matches!(
            &state.modal,
            Some(Modal::Fork(m)) if m.pending && m.stage == ForkStage::RequestingContext
        ));
        assert!(state.submit_fork_modal().is_empty());

        // Context error unlocks the modal for retry.
        let _ = state.on_rpc_result(
            AGENT_FORK_CONTEXT_METHOD,
            json!({"attachment": null, "error": "boundary not found"}),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Fork(m)) if !m.pending
                && m.stage == ForkStage::Confirm
                && m.error.as_deref().is_some_and(|e| e.contains("boundary not found"))
        ));
        let retry_key = match &state.modal {
            Some(Modal::Fork(modal)) => {
                assert_ne!(modal.idempotency_key, expected_key);
                modal.idempotency_key.clone()
            }
            other => panic!("expected fork modal, got {other:?}"),
        };
        expected_key = retry_key;
        let retry = state.submit_fork_modal();
        assert!(matches!(
            retry.as_slice(),
            [Action::RequestTo { method, .. }] if method == AGENT_FORK_CONTEXT_METHOD
        ));

        // 5) Context success immediately creates the fork Agent (no initial prompt).
        let attachment = json!({
            "type": "text",
            "mimeType": "text/plain",
            "contextKind": "chat_history",
            "title": "Chat history",
            "text": "<chat-history-summary>done analyzing login</chat-history-summary>"
        });
        let actions = state.on_rpc_result(
            AGENT_FORK_CONTEXT_METHOD,
            json!({
                "requestId": "r1",
                "agentId": "a1",
                "attachment": attachment,
                "itemCount": 2,
                "boundaryMessageId": "msg-a1",
                "error": null
            }),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::RequestTo { host_id, method, params }]
                if host_id == LOCAL_HOST_ID
                    && method == AGENT_CREATE_METHOD
                    && params["config"]["provider"] == "claude"
                    && params["config"]["cwd"] == "/repo"
                    && params["config"]["model"] == "sonnet"
                    && params["config"]["modeId"] == "plan"
                    && params["config"]["thinkingOptionId"] == "high"
                    && params["config"]["title"] == "Fork · Fix login"
                    && params["workspaceId"] == "ws-1"
                    && params["idempotencyKey"] == expected_key
                    && params.get("initialPrompt").is_none()
                    && params.get("attachments").is_none()
        ));
        assert!(matches!(
            &state.modal,
            Some(Modal::Fork(m)) if m.pending && m.stage == ForkStage::CreatingAgent
        ));

        // Create error keeps the fetched attachment; retry goes straight to create.
        let _ = state.on_rpc_result(
            AGENT_CREATE_METHOD,
            json!({"agent": null, "error": "provider busy"}),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Fork(m)) if !m.pending
                && m.stage == ForkStage::Confirm
                && m.attachment.is_some()
                && m.error.as_deref().is_some_and(|e| e.contains("provider busy"))
        ));
        let retry_key = match &state.modal {
            Some(Modal::Fork(modal)) => {
                assert_ne!(modal.idempotency_key, expected_key);
                modal.idempotency_key.clone()
            }
            other => panic!("expected fork modal, got {other:?}"),
        };
        expected_key = retry_key;
        let retry = state.submit_fork_modal();
        assert!(matches!(
            retry.as_slice(),
            [Action::RequestTo { method, params, .. }]
                if method == AGENT_CREATE_METHOD && params["idempotencyKey"] == expected_key
        ));

        // 6) Create success upserts/selects the new Agent Tab and holds the context attachment.
        let actions = state.on_rpc_result(
            AGENT_CREATE_METHOD,
            json!({
                "agentId": "a2",
                "agent": {
                    "id": "a2",
                    "provider": "claude",
                    "cwd": "/repo",
                    "workspaceId": "ws-1",
                    "model": "sonnet",
                    "status": "idle",
                    "title": "Fork · Fix login"
                },
                "error": null
            }),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        assert_eq!(state.selected_workspace.as_deref(), Some("ws-1"));
        assert!(state.agents.iter().any(|agent| agent.id == "a2"));
        assert!(actions.iter().any(
            |action| matches!(action, Action::FetchTimeline { agent_id, .. } if agent_id == "a2")
        ));
        assert!(matches!(
            state.pending_fork_contexts.get("a2"),
            Some(PendingForkContext { attachment: stored, item_count: 2, source_agent_id })
                if stored == &attachment && source_agent_id == "a1"
        ));
        assert_eq!(
            state
                .current_fork_context()
                .map(|context| context.item_count),
            Some(2)
        );

        // 7) The first message of the forked Agent sends the chat_history attachment once.
        state.composer.set_text("continue from here".to_owned());
        let actions = state.send_current_composer();
        assert!(matches!(
            actions.as_slice(),
            [Action::SendMessage { agent_id, text, attachments, .. }]
                if agent_id == "a2"
                    && text == "continue from here"
                    && attachments.len() == 1
                    && attachments[0]["contextKind"] == "chat_history"
        ));
        // Attachment stays pending until the host accepts the send.
        assert!(state.pending_fork_contexts.contains_key("a2"));
        let _ = state.on_rpc_result(
            "agent.message.send.request",
            json!({"agentId": "a2", "accepted": true, "error": null}),
        );
        assert!(!state.pending_fork_contexts.contains_key("a2"));
        let actions = state.send_current_composer();
        assert!(actions.is_empty());
        assert!(state.pending_fork_contexts.is_empty());
    }

    #[test]
    fn fork_routes_remote_host_and_removing_agent_clears_pending_context() {
        use crate::client::protocol::TimelineEntry;
        use crate::fork::{AGENT_CREATE_METHOD, AGENT_FORK_CONTEXT_METHOD};
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        let host = "node-remote";
        state
            .host_capabilities
            .insert(host.to_owned(), vec![AGENT_FORK_CONTEXT_METHOD.to_owned()]);
        state.agents = vec![AgentSnapshot {
            id: "remote-a1".to_owned(),
            provider: "claude".to_owned(),
            cwd: "/repo".to_owned(),
            status: "idle".to_owned(),
            host_id: host.to_owned(),
            ..Default::default()
        }];
        state.selected_agent = Some("remote-a1".to_owned());
        state.timelines.insert(
            "remote-a1".to_owned(),
            Timeline {
                entries: vec![TimelineEntry::from_item(
                    "claude".to_owned(),
                    json!({"type":"assistant_message","text":"hi","messageId":"m1"}),
                    String::new(),
                    None,
                    1,
                )],
                ..Default::default()
            },
        );
        state.timeline_views.insert(
            "remote-a1".to_owned(),
            TimelineView {
                selected_entry: Some(0),
                ..Default::default()
            },
        );
        assert!(state.can_fork_agent(&state.agents[0]));
        let _ = state.open_fork_modal();
        let actions = state.submit_fork_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::RequestTo { host_id, method, .. }]
                if host_id == host && method == AGENT_FORK_CONTEXT_METHOD
        ));
        let actions = state.on_rpc_result_for_host(
            AGENT_FORK_CONTEXT_METHOD,
            json!({
                "attachment": {"type":"text","mimeType":"text/plain","text":"ctx"},
                "itemCount": 1,
                "error": null
            }),
            host,
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::RequestTo { host_id, method, .. }]
                if host_id == host && method == AGENT_CREATE_METHOD
        ));
        let _ = state.on_rpc_result_for_host(
            AGENT_CREATE_METHOD,
            json!({
                "agent": {"id":"remote-a2","provider":"claude","cwd":"/repo","status":"idle"},
                "error": null
            }),
            host,
        );
        assert_eq!(
            state.agent_by_id("remote-a2").map(|a| a.host_id.as_str()),
            Some(host)
        );
        assert!(state.pending_fork_contexts.contains_key("remote-a2"));
        // Removing the Agent drops its pending context attachment.
        let _ = state.remove_agent_and_reselect("remote-a2");
        assert!(!state.pending_fork_contexts.contains_key("remote-a2"));
    }

    #[test]
    fn rpc_context_routes_bot_get_and_tickets_by_workspace() {
        let mut state = bot_test_state();
        state.workspaces.push(Workspace {
            id: "w2".to_owned(),
            name: "two".to_owned(),
            workspace_directory: "/tmp/two".to_owned(),
            ..Default::default()
        });
        for ws in ["w1", "w2"] {
            state.bot_tabs.insert(
                ws.to_owned(),
                BotModal {
                    host_id: LOCAL_HOST_ID.to_owned(),
                    workspace_id: ws.to_owned(),
                    supported: true,
                    loading: true,
                    ..Default::default()
                },
            );
        }
        let params = json!({ "workspaceId": "w2" });
        state.queue_request_hint(
            LOCAL_HOST_ID,
            BOT_GET_METHOD,
            &params,
            RequestOrigin::BotTab {
                workspace_id: "w2".to_owned(),
            },
        );
        state.register_request(LOCAL_HOST_ID, "bot-get-w2", BOT_GET_METHOD, &params);
        let _ = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_GET_METHOD.to_owned(),
            request_id: "bot-get-w2".to_owned(),
            result: json!({"workspaceId": "w2", "bot": bot_view_json("active")}),
        });
        assert!(!state.bot_tabs["w2"].loading);
        assert!(state.bot_tabs["w2"].loaded);
        assert!(
            state.bot_tabs["w1"].loading,
            "other workspace tab must not be touched"
        );

        // Ticket responses route to the exact workspace tab as well.
        for ws in ["w1", "w2"] {
            if let Some(modal) = state.bot_tabs.get_mut(ws) {
                modal.loaded = true;
                modal.loading = false;
                modal.view = BotPane::TicketDetail;
                modal.tickets.detail_loading = true;
                modal.tickets.detail_ticket_id = Some("t1".to_owned());
            }
        }
        let ticket_params = json!({ "workspaceId": "w2", "ticketId": "t1" });
        state.register_request(
            LOCAL_HOST_ID,
            "ticket-w2",
            BOT_TICKET_GET_METHOD,
            &ticket_params,
        );
        let _ = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_TICKET_GET_METHOD.to_owned(),
            request_id: "ticket-w2".to_owned(),
            result: json!({"ticket": {"id": "t1", "title": "T", "status": "open", "request": "x"}}),
        });
        assert!(!state.bot_tabs["w2"].tickets.detail_loading);
        assert!(state.bot_tabs["w2"].tickets.detail.is_some());
        assert!(state.bot_tabs["w1"].tickets.detail_loading);
        assert!(state.bot_tabs["w1"].tickets.detail.is_none());
    }

    #[test]
    fn local_disconnect_clears_bot_loading_and_directory_queues() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        if let Some(modal) = state.active_bot_mut() {
            modal.loading = true;
            modal.pending = true;
            modal.tickets.action_pending = true;
            modal.tickets.detail_loading = true;
        }
        let mut dir = BotDirectoryState {
            loading: true,
            ..Default::default()
        };
        dir.pending
            .push_back((LOCAL_HOST_ID.to_owned(), "w1".to_owned()));
        dir.inflight
            .insert(LOCAL_HOST_ID.to_owned(), "w1".to_owned());
        state.bot_directory = Some(dir);
        let _ = state.on_client_event(ClientEvent::Disconnected {
            host_id: LOCAL_HOST_ID.to_owned(),
            reason: "closed".to_owned(),
        });
        let modal = state.bot_tabs.get("w1").expect("bot tab");
        assert!(!modal.loading);
        assert!(!modal.pending);
        assert!(!modal.tickets.action_pending);
        assert!(!modal.tickets.detail_loading);
        let dir = state.bot_directory.as_ref().expect("directory");
        assert!(dir.pending.is_empty());
        assert!(dir.inflight.is_empty());
        assert!(!dir.loading);
    }

    #[test]
    fn remote_bot_editor_fetches_providers_and_models_from_remote_host() {
        let mut state = bot_test_state();
        let host = "node-remote";
        state.hosts.push(HostInfo {
            id: host.to_owned(),
            label: "Remote".to_owned(),
            server_id: "srv-remote".to_owned(),
        });
        state.host_capabilities.insert(
            host.to_owned(),
            vec![
                BOT_UPDATE_METHOD.to_owned(),
                "provider.available.list.request".to_owned(),
                "provider.models.list.request".to_owned(),
            ],
        );
        state.workspaces.push(Workspace {
            id: "wr".to_owned(),
            name: "remote-ws".to_owned(),
            workspace_directory: "/tmp/remote".to_owned(),
            host_id: host.to_owned(),
            ..Default::default()
        });
        // A local cached model must not suppress the remote model fetch.
        state.provider_models_cache.insert(
            "codex".to_owned(),
            vec![ModelInfo {
                id: "local-model".to_owned(),
                label: "Local".to_owned(),
                thinking_options: vec![],
            }],
        );
        let mut bot = BotView::from_value(&bot_view_json("active")).expect("bot");
        bot.workspace_id = "wr".to_owned();
        bot.execution.provider = "codex".to_owned();
        bot.execution.model = Some("remote-model".to_owned());
        state.bot_tabs.insert(
            "wr".to_owned(),
            BotModal {
                host_id: host.to_owned(),
                workspace_id: "wr".to_owned(),
                workspace_title: "remote-ws".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Settings,
                bot: Some(bot),
                ..Default::default()
            },
        );
        state.selected_workspace = Some("wr".to_owned());
        state.selected_agent = Some(bot_tab_id("wr"));
        let actions = state.open_bot_model_editor();
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::RequestTo { host_id, method, .. }
                    if host_id == host && method == "provider.available.list.request"
            )),
            "expected remote provider fetch, got {actions:?}"
        );
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::RequestTo { host_id, method, params }
                    if host_id == host
                        && method == "provider.models.list.request"
                        && params["provider"] == "codex"
            )),
            "expected remote model fetch, got {actions:?}"
        );
        let actions = state.on_rpc_result_for_host(
            "provider.available.list.request",
            json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true}
            ]}),
            host,
        );
        // The selected remote provider is already in flight from open; only the
        // other available provider needs an extra prefetch for cross-provider search.
        assert!(
            !actions.iter().any(|action| matches!(
                action,
                Action::RequestTo { host_id, method, params }
                    if host_id == host
                        && method == "provider.models.list.request"
                        && params["provider"] == "codex"
            )),
            "in-flight selected provider must not be fetched twice: {actions:?}"
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::RequestTo { host_id, method, params }
                if host_id == host
                    && method == "provider.models.list.request"
                    && params["provider"] == "opencode"
        )));
        state.on_rpc_result_for_host(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [{"id": "remote-model", "label": "Remote"}]}),
            host,
        );
        state.on_rpc_result_for_host(
            "provider.models.list.request",
            json!({"provider": "opencode", "models": [{"id": "claude-x", "label": "Claude X"}]}),
            host,
        );
        let editor = state.bot_tabs["wr"].editor.as_ref().expect("editor");
        assert!(!editor.models_loading);
        assert_eq!(editor.models.len(), 1);
        assert_eq!(editor.models[0].id, "remote-model");
        let cache_key = state.bot_catalog_cache_key(host);
        let cached_models = state
            .bot_catalog_cache
            .models
            .get(&cache_key)
            .expect("remote model cache");
        assert_eq!(cached_models["opencode"][0].id, "claude-x");
    }

    #[test]
    fn quick_reply_attaches_pending_fork_context_once_accepted() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            status: "idle".to_owned(),
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        state.pending_fork_contexts.insert(
            "a1".to_owned(),
            crate::fork::PendingForkContext {
                attachment: json!({"type": "text", "contextKind": "chat_history", "text": "ctx"}),
                item_count: 1,
                source_agent_id: "src".to_owned(),
            },
        );
        let actions = state.quick_reply_current(true);
        assert!(matches!(
            actions.as_slice(),
            [Action::SendMessage { attachments, .. }]
                if attachments.len() == 1 && attachments[0]["contextKind"] == "chat_history"
        ));
        assert!(state.pending_fork_contexts.contains_key("a1"));
        let _ = state.on_rpc_result(
            "agent.message.send.request",
            json!({"agentId": "a1", "accepted": true, "error": null}),
        );
        assert!(!state.pending_fork_contexts.contains_key("a1"));
    }

    #[test]
    fn bot_settings_refresh_remove_memory_pending_and_send_failure_state() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        state.open_bot_settings();
        assert_eq!(state.active_bot().unwrap().view, BotPane::Settings);

        // Refreshing bot.get from Settings must update data without jumping to Chat.
        let _ = state.refresh_bot_modal();
        let _ = state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.view, BotPane::Settings);
        assert!(modal.bot.as_ref().is_some_and(|bot| bot.state.is_active()));

        // Opening the memory editor must not clear an in-flight pending flag.
        state.active_bot_mut().unwrap().pending = true;
        let _ = state.open_bot_memory_edit();
        assert!(state.active_bot().unwrap().pending);

        // Failed Bot message send restores the draft instead of losing it.
        state.active_bot_mut().unwrap().pending = false;
        state.open_bot_chat();
        {
            let modal = state.active_bot_mut().unwrap();
            modal.conversation = Some(crate::bot::BotConversation {
                id: "conv-1".to_owned(),
                channel_id: "chan-1".to_owned(),
                ..Default::default()
            });
        }
        state.composer.set_text("unsent bot text".to_owned());
        let actions = state.send_bot_message();
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, .. } if method == BOT_MESSAGE_SEND_METHOD
        )));
        assert!(state.composer.is_empty());
        let _ = state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_MESSAGE_SEND_METHOD.to_owned(),
            request_id: None,
            code: "internal".to_owned(),
            message: "boom".to_owned(),
        });
        assert!(!state.active_bot().unwrap().pending);
        assert_eq!(state.composer.text(), "unsent bot text");

        // Removing the Bot clears ticket state and message retry bookkeeping.
        state.open_bot_settings();
        {
            let modal = state.active_bot_mut().unwrap();
            modal.tickets.include_closed = true;
            modal.tickets.selected = 3;
            modal.tickets.detail_ticket_id = Some("t1".to_owned());
        }
        let actions = state.confirm_bot_remove();
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, .. } if method == BOT_REMOVE_METHOD
        )));
        let _ = state.on_rpc_result(BOT_REMOVE_METHOD, json!({"removed": true}));
        let modal = state.active_bot().unwrap();
        assert!(!modal.tickets.include_closed);
        assert_eq!(modal.tickets.selected, 0);
        assert!(modal.tickets.detail_ticket_id.is_none());
        assert!(modal.message_id.is_none());
    }


    #[test]
    fn bot_history_first_load_fetches_latest_page_and_poll_is_incremental() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions =
            state.on_rpc_result(BOT_CONVERSATION_OPEN_METHOD, bot_conversation_json(151));
        assert_eq!(
            history_request_after(&actions),
            Some(100),
            "nextSequence 151 must fetch newest page 101..150, not oldest: {actions:?}"
        );
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            bot_turns_json("conv-1", 101, 150),
        );
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.turns.len(), 50);
        assert_eq!(modal.turns.first().unwrap().sequence, 101);
        assert_eq!(modal.turns.last().unwrap().sequence, 150);
        assert!(modal.follow);
        assert!(modal.history_loaded);

        // Polling after the newest page only asks for new turns; repeated empty
        // responses leave the loaded page and follow state untouched.
        state.animation_tick = 25;
        let actions = state.poll_bot();
        assert_eq!(history_request_after(&actions), Some(150));
        state.on_rpc_result(BOT_HISTORY_GET_METHOD, json!({"turns": []}));
        state.animation_tick = 50;
        let actions = state.poll_bot();
        assert_eq!(history_request_after(&actions), Some(150));
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.turns.len(), 50);
        assert_eq!(modal.turns.first().unwrap().sequence, 101);
        assert!(modal.follow);

        // A genuinely new turn still arrives live and stays followed.
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            bot_turns_json("conv-1", 151, 151),
        );
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.turns.len(), 51);
        assert_eq!(modal.turns.last().unwrap().sequence, 151);
        assert!(modal.follow);
    }

    #[test]
    fn bot_history_paused_bot_first_load_fetches_latest_page_without_polling() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        let actions =
            state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("paused")}));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, .. } if method == BOT_CONVERSATION_LIST_METHOD
        )));
        let actions = state.on_rpc_result(
            BOT_CONVERSATION_LIST_METHOD,
            json!({"conversations": [{
                "id": "conv-1", "channelId": "chan-1", "peer": "owner",
                "generation": 0, "nextSequence": 101
            }]}),
        );
        assert_eq!(history_request_after(&actions), Some(50));
        state.on_rpc_result(BOT_HISTORY_GET_METHOD, bot_turns_json("conv-1", 51, 100));
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.turns.len(), 50);
        assert_eq!(modal.turns.first().unwrap().sequence, 51);
        assert_eq!(modal.turns.last().unwrap().sequence, 100);
        assert!(
            modal
                .bot
                .as_ref()
                .is_some_and(|bot| bot.state.is_paused())
        );

        state.animation_tick = 100;
        let actions = state.poll_bot();
        assert!(history_request_after(&actions).is_none());
    }

    #[test]
    fn bot_history_empty_turns_poll_uses_latest_cursor_not_oldest() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions =
            state.on_rpc_result(BOT_CONVERSATION_OPEN_METHOD, bot_conversation_json(101));
        assert_eq!(history_request_after(&actions), Some(50));
        // Before the initial history response lands there are no turns yet; poll
        // must use the latest-page cursor instead of 0 (the oldest page).
        state.animation_tick = 25;
        let actions = state.poll_bot();
        assert_eq!(history_request_after(&actions), Some(50));

        // An actually empty conversation starts at nextSequence 1 and polls from 0.
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions =
            state.on_rpc_result(BOT_CONVERSATION_OPEN_METHOD, bot_conversation_json(1));
        assert_eq!(history_request_after(&actions), Some(0));
        state.on_rpc_result(BOT_HISTORY_GET_METHOD, json!({"turns": []}));
        state.animation_tick = 25;
        let actions = state.poll_bot();
        assert_eq!(history_request_after(&actions), Some(0));
        assert!(state.active_bot().unwrap().turns.is_empty());
    }

    #[test]
    fn bot_history_switch_and_reopen_do_not_backfill_old_pages() {
        let mut state = bot_test_state();
        state.workspaces.push(Workspace {
            id: "w2".to_owned(),
            workspace_directory: "/tmp/w2".to_owned(),
            ..Default::default()
        });
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        state.on_rpc_result(BOT_CONVERSATION_OPEN_METHOD, bot_conversation_json(151));
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            bot_turns_json("conv-1", 101, 150),
        );
        {
            let modal = state.bot_tabs.get_mut("w1").unwrap();
            modal.scroll = 0;
            modal.follow = false;
        }

        // Switching away and back reuses the tab without refetching history or
        // resetting the user's scroll position.
        state.select_workspace("w2".to_owned());
        state.select_workspace("w1".to_owned());
        let actions = state.select_bot_tab();
        assert!(!actions.iter().any(|action| matches!(
            action,
            Action::Request { method, .. } if method == BOT_HISTORY_GET_METHOD
        )));
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.turns.len(), 50);
        assert_eq!(modal.turns.first().unwrap().sequence, 101);
        assert_eq!(modal.scroll, 0);
        assert!(!modal.follow);

        // Closing and reopening the Bot tab starts a fresh view at the latest
        // page, never at the oldest page.
        state.close_bot_tab();
        let actions = state.open_bot_tab();
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, .. } if method == BOT_GET_METHOD
        )));
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions =
            state.on_rpc_result(BOT_CONVERSATION_OPEN_METHOD, bot_conversation_json(151));
        assert_eq!(history_request_after(&actions), Some(100));
    }

}
