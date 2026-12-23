//! Settings modal input skeleton. Worker A replaces these bodies with the
//! complete keyboard / paste / mouse-wheel / click engine while preserving
//! the delegation signatures used by the shared input router.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Position;

use crate::state::{Action, AppState, ClickKind, Modal};

/// Minimal W0 key handling: Esc or `,` closes Settings. Worker A owns the
/// full focus/nav/detail/search/subview key map.
pub(crate) fn handle_settings_key(
    state: &mut AppState,
    key: KeyEvent,
    _ctrl: bool,
    _alt: bool,
) -> Vec<Action> {
    if matches!(state.modal, Some(Modal::Settings(_)))
        && matches!(key.code, KeyCode::Esc | KeyCode::Char(','))
    {
        state.close_settings_modal();
    }
    Vec::new()
}

pub(crate) fn handle_settings_paste(_state: &mut AppState, _text: &str) -> Vec<Action> {
    // Worker A: route paste to the active search/inline/multiline editor.
    Vec::new()
}

pub(crate) fn handle_settings_mouse_wheel(
    _state: &mut AppState,
    _delta: isize,
    _pos: Position,
) -> Vec<Action> {
    // Worker A: scroll search results / nav / detail panes under the pointer.
    Vec::new()
}

/// Handle a left click while the Settings modal is open. Wave 0 only closes
/// the placeholder when clicking outside the popup; Worker A replaces the
/// target dispatch for `ClickKind::Settings*` and the remaining controls.
pub(crate) fn handle_settings_click(state: &mut AppState, pos: Position) -> Vec<Action> {
    if !matches!(state.modal, Some(Modal::Settings(_))) {
        return Vec::new();
    }
    let target = state
        .layout
        .hit_map
        .hit_test(pos, true)
        .map(|target| target.kind.clone());
    if let Some(kind) = target {
        return dispatch_settings_click(state, kind);
    }
    let inside = state
        .layout
        .modal
        .as_ref()
        .is_some_and(|layout| layout.rect.contains(pos));
    if !inside {
        state.close_settings_modal();
    }
    Vec::new()
}

fn dispatch_settings_click(_state: &mut AppState, kind: ClickKind) -> Vec<Action> {
    match kind {
        ClickKind::SettingsSearch
        | ClickKind::SettingsNavSection(_)
        | ClickKind::SettingsHostPicker
        | ClickKind::SettingsItem(_)
        | ClickKind::SettingsSubOption(_)
        | ClickKind::SettingsConfirmAccept
        | ClickKind::SettingsConfirmCancel
        | ClickKind::SettingsRetry => Vec::new(),
        _ => Vec::new(),
    }
}
