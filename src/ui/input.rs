use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::state::timeline::{Row, TimelineMode, collapsed_segment_key, project_rows};
use crate::state::{
    Action, AppState, BotAgentConfigField, BotEditorField, BotPane, ClickKind, CommandCenterScope,
    Focus, HistoryFocus, InputMode, Modal, ModalFocus, PAGE_SCROLL_LINES, QuestionFocus,
    ScheduleField, SchedulesView, SidebarPanelKind, TaskBoardFocus, WorkspaceField,
};
use crate::ui::composer::Composer;
use crate::usage::UsageRange;

/// PageUp/PageDown step for fixed-height / list views.
const PAGE_STEP: isize = PAGE_SCROLL_LINES as isize;

pub fn handle_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);

    if state.modal.is_none() {
        if state
            .history_panel
            .as_deref()
            .is_some_and(|modal| modal.confirm_archive.is_some())
        {
            return handle_history_key(state, key);
        }
        if state
            .schedules_panel
            .as_deref()
            .is_some_and(|modal| modal.view == SchedulesView::ConfirmDelete)
        {
            return handle_schedules_key(state, key, ctrl, alt);
        }
        if state
            .task_board_panel
            .as_deref()
            .is_some_and(|panel| panel.confirm_archive.is_some())
        {
            return handle_task_board_key(state, key, ctrl, alt);
        }
    }

    if ctrl && key.code == KeyCode::Char('q') {
        state.should_quit = true;
        return vec![Action::Quit];
    }
    // In Insert-mode Composer editing, line-editing keys (Ctrl+B/F/K/D/H)
    // take precedence over global Ctrl shortcuts (sidebar toggle, Command Center).
    let composer_editing = state.modal.is_none()
        && state.mode == InputMode::Insert
        && state.active_bot().is_none_or(|modal| modal.view == BotPane::Chat)
        && state.active_file_tab().is_none();
    if ctrl && key.code == KeyCode::Char('b') && !composer_editing {
        state.sidebar_visible = !state.sidebar_visible;
        return Vec::new();
    }
    if ctrl
        && key.code == KeyCode::Char('k')
        && (state.modal.is_none() || matches!(state.modal, Some(Modal::CommandCenter(_))))
        && !composer_editing
    {
        return state.toggle_command_center();
    }
    let bot_text_input = state.modal.is_none()
        && state.active_bot().is_some_and(|modal| {
            modal.view == BotPane::MemoryEdit
                || (modal.view == BotPane::TicketDetail && modal.tickets.is_text_input_active())
        });
    if ctrl && key.code == KeyCode::Char('w') && state.modal.is_none() && !bot_text_input {
        return state.archive_current();
    }
    if ctrl && key.code == KeyCode::Char('c') {
        if state.current_agent_running() {
            return state.cancel_current();
        }
        state.should_quit = true;
        return vec![Action::Quit];
    }

    if state.modal.is_some() {
        return handle_modal_key(state, key, ctrl, alt);
    }

    // Bot subviews (settings/setup/memory/confirmation) own their keys; Bot
    // Chat shares the ordinary Agent Tab Normal/Insert paths below.
    if state
        .active_bot()
        .is_some_and(|modal| modal.view != BotPane::Chat)
    {
        return handle_bot_pane_key(state, key, ctrl, alt);
    }

    // File Tab in-file search or goto-line input owns keys while active.
    if state
        .active_file_tab()
        .is_some_and(|tab| tab.goto_line_active)
    {
        return handle_file_goto_line_key(state, key);
    }
    if state.active_file_tab().is_some_and(|tab| tab.search_active) {
        return handle_file_search_key(state, key);
    }

    if ctrl && key.code == KeyCode::Char('h') && state.mode == InputMode::Normal {
        return state.toggle_history_panel();
    }

    match state.mode {
        InputMode::Insert => handle_insert_key(state, key, ctrl, shift, alt),
        InputMode::Normal => {
            if state.sidebar_visible && state.focus == Focus::Sidebar {
                if state.is_task_board_open() {
                    return handle_task_board_key(state, key, ctrl, alt);
                }
                if state.is_history_open() {
                    return handle_history_key(state, key);
                }
                if state.is_schedules_open() {
                    return handle_schedules_key(state, key, ctrl, alt);
                }
            }
            handle_normal_key(state, key, ctrl, shift, alt)
        }
    }
}

fn handle_insert_key(
    state: &mut AppState,
    key: KeyEvent,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> Vec<Action> {
    match key.code {
        KeyCode::Esc => {
            if state.composer_autocomplete_overlay_active()
                && state.dismiss_composer_autocomplete()
            {
                return Vec::new();
            }
            state.reset_composer_autocomplete_ui();
            state.mode = InputMode::Normal;
            Vec::new()
        }
        KeyCode::Up if !ctrl && !alt && state.composer_autocomplete_overlay_active() => {
            if !state.move_composer_autocomplete_selection(-1) {
                state.composer.move_up();
                return state.sync_composer_autocomplete();
            }
            Vec::new()
        }
        KeyCode::Down if !ctrl && !alt && state.composer_autocomplete_overlay_active() => {
            if !state.move_composer_autocomplete_selection(1) {
                state.composer.move_down();
                return state.sync_composer_autocomplete();
            }
            Vec::new()
        }
        KeyCode::Tab if !ctrl && !alt => {
            if state.composer_autocomplete_overlay_active()
                && state.apply_composer_autocomplete_selection()
            {
                return Vec::new();
            }
            state.accept_prompt_suggestion();
            Vec::new()
        }
        KeyCode::Char('j') if ctrl => state.queue_current_composer(),
        KeyCode::Enter if shift || alt => {
            state.composer.insert_char('\n');
            state.sync_composer_autocomplete()
        }
        KeyCode::Enter => {
            if state.composer_autocomplete_overlay_active()
                && state.apply_composer_autocomplete_selection()
            {
                return Vec::new();
            }
            state.send_current_composer()
        }
        KeyCode::Backspace if alt => {
            state.remove_last_draft_attachment();
            Vec::new()
        }
        _ => {
            state.composer.apply_edit_key(&key);
            if ctrl && key.code == KeyCode::Char('u') {
                state.clear_draft_attachments();
            }
            state.sync_composer_autocomplete()
        }
    }
}

fn handle_modal_key(state: &mut AppState, key: KeyEvent, ctrl: bool, alt: bool) -> Vec<Action> {
    let is_help = matches!(state.modal, Some(Modal::Help));
    if is_help {
        let page_step = if state.help_page_rows == 0 {
            PAGE_STEP
        } else {
            (state.help_page_rows as usize).clamp(1, PAGE_SCROLL_LINES) as isize
        };
        match key.code {
            KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Enter => {
                state.modal = None;
                state.help_scroll = 0;
                state.help_page_rows = 0;
            }
            KeyCode::PageUp => state.scroll_help(-page_step),
            KeyCode::PageDown => state.scroll_help(page_step),
            KeyCode::Up | KeyCode::Char('k') => state.scroll_help(-1),
            KeyCode::Down | KeyCode::Char('j') => state.scroll_help(1),
            KeyCode::Home | KeyCode::Char('g') => state.help_scroll = 0,
            KeyCode::End | KeyCode::Char('G') => state.help_scroll = u16::MAX,
            _ => {}
        }
        return Vec::new();
    }

    if matches!(state.modal, Some(Modal::Online(_))) {
        return handle_online_key(state, key, ctrl, alt);
    }

    if matches!(state.modal, Some(Modal::Usage(_))) {
        return handle_usage_key(state, key);
    }

    if matches!(state.modal, Some(Modal::ContextUsage)) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('C' | 'q') | KeyCode::Enter => {
                state.modal = None;
                return Vec::new();
            }
            KeyCode::Char('u') => {
                state.modal = None;
                return state.open_usage_modal();
            }
            _ => return Vec::new(),
        }
    }

    if matches!(state.modal, Some(Modal::CommandCenter(_))) {
        return handle_command_center_key(state, key, ctrl, alt);
    }

    if matches!(
        state.modal,
        Some(Modal::RenameAgent(_) | Modal::RenameWorkspace(_))
    ) {
        return handle_rename_key(state, key);
    }

    if matches!(state.modal, Some(Modal::NewWorkspace(_))) {
        return handle_new_workspace_key(state, key, ctrl, alt);
    }

    if matches!(state.modal, Some(Modal::ArchiveWorkspace(_))) {
        return handle_archive_workspace_key(state, key);
    }

    if matches!(state.modal, Some(Modal::Rewind(_))) {
        return handle_rewind_key(state, key);
    }

    if matches!(state.modal, Some(Modal::Fork(_))) {
        return handle_fork_key(state, key);
    }

    if matches!(state.modal, Some(Modal::ShareFile(_))) {
        return handle_share_file_key(state, key);
    }

    if matches!(state.modal, Some(Modal::Question(_))) {
        return handle_question_key(state, key, ctrl, alt);
    }

    if matches!(state.modal, Some(Modal::PermissionDetail(_))) {
        return handle_permission_detail_key(state, key);
    }

    if matches!(state.modal, Some(Modal::GitDiff(_))) {
        return handle_git_diff_key(state, key, ctrl);
    }

    if matches!(state.modal, Some(Modal::Picker(_))) {
        match key.code {
            KeyCode::Esc => {
                state.modal = None;
                return Vec::new();
            }
            KeyCode::Enter => return state.confirm_picker_selection(),
            KeyCode::PageUp => {
                if let Some(Modal::Picker(picker)) = &mut state.modal {
                    picker.move_selection_page(-PAGE_STEP);
                }
                return Vec::new();
            }
            KeyCode::PageDown => {
                if let Some(Modal::Picker(picker)) = &mut state.modal {
                    picker.move_selection_page(PAGE_STEP);
                }
                return Vec::new();
            }
            KeyCode::Up => {
                if let Some(Modal::Picker(picker)) = &mut state.modal {
                    picker.move_selection(-1);
                }
                return Vec::new();
            }
            KeyCode::Down => {
                if let Some(Modal::Picker(picker)) = &mut state.modal {
                    picker.move_selection(1);
                }
                return Vec::new();
            }
            KeyCode::Backspace => {
                if let Some(Modal::Picker(picker)) = &mut state.modal {
                    picker.filter.pop();
                    picker.selected_idx = 0;
                }
                return Vec::new();
            }
            KeyCode::Char(ch) if !ctrl && !alt => {
                if let Some(Modal::Picker(picker)) = &mut state.modal {
                    picker.filter.push(ch);
                    picker.selected_idx = 0;
                }
                return Vec::new();
            }
            _ => return Vec::new(),
        }
    }

    if key.code == KeyCode::Esc {
        state.modal = None;
        return Vec::new();
    }
    if (ctrl && matches!(key.code, KeyCode::Char('s') | KeyCode::Enter))
        || (alt && key.code == KeyCode::Enter)
    {
        return state.submit_new_agent_modal();
    }
    match key.code {
        KeyCode::Tab => {
            if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                modal.cycle_focus(false);
            }
            return Vec::new();
        }
        KeyCode::BackTab => {
            if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                modal.cycle_focus(true);
            }
            return Vec::new();
        }
        _ => {}
    }

    let focus = match &state.modal {
        Some(Modal::NewAgent(modal)) => modal.focus,
        _ => return Vec::new(),
    };
    match focus {
        ModalFocus::Provider => match key.code {
            KeyCode::Up | KeyCode::Char('k') => state.new_agent_move_provider(-1),
            KeyCode::Down | KeyCode::Char('j') => state.new_agent_move_provider(1),
            KeyCode::PageUp => state.new_agent_move_provider_page(-PAGE_STEP),
            KeyCode::PageDown => state.new_agent_move_provider_page(PAGE_STEP),
            KeyCode::Enter => {
                if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                    modal.focus = ModalFocus::Model;
                }
                Vec::new()
            }
            _ => Vec::new(),
        },
        ModalFocus::Model => {
            match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                        modal.move_model(-1);
                    }
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                        modal.move_model(1);
                    }
                }
                KeyCode::PageUp => state.new_agent_move_model_page(-PAGE_STEP),
                KeyCode::PageDown => state.new_agent_move_model_page(PAGE_STEP),
                KeyCode::Enter => {
                    if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                        modal.focus = ModalFocus::Prompt;
                    }
                }
                _ => {}
            }
            Vec::new()
        }
        ModalFocus::Search => {
            match key.code {
                KeyCode::Up => state.move_new_agent_search(-1),
                KeyCode::Down => state.move_new_agent_search(1),
                KeyCode::PageUp => state.move_new_agent_search_page(-PAGE_STEP),
                KeyCode::PageDown => state.move_new_agent_search_page(PAGE_STEP),
                KeyCode::Enter => {
                    state.choose_new_agent_search_match();
                }
                KeyCode::Backspace => {
                    if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                        modal.search_filter.pop();
                        modal.search_idx = 0;
                    }
                }
                KeyCode::Char(ch) if !ctrl && !alt => {
                    if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                        modal.search_filter.push(ch);
                        modal.search_idx = 0;
                    }
                }
                _ => {}
            }
            Vec::new()
        }
        ModalFocus::Prompt => {
            if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                if key.code == KeyCode::Enter {
                    modal.prompt.insert_char('\n');
                } else {
                    modal.prompt.apply_edit_key(&key);
                }
            }
            Vec::new()
        }
    }
}

fn handle_git_diff_key(state: &mut AppState, key: KeyEvent, ctrl: bool) -> Vec<Action> {
    use crate::state::GitDiffFocus;

    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.modal = None;
            return Vec::new();
        }
        KeyCode::Tab | KeyCode::BackTab => {
            if let Some(Modal::GitDiff(modal)) = &mut state.modal {
                modal.toggle_focus();
            }
            return Vec::new();
        }
        KeyCode::Char('r') => return state.refresh_git_diff_modal(),
        KeyCode::Char('m') => return state.cycle_git_diff_compare_mode(),
        KeyCode::Char('w') => return state.toggle_git_diff_ignore_whitespace(),
        KeyCode::Char('W') => {
            if let Some(Modal::GitDiff(modal)) = &mut state.modal {
                modal.toggle_wrap();
                let label = if modal.wrap { "开启" } else { "关闭" };
                state.status_message = format!("Diff 软换行已{label}");
            }
            return Vec::new();
        }
        KeyCode::Char('[') => {
            if let Some(Modal::GitDiff(modal)) = &mut state.modal {
                modal.move_file(-1);
            }
            return Vec::new();
        }
        KeyCode::Char(']') => {
            if let Some(Modal::GitDiff(modal)) = &mut state.modal {
                modal.move_file(1);
            }
            return Vec::new();
        }
        _ => {}
    }

    let Some(Modal::GitDiff(modal)) = &mut state.modal else {
        return Vec::new();
    };
    match modal.focus {
        GitDiffFocus::Files => match key.code {
            KeyCode::Char('j') | KeyCode::Down => modal.move_file(1),
            KeyCode::Char('k') | KeyCode::Up => modal.move_file(-1),
            KeyCode::PageDown => modal.move_file(PAGE_STEP),
            KeyCode::PageUp => modal.move_file(-PAGE_STEP),
            KeyCode::Home | KeyCode::Char('g') => modal.file_home(),
            KeyCode::End | KeyCode::Char('G') => modal.file_end(),
            KeyCode::Enter | KeyCode::Char('l') | KeyCode::Right => {
                modal.focus = GitDiffFocus::Diff;
            }
            _ => {}
        },
        GitDiffFocus::Diff => match key.code {
            KeyCode::Char('d') if ctrl => modal.half_page_down_diff(),
            KeyCode::Char('u') if ctrl => modal.half_page_up_diff(),
            KeyCode::Char('j') | KeyCode::Down => modal.scroll_diff_down(1),
            KeyCode::Char('k') | KeyCode::Up => modal.scroll_diff_up(1),
            KeyCode::PageDown => modal.page_down_diff(),
            KeyCode::PageUp => modal.page_up_diff(),
            KeyCode::Home | KeyCode::Char('g') => modal.diff_home(),
            KeyCode::End | KeyCode::Char('G') => modal.diff_end(),
            KeyCode::Char('l') | KeyCode::Right => modal.scroll_diff_right(4),
            KeyCode::Char('h') | KeyCode::Left => {
                if modal.diff_scroll_x > 0 && !modal.wrap {
                    modal.scroll_diff_left(4);
                } else {
                    modal.focus = GitDiffFocus::Files;
                }
            }
            _ => {}
        },
    }
    Vec::new()
}

fn handle_usage_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => state.modal = None,
        KeyCode::Up | KeyCode::Char('k') => state.move_usage_selection(-1),
        KeyCode::Down | KeyCode::Char('j') => state.move_usage_selection(1),
        KeyCode::PageUp => state.scroll_usage(-PAGE_STEP),
        KeyCode::PageDown => state.scroll_usage(PAGE_STEP),
        KeyCode::Home | KeyCode::Char('g') => state.usage_scroll_home(),
        KeyCode::End | KeyCode::Char('G') => state.usage_scroll_end(),
        KeyCode::Char(' ') => state.toggle_usage_pin(),
        KeyCode::Char('r') => return state.refresh_usage_modal(),
        KeyCode::Char('t') => state.toggle_usage_display(),
        KeyCode::Tab | KeyCode::Char(']') => return state.cycle_usage_range(true),
        KeyCode::BackTab | KeyCode::Char('[') => return state.cycle_usage_range(false),
        KeyCode::Char('1') => return state.set_usage_range(UsageRange::Hours24),
        KeyCode::Char('2') => return state.set_usage_range(UsageRange::Days7),
        KeyCode::Char('3') => return state.set_usage_range(UsageRange::Days30),
        _ => {}
    }
    Vec::new()
}

fn handle_command_center_key(
    state: &mut AppState,
    key: KeyEvent,
    ctrl: bool,
    alt: bool,
) -> Vec<Action> {
    match key.code {
        KeyCode::Esc => {
            state.modal = None;
            Vec::new()
        }
        KeyCode::Enter => state.confirm_command_center_selection(),
        KeyCode::Char('i' | 'I') if ctrl => state.insert_command_center_file_selection(),
        KeyCode::Tab | KeyCode::BackTab => {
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
        KeyCode::Up => {
            state.move_command_center_selection(-1);
            Vec::new()
        }
        KeyCode::Down => {
            state.move_command_center_selection(1);
            Vec::new()
        }
        KeyCode::Char('p') if ctrl => {
            state.move_command_center_selection(-1);
            Vec::new()
        }
        KeyCode::Char('n') if ctrl => {
            state.move_command_center_selection(1);
            Vec::new()
        }
        KeyCode::Char('k' | 'K') if alt => {
            state.move_command_center_selection(-1);
            Vec::new()
        }
        KeyCode::Char('j' | 'J') if alt => {
            state.move_command_center_selection(1);
            Vec::new()
        }
        KeyCode::PageUp => {
            state.move_command_center_selection_page(-PAGE_STEP);
            Vec::new()
        }
        KeyCode::PageDown => {
            state.move_command_center_selection_page(PAGE_STEP);
            Vec::new()
        }
        KeyCode::Backspace => {
            let switched_back = if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
                if modal.query.is_empty() && modal.scope == CommandCenterScope::Files {
                    modal.set_scope(CommandCenterScope::All);
                    true
                } else {
                    let before = modal.query.text().to_owned();
                    modal.query.apply_edit_key(&key);
                    if modal.query.text() != before {
                        modal.on_query_changed();
                    }
                    false
                }
            } else {
                false
            };
            let _ = switched_back;
            Vec::new()
        }
        _ => {
            if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
                let before = modal.query.text().to_owned();
                modal.query.apply_edit_key(&key);
                if modal.query.text() != before {
                    modal.on_query_changed();
                }
            }
            Vec::new()
        }
    }
}

fn handle_history_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    let (focus, confirming) = match state.history_panel.as_deref() {
        Some(modal) => (modal.focus, modal.confirm_archive.is_some()),
        None => return Vec::new(),
    };
    if confirming {
        return match key.code {
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                state.cancel_history_archive();
                Vec::new()
            }
            KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                state.confirm_history_archive()
            }
            _ => Vec::new(),
        };
    }
    if focus == HistoryFocus::Search {
        return match key.code {
            KeyCode::Esc => {
                if let Some(modal) = state.history_panel.as_mut() {
                    modal.focus = HistoryFocus::List;
                    modal.error = None;
                }
                Vec::new()
            }
            KeyCode::Enter => state.submit_history_search(),
            _ => {
                if let Some(modal) = state.history_panel.as_mut() {
                    modal.search.apply_edit_key(&key);
                    modal.error = None;
                }
                Vec::new()
            }
        };
    }
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.close_history_panel();
            Vec::new()
        }
        KeyCode::Char('j') | KeyCode::Down => {
            state.move_history_selection(1);
            Vec::new()
        }
        KeyCode::Char('k') | KeyCode::Up => {
            state.move_history_selection(-1);
            Vec::new()
        }
        KeyCode::PageDown => {
            state.move_history_selection(PAGE_STEP);
            Vec::new()
        }
        KeyCode::PageUp => {
            state.move_history_selection(-PAGE_STEP);
            Vec::new()
        }
        KeyCode::Char('g') | KeyCode::Home => {
            state.history_selection_home();
            Vec::new()
        }
        KeyCode::Char('G') | KeyCode::End => {
            state.history_selection_end();
            Vec::new()
        }
        KeyCode::Enter => state.open_selected_history_entry(),
        KeyCode::Char('/') => {
            state.focus_history_search();
            Vec::new()
        }
        KeyCode::Tab => state.cycle_history_host_filter(true),
        KeyCode::BackTab => state.cycle_history_host_filter(false),
        KeyCode::Char('r') => state.refresh_history_modal(),
        KeyCode::Char('+') | KeyCode::Char('=') => state.load_more_history(),
        KeyCode::Char('a') => state.request_archive_selected_history(),
        KeyCode::Char('u') => state.request_unarchive_selected_history(),
        KeyCode::Char('x') => state.clear_history_search(),
        _ => Vec::new(),
    }
}

fn handle_task_board_key(
    state: &mut AppState,
    key: KeyEvent,
    ctrl: bool,
    _alt: bool,
) -> Vec<Action> {
    let Some(panel) = state.task_board_panel.as_deref() else {
        return Vec::new();
    };
    if panel.confirm_archive.is_some() {
        return match key.code {
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                state.task_board_cancel_archive();
                Vec::new()
            }
            KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                state.task_board_confirm_archive()
            }
            _ => Vec::new(),
        };
    }
    if panel.focus == TaskBoardFocus::Search {
        return match key.code {
            KeyCode::Esc => {
                if let Some(panel) = state.task_board_panel.as_mut() {
                    panel.focus = TaskBoardFocus::List;
                    panel.error = None;
                }
                Vec::new()
            }
            KeyCode::Enter => {
                state.task_board_submit_search();
                Vec::new()
            }
            _ => {
                if let Some(panel) = state.task_board_panel.as_mut() {
                    panel.search.apply_edit_key(&key);
                    panel.error = None;
                }
                Vec::new()
            }
        };
    }
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('K') => {
            state.close_task_board_panel();
            Vec::new()
        }
        KeyCode::Char('j') | KeyCode::Down => {
            state.task_board_move_selection(1);
            Vec::new()
        }
        KeyCode::Char('k') | KeyCode::Up => {
            state.task_board_move_selection(-1);
            Vec::new()
        }
        KeyCode::PageDown => {
            state.task_board_move_selection_page(PAGE_STEP);
            Vec::new()
        }
        KeyCode::PageUp => {
            state.task_board_move_selection_page(-PAGE_STEP);
            Vec::new()
        }
        KeyCode::Char('g') | KeyCode::Home => {
            state.task_board_selection_home();
            Vec::new()
        }
        KeyCode::Char('G') | KeyCode::End => {
            state.task_board_selection_end();
            Vec::new()
        }
        KeyCode::Enter | KeyCode::Char('o') => state.task_board_open_selected_agent(),
        KeyCode::Char('/') => {
            state.task_board_focus_search();
            Vec::new()
        }
        KeyCode::Char('x') => state.task_board_cancel_selected(),
        KeyCode::Char(' ') => state.task_board_clear_selected_attention(),
        KeyCode::Char('a') => state.task_board_request_archive(),
        KeyCode::Char('c') => {
            state.task_board_toggle_children();
            Vec::new()
        }
        KeyCode::Char('s') => {
            state.task_board_toggle_sort();
            Vec::new()
        }
        KeyCode::Char('r') => state.task_board_refresh(),
        KeyCode::Tab => {
            state.task_board_cycle_host_filter(true);
            Vec::new()
        }
        KeyCode::BackTab => {
            state.task_board_cycle_host_filter(false);
            Vec::new()
        }
        KeyCode::Char('p') => {
            state.task_board_cycle_project_filter(true);
            Vec::new()
        }
        KeyCode::Char('P') => {
            state.task_board_cycle_project_filter(false);
            Vec::new()
        }
        KeyCode::Char('u') if ctrl => {
            state.task_board_clear_search();
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn handle_bot_pane_key(state: &mut AppState, key: KeyEvent, ctrl: bool, alt: bool) -> Vec<Action> {
    let view = match state.active_bot() {
        Some(modal) => modal.view,
        None => return Vec::new(),
    };
    match view {
        BotPane::Chat => Vec::new(),
        BotPane::Settings => match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                state.open_bot_chat();
                Vec::new()
            }
            KeyCode::Down | KeyCode::Char('j') => {
                state.bot_scroll(1);
                Vec::new()
            }
            KeyCode::Up | KeyCode::Char('k') => {
                state.bot_scroll(-1);
                Vec::new()
            }
            KeyCode::PageDown => {
                state.bot_scroll(PAGE_STEP);
                Vec::new()
            }
            KeyCode::PageUp => {
                state.bot_scroll(-PAGE_STEP);
                Vec::new()
            }
            KeyCode::Home | KeyCode::Char('g') => {
                state.bot_scroll_home();
                Vec::new()
            }
            KeyCode::End | KeyCode::Char('G') => {
                state.bot_scroll_end();
                Vec::new()
            }
            KeyCode::Char('e') => state.open_bot_model_editor(),
            KeyCode::Char('m') => state.open_bot_memory_edit(),
            KeyCode::Char('a') => state.open_bot_agent_config_add(),
            KeyCode::Char('[') => {
                state.bot_agent_config_move_selection(-1);
                Vec::new()
            }
            KeyCode::Char(']') => {
                state.bot_agent_config_move_selection(1);
                Vec::new()
            }
            KeyCode::Enter | KeyCode::Char('E') => state.open_bot_agent_config_edit(None),
            KeyCode::Char('x') | KeyCode::Delete => state.remove_bot_agent_config(None),
            KeyCode::Char('X') => state.clear_bot_legacy_modes(),
            KeyCode::Char(' ') => state.toggle_bot_pause(),
            KeyCode::Char('R') => {
                state.open_bot_confirm_reset();
                Vec::new()
            }
            KeyCode::Char('d') => {
                state.open_bot_confirm_remove();
                Vec::new()
            }
            KeyCode::Char('r') => state.refresh_bot_modal(),
            KeyCode::Char('t') | KeyCode::Char('T') => state.open_bot_tickets(),
            KeyCode::Char('s') => state.open_bot_settings(),
            KeyCode::Char('c') => {
                state.open_bot_chat();
                Vec::new()
            }
            _ => Vec::new(),
        },
        BotPane::Tickets => match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                state.close_bot_tickets();
                Vec::new()
            }
            KeyCode::Down | KeyCode::Char('j') => {
                state.bot_tickets_move(1);
                Vec::new()
            }
            KeyCode::Up | KeyCode::Char('k') => {
                state.bot_tickets_move(-1);
                Vec::new()
            }
            KeyCode::PageDown => {
                state.bot_tickets_move(PAGE_STEP);
                Vec::new()
            }
            KeyCode::PageUp => {
                state.bot_tickets_move(-PAGE_STEP);
                Vec::new()
            }
            KeyCode::Home | KeyCode::Char('g') => {
                state.bot_tickets_home();
                Vec::new()
            }
            KeyCode::End | KeyCode::Char('G') => {
                state.bot_tickets_end();
                Vec::new()
            }
            KeyCode::Enter => state.bot_tickets_open_selected(),
            KeyCode::Char('c') => state.bot_tickets_toggle_closed(),
            KeyCode::Char('r') => state.bot_tickets_refresh(),
            _ => Vec::new(),
        },
        BotPane::TicketDetail => {
            if state
                .active_bot()
                .is_some_and(|modal| modal.tickets.action_pending)
            {
                return Vec::new();
            }
            let input_mode = state
                .active_bot()
                .and_then(|modal| modal.tickets.input_mode.clone());
            match input_mode {
                Some(crate::state::BotTicketInputMode::ConfirmClose { .. }) => match key.code {
                    KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                        state.bot_ticket_submit_input()
                    }
                    KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                        state.bot_ticket_cancel_input();
                        Vec::new()
                    }
                    _ => Vec::new(),
                },
                Some(
                    crate::state::BotTicketInputMode::Answer
                    | crate::state::BotTicketInputMode::CloseOutcome { .. },
                ) => {
                    if key.code == KeyCode::Esc {
                        state.bot_ticket_cancel_input();
                        return Vec::new();
                    }
                    if key.code == KeyCode::Enter
                        || (ctrl && matches!(key.code, KeyCode::Char('s') | KeyCode::Enter))
                        || (alt && key.code == KeyCode::Enter)
                    {
                        return state.bot_ticket_submit_input();
                    }
                    if let Some(modal) = state.active_bot_mut() {
                        modal.tickets.input.apply_edit_key(&key);
                        modal.tickets.action_error = None;
                    }
                    Vec::new()
                }
                None => match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => {
                        state.bot_ticket_back_to_list();
                        Vec::new()
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        state.bot_ticket_detail_scroll(1);
                        Vec::new()
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        state.bot_ticket_detail_scroll(-1);
                        Vec::new()
                    }
                    KeyCode::PageDown => {
                        state.bot_ticket_detail_scroll(PAGE_STEP);
                        Vec::new()
                    }
                    KeyCode::PageUp => {
                        state.bot_ticket_detail_scroll(-PAGE_STEP);
                        Vec::new()
                    }
                    KeyCode::Home | KeyCode::Char('g') => {
                        state.bot_ticket_detail_home();
                        Vec::new()
                    }
                    KeyCode::End | KeyCode::Char('G') => {
                        state.bot_ticket_detail_end();
                        Vec::new()
                    }
                    KeyCode::Char('w') => {
                        state.bot_ticket_start_answer();
                        Vec::new()
                    }
                    KeyCode::Char('d') => state.bot_ticket_start_update("done"),
                    KeyCode::Char('x') => state.bot_ticket_start_update("cancelled"),
                    KeyCode::Char('f') => state.bot_ticket_start_update("failed"),
                    KeyCode::Char('o') => state.bot_ticket_start_update("open"),
                    KeyCode::Char('r') => state.bot_tickets_refresh(),
                    _ => Vec::new(),
                },
            }
        }
        BotPane::AgentConfigEdit => {
            if state.active_bot().is_some_and(|modal| modal.pending) {
                return Vec::new();
            }
            if key.code == KeyCode::Esc {
                state.bot_agent_config_close_editor();
                return Vec::new();
            }
            if (ctrl && matches!(key.code, KeyCode::Char('s') | KeyCode::Enter))
                || (alt && key.code == KeyCode::Enter)
            {
                return state.bot_agent_config_submit();
            }
            if ctrl && key.code == KeyCode::Char('u') {
                state.bot_agent_config_search_clear();
                return Vec::new();
            }
            let field = state
                .active_bot()
                .and_then(|modal| modal.agent_config_editor.as_ref())
                .map(|editor| editor.field);
            let Some(field) = field else {
                return Vec::new();
            };
            if field == BotAgentConfigField::Search {
                return match key.code {
                    KeyCode::Tab => {
                        state.bot_agent_config_cycle_field(false);
                        Vec::new()
                    }
                    KeyCode::BackTab => {
                        state.bot_agent_config_cycle_field(true);
                        Vec::new()
                    }
                    KeyCode::Up => {
                        state.bot_agent_config_move_search(-1);
                        Vec::new()
                    }
                    KeyCode::Down => {
                        state.bot_agent_config_move_search(1);
                        Vec::new()
                    }
                    KeyCode::PageUp => {
                        state.bot_agent_config_move_search_page(-PAGE_STEP);
                        Vec::new()
                    }
                    KeyCode::PageDown => {
                        state.bot_agent_config_move_search_page(PAGE_STEP);
                        Vec::new()
                    }
                    KeyCode::Enter => state.bot_agent_config_choose_search_match(),
                    KeyCode::Backspace => {
                        state.bot_agent_config_search_backspace();
                        Vec::new()
                    }
                    KeyCode::Char('u') if ctrl => {
                        state.bot_agent_config_search_clear();
                        Vec::new()
                    }
                    KeyCode::Char(ch) if !ctrl && !alt => {
                        state.bot_agent_config_search_push(ch);
                        Vec::new()
                    }
                    _ => Vec::new(),
                };
            }
            match key.code {
                KeyCode::Tab => {
                    state.bot_agent_config_cycle_field(false);
                    Vec::new()
                }
                KeyCode::BackTab => {
                    state.bot_agent_config_cycle_field(true);
                    Vec::new()
                }
                KeyCode::Char('/') if !ctrl && !alt => {
                    state.bot_agent_config_focus_search();
                    Vec::new()
                }
                KeyCode::Up | KeyCode::Char('k') | KeyCode::Left => {
                    state.bot_agent_config_move_option(-1)
                }
                KeyCode::Down | KeyCode::Char('j') | KeyCode::Right | KeyCode::Char(' ') => {
                    state.bot_agent_config_move_option(1)
                }
                KeyCode::Enter => state.bot_agent_config_enter(),
                KeyCode::Char('r') if !ctrl && !alt => state.bot_agent_config_retry_features(),
                KeyCode::Char(ch) if !ctrl && !alt => {
                    state.bot_agent_config_focus_search();
                    state.bot_agent_config_search_push(ch);
                    Vec::new()
                }
                _ => Vec::new(),
            }
        }
        BotPane::Setup => {
            let (pending, editor) = match state.active_bot() {
                Some(modal) => (
                    modal.pending,
                    modal
                        .editor
                        .as_ref()
                        .map(|editor| (editor.editing, editor.field)),
                ),
                None => return Vec::new(),
            };
            if pending {
                return Vec::new();
            }
            if key.code == KeyCode::Esc {
                if editor.is_some_and(|(editing, _)| editing) {
                    if let Some(modal) = state.active_bot_mut() {
                        modal.view = BotPane::Settings;
                        modal.editor = None;
                        modal.error = None;
                    }
                    return Vec::new();
                } else {
                    return state.close_bot_tab();
                }
            }
            if (ctrl && matches!(key.code, KeyCode::Char('s') | KeyCode::Enter))
                || (alt && key.code == KeyCode::Enter)
            {
                return state.bot_editor_submit();
            }
            if ctrl && key.code == KeyCode::Char('u') {
                state.bot_editor_search_clear();
                return Vec::new();
            }
            if editor.map(|(_, field)| field) == Some(BotEditorField::Search) {
                return match key.code {
                    KeyCode::Tab => {
                        state.bot_editor_cycle_field(false);
                        Vec::new()
                    }
                    KeyCode::BackTab => {
                        state.bot_editor_cycle_field(true);
                        Vec::new()
                    }
                    KeyCode::Up => {
                        state.bot_editor_move_search(-1);
                        Vec::new()
                    }
                    KeyCode::Down => {
                        state.bot_editor_move_search(1);
                        Vec::new()
                    }
                    KeyCode::PageUp => {
                        state.bot_editor_move_search_page(-PAGE_STEP);
                        Vec::new()
                    }
                    KeyCode::PageDown => {
                        state.bot_editor_move_search_page(PAGE_STEP);
                        Vec::new()
                    }
                    KeyCode::Enter => state.bot_editor_choose_search_match(),
                    KeyCode::Backspace => {
                        state.bot_editor_search_backspace();
                        Vec::new()
                    }
                    KeyCode::Char(ch) if !ctrl && !alt => {
                        state.bot_editor_search_push(ch);
                        Vec::new()
                    }
                    _ => Vec::new(),
                };
            }
            match key.code {
                KeyCode::Tab => {
                    state.bot_editor_cycle_field(false);
                    Vec::new()
                }
                KeyCode::BackTab => {
                    state.bot_editor_cycle_field(true);
                    Vec::new()
                }
                KeyCode::Up | KeyCode::Char('k') => match editor.map(|(_, field)| field) {
                    Some(BotEditorField::Provider) => state.bot_editor_move_provider(-1),
                    Some(BotEditorField::Model) => {
                        state.bot_editor_move_model(-1);
                        Vec::new()
                    }
                    _ => Vec::new(),
                },
                KeyCode::Down | KeyCode::Char('j') => match editor.map(|(_, field)| field) {
                    Some(BotEditorField::Provider) => state.bot_editor_move_provider(1),
                    Some(BotEditorField::Model) => {
                        state.bot_editor_move_model(1);
                        Vec::new()
                    }
                    _ => Vec::new(),
                },
                KeyCode::PageUp => match editor.map(|(_, field)| field) {
                    Some(BotEditorField::Provider) => {
                        state.bot_editor_move_provider_page(-PAGE_STEP)
                    }
                    Some(BotEditorField::Model) => {
                        state.bot_editor_move_model_page(-PAGE_STEP);
                        Vec::new()
                    }
                    _ => Vec::new(),
                },
                KeyCode::PageDown => match editor.map(|(_, field)| field) {
                    Some(BotEditorField::Provider) => {
                        state.bot_editor_move_provider_page(PAGE_STEP)
                    }
                    Some(BotEditorField::Model) => {
                        state.bot_editor_move_model_page(PAGE_STEP);
                        Vec::new()
                    }
                    _ => Vec::new(),
                },
                KeyCode::Enter => match editor.map(|(_, field)| field) {
                    Some(BotEditorField::Provider) => {
                        if let Some(modal) = state.active_bot_mut()
                            && let Some(editor) = &mut modal.editor
                        {
                            editor.field = BotEditorField::Model;
                        }
                        Vec::new()
                    }
                    Some(BotEditorField::Model) => state.bot_editor_submit(),
                    _ => Vec::new(),
                },
                KeyCode::Char('/') if !ctrl && !alt => {
                    state.bot_editor_focus_search();
                    Vec::new()
                }
                KeyCode::Char(ch) if !ctrl && !alt => {
                    state.bot_editor_focus_search();
                    state.bot_editor_search_push(ch);
                    Vec::new()
                }
                _ => Vec::new(),
            }
        }
        BotPane::MemoryEdit => {
            let pending = state.active_bot().is_some_and(|modal| modal.pending);
            match key.code {
                KeyCode::Esc if !pending => {
                    if let Some(modal) = state.active_bot_mut() {
                        modal.view = BotPane::Settings;
                        modal.error = None;
                    }
                    Vec::new()
                }
                KeyCode::Char('s') if ctrl => state.save_bot_memory(),
                KeyCode::Enter if ctrl || alt => state.save_bot_memory(),
                KeyCode::PageUp => {
                    state.bot_scroll(-PAGE_STEP);
                    Vec::new()
                }
                KeyCode::PageDown => {
                    state.bot_scroll(PAGE_STEP);
                    Vec::new()
                }
                KeyCode::Enter => {
                    if let Some(modal) = state.active_bot_mut() {
                        modal.memory_draft.insert_char('\n');
                    }
                    Vec::new()
                }
                _ => {
                    if !pending && let Some(modal) = state.active_bot_mut() {
                        modal.memory_draft.apply_edit_key(&key);
                    }
                    Vec::new()
                }
            }
        }
        BotPane::ConfirmRemove => match key.code {
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                state.bot_confirm_back();
                Vec::new()
            }
            KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => state.confirm_bot_remove(),
            _ => Vec::new(),
        },
        BotPane::ConfirmReset => match key.code {
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                state.bot_confirm_back();
                Vec::new()
            }
            KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => state.confirm_bot_reset(),
            _ => Vec::new(),
        },
    }
}

fn handle_schedules_key(state: &mut AppState, key: KeyEvent, ctrl: bool, alt: bool) -> Vec<Action> {
    let view = match state.schedules_panel.as_deref() {
        Some(modal) => modal.view,
        None => return Vec::new(),
    };
    match view {
        SchedulesView::List => handle_schedules_list_key(state, key),
        SchedulesView::Detail => handle_schedules_detail_key(state, key),
        SchedulesView::Form => handle_schedules_form_key(state, key, ctrl, alt),
        SchedulesView::ConfirmDelete => handle_schedules_confirm_key(state, key),
    }
}

fn handle_schedules_list_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('S') => {
            state.close_schedules_panel();
            Vec::new()
        }
        KeyCode::Char('j') | KeyCode::Down => {
            state.move_schedule_selection(1);
            Vec::new()
        }
        KeyCode::Char('k') | KeyCode::Up => {
            state.move_schedule_selection(-1);
            Vec::new()
        }
        KeyCode::PageDown => {
            state.move_schedule_selection(PAGE_STEP);
            Vec::new()
        }
        KeyCode::PageUp => {
            state.move_schedule_selection(-PAGE_STEP);
            Vec::new()
        }
        KeyCode::Char('g') | KeyCode::Home => {
            state.move_schedule_selection(-100_000);
            Vec::new()
        }
        KeyCode::Char('G') | KeyCode::End => {
            state.move_schedule_selection(100_000);
            Vec::new()
        }
        KeyCode::Enter => state.open_schedule_detail(),
        KeyCode::Char(' ') => state.toggle_selected_schedule_pause(),
        KeyCode::Char('R') => state.run_selected_schedule_now(),
        KeyCode::Char('d') => state.request_delete_selected_schedule(),
        KeyCode::Char('n') => state.open_schedule_create_form(),
        KeyCode::Char('e') => state.open_schedule_edit_form(),
        KeyCode::Tab => state.cycle_schedule_host_filter(true),
        KeyCode::BackTab => state.cycle_schedule_host_filter(false),
        KeyCode::Char('r') => state.refresh_schedules_modal(),
        KeyCode::Char('+') | KeyCode::Char('=') => {
            state.load_more_schedules();
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn handle_schedules_detail_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    match key.code {
        KeyCode::Esc => {
            state.back_to_schedule_list();
            Vec::new()
        }
        KeyCode::Char('q') => {
            state.close_schedules_panel();
            Vec::new()
        }
        KeyCode::Char('j') | KeyCode::Down => {
            state.move_schedule_run_selection(1);
            Vec::new()
        }
        KeyCode::Char('k') | KeyCode::Up => {
            state.move_schedule_run_selection(-1);
            Vec::new()
        }
        KeyCode::PageDown => {
            state.scroll_schedule_detail(PAGE_STEP);
            Vec::new()
        }
        KeyCode::PageUp => {
            state.scroll_schedule_detail(-PAGE_STEP);
            Vec::new()
        }
        KeyCode::Char('g') | KeyCode::Home => {
            if let Some(modal) = state.schedules_panel.as_mut()
                && let Some(detail) = &mut modal.detail
            {
                detail.scroll = 0;
            }
            Vec::new()
        }
        KeyCode::Char('G') | KeyCode::End => {
            if let Some(modal) = state.schedules_panel.as_mut()
                && let Some(detail) = &mut modal.detail
            {
                detail.scroll = u16::MAX;
            }
            Vec::new()
        }
        KeyCode::Enter => state.activate_selected_schedule_run(),
        KeyCode::Char(' ') => state.toggle_selected_schedule_pause(),
        KeyCode::Char('R') => state.run_selected_schedule_now(),
        KeyCode::Char('d') => state.request_delete_selected_schedule(),
        KeyCode::Char('e') => state.open_schedule_edit_form(),
        KeyCode::Char('r') => state.refresh_schedule_detail(),
        _ => Vec::new(),
    }
}

fn handle_schedules_confirm_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    let pending = state.schedules_panel.as_deref().is_some_and(|modal| {
        modal.confirm.as_ref().is_some_and(|confirm| {
            modal
                .pending_for(&confirm.host_id, &confirm.schedule_id)
                .is_some()
        })
    });
    if pending {
        return Vec::new();
    }
    match key.code {
        KeyCode::Esc | KeyCode::Char('n') => {
            state.cancel_schedule_delete();
            Vec::new()
        }
        KeyCode::Enter | KeyCode::Char('y') => state.confirm_schedule_delete(),
        _ => Vec::new(),
    }
}

fn handle_schedules_form_key(
    state: &mut AppState,
    key: KeyEvent,
    ctrl: bool,
    alt: bool,
) -> Vec<Action> {
    let pending = state
        .schedules_panel
        .as_deref()
        .is_some_and(|modal| modal.form.as_ref().is_some_and(|form| form.pending));
    if pending {
        return Vec::new();
    }
    match key.code {
        KeyCode::Esc => {
            if let Some(modal) = state.schedules_panel.as_mut() {
                let from_detail = modal.form.take().is_some_and(|form| form.from_detail);
                modal.error = None;
                if from_detail && modal.detail.is_some() {
                    modal.view = SchedulesView::Detail;
                } else {
                    modal.view = SchedulesView::List;
                    modal.detail = None;
                }
            }
            return Vec::new();
        }
        KeyCode::Char('s') if ctrl => return state.submit_schedule_form(),
        KeyCode::Enter if ctrl || alt => return state.submit_schedule_form(),
        KeyCode::Tab => {
            state.schedule_form_cycle_field(false);
            return Vec::new();
        }
        KeyCode::BackTab => {
            state.schedule_form_cycle_field(true);
            return Vec::new();
        }
        KeyCode::PageUp => {
            state.scroll_schedule_form(-PAGE_STEP);
            return Vec::new();
        }
        KeyCode::PageDown => {
            state.scroll_schedule_form(PAGE_STEP);
            return Vec::new();
        }
        _ => {}
    }
    let field = match state.schedules_panel.as_deref() {
        Some(modal) => match &modal.form {
            Some(form) => form.field,
            None => return Vec::new(),
        },
        None => return Vec::new(),
    };
    match field {
        ScheduleField::Host => match key.code {
            KeyCode::Left => {
                state.schedule_form_move_host(-1);
                Vec::new()
            }
            KeyCode::Right | KeyCode::Char(' ') | KeyCode::Enter => {
                state.schedule_form_move_host(1)
            }
            _ => Vec::new(),
        },
        ScheduleField::Workspace => match key.code {
            KeyCode::Left => {
                state.schedule_form_move_workspace(-1);
                Vec::new()
            }
            KeyCode::Right | KeyCode::Char(' ') | KeyCode::Enter => {
                state.schedule_form_move_workspace(1);
                Vec::new()
            }
            _ => Vec::new(),
        },
        ScheduleField::CadenceType => match key.code {
            KeyCode::Left => {
                state.schedule_form_cycle_cadence(false);
                Vec::new()
            }
            KeyCode::Right | KeyCode::Char(' ') | KeyCode::Enter => {
                state.schedule_form_cycle_cadence(true);
                Vec::new()
            }
            _ => Vec::new(),
        },
        ScheduleField::TargetKind => match key.code {
            KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') | KeyCode::Enter => {
                state.schedule_form_toggle_target()
            }
            _ => Vec::new(),
        },
        ScheduleField::Provider => match key.code {
            KeyCode::Left | KeyCode::Up | KeyCode::Char('k') => {
                state.schedule_form_move_provider(-1)
            }
            KeyCode::Right
            | KeyCode::Down
            | KeyCode::Char('j')
            | KeyCode::Char(' ')
            | KeyCode::Enter => state.schedule_form_move_provider(1),
            _ => Vec::new(),
        },
        ScheduleField::Model => match key.code {
            KeyCode::Left | KeyCode::Up | KeyCode::Char('k') => {
                state.schedule_form_move_model(-1);
                Vec::new()
            }
            KeyCode::Right
            | KeyCode::Down
            | KeyCode::Char('j')
            | KeyCode::Char(' ')
            | KeyCode::Enter => {
                state.schedule_form_move_model(1);
                Vec::new()
            }
            _ => Vec::new(),
        },
        ScheduleField::Agent => match key.code {
            KeyCode::Left | KeyCode::Up | KeyCode::Char('k') => {
                state.schedule_form_move_agent(-1);
                Vec::new()
            }
            KeyCode::Right
            | KeyCode::Down
            | KeyCode::Char('j')
            | KeyCode::Char(' ')
            | KeyCode::Enter => {
                state.schedule_form_move_agent(1);
                Vec::new()
            }
            _ => Vec::new(),
        },
        ScheduleField::RunOnCreate => match key.code {
            KeyCode::Char(' ') | KeyCode::Enter | KeyCode::Left | KeyCode::Right => {
                state.schedule_form_toggle_run_on_create();
                Vec::new()
            }
            _ => Vec::new(),
        },
        _ => {
            if field == ScheduleField::Prompt && key.code == KeyCode::Enter && !ctrl && !alt {
                if let Some(modal) = state.schedules_panel.as_mut()
                    && let Some(form) = &mut modal.form
                {
                    form.prompt.insert_char('\n');
                    form.errors.remove(&field);
                    form.error = None;
                }
                return Vec::new();
            }
            if field != ScheduleField::Prompt && key.code == KeyCode::Enter && !ctrl && !alt {
                state.schedule_form_advance_field();
                return Vec::new();
            }
            let mut handled = false;
            if let Some(modal) = state.schedules_panel.as_mut()
                && let Some(form) = &mut modal.form
                && let Some(composer) = form.active_composer_mut()
            {
                handled = composer.apply_edit_key(&key);
                if handled {
                    form.errors.remove(&field);
                    form.error = None;
                }
            }
            let _ = handled;
            Vec::new()
        }
    }
}

fn handle_rename_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    let pending = match &state.modal {
        Some(Modal::RenameAgent(modal)) => modal.pending,
        Some(Modal::RenameWorkspace(modal)) => modal.pending,
        _ => return Vec::new(),
    };
    if pending {
        // 等待 daemon 响应期间忽略按键，避免本地与最终标题不一致。
        return Vec::new();
    }
    match key.code {
        KeyCode::Esc => {
            state.modal = None;
            Vec::new()
        }
        KeyCode::Enter => match state.modal {
            Some(Modal::RenameAgent(_)) => state.submit_rename_agent_modal(),
            Some(Modal::RenameWorkspace(_)) => state.submit_rename_workspace_modal(),
            _ => Vec::new(),
        },
        _ => {
            match &mut state.modal {
                Some(Modal::RenameAgent(modal)) => {
                    modal.name.apply_edit_key(&key);
                    modal.error = None;
                }
                Some(Modal::RenameWorkspace(modal)) => {
                    modal.name.apply_edit_key(&key);
                    modal.error = None;
                }
                _ => {}
            }
            Vec::new()
        }
    }
}

fn handle_new_workspace_key(
    state: &mut AppState,
    key: KeyEvent,
    ctrl: bool,
    alt: bool,
) -> Vec<Action> {
    let pending = matches!(&state.modal, Some(Modal::NewWorkspace(modal)) if modal.pending);
    if pending {
        return Vec::new();
    }
    if key.code == KeyCode::Esc {
        state.modal = None;
        return Vec::new();
    }
    if (ctrl && matches!(key.code, KeyCode::Char('s') | KeyCode::Enter))
        || (alt && key.code == KeyCode::Enter)
    {
        return state.submit_new_workspace_modal();
    }
    match key.code {
        KeyCode::Tab => {
            if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                modal.cycle_field(false);
            }
            return Vec::new();
        }
        KeyCode::BackTab => {
            if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                modal.cycle_field(true);
            }
            return Vec::new();
        }
        KeyCode::Up => {
            if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                modal.cycle_field(true);
            }
            return Vec::new();
        }
        KeyCode::Down => {
            if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                modal.cycle_field(false);
            }
            return Vec::new();
        }
        _ => {}
    }
    let field = match &state.modal {
        Some(Modal::NewWorkspace(modal)) => modal.field,
        _ => return Vec::new(),
    };
    match field {
        WorkspaceField::Host => match key.code {
            KeyCode::Left => {
                if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                    modal.cycle_host(-1);
                }
                Vec::new()
            }
            KeyCode::Right | KeyCode::Char(' ') | KeyCode::Enter => {
                if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                    modal.cycle_host(1);
                }
                Vec::new()
            }
            _ => Vec::new(),
        },
        WorkspaceField::Kind => match key.code {
            KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') | KeyCode::Enter => {
                if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                    modal.toggle_kind();
                }
                Vec::new()
            }
            _ => Vec::new(),
        },
        WorkspaceField::Action => match key.code {
            KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') | KeyCode::Enter => {
                if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                    modal.toggle_action();
                }
                Vec::new()
            }
            _ => Vec::new(),
        },
        _ => match key.code {
            KeyCode::Enter => {
                let last = matches!(
                    &state.modal,
                    Some(Modal::NewWorkspace(modal))
                        if modal.fields().last() == Some(&modal.field)
                );
                if last {
                    state.submit_new_workspace_modal()
                } else {
                    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                        modal.cycle_field(false);
                    }
                    Vec::new()
                }
            }
            _ => {
                if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                    modal.active_composer_mut().apply_edit_key(&key);
                    modal.error = None;
                }
                Vec::new()
            }
        },
    }
}

fn handle_archive_workspace_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    let pending = matches!(&state.modal, Some(Modal::ArchiveWorkspace(modal)) if modal.pending);
    if pending {
        return Vec::new();
    }
    match key.code {
        KeyCode::Esc => {
            state.modal = None;
            Vec::new()
        }
        KeyCode::Enter | KeyCode::Char('y') => state.submit_archive_workspace_modal(),
        _ => Vec::new(),
    }
}

fn handle_rewind_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    use crate::rewind::RewindStep;

    let (pending, step, len) = match &state.modal {
        Some(Modal::Rewind(modal)) => (modal.pending, modal.step, modal.options.len()),
        _ => return Vec::new(),
    };
    if pending {
        return Vec::new();
    }
    match step {
        RewindStep::SelectMode => match key.code {
            KeyCode::Esc => {
                state.modal = None;
                Vec::new()
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if let Some(Modal::Rewind(modal)) = &mut state.modal {
                    modal.move_selection(-1);
                }
                Vec::new()
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(Modal::Rewind(modal)) = &mut state.modal {
                    modal.move_selection(1);
                }
                Vec::new()
            }
            KeyCode::PageUp => {
                if let Some(Modal::Rewind(modal)) = &mut state.modal {
                    modal.page_move(-PAGE_STEP);
                }
                Vec::new()
            }
            KeyCode::PageDown => {
                if let Some(Modal::Rewind(modal)) = &mut state.modal {
                    modal.page_move(PAGE_STEP);
                }
                Vec::new()
            }
            KeyCode::Home | KeyCode::Char('g') => {
                if let Some(Modal::Rewind(modal)) = &mut state.modal {
                    modal.select_index(0);
                }
                Vec::new()
            }
            KeyCode::End | KeyCode::Char('G') => {
                if let Some(Modal::Rewind(modal)) = &mut state.modal
                    && len > 0
                {
                    modal.select_index(len - 1);
                }
                Vec::new()
            }
            KeyCode::Char(ch @ '1'..='3') => {
                let idx = (ch as u8 - b'1') as usize;
                let selected = if let Some(Modal::Rewind(modal)) = &mut state.modal {
                    modal.select_index(idx)
                } else {
                    false
                };
                if selected {
                    state.rewind_enter_confirm();
                }
                Vec::new()
            }
            KeyCode::Enter => {
                state.rewind_enter_confirm();
                Vec::new()
            }
            _ => Vec::new(),
        },
        RewindStep::Confirm => match key.code {
            KeyCode::Esc => {
                state.modal = None;
                Vec::new()
            }
            KeyCode::Backspace | KeyCode::Char('n' | 'N') => {
                state.rewind_back_to_select();
                Vec::new()
            }
            KeyCode::Enter | KeyCode::Char('y' | 'Y') => state.submit_rewind_modal(),
            _ => Vec::new(),
        },
    }
}

fn handle_fork_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    let pending = matches!(&state.modal, Some(Modal::Fork(modal)) if modal.pending);
    if pending {
        return Vec::new();
    }
    match key.code {
        KeyCode::Esc => {
            state.modal = None;
            Vec::new()
        }
        KeyCode::Enter | KeyCode::Char('y' | 'Y') => state.submit_fork_modal(),
        _ => Vec::new(),
    }
}

fn handle_share_file_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    match key.code {
        KeyCode::Esc => state.close_share_file_modal(),
        KeyCode::Enter => state.confirm_share_file_modal(),
        _ => Vec::new(),
    }
}

fn handle_permission_detail_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    let can_submit = match &state.modal {
        Some(Modal::PermissionDetail(modal)) => modal.can_submit(),
        _ => return Vec::new(),
    };
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.close_permission_detail_modal();
            Vec::new()
        }
        KeyCode::Char('j') => {
            state.scroll_permission_detail(1);
            Vec::new()
        }
        KeyCode::Char('k') => {
            state.scroll_permission_detail(-1);
            Vec::new()
        }
        KeyCode::PageDown => {
            state.scroll_permission_detail(PAGE_STEP);
            Vec::new()
        }
        KeyCode::PageUp => {
            state.scroll_permission_detail(-PAGE_STEP);
            Vec::new()
        }
        KeyCode::Home | KeyCode::Char('g') => {
            if let Some(Modal::PermissionDetail(modal)) = &mut state.modal {
                modal.scroll = 0;
            }
            Vec::new()
        }
        KeyCode::End | KeyCode::Char('G') => {
            if let Some(Modal::PermissionDetail(modal)) = &mut state.modal {
                modal.scroll = usize::MAX;
            }
            Vec::new()
        }
        KeyCode::Char(' ') => {
            state.toggle_permission_detail_plan();
            Vec::new()
        }
        KeyCode::Char('r') => state.check_permission_detail_status(),
        KeyCode::Char('p') | KeyCode::Char(']') => state.cycle_permission_detail(1),
        KeyCode::Char('P') | KeyCode::Char('[') => state.cycle_permission_detail(-1),
        KeyCode::Up | KeyCode::Left | KeyCode::BackTab if can_submit => {
            if let Some(Modal::PermissionDetail(modal)) = &mut state.modal {
                modal.move_action_cursor(-1);
            }
            Vec::new()
        }
        KeyCode::Down | KeyCode::Right | KeyCode::Tab if can_submit => {
            if let Some(Modal::PermissionDetail(modal)) = &mut state.modal {
                modal.move_action_cursor(1);
            }
            Vec::new()
        }
        KeyCode::Enter if can_submit => state.submit_permission_detail_selected(),
        KeyCode::Char(ch @ '1'..='9') if can_submit => {
            let idx = (ch as u8 - b'1') as usize;
            state.submit_permission_detail_action(idx)
        }
        KeyCode::Char('y') if can_submit => state.submit_permission_detail_preferred(true),
        KeyCode::Char('d') if can_submit => state.submit_permission_detail_preferred(false),
        _ => Vec::new(),
    }
}

fn handle_question_key(state: &mut AppState, key: KeyEvent, ctrl: bool, alt: bool) -> Vec<Action> {
    let (submitting, uncertain, focus) = match &state.modal {
        Some(Modal::Question(modal)) => (modal.submitting, modal.uncertain, modal.focus),
        _ => return Vec::new(),
    };

    if submitting && !uncertain {
        return Vec::new();
    }

    if uncertain {
        return match key.code {
            KeyCode::Esc => {
                state.close_question_modal_saving_draft();
                Vec::new()
            }
            KeyCode::Char('r') if !ctrl && !alt => state.refresh_question_modal(),
            KeyCode::Enter => state.submit_question_modal(),
            // Never emit a second deny/empty answer while the first is unconfirmed.
            KeyCode::Char('d') if !alt => Vec::new(),
            _ => Vec::new(),
        };
    }

    match focus {
        QuestionFocus::Options => match key.code {
            KeyCode::Esc => {
                state.close_question_modal_saving_draft();
                Vec::new()
            }
            KeyCode::Up => {
                if let Some(Modal::Question(modal)) = &mut state.modal {
                    modal.move_option_cursor(-1);
                }
                Vec::new()
            }
            KeyCode::Char('k') if !ctrl && !alt => {
                if let Some(Modal::Question(modal)) = &mut state.modal {
                    modal.move_option_cursor(-1);
                }
                Vec::new()
            }
            KeyCode::Down => {
                if let Some(Modal::Question(modal)) = &mut state.modal {
                    modal.move_option_cursor(1);
                }
                Vec::new()
            }
            KeyCode::Char('j') if !ctrl && !alt => {
                if let Some(Modal::Question(modal)) = &mut state.modal {
                    modal.move_option_cursor(1);
                }
                Vec::new()
            }
            KeyCode::PageUp => {
                state.scroll_question(-PAGE_STEP);
                Vec::new()
            }
            KeyCode::PageDown => {
                state.scroll_question(PAGE_STEP);
                Vec::new()
            }
            KeyCode::Tab | KeyCode::BackTab => {
                if let Some(Modal::Question(modal)) = &mut state.modal {
                    let total = modal.form.questions.len();
                    if total > 1 {
                        let next = if key.code == KeyCode::BackTab {
                            (modal.active_idx + total - 1) % total
                        } else {
                            (modal.active_idx + 1) % total
                        };
                        modal.set_active_question(next);
                    } else if modal
                        .active_question()
                        .is_some_and(|q| q.shows_text_input())
                    {
                        modal.focus = QuestionFocus::TextInput;
                    }
                }
                Vec::new()
            }
            KeyCode::Char(' ') if !ctrl && !alt => {
                if let Some(Modal::Question(modal)) = &mut state.modal {
                    if modal.is_cursor_on_other() {
                        modal.focus = QuestionFocus::TextInput;
                    } else {
                        let active_idx = modal.active_idx;
                        let cursor = modal.option_cursor;
                        modal.toggle_option(active_idx, cursor);
                    }
                }
                Vec::new()
            }
            KeyCode::Char(ch @ '1'..='9') if !ctrl && !alt => {
                let idx = (ch as u8 - b'1') as usize;
                if let Some(Modal::Question(modal)) = &mut state.modal
                    && modal
                        .active_question()
                        .is_some_and(|q| idx < q.options.len())
                {
                    let active_idx = modal.active_idx;
                    modal.option_cursor = idx;
                    modal.toggle_option(active_idx, idx);
                }
                Vec::new()
            }
            KeyCode::Char('d') if !alt => state.dismiss_question_modal(),
            KeyCode::Char('s') if ctrl => state.submit_question_modal(),
            KeyCode::Enter if ctrl => state.submit_question_modal(),
            KeyCode::Enter => {
                let should_submit = {
                    let Some(Modal::Question(modal)) = &mut state.modal else {
                        return Vec::new();
                    };
                    if modal.is_cursor_on_other() {
                        modal.focus = QuestionFocus::TextInput;
                        false
                    } else {
                        let active_idx = modal.active_idx;
                        let cursor = modal.option_cursor;
                        let is_multi = modal.active_question().is_some_and(|q| q.multi_select);
                        if !is_multi {
                            let already_selected = modal
                                .selections
                                .get(active_idx)
                                .is_some_and(|set| set.contains(&cursor));
                            if !already_selected {
                                modal.toggle_option(active_idx, cursor);
                            }
                            if modal.active_idx != active_idx {
                                // Auto-advanced to the next question.
                                false
                            } else if !modal.is_last_question() && modal.active_question_answered()
                            {
                                modal.set_active_question(active_idx + 1);
                                false
                            } else {
                                modal.is_last_question() && modal.all_answered()
                            }
                        } else if !modal.is_last_question() {
                            if modal.active_question_answered() {
                                modal.set_active_question(active_idx + 1);
                            }
                            false
                        } else {
                            modal.all_answered()
                        }
                    }
                };
                if should_submit {
                    state.submit_question_modal()
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        },
        QuestionFocus::TextInput => match key.code {
            KeyCode::Esc => {
                let has_options = matches!(
                    &state.modal,
                    Some(Modal::Question(modal))
                        if modal.active_question().is_some_and(|q| !q.options.is_empty())
                );
                if has_options {
                    if let Some(Modal::Question(modal)) = &mut state.modal {
                        modal.focus = QuestionFocus::Options;
                    }
                } else {
                    state.close_question_modal_saving_draft();
                }
                Vec::new()
            }
            KeyCode::Char('d') if ctrl => state.dismiss_question_modal(),
            KeyCode::Tab | KeyCode::BackTab => {
                if let Some(Modal::Question(modal)) = &mut state.modal {
                    let total = modal.form.questions.len();
                    if total > 1 {
                        let next = if key.code == KeyCode::BackTab {
                            (modal.active_idx + total - 1) % total
                        } else {
                            (modal.active_idx + 1) % total
                        };
                        modal.set_active_question(next);
                    } else if modal
                        .active_question()
                        .is_some_and(|q| !q.options.is_empty())
                    {
                        modal.focus = QuestionFocus::Options;
                    }
                }
                Vec::new()
            }
            KeyCode::PageUp => {
                state.scroll_question(-PAGE_STEP);
                Vec::new()
            }
            KeyCode::PageDown => {
                state.scroll_question(PAGE_STEP);
                Vec::new()
            }
            KeyCode::Char('s') if ctrl => state.submit_question_modal(),
            KeyCode::Enter if ctrl => {
                let (all_answered, can_advance) = match &state.modal {
                    Some(Modal::Question(modal)) => (
                        modal.all_answered(),
                        !modal.is_last_question() && modal.active_question_answered(),
                    ),
                    _ => (false, false),
                };
                if all_answered {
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
            KeyCode::Enter => {
                let is_multiline = matches!(
                    &state.modal,
                    Some(Modal::Question(modal))
                        if modal.active_question().is_some_and(|q| q.multiline)
                );
                if is_multiline {
                    if let Some(Modal::Question(modal)) = &mut state.modal {
                        let active_idx = modal.active_idx;
                        if let Some(composer) = modal.active_composer_mut() {
                            composer.insert_char('\n');
                        }
                        modal.on_other_text_changed(active_idx);
                    }
                    return Vec::new();
                }
                let (is_last, all_answered, can_advance) = match &state.modal {
                    Some(Modal::Question(modal)) => (
                        modal.is_last_question(),
                        modal.all_answered(),
                        modal.active_question_answered(),
                    ),
                    _ => (true, false, false),
                };
                if !is_last && can_advance {
                    if let Some(Modal::Question(modal)) = &mut state.modal {
                        let next = modal.active_idx + 1;
                        modal.set_active_question(next);
                    }
                    Vec::new()
                } else if is_last && all_answered {
                    state.submit_question_modal()
                } else {
                    Vec::new()
                }
            }
            _ => {
                if let Some(Modal::Question(modal)) = &mut state.modal {
                    let active_idx = modal.active_idx;
                    let changed = modal
                        .active_composer_mut()
                        .is_some_and(|composer| composer.apply_edit_key(&key));
                    if changed {
                        modal.on_other_text_changed(active_idx);
                    }
                }
                Vec::new()
            }
        },
    }
}

fn handle_online_key(state: &mut AppState, key: KeyEvent, ctrl: bool, alt: bool) -> Vec<Action> {
    if ctrl && key.code == KeyCode::Char('y') && state.online.browser_url.is_some() {
        return state.copy_online_url();
    }
    let editing_custom = matches!(
        &state.modal,
        Some(Modal::Online(modal)) if modal.editing_custom
    );
    if !state.online_active {
        if editing_custom {
            match key.code {
                KeyCode::Esc => state.online_back_or_close(),
                KeyCode::Enter => return state.confirm_online_modal(),
                _ => {
                    if let Some(Modal::Online(modal)) = &mut state.modal {
                        modal.custom_url.apply_edit_key(&key);
                        modal.error = None;
                    }
                }
            }
        } else {
            match key.code {
                KeyCode::Esc => state.modal = None,
                KeyCode::Up | KeyCode::Char('k') => state.move_online_choice(-1),
                KeyCode::Down | KeyCode::Char('j') => state.move_online_choice(1),
                KeyCode::PageUp => state.scroll_online(-PAGE_STEP),
                KeyCode::PageDown => state.scroll_online(PAGE_STEP),
                KeyCode::Tab | KeyCode::BackTab => state.online_toggle_manual(),
                KeyCode::Char('e') => state.edit_online_custom(),
                KeyCode::Enter => return state.confirm_online_modal(),
                _ => {}
            }
        }
        return Vec::new();
    }
    if state.online.awaiting_callback {
        match key.code {
            KeyCode::Esc => state.modal = None,
            KeyCode::PageUp => state.scroll_online(-PAGE_STEP),
            KeyCode::PageDown => state.scroll_online(PAGE_STEP),
            KeyCode::Enter => return state.submit_online_callback(),
            KeyCode::Char('x') if ctrl && !alt => return state.online_logout(),
            _ => {
                if let Some(Modal::Online(modal)) = &mut state.modal {
                    modal.callback_url.apply_edit_key(&key);
                    modal.error = None;
                }
            }
        }
        return Vec::new();
    }
    match key.code {
        KeyCode::Esc => state.modal = None,
        KeyCode::PageUp => state.scroll_online(-PAGE_STEP),
        KeyCode::PageDown => state.scroll_online(PAGE_STEP),
        KeyCode::Char('x') if !ctrl && !alt => return state.online_logout(),
        _ => {}
    }
    Vec::new()
}

/// Insert pasted text into a single-line field, dropping control characters
/// (including newlines) so a paste can never trigger Enter/Esc handling.
fn insert_paste_single_line(composer: &mut Composer, text: &str) {
    let cleaned: String = text.chars().filter(|ch| !ch.is_control()).collect();
    composer.insert_str(&cleaned);
}

/// Insert pasted text into a multi-line composer, preserving newlines (and
/// tabs) but dropping every other control character. CRLF/CR normalize to LF.
fn insert_paste_multiline(composer: &mut Composer, text: &str) {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let cleaned: String = normalized
        .chars()
        .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
        .collect();
    composer.insert_str(&cleaned);
}

/// Bracketed paste (`Cmd+V` / `Ctrl+Shift+V` in the terminal, forwarded by
/// tmux) arrives as one `Event::Paste`, never as key events, so it must be
/// routed to the field that plain typing would edit. Until this covered the
/// main composer and the New Agent prompt, pasting there was silently dropped.
pub fn handle_paste(state: &mut AppState, text: &str) -> Vec<Action> {
    if state.modal.is_none() {
        if state.mode == InputMode::Normal && state.sidebar_visible && state.focus == Focus::Sidebar
        {
            if state.is_task_board_open() {
                state.task_board_search_paste(text);
                return Vec::new();
            }
            if state.is_schedules_open() {
                state.schedule_form_paste(text);
                return Vec::new();
            }
            if state.is_history_open() {
                state.history_search_paste(text);
                return Vec::new();
            }
        }
        if let Some(tab) = state.active_file_tab_mut() {
            if tab.goto_line_active {
                let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
                tab.goto_line_input.insert_str(&digits);
                return Vec::new();
            }
            if tab.search_active {
                insert_paste_single_line(&mut tab.search_input, text);
                return Vec::new();
            }
        }
        if state
            .active_bot()
            .is_some_and(|modal| modal.view == BotPane::AgentConfigEdit)
        {
            let pending = state.active_bot().is_some_and(|modal| modal.pending);
            if !pending && state.active_bot().is_some_and(|modal| modal.agent_config_editor.is_some()) {
                state.bot_agent_config_focus_search();
                state.bot_agent_config_search_paste(text);
            }
            return Vec::new();
        }
        if state
            .active_bot()
            .is_some_and(|modal| modal.view == BotPane::Setup)
        {
            let pending = state.active_bot().is_some_and(|modal| modal.pending);
            if !pending && state.active_bot().is_some_and(|modal| modal.editor.is_some()) {
                state.bot_editor_focus_search();
                state.bot_editor_search_paste(text);
            }
            return Vec::new();
        }
        if let Some(modal) = state.active_bot_mut() {
            match modal.view {
                BotPane::MemoryEdit if !modal.pending => {
                    insert_paste_multiline(&mut modal.memory_draft, text);
                    return Vec::new();
                }
                BotPane::TicketDetail
                    if !modal.tickets.action_pending && modal.tickets.is_text_input_active() =>
                {
                    insert_paste_single_line(&mut modal.tickets.input, text);
                    modal.tickets.action_error = None;
                    return Vec::new();
                }
                BotPane::Chat => {}
                _ => return Vec::new(),
            }
        }
        if state.mode == InputMode::Insert {
            insert_paste_multiline(&mut state.composer, text);
            return state.sync_composer_autocomplete();
        } else {
            state.status_message = "按 i 进入输入后粘贴".to_owned();
        }
        return Vec::new();
    }
    let awaiting = state.online_active && state.online.awaiting_callback;
    let logged_out = !state.online_active;
    match &mut state.modal {
        Some(Modal::Online(modal)) => {
            if awaiting {
                insert_paste_single_line(&mut modal.callback_url, text);
                modal.error = None;
            } else if logged_out && modal.editing_custom {
                insert_paste_single_line(&mut modal.custom_url, text);
                modal.error = None;
            }
        }
        Some(Modal::NewWorkspace(modal)) => {
            // Only text fields take pasted text; Host/Kind/Action are toggles.
            if !modal.pending
                && matches!(
                    modal.field,
                    WorkspaceField::Path
                        | WorkspaceField::Title
                        | WorkspaceField::Branch
                        | WorkspaceField::BaseBranch
                )
            {
                insert_paste_single_line(modal.active_composer_mut(), text);
                modal.error = None;
            }
        }
        Some(Modal::NewAgent(modal)) => {
            // Provider/Model are selection lists; Search and Prompt take text.
            match modal.focus {
                ModalFocus::Prompt => insert_paste_multiline(&mut modal.prompt, text),
                ModalFocus::Search => {
                    let cleaned: String = text.chars().filter(|ch| !ch.is_control()).collect();
                    modal.search_filter.push_str(&cleaned);
                    modal.search_idx = 0;
                }
                _ => {}
            }
        }
        Some(Modal::RenameAgent(modal)) => {
            if !modal.pending {
                insert_paste_single_line(&mut modal.name, text);
                modal.error = None;
            }
        }
        Some(Modal::RenameWorkspace(modal)) => {
            if !modal.pending {
                insert_paste_single_line(&mut modal.name, text);
                modal.error = None;
            }
        }
        Some(Modal::Picker(modal)) => {
            let cleaned: String = text.chars().filter(|ch| !ch.is_control()).collect();
            modal.filter.push_str(&cleaned);
            modal.selected_idx = 0;
        }
        Some(Modal::Question(modal)) => {
            if !modal.submitting {
                let active_idx = modal.active_idx;
                let Some(q) = modal.active_question().cloned() else {
                    return Vec::new();
                };
                if q.shows_text_input()
                    && (modal.focus == QuestionFocus::TextInput
                        || q.options.is_empty()
                        || modal.is_cursor_on_other())
                {
                    modal.focus = QuestionFocus::TextInput;
                    if let Some(composer) = modal.active_composer_mut() {
                        if q.multiline {
                            insert_paste_multiline(composer, text);
                        } else {
                            insert_paste_single_line(composer, text);
                        }
                    }
                    modal.on_other_text_changed(active_idx);
                }
            }
        }
        Some(Modal::CommandCenter(modal)) => {
            let before = modal.query.text().to_owned();
            insert_paste_single_line(&mut modal.query, text);
            if modal.query.text() != before {
                modal.on_query_changed();
            }
        }
        // Help / Usage / ContextUsage / ArchiveWorkspace / ShareFile / PermissionDetail / Rewind / GitDiff have no text field.
        Some(
            Modal::Help
            | Modal::Usage(_)
            | Modal::ContextUsage
            | Modal::ArchiveWorkspace(_)
            | Modal::ShareFile(_)
            | Modal::PermissionDetail(_)
            | Modal::Rewind(_)
            | Modal::Fork(_)
            | Modal::GitDiff(_),
        )
        | None => {}
    }
    Vec::new()
}

fn handle_file_goto_line_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    match key.code {
        KeyCode::Esc => {
            state.cancel_file_tab_goto_line();
        }
        KeyCode::Enter => {
            state.apply_file_tab_goto_line();
        }
        KeyCode::Char(ch) if ch.is_ascii_digit() => {
            if let Some(tab) = state.active_file_tab_mut() {
                tab.goto_line_input.apply_edit_key(&key);
            }
        }
        KeyCode::Char(_) => {
            // Ignore non-digit characters while typing a line number.
        }
        _ => {
            if let Some(tab) = state.active_file_tab_mut() {
                tab.goto_line_input.apply_edit_key(&key);
            }
        }
    }
    Vec::new()
}

fn handle_file_search_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    match key.code {
        KeyCode::Esc => {
            state.clear_or_cancel_file_tab_search();
        }
        KeyCode::Enter => {
            state.apply_file_tab_search();
        }
        _ => {
            if let Some(tab) = state.active_file_tab_mut() {
                tab.search_input.apply_edit_key(&key);
            }
        }
    }
    Vec::new()
}

fn handle_normal_key(
    state: &mut AppState,
    key: KeyEvent,
    ctrl: bool,
    _shift: bool,
    alt: bool,
) -> Vec<Action> {
    if alt {
        match key.code {
            KeyCode::Char('h' | 'H') | KeyCode::Left => return state.move_current_tab(-1),
            KeyCode::Char('l' | 'L') | KeyCode::Right => return state.move_current_tab(1),
            _ => {}
        }
    }
    if ctrl
        && key.code == KeyCode::Char('y')
        && !state.is_bot_tab_active()
        && !state.is_file_tab_active()
    {
        return state.copy_current_agent_id();
    }
    if state.is_file_tab_active() && state.focus == Focus::Timeline {
        match key.code {
            KeyCode::Char('d') if ctrl => {
                if let Some(tab) = state.active_file_tab_mut() {
                    tab.half_page_down();
                }
                return Vec::new();
            }
            KeyCode::Char('u') if ctrl => {
                if let Some(tab) = state.active_file_tab_mut() {
                    tab.half_page_up();
                }
                return Vec::new();
            }
            KeyCode::PageDown => {
                state.page_down_current();
                return Vec::new();
            }
            KeyCode::PageUp => {
                state.page_up_current();
                return Vec::new();
            }
            KeyCode::Char('/') => {
                state.open_file_tab_search();
                return Vec::new();
            }
            KeyCode::Char(':') => {
                state.open_file_tab_goto_line();
                return Vec::new();
            }
            KeyCode::Esc => {
                if state.clear_or_cancel_file_tab_search() {
                    return Vec::new();
                }
            }
            KeyCode::Char('n')
                if state
                    .active_file_tab()
                    .is_some_and(|t| !t.search_query.is_empty()) =>
            {
                if let Some(tab) = state.active_file_tab_mut()
                    && !tab.jump_next_match()
                {
                    state.status_message = "无匹配项".to_owned();
                }
                return Vec::new();
            }
            KeyCode::Char('N')
                if state
                    .active_file_tab()
                    .is_some_and(|t| !t.search_query.is_empty()) =>
            {
                if let Some(tab) = state.active_file_tab_mut()
                    && !tab.jump_prev_match()
                {
                    state.status_message = "无匹配项".to_owned();
                }
                return Vec::new();
            }
            KeyCode::Char('w') => {
                if let Some(tab) = state.active_file_tab_mut() {
                    tab.toggle_wrap();
                    let label = if tab.wrap { "开启" } else { "关闭" };
                    state.status_message = format!("软换行已{label}");
                }
                return Vec::new();
            }
            KeyCode::Char('v') => {
                if let Some(tab) = state.active_file_tab_mut() {
                    if tab.toggle_view_mode() {
                        let label = match tab.view_mode {
                            crate::state::FileViewMode::RenderedMarkdown => "Markdown 渲染",
                            crate::state::FileViewMode::Source => "源码",
                        };
                        state.status_message = format!("文件视图: {label}");
                    } else {
                        state.status_message = "仅 Markdown 文件支持渲染/源码切换".to_owned();
                    }
                }
                return Vec::new();
            }
            KeyCode::Char('e') => {
                return state.open_active_file_in_external_editor();
            }
            KeyCode::Left => {
                if let Some(tab) = state.active_file_tab_mut() {
                    tab.scroll_left(4);
                }
                return Vec::new();
            }
            KeyCode::Right => {
                if let Some(tab) = state.active_file_tab_mut() {
                    tab.scroll_right(4);
                }
                return Vec::new();
            }
            KeyCode::Char('i') | KeyCode::Char('a') => {
                state.status_message = "文件预览为只读，按 e 使用外部编辑器编辑".to_owned();
                return Vec::new();
            }
            _ => {}
        }
    }
    match key.code {
        KeyCode::Char('?') => {
            state.modal = Some(Modal::Help);
            state.help_scroll = 0;
            state.help_page_rows = 0;
            Vec::new()
        }
        KeyCode::Char('/') => state.open_command_center(),
        KeyCode::Char('o') => {
            state.open_online_modal();
            Vec::new()
        }
        KeyCode::Char('u') => state.open_usage_modal(),
        KeyCode::Char('D') if !alt => state.open_git_diff_modal(),
        KeyCode::Char('S') if !alt => state.toggle_schedules_panel(),
        KeyCode::Char('b') => state.open_bot_tab(),
        KeyCode::Char('B') => state.toggle_bot_directory(),
        KeyCode::Char('K') if !alt && !ctrl => state.toggle_task_board_panel(),
        KeyCode::Esc if state.is_bot_directory_open() => {
            state.close_bot_directory();
            Vec::new()
        }
        KeyCode::Esc
            if state
                .history_panel
                .as_deref()
                .is_some_and(|modal| modal.confirm_archive.is_none()) =>
        {
            state.close_history_panel();
            Vec::new()
        }
        KeyCode::Esc
            if state
                .schedules_panel
                .as_deref()
                .is_some_and(|modal| modal.view == SchedulesView::List) =>
        {
            state.close_schedules_panel();
            Vec::new()
        }
        KeyCode::Esc
            if state.task_board_panel.as_deref().is_some_and(|panel| {
                panel.confirm_archive.is_none() && panel.focus == TaskBoardFocus::List
            }) =>
        {
            state.close_task_board_panel();
            Vec::new()
        }
        KeyCode::Char('f') => state.open_share_file_modal(),
        KeyCode::Char('q') => {
            state.should_quit = true;
            vec![Action::Quit]
        }
        KeyCode::Char('i') | KeyCode::Char('a') => {
            if state.selected_agent.is_some() {
                state.mode = InputMode::Insert;
                return state.sync_composer_autocomplete();
            } else {
                state.status_message = "No agent selected".to_owned();
            }
            Vec::new()
        }
        KeyCode::Char('n') => state.open_new_agent_modal(),
        KeyCode::Char('N') => state.open_new_workspace_modal(),
        KeyCode::Char('A') if !alt => state.open_archive_workspace_modal(),
        KeyCode::Char('x') => state.cancel_current(),
        KeyCode::Char('y') => {
            if state.current_permission().is_some() {
                state.resolve_current_permission(true)
            } else {
                state.quick_reply_current(true)
            }
        }
        KeyCode::Char('d') => {
            if state.current_permission().is_some() {
                state.resolve_current_permission(false)
            } else {
                state.quick_reply_current(false)
            }
        }
        KeyCode::Char('p') => state.select_next_pending(),
        KeyCode::Char('P') => {
            state.open_permission_detail_modal();
            Vec::new()
        }
        KeyCode::Char('r') if state.focus == Focus::Sidebar && state.is_bot_directory_open() => {
            state.refresh_bot_directory()
        }
        KeyCode::Char('r') => state.refresh_actions(),
        KeyCode::Char('v') => {
            state.toggle_timeline_mode();
            Vec::new()
        }
        KeyCode::Char('s') if state.is_bot_tab_active() => state.open_bot_settings(),
        KeyCode::Char('s') => {
            state.toggle_sidebar_group_mode();
            Vec::new()
        }
        KeyCode::Char('m') => state.open_model_picker(),
        KeyCode::Char('t') if state.is_bot_tab_active() => state.open_bot_tickets(),
        KeyCode::Char('T') if state.is_bot_tab_active() => state.open_bot_tickets(),
        KeyCode::Char('t') => state.open_thinking_picker(),
        KeyCode::Char('M') => state.open_mode_picker(),
        KeyCode::Char('c') => state.open_subagents_picker(),
        KeyCode::Char('C') if !alt => {
            state.open_context_usage_modal();
            Vec::new()
        }
        KeyCode::Char('h' | 'H') => state.move_agent_tab(-1),
        KeyCode::Char('l' | 'L') => state.move_agent_tab(1),
        KeyCode::Char('R') if !alt && state.is_bot_tab_active() => {
            state.open_bot_confirm_reset();
            Vec::new()
        }
        KeyCode::Char('R')
            if !alt && state.focus == Focus::Sidebar && !state.is_bot_directory_open() =>
        {
            state.open_rename_workspace_modal()
        }
        KeyCode::Char('R') if !alt => state.open_rename_agent_modal(),
        KeyCode::Char(' ') if state.is_bot_tab_active() => state.toggle_bot_pause(),
        KeyCode::Char(ch @ '1'..='9') => {
            let idx = (ch as u8 - b'1') as usize;
            state.select_agent_tab_index(idx)
        }
        KeyCode::Tab | KeyCode::BackTab => {
            state.focus = match state.focus {
                Focus::Sidebar => Focus::Timeline,
                Focus::Timeline => Focus::Sidebar,
            };
            Vec::new()
        }
        KeyCode::Char('[') => cycle_entry(state, -1),
        KeyCode::Char(']') => cycle_entry(state, 1),
        KeyCode::Char('z') if !ctrl && !alt => state.open_rewind_modal(),
        KeyCode::Char('F') if !ctrl && !alt => state.open_fork_modal(),
        _ => match state.focus {
            Focus::Sidebar if state.is_bot_directory_open() => match key.code {
                KeyCode::Char('j') | KeyCode::Down => {
                    state.move_bot_directory_selection(1);
                    Vec::new()
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    state.move_bot_directory_selection(-1);
                    Vec::new()
                }
                KeyCode::PageDown => {
                    state.move_bot_directory_selection(PAGE_STEP);
                    Vec::new()
                }
                KeyCode::PageUp => {
                    state.move_bot_directory_selection(-PAGE_STEP);
                    Vec::new()
                }
                KeyCode::Home | KeyCode::Char('g') => {
                    state.bot_directory_home();
                    Vec::new()
                }
                KeyCode::End | KeyCode::Char('G') => {
                    state.bot_directory_end();
                    Vec::new()
                }
                KeyCode::Enter => {
                    let actions = state.open_selected_bot_directory_entry();
                    if !actions.is_empty() || state.is_bot_tab_active() {
                        state.focus = Focus::Timeline;
                    }
                    actions
                }
                _ => Vec::new(),
            },
            Focus::Sidebar => match key.code {
                KeyCode::Char('j') | KeyCode::Down => state.move_selection(1),
                KeyCode::Char('k') | KeyCode::Up => state.move_selection(-1),
                KeyCode::PageDown => state.move_selection_page(PAGE_STEP),
                KeyCode::PageUp => state.move_selection_page(-PAGE_STEP),
                KeyCode::Enter => {
                    state.focus = Focus::Timeline;
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Focus::Timeline => match key.code {
                KeyCode::Char('j') | KeyCode::Down => {
                    state.scroll_current_down(1);
                    Vec::new()
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    state.scroll_current_up(1);
                    Vec::new()
                }
                KeyCode::PageDown => {
                    state.page_down_current();
                    Vec::new()
                }
                KeyCode::PageUp => {
                    state.page_up_current();
                    Vec::new()
                }
                KeyCode::Char('g') | KeyCode::Home => {
                    state.home_current();
                    Vec::new()
                }
                KeyCode::Char('G') | KeyCode::End => {
                    state.end_current();
                    Vec::new()
                }
                KeyCode::Enter => {
                    let has_explicit_selection = state
                        .selected_agent
                        .as_deref()
                        .and_then(|id| state.timeline_views.get(id))
                        .is_some_and(|view| {
                            view.selected_entry.is_some() || view.selected_collapsed.is_some()
                        });
                    if state.current_permission().is_some() && !has_explicit_selection {
                        state.open_permission_detail_modal();
                        Vec::new()
                    } else {
                        toggle_selected_tool(state)
                    }
                }
                KeyCode::Char(' ') => toggle_selected_tool(state),
                _ => Vec::new(),
            },
        },
    }
}

fn cycle_entry(state: &mut AppState, delta: isize) -> Vec<Action> {
    let Some(agent_id) = state.selected_agent.clone() else {
        return Vec::new();
    };
    let Some(entries) = state
        .timelines
        .get(&agent_id)
        .map(|timeline| timeline.entries.clone())
    else {
        return Vec::new();
    };
    let len = entries.len();
    if len == 0 {
        return Vec::new();
    }
    if state.timeline_mode == TimelineMode::Conversation {
        let expanded = state
            .timeline_views
            .get(&agent_id)
            .map(|view| view.expanded.clone())
            .unwrap_or_default();
        let rows = project_rows(&entries, TimelineMode::Conversation, false);
        let mut targets: Vec<(usize, Option<usize>)> = Vec::new();
        for row in rows {
            match row {
                Row::Item(index) => targets.push((index, None)),
                Row::Collapsed { range, .. } => {
                    let key = collapsed_segment_key(&entries, range.start);
                    targets.push((range.start, Some(range.start)));
                    if expanded.contains(&key) {
                        targets.extend(range.map(|index| (index, None)));
                    }
                }
            }
        }
        if targets.is_empty() {
            return Vec::new();
        }
        let view = state.view_mut(&agent_id);
        let current = (
            view.selected_entry.unwrap_or(len - 1).min(len - 1),
            view.selected_collapsed,
        );
        let position = targets
            .iter()
            .position(|target| *target == current)
            .unwrap_or(targets.len() - 1) as isize;
        let next = (position + delta).clamp(0, targets.len() as isize - 1) as usize;
        let (anchor, collapsed) = targets[next];
        view.selected_entry = Some(anchor);
        view.selected_collapsed = collapsed;
        return Vec::new();
    }
    let view = state.view_mut(&agent_id);
    let current = view.selected_entry.unwrap_or(len - 1).min(len - 1) as isize;
    let next = (current + delta).clamp(0, len as isize - 1) as usize;
    view.selected_entry = Some(next);
    view.selected_collapsed = None;
    Vec::new()
}

fn toggle_selected_tool(state: &mut AppState) -> Vec<Action> {
    let Some(agent_id) = state.selected_agent.clone() else {
        return Vec::new();
    };
    let Some(entries) = state
        .timelines
        .get(&agent_id)
        .map(|timeline| timeline.entries.clone())
    else {
        return Vec::new();
    };
    if entries.is_empty() {
        return Vec::new();
    }
    if state.timeline_mode == TimelineMode::Conversation {
        let rows = project_rows(&entries, TimelineMode::Conversation, false);
        let selected_collapsed = state
            .timeline_views
            .get(&agent_id)
            .and_then(|view| view.selected_collapsed);
        let selected = state
            .timeline_views
            .get(&agent_id)
            .and_then(|view| view.selected_entry)
            .unwrap_or(entries.len() - 1)
            .min(entries.len() - 1);
        if let Some(start) = selected_collapsed
            && let Some(range) = rows.iter().find_map(|row| match row {
                Row::Collapsed { range, .. } if range.start == start => Some(range.clone()),
                _ => None,
            })
        {
            let key = collapsed_segment_key(&entries, range.start);
            let view = state.view_mut(&agent_id);
            view.selected_entry = Some(range.start);
            view.selected_collapsed = Some(range.start);
            if !view.expanded.remove(&key) {
                view.expanded.insert(key);
            }
            return Vec::new();
        }
        if let Some(range) = rows.iter().find_map(|row| match row {
            Row::Collapsed { range, .. } if range.contains(&selected) => Some(range.clone()),
            _ => None,
        }) {
            let key = collapsed_segment_key(&entries, range.start);
            let view = state.view_mut(&agent_id);
            if !view.expanded.contains(&key) {
                view.selected_entry = Some(range.start);
                view.selected_collapsed = Some(range.start);
                view.expanded.insert(key);
                return Vec::new();
            }
            if view.selected_collapsed.take().is_some() {
                view.selected_entry = Some(range.start);
                view.expanded.remove(&key);
                return Vec::new();
            }
            if entries[selected].item_type() == "tool_call" {
                let entry_key = entries[selected].entry_key();
                if !view.expanded.remove(&entry_key) {
                    view.expanded.insert(entry_key);
                }
            }
            return Vec::new();
        }
        return Vec::new();
    }
    let view = state.view_mut(&agent_id);
    let start = view
        .selected_entry
        .unwrap_or(entries.len() - 1)
        .min(entries.len() - 1);
    let target = (0..=start)
        .rev()
        .find(|&index| entries[index].item_type() == "tool_call")
        .or_else(|| {
            (start..entries.len()).find(|&index| entries[index].item_type() == "tool_call")
        });
    let Some(index) = target else {
        state.status_message = "No tool call entry to toggle".to_owned();
        return Vec::new();
    };
    view.selected_entry = Some(index);
    view.selected_collapsed = None;
    let key = entries[index].entry_key();
    if !view.expanded.remove(&key) {
        view.expanded.insert(key);
    }
    Vec::new()
}

fn rect_contains(rect: Option<Rect>, pos: Position) -> bool {
    rect.is_some_and(|r| r.contains(pos))
}

fn toggle_timeline_entry(state: &mut AppState, index: usize) {
    let Some(agent_id) = state.selected_agent.clone() else {
        return;
    };
    let Some(key) = state
        .timelines
        .get(&agent_id)
        .and_then(|timeline| timeline.entries.get(index))
        .map(|entry| entry.entry_key())
    else {
        return;
    };
    let view = state.view_mut(&agent_id);
    view.selected_entry = Some(index);
    view.selected_collapsed = None;
    if !view.expanded.remove(&key) {
        view.expanded.insert(key);
    }
}

fn toggle_collapsed_row(state: &mut AppState, start: usize, _end: usize) {
    let Some(agent_id) = state.selected_agent.clone() else {
        return;
    };
    let Some(key) = state
        .timelines
        .get(&agent_id)
        .map(|timeline| collapsed_segment_key(&timeline.entries, start))
    else {
        return;
    };
    let view = state.view_mut(&agent_id);
    view.selected_entry = Some(start);
    view.selected_collapsed = Some(start);
    if !view.expanded.remove(&key) {
        view.expanded.insert(key);
    }
}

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
    let pos = Position::new(mouse.column, mouse.row);
    state.hover_pos = Some(pos);
    state.refresh_hover_target();
    match mouse.kind {
        MouseEventKind::ScrollUp => {
            if matches!(state.modal, Some(Modal::Help)) {
                state.scroll_help(-3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::Usage(_))) {
                state.scroll_usage(-3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::Fork(_))) {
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
                            .history_panel
                            .as_deref()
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
                        if let Some(panel) = state.task_board_panel.as_deref()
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
            if matches!(state.modal, Some(Modal::Help)) {
                state.scroll_help(3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::Usage(_))) {
                state.scroll_usage(3);
                return Vec::new();
            }
            if matches!(state.modal, Some(Modal::Fork(_))) {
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
                            .history_panel
                            .as_deref()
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
                        if let Some(panel) = state.task_board_panel.as_deref()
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
    let target = state
        .layout
        .click_targets
        .iter()
        .find(|target| target.rect.contains(pos))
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
        if matches!(&state.modal, Some(Modal::Fork(modal)) if modal.pending) {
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
            if let Some(modal) = state.history_panel.as_mut()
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
            if let Some(modal) = state.schedules_panel.as_mut() {
                modal.selected = index;
            }
            state.open_schedule_detail()
        }
        ClickKind::ScheduleRunRow(index) => {
            state.mode = InputMode::Normal;
            if let Some(modal) = state.schedules_panel.as_mut()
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
        ClickKind::BotSettingsButton => {
            state.mode = InputMode::Normal;
            state.open_bot_settings()
        }
        ClickKind::AgentIdCopy(agent_id) => {
            state.mode = InputMode::Normal;
            state.copy_agent_id(&agent_id)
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
            state.open_context_usage_modal();
            Vec::new()
        }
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
        ClickKind::ForkConfirm => state.submit_fork_modal(),
        ClickKind::ForkCancel => {
            if !matches!(&state.modal, Some(Modal::Fork(modal)) if modal.pending) {
                state.modal = None;
            }
            Vec::new()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{NewAgentModal, PickerKind, PickerModal, RenameAgentModal};

    fn state_in_insert() -> AppState {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        state.mode = InputMode::Insert;
        state
    }

    #[test]
    fn passive_mouse_redraws_only_on_hover_change() {
        assert!(!mouse_event_needs_redraw(MouseEventKind::Moved, &[], false));
        assert!(mouse_event_needs_redraw(MouseEventKind::Moved, &[], true));
        assert!(!mouse_event_needs_redraw(
            MouseEventKind::Drag(MouseButton::Left),
            &[],
            false
        ));
        assert!(!mouse_event_needs_redraw(
            MouseEventKind::Up(MouseButton::Left),
            &[],
            false
        ));
        assert!(mouse_event_needs_redraw(
            MouseEventKind::ScrollDown,
            &[],
            false
        ));
        assert!(mouse_event_needs_redraw(
            MouseEventKind::Down(MouseButton::Left),
            &[],
            false
        ));
        assert!(mouse_event_needs_redraw(
            MouseEventKind::Moved,
            &[Action::Quit],
            false
        ));
    }

    #[test]
    fn paste_in_insert_inserts_multiline_without_sending() {
        let mut state = state_in_insert();
        // CRLF and CR normalize to LF; the embedded newlines must not be
        // delivered as Enter key events (which would send the draft).
        let actions = handle_paste(&mut state, "line1\r\nline2\rline3");
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "line1\nline2\nline3");
    }

    #[test]
    fn composer_insert_line_editing_shortcuts_and_ctrl_b_conflict() {
        let mut state = state_in_insert();
        let ctrl = |code| KeyEvent::new(code, KeyModifiers::CONTROL);

        // Ctrl+B/F move the cursor in Insert Composer without toggling the sidebar.
        state.composer.set_text_and_cursor("abc", 3);
        assert!(state.sidebar_visible);
        let actions = handle_key(&mut state, ctrl(KeyCode::Char('b')));
        assert!(actions.is_empty());
        assert!(state.sidebar_visible);
        assert_eq!(state.composer.cursor(), 2);
        handle_key(&mut state, ctrl(KeyCode::Char('f')));
        assert_eq!(state.composer.cursor(), 3);
        // Boundary keys are no-ops.
        handle_key(&mut state, ctrl(KeyCode::Char('f')));
        assert_eq!(state.composer.cursor(), 3);

        // Ctrl+K kills to end of line in Insert Composer instead of opening Command Center.
        state.composer.set_text_and_cursor("hello world\nnext", 5);
        handle_key(&mut state, ctrl(KeyCode::Char('k')));
        assert!(state.modal.is_none());
        assert_eq!(state.mode, InputMode::Insert);
        assert_eq!(state.composer.text(), "hello\nnext");
        assert_eq!(state.composer.cursor(), 5);

        // Ctrl+D deletes at cursor, Ctrl+H backspaces without toggling History.
        state.composer.set_text_and_cursor("abcd", 1);
        handle_key(&mut state, ctrl(KeyCode::Char('d')));
        assert_eq!(state.composer.text(), "acd");
        assert_eq!(state.composer.cursor(), 1);
        handle_key(&mut state, ctrl(KeyCode::Char('h')));
        assert_eq!(state.composer.text(), "cd");
        assert_eq!(state.composer.cursor(), 0);
        assert!(!state.is_history_open());

        // Multi-line paste followed by line editing still works in Insert mode.
        state.composer.take();
        handle_paste(&mut state, "line1\nline2\nline3");
        handle_key(&mut state, ctrl(KeyCode::Char('a')));
        handle_key(&mut state, ctrl(KeyCode::Char('k')));
        assert_eq!(state.composer.text(), "line1\nline2\n");

        // Ctrl+W keeps its existing close-tab behavior in Insert mode (not word delete).
        state.composer.set_text("do not delete");
        let actions = handle_key(&mut state, ctrl(KeyCode::Char('w')));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::ArchiveAgent { agent_id, .. } if agent_id == "agent-1"
        )));
        assert_eq!(state.composer.text(), "do not delete");

        // Normal mode keeps global Ctrl+B / Ctrl+K / Ctrl+H behavior.
        state.mode = InputMode::Normal;
        state.modal = None;
        state.sidebar_visible = true;
        handle_key(&mut state, ctrl(KeyCode::Char('b')));
        assert!(!state.sidebar_visible);
        handle_key(&mut state, ctrl(KeyCode::Char('k')));
        assert!(matches!(state.modal, Some(Modal::CommandCenter(_))));
        state.modal = None;
        handle_key(&mut state, ctrl(KeyCode::Char('h')));
        assert!(state.is_history_open());
    }

    #[test]
    fn composer_shortcuts_in_bot_chat_and_modal_inputs() {
        let ctrl = |code| KeyEvent::new(code, KeyModifiers::CONTROL);
        let mut state = bot_input_state();
        state.mode = InputMode::Insert;
        state.composer.set_text_and_cursor("abc", 3);
        assert!(state.sidebar_visible);
        handle_key(&mut state, ctrl(KeyCode::Char('b')));
        assert!(state.sidebar_visible);
        assert_eq!(state.composer.cursor(), 2);
        handle_key(&mut state, ctrl(KeyCode::Char('k')));
        assert_eq!(state.composer.text(), "ab");

        // Modal text inputs reuse apply_edit_key for the non-global keys;
        // Ctrl+B keeps toggling the sidebar outside Insert Composer focus.
        use crate::state::RenameAgentModal;
        let mut modal_state = state_in_insert();
        modal_state.mode = InputMode::Normal;
        let mut name = Composer::default();
        name.set_text_and_cursor("hello world", 5);
        modal_state.modal = Some(Modal::RenameAgent(RenameAgentModal {
            name,
            ..Default::default()
        }));
        handle_key(&mut modal_state, ctrl(KeyCode::Char('k')));
        let text = match &modal_state.modal {
            Some(Modal::RenameAgent(modal)) => modal.name.text().to_owned(),
            _ => panic!("rename modal"),
        };
        assert_eq!(text, "hello");
        let before = match &modal_state.modal {
            Some(Modal::RenameAgent(modal)) => modal.name.cursor(),
            _ => panic!("rename modal"),
        };
        let sidebar_before = modal_state.sidebar_visible;
        handle_key(&mut modal_state, ctrl(KeyCode::Char('b')));
        assert_eq!(modal_state.sidebar_visible, !sidebar_before);
        if let Some(Modal::RenameAgent(modal)) = &modal_state.modal {
            assert_eq!(modal.name.cursor(), before);
        }
    }

    #[test]
    fn paste_in_normal_mode_is_ignored_with_hint() {
        let mut state = state_in_insert();
        state.mode = InputMode::Normal;
        let actions = handle_paste(&mut state, "hello");
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "");
        assert_eq!(state.status_message, "按 i 进入输入后粘贴");
    }

    #[test]
    fn new_agent_global_search_typing_filters_and_enter_applies_model() {
        use crate::client::protocol::{ModelInfo, ProviderInfo};

        let mut state = AppState::new("ws://example.invalid".to_owned());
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
                id: "claude-x".to_owned(),
                label: "Claude X".to_owned(),
                thinking_options: vec![],
            }],
        );
        state.modal = Some(Modal::NewAgent(NewAgentModal {
            providers: vec![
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
            focus: ModalFocus::Search,
            ..Default::default()
        }));
        for ch in "claude".chars() {
            input_handle_key(&mut state, KeyCode::Char(ch));
        }
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal expected");
        };
        assert_eq!(modal.search_filter, "claude");
        assert_eq!(modal.global_matches(&state.provider_models_cache).len(), 1);

        // Backspace edits the query; typing again matches, and Enter applies it.
        input_handle_key(&mut state, KeyCode::Backspace);
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal expected");
        };
        assert_eq!(modal.search_filter, "claud");
        input_handle_key(&mut state, KeyCode::Char('e'));
        input_handle_key(&mut state, KeyCode::Enter);
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal expected");
        };
        assert_eq!(modal.focus, ModalFocus::Prompt);
        assert_eq!(modal.desired_provider.as_deref(), Some("opencode"));
        assert_eq!(modal.desired_model.as_deref(), Some("claude-x"));
        assert_eq!(
            modal.models.first().map(|m| m.id.as_str()),
            Some("claude-x")
        );
    }

    fn input_handle_key(state: &mut AppState, code: KeyCode) -> Vec<Action> {
        handle_key(state, KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn bot_agent_config_edit_input_state() -> AppState {
        use crate::bot::{
            BOT_AGENT_CONFIGS_FEATURE, BOT_PERMISSIONS_UPDATE_METHOD, BotPermissions,
            PROVIDER_FEATURES_LIST_METHOD, PROVIDER_MODES_LIST_METHOD,
        };
        use crate::state::BotPane;

        let mut state = bot_input_state();
        state
            .server_features
            .push(BOT_AGENT_CONFIGS_FEATURE.to_owned());
        state
            .server_capabilities
            .push(BOT_PERMISSIONS_UPDATE_METHOD.to_owned());
        state
            .server_capabilities
            .push(PROVIDER_MODES_LIST_METHOD.to_owned());
        state
            .server_capabilities
            .push(PROVIDER_FEATURES_LIST_METHOD.to_owned());
        let modal = state.active_bot_mut().unwrap();
        modal.view = BotPane::Settings;
        if let Some(bot) = modal.bot.as_mut() {
            bot.permissions = Some(BotPermissions {
                groups: vec!["observe".to_owned(), "create_agents".to_owned()],
                manage_scope: Some("bot".to_owned()),
                modes: Vec::new(),
                has_agent_configs: true,
                agent_configs: Some(Vec::new()),
            });
        }
        state
    }

    #[test]
    fn bot_agent_config_search_typing_slash_paste_clear_enter_and_pgkeys() {
        use crate::state::BotAgentConfigField;

        let mut state = bot_agent_config_edit_input_state();
        let actions = bot_key(&mut state, KeyCode::Char('a'));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, .. } if method == "provider.available.list.request"
        )));
        let _ = state.on_rpc_result(
            "provider.available.list.request",
            serde_json::json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true}
            ]}),
        );
        let _ = state.on_rpc_result(
            "provider.models.list.request",
            serde_json::json!({"provider": "codex", "models": [
                {"id": "gpt-5.4", "label": "GPT-5.4"},
                {"id": "gpt-4o", "label": "GPT-4o"}
            ]}),
        );
        let _ = state.on_rpc_result(
            "provider.models.list.request",
            serde_json::json!({"provider": "opencode", "models": [
                {"id": "claude-x", "label": "Claude X"}
            ]}),
        );
        let _ = state.on_rpc_result(
            crate::bot::PROVIDER_MODES_LIST_METHOD,
            serde_json::json!({"provider": "codex", "modes": [{"id": "auto", "label": "Auto"}]}),
        );
        let _ = state.on_rpc_result(
            crate::bot::PROVIDER_FEATURES_LIST_METHOD,
            serde_json::json!({"provider": "codex", "features": []}),
        );

        // Direct typing from a non-Search field enters Search and records text.
        bot_key(&mut state, KeyCode::Char('g'));
        bot_key(&mut state, KeyCode::Char('p'));
        bot_key(&mut state, KeyCode::Char('t'));
        {
            let editor = state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap();
            assert_eq!(editor.field, BotAgentConfigField::Search);
            assert_eq!(editor.search_filter, "gpt");
        }
        bot_key(&mut state, KeyCode::Backspace);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_filter,
            "gp"
        );

        // Ctrl+U clears the query; paste with multi-word query keeps spaces and
        // resets selection; arrows move search results.
        bot_key(&mut state, KeyCode::Char('u'));
        // Ctrl modifier is required for clear; plain 'u' becomes query text.
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_filter,
            "gpu"
        );
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        assert!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_filter
                .is_empty()
        );
        handle_paste(&mut state, "GPT codex\n");
        {
            let editor = state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap();
            assert_eq!(editor.field, BotAgentConfigField::Search);
            assert_eq!(editor.search_filter, "GPT codex");
            assert_eq!(editor.search_idx, 0);
            let models = state.bot_catalog_models_for_host(crate::client::LOCAL_HOST_ID);
            assert_eq!(editor.global_matches(&models).len(), 2);
        }
        bot_key(&mut state, KeyCode::Down);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_idx,
            1
        );
        bot_key(&mut state, KeyCode::Up);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_idx,
            0
        );
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_idx,
            1
        );
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_idx,
            0
        );

        // '/' from another field focuses Search without inserting a slash.
        bot_key(&mut state, KeyCode::Tab);
        assert_ne!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .field,
            BotAgentConfigField::Search
        );
        bot_key(&mut state, KeyCode::Char('/'));
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .field,
            BotAgentConfigField::Search
        );

        // Enter applies the matched model and switches provider.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        handle_paste(&mut state, "claude");
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, params }
                if method == crate::bot::PROVIDER_MODES_LIST_METHOD
                    && params["provider"] == "opencode"
        )));
        let editor = state
            .active_bot()
            .unwrap()
            .agent_config_editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.desired_provider, "opencode");
        assert_eq!(editor.desired_model, "claude-x");
        assert!(editor.search_filter.is_empty());
        assert_ne!(editor.field, BotAgentConfigField::Search);

        // Paste from a non-Search field also enters Search.
        if let Some(editor) = state
            .active_bot_mut()
            .unwrap()
            .agent_config_editor
            .as_mut()
        {
            editor.field = BotAgentConfigField::Provider;
        }
        handle_paste(&mut state, "gpt");
        let editor = state
            .active_bot()
            .unwrap()
            .agent_config_editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.field, BotAgentConfigField::Search);
        assert_eq!(editor.search_filter, "gpt");
    }

    #[test]
    fn bot_self_model_search_typing_slash_paste_clear_enter_and_pgkeys() {
        use crate::client::protocol::{ModelInfo, ProviderInfo};
        use crate::state::{BotEditor, BotEditorField, BotPane};

        let mut state = bot_input_state();
        let providers = vec![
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
        ];
        let codex_models = vec![
            ModelInfo {
                id: "gpt-5.4".to_owned(),
                label: "GPT-5.4".to_owned(),
                thinking_options: vec![],
            },
            ModelInfo {
                id: "gpt-4o".to_owned(),
                label: "GPT-4o".to_owned(),
                thinking_options: vec![],
            },
        ];
        let opencode_models = vec![ModelInfo {
            id: "claude-x".to_owned(),
            label: "Claude X".to_owned(),
            thinking_options: vec![],
        }];
        let key = state.bot_catalog_cache_key(crate::client::LOCAL_HOST_ID);
        state
            .bot_catalog_cache
            .providers
            .insert(key.clone(), providers.clone());
        {
            let models = state.bot_catalog_cache.models.entry(key).or_default();
            models.insert("codex".to_owned(), codex_models.clone());
            models.insert("opencode".to_owned(), opencode_models.clone());
        }
        let modal = state.active_bot_mut().unwrap();
        modal.view = BotPane::Setup;
        modal.editor = Some(BotEditor {
            editing: true,
            providers: providers.clone(),
            desired_provider: "codex".to_owned(),
            desired_model: "gpt-5.4".to_owned(),
            models: codex_models,
            field: BotEditorField::Provider,
            ..Default::default()
        });

        // Direct typing from a non-Search field enters Search.
        bot_key(&mut state, KeyCode::Char('g'));
        bot_key(&mut state, KeyCode::Char('p'));
        bot_key(&mut state, KeyCode::Char('t'));
        {
            let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
            assert_eq!(editor.field, BotEditorField::Search);
            assert_eq!(editor.search_filter, "gpt");
            assert_eq!(editor.global_matches(&state.bot_catalog_models_for_host("local")).len(), 2);
        }
        bot_key(&mut state, KeyCode::Backspace);
        assert_eq!(
            state.active_bot().unwrap().editor.as_ref().unwrap().search_filter,
            "gp"
        );
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        assert!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .search_filter
                .is_empty()
        );

        // Paste from a non-Search field also enters Search, preserving spaces;
        // multi-word search is case-insensitive across provider/model/label.
        if let Some(editor) = state.active_bot_mut().unwrap().editor.as_mut() {
            editor.field = BotEditorField::Provider;
        }
        handle_paste(&mut state, "GPT codex\n");
        {
            let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
            assert_eq!(editor.field, BotEditorField::Search);
            assert_eq!(editor.search_filter, "GPT codex");
            assert_eq!(editor.search_idx, 0);
            assert_eq!(editor.global_matches(&state.bot_catalog_models_for_host("local")).len(), 2);
        }

        // Arrow and page keys move through the search results.
        bot_key(&mut state, KeyCode::Down);
        assert_eq!(state.active_bot().unwrap().editor.as_ref().unwrap().search_idx, 1);
        bot_key(&mut state, KeyCode::Up);
        assert_eq!(state.active_bot().unwrap().editor.as_ref().unwrap().search_idx, 0);
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.active_bot().unwrap().editor.as_ref().unwrap().search_idx, 1);
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.active_bot().unwrap().editor.as_ref().unwrap().search_idx, 0);

        // No-match query stays selectable without panicking and cannot apply.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        handle_paste(&mut state, "no-such-model");
        {
            let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
            assert_eq!(editor.global_matches(&state.bot_catalog_models_for_host("local")).len(), 0);
        }
        bot_key(&mut state, KeyCode::Down);
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(actions.is_empty());
        assert_eq!(
            state.active_bot().unwrap().editor.as_ref().unwrap().desired_provider,
            "codex"
        );

        // '/' from another field focuses Search without inserting a slash.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        bot_key(&mut state, KeyCode::Tab);
        assert_eq!(
            state.active_bot().unwrap().editor.as_ref().unwrap().field,
            BotEditorField::Provider
        );
        bot_key(&mut state, KeyCode::Char('/'));
        {
            let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
            assert_eq!(editor.field, BotEditorField::Search);
            assert!(editor.search_filter.is_empty());
        }

        // Case-insensitive query applies a match from another provider without
        // refetching cached catalogs, then Ctrl+S saves the chosen model.
        handle_paste(&mut state, "CLAUDE");
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(actions.is_empty(), "cached selection must not refetch: {actions:?}");
        {
            let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
            assert_eq!(editor.field, BotEditorField::Model);
            assert_eq!(editor.desired_provider, "opencode");
            assert_eq!(editor.desired_model, "claude-x");
            assert!(editor.search_filter.is_empty());
        }
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == crate::bot::BOT_UPDATE_METHOD
                    && params["execution"]["provider"] == "opencode"
                    && params["execution"]["model"] == "claude-x"
        ));
    }

    #[test]
    fn paste_into_new_agent_prompt_only_when_prompt_focused() {
        let mut state = state_in_insert();
        let modal = NewAgentModal {
            focus: ModalFocus::Provider,
            ..Default::default()
        };
        state.modal = Some(Modal::NewAgent(modal));
        handle_paste(&mut state, "ignored");
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal expected");
        };
        assert_eq!(modal.prompt.text(), "");

        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.focus = ModalFocus::Prompt;
        }
        handle_paste(&mut state, "fix it\nthen test");
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal expected");
        };
        assert_eq!(modal.prompt.text(), "fix it\nthen test");

        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.focus = ModalFocus::Search;
        }
        handle_paste(&mut state, "claude\nx");
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal expected");
        };
        assert_eq!(modal.search_filter, "claudex");
    }

    #[test]
    fn paste_into_single_line_fields_drops_newlines_and_controls() {
        let mut state = state_in_insert();
        let mut modal = RenameAgentModal::default();
        modal.name.set_text("old");
        state.modal = Some(Modal::RenameAgent(modal));
        handle_paste(&mut state, "new\nname\u{1b}[31m");
        let Some(Modal::RenameAgent(modal)) = &state.modal else {
            panic!("rename modal expected");
        };
        // Escape (control) is dropped; the bracketed-paste content stays inert text.
        assert_eq!(modal.name.text(), "oldnewname[31m");
    }

    #[test]
    fn paste_into_picker_extends_filter_and_resets_selection() {
        let mut state = state_in_insert();
        state.modal = Some(Modal::Picker(PickerModal {
            kind: PickerKind::Model,
            agent_id: "agent-1".to_owned(),
            provider: "codex".to_owned(),
            current_id: None,
            title: "Model".to_owned(),
            options: Vec::new(),
            selected_idx: 3,
            loading: false,
            filter: "gp".to_owned(),
            error: None,
        }));
        handle_paste(&mut state, "t-5\n");
        let Some(Modal::Picker(modal)) = &state.modal else {
            panic!("picker modal expected");
        };
        assert_eq!(modal.filter, "gpt-5");
        assert_eq!(modal.selected_idx, 0);
    }

    fn bot_input_state() -> AppState {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotView};
        use crate::state::{BotModal, BotPane};

        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.workspaces = vec![crate::client::protocol::Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/bot".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.server_capabilities = crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect();
        state.bot_tabs.insert(
            "w1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "w1".to_owned(),
                workspace_title: "bot".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "w1".to_owned(),
                    execution: BotExecution {
                        provider: "codex".to_owned(),
                        model: Some("gpt-5".to_owned()),
                        ..Default::default()
                    },
                    builtin_channel_id: "chan-1".to_owned(),
                    state: BotStateKind::Active,
                    ..Default::default()
                }),
                conversation: Some(BotConversation {
                    id: "conv-1".to_owned(),
                    channel_id: "chan-1".to_owned(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        state.selected_agent = Some(crate::state::bot_tab_id("w1"));
        state.sync_synthetic_agents();
        state.focus = Focus::Timeline;
        state
    }

    fn bot_key(state: &mut AppState, code: KeyCode) -> Vec<Action> {
        handle_key(state, KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn b_opens_current_workspace_bot_and_chat_typing_sends_message() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.workspaces = vec![crate::client::protocol::Workspace {
            id: "w1".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.server_capabilities = crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect();
        let actions = bot_key(&mut state, KeyCode::Char('b'));
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "w1"
        ));
        assert!(matches!(state.active_bot(), Some(modal) if modal.loading));

        let mut state = bot_input_state();
        bot_key(&mut state, KeyCode::Char('i'));
        assert_eq!(state.mode, InputMode::Insert);
        for ch in "hello".chars() {
            bot_key(&mut state, KeyCode::Char(ch));
        }
        assert_eq!(state.composer.text(), "hello");
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, .. }] if method == crate::bot::BOT_MESSAGE_SEND_METHOD
        ));
        // The next Enter is blocked while the send is pending; the shared
        // composer was already cleared when the send started.
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(actions.is_empty());
        let Some(modal) = state.active_bot() else {
            panic!("bot tab");
        };
        assert!(state.composer.is_empty());
        assert!(modal.pending);
        assert_eq!(state.mode, InputMode::Insert);
        // Pasting inserts text through the shared Agent Tab paste path.
        handle_paste(&mut state, " world");
        assert_eq!(state.composer.text(), " world");
        bot_key(&mut state, KeyCode::Esc);
        assert_eq!(state.mode, InputMode::Normal);
        bot_key(&mut state, KeyCode::Esc);
        assert!(
            state.is_bot_tab_active(),
            "Esc in Chat must not close the Bot tab"
        );
    }

    #[test]
    fn bot_settings_controls_trigger_editor_confirm_and_memory_actions() {
        let mut state = bot_input_state();
        // Open settings and enter model editor.
        bot_key(&mut state, KeyCode::Char('s'));
        let actions = bot_key(&mut state, KeyCode::Char('e'));
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::FetchProviders))
        );
        assert!(matches!(
            state.active_bot(),
            Some(modal)
                if modal.view == BotPane::Setup
                    && modal.editor.as_ref().is_some_and(|e| e.editing)
        ));
        // Esc returns to settings without closing.
        bot_key(&mut state, KeyCode::Esc);
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.view == BotPane::Settings
        ));
        // Remove confirmation and cancel/confirm.
        bot_key(&mut state, KeyCode::Char('d'));
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.view == BotPane::ConfirmRemove
        ));
        bot_key(&mut state, KeyCode::Esc);
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.view == BotPane::Settings
        ));
        bot_key(&mut state, KeyCode::Char('d'));
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, .. }] if method == crate::bot::BOT_REMOVE_METHOD
        ));
        // Reset confirmation.
        state = bot_input_state();
        bot_key(&mut state, KeyCode::Char('s'));
        bot_key(&mut state, KeyCode::Char('R'));
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.view == BotPane::ConfirmReset
        ));
        bot_key(&mut state, KeyCode::Char('n'));
        // Pause toggles via Space; pending blocks repeat.
        let actions = bot_key(&mut state, KeyCode::Char(' '));
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, .. }] if method == crate::bot::BOT_PAUSE_METHOD
        ));
        // Memory editing with paste and save.
        if let Some(modal) = state.active_bot_mut() {
            modal.pending = false;
            modal.memory = Some(("old".to_owned(), "rev-1".to_owned()));
        }
        bot_key(&mut state, KeyCode::Char('m'));
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.view == BotPane::MemoryEdit
        ));
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.memory_draft.text() == "old"
        ));
        handle_paste(&mut state, "\n+new");
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == crate::bot::BOT_MEMORY_UPDATE_METHOD
                    && params["expected"] == "rev-1"
                    && params["text"] == "old\n+new"
        ));
    }

    #[test]
    fn uppercase_b_opens_global_bot_directory_and_enter_opens_selected_bot() {
        use crate::bot::{BotExecution, BotStateKind, BotView};
        use crate::state::{BotDirectoryEntry, BotDirectoryState};

        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.workspaces = vec![
            crate::client::protocol::Workspace {
                id: "w1".to_owned(),
                workspace_directory: "/tmp/w1".to_owned(),
                ..Default::default()
            },
            crate::client::protocol::Workspace {
                id: "w2".to_owned(),
                workspace_directory: "/tmp/w2".to_owned(),
                ..Default::default()
            },
        ];
        state.server_capabilities = crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect();
        let bot = |workspace_id: &str| BotView {
            workspace_id: workspace_id.to_owned(),
            execution: BotExecution {
                provider: "codex".to_owned(),
                model: Some("gpt-5".to_owned()),
                ..Default::default()
            },
            builtin_channel_id: format!("chan-{workspace_id}"),
            state: BotStateKind::Active,
            ..Default::default()
        };
        state.focus = Focus::Sidebar;
        state.bot_directory = Some(BotDirectoryState {
            rows: vec![
                BotDirectoryEntry {
                    host_label: "Local".to_owned(),
                    workspace_id: "w1".to_owned(),
                    workspace_title: "workspace-1".to_owned(),
                    bot: bot("w1"),
                },
                BotDirectoryEntry {
                    host_label: "Local".to_owned(),
                    workspace_id: "w2".to_owned(),
                    workspace_title: "workspace-2".to_owned(),
                    bot: bot("w2"),
                },
            ],
            selected: 0,
            loading: false,
            loaded: true,
            ..Default::default()
        });
        bot_key(&mut state, KeyCode::Char('j'));
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(matches!(state.active_bot(), Some(modal) if modal.workspace_id == "w2"));
        assert_eq!(state.focus, Focus::Timeline);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, params }
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "w2"
        )));

        // B again closes the sidebar Bot directory.
        let actions = bot_key(&mut state, KeyCode::Char('B'));
        assert!(actions.is_empty());
        assert!(!state.is_bot_directory_open());

        // B from hidden sidebar opens the directory, reveals sidebar, focuses it, and requests bots.
        state.sidebar_visible = false;
        let actions = bot_key(&mut state, KeyCode::Char('B'));
        assert!(state.modal.is_none());
        assert!(state.is_bot_directory_open());
        assert!(state.sidebar_visible);
        assert_eq!(state.focus, Focus::Sidebar);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, params }
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "w1"
        )));

        // r while focused in sidebar Bot directory refreshes it.
        let refresh = bot_key(&mut state, KeyCode::Char('r'));
        assert!(refresh.iter().any(|action| matches!(
            action,
            Action::Request { method, params }
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "w1"
        )));

        // Esc closes the sidebar Bot directory and restores workspaces.
        bot_key(&mut state, KeyCode::Esc);
        assert!(!state.is_bot_directory_open());
    }

    fn input_agent(id: &str, workspace_id: &str) -> crate::client::protocol::AgentSnapshot {
        crate::client::protocol::AgentSnapshot {
            id: id.to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some(workspace_id.to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn bot_chat_c_opens_subagent_picker_while_settings_c_still_returns_to_chat() {
        let mut state = bot_input_state();
        state.agents = vec![input_agent("a1", "w1")];
        let bot_tab = crate::state::bot_tab_id("w1");
        state.focus = Focus::Timeline;
        {
            let modal = state.active_bot_mut().unwrap();
            let conversation = modal.conversation.as_mut().unwrap();
            conversation.session_agent_id = Some("bot-session".to_owned());
            modal.turns.push(crate::bot::BotTurn {
                id: "turn-1".to_owned(),
                conversation_id: "conv-1".to_owned(),
                sequence: 1,
                generation: 0,
                status: "running".to_owned(),
                created_at: "2026-12-20T10:00:00Z".to_owned(),
                ..Default::default()
            });
        }
        // c works from Timeline focus in Bot Chat and lists the hidden session,
        // which is absent from agent.list (state.agents).
        let actions = bot_key(&mut state, KeyCode::Char('c'));
        assert!(actions.is_empty());
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(matches!(
                    &picker.kind,
                    crate::state::PickerKind::Subagent { parent_agent_id }
                        if *parent_agent_id == bot_tab
                ));
                assert_eq!(picker.options[0].id, "bot-session");
            }
            other => panic!("expected subagent picker, got {other:?}"),
        }
        bot_key(&mut state, KeyCode::Esc);
        assert!(state.modal.is_none());
        assert!(state.is_bot_tab_active());

        // Sidebar focus still routes c to the Bot Chat subagent action.
        state.focus = Focus::Sidebar;
        let actions = bot_key(&mut state, KeyCode::Char('c'));
        assert!(actions.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.options[0].id == "bot-session"
        ));
        bot_key(&mut state, KeyCode::Esc);

        // Typing mode keeps c as a literal character (same as Agent Insert).
        bot_key(&mut state, KeyCode::Char('i'));
        assert_eq!(state.mode, InputMode::Insert);
        bot_key(&mut state, KeyCode::Char('c'));
        assert!(state.modal.is_none());
        assert_eq!(state.composer.text(), "c");
        bot_key(&mut state, KeyCode::Esc);

        // In Settings, c keeps its Bot subview meaning (back to Chat).
        bot_key(&mut state, KeyCode::Char('s'));
        assert_eq!(state.active_bot().unwrap().view, BotPane::Settings);
        bot_key(&mut state, KeyCode::Char('c'));
        assert_eq!(state.active_bot().unwrap().view, BotPane::Chat);
        assert!(state.modal.is_none());
    }

    #[test]
    fn bot_tab_shortcuts_switch_tabs_preserve_state_and_ctrl_w_is_view_only() {
        let mut state = bot_input_state();
        state.agents = vec![input_agent("a1", "w1"), input_agent("a2", "w1")];
        state.focus = Focus::Timeline;
        {
            let modal = state.active_bot_mut().unwrap();
            modal.scroll = 5;
            modal.follow = false;
        }
        state.composer.set_text("keep me");
        state.mode = InputMode::Insert;
        bot_key(&mut state, KeyCode::Esc);
        assert_eq!(state.mode, InputMode::Normal);

        // l from the Bot tab wraps to the first Agent tab; h goes back.
        bot_key(&mut state, KeyCode::Char('l'));
        assert!(!state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        bot_key(&mut state, KeyCode::Char('h'));
        assert!(state.is_bot_tab_active());
        assert_eq!(state.composer.text(), "keep me");

        // 1-9 selects Agent tabs then the Bot tab.
        bot_key(&mut state, KeyCode::Char('1'));
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        bot_key(&mut state, KeyCode::Char('2'));
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        bot_key(&mut state, KeyCode::Char('3'));
        assert!(state.is_bot_tab_active());
        let modal = state.active_bot().unwrap();
        assert_eq!(state.composer.text(), "keep me");
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(modal.scroll, 5);
        assert!(!modal.follow);

        // Pressing b again jumps to the existing Bot tab without resetting state.
        bot_key(&mut state, KeyCode::Char('2'));
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        let actions = bot_key(&mut state, KeyCode::Char('b'));
        assert!(actions.is_empty());
        assert!(state.is_bot_tab_active());
        assert_eq!(state.composer.text(), "keep me");

        // Ctrl+W closes only the Bot tab view and returns to an Agent tab.
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL),
        );
        assert!(
            !actions.iter().any(|action| matches!(
                action,
                Action::Request { method, .. } if method == crate::bot::BOT_REMOVE_METHOD
            )),
            "Ctrl+W must not remove the Bot: {actions:?}"
        );
        assert!(!state.has_bot_tab("w1"));
        assert!(!state.is_bot_tab_active());
        assert!(state.selected_agent.is_some());
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(state.focus, Focus::Timeline);
    }

    #[test]
    fn bot_typing_and_subviews_own_keys_without_switching_tabs() {
        let mut state = bot_input_state();
        state.agents = vec![input_agent("a1", "w1"), input_agent("a2", "w1")];
        let bot_tab = crate::state::bot_tab_id("w1");
        state.focus = Focus::Timeline;
        state.mode = InputMode::Insert;

        // Insert owns h/l/1-9 as text input.
        bot_key(&mut state, KeyCode::Char('h'));
        bot_key(&mut state, KeyCode::Char('l'));
        bot_key(&mut state, KeyCode::Char('1'));
        assert!(state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        assert_eq!(state.composer.text(), "hl1");
        bot_key(&mut state, KeyCode::Esc);

        // Settings owns keys; l/1 must not switch tabs.
        bot_key(&mut state, KeyCode::Char('s'));
        assert_eq!(state.active_bot().unwrap().view, BotPane::Settings);
        bot_key(&mut state, KeyCode::Char('l'));
        bot_key(&mut state, KeyCode::Char('1'));
        assert!(state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        assert_eq!(state.active_bot().unwrap().view, BotPane::Settings);

        // Model editor (Setup editing) owns keys; digits/letters do not switch.
        let _ = bot_key(&mut state, KeyCode::Char('e'));
        assert_eq!(state.active_bot().unwrap().view, BotPane::Setup);
        assert!(state.active_bot().unwrap().editor.as_ref().unwrap().editing);
        bot_key(&mut state, KeyCode::Char('1'));
        bot_key(&mut state, KeyCode::Char('l'));
        assert!(state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        bot_key(&mut state, KeyCode::Esc);
        assert_eq!(state.active_bot().unwrap().view, BotPane::Settings);

        // Memory editor owns keys as text edits.
        if let Some(modal) = state.active_bot_mut() {
            modal.memory = Some(("old".to_owned(), "rev-1".to_owned()));
        }
        bot_key(&mut state, KeyCode::Char('m'));
        assert_eq!(state.active_bot().unwrap().view, BotPane::MemoryEdit);
        bot_key(&mut state, KeyCode::Char('h'));
        bot_key(&mut state, KeyCode::Char('l'));
        assert!(state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        assert_eq!(state.active_bot().unwrap().memory_draft.text(), "oldhl");
    }

    #[test]
    fn bot_chat_with_sidebar_focus_switches_workspace_with_j_and_k() {
        let mut state = bot_input_state();
        state.workspaces.push(crate::client::protocol::Workspace {
            id: "w2".to_owned(),
            workspace_directory: "/tmp/w2".to_owned(),
            ..Default::default()
        });
        state.agents = vec![input_agent("a1", "w1"), input_agent("a2", "w2")];
        state.focus = Focus::Timeline;

        // Tab moves focus to Sidebar; j switches workspace and leaves Bot view.
        bot_key(&mut state, KeyCode::Tab);
        assert_eq!(state.focus, Focus::Sidebar);
        bot_key(&mut state, KeyCode::Char('j'));
        let other_workspace = state.selected_workspace.clone().expect("workspace");
        assert_ne!(other_workspace, "w1");
        assert!(!state.is_bot_tab_active());

        // Open that workspace's Bot tab, focus Sidebar, and k switches back.
        let _ = bot_key(&mut state, KeyCode::Char('b'));
        assert!(state.is_bot_tab_active());
        bot_key(&mut state, KeyCode::Tab);
        assert_eq!(state.focus, Focus::Sidebar);
        bot_key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.selected_workspace.as_deref(), Some("w1"));
        assert!(!state.is_bot_tab_active());
        assert!(state.has_bot_tab("w1"));
    }

    fn state_with_pending_permission() -> AppState {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.workspaces = vec![crate::client::protocol::Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        let mut agent = input_agent("a1", "w1");
        agent.pending_permissions = vec![
            crate::client::protocol::PendingPermission::from_value(&serde_json::json!({
                "id": "perm-1", "provider": "codex", "name": "bash", "kind": "tool",
                "actions": [
                    {"id": "deny", "label": "Deny", "behavior": "deny",
                     "variant": "danger", "intent": "dismiss"},
                    {"id": "allow", "label": "Allow once", "behavior": "allow",
                     "variant": "primary"}
                ]
            }))
            .expect("permission"),
        ];
        state.agents = vec![agent];
        state.selected_agent = Some("a1".to_owned());
        state.focus = Focus::Timeline;
        state
    }

    #[test]
    fn agent_tab_y_and_d_resolve_pending_permission_in_normal_mode() {
        let mut state = state_with_pending_permission();
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(matches!(
            actions.as_slice(),
            [Action::ResolvePermission { behavior, selected_action_id, .. }]
                if behavior == "allow" && selected_action_id.as_deref() == Some("allow")
        ));
        let actions = input_handle_key(&mut state, KeyCode::Char('d'));
        assert!(matches!(
            actions.as_slice(),
            [Action::ResolvePermission { behavior, selected_action_id, .. }]
                if behavior == "deny" && selected_action_id.as_deref() == Some("deny")
        ));

        // Same shortcuts work with focus on the sidebar.
        state.focus = Focus::Sidebar;
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(matches!(
            actions.as_slice(),
            [Action::ResolvePermission { behavior, .. }] if behavior == "allow"
        ));
    }

    #[test]
    fn agent_tab_y_and_d_do_not_conflict_with_text_input() {
        let mut state = state_with_pending_permission();
        state.mode = InputMode::Insert;
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        let actions = input_handle_key(&mut state, KeyCode::Char('d'));
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "yd");
        assert_eq!(state.total_pending_permissions(), 1);

        // Modal input keeps its own handling; y/d do not resolve behind it.
        state.mode = InputMode::Normal;
        state.modal = Some(Modal::RenameAgent(RenameAgentModal::default()));
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        state.modal = None;

        // y/d do not resolve an Agent Tab permission while the Bot Tab is active.
        state = state_with_pending_permission();
        state.server_capabilities = crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect();
        let _ = bot_key(&mut state, KeyCode::Char('b'));
        assert!(state.is_bot_tab_active());
        let actions = bot_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        let actions = bot_key(&mut state, KeyCode::Char('d'));
        assert!(actions.is_empty());
        assert_eq!(state.total_pending_permissions(), 1);
    }

    fn state_awaiting_confirmation() -> AppState {
        let mut state = state_with_pending_permission();
        state.agents[0].pending_permissions.clear();
        state.agents[0].requires_attention = false;
        state.agents[0].attention_reason = None;
        state.agents[0].status = "idle".to_owned();
        state
    }

    #[test]
    fn agent_tab_y_and_d_quick_reply_when_waiting_for_confirmation() {
        let mut state = state_awaiting_confirmation();
        state.composer.set_text("draft keeps");
        assert!(state.current_agent_awaiting_confirmation());

        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(matches!(
            actions.as_slice(),
            [Action::SendMessage { agent_id, text, active_turn_behavior, images, attachments }]
                if agent_id == "a1"
                    && text == "yes, continue"
                    && active_turn_behavior.is_none()
                    && images.is_empty()
                    && attachments.is_empty()
        ));
        assert_eq!(state.composer.text(), "draft keeps");
        assert_eq!(state.status_message, "Sending message…");

        let actions = input_handle_key(&mut state, KeyCode::Char('d'));
        assert!(matches!(
            actions.as_slice(),
            [Action::SendMessage { agent_id, text, .. }]
                if agent_id == "a1" && text == "no, deny"
        ));
        assert_eq!(state.composer.text(), "draft keeps");

        // Works with sidebar focus too; running agents do not accept quick replies.
        state.focus = Focus::Sidebar;
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(matches!(
            actions.as_slice(),
            [Action::SendMessage { text, .. }] if text == "yes, continue"
        ));
        state.agents[0].status = "running".to_owned();
        assert!(!state.current_agent_awaiting_confirmation());
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        assert_eq!(state.status_message, "Agent is still running");
    }

    #[test]
    fn agent_tab_quick_reply_does_not_conflict_with_text_input_or_modals() {
        let mut state = state_awaiting_confirmation();
        state.mode = InputMode::Insert;
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        let actions = input_handle_key(&mut state, KeyCode::Char('d'));
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "yd");

        state.mode = InputMode::Normal;
        state.modal = Some(Modal::RenameAgent(RenameAgentModal::default()));
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        state.modal = None;

        state.server_capabilities = crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect();
        let _ = bot_key(&mut state, KeyCode::Char('b'));
        assert!(state.is_bot_tab_active());
        let actions = bot_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        let actions = bot_key(&mut state, KeyCode::Char('d'));
        assert!(actions.is_empty());
    }

    #[test]
    fn page_keys_scroll_timeline_with_clamp_and_jk_still_work() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.selected_agent = Some("a1".to_owned());
        state.focus = Focus::Timeline;
        {
            let view = state.view_mut("a1");
            view.height = 11; // page step = height - 1 = 10
            view.total_lines = 100;
            view.scroll = 50;
            view.follow = false;
        }
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.timeline_views["a1"].scroll, 60);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.timeline_views["a1"].scroll, 50);

        for _ in 0..10 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert_eq!(state.timeline_views["a1"].scroll, 89);
        assert!(state.timeline_views["a1"].follow);
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.timeline_views["a1"].scroll, 89);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.timeline_views["a1"].scroll, 79);
        assert!(!state.timeline_views["a1"].follow);

        // j/k still scroll one line.
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.timeline_views["a1"].scroll, 80);
        input_handle_key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.timeline_views["a1"].scroll, 79);

        for _ in 0..20 {
            input_handle_key(&mut state, KeyCode::PageUp);
        }
        assert_eq!(state.timeline_views["a1"].scroll, 0);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.timeline_views["a1"].scroll, 0);
    }

    #[test]
    fn page_keys_move_sidebar_workspace_selection_without_wrapping() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        for index in 0..25 {
            state.workspaces.push(crate::client::protocol::Workspace {
                id: format!("w{index:02}"),
                name: format!("ws-{index:02}"),
                workspace_directory: format!("/tmp/ws-{index:02}"),
                status: "done".to_owned(),
                ..Default::default()
            });
        }
        state.focus = Focus::Sidebar;
        state.mode = InputMode::Normal;
        let ids = state.ordered_workspace_ids();
        assert!(ids.len() >= 25, "ordered ids: {ids:?}");
        let first = ids[0].clone();
        state.selected_workspace = Some(first);
        let expected_at = |state: &AppState, ids: &[String], index: usize| {
            assert_eq!(
                state.selected_workspace.as_deref(),
                Some(ids[index.min(ids.len() - 1)].as_str())
            );
        };

        input_handle_key(&mut state, KeyCode::PageDown);
        expected_at(&state, &ids, 10);
        input_handle_key(&mut state, KeyCode::PageDown);
        expected_at(&state, &ids, 20);
        for _ in 0..5 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        expected_at(&state, &ids, ids.len() - 1);
        input_handle_key(&mut state, KeyCode::PageUp);
        expected_at(&state, &ids, ids.len() - 11);

        let before = state.selected_workspace.clone();
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert_ne!(state.selected_workspace, before, "j still moves selection");
    }

    #[test]
    fn page_keys_scroll_file_tab_help_usage_and_online_modal() {
        use crate::state::{FileTabState, OnlineModal, UsageModal};

        let mut state = AppState::new("ws://example.invalid".to_owned());
        let mut tab = FileTabState::new(
            "w1".to_owned(),
            "local".to_owned(),
            "/tmp".to_owned(),
            "big.txt".to_owned(),
            false,
        );
        tab.max_scroll_y = 200;
        tab.viewport_height = 20; // page step = 18
        let tab_id = tab.id.clone();
        state.file_tabs.insert(tab_id.clone(), tab);
        state.selected_agent = Some(tab_id.clone());
        state.focus = Focus::Timeline;
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 18);
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 36);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 18);
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 19);
        input_handle_key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 18);
        for _ in 0..20 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 200);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 182);

        // Help modal scrolls by line/page/home/end and clamps at the top.
        state.selected_agent = None;
        state.help_scroll = 0;
        state.help_page_rows = 0;
        state.modal = Some(Modal::Help);
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.help_scroll, PAGE_SCROLL_LINES as u16);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.help_scroll, 0);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.help_scroll, 0);
        input_handle_key(&mut state, KeyCode::Down);
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.help_scroll, 2);
        input_handle_key(&mut state, KeyCode::Up);
        input_handle_key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.help_scroll, 0);
        input_handle_key(&mut state, KeyCode::End);
        assert_eq!(state.help_scroll, u16::MAX);
        input_handle_key(&mut state, KeyCode::Char('g'));
        assert_eq!(state.help_scroll, 0);
        input_handle_key(&mut state, KeyCode::Char('G'));
        assert_eq!(state.help_scroll, u16::MAX);
        input_handle_key(&mut state, KeyCode::Home);
        assert_eq!(state.help_scroll, 0);
        // Short terminals cap PageDown to the visible Help body rows.
        state.help_page_rows = 5;
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.help_scroll, 5);
        input_handle_key(&mut state, KeyCode::Esc);
        assert!(state.modal.is_none());
        assert_eq!(state.help_scroll, 0);
        assert_eq!(state.help_page_rows, 0);

        // Usage modal scrolls by page; PageUp saturates at 0.
        state.modal = Some(Modal::Usage(UsageModal::default()));
        input_handle_key(&mut state, KeyCode::PageDown);
        let scroll = match &state.modal {
            Some(Modal::Usage(modal)) => modal.scroll,
            _ => panic!("usage modal"),
        };
        assert_eq!(scroll, PAGE_SCROLL_LINES as u16);
        input_handle_key(&mut state, KeyCode::PageUp);
        input_handle_key(&mut state, KeyCode::PageUp);
        let scroll = match &state.modal {
            Some(Modal::Usage(modal)) => modal.scroll,
            _ => panic!("usage modal"),
        };
        assert_eq!(scroll, 0);

        // Online modal scrolls its body (e.g. long logged-in host list).
        state.modal = Some(Modal::Online(OnlineModal::default()));
        input_handle_key(&mut state, KeyCode::PageDown);
        let scroll = match &state.modal {
            Some(Modal::Online(modal)) => modal.scroll,
            _ => panic!("online modal"),
        };
        assert_eq!(scroll, PAGE_SCROLL_LINES as u16);
        input_handle_key(&mut state, KeyCode::PageUp);
        let scroll = match &state.modal {
            Some(Modal::Online(modal)) => modal.scroll,
            _ => panic!("online modal"),
        };
        assert_eq!(scroll, 0);
    }

    #[test]
    fn help_modal_wheel_scrolls_and_click_closes() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.modal = Some(Modal::Help);
        state.help_scroll = 0;
        state.help_page_rows = 0;
        let wheel = |kind| MouseEvent {
            kind,
            column: 20,
            row: 5,
            modifiers: KeyModifiers::NONE,
        };
        let _ = handle_mouse(&mut state, wheel(MouseEventKind::ScrollDown));
        assert_eq!(state.help_scroll, 3);
        let _ = handle_mouse(&mut state, wheel(MouseEventKind::ScrollDown));
        assert_eq!(state.help_scroll, 6);
        let _ = handle_mouse(&mut state, wheel(MouseEventKind::ScrollUp));
        assert_eq!(state.help_scroll, 3);
        let _ = handle_mouse(&mut state, wheel(MouseEventKind::ScrollUp));
        let _ = handle_mouse(&mut state, wheel(MouseEventKind::ScrollUp));
        assert_eq!(state.help_scroll, 0);
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 20,
            row: 5,
            modifiers: KeyModifiers::NONE,
        };
        let _ = handle_mouse(&mut state, click);
        assert!(state.modal.is_none());
    }

    #[test]
    fn page_keys_move_history_bot_directory_schedules_and_command_center_and_picker() {
        use crate::client::protocol::{AgentSnapshot, SelectOption};
        use crate::history::HistoryEntry;
        use crate::schedules::ScheduleSummary;
        use crate::state::{
            BotDirectoryEntry, BotDirectoryState, HistoryModal, ScheduleDetailState,
            ScheduleFormState, SchedulesModal, SchedulesView, UsageModal,
        };
        use serde_json::json;

        // History list (left sidebar).
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.sidebar_visible = true;
        state.focus = Focus::Sidebar;
        let entries: Vec<HistoryEntry> = (0..25)
            .map(|index| HistoryEntry {
                host_id: "local".to_owned(),
                agent: AgentSnapshot {
                    id: format!("h{index:02}"),
                    status: "idle".to_owned(),
                    ..Default::default()
                },
                placement: Default::default(),
            })
            .collect();
        state.history_panel = Some(Box::new(HistoryModal {
            entries,
            ..Default::default()
        }));
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.history_panel.as_ref().unwrap().selected, 10);
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.history_panel.as_ref().unwrap().selected, 20);
        for _ in 0..3 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert_eq!(state.history_panel.as_ref().unwrap().selected, 24);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.history_panel.as_ref().unwrap().selected, 14);
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.history_panel.as_ref().unwrap().selected, 15);
        input_handle_key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.history_panel.as_ref().unwrap().selected, 14);
        state.history_panel = None;

        // Global Bot directory (left sidebar).
        state.bot_directory = Some(BotDirectoryState {
            rows: (0..25)
                .map(|index| BotDirectoryEntry {
                    host_label: "Local".to_owned(),
                    workspace_id: format!("w{index:02}"),
                    workspace_title: format!("ws-{index:02}"),
                    bot: Default::default(),
                })
                .collect(),
            ..Default::default()
        });
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.bot_directory.as_ref().unwrap().selected, 10);
        for _ in 0..3 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert_eq!(state.bot_directory.as_ref().unwrap().selected, 24);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.bot_directory.as_ref().unwrap().selected, 14);
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.bot_directory.as_ref().unwrap().selected, 15);
        state.bot_directory = None;

        // Schedules list, detail, and form.
        let schedule_entry = |index: usize| {
            let mut schedule = ScheduleSummary::from_value(&json!({
                "id": format!("s{index:02}"),
                "workspaceId": "w1",
                "name": format!("schedule-{index:02}"),
                "prompt": "run it",
                "cadence": {"type": "cron", "expression": "0 9 * * *"},
                "target": {"type": "new-agent", "config": {"provider": "codex"}},
                "status": "active",
                "createdAt": "2026-12-19T10:00:00Z",
                "updatedAt": "2026-12-19T10:00:00Z",
                "nextRunAt": "2099-12-20T01:00:00Z"
            }))
            .expect("schedule");
            schedule.host_id = "local".to_owned();
            schedule
        };
        state.schedules_panel = Some(Box::new(SchedulesModal {
            entries: (0..25).map(schedule_entry).collect(),
            view: SchedulesView::List,
            ..Default::default()
        }));
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.schedules_panel.as_ref().unwrap().selected, 10);
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.schedules_panel.as_ref().unwrap().selected, 20);
        for _ in 0..3 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert_eq!(state.schedules_panel.as_ref().unwrap().selected, 24);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.schedules_panel.as_ref().unwrap().selected, 14);

        state.schedules_panel = Some(Box::new(SchedulesModal {
            view: SchedulesView::Detail,
            detail: Some(ScheduleDetailState::default()),
            ..Default::default()
        }));
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(
            state
                .schedules_panel
                .as_ref()
                .unwrap()
                .detail
                .as_ref()
                .unwrap()
                .scroll,
            10
        );
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(
            state
                .schedules_panel
                .as_ref()
                .unwrap()
                .detail
                .as_ref()
                .unwrap()
                .scroll,
            0
        );

        state.schedules_panel = Some(Box::new(SchedulesModal {
            view: SchedulesView::Form,
            form: Some(ScheduleFormState::default()),
            ..Default::default()
        }));
        input_handle_key(&mut state, KeyCode::PageDown);
        {
            let form = state
                .schedules_panel
                .as_ref()
                .unwrap()
                .form
                .as_ref()
                .unwrap();
            assert_eq!(form.scroll, 10);
            assert!(form.manual_scroll);
        }
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(
            state
                .schedules_panel
                .as_ref()
                .unwrap()
                .form
                .as_ref()
                .unwrap()
                .scroll,
            0
        );
        input_handle_key(&mut state, KeyCode::Tab);
        assert!(
            !state
                .schedules_panel
                .as_ref()
                .unwrap()
                .form
                .as_ref()
                .unwrap()
                .manual_scroll,
            "cycling fields resumes focus-following scroll"
        );
        state.schedules_panel = None;

        // Command Center result list: PageUp/PageDown clamps without wrapping.
        for index in 0..6 {
            state.workspaces.push(crate::client::protocol::Workspace {
                id: format!("cmd-w{index}"),
                name: format!("cmd-ws-{index}"),
                workspace_directory: format!("/tmp/cmd-ws-{index}"),
                status: "done".to_owned(),
                ..Default::default()
            });
            state.agents.push(input_agent(
                &format!("cmd-a{index}"),
                &format!("cmd-w{index}"),
            ));
        }
        state.modal = Some(Modal::CommandCenter(Box::default()));
        let items_len = state.command_center_flat_items().len();
        assert!(items_len > 10, "items: {items_len}");
        input_handle_key(&mut state, KeyCode::PageDown);
        let selected = state
            .command_center_selected_index(&state.command_center_flat_items())
            .unwrap();
        assert_eq!(selected, 10);
        for _ in 0..10 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        let selected = state
            .command_center_selected_index(&state.command_center_flat_items())
            .unwrap();
        assert_eq!(selected, items_len - 1);
        input_handle_key(&mut state, KeyCode::PageUp);
        let selected = state
            .command_center_selected_index(&state.command_center_flat_items())
            .unwrap();
        assert_eq!(selected, items_len.saturating_sub(11));

        // Picker list: PageUp/PageDown clamps; Up/Down still wrap as before.
        state.modal = Some(Modal::Picker(PickerModal {
            kind: PickerKind::Model,
            agent_id: "a1".to_owned(),
            provider: "codex".to_owned(),
            current_id: None,
            title: "Model".to_owned(),
            options: (0..25)
                .map(|index| SelectOption {
                    id: format!("m{index:02}"),
                    label: format!("model-{index:02}"),
                })
                .collect(),
            selected_idx: 0,
            loading: false,
            filter: String::new(),
            error: None,
        }));
        input_handle_key(&mut state, KeyCode::PageDown);
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.selected_idx == 10
        ));
        for _ in 0..3 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.selected_idx == 24
        ));
        input_handle_key(&mut state, KeyCode::PageUp);
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.selected_idx == 14
        ));
        input_handle_key(&mut state, KeyCode::Down);
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.selected_idx == 15
        ));
        input_handle_key(&mut state, KeyCode::Up);
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.selected_idx == 14
        ));
        // Usage modal page clamp while a modal is open.
        state.modal = Some(Modal::Usage(UsageModal::default()));
        input_handle_key(&mut state, KeyCode::PageDown);
        assert!(matches!(
            &state.modal,
            Some(Modal::Usage(modal)) if modal.scroll == 10
        ));
    }

    #[test]
    fn page_keys_move_new_agent_lists_and_bot_subviews() {
        use crate::client::protocol::{ModelInfo, ProviderInfo};
        use crate::state::{BotEditor, BotEditorField, NewAgentModal};

        let mut state = AppState::new("ws://example.invalid".to_owned());
        let providers: Vec<ProviderInfo> = (0..25)
            .map(|index| ProviderInfo {
                provider: format!("p{index:02}"),
                available: true,
                error: None,
            })
            .collect();
        let models: Vec<ModelInfo> = (0..25)
            .map(|index| ModelInfo {
                id: format!("m{index:02}"),
                label: format!("model-{index:02}"),
                thinking_options: vec![],
            })
            .collect();
        for provider in &providers {
            state
                .provider_models_cache
                .insert(provider.provider.clone(), models.clone());
        }
        let mut modal = NewAgentModal {
            providers: providers.clone(),
            models: models.clone(),
            focus: ModalFocus::Provider,
            ..Default::default()
        };
        modal.desired_provider = Some(providers[0].provider.clone());
        state.modal = Some(Modal::NewAgent(modal));

        // Provider list.
        input_handle_key(&mut state, KeyCode::PageDown);
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.provider_idx == 10
        ));
        for _ in 0..3 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.provider_idx == 24
        ));
        input_handle_key(&mut state, KeyCode::PageUp);
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.provider_idx == 14
        ));
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.provider_idx == 15
        ));
        input_handle_key(&mut state, KeyCode::Char('k'));
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.provider_idx == 14
        ));

        // Model list.
        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.focus = ModalFocus::Model;
            modal.models = models.clone();
            modal.model_idx = 0;
        }
        input_handle_key(&mut state, KeyCode::PageDown);
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.model_idx == 10
        ));
        for _ in 0..3 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.model_idx == 24
        ));
        input_handle_key(&mut state, KeyCode::PageUp);
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.model_idx == 14
        ));

        // Global model search results (one provider so there are 25 matches).
        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.providers = vec![providers[0].clone()];
            modal.focus = ModalFocus::Search;
            modal.search_idx = 0;
            modal.search_filter.clear();
        }
        input_handle_key(&mut state, KeyCode::PageDown);
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.search_idx == 10
        ));
        for _ in 0..10 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.search_idx == 24
        ));
        input_handle_key(&mut state, KeyCode::PageUp);
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.search_idx == 14
        ));

        // Bot Chat / Settings / Setup / MemoryEdit scrolling.
        let mut state = bot_input_state();
        state.focus = Focus::Timeline;
        if let Some(modal) = state.active_bot_mut() {
            modal.scroll = 20;
            modal.follow = false;
        }
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.active_bot().unwrap().scroll, 30);
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.active_bot().unwrap().scroll, 20);
        bot_key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.active_bot().unwrap().scroll, 21);
        bot_key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.active_bot().unwrap().scroll, 20);

        let _ = state.open_bot_settings();
        if let Some(modal) = state.active_bot_mut() {
            modal.scroll = 5;
        }
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.active_bot().unwrap().scroll, 15);
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.active_bot().unwrap().scroll, 5);

        if let Some(modal) = state.active_bot_mut() {
            modal.view = BotPane::Setup;
            modal.editor = Some(BotEditor {
                providers: providers.clone(),
                provider_idx: 0,
                field: BotEditorField::Provider,
                desired_provider: providers[0].provider.clone(),
                models: models.clone(),
                model_idx: 0,
                ..Default::default()
            });
        }
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .provider_idx,
            10
        );
        for _ in 0..3 {
            bot_key(&mut state, KeyCode::PageDown);
        }
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .provider_idx,
            24
        );
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .provider_idx,
            14
        );
        bot_key(&mut state, KeyCode::Char('j'));
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .provider_idx,
            15
        );
        if let Some(modal) = state.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.field = BotEditorField::Model;
            editor.models = models.clone();
            editor.model_idx = 0;
        }
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .model_idx,
            10
        );
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .model_idx,
            0
        );

        // Memory editor scroll uses the shared bot scroll state.
        if let Some(modal) = state.active_bot_mut() {
            modal.view = BotPane::MemoryEdit;
            modal.scroll = 30;
            modal.follow = false;
        }
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.active_bot().unwrap().scroll, 40);
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.active_bot().unwrap().scroll, 30);
    }

    #[test]
    fn context_usage_modal_shortcut_close_and_switch_to_account_usage() {
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        // No agent selected -> status hint, modal stays closed.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.status_message, "No agent selected");

        // Receive agent with lastUsage via agent.update and open with C.
        state.workspaces.push(crate::client::protocol::Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.on_event(
            "agent.update",
            &serde_json::json!({
                "kind": "upsert",
                "agent": {
                    "id": "a1",
                    "provider": "claude",
                    "workspaceId": "w1",
                    "status": "idle",
                    "title": "ctx-agent",
                    "lastUsage": {
                        "contextWindowUsedTokens": 100000,
                        "contextWindowMaxTokens": 200000,
                        "totalCostUsd": 0.25
                    }
                }
            }),
        );
        assert_eq!(
            state
                .current_agent()
                .and_then(|a| a.last_usage.as_ref())
                .and_then(|u| u.context_window_used_tokens),
            Some(100_000)
        );

        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT),
        );
        assert!(matches!(state.modal, Some(Modal::ContextUsage)));

        // Esc / C closes modal.
        handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.modal.is_none());

        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT),
        );
        assert!(matches!(state.modal, Some(Modal::ContextUsage)));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT),
        );
        assert!(state.modal.is_none());

        // Pressing u inside ContextUsage switches directly to account-level Usage modal.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT),
        );
        assert!(matches!(state.modal, Some(Modal::ContextUsage)));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::NONE),
        );
        assert!(matches!(state.modal, Some(Modal::Usage(_))));
    }

    #[test]
    fn composer_autocomplete_keys_esc_tab_enter_and_prompt_suggestion() {
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".into());
        state.server_capabilities = vec![
            crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned(),
            crate::command_center::DIRECTORY_SUGGESTIONS_METHOD.to_owned(),
        ];
        state.workspaces.push(crate::client::protocol::Workspace {
            id: "ws-1".into(),
            name: "demo".into(),
            workspace_directory: "/repo".into(),
            host_id: crate::client::LOCAL_HOST_ID.into(),
            ..Default::default()
        });
        state.agents.push(crate::client::protocol::AgentSnapshot {
            id: "agent-1".into(),
            provider: "claude".into(),
            cwd: "/repo".into(),
            workspace_id: Some("ws-1".into()),
            status: "idle".into(),
            host_id: crate::client::LOCAL_HOST_ID.into(),
            prompt_suggestion: Some("Run cargo test".into()),
            ..Default::default()
        });
        state.selected_workspace = Some("ws-1".into());
        state.selected_agent = Some("agent-1".into());
        state.mode = InputMode::Insert;

        // Tab on empty draft accepts prompt suggestion.
        let actions = handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "Run cargo test");

        // Clear with Ctrl+U and type `/` to trigger slash commands.
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        assert!(state.composer.is_empty());
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE),
        );
        assert_eq!(actions.len(), 1);
        assert!(state.composer_autocomplete_visible());

        // Populate response via ClientEvent::RpcResult.
        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            method: crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned(),
            request_id: "req-1".to_owned(),
            result: serde_json::json!({
                "agentId": "agent-1",
                "commands": [
                    { "name": "compact", "description": "Compact", "argumentHint": "" },
                    { "name": "clear", "description": "Clear", "argumentHint": "" }
                ],
                "error": null
            }),
        });

        // Down selects 2nd item, Enter applies without sending.
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        let send_actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(
            send_actions.is_empty(),
            "Enter should apply autocomplete, not send"
        );
        assert_eq!(state.composer.text(), "/clear ");
        assert!(!state.composer_autocomplete_visible());

        // Trigger `@`, press Esc once to dismiss popup while staying in Insert,
        // then Esc again to return to Normal.
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('@'), KeyModifiers::NONE),
        );
        assert!(state.composer_autocomplete_visible());
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!state.composer_autocomplete_visible());
        assert_eq!(state.mode, InputMode::Insert);
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(state.mode, InputMode::Normal);
    }

    #[test]
    fn permission_detail_keys_select_non_primary_action_and_avoid_timeline_enter_conflict() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(crate::client::protocol::AgentSnapshot {
            id: "a1".to_owned(),
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            provider: "claude".to_owned(),
            status: "running".to_owned(),
            title: Some("Worker".to_owned()),
            pending_permissions: vec![
                crate::client::protocol::PendingPermission::from_value(&serde_json::json!({
                    "id": "p1",
                    "provider": "claude",
                    "name": "Bash",
                    "kind": "tool",
                    "detail": {"type": "shell", "command": "cargo test", "cwd": "/repo"},
                    "actions": [
                        {"id": "deny", "label": "Deny", "behavior": "deny", "intent": "dismiss"},
                        {"id": "once", "label": "Allow once", "behavior": "allow", "variant": "primary"},
                        {"id": "session", "label": "Allow session", "behavior": "allow", "variant": "outline"}
                    ]
                }))
                .unwrap(),
                crate::client::protocol::PendingPermission::from_value(&serde_json::json!({
                    "id": "p2",
                    "provider": "codex",
                    "name": "CodexPlanApproval",
                    "kind": "plan",
                    "metadata": {"planText": "# Plan\n\n- step 1"}
                }))
                .unwrap(),
            ],
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        state.focus = Focus::Timeline;
        // Put a tool entry in timeline to test Enter conflict avoidance.
        let tl = state.timelines.entry("a1".to_owned()).or_default();
        let tool_entry = crate::client::protocol::TimelineEntry {
            provider: "claude".to_owned(),
            item: serde_json::json!({
                "type": "tool_call",
                "callId": "call-1",
                "name": "Bash"
            }),
            seq_start: 1,
            seq_end: 1,
            ..Default::default()
        };
        let tool_key = tool_entry.entry_key();
        tl.entries.push(tool_entry);

        // When a timeline entry is explicitly selected, Enter toggles tool instead of opening modal.
        state.view_mut("a1").selected_entry = Some(0);
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(state.modal.is_none());
        assert!(state.view_mut("a1").expanded.contains(&tool_key));

        // Uppercase P always opens PermissionDetail regardless of timeline selection.
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('P'), KeyModifiers::NONE),
        );
        assert!(matches!(state.modal, Some(Modal::PermissionDetail(_))));
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.modal.is_none());

        // Without explicit timeline selection, Enter opens PermissionDetail.
        state.view_mut("a1").selected_entry = None;
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(matches!(state.modal, Some(Modal::PermissionDetail(_))));

        // Cycle to p2 (plan), toggle plan collapse with Space, then cycle back with P.
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if m.permission.id == "p2" && m.plan_expanded
        ));
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if !m.plan_expanded
        ));
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('P'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if m.permission.id == "p1"
        ));

        // Scroll with j/k/PgDn/PgUp.
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if m.scroll == PAGE_STEP as usize
        ));
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if m.scroll == 0
        ));

        // Number key 3 submits non-primary action ("session").
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::ResolvePermission {
                request_id,
                behavior,
                selected_action_id,
                ..
            }] if request_id == "p1"
                && behavior == "allow"
                && selected_action_id.as_deref() == Some("session")
        ));
    }

    #[test]
    fn permission_detail_mouse_click_bar_actions_plan_toggle_and_outside_close() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(crate::client::protocol::AgentSnapshot {
            id: "a1".to_owned(),
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            provider: "codex".to_owned(),
            status: "running".to_owned(),
            title: Some("Planner".to_owned()),
            pending_permissions: vec![
                crate::client::protocol::PendingPermission::from_value(&serde_json::json!({
                    "id": "p-plan",
                    "provider": "codex",
                    "name": "CodexPlanApproval",
                    "kind": "plan",
                    "metadata": {"planText": "# Plan\n\n- step 1"},
                    "actions": [
                        {"id": "dismiss", "label": "Dismiss", "behavior": "deny", "intent": "dismiss"},
                        {"id": "implement", "label": "Implement", "behavior": "allow", "variant": "primary", "intent": "implement"},
                        {"id": "implement_clean", "label": "Clear & implement", "behavior": "allow", "variant": "outline"}
                    ]
                }))
                .unwrap(),
            ],
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        state.focus = Focus::Timeline;

        let backend = ratatui::backend::TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut state))
            .unwrap();

        // Click permission bar top row (details) to open modal.
        let details_rect = state.layout.permission_details.expect("permission_details");
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: details_rect.x + 1,
            row: details_rect.y,
            modifiers: KeyModifiers::NONE,
        };
        let _ = handle_mouse(&mut state, click);
        assert!(matches!(state.modal, Some(Modal::PermissionDetail(_))));

        // Render modal to populate click targets.
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut state))
            .unwrap();
        let modal_layout = state.layout.modal.clone().expect("modal layout");
        let plan_toggle = modal_layout.permission_plan_toggle.expect("plan toggle");
        let _ = handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: plan_toggle.x + 1,
                row: plan_toggle.y,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if !m.plan_expanded
        ));

        // Click the 3rd action chip ("Clear & implement").
        let (btn_rect, idx) = modal_layout.permission_actions[2];
        assert_eq!(idx, 2);
        let actions = handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: btn_rect.x + 1,
                row: btn_rect.y,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::ResolvePermission {
                selected_action_id,
                ..
            }] if selected_action_id.as_deref() == Some("implement_clean")
        ));

        // While the decision is submitting, clicking outside must not close it.
        let _ = handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 0,
                row: 0,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert!(matches!(state.modal, Some(Modal::PermissionDetail(_))));
        // After the RPC fails (unlocked), clicking outside closes it.
        let _ = state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            method: "agent.permission.resolve.request".to_owned(),
            request_id: None,
            code: "internal".to_owned(),
            message: "boom".to_owned(),
        });
        let _ = handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 0,
                row: 0,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert!(state.modal.is_none());
    }

    #[test]
    fn git_diff_modal_keyboard_and_mouse_interactions() {
        use crate::client::protocol::Workspace;
        use crate::git_diff::{
            CHECKOUT_DIFF_GET_METHOD, CHECKOUT_STATUS_GET_METHOD, DiffFileStatus, ParsedDiffFile,
        };
        use crate::state::GitDiffFocus;

        let mut state = AppState::new("ws://local".to_owned());
        state.server_capabilities = vec![
            CHECKOUT_STATUS_GET_METHOD.to_owned(),
            CHECKOUT_DIFF_GET_METHOD.to_owned(),
        ];
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            name: "ait-tui".to_owned(),
            workspace_directory: "/repo".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("ws-1".to_owned());

        // Normal `D` opens GitDiff modal and triggers status + diff requests.
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('D'), KeyModifiers::SHIFT),
        );
        assert_eq!(actions.len(), 2);
        assert!(matches!(state.modal, Some(Modal::GitDiff(_))));

        if let Some(Modal::GitDiff(modal)) = &mut state.modal {
            modal.diff_loading = false;
            modal.diff_max_scroll_y = 50;
            modal.diff_viewport_height = 20;
            modal.diff_files = (0..15)
                .map(|i| ParsedDiffFile {
                    path: format!("src/file_{i}.rs"),
                    old_path: None,
                    is_new: false,
                    is_deleted: false,
                    additions: 1,
                    deletions: 0,
                    hunks: vec![],
                    status: DiffFileStatus::Ok,
                })
                .collect();
        }

        // Files pane navigation with j/k and PageDown/PageUp.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE),
        );
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        );
        if let Some(Modal::GitDiff(modal)) = &state.modal {
            assert_eq!(modal.selected_file, 11);
            assert_eq!(modal.focus, GitDiffFocus::Files);
        }

        // Tab switches to Diff pane; j/PageDown/W/[/] work in Diff focus.
        handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        );
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('W'), KeyModifiers::SHIFT),
        );
        if let Some(Modal::GitDiff(modal)) = &state.modal {
            assert_eq!(modal.focus, GitDiffFocus::Diff);
            assert!(modal.diff_scroll_y > 0);
            assert!(modal.wrap);
        }

        // `]` advances file even when Diff pane is focused and resets diff scroll.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE),
        );
        if let Some(Modal::GitDiff(modal)) = &state.modal {
            assert_eq!(modal.selected_file, 12);
            assert_eq!(modal.diff_scroll_y, 0);
        }

        // `m` cycles compare mode and emits a diff request.
        let mode_actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE),
        );
        assert_eq!(mode_actions.len(), 1);
        assert!(matches!(
            &mode_actions[0],
            Action::Request { method, params }
                if method == CHECKOUT_DIFF_GET_METHOD && params["compare"]["mode"] == "base"
        ));

        // `r` refreshes both status and diff.
        let refresh_actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE),
        );
        assert_eq!(refresh_actions.len(), 2);

        // Esc closes modal.
        handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.modal.is_none());
    }

    #[test]
    fn bot_memory_edit_cursor_front_multi_line_cjk_stays_open() {
        use crate::bot::BOT_MEMORY_UPDATE_METHOD;

        let mut state = bot_input_state();
        if let Some(modal) = state.active_bot_mut() {
            modal.memory = Some(("old".to_owned(), "rev-1".to_owned()));
        }
        bot_key(&mut state, KeyCode::Char('s'));
        bot_key(&mut state, KeyCode::Char('m'));
        assert_eq!(state.active_bot().unwrap().view, BotPane::MemoryEdit);

        let draft = "第一行你好\nsecond line\n第三行结束";
        if let Some(modal) = state.active_bot_mut() {
            modal.memory_draft.set_text(draft);
        }
        let render = |state: &mut AppState| {
            let backend = ratatui::backend::TestBackend::new(80, 24);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal
                .draw(|frame| crate::ui::draw(frame, state))
                .unwrap();
        };
        let assert_editing = |state: &AppState| {
            assert_eq!(
                state.active_bot().map(|modal| modal.view),
                Some(BotPane::MemoryEdit)
            );
            assert!(state.modal.is_none());
            assert!(!state.should_quit);
        };
        render(&mut state);

        // Moving left across CJK bytes and the newline into the earlier line
        // used to underflow on a later line's `cursor - line_start` in
        // `memory_draft_lines`, aborting the TUI. Every step must stay in the
        // editor and render cleanly.
        let mut steps = 0;
        while state.active_bot().unwrap().memory_draft.cursor() > 0 {
            let actions = bot_key(&mut state, KeyCode::Left);
            assert!(actions.is_empty());
            assert_editing(&state);
            render(&mut state);
            steps += 1;
            assert!(steps <= draft.chars().count());
        }
        assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), 0);
        assert_eq!(state.active_bot().unwrap().memory_draft.text(), draft);

        // Home / Ctrl+A / Backspace at the front are harmless and stay open.
        bot_key(&mut state, KeyCode::Home);
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL),
        );
        bot_key(&mut state, KeyCode::Backspace);
        assert_editing(&state);
        assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), 0);
        assert_eq!(state.active_bot().unwrap().memory_draft.text(), draft);
        render(&mut state);

        // Home moves to the start of line 2; one more Left lands before the
        // newline (end of line 1) where earlier/later line offsets diverge.
        let line2 = "第一行你好\n".len();
        if let Some(modal) = state.active_bot_mut() {
            modal.memory_draft.set_text_and_cursor(draft, line2 + 3);
        }
        render(&mut state);
        bot_key(&mut state, KeyCode::Home);
        assert_editing(&state);
        render(&mut state);
        assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), line2);
        bot_key(&mut state, KeyCode::Left);
        assert_editing(&state);
        render(&mut state);
        assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), line2 - 1);
        bot_key(&mut state, KeyCode::Home);
        assert_editing(&state);
        render(&mut state);
        assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), 0);

        // Ctrl+Home returns to the start of the CJK first line; editing there
        // keeps the rest of the memory intact and stays inside the editor.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Home, KeyModifiers::CONTROL),
        );
        assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), 0);
        render(&mut state);
        bot_key(&mut state, KeyCode::Char('新'));
        assert_eq!(
            state.active_bot().unwrap().memory_draft.text(),
            format!("新{draft}")
        );
        let cursor = state.active_bot().unwrap().memory_draft.cursor();
        assert_eq!(cursor, "新".len());
        assert!(
            state
                .active_bot()
                .unwrap()
                .memory_draft
                .text()
                .is_char_boundary(cursor)
        );
        assert_editing(&state);
        render(&mut state);

        // Saving after moving to the front keeps the edited memory content.
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == BOT_MEMORY_UPDATE_METHOD
                    && params["expected"] == "rev-1"
                    && params["text"] == format!("新{draft}")
        ));
        assert_editing(&state);
    }

    #[test]
    fn bot_memory_edit_renders_all_cursor_lines_and_widths() {
        let draft = "你好世界\nsecond line 😀 abcdefghijklmnopqrstuvwxyz\n\n第三行";
        let boundaries: Vec<usize> = draft
            .char_indices()
            .map(|(index, _)| index)
            .chain(std::iter::once(draft.len()))
            .collect();
        for width in [20, 21, 32, 80, 120] {
            let mut state = bot_input_state();
            if let Some(modal) = state.active_bot_mut() {
                modal.memory = Some(("old".to_owned(), "rev-1".to_owned()));
            }
            bot_key(&mut state, KeyCode::Char('s'));
            bot_key(&mut state, KeyCode::Char('m'));
            for &cursor in &boundaries {
                if let Some(modal) = state.active_bot_mut() {
                    modal.memory_draft.set_text_and_cursor(draft, cursor);
                }
                let backend = ratatui::backend::TestBackend::new(width, 24);
                let mut terminal = ratatui::Terminal::new(backend).unwrap();
                terminal
                    .draw(|frame| crate::ui::draw(frame, &mut state))
                    .unwrap();
                assert_eq!(state.active_bot().unwrap().view, BotPane::MemoryEdit);
                assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), cursor);
            }
        }
    }

    #[test]
    fn history_and_schedules_confirmations_take_over_global_keys() {
        use crate::state::{
            HistoryConfirmArchive, HistoryModal, ScheduleConfirmDelete, SchedulesModal,
        };
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.connection = crate::state::ConnectionStatus::Connected {
            version: "1".to_owned(),
        };
        state.server_capabilities = vec![crate::schedules::SCHEDULE_DELETE_METHOD.to_owned()];
        state.mode = InputMode::Insert;
        state.focus = Focus::Timeline;
        state.history_panel = Some(Box::new(HistoryModal {
            confirm_archive: Some(HistoryConfirmArchive {
                host_id: crate::client::LOCAL_HOST_ID.to_owned(),
                agent_id: "a1".to_owned(),
                title: "T".to_owned(),
                host_label: "Local".to_owned(),
            }),
            ..Default::default()
        }));
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == "agent.archive.request" && params["agentId"] == "a1"
        ));
        assert!(
            state
                .history_panel
                .as_ref()
                .is_some_and(|modal| modal.confirm_archive.is_none())
        );

        state.schedules_panel = Some(Box::new(SchedulesModal {
            view: SchedulesView::ConfirmDelete,
            confirm: Some(ScheduleConfirmDelete {
                host_id: crate::client::LOCAL_HOST_ID.to_owned(),
                schedule_id: "s1".to_owned(),
                title: "S".to_owned(),
                from_detail: false,
            }),
            ..Default::default()
        }));
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(
            state.schedules_panel.as_ref().unwrap().view,
            SchedulesView::List
        );
        state.schedules_panel.as_mut().unwrap().view = SchedulesView::ConfirmDelete;
        state.schedules_panel.as_mut().unwrap().confirm = Some(ScheduleConfirmDelete {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            schedule_id: "s1".to_owned(),
            title: "S".to_owned(),
            from_detail: false,
        });
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == crate::schedules::SCHEDULE_DELETE_METHOD
                    && params["scheduleId"] == "s1"
        ));
    }

    #[test]
    fn ctrl_w_in_bot_ticket_reply_keeps_draft_and_tab() {
        let mut state = bot_input_state();
        {
            let modal = state.active_bot_mut().unwrap();
            modal.view = BotPane::TicketDetail;
            modal.tickets.input_mode = Some(crate::state::BotTicketInputMode::Answer);
            modal.tickets.input.set_text("reply draft".to_owned());
        }
        state.focus = Focus::Timeline;
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL),
        );
        assert!(actions.is_empty());
        assert!(state.is_bot_tab_active());
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.view, BotPane::TicketDetail);
        assert_eq!(modal.tickets.input.text(), "reply draft");
    }

    #[test]
    fn hidden_composer_autocomplete_does_not_intercept_enter_tab_esc() {
        use crate::client::protocol::{AgentSnapshot, Workspace};
        let make_state = || {
            let mut state = AppState::new("ws://example.invalid".to_owned());
            state.server_capabilities = vec![crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned()];
            state.workspaces.push(Workspace {
                id: "w1".to_owned(),
                workspace_directory: "/repo".to_owned(),
                host_id: crate::client::LOCAL_HOST_ID.to_owned(),
                ..Default::default()
            });
            state.agents.push(AgentSnapshot {
                id: "a1".to_owned(),
                provider: "claude".to_owned(),
                cwd: "/repo".to_owned(),
                workspace_id: Some("w1".to_owned()),
                status: "idle".to_owned(),
                host_id: crate::client::LOCAL_HOST_ID.to_owned(),
                prompt_suggestion: Some("hint".to_owned()),
                ..Default::default()
            });
            state.selected_workspace = Some("w1".to_owned());
            state.selected_agent = Some("a1".to_owned());
            state.mode = InputMode::Insert;
            state.composer.set_text("/".to_owned());
            let _ = state.sync_composer_autocomplete();
            let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
                host_id: crate::client::LOCAL_HOST_ID.to_owned(),
                method: crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned(),
                request_id: "cmd-1".to_owned(),
                result: serde_json::json!({
                    "agentId": "a1",
                    "commands": [{"name": "clear", "description": "Clear", "argumentHint": ""}],
                    "error": null
                }),
            });
            state
        };

        // Hidden overlay: Esc exits Insert instead of only dismissing a hidden popup.
        let mut state = make_state();
        assert!(state.composer_autocomplete_visible());
        state.composer_autocomplete_overlay_visible = false;
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(state.mode, InputMode::Normal);

        // Hidden overlay: Tab does not apply the hidden selection.
        let mut state = make_state();
        state.composer_autocomplete_overlay_visible = false;
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(state.composer.text(), "/");

        // Hidden overlay: Enter sends the literal draft.
        let mut state = make_state();
        state.composer_autocomplete_overlay_visible = false;
        let actions = handle_key(&mut state, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(
            actions.as_slice(),
            [Action::SendMessage { text, .. }] if text == "/"
        ));
    }

    #[test]
    fn schedules_s_on_right_focus_closes_panel() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.sidebar_visible = true;
        state.focus = Focus::Timeline;
        state.mode = InputMode::Normal;
        state.schedules_panel = Some(Box::new(crate::state::SchedulesModal {
            view: SchedulesView::List,
            ..Default::default()
        }));
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('S'), KeyModifiers::NONE),
        );
        assert!(state.schedules_panel.is_none());
    }

}
