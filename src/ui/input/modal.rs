use super::*;
use crate::state::CommandCenterScope;
use crate::usage::UsageRange;

pub(super) fn handle_modal_key(state: &mut AppState, key: KeyEvent, ctrl: bool, alt: bool) -> Vec<Action> {
    if matches!(state.modal, Some(Modal::Settings(_))) {
        return super::settings::handle_settings_key(state, key, ctrl, alt);
    }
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

    if matches!(state.modal, Some(Modal::ContextUsage(_))) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('C' | 'q') | KeyCode::Enter => {
                state.modal = None;
                return Vec::new();
            }
            KeyCode::Char('u') => {
                state.modal = None;
                return state.open_usage_modal();
            }
            KeyCode::Char('r') => {
                return state.refresh_context_usage_modal();
            }
            KeyCode::Up | KeyCode::Char('k') => state.scroll_context_usage(-1),
            KeyCode::Down | KeyCode::Char('j') => state.scroll_context_usage(1),
            KeyCode::PageUp => state.scroll_context_usage(-(PAGE_STEP)),
            KeyCode::PageDown => state.scroll_context_usage(PAGE_STEP),
            KeyCode::Home | KeyCode::Char('g') => state.context_usage_scroll_home(),
            KeyCode::End | KeyCode::Char('G') => state.context_usage_scroll_end(),
            _ => {}
        }
        return Vec::new();
    }

    if matches!(state.modal, Some(Modal::QueuedMessages(_))) {
        let is_editing = matches!(
            &state.modal,
            Some(Modal::QueuedMessages(modal)) if modal.editing.is_some()
        );
        if is_editing {
            match key.code {
                KeyCode::Esc => {
                    state.cancel_edit_queued_message();
                    return Vec::new();
                }
                KeyCode::Enter if alt => {
                    if let Some(Modal::QueuedMessages(modal)) = &mut state.modal
                        && let Some(composer) = modal.editing.as_mut()
                    {
                        composer.insert_char('\n');
                    }
                    return Vec::new();
                }
                KeyCode::Enter => {
                    return state.submit_edit_queued_message();
                }
                KeyCode::Char('s') if ctrl => {
                    return state.submit_edit_queued_message();
                }
                _ => {
                    if let Some(Modal::QueuedMessages(modal)) = &mut state.modal
                        && let Some(composer) = modal.editing.as_mut()
                    {
                        composer.apply_edit_key(&key);
                    }
                    return Vec::new();
                }
            }
        }
        match key.code {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q' | 'Q') => {
                state.modal = None;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if state.queued_messages_is_selectable() {
                    state.select_queued_message_delta(-1);
                } else {
                    state.scroll_queued_messages(-1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if state.queued_messages_is_selectable() {
                    state.select_queued_message_delta(1);
                } else {
                    state.scroll_queued_messages(1);
                }
            }
            KeyCode::PageUp => {
                let page = state.queued_messages_page();
                state.scroll_queued_messages(-page);
            }
            KeyCode::PageDown => {
                let page = state.queued_messages_page();
                state.scroll_queued_messages(page);
            }
            KeyCode::Home | KeyCode::Char('g') => state.queued_messages_scroll_home(),
            KeyCode::End | KeyCode::Char('G') => state.queued_messages_scroll_end(),
            KeyCode::Char('[') | KeyCode::BackTab => state.select_queued_message_delta(-1),
            KeyCode::Char(']') | KeyCode::Tab => state.select_queued_message_delta(1),
            KeyCode::Char(ch @ '1'..='9') if !ctrl && !alt => {
                state.select_queued_message_index((ch as u8 - b'1') as usize);
            }
            KeyCode::Char('e') if !ctrl && !alt => state.start_edit_queued_message(),
            KeyCode::Char('s') if !ctrl && !alt => return state.steer_selected_queued_message(),
            KeyCode::Char('d' | 'x') if !ctrl && !alt => {
                return state.remove_selected_queued_message();
            }
            KeyCode::Delete => return state.remove_selected_queued_message(),
            _ => {}
        }
        return Vec::new();
    }

    if matches!(state.modal, Some(Modal::SideQuestions(_))) {
        let is_composing = matches!(
            &state.modal,
            Some(Modal::SideQuestions(modal)) if modal.compose.is_some()
        );
        if is_composing {
            match key.code {
                KeyCode::Esc => {
                    state.cancel_side_question_compose();
                    return Vec::new();
                }
                KeyCode::Enter if alt => {
                    if let Some(Modal::SideQuestions(modal)) = &mut state.modal
                        && let Some(compose) = modal.compose.as_mut()
                    {
                        compose.composer.insert_char('\n');
                    }
                    return Vec::new();
                }
                KeyCode::Enter => {
                    return state.submit_side_question_compose();
                }
                KeyCode::Char('s') if ctrl => {
                    return state.submit_side_question_compose();
                }
                _ => {
                    if let Some(Modal::SideQuestions(modal)) = &mut state.modal
                        && let Some(compose) = modal.compose.as_mut()
                    {
                        compose.composer.apply_edit_key(&key);
                    }
                    return Vec::new();
                }
            }
        }
        let focus_detail = matches!(
            &state.modal,
            Some(Modal::SideQuestions(modal)) if modal.focus_detail
        );
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                state.modal = None;
            }
            KeyCode::Tab | KeyCode::BackTab => state.toggle_side_questions_focus(),
            KeyCode::Up | KeyCode::Char('k') => {
                if focus_detail {
                    state.scroll_side_questions_detail(-1);
                } else {
                    state.select_side_topic_delta(-1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if focus_detail {
                    state.scroll_side_questions_detail(1);
                } else {
                    state.select_side_topic_delta(1);
                }
            }
            KeyCode::PageUp => {
                let page = state.side_questions_detail_page();
                state.scroll_side_questions_detail(-page);
            }
            KeyCode::PageDown => {
                let page = state.side_questions_detail_page();
                state.scroll_side_questions_detail(page);
            }
            KeyCode::Home | KeyCode::Char('g') => state.side_questions_scroll_home(),
            KeyCode::End | KeyCode::Char('G') => state.side_questions_scroll_end(),
            KeyCode::Char('n' | 'i') if !ctrl && !alt => state.start_new_side_question(),
            KeyCode::Char('f') if !ctrl && !alt => state.start_followup_side_question(),
            KeyCode::Enter if !focus_detail => state.start_followup_side_question(),
            KeyCode::Char('x') if !ctrl && !alt => return state.cancel_running_side_question(),
            KeyCode::Char('Y') if !ctrl && !alt => return state.copy_selected_side_question(),
            KeyCode::Char('r') if !ctrl && !alt => return state.refresh_side_questions(),
            _ => {}
        }
        return Vec::new();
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
        let is_subagent = matches!(
            &state.modal,
            Some(Modal::Picker(picker))
                if matches!(picker.kind, crate::state::PickerKind::Subagent { .. })
        );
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
            KeyCode::Char('j') if is_subagent && !ctrl && !alt => {
                if let Some(Modal::Picker(picker)) = &mut state.modal {
                    picker.move_selection(1);
                }
                return Vec::new();
            }
            KeyCode::Char('k') if is_subagent && !ctrl && !alt => {
                if let Some(Modal::Picker(picker)) = &mut state.modal {
                    picker.move_selection(-1);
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
                        modal.focus = if modal.fork.is_some() {
                            ModalFocus::Search
                        } else {
                            ModalFocus::Prompt
                        };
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
                        modal.backspace_search();
                    }
                }
                KeyCode::Char(ch) if !ctrl && !alt => {
                    if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                        modal.push_search_char(ch);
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

pub(super) fn handle_git_diff_key(state: &mut AppState, key: KeyEvent, ctrl: bool) -> Vec<Action> {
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

pub(super) fn handle_usage_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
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

pub(super) fn handle_command_center_key(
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

pub(super) fn handle_rename_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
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

pub(super) fn handle_new_workspace_key(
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
        let actions = state.submit_new_workspace_modal();
        let _ = state.sync_new_workspace_directory_suggestions();
        return actions;
    }
    let dir_suggestions_active = matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.kind == WorkspaceKind::Directory
                && modal.field == WorkspaceField::Path
                && !modal.pending
                && !modal.dir_entries.is_empty()
    );
    let dir_suggestions_area = matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.kind == WorkspaceKind::Directory
                && modal.field == WorkspaceField::Path
                && !modal.pending
    );
    if dir_suggestions_area && ctrl && !alt && key.code == KeyCode::Char('n') {
        state.move_new_workspace_directory_selection(1);
        return Vec::new();
    }
    if dir_suggestions_area && ctrl && !alt && key.code == KeyCode::Char('p') {
        state.move_new_workspace_directory_selection(-1);
        return Vec::new();
    }
    if dir_suggestions_area && !ctrl && !alt && key.code == KeyCode::PageDown {
        state.move_new_workspace_directory_page(true);
        return Vec::new();
    }
    if dir_suggestions_area && !ctrl && !alt && key.code == KeyCode::PageUp {
        state.move_new_workspace_directory_page(false);
        return Vec::new();
    }
    match key.code {
        KeyCode::Tab => {
            if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                modal.cycle_field(false);
            }
            let _ = state.sync_new_workspace_directory_suggestions();
            return Vec::new();
        }
        KeyCode::BackTab => {
            if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                modal.cycle_field(true);
            }
            let _ = state.sync_new_workspace_directory_suggestions();
            return Vec::new();
        }
        KeyCode::Up => {
            if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                modal.cycle_field(true);
            }
            let _ = state.sync_new_workspace_directory_suggestions();
            return Vec::new();
        }
        KeyCode::Down => {
            if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
                modal.cycle_field(false);
            }
            let _ = state.sync_new_workspace_directory_suggestions();
            return Vec::new();
        }
        _ => {}
    }
    let field = match &state.modal {
        Some(Modal::NewWorkspace(modal)) => modal.field,
        _ => return Vec::new(),
    };
    let actions = match field {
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
            KeyCode::Enter
                if dir_suggestions_active
                    && matches!(
                        &state.modal,
                        Some(Modal::NewWorkspace(modal))
                            if modal.kind == WorkspaceKind::Directory
                                && modal.field == WorkspaceField::Path
                    ) =>
            {
                let index = match &state.modal {
                    Some(Modal::NewWorkspace(modal)) => modal.dir_selected,
                    _ => 0,
                };
                return state.apply_new_workspace_directory_suggestion(index);
            }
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
    };
    if matches!(state.modal, Some(Modal::NewWorkspace(_))) {
        let _ = state.sync_new_workspace_directory_suggestions();
    }
    actions
}
pub(super) fn handle_archive_workspace_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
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

pub(super) fn handle_rewind_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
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

pub(super) fn handle_share_file_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    match key.code {
        KeyCode::Esc => state.close_share_file_modal(),
        KeyCode::Enter => state.confirm_share_file_modal(),
        _ => Vec::new(),
    }
}

pub(super) fn handle_permission_detail_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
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

pub(super) fn handle_question_key(state: &mut AppState, key: KeyEvent, ctrl: bool, alt: bool) -> Vec<Action> {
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

pub(super) fn handle_online_key(state: &mut AppState, key: KeyEvent, ctrl: bool, alt: bool) -> Vec<Action> {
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

