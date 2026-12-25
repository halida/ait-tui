use super::*;

pub(super) fn handle_insert_key(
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

pub(super) fn handle_normal_key(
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
    if !ctrl && !alt && state.current_quota_resume_view().is_some() {
        match key.code {
            KeyCode::Char('e') => return state.submit_quota_resume(),
            KeyCode::Char('E') => return state.toggle_quota_custom_edit(),
            KeyCode::Char('x') if state.quota_resume_has_reservation() => {
                return state.cancel_quota_resume();
            }
            KeyCode::Char('r')
                if state
                    .current_quota_resume_view()
                    .is_some_and(|view| view.list_error.is_some()) =>
            {
                return state.retry_quota_list();
            }
            _ => {}
        }
    }
    if ctrl && key.code == KeyCode::Char('y') {
        if state.is_file_tab_active() {
            return state.copy_active_file_content();
        }
        return state.copy_current_agent_id();
    }
    if !ctrl && !alt && key.code == KeyCode::Char('Y') {
        if state.is_file_tab_active() {
            return state.copy_active_file_content();
        }
        return state.copy_selected_reply();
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
        KeyCode::Char(',') => state.open_settings_modal(),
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
                .history_panel()
                .is_some_and(|modal| modal.confirm_archive.is_none()) =>
        {
            state.close_history_panel();
            Vec::new()
        }
        KeyCode::Esc
            if state
                .schedules_panel()
                .is_some_and(|modal| modal.view == SchedulesView::List) =>
        {
            state.close_schedules_panel();
            Vec::new()
        }
        KeyCode::Esc
            if state.task_board_panel().is_some_and(|panel| {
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
        KeyCode::Char(' ') if state.is_bot_tab_active() => {
            if state.bot_selected_collapsible() {
                state.bot_toggle_selected_collapsible();
                Vec::new()
            } else {
                state.toggle_bot_pause()
            }
        }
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
                    let has_explicit_selection = if state.is_bot_tab_active() {
                        state
                            .active_bot()
                            .is_some_and(|modal| modal.selected_entry.is_some())
                    } else {
                        state
                            .selected_agent
                            .as_deref()
                            .and_then(|id| state.timeline_views.get(id))
                            .is_some_and(|view| {
                                view.selected_entry.is_some() || view.selected_collapsed.is_some()
                            })
                    };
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

