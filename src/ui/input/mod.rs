use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::client::protocol::TimelineEntry;
use crate::state::timeline::{Row, TimelineMode, collapsed_segment_key, project_rows};
use crate::state::{
    Action, AppState, BotAgentConfigField, BotEditorField, BotPane, ClickKind, Focus, HistoryFocus,
    InputMode, Modal, ModalFocus, PAGE_SCROLL_LINES, QuestionFocus, ScheduleField, SchedulesView,
    SidebarPanelKind, TaskBoardFocus, WorkspaceField, WorkspaceKind,
};
use crate::ui::composer::Composer;

/// PageUp/PageDown step for fixed-height / list views.
const PAGE_STEP: isize = PAGE_SCROLL_LINES as isize;

pub fn handle_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    state.user_input_rev = state.user_input_rev.wrapping_add(1);
    state.sync_quota_resume_ui();
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let quota_editing = state.modal.is_none()
        && state.mode == InputMode::Normal
        && state.quota_resume_custom_edit_active();

    if state.modal.is_none() {
        if state
            .history_panel()
            .is_some_and(|modal| modal.confirm_archive.is_some())
        {
            return handle_history_key(state, key);
        }
        if state
            .schedules_panel()
            .is_some_and(|modal| modal.view == SchedulesView::ConfirmDelete)
        {
            return handle_schedules_key(state, key, ctrl, alt);
        }
        if state
            .task_board_panel()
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
    if ctrl && key.code == KeyCode::Char('b') && !composer_editing && !quota_editing {
        state.sidebar_visible = !state.sidebar_visible;
        return Vec::new();
    }
    if ctrl
        && key.code == KeyCode::Char('k')
        && (state.modal.is_none() || matches!(state.modal, Some(Modal::CommandCenter(_))))
        && !composer_editing
        && !quota_editing
    {
        return state.toggle_command_center();
    }
    let bot_text_input = state.modal.is_none()
        && state.active_bot().is_some_and(|modal| {
            modal.view == BotPane::MemoryEdit
                || (modal.view == BotPane::TicketDetail && modal.tickets.is_text_input_active())
        });
    if ctrl
        && key.code == KeyCode::Char('w')
        && state.modal.is_none()
        && !bot_text_input
        && !quota_editing
    {
        return state.archive_current();
    }
    if ctrl && key.code == KeyCode::Char('c') {
        if state.current_agent_running() {
            return state.cancel_current();
        }
        state.should_quit = true;
        return vec![Action::Quit];
    }
    // Global Settings toggle (CSI-u terminals): only when not editing text
    // and either no modal is open or Settings itself is the active modal.
    if ctrl
        && key.code == KeyCode::Char(',')
        && !composer_editing
        && (state.modal.is_none() || matches!(state.modal, Some(Modal::Settings(_))))
    {
        return state.toggle_settings_modal();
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

    if ctrl && key.code == KeyCode::Char('h') && state.mode == InputMode::Normal && !quota_editing {
        return state.toggle_history_panel();
    }
    if quota_editing && let Some(actions) = state.handle_quota_custom_key(key) {
        return actions;
    }

    match state.mode {
        InputMode::Insert => handle_insert_key(state, key, ctrl, shift, alt),
        InputMode::Normal => {
            // Dedicated shortcut for the Workspace menu button: always return to
            // the default Workspace list from any left sidebar panel, regardless
            // of whether that panel currently owns Sidebar focus.
            if key.code == KeyCode::Char('W') && !ctrl && !alt {
                return state.open_workspaces_panel();
            }
            if key.code == KeyCode::Char('Q') && !ctrl && !alt {
                return state.open_queued_messages_modal();
            }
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
    state.user_input_rev = state.user_input_rev.wrapping_add(1);
    if state.modal.is_none() {
        if state.mode == InputMode::Normal && state.paste_quota_custom_time(text) {
            return Vec::new();
        }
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
    if matches!(state.modal, Some(Modal::Settings(_))) {
        return crate::ui::input::settings::handle_settings_paste(state, text);
    }
    let mut new_workspace_paste = false;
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
                new_workspace_paste = true;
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
        Some(Modal::QueuedMessages(modal)) => {
            if let Some(composer) = modal.editing.as_mut() {
                insert_paste_multiline(composer, text);
            }
        }
        Some(Modal::SideQuestions(modal)) => {
            if let Some(compose) = modal.compose.as_mut() {
                insert_paste_multiline(&mut compose.composer, text);
            }
        }
        // Help / Usage / ContextUsage / ArchiveWorkspace / ShareFile / PermissionDetail / Rewind / GitDiff have no text field.
        Some(
            Modal::Help
            | Modal::Settings(_)
            | Modal::Usage(_)
            | Modal::ContextUsage(_)
            | Modal::ArchiveWorkspace(_)
            | Modal::ShareFile(_)
            | Modal::PermissionDetail(_)
            | Modal::Rewind(_)
            | Modal::GitDiff(_),
        )
        | None => {}
    }
    if new_workspace_paste && matches!(state.modal, Some(Modal::NewWorkspace(_))) {
        let _ = state.sync_new_workspace_directory_suggestions();
    }
    Vec::new()
}


fn cycle_entry(state: &mut AppState, delta: isize) -> Vec<Action> {
    if state.is_bot_tab_active() {
        state.bot_cycle_entry(delta);
        return Vec::new();
    }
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
    if state.is_bot_tab_active() {
        state.bot_toggle_selected_collapsible();
        return Vec::new();
    }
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
    let is_quota_notice =
        |entry: &TimelineEntry| entry.item_type() == "error" && entry.quota_failure_id().is_some();
    let expandable_entry = |entry: &TimelineEntry| {
        matches!(entry.item_type(), "tool_call" | "reasoning") || is_quota_notice(entry)
    };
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
            if expandable_entry(&entries[selected]) {
                let entry_key = entries[selected].entry_key();
                if !view.expanded.remove(&entry_key) {
                    view.expanded.insert(entry_key);
                }
            }
            return Vec::new();
        }
        if expandable_entry(&entries[selected]) {
            let entry_key = entries[selected].entry_key();
            let view = state.view_mut(&agent_id);
            if !view.expanded.remove(&entry_key) {
                view.expanded.insert(entry_key);
            }
        }
        return Vec::new();
    }
    let view = state.view_mut(&agent_id);
    let start = view
        .selected_entry
        .unwrap_or(entries.len() - 1)
        .min(entries.len() - 1);
    let expandable = |index: usize| expandable_entry(&entries[index]);
    let target = expandable(start).then_some(start).or_else(|| {
        (0..=start)
            .rev()
            .find(|&index| expandable(index))
            .or_else(|| (start..entries.len()).find(|&index| expandable(index)))
    });
    let Some(index) = target else {
        state.status_message = "No expandable entry to toggle".to_owned();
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


mod modal;
mod mouse;
mod normal;
mod panels;
mod settings;
#[cfg(test)]
mod tests;

pub use mouse::{handle_mouse, mouse_event_needs_redraw};
use modal::handle_modal_key;
use normal::{handle_insert_key, handle_normal_key};
use panels::{
    handle_bot_pane_key, handle_file_goto_line_key, handle_file_search_key, handle_history_key,
    handle_schedules_key, handle_task_board_key,
};
