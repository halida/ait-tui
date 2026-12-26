use super::*;

/// Passive mouse events (move/up/drag) only update hover state, so they need
/// a repaint only when the hovered click target changed or an action resulted.
/// Clicks, wheel scrolls and other active events always repaint.
pub fn mouse_event_needs_redraw(
    kind: MouseEventKind,
    actions: &[Action],
    hover_changed: bool,
) -> bool {
    if !actions.is_empty() {
        return true;
    }
    if matches!(
        kind,
        MouseEventKind::Moved | MouseEventKind::Up(_) | MouseEventKind::Drag(_)
    ) {
        hover_changed
    } else {
        true
    }
}

pub fn handle_mouse(state: &mut AppState, mouse: MouseEvent) -> Vec<Action> {
    if !matches!(
        mouse.kind,
        MouseEventKind::Moved | MouseEventKind::Up(_) | MouseEventKind::Drag(_)
    ) {
        state.user_input_rev = state.user_input_rev.wrapping_add(1);
    }
    let pos = Position::new(mouse.column, mouse.row);
    state.hover_pos = Some(pos);
    state.refresh_hover_target();
    match mouse.kind {
        MouseEventKind::ScrollUp => {
            if matches!(state.modal, Some(Modal::Settings(_))) {
                return crate::ui::input::settings::handle_settings_mouse_wheel(state, -3, pos);
            }
            if matches!(state.modal, Some(Modal::NewWorkspace(_))) {
                state.move_new_workspace_directory_selection(-1);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::Help)) {
                state.scroll_help(-3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::Usage(_))) {
                state.scroll_usage(-3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::QueuedMessages(_))) {
                state.scroll_queued_messages(-3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::ContextUsage(_))) {
                state.scroll_context_usage(-3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::SideQuestions(_))) {
                state.scroll_side_questions_detail(-3);
                return Vec::new();
            }
            if let Some(Modal::GitDiff(modal)) = &mut state.modal {
                let on_files = state
                    .layout
                    .modal
                    .as_ref()
                    .and_then(|m| m.git_diff_files_area)
                    .is_some_and(|area| area.contains(pos));
                if on_files {
                    modal.move_file(-1);
                } else {
                    modal.scroll_diff_up(3);
                }
                return Vec::new();
            }
            if let Some(Modal::Question(modal)) = &mut state.modal {
                modal.scroll = modal.scroll.saturating_sub(3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::PermissionDetail(_))) {
                state.scroll_permission_detail(-3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::CommandCenter(_))) {
                state.move_command_center_selection(-1);
                return Vec::new();
            }
            if let Some(Modal::Picker(picker)) = &mut state.modal {
                picker.move_selection(-1);
            } else if let Some(Modal::Rewind(modal)) = &mut state.modal {
                modal.move_selection(-1);
            } else if matches!(state.modal, Some(Modal::NewAgent(_))) {
                let target_focus = if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                    let target_focus = if let Some(layout) = &state.layout.modal {
                        let on_search =
                            layout.search_area.is_some_and(|area| {
                                mouse.row >= area.y && mouse.row < area.y + area.height
                            }) || layout.search_rows.iter().any(|(y, _)| *y == mouse.row);
                        if on_search {
                            ModalFocus::Search
                        } else if layout.provider_rows.iter().any(|(y, _)| *y == mouse.row) {
                            ModalFocus::Provider
                        } else if layout.model_rows.iter().any(|(y, _)| *y == mouse.row) {
                            ModalFocus::Model
                        } else {
                            modal.focus
                        }
                    } else {
                        modal.focus
                    };
                    modal.focus = target_focus;
                    target_focus
                } else {
                    ModalFocus::Search
                };
                match target_focus {
                    ModalFocus::Provider => return state.new_agent_move_provider(-1),
                    ModalFocus::Model => {
                        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                            modal.move_model(-1);
                        }
                    }
                    ModalFocus::Search => {
                        let count = match &state.modal {
                            Some(Modal::NewAgent(modal)) => {
                                modal.global_matches(&state.provider_models_cache).len()
                            }
                            _ => 0,
                        };
                        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                            modal.move_search(-1, count);
                        }
                    }
                    ModalFocus::Prompt => {}
                }
            } else if state.modal.is_none()
                && rect_contains(state.layout.composer_autocomplete_rect, pos)
            {
                state.move_composer_autocomplete_selection(-1);
                return Vec::new();
            } else if rect_contains(state.layout.tab_bar, pos) {
                return state.move_agent_tab(-1);
            } else if rect_contains(state.layout.sidebar, pos) {
                match state.active_sidebar_panel() {
                    SidebarPanelKind::BotDirectory => {
                        state.move_bot_directory_selection(-1);
                        return Vec::new();
                    }
                    SidebarPanelKind::History => {
                        if state
                            .history_panel()
                            .is_some_and(|modal| modal.confirm_archive.is_none())
                        {
                            state.move_history_selection(-1);
                        }
                        return Vec::new();
                    }
                    SidebarPanelKind::Schedules => {
                        state.schedules_handle_scroll(-1);
                        return Vec::new();
                    }
                    SidebarPanelKind::TaskBoard => {
                        if let Some(panel) = state.task_board_panel()
                            && panel.confirm_archive.is_none()
                        {
                            state.task_board_move_selection(-1);
                        }
                        return Vec::new();
                    }
                    SidebarPanelKind::Workspaces => return state.move_selection(-1),
                }
            } else {
                state.scroll_current_up(3);
            }
            Vec::new()
        }
        MouseEventKind::ScrollDown => {
            if matches!(state.modal, Some(Modal::Settings(_))) {
                return crate::ui::input::settings::handle_settings_mouse_wheel(state, 3, pos);
            }
            if matches!(state.modal, Some(Modal::NewWorkspace(_))) {
                state.move_new_workspace_directory_selection(1);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::Help)) {
                state.scroll_help(3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::Usage(_))) {
                state.scroll_usage(3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::QueuedMessages(_))) {
                state.scroll_queued_messages(3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::ContextUsage(_))) {
                state.scroll_context_usage(3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::SideQuestions(_))) {
                state.scroll_side_questions_detail(3);
                return Vec::new();
            }
            if let Some(Modal::GitDiff(modal)) = &mut state.modal {
                let on_files = state
                    .layout
                    .modal
                    .as_ref()
                    .and_then(|m| m.git_diff_files_area)
                    .is_some_and(|area| area.contains(pos));
                if on_files {
                    modal.move_file(1);
                } else {
                    modal.scroll_diff_down(3);
                }
                return Vec::new();
            }
            if let Some(Modal::Question(modal)) = &mut state.modal {
                modal.scroll = modal.scroll.saturating_add(3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::PermissionDetail(_))) {
                state.scroll_permission_detail(3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::CommandCenter(_))) {
                state.move_command_center_selection(1);
                return Vec::new();
            }
            if let Some(Modal::Picker(picker)) = &mut state.modal {
                picker.move_selection(1);
            } else if let Some(Modal::Rewind(modal)) = &mut state.modal {
                modal.move_selection(1);
            } else if matches!(state.modal, Some(Modal::NewAgent(_))) {
                let target_focus = if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                    let target_focus = if let Some(layout) = &state.layout.modal {
                        let on_search =
                            layout.search_area.is_some_and(|area| {
                                mouse.row >= area.y && mouse.row < area.y + area.height
                            }) || layout.search_rows.iter().any(|(y, _)| *y == mouse.row);
                        if on_search {
                            ModalFocus::Search
                        } else if layout.provider_rows.iter().any(|(y, _)| *y == mouse.row) {
                            ModalFocus::Provider
                        } else if layout.model_rows.iter().any(|(y, _)| *y == mouse.row) {
                            ModalFocus::Model
                        } else {
                            modal.focus
                        }
                    } else {
                        modal.focus
                    };
                    modal.focus = target_focus;
                    target_focus
                } else {
                    ModalFocus::Search
                };
                match target_focus {
                    ModalFocus::Provider => return state.new_agent_move_provider(1),
                    ModalFocus::Model => {
                        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                            modal.move_model(1);
                        }
                    }
                    ModalFocus::Search => {
                        let count = match &state.modal {
                            Some(Modal::NewAgent(modal)) => {
                                modal.global_matches(&state.provider_models_cache).len()
                            }
                            _ => 0,
                        };
                        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                            modal.move_search(1, count);
                        }
                    }
                    ModalFocus::Prompt => {}
                }
            } else if state.modal.is_none()
                && rect_contains(state.layout.composer_autocomplete_rect, pos)
            {
                state.move_composer_autocomplete_selection(1);
                return Vec::new();
            } else if rect_contains(state.layout.tab_bar, pos) {
                return state.move_agent_tab(1);
            } else if rect_contains(state.layout.sidebar, pos) {
                match state.active_sidebar_panel() {
                    SidebarPanelKind::BotDirectory => {
                        state.move_bot_directory_selection(1);
                        return Vec::new();
                    }
                    SidebarPanelKind::History => {
                        if state
                            .history_panel()
                            .is_some_and(|modal| modal.confirm_archive.is_none())
                        {
                            state.move_history_selection(1);
                        }
                        return Vec::new();
                    }
                    SidebarPanelKind::Schedules => {
                        state.schedules_handle_scroll(1);
                        return Vec::new();
                    }
                    SidebarPanelKind::TaskBoard => {
                        if let Some(panel) = state.task_board_panel()
                            && panel.confirm_archive.is_none()
                        {
                            state.task_board_move_selection(1);
                        }
                        return Vec::new();
                    }
                    SidebarPanelKind::Workspaces => return state.move_selection(1),
                }
            } else {
                state.scroll_current_down(3);
            }
            Vec::new()
        }
        MouseEventKind::Down(MouseButton::Left) => handle_left_click(state, pos),
        MouseEventKind::Down(MouseButton::Middle) if state.modal.is_none() => {
            if let Some((_, agent_id)) = state
                .layout
                .tab_items
                .iter()
                .find(|(rect, _)| rect.contains(pos))
                .cloned()
            {
                return state.close_agent_tab(agent_id);
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn handle_left_click(state: &mut AppState, pos: Position) -> Vec<Action> {
    if matches!(state.modal, Some(Modal::Settings(_))) {
        return crate::ui::input::settings::handle_settings_click(state, pos);
    }
    let target = state
        .layout
        .hit_map
        .hit_test(pos, state.modal.is_some())
        .map(|target| target.kind.clone());
    if let Some(kind) = target {
        return execute_click_target(state, kind);
    }

    if state.modal.is_some() {
        if matches!(state.modal, Some(Modal::Help)) {
            state.modal = None;
            return Vec::new();
        }
        let Some(modal_layout) = state.layout.modal.clone() else {
            return Vec::new();
        };
        if matches!(state.modal, Some(Modal::ShareFile(_))) {
            if !modal_layout.rect.contains(pos) {
                return state.close_share_file_modal();
            }
            return state.confirm_share_file_modal();
        }
        if matches!(state.modal, Some(Modal::Question(_))) {
            if !modal_layout.rect.contains(pos)
                && !matches!(
                    &state.modal,
                    Some(Modal::Question(modal)) if modal.submitting && !modal.uncertain
                )
            {
                state.close_question_modal_saving_draft();
            }
            return Vec::new();
        }
        if matches!(state.modal, Some(Modal::PermissionDetail(_))) {
            if !modal_layout.rect.contains(pos) {
                state.close_permission_detail_modal();
            }
            return Vec::new();
        }
        if matches!(&state.modal, Some(Modal::Rewind(modal)) if modal.pending) {
            return Vec::new();
        }
        if !modal_layout.rect.contains(pos) {
            state.modal = None;
        }
        return Vec::new();
    }

    if rect_contains(state.layout.sidebar, pos) {
        state.mode = InputMode::Normal;
        state.focus = Focus::Sidebar;
        return Vec::new();
    }
    if rect_contains(state.layout.timeline, pos) {
        state.mode = InputMode::Normal;
        state.focus = Focus::Timeline;
        return Vec::new();
    }
    Vec::new()
}

fn execute_click_target(state: &mut AppState, kind: ClickKind) -> Vec<Action> {
    match kind {
        ClickKind::NewWorkspaceDirectorySuggestion(index) => {
            state.apply_new_workspace_directory_suggestion(index)
        }
        ClickKind::SidebarWorkspaces => {
            state.modal = None;
            state.focus = Focus::Sidebar;
            state.mode = InputMode::Normal;
            state.open_workspaces_panel()
        }
        ClickKind::SidebarSearch => {
            state.modal = None;
            state.focus = Focus::Sidebar;
            state.mode = InputMode::Normal;
            state.open_command_center()
        }
        ClickKind::CommandCenterSearch => Vec::new(),
        ClickKind::CommandCenterScope => {
            if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
                let next = modal.scope.toggle();
                modal.set_scope(next);
                if modal.pending_debounce_ticks == Some(0) {
                    modal.pending_debounce_ticks = None;
                    return state.dispatch_command_center_file_search();
                }
            }
            Vec::new()
        }
        ClickKind::CommandCenterRow(index) => state.execute_command_center_index(index),
        ClickKind::GitDiffFileRow(index) => {
            if let Some(Modal::GitDiff(modal)) = &mut state.modal {
                modal.focus = crate::state::GitDiffFocus::Files;
                modal.select_file(index);
            }
            Vec::new()
        }
        ClickKind::GitDiffContent => {
            if let Some(Modal::GitDiff(modal)) = &mut state.modal {
                modal.focus = crate::state::GitDiffFocus::Diff;
            }
            Vec::new()
        }
        ClickKind::GitDiffMode => state.cycle_git_diff_compare_mode(),
        ClickKind::GitDiffRefresh => state.refresh_git_diff_modal(),
        ClickKind::SidebarTasks => {
            state.modal = None;
            state.focus = Focus::Sidebar;
            state.mode = InputMode::Normal;
            state.toggle_task_board_panel()
        }
        ClickKind::TaskBoardSearch => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Sidebar;
            state.task_board_focus_search();
            Vec::new()
        }
        ClickKind::TaskBoardRow(key) => {
            state.mode = InputMode::Normal;
            state.open_task_board_agent_for(key)
        }
        ClickKind::SidebarHistory => {
            state.modal = None;
            state.focus = Focus::Sidebar;
            state.mode = InputMode::Normal;
            state.toggle_history_panel()
        }
        ClickKind::HistorySearch => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Sidebar;
            state.focus_history_search();
            Vec::new()
        }
        ClickKind::HistoryRow(index) => {
            state.mode = InputMode::Normal;
            if let Some(modal) = state.history_panel_mut()
                && index < modal.entries.len()
            {
                modal.selected = index;
            }
            state.open_selected_history_entry()
        }
        ClickKind::SidebarSchedules => {
            state.modal = None;
            state.focus = Focus::Sidebar;
            state.mode = InputMode::Normal;
            state.toggle_schedules_panel()
        }
        ClickKind::ScheduleRow(index) => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Sidebar;
            if let Some(modal) = state.schedules_panel_mut() {
                modal.selected = index;
            }
            state.open_schedule_detail()
        }
        ClickKind::ScheduleRunRow(index) => {
            state.mode = InputMode::Normal;
            if let Some(modal) = state.schedules_panel_mut()
                && let Some(detail) = modal.detail.as_mut()
            {
                detail.selected_run = index;
            }
            state.activate_selected_schedule_run()
        }
        ClickKind::SidebarBot => {
            state.modal = None;
            state.focus = Focus::Sidebar;
            state.mode = InputMode::Normal;
            state.toggle_bot_directory()
        }
        ClickKind::SidebarSettings => state.open_settings_modal(),
        ClickKind::SettingsSearch
        | ClickKind::SettingsNavSection(_)
        | ClickKind::SettingsHostPicker
        | ClickKind::SettingsItem(_)
        | ClickKind::SettingsSubOption(_)
        | ClickKind::SettingsConfirmAccept
        | ClickKind::SettingsConfirmCancel
        | ClickKind::SettingsRetry => Vec::new(),
        ClickKind::BotSettingsButton => {
            state.mode = InputMode::Normal;
            state.open_bot_settings()
        }
        ClickKind::BotPauseToggle => {
            state.mode = InputMode::Normal;
            state.toggle_bot_pause()
        }
        ClickKind::BotWakeScopeOption(scope) => {
            state.mode = InputMode::Normal;
            let can_edit = state.active_bot().is_some_and(|modal| {
                modal.bot.as_ref().is_some_and(|bot| {
                    !bot.state.is_retired() && state.bot_can_edit_wake_scope(&modal.host_id, bot)
                })
            });
            if can_edit && let Some(modal) = state.active_bot_mut() {
                modal.wake_scope_focused = true;
            }
            state.set_bot_wake_scope(scope)
        }
        ClickKind::BotSetupWakeScope(scope) => {
            state.mode = InputMode::Normal;
            state.bot_editor_set_wake_scope(scope);
            Vec::new()
        }
        ClickKind::AgentIdCopy(agent_id) => {
            state.mode = InputMode::Normal;
            state.copy_agent_id(&agent_id)
        }
        ClickKind::FileCopyPath => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Timeline;
            state.copy_active_file_path()
        }
        ClickKind::BotTicketsButton | ClickKind::BotSettingsTickets => {
            state.mode = InputMode::Normal;
            state.open_bot_tickets()
        }
        ClickKind::BotTicketRow(index) => {
            state.mode = InputMode::Normal;
            state.bot_tickets_open_row(index)
        }
        ClickKind::BotTicketToggleClosed => {
            state.mode = InputMode::Normal;
            state.bot_tickets_toggle_closed()
        }
        ClickKind::BotTicketAgent(agent_id) => {
            state.mode = InputMode::Normal;
            state.bot_ticket_open_agent(&agent_id)
        }
        ClickKind::BotAgentConfigRow(index) => {
            state.mode = InputMode::Normal;
            state.bot_agent_config_select(index);
            Vec::new()
        }
        ClickKind::BotAgentConfigAdd => {
            state.mode = InputMode::Normal;
            state.open_bot_agent_config_add()
        }
        ClickKind::BotAgentConfigEdit(index) => {
            state.mode = InputMode::Normal;
            state.open_bot_agent_config_edit(Some(index))
        }
        ClickKind::BotAgentConfigRemove(index) => {
            state.mode = InputMode::Normal;
            state.remove_bot_agent_config(Some(index))
        }
        ClickKind::BotAgentConfigClearLegacy => {
            state.mode = InputMode::Normal;
            state.clear_bot_legacy_modes()
        }
        ClickKind::BotAgentConfigSearchArea => {
            state.mode = InputMode::Normal;
            if state.active_bot().is_some_and(|modal| modal.pending) {
                return Vec::new();
            }
            state.bot_agent_config_focus_search();
            Vec::new()
        }
        ClickKind::BotAgentConfigSearchRow(index) => {
            state.mode = InputMode::Normal;
            if state.active_bot().is_some_and(|modal| modal.pending) {
                return Vec::new();
            }
            if let Some(modal) = state.active_bot_mut()
                && let Some(editor) = modal.agent_config_editor.as_mut()
            {
                editor.field = BotAgentConfigField::Search;
                editor.search_idx = index;
            }
            state.bot_agent_config_choose_search_match()
        }
        ClickKind::BotAgentConfigProviderRow(index) => {
            state.mode = InputMode::Normal;
            state.bot_agent_config_select_provider(index)
        }
        ClickKind::BotAgentConfigModelRow(index) => {
            state.mode = InputMode::Normal;
            state.bot_agent_config_select_model(index)
        }
        ClickKind::BotSelfModelSearchArea => {
            state.mode = InputMode::Normal;
            if state.active_bot().is_some_and(|modal| modal.pending) {
                return Vec::new();
            }
            state.bot_editor_focus_search();
            Vec::new()
        }
        ClickKind::BotSelfModelSearchRow(index) => {
            state.mode = InputMode::Normal;
            if state.active_bot().is_some_and(|modal| modal.pending) {
                return Vec::new();
            }
            if let Some(modal) = state.active_bot_mut()
                && let Some(editor) = modal.editor.as_mut()
            {
                editor.field = BotEditorField::Search;
                editor.search_idx = index;
            }
            state.bot_editor_choose_search_match()
        }
        ClickKind::BotSelfModelProviderRow(index) => {
            state.mode = InputMode::Normal;
            state.bot_editor_select_provider(index)
        }
        ClickKind::BotSelfModelModelRow(index) => {
            state.mode = InputMode::Normal;
            state.bot_editor_select_model(index);
            Vec::new()
        }
        ClickKind::HeaderStatus | ClickKind::OnlineHeader => {
            state.mode = InputMode::Normal;
            state.open_online_modal();
            Vec::new()
        }
        ClickKind::HeaderAgentsCount
        | ClickKind::HeaderProcessCount
        | ClickKind::HeaderWorkingCount => Vec::new(),
        ClickKind::StatusUsageBadge => {
            state.mode = InputMode::Normal;
            state.open_usage_modal()
        }
        ClickKind::PendingBadge | ClickKind::PermissionNext => {
            state.mode = InputMode::Normal;
            state.select_next_pending()
        }
        ClickKind::PermissionAllow => {
            state.mode = InputMode::Normal;
            state.resolve_current_permission(true)
        }
        ClickKind::PermissionDeny => {
            state.mode = InputMode::Normal;
            state.resolve_current_permission(false)
        }
        ClickKind::PermissionDetails => {
            state.mode = InputMode::Normal;
            state.open_permission_detail_modal();
            Vec::new()
        }
        ClickKind::PermissionQuestionOpen => {
            state.mode = InputMode::Normal;
            state.open_question_modal();
            Vec::new()
        }
        ClickKind::PermissionModalPrev => state.cycle_permission_detail(-1),
        ClickKind::PermissionModalNext => state.cycle_permission_detail(1),
        ClickKind::PermissionModalPlanToggle => {
            state.toggle_permission_detail_plan();
            Vec::new()
        }
        ClickKind::PermissionModalCheckStatus => state.check_permission_detail_status(),
        ClickKind::PermissionModalAction(idx) => state.submit_permission_detail_action(idx),
        ClickKind::QuestionTab(idx) => {
            if let Some(Modal::Question(modal)) = &mut state.modal
                && modal.can_edit()
            {
                modal.set_active_question(idx);
            }
            Vec::new()
        }
        ClickKind::QuestionOption(idx) => {
            if let Some(Modal::Question(modal)) = &mut state.modal
                && modal.can_edit()
            {
                let active_idx = modal.active_idx;
                modal.focus = QuestionFocus::Options;
                modal.option_cursor = idx;
                modal.toggle_option(active_idx, idx);
            }
            Vec::new()
        }
        ClickKind::QuestionOtherInput => {
            if let Some(Modal::Question(modal)) = &mut state.modal
                && modal.can_edit()
            {
                modal.focus = QuestionFocus::TextInput;
            }
            Vec::new()
        }
        ClickKind::QuestionDismiss => state.dismiss_question_modal(),
        ClickKind::QuestionPrimary => {
            let (is_last, can_advance) = match &state.modal {
                Some(Modal::Question(modal)) => (
                    modal.is_last_question(),
                    modal.can_edit() && modal.active_question_answered(),
                ),
                _ => return Vec::new(),
            };
            if is_last {
                state.submit_question_modal()
            } else if can_advance {
                if let Some(Modal::Question(modal)) = &mut state.modal {
                    let next = modal.active_idx + 1;
                    modal.set_active_question(next);
                }
                Vec::new()
            } else {
                Vec::new()
            }
        }
        ClickKind::ComposerModel => {
            state.mode = InputMode::Normal;
            state.open_model_picker()
        }
        ClickKind::ComposerThinking => {
            state.mode = InputMode::Normal;
            state.open_thinking_picker()
        }
        ClickKind::ComposerMode => {
            state.mode = InputMode::Normal;
            state.open_mode_picker()
        }
        ClickKind::ComposerSubagents => {
            state.mode = InputMode::Normal;
            state.open_subagents_picker()
        }
        ClickKind::ComposerContextUsage => {
            state.mode = InputMode::Normal;
            state.open_context_usage_modal()
        }
        ClickKind::QueuedStatus => state.open_queued_messages_modal(),
        ClickKind::QuotaResumeConfirm => state.submit_quota_resume(),
        ClickKind::QuotaResumeCustom => {
            let was_editing = state
                .current_quota_resume_view()
                .is_some_and(|view| view.custom_edit);
            let actions = state.toggle_quota_custom_edit();
            if !was_editing {
                state.mode = InputMode::Normal;
            }
            actions
        }
        ClickKind::QuotaResumeCancel => state.cancel_quota_resume(),
        ClickKind::QuotaResumeRetry => state.retry_quota_list(),
        ClickKind::ComposerAutocompleteRow(index) => {
            state.apply_composer_autocomplete_index(index);
            Vec::new()
        }
        ClickKind::Composer => {
            if state.selected_agent.is_some() {
                state.mode = InputMode::Insert;
                return state.sync_composer_autocomplete();
            } else {
                state.status_message = "No agent selected".to_owned();
            }
            Vec::new()
        }
        ClickKind::TabNew => {
            state.mode = InputMode::Normal;
            state.open_new_agent_modal()
        }
        ClickKind::TabClose(agent_id) => {
            state.mode = InputMode::Normal;
            state.close_agent_tab(agent_id)
        }
        ClickKind::TabSelect(agent_id) => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Timeline;
            state.select_agent(agent_id)
        }
        ClickKind::SidebarHeader => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Sidebar;
            state.toggle_sidebar_group_mode();
            Vec::new()
        }
        ClickKind::SidebarGroup(group_key) => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Sidebar;
            state.toggle_sidebar_group(&group_key);
            Vec::new()
        }
        ClickKind::SidebarWorkspace(workspace_id) => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Sidebar;
            state.select_workspace(workspace_id)
        }
        ClickKind::SidebarBotEntry(index) => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Sidebar;
            state.select_bot_directory_entry(index)
        }
        ClickKind::BotChatCollapsed { key, anchor } => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Timeline;
            state.bot_toggle_collapsed_key(&key, anchor);
            Vec::new()
        }
        ClickKind::BotChatEntry { index } => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Timeline;
            state.bot_select_entry(index);
            Vec::new()
        }
        ClickKind::TimelineCollapsed { start, end } => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Timeline;
            toggle_collapsed_row(state, start, end);
            Vec::new()
        }
        ClickKind::TimelineRewind(index) => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Timeline;
            state.open_rewind_modal_for_entry(index)
        }
        ClickKind::TimelineFork(index) => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Timeline;
            state.open_fork_modal_for_entry(index)
        }
        ClickKind::TimelineCopyReply(index) => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Timeline;
            state.copy_assistant_reply_at(index)
        }
        ClickKind::BotCopyReply(index) => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Timeline;
            state.copy_bot_reply_at(index)
        }
        ClickKind::FileLink(index) => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Timeline;
            let target = state
                .layout
                .file_links
                .get(index)
                .map(|(_, target)| target.clone());
            match target {
                Some(target) => state.open_file_link(&target),
                None => Vec::new(),
            }
        }
        ClickKind::RewindOption(index) => {
            let selected = if let Some(Modal::Rewind(modal)) = &mut state.modal {
                modal.select_index(index)
            } else {
                false
            };
            if selected {
                state.rewind_enter_confirm();
            }
            Vec::new()
        }
        ClickKind::RewindConfirm => state.submit_rewind_modal(),
        ClickKind::RewindBack => {
            state.rewind_back_to_select();
            Vec::new()
        }
        ClickKind::RewindCancel => {
            if !matches!(&state.modal, Some(Modal::Rewind(modal)) if modal.pending) {
                state.modal = None;
            }
            Vec::new()
        }
        ClickKind::TimelineEntry { index, is_tool } => {
            state.mode = InputMode::Normal;
            state.focus = Focus::Timeline;
            if is_tool {
                toggle_timeline_entry(state, index);
            } else if let Some(view) = state.current_view_mut() {
                view.selected_entry = Some(index);
                view.selected_collapsed = None;
            }
            Vec::new()
        }
        ClickKind::OnlineChoice(index) => {
            if let Some(Modal::Online(modal)) = &mut state.modal {
                modal.choice = index;
            }
            state.confirm_online_modal()
        }
        ClickKind::PickerChoice(filtered_pos) => {
            if let Some(Modal::Picker(picker)) = &mut state.modal {
                picker.selected_idx = filtered_pos;
            }
            state.confirm_picker_selection()
        }
        ClickKind::NewAgentSearchArea => {
            if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                modal.focus = ModalFocus::Search;
            }
            Vec::new()
        }
        ClickKind::NewAgentSearchRow(index) => {
            if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                modal.search_idx = index;
            }
            state.choose_new_agent_search_match();
            Vec::new()
        }
        ClickKind::NewAgentProviderRow(index) => state.new_agent_select_provider(index),
        ClickKind::NewAgentModelRow(index) => {
            if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                modal.select_model(index);
            }
            Vec::new()
        }
        ClickKind::NewAgentPrompt => {
            if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                modal.focus = ModalFocus::Prompt;
            }
            Vec::new()
        }
        ClickKind::ShareFileConfirm => state.confirm_share_file_modal(),
    }
}

