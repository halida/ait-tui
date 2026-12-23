use super::*;

pub(super) fn handle_history_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    let (focus, confirming) = match state.history_panel() {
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
                if let Some(modal) = state.history_panel_mut() {
                    modal.focus = HistoryFocus::List;
                    modal.error = None;
                }
                Vec::new()
            }
            KeyCode::Enter => state.submit_history_search(),
            _ => {
                if let Some(modal) = state.history_panel_mut() {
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

pub(super) fn handle_task_board_key(
    state: &mut AppState,
    key: KeyEvent,
    ctrl: bool,
    _alt: bool,
) -> Vec<Action> {
    let Some(panel) = state.task_board_panel() else {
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
                if let Some(panel) = state.task_board_panel_mut() {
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
                if let Some(panel) = state.task_board_panel_mut() {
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

pub(super) fn handle_bot_pane_key(state: &mut AppState, key: KeyEvent, ctrl: bool, alt: bool) -> Vec<Action> {
    if key.code == KeyCode::Char('Q') && !ctrl && !alt {
        return state.open_queued_messages_modal();
    }
    let view = match state.active_bot() {
        Some(modal) => modal.view,
        None => return Vec::new(),
    };
    match view {
        BotPane::Chat => Vec::new(),
        BotPane::Settings => {
            let (wake_scope_focused, can_edit_wake_scope, has_wake_scope) = state
                .active_bot()
                .map(|modal| {
                    let has_scope = modal
                        .bot
                        .as_ref()
                        .is_some_and(|bot| bot.wake_scope.is_some());
                    let can_edit = modal.bot.as_ref().is_some_and(|bot| {
                        !bot.state.is_retired()
                            && state.bot_can_edit_wake_scope(&modal.host_id, bot)
                    });
                    (modal.wake_scope_focused && can_edit, can_edit, has_scope)
                })
                .unwrap_or((false, false, false));
            if wake_scope_focused {
                match key.code {
                    KeyCode::Tab | KeyCode::BackTab | KeyCode::Esc => {
                        if let Some(modal) = state.active_bot_mut() {
                            modal.wake_scope_focused = false;
                        }
                        return Vec::new();
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        return state.set_bot_wake_scope(crate::bot::BotWakeScope::Own);
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        return state.set_bot_wake_scope(crate::bot::BotWakeScope::All);
                    }
                    KeyCode::Left
                    | KeyCode::Right
                    | KeyCode::Char(' ')
                    | KeyCode::Enter
                    | KeyCode::Char('w')
                    | KeyCode::Char('W') => return state.toggle_bot_wake_scope(),
                    _ => {}
                }
            }
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') => {
                    state.open_bot_chat();
                    Vec::new()
                }
                KeyCode::Tab | KeyCode::BackTab => {
                    if can_edit_wake_scope {
                        if let Some(modal) = state.active_bot_mut() {
                            modal.wake_scope_focused = true;
                            modal.scroll = 0;
                        }
                    } else if has_wake_scope {
                        state.status_message = "此主机不支持修改通知唤醒范围".to_owned();
                    }
                    Vec::new()
                }
                KeyCode::Char('w') | KeyCode::Char('W') => state.toggle_bot_wake_scope(),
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
            }
        }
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
            if editor.map(|(_, field)| field) == Some(BotEditorField::WakeScope) {
                return match key.code {
                    KeyCode::Tab => {
                        state.bot_editor_cycle_field(false);
                        Vec::new()
                    }
                    KeyCode::BackTab => {
                        state.bot_editor_cycle_field(true);
                        Vec::new()
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        state.bot_editor_set_wake_scope(crate::bot::BotWakeScope::Own);
                        Vec::new()
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        state.bot_editor_set_wake_scope(crate::bot::BotWakeScope::All);
                        Vec::new()
                    }
                    KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') => {
                        state.bot_editor_toggle_wake_scope();
                        Vec::new()
                    }
                    KeyCode::Enter => state.bot_editor_submit(),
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

pub(super) fn handle_schedules_key(state: &mut AppState, key: KeyEvent, ctrl: bool, alt: bool) -> Vec<Action> {
    let view = match state.schedules_panel() {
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

pub(super) fn handle_schedules_list_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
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

pub(super) fn handle_schedules_detail_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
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
            if let Some(modal) = state.schedules_panel_mut()
                && let Some(detail) = &mut modal.detail
            {
                detail.scroll = 0;
            }
            Vec::new()
        }
        KeyCode::Char('G') | KeyCode::End => {
            if let Some(modal) = state.schedules_panel_mut()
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

pub(super) fn handle_schedules_confirm_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    let pending = state.schedules_panel().is_some_and(|modal| {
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

pub(super) fn handle_schedules_form_key(
    state: &mut AppState,
    key: KeyEvent,
    ctrl: bool,
    alt: bool,
) -> Vec<Action> {
    let pending = state
        .schedules_panel()
        .is_some_and(|modal| modal.form.as_ref().is_some_and(|form| form.pending));
    if pending {
        return Vec::new();
    }
    match key.code {
        KeyCode::Esc => {
            if let Some(modal) = state.schedules_panel_mut() {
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
    let field = match state.schedules_panel() {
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
                if let Some(modal) = state.schedules_panel_mut()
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
            if let Some(modal) = state.schedules_panel_mut()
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

pub(super) fn handle_file_goto_line_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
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

pub(super) fn handle_file_search_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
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

