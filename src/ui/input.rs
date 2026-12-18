use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};

use crate::state::{Action, AppState, Focus, InputMode, Modal, ModalFocus};

pub fn handle_key(state: &mut AppState, key: KeyEvent) -> Vec<Action> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);

    if ctrl && key.code == KeyCode::Char('q') {
        state.should_quit = true;
        return vec![Action::Quit];
    }
    if ctrl && key.code == KeyCode::Char('b') {
        state.sidebar_visible = !state.sidebar_visible;
        return Vec::new();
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

    match state.mode {
        InputMode::Insert => handle_insert_key(state, key, shift, alt),
        InputMode::Normal => handle_normal_key(state, key, shift),
    }
}

fn handle_insert_key(state: &mut AppState, key: KeyEvent, shift: bool, alt: bool) -> Vec<Action> {
    match key.code {
        KeyCode::Esc => {
            state.mode = InputMode::Normal;
            Vec::new()
        }
        KeyCode::Enter if shift || alt => {
            state.composer.insert_char('\n');
            Vec::new()
        }
        KeyCode::Enter => state.send_current_composer(),
        _ => {
            state.composer.apply_edit_key(&key);
            Vec::new()
        }
    }
}

fn handle_modal_key(state: &mut AppState, key: KeyEvent, ctrl: bool, alt: bool) -> Vec<Action> {
    let is_help = matches!(state.modal, Some(Modal::Help));
    if is_help {
        if matches!(
            key.code,
            KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Enter
        ) {
            state.modal = None;
        }
        return Vec::new();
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
        ModalFocus::Provider => {
            let action = match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    let provider = match &mut state.modal {
                        Some(Modal::NewAgent(modal)) => modal.move_provider(-1),
                        _ => None,
                    };
                    provider.map(|provider| Action::FetchModels { provider })
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    let provider = match &mut state.modal {
                        Some(Modal::NewAgent(modal)) => modal.move_provider(1),
                        _ => None,
                    };
                    provider.map(|provider| Action::FetchModels { provider })
                }
                KeyCode::Enter => {
                    if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                        modal.focus = ModalFocus::Model;
                    }
                    None
                }
                _ => None,
            };
            action.into_iter().collect()
        }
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
                KeyCode::Enter => {
                    if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                        modal.focus = ModalFocus::Prompt;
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

fn handle_normal_key(state: &mut AppState, key: KeyEvent, _shift: bool) -> Vec<Action> {
    match key.code {
        KeyCode::Char('?') => {
            state.modal = Some(Modal::Help);
            Vec::new()
        }
        KeyCode::Char('q') => {
            state.should_quit = true;
            vec![Action::Quit]
        }
        KeyCode::Char('i') | KeyCode::Char('a') => {
            if state.selected_agent.is_some() {
                state.mode = InputMode::Insert;
            } else {
                state.status_message = "No agent selected".to_owned();
            }
            Vec::new()
        }
        KeyCode::Char('n') => state.open_new_agent_modal(),
        KeyCode::Char('x') => state.cancel_current(),
        KeyCode::Char('y') => state.resolve_current_permission(true),
        KeyCode::Char('d') => state.resolve_current_permission(false),
        KeyCode::Char('p') => state.select_next_pending(),
        KeyCode::Char('r') => state.refresh_actions(),
        KeyCode::Tab | KeyCode::BackTab => {
            state.focus = match state.focus {
                Focus::Sidebar => Focus::Timeline,
                Focus::Timeline => Focus::Sidebar,
            };
            Vec::new()
        }
        KeyCode::Char('[') => cycle_entry(state, -1),
        KeyCode::Char(']') => cycle_entry(state, 1),
        _ => match state.focus {
            Focus::Sidebar => match key.code {
                KeyCode::Char('j') | KeyCode::Down => state.move_selection(1),
                KeyCode::Char('k') | KeyCode::Up => state.move_selection(-1),
                KeyCode::Enter => {
                    state.focus = Focus::Timeline;
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Focus::Timeline => match key.code {
                KeyCode::Char('j') | KeyCode::Down => {
                    if let Some(view) = state.current_view_mut() {
                        view.scroll_down(1);
                    }
                    Vec::new()
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    if let Some(view) = state.current_view_mut() {
                        view.scroll_up(1);
                    }
                    Vec::new()
                }
                KeyCode::PageDown => {
                    if let Some(view) = state.current_view_mut() {
                        view.page_down();
                    }
                    Vec::new()
                }
                KeyCode::PageUp => {
                    if let Some(view) = state.current_view_mut() {
                        view.page_up();
                    }
                    Vec::new()
                }
                KeyCode::Char('g') | KeyCode::Home => {
                    if let Some(view) = state.current_view_mut() {
                        view.home();
                    }
                    Vec::new()
                }
                KeyCode::Char('G') | KeyCode::End => {
                    if let Some(view) = state.current_view_mut() {
                        view.end();
                    }
                    Vec::new()
                }
                KeyCode::Enter | KeyCode::Char(' ') => toggle_selected_tool(state),
                _ => Vec::new(),
            },
        },
    }
}

fn cycle_entry(state: &mut AppState, delta: isize) -> Vec<Action> {
    let Some(agent_id) = state.selected_agent.clone() else {
        return Vec::new();
    };
    let len = state
        .timelines
        .get(&agent_id)
        .map(|timeline| timeline.entries.len())
        .unwrap_or(0);
    if len == 0 {
        return Vec::new();
    }
    let view = state.view_mut(&agent_id);
    let current = view.selected_entry.unwrap_or(len - 1).min(len - 1) as isize;
    let next = (current + delta).clamp(0, len as isize - 1) as usize;
    view.selected_entry = Some(next);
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
    let key = entries[index].entry_key();
    if !view.expanded.remove(&key) {
        view.expanded.insert(key);
    }
    Vec::new()
}

pub fn handle_mouse(state: &mut AppState, mouse: MouseEvent) -> Vec<Action> {
    match mouse.kind {
        MouseEventKind::ScrollUp => {
            if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                match modal.focus {
                    ModalFocus::Provider => {
                        let provider = modal.move_provider(-1);
                        return provider
                            .map(|provider| vec![Action::FetchModels { provider }])
                            .unwrap_or_default();
                    }
                    ModalFocus::Model => modal.move_model(-1),
                    ModalFocus::Prompt => {}
                }
            } else if let Some(view) = state.current_view_mut() {
                view.scroll_up(3);
            }
            Vec::new()
        }
        MouseEventKind::ScrollDown => {
            if let Some(Modal::NewAgent(modal)) = &mut state.modal {
                match modal.focus {
                    ModalFocus::Provider => {
                        let provider = modal.move_provider(1);
                        return provider
                            .map(|provider| vec![Action::FetchModels { provider }])
                            .unwrap_or_default();
                    }
                    ModalFocus::Model => modal.move_model(1),
                    ModalFocus::Prompt => {}
                }
            } else if let Some(view) = state.current_view_mut() {
                view.scroll_down(3);
            }
            Vec::new()
        }
        MouseEventKind::Down(_) if state.modal.is_none() => {
            state.focus = Focus::Timeline;
            Vec::new()
        }
        _ => Vec::new(),
    }
}
