use crate::bot::BotWakeScope;

use super::*;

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
    /// Visible New Workspace Directory suggestion rows: `(y, entry_index)`.
    pub new_workspace_dir_rows: Vec<(u16, usize)>,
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
    /// Git Changes / Diff modal click & scroll regions.
    pub git_diff_files_area: Option<Rect>,
    pub git_diff_content_area: Option<Rect>,
    pub git_diff_file_rows: Vec<(u16, usize)>,
    pub git_diff_mode_btn: Option<Rect>,
    pub git_diff_refresh_btn: Option<Rect>,
    /// Settings modal regions (Worker A fills the full shell layout).
    #[allow(dead_code)]
    pub settings_nav_area: Option<Rect>,
    #[allow(dead_code)]
    pub settings_detail_area: Option<Rect>,
}

/// A clickable region and the action it triggers. Produced by `ui::draw` once
/// per frame; click dispatch and hover styling both consume this same list.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ClickKind {
    SidebarWorkspaces,
    SidebarTasks,
    SidebarSearch,
    SidebarHistory,
    SidebarSchedules,
    SidebarBot,
    SidebarSettings,
    BotSettingsButton,
    BotTicketsButton,
    BotSettingsTickets,
    /// Bot Settings `[✓] 开启 Bot` switch (`toggle_bot_pause`).
    BotPauseToggle,
    BotWakeScopeOption(BotWakeScope),
    BotSetupWakeScope(BotWakeScope),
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
    HeaderAgentsCount,
    HeaderProcessCount,
    HeaderWorkingCount,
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
    /// Clickable bottom-border `Message queued [Q]` status hint.
    QueuedStatus,
    QuotaResumeConfirm,
    QuotaResumeCustom,
    QuotaResumeCancel,
    QuotaResumeRetry,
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
    BotChatCollapsed { key: String, anchor: usize },
    BotChatEntry { index: usize },
    TimelineRewind(usize),
    TimelineFork(usize),
    /// Copy button on an Agent timeline Assistant header.
    TimelineCopyReply(usize),
    /// Copy button on a Bot Chat reply header.
    BotCopyReply(usize),
    /// Top-right `[复制]` button on a File Preview frame.
    FileCopyPath,
    /// Clickable file link in conversation text; indexes `UiLayout::file_links`.
    FileLink(usize),
    OnlineChoice(usize),
    PickerChoice(usize),
    CommandCenterSearch,
    CommandCenterScope,
    CommandCenterRow(usize),
    NewWorkspaceDirectorySuggestion(usize),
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
    GitDiffFileRow(usize),
    GitDiffContent,
    GitDiffMode,
    GitDiffRefresh,
    SettingsSearch,
    SettingsNavSection(crate::settings::SettingsSectionId),
    SettingsHostPicker,
    SettingsItem(usize),
    SettingsSubOption(usize),
    SettingsConfirmAccept,
    SettingsConfirmCancel,
    SettingsRetry,
}

impl ClickKind {
    /// Whether hovering this target paints hover feedback. Plain timeline
    /// entries stay clickable (to select the message) but do not repaint on
    /// hover, so moving the mouse over the conversation is cheap.
    pub fn shows_hover_highlight(&self) -> bool {
        !matches!(
            self,
            ClickKind::TimelineEntry { is_tool: false, .. } | ClickKind::BotChatEntry { .. }
        )
    }

    /// Explanatory tooltip shown while hovering this target. Takes precedence
    /// over [`Self::shortcut_hint`] because these items have no key action.
    pub fn hover_tip(&self) -> Option<&'static str> {
        match self {
            ClickKind::HeaderAgentsCount => Some("已加载的活跃 Agent 总数"),
            ClickKind::HeaderProcessCount => Some("真实 Agent 进程数（空闲+工作中）"),
            ClickKind::HeaderWorkingCount => Some("正在工作的 Agent 进程数（执行回合）"),
            _ => None,
        }
    }

    /// Keyboard shortcut for the action triggered by clicking this target.
    /// `None` when the item is mouse-only or the shortcut depends on typing.
    pub fn shortcut_hint(&self) -> Option<&'static str> {
        Some(match self {
            ClickKind::SidebarWorkspaces => "W",
            ClickKind::SidebarTasks => "K",
            ClickKind::SidebarSearch => "/",
            ClickKind::SidebarHistory => "Ctrl+H",
            ClickKind::SidebarGroup(_) => return None,
            ClickKind::SidebarSchedules => "S",
            ClickKind::SidebarBot => "B",
            ClickKind::SidebarSettings => ",",
            ClickKind::BotSettingsButton => "s",
            ClickKind::BotTicketsButton | ClickKind::BotSettingsTickets => "t",
            ClickKind::BotPauseToggle => "Space",
            ClickKind::BotWakeScopeOption(_) => "w",
            ClickKind::BotSetupWakeScope(_) => "Space",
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
            ClickKind::HeaderAgentsCount
            | ClickKind::HeaderProcessCount
            | ClickKind::HeaderWorkingCount => return None,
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
            ClickKind::QueuedStatus => "Q",
            ClickKind::QuotaResumeConfirm => "e",
            ClickKind::QuotaResumeCustom => "E",
            ClickKind::QuotaResumeCancel => "x",
            ClickKind::QuotaResumeRetry => "r",
            ClickKind::ComposerAutocompleteRow(_) => "Enter",
            // Composer itself has no keyboard shortcut badge: hovering it
            // only underlines the title instead of covering input text.
            ClickKind::Composer => return None,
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
            ClickKind::BotChatCollapsed { .. } => "Enter / Space",
            ClickKind::BotChatEntry { .. } => return None,
            ClickKind::TimelineRewind(_) => "z",
            ClickKind::TimelineFork(_) => "F",
            ClickKind::TimelineCopyReply(_) | ClickKind::BotCopyReply(_) => "Y",
            ClickKind::FileCopyPath => "Ctrl+Y",
            ClickKind::FileLink(_) => return None,
            ClickKind::OnlineChoice(_) | ClickKind::PickerChoice(_) => "Enter",
            ClickKind::CommandCenterScope => "Tab",
            ClickKind::CommandCenterRow(_) => "Enter",
            ClickKind::NewWorkspaceDirectorySuggestion(_) => "Enter",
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
            ClickKind::GitDiffFileRow(_) => "Enter",
            ClickKind::GitDiffContent => "Tab",
            ClickKind::GitDiffMode => "m",
            ClickKind::GitDiffRefresh => "r",
            ClickKind::SettingsSearch
            | ClickKind::SettingsHostPicker
            | ClickKind::SettingsItem(_)
            | ClickKind::SettingsSubOption(_)
            | ClickKind::SettingsConfirmAccept
            | ClickKind::SettingsConfirmCancel
            | ClickKind::SettingsRetry => "Enter",
            ClickKind::SettingsNavSection(_) => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClickTarget {
    pub kind: ClickKind,
    pub rect: Rect,
}

/// Priority layer for mouse hit testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitLayer {
    /// Large backdrop containers / rows (TabSelect, TimelineEntry, Composer, ...).
    Base,
    /// Small controls and overlays layered above Base (buttons, close ×, menus, file links).
    Overlay,
    /// Modal contents; only considered while a modal is open.
    Modal,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HitMap {
    entries: Vec<(HitLayer, ClickTarget)>,
}

impl HitMap {
    /// Register a clickable target. Within one layer, earlier registrations win.
    pub fn push(&mut self, layer: HitLayer, rect: Rect, kind: ClickKind) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        self.entries.push((layer, ClickTarget { kind, rect }));
    }

    pub fn push_opt(&mut self, layer: HitLayer, rect: Option<Rect>, kind: ClickKind) {
        if let Some(rect) = rect {
            self.push(layer, rect, kind);
        }
    }

    fn layers(modal_open: bool) -> &'static [HitLayer] {
        if modal_open {
            &[HitLayer::Modal]
        } else {
            &[HitLayer::Overlay, HitLayer::Base]
        }
    }

    /// Resolve the click target under `pos`. With a modal open only Modal
    /// targets can match; otherwise Overlay targets outrank Base targets.
    pub fn hit_test(&self, pos: Position, modal_open: bool) -> Option<&ClickTarget> {
        for layer in Self::layers(modal_open) {
            if let Some((_, target)) = self
                .entries
                .iter()
                .find(|(entry_layer, target)| entry_layer == layer && target.rect.contains(pos))
            {
                return Some(target);
            }
        }
        None
    }

    /// Resolve the hover-highlighted target under `pos`, skipping targets that
    /// intentionally do not show hover feedback.
    pub fn hover_test(&self, pos: Position, modal_open: bool) -> Option<&ClickKind> {
        for layer in Self::layers(modal_open) {
            if let Some((_, target)) = self.entries.iter().find(|(entry_layer, target)| {
                entry_layer == layer
                    && target.kind.shows_hover_highlight()
                    && target.rect.contains(pos)
            }) {
                return Some(&target.kind);
            }
        }
        None
    }

    pub fn target_rect(&self, kind: &ClickKind) -> Option<Rect> {
        self.entries
            .iter()
            .find(|(_, target)| &target.kind == kind)
            .map(|(_, target)| target.rect)
    }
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
    /// Sidebar top menu buttons: click opens Workspaces / Tasks / Search / History / Schedules / global Bot.
    pub sidebar_workspaces: Option<Rect>,
    pub sidebar_tasks: Option<Rect>,
    pub sidebar_search: Option<Rect>,
    pub sidebar_history: Option<Rect>,
    pub sidebar_schedules: Option<Rect>,
    pub sidebar_bot: Option<Rect>,
    pub sidebar_settings: Option<Rect>,
    pub sidebar_group_rows: Vec<(u16, String)>,
    pub sidebar_rows: Vec<(u16, String)>,
    pub sidebar_bot_rows: Vec<(u16, usize)>,
    pub sidebar_history_search: Option<Rect>,
    pub sidebar_history_rows: Vec<(u16, usize)>,
    pub sidebar_schedule_rows: Vec<(u16, usize)>,
    pub sidebar_schedule_run_rows: Vec<(u16, usize)>,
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
    /// Top-right `[复制]` button on the active File Preview frame.
    pub file_copy_button: Option<Rect>,
    pub bot_agent_config_add: Option<Rect>,
    pub bot_agent_config_edit_btns: Vec<(Rect, usize)>,
    pub bot_agent_config_remove_btns: Vec<(Rect, usize)>,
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
    /// Bot Setup wake-scope option rows (`Own` / `All`).
    pub bot_setup_wake_scope_rows: Vec<(Rect, BotWakeScope)>,
    /// Bot Settings wake-scope option rows (`Own` / `All`).
    pub bot_wake_scope_rows: Vec<(Rect, BotWakeScope)>,
    /// Bot Settings `[✓] 开启 Bot` switch row.
    pub bot_pause_toggle: Option<Rect>,
    pub timeline_rows: Vec<(u16, usize, bool)>,
    /// Visible collapsed process rows: `(y, range_start, range_end_exclusive)`.
    pub timeline_collapsed_rows: Vec<(u16, usize, usize)>,
    /// Inline `[z 回退]` button on the currently selected rewindable user message.
    pub timeline_rewind_button: Option<(Rect, usize)>,
    /// Inline `[F 分叉]` button on the currently selected forkable assistant message.
    pub timeline_fork_button: Option<(Rect, usize)>,
    /// Visible `[复制]` buttons on Agent timeline Assistant headers.
    pub timeline_copy_buttons: Vec<(Rect, usize)>,
    /// Visible `[复制]` buttons on Bot Chat reply headers.
    pub bot_copy_buttons: Vec<(Rect, usize)>,
    /// Clickable file links detected in the rendered conversation area.
    pub file_links: Vec<(Rect, crate::file_links::FileLinkTarget)>,
    pub permission_bar: Option<Rect>,
    pub permission_allow: Option<Rect>,
    pub permission_deny: Option<Rect>,
    pub permission_details: Option<Rect>,
    pub permission_next: Option<Rect>,
    pub permission_question_open: Option<Rect>,
    /// Bordered quota-exhaustion continuation card directly above the Composer.
    pub quota_resume_bar: Option<Rect>,
    pub quota_resume_confirm: Option<Rect>,
    pub quota_resume_custom: Option<Rect>,
    pub quota_resume_cancel: Option<Rect>,
    pub quota_resume_retry: Option<Rect>,
    pub composer: Option<Rect>,
    pub composer_autocomplete_rect: Option<Rect>,
    pub composer_autocomplete_rows: Vec<(u16, usize)>,
    pub composer_model: Option<Rect>,
    pub composer_thinking: Option<Rect>,
    pub composer_mode: Option<Rect>,
    pub composer_subagents: Option<Rect>,
    pub composer_context_usage: Option<Rect>,
    pub modal: Option<ModalLayout>,
    /// Layered mouse hit targets resolved by `hit_test` / `hover_test`.
    pub hit_map: HitMap,
}

impl AppState {
    pub fn is_hovered(&self, kind: &ClickKind) -> bool {
        // `hover_target` is resolved through `HitMap::hover_test`, which already
        // enforces the Modal-only rule while a modal is open and the
        // Overlay -> Base priority otherwise.
        self.hover_target.as_ref() == Some(kind)
    }

    /// Re-hit-test the last mouse position against the layered hit map,
    /// ignoring targets that have no hover feedback.
    pub fn refresh_hover_target(&mut self) {
        self.hover_target = self.hover_pos.and_then(|pos| {
            self.layout
                .hit_map
                .hover_test(pos, self.modal.is_some())
                .cloned()
        });
    }

}

