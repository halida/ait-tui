//! Settings modal keyboard / paste / mouse-wheel / click engine.
//!
//! Production entry points build a declarative `SettingsCatalog` snapshot from
//! `AppState` and route changes through `AppState::apply_setting_change`. The
//! `*_inner` functions accept the catalog and an apply callback so the full
//! interaction matrix can be unit-tested with mock `SettingRowSpec` rows.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Position;

use crate::settings::{
    SelectOption, SettingChange, SettingControl, SettingItemId, SettingRowSpec, SettingValue,
};
use crate::state::{
    SettingsConfirmAction, SettingsModal, SettingsNarrowView, SettingsPaneFocus, SettingsSubView,
};
use crate::state::{Action, AppState, ClickKind, Modal, PAGE_SCROLL_LINES};
use crate::ui::composer::Composer;
use crate::ui::settings::{SettingsCatalog, filtered_option_indices, selectable_indices};

type Apply<'a> = dyn FnMut(&mut AppState, SettingChange) -> Vec<Action> + 'a;

fn composer_with_text(text: &str) -> Composer {
    let mut composer = Composer::default();
    composer.set_text(text);
    composer
}

fn apply_change(
    state: &mut AppState,
    apply: &mut Apply<'_>,
    change: SettingChange,
) -> Vec<Action> {
    let before = state.status_message.clone();
    let actions = apply(state, change);
    if actions.is_empty()
        && state.status_message == before
        && state.settings_save_error.is_none()
    {
        state.status_message = "设置已保存".to_owned();
    }
    actions
}

fn write_back_if_settings(state: &mut AppState, modal: SettingsModal) {
    if let Some(Modal::Settings(destination)) = &mut state.modal {
        **destination = modal;
    }
}

fn signum_delta(delta: isize) -> isize {
    if delta == 0 {
        0
    } else if delta > 0 {
        1
    } else {
        -1
    }
}

fn adjust_scroll(scroll: u16, delta: isize) -> u16 {
    if delta >= 0 {
        scroll.saturating_add(delta as u16)
    } else {
        scroll.saturating_sub(delta.unsigned_abs().min(u16::MAX as usize) as u16)
    }
}

pub(crate) fn handle_settings_key(
    state: &mut AppState,
    key: KeyEvent,
    ctrl: bool,
    alt: bool,
) -> Vec<Action> {
    if !matches!(state.modal, Some(Modal::Settings(_))) {
        return Vec::new();
    }
    let catalog = SettingsCatalog::from_state(state);
    let mut apply = |state: &mut AppState, change: SettingChange| state.apply_setting_change(change);
    let mut actions = handle_settings_key_inner(state, key, ctrl, alt, &catalog, &mut apply);
    if matches!(state.modal, Some(Modal::Settings(_))) {
        crate::state::host::sync_modal_state(state);
        actions.extend(crate::state::host::ensure_section_loaded(state));
    }
    actions
}

pub(crate) fn handle_settings_key_inner(
    state: &mut AppState,
    key: KeyEvent,
    ctrl: bool,
    alt: bool,
    catalog: &SettingsCatalog,
    apply: &mut Apply<'_>,
) -> Vec<Action> {
    let Some(mut modal) = (match &state.modal {
        Some(Modal::Settings(modal)) => Some((**modal).clone()),
        _ => None,
    }) else {
        return Vec::new();
    };
    let ctrl = ctrl || key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = alt || key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let mut actions = Vec::new();
    let mut closed = false;

    if !matches!(modal.subview, SettingsSubView::None) {
        actions.extend(handle_subview_key(
            state, &mut modal, key, ctrl, alt, apply,
        ));
    } else if modal.search_active {
        actions.extend(handle_search_key(state, &mut modal, key, catalog));
    } else if matches!(key.code, KeyCode::Char(',')) && !ctrl && !alt {
        closed = true;
    } else if matches!(key.code, KeyCode::Char('/')) && !ctrl && !alt {
        modal.enter_search();
    } else if matches!(key.code, KeyCode::Char('r')) && !ctrl && !alt {
        actions.extend(retry_or_refresh(state, &mut modal, catalog, apply));
    } else if matches!(key.code, KeyCode::Char('H')) && !ctrl && !alt {
        actions.extend(crate::state::host::cycle_selected_host(
            state, &mut modal,
        ));
    } else {
        match key.code {
            KeyCode::Esc => {
                if modal.narrow && modal.narrow_view == SettingsNarrowView::Detail {
                    modal.narrow_view = SettingsNarrowView::Nav;
                    modal.focus = SettingsPaneFocus::Nav;
                } else {
                    closed = true;
                }
            }
            KeyCode::Backspace if modal.narrow && modal.narrow_view == SettingsNarrowView::Detail => {
                modal.narrow_view = SettingsNarrowView::Nav;
                modal.focus = SettingsPaneFocus::Nav;
            }
            KeyCode::Tab | KeyCode::BackTab if !modal.narrow => {
                modal.focus = match modal.focus {
                    SettingsPaneFocus::Nav => SettingsPaneFocus::Detail,
                    SettingsPaneFocus::Detail | SettingsPaneFocus::Search => {
                        SettingsPaneFocus::Nav
                    }
                };
            }
            _ => match modal.focus {
                SettingsPaneFocus::Nav => {
                    actions.extend(handle_nav_key(state, &mut modal, key, catalog));
                }
                SettingsPaneFocus::Detail => {
                    actions.extend(handle_detail_key(
                        state, &mut modal, key, ctrl, shift, catalog, apply,
                    ));
                }
                SettingsPaneFocus::Search => {
                    actions.extend(handle_search_key(state, &mut modal, key, catalog));
                }
            },
        }
    }

    if closed {
        state.modal = None;
    } else {
        write_back_if_settings(state, modal);
    }
    actions
}

fn handle_search_key(
    state: &mut AppState,
    modal: &mut SettingsModal,
    key: KeyEvent,
    catalog: &SettingsCatalog,
) -> Vec<Action> {
    match key.code {
        KeyCode::Esc => modal.clear_search(),
        KeyCode::Up => move_search_selection(modal, catalog, -1),
        KeyCode::Down => move_search_selection(modal, catalog, 1),
        KeyCode::PageUp => move_search_selection(modal, catalog, -(PAGE_SCROLL_LINES as isize)),
        KeyCode::PageDown => move_search_selection(modal, catalog, PAGE_SCROLL_LINES as isize),
        KeyCode::Enter => jump_to_search_result(modal, catalog),
        _ => {
            let before = modal.search.text().to_owned();
            modal.search.apply_edit_key(&key);
            if modal.search.text() != before {
                modal.detail_selected = 0;
                modal.detail_scroll = 0;
            }
        }
    }
    let _ = state;
    Vec::new()
}

fn move_search_selection(modal: &mut SettingsModal, catalog: &SettingsCatalog, delta: isize) {
    let results = catalog.search_rows(modal.search.text());
    if results.is_empty() {
        modal.detail_selected = 0;
        return;
    }
    let current = modal.detail_selected.min(results.len() - 1) as isize;
    let next = (current + delta).clamp(0, results.len() as isize - 1) as usize;
    modal.detail_selected = next;
}

fn jump_to_search_result(modal: &mut SettingsModal, catalog: &SettingsCatalog) {
    let results = catalog.search_rows(modal.search.text());
    if results.is_empty() {
        return;
    }
    let selected = results[modal.detail_selected.min(results.len() - 1)].clone();
    let section = selected.section;
    if let Some(index) = catalog.sections.iter().position(|item| *item == section) {
        modal.section = section;
        modal.nav_selected = index;
    }
    let row_index = catalog
        .rows_for(section)
        .iter()
        .position(|row| row.id == selected.id)
        .unwrap_or(0);
    modal.detail_selected = row_index;
    modal.detail_scroll = 0;
    modal.search = Composer::default();
    modal.search_active = false;
    modal.focus = SettingsPaneFocus::Detail;
    modal.search_prev_focus = SettingsPaneFocus::Detail;
    if modal.narrow {
        modal.narrow_view = SettingsNarrowView::Detail;
    }
    modal.close_subview();
}

fn handle_nav_key(
    _state: &mut AppState,
    modal: &mut SettingsModal,
    key: KeyEvent,
    catalog: &SettingsCatalog,
) -> Vec<Action> {
    let sections = &catalog.sections;
    match key.code {
        KeyCode::Down | KeyCode::Char('j') => {
            modal.move_nav(1, sections);
        }
        KeyCode::Up | KeyCode::Char('k') => {
            modal.move_nav(-1, sections);
        }
        KeyCode::PageDown => {
            let page = modal.nav_page_rows.max(1);
            modal.move_nav_page(1, sections, page);
        }
        KeyCode::PageUp => {
            let page = modal.nav_page_rows.max(1);
            modal.move_nav_page(-1, sections, page);
        }
        KeyCode::Home | KeyCode::Char('g') => {
            modal.nav_home(sections);
        }
        KeyCode::End | KeyCode::Char('G') => {
            modal.nav_end(sections);
        }
        KeyCode::Enter | KeyCode::Char('l') | KeyCode::Right => {
            if modal.narrow {
                modal.narrow_view = SettingsNarrowView::Detail;
            }
            modal.focus = SettingsPaneFocus::Detail;
            let rows = catalog.rows_for(modal.section);
            let selectable = selectable_indices(rows);
            modal.normalize_detail_selection(&selectable);
            modal.detail_scroll = 0;
        }
        _ => {}
    }
    Vec::new()
}

fn handle_detail_key(
    state: &mut AppState,
    modal: &mut SettingsModal,
    key: KeyEvent,
    ctrl: bool,
    _shift: bool,
    catalog: &SettingsCatalog,
    apply: &mut Apply<'_>,
) -> Vec<Action> {
    let rows = catalog.rows_for(modal.section);
    let selectable = selectable_indices(rows);
    match key.code {
        KeyCode::Down | KeyCode::Char('j') => {
            if selectable.is_empty() {
                modal.detail_scroll = adjust_scroll(modal.detail_scroll, 1);
            } else {
                modal.move_detail(1, &selectable);
            }
        }
        KeyCode::Up | KeyCode::Char('k') => {
            if selectable.is_empty() {
                modal.detail_scroll = adjust_scroll(modal.detail_scroll, -1);
            } else {
                modal.move_detail(-1, &selectable);
            }
        }
        KeyCode::PageDown => {
            let page = modal.detail_page_rows.max(1);
            if selectable.is_empty() {
                modal.detail_scroll = adjust_scroll(modal.detail_scroll, page as isize);
            } else {
                modal.move_detail_page(1, &selectable, page);
            }
        }
        KeyCode::PageUp => {
            let page = modal.detail_page_rows.max(1);
            if selectable.is_empty() {
                modal.detail_scroll = adjust_scroll(modal.detail_scroll, -(page as isize));
            } else {
                modal.move_detail_page(-1, &selectable, page);
            }
        }
        KeyCode::Home | KeyCode::Char('g') => {
            if selectable.is_empty() {
                modal.detail_scroll = 0;
            } else {
                modal.detail_home(&selectable);
            }
        }
        KeyCode::End | KeyCode::Char('G') => {
            if selectable.is_empty() {
                modal.detail_scroll = u16::MAX;
            } else {
                modal.detail_end(&selectable);
            }
        }
        KeyCode::Char('h') if !ctrl => {
            if !modal.narrow {
                modal.focus = SettingsPaneFocus::Nav;
            }
        }
        KeyCode::Left | KeyCode::Right => {
            let delta = if key.code == KeyCode::Left { -1 } else { 1 };
            let Some(row) = rows.get(modal.detail_selected).cloned() else {
                return Vec::new();
            };
            if row.saving || !row.enabled {
                return Vec::new();
            }
            if let SettingControl::Select {
                value_id, options, ..
            } = &row.control
            {
                return apply_cycle_select(
                    state,
                    modal,
                    &row.id,
                    &options.clone(),
                    value_id.as_str(),
                    delta,
                    apply,
                );
            }
        }
        KeyCode::Enter => {
            return activate_current_row(state, modal, catalog, apply, false);
        }
        KeyCode::Char(' ') => {
            return activate_current_row(state, modal, catalog, apply, true);
        }
        _ => {}
    }
    Vec::new()
}

fn activate_current_row(
    state: &mut AppState,
    modal: &mut SettingsModal,
    catalog: &SettingsCatalog,
    apply: &mut Apply<'_>,
    is_space: bool,
) -> Vec<Action> {
    let rows = catalog.rows_for(modal.section);
    let Some(row) = rows.get(modal.detail_selected).cloned() else {
        return Vec::new();
    };
    if !is_space
        && row
            .id
            .as_str()
            .starts_with(crate::state::providers::ID_PROVIDER_PREFIX)
    {
        return crate::state::providers::open_provider_diagnostic(
            state, modal, row.id.as_str(),
        );
    }
    if row.saving || !row.enabled {
        return Vec::new();
    }
    if row.id.as_str() == crate::state::host::ID_DIAGNOSTICS_RUN {
        return crate::state::host::start_diagnostics(state, modal);
    }
    match row.control.clone() {
        SettingControl::Switch { value } => apply_change(
            state,
            apply,
            SettingChange {
                item_id: row.id,
                section: modal.section,
                value: SettingValue::Bool(!value),
            },
        ),
        SettingControl::Select {
            value_id, options, ..
        } => {
            if options.is_empty() {
                return Vec::new();
            }
            if options.len() <= 3 {
                apply_cycle_select(
                    state,
                    modal,
                    &row.id,
                    &options,
                    value_id.as_str(),
                    1,
                    apply,
                )
            } else {
                let selected = options
                    .iter()
                    .position(|option| option.id == value_id)
                    .unwrap_or(0);
                modal.select_original = Some(value_id);
                modal.select_previewed = false;
                modal.detail_scroll = 0;
                modal.subview = SettingsSubView::SelectOverlay {
                    item_id: row.id,
                    options,
                    selected,
                    filter: String::new(),
                };
                Vec::new()
            }
        }
        SettingControl::Text { value, .. } => {
            if is_space {
                return Vec::new();
            }
            modal.subview = SettingsSubView::InlineTextEdit {
                item_id: row.id,
                input: composer_with_text(&value),
                original: value,
            };
            Vec::new()
        }
        SettingControl::MultilineText { value, .. } => {
            if is_space {
                return Vec::new();
            }
            modal.multiline_follow_cursor = true;
            modal.subview = SettingsSubView::MultilineEdit {
                item_id: row.id,
                title: row.title.clone(),
                input: composer_with_text(&value),
                original: value,
                scroll: 0,
            };
            Vec::new()
        }
        SettingControl::Action {
            button_label: _,
            destructive,
        } => {
            if is_space {
                return Vec::new();
            }
            if destructive {
                let action = confirm_action_for_row(&row);
                let message = format!("确认执行「{}」？", row.title);
                modal.confirm_target = Some((row.id, modal.section));
                modal.subview = SettingsSubView::Confirm {
                    action,
                    message,
                    pending: false,
                };
                Vec::new()
            } else {
                apply_change(
                    state,
                    apply,
                    SettingChange {
                        item_id: row.id,
                        section: modal.section,
                        value: SettingValue::Action,
                    },
                )
            }
        }
        SettingControl::ReadOnly { .. } => Vec::new(),
    }
}

fn apply_cycle_select(
    state: &mut AppState,
    modal: &mut SettingsModal,
    item_id: &SettingItemId,
    options: &[SelectOption],
    value_id: &str,
    delta: isize,
    apply: &mut Apply<'_>,
) -> Vec<Action> {
    if options.len() <= 1 || options.len() > 3 {
        return Vec::new();
    }
    let current = options
        .iter()
        .position(|option| option.id == value_id)
        .unwrap_or(0) as isize;
    let next = (current + delta).rem_euclid(options.len() as isize) as usize;
    apply_change(
        state,
        apply,
        SettingChange {
            item_id: item_id.clone(),
            section: modal.section,
            value: SettingValue::Select(options[next].id.clone()),
        },
    )
}

fn confirm_action_for_row(row: &SettingRowSpec) -> SettingsConfirmAction {
    let id = row.id.as_str().to_lowercase();
    let title = row.title.to_lowercase();
    if id.contains("logout") || title.contains("退出登录") || title.contains("logout") {
        SettingsConfirmAction::LogoutOnline
    } else if id.contains("restart")
        || title.contains("重启")
        || title.contains("restart")
    {
        SettingsConfirmAction::RestartDaemon
    } else {
        SettingsConfirmAction::ResetLocalSettings
    }
}

fn handle_subview_key(
    state: &mut AppState,
    modal: &mut SettingsModal,
    key: KeyEvent,
    ctrl: bool,
    alt: bool,
    apply: &mut Apply<'_>,
) -> Vec<Action> {
    let subview = modal.subview.clone();
    match subview {
        SettingsSubView::None => Vec::new(),
        SettingsSubView::InlineTextEdit {
            item_id,
            mut input,
            original,
        } => {
            if key.code == KeyCode::Esc {
                modal.close_subview();
                return Vec::new();
            }
            if key.code == KeyCode::Enter {
                let value = input.text().to_owned();
                modal.close_subview();
                return apply_change(
                    state,
                    apply,
                    SettingChange {
                        item_id,
                        section: modal.section,
                        value: SettingValue::Text(value),
                    },
                );
            }
            input.apply_edit_key(&key);
            modal.subview = SettingsSubView::InlineTextEdit {
                item_id,
                input,
                original,
            };
            Vec::new()
        }
        SettingsSubView::MultilineEdit {
            item_id,
            title,
            mut input,
            original,
            mut scroll,
        } => {
            if key.code == KeyCode::Esc {
                modal.close_subview();
                return Vec::new();
            }
            if ctrl && matches!(key.code, KeyCode::Char('s' | 'S')) {
                let value = input.text().to_owned();
                modal.close_subview();
                return apply_change(
                    state,
                    apply,
                    SettingChange {
                        item_id,
                        section: modal.section,
                        value: SettingValue::Text(value),
                    },
                );
            }
            match key.code {
                KeyCode::PageUp => {
                    scroll = scroll.saturating_sub(PAGE_SCROLL_LINES as u16);
                    modal.multiline_follow_cursor = false;
                }
                KeyCode::PageDown => {
                    scroll = scroll.saturating_add(PAGE_SCROLL_LINES as u16);
                    modal.multiline_follow_cursor = false;
                }
                KeyCode::Enter => {
                    input.insert_char('\n');
                    modal.multiline_follow_cursor = true;
                }
                _ => {
                    if input.apply_edit_key(&key) {
                        modal.multiline_follow_cursor = true;
                    }
                }
            }
            modal.subview = SettingsSubView::MultilineEdit {
                item_id,
                title,
                input,
                original,
                scroll,
            };
            Vec::new()
        }
        SettingsSubView::SelectOverlay {
            item_id,
            options,
            selected,
            filter,
        } => {
            let mut actions = Vec::new();
            match key.code {
                KeyCode::Esc => {
                    if modal.select_previewed
                        && let Some(original) = modal.select_original.clone()
                    {
                        let current_id = options
                            .get(selected)
                            .map(|option| option.id.clone())
                            .unwrap_or_default();
                        if current_id != original {
                            actions.extend(apply_change(
                                state,
                                apply,
                                SettingChange {
                                    item_id,
                                    section: modal.section,
                                    value: SettingValue::Select(original),
                                },
                            ));
                        }
                    }
                    modal.close_subview();
                    return actions;
                }
                KeyCode::Enter => {
                    if item_id.as_str() == crate::state::providers::ID_METADATA_MODEL {
                        let chosen = options.get(selected).cloned();
                        modal.close_subview();
                        if let Some(option) = chosen {
                            return apply_change(
                                state,
                                apply,
                                SettingChange {
                                    item_id,
                                    section: modal.section,
                                    value: SettingValue::Select(option.id),
                                },
                            );
                        }
                        return Vec::new();
                    }
                    modal.close_subview();
                    return actions;
                }
                KeyCode::Up => {
                    actions.extend(move_select_overlay(
                        state, modal, &item_id, &options, &filter, selected, -1, apply,
                    ));
                }
                KeyCode::Down => {
                    actions.extend(move_select_overlay(
                        state, modal, &item_id, &options, &filter, selected, 1, apply,
                    ));
                }
                KeyCode::PageUp => {
                    actions.extend(move_select_overlay(
                        state,
                        modal,
                        &item_id,
                        &options,
                        &filter,
                        selected,
                        -(PAGE_SCROLL_LINES as isize),
                        apply,
                    ));
                }
                KeyCode::PageDown => {
                    actions.extend(move_select_overlay(
                        state,
                        modal,
                        &item_id,
                        &options,
                        &filter,
                        selected,
                        PAGE_SCROLL_LINES as isize,
                        apply,
                    ));
                }
                KeyCode::Backspace => {
                    let mut new_filter = filter;
                    new_filter.pop();
                    actions.extend(update_select_filter(
                        state, modal, &item_id, &options, selected, new_filter, apply,
                    ));
                }
                KeyCode::Tab | KeyCode::BackTab => {}
                KeyCode::Char(ch) if !ctrl && !alt => {
                    let mut new_filter = filter;
                    new_filter.push(ch);
                    actions.extend(update_select_filter(
                        state, modal, &item_id, &options, selected, new_filter, apply,
                    ));
                }
                _ => {}
            }
            actions
        }
        SettingsSubView::Confirm {
            action: _,
            message: _,
            pending,
        } => {
            if pending {
                return Vec::new();
            }
            match key.code {
                KeyCode::Esc => {
                    modal.close_subview();
                }
                KeyCode::Char('n' | 'N') if !ctrl && !alt => {
                    modal.close_subview();
                }
                KeyCode::Enter | KeyCode::Char('y' | 'Y') => {
                    if let Some((item_id, section)) = modal.confirm_target.clone() {
                        modal.close_subview();
                        return apply_change(
                            state,
                            apply,
                            SettingChange {
                                item_id,
                                section,
                                value: SettingValue::Action,
                            },
                        );
                    }
                    modal.close_subview();
                }
                _ => {}
            }
            Vec::new()
        }
        SettingsSubView::ReportView {
            title,
            body,
            mut scroll,
            loading,
            error,
        } => {
            if ctrl && matches!(key.code, KeyCode::Char('y' | 'Y')) {
                if body.trim().is_empty() {
                    state.status_message = "暂无诊断报告可复制".to_owned();
                    return Vec::new();
                }
                state.status_message = "诊断报告已复制到剪贴板".to_owned();
                return vec![Action::CopyText { text: body }];
            }
            if !ctrl
                && !alt
                && matches!(key.code, KeyCode::Char('e'))
            {
                return crate::state::host::export_report_text(
                    state, &title, &body,
                );
            }
            if !ctrl
                && !alt
                && matches!(key.code, KeyCode::Char('r'))
            {
                return crate::state::host::retry_diagnostics_report(
                    state, modal,
                );
            }
            if key.code == KeyCode::Esc {
                modal.close_subview();
                return Vec::new();
            }
            match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    scroll = scroll.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    scroll = scroll.saturating_add(1);
                }
                KeyCode::PageUp => {
                    scroll = scroll.saturating_sub(PAGE_SCROLL_LINES as u16);
                }
                KeyCode::PageDown => {
                    scroll = scroll.saturating_add(PAGE_SCROLL_LINES as u16);
                }
                KeyCode::Home | KeyCode::Char('g') => scroll = 0,
                KeyCode::End | KeyCode::Char('G') => scroll = u16::MAX,
                _ => {}
            }
            modal.subview = SettingsSubView::ReportView {
                title,
                body,
                scroll,
                loading,
                error,
            };
            Vec::new()
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn move_select_overlay(
    state: &mut AppState,
    modal: &mut SettingsModal,
    item_id: &SettingItemId,
    options: &[SelectOption],
    filter: &str,
    selected: usize,
    delta: isize,
    apply: &mut Apply<'_>,
) -> Vec<Action> {
    let filtered = filtered_option_indices(options, filter);
    if filtered.is_empty() {
        return Vec::new();
    }
    let current_pos = filtered
        .iter()
        .position(|index| *index == selected)
        .unwrap_or(0);
    let next_pos = (current_pos as isize + delta).clamp(0, filtered.len() as isize - 1) as usize;
    let original_index = filtered[next_pos];
    if original_index == selected {
        return Vec::new();
    }
    if let SettingsSubView::SelectOverlay { selected: slot, .. } = &mut modal.subview {
        *slot = original_index;
    }
    let Some(option) = options.get(original_index) else {
        return Vec::new();
    };
    if item_id.as_str() == crate::state::providers::ID_METADATA_MODEL {
        modal.select_previewed = false;
        return Vec::new();
    }
    modal.select_previewed = true;
    apply_change(
        state,
        apply,
        SettingChange {
            item_id: item_id.clone(),
            section: modal.section,
            value: SettingValue::Select(option.id.clone()),
        },
    )
}

fn update_select_filter(
    state: &mut AppState,
    modal: &mut SettingsModal,
    item_id: &SettingItemId,
    options: &[SelectOption],
    selected: usize,
    new_filter: String,
    apply: &mut Apply<'_>,
) -> Vec<Action> {
    let filtered = filtered_option_indices(options, &new_filter);
    let new_selected = if filtered.contains(&selected) {
        selected
    } else if let Some(&first) = filtered.first() {
        first
    } else {
        selected
    };
    if let SettingsSubView::SelectOverlay {
        filter,
        selected: slot,
        ..
    } = &mut modal.subview
    {
        *filter = new_filter;
        *slot = new_selected;
    }
    if new_selected != selected
        && !filtered.is_empty()
        && let Some(option) = options.get(new_selected)
    {
        if item_id.as_str() == crate::state::providers::ID_METADATA_MODEL {
            modal.select_previewed = false;
            return Vec::new();
        }
        modal.select_previewed = true;
        return apply_change(
            state,
            apply,
            SettingChange {
                item_id: item_id.clone(),
                section: modal.section,
                value: SettingValue::Select(option.id.clone()),
            },
        );
    }
    Vec::new()
}

// ---------------------------------------------------------------------------
// Paste
// ---------------------------------------------------------------------------

pub(crate) fn handle_settings_paste(state: &mut AppState, text: &str) -> Vec<Action> {
    if !matches!(state.modal, Some(Modal::Settings(_))) {
        return Vec::new();
    }
    let catalog = SettingsCatalog::from_state(state);
    let mut apply = |state: &mut AppState, change: SettingChange| state.apply_setting_change(change);
    handle_settings_paste_inner(state, text, &catalog, &mut apply)
}

pub(crate) fn handle_settings_paste_inner(
    state: &mut AppState,
    text: &str,
    _catalog: &SettingsCatalog,
    apply: &mut Apply<'_>,
) -> Vec<Action> {
    let Some(mut modal) = (match &state.modal {
        Some(Modal::Settings(modal)) => Some((**modal).clone()),
        _ => None,
    }) else {
        return Vec::new();
    };
    let mut actions = Vec::new();
    match modal.subview.clone() {
        SettingsSubView::InlineTextEdit {
            item_id,
            mut input,
            original,
        } => {
            super::insert_paste_single_line(&mut input, text);
            modal.subview = SettingsSubView::InlineTextEdit {
                item_id,
                input,
                original,
            };
        }
        SettingsSubView::MultilineEdit {
            item_id,
            title,
            mut input,
            original,
            scroll,
        } => {
            super::insert_paste_multiline(&mut input, text);
            modal.multiline_follow_cursor = true;
            modal.subview = SettingsSubView::MultilineEdit {
                item_id,
                title,
                input,
                original,
                scroll,
            };
        }
        SettingsSubView::SelectOverlay {
            item_id,
            options,
            selected,
            filter,
        } => {
            let cleaned: String = text.chars().filter(|ch| !ch.is_control()).collect();
            let new_filter = format!("{filter}{cleaned}");
            actions.extend(update_select_filter(
                state, &mut modal, &item_id, &options, selected, new_filter, apply,
            ));
        }
        SettingsSubView::None => {
            if modal.search_active {
                super::insert_paste_single_line(&mut modal.search, text);
                modal.detail_selected = 0;
                modal.detail_scroll = 0;
            }
        }
        SettingsSubView::Confirm { .. } | SettingsSubView::ReportView { .. } => {}
    }
    write_back_if_settings(state, modal);
    actions
}

// ---------------------------------------------------------------------------
// Mouse wheel
// ---------------------------------------------------------------------------

pub(crate) fn handle_settings_mouse_wheel(
    state: &mut AppState,
    delta: isize,
    pos: Position,
) -> Vec<Action> {
    if !matches!(state.modal, Some(Modal::Settings(_))) {
        return Vec::new();
    }
    let catalog = SettingsCatalog::from_state(state);
    let mut apply = |state: &mut AppState, change: SettingChange| state.apply_setting_change(change);
    handle_settings_mouse_wheel_inner(state, delta, pos, &catalog, &mut apply)
}

pub(crate) fn handle_settings_mouse_wheel_inner(
    state: &mut AppState,
    delta: isize,
    pos: Position,
    catalog: &SettingsCatalog,
    apply: &mut Apply<'_>,
) -> Vec<Action> {
    let Some(mut modal) = (match &state.modal {
        Some(Modal::Settings(modal)) => Some((**modal).clone()),
        _ => None,
    }) else {
        return Vec::new();
    };
    let steps = signum_delta(delta);
    if steps == 0 {
        return Vec::new();
    }
    let mut actions = Vec::new();
    match modal.subview.clone() {
        SettingsSubView::SelectOverlay {
            item_id,
            options,
            selected,
            filter,
        } => {
            actions.extend(move_select_overlay(
                state, &mut modal, &item_id, &options, &filter, selected, steps, apply,
            ));
        }
        SettingsSubView::MultilineEdit {
            item_id,
            title,
            input,
            original,
            scroll,
        } => {
            modal.multiline_follow_cursor = false;
            modal.subview = SettingsSubView::MultilineEdit {
                item_id,
                title,
                input,
                original,
                scroll: adjust_scroll(scroll, delta),
            };
        }
        SettingsSubView::ReportView {
            title,
            body,
            scroll,
            loading,
            error,
        } => {
            modal.subview = SettingsSubView::ReportView {
                title,
                body,
                scroll: adjust_scroll(scroll, delta),
                loading,
                error,
            };
        }
        SettingsSubView::InlineTextEdit { .. } | SettingsSubView::Confirm { .. } => {}
        SettingsSubView::None => {
            if modal.search_active || !modal.search.text().trim().is_empty() {
                let results = catalog.search_rows(modal.search.text());
                if !results.is_empty() {
                    let current = modal.detail_selected.min(results.len() - 1) as isize;
                    let next = (current + steps).clamp(0, results.len() as isize - 1) as usize;
                    modal.detail_selected = next;
                }
            } else if modal
                .nav_area
                .is_some_and(|area| area.contains(pos))
            {
                modal.move_nav(steps, &catalog.sections);
            } else if modal
                .detail_area
                .is_some_and(|area| area.contains(pos))
            {
                let rows = catalog.rows_for(modal.section);
                let selectable = selectable_indices(rows);
                if selectable.is_empty() {
                    modal.detail_scroll = adjust_scroll(modal.detail_scroll, delta);
                } else {
                    modal.move_detail(steps, &selectable);
                }
            }
        }
    }
    write_back_if_settings(state, modal);
    actions
}

// ---------------------------------------------------------------------------
// Left click
// ---------------------------------------------------------------------------

pub(crate) fn handle_settings_click(state: &mut AppState, pos: Position) -> Vec<Action> {
    if !matches!(state.modal, Some(Modal::Settings(_))) {
        return Vec::new();
    }
    let catalog = SettingsCatalog::from_state(state);
    let mut apply = |state: &mut AppState, change: SettingChange| state.apply_setting_change(change);
    let mut actions = handle_settings_click_inner(state, pos, &catalog, &mut apply);
    if matches!(state.modal, Some(Modal::Settings(_))) {
        crate::state::host::sync_modal_state(state);
        actions.extend(crate::state::host::ensure_section_loaded(state));
    }
    actions
}

pub(crate) fn handle_settings_click_inner(
    state: &mut AppState,
    pos: Position,
    catalog: &SettingsCatalog,
    apply: &mut Apply<'_>,
) -> Vec<Action> {
    let Some(mut modal) = (match &state.modal {
        Some(Modal::Settings(modal)) => Some((**modal).clone()),
        _ => None,
    }) else {
        return Vec::new();
    };
    let target = state
        .layout
        .hit_map
        .hit_test(pos, true)
        .map(|target| target.kind.clone());
    let inside = state
        .layout
        .modal
        .as_ref()
        .is_some_and(|layout| layout.rect.contains(pos));
    let mut actions = Vec::new();
    let mut closed = false;

    if let Some(kind) = target {
        if !matches!(modal.subview, SettingsSubView::None) {
            actions.extend(dispatch_subview_click(
                state, &mut modal, kind, catalog, apply,
            ));
        } else {
            match kind {
                ClickKind::SettingsSearch => {
                    modal.close_subview();
                    modal.enter_search();
                }
                ClickKind::SettingsNavSection(section) => {
                    if let Some(index) = catalog
                        .sections
                        .iter()
                        .position(|item| *item == section)
                    {
                        if modal.search_active || !modal.search.is_empty() {
                            modal.clear_search();
                        }
                        modal.select_nav(index, &catalog.sections);
                        modal.focus = SettingsPaneFocus::Nav;
                        if modal.narrow {
                            modal.narrow_view = SettingsNarrowView::Detail;
                            modal.focus = SettingsPaneFocus::Detail;
                            let rows = catalog.rows_for(modal.section);
                            let selectable = selectable_indices(rows);
                            modal.normalize_detail_selection(&selectable);
                        }
                    }
                }
                ClickKind::SettingsHostPicker => {
                    actions.extend(crate::state::host::cycle_selected_host(
                        state, &mut modal,
                    ));
                }
                ClickKind::SettingsItem(index) => {
                    if modal.search_active || !modal.search.text().trim().is_empty() {
                        let results_len = catalog.search_rows(modal.search.text()).len();
                        if results_len > 0 {
                            modal.detail_selected = index.min(results_len - 1);
                            jump_to_search_result(&mut modal, catalog);
                        }
                    } else {
                        let rows = catalog.rows_for(modal.section);
                        if index < rows.len() {
                            modal.focus = SettingsPaneFocus::Detail;
                            if modal.narrow {
                                modal.narrow_view = SettingsNarrowView::Detail;
                            }
                            modal.detail_selected = index;
                            actions.extend(activate_current_row(
                                state, &mut modal, catalog, apply, false,
                            ));
                        }
                    }
                }
                ClickKind::SettingsSubOption(_)
                | ClickKind::SettingsConfirmAccept
                | ClickKind::SettingsConfirmCancel => {}
                ClickKind::SettingsRetry => {
                    actions.extend(retry_or_refresh(state, &mut modal, catalog, apply));
                }
                _ => {}
            }
        }
    } else if !inside && matches!(modal.subview, SettingsSubView::None) {
        closed = true;
    }

    if closed {
        state.modal = None;
    } else {
        write_back_if_settings(state, modal);
    }
    actions
}

fn dispatch_subview_click(
    state: &mut AppState,
    modal: &mut SettingsModal,
    kind: ClickKind,
    _catalog: &SettingsCatalog,
    apply: &mut Apply<'_>,
) -> Vec<Action> {
    match (modal.subview.clone(), kind) {
        (
            SettingsSubView::SelectOverlay {
                item_id,
                options,
                selected,
                filter,
            },
            ClickKind::SettingsSubOption(filtered_pos),
        ) => {
            let filtered = filtered_option_indices(&options, &filter);
            let Some(&original_index) = filtered.get(filtered_pos) else {
                return Vec::new();
            };
            let Some(option) = options.get(original_index) else {
                return Vec::new();
            };
            let mut actions = Vec::new();
            if item_id.as_str() == crate::state::providers::ID_METADATA_MODEL {
                if let SettingsSubView::SelectOverlay { selected: slot, .. } = &mut modal.subview {
                    *slot = original_index;
                }
                modal.close_subview();
                actions.extend(apply_change(
                    state,
                    apply,
                    SettingChange {
                        item_id,
                        section: modal.section,
                        value: SettingValue::Select(option.id.clone()),
                    },
                ));
                return actions;
            }
            if original_index != selected {
                if let SettingsSubView::SelectOverlay { selected: slot, .. } = &mut modal.subview {
                    *slot = original_index;
                }
                modal.select_previewed = true;
                actions.extend(apply_change(
                    state,
                    apply,
                    SettingChange {
                        item_id,
                        section: modal.section,
                        value: SettingValue::Select(option.id.clone()),
                    },
                ));
            }
            modal.close_subview();
            actions
        }
        (
            SettingsSubView::Confirm { pending: false, .. },
            ClickKind::SettingsConfirmAccept,
        ) => {
            let Some((item_id, section)) = modal.confirm_target.clone() else {
                modal.close_subview();
                return Vec::new();
            };
            modal.close_subview();
            apply_change(
                state,
                apply,
                SettingChange {
                    item_id,
                    section,
                    value: SettingValue::Action,
                },
            )
        }
        (
            SettingsSubView::Confirm { pending: false, .. },
            ClickKind::SettingsConfirmCancel,
        ) => {
            modal.close_subview();
            Vec::new()
        }
        (_, ClickKind::SettingsRetry) => retry_or_refresh(state, modal, _catalog, apply),
        _ => Vec::new(),
    }
}

fn retry_or_refresh(
    state: &mut AppState,
    modal: &mut SettingsModal,
    catalog: &SettingsCatalog,
    apply: &mut Apply<'_>,
) -> Vec<Action> {
    let selected_id = catalog
        .rows_for(modal.section)
        .get(modal.detail_selected)
        .map(|row| row.id.clone());
    if matches!(modal.subview, SettingsSubView::ReportView { .. }) {
        return crate::state::host::retry_diagnostics_report(state, modal);
    }
    if modal.section.is_host()
        || selected_id
            .as_ref()
            .is_some_and(|id| id.as_str().starts_with("diagnostics.host"))
    {
        return crate::state::host::retry_or_refresh(
            state,
            modal,
            selected_id.as_ref().map(|id| id.as_str()),
        );
    }
    modal.load_error = None;
    modal.loading = false;
    modal.refreshing = false;
    if state.settings_save_error.is_some() {
        state.update_user_settings(|_| {});
    }
    let rows = catalog.rows_for(modal.section);
    let Some(row) = rows.get(modal.detail_selected).cloned() else {
        return Vec::new();
    };
    if row.error.is_none() || row.saving {
        return Vec::new();
    }
    let change = match &row.control {
        SettingControl::Switch { value } => Some(SettingValue::Bool(*value)),
        SettingControl::Select { value_id, .. } => Some(SettingValue::Select(value_id.clone())),
        SettingControl::Text { value, .. } => Some(SettingValue::Text(value.clone())),
        SettingControl::MultilineText { value, .. } => Some(SettingValue::Text(value.clone())),
        SettingControl::Action { .. } => Some(SettingValue::Action),
        SettingControl::ReadOnly { .. } => None,
    };
    let Some(value) = change else {
        return Vec::new();
    };
    apply_change(
        state,
        apply,
        SettingChange {
            item_id: row.id,
            section: modal.section,
            value,
        },
    )
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::SettingsSectionId;
    use crossterm::event::{MouseEvent, MouseEventKind};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::layout::Rect;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl_key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::CONTROL)
    }

    fn row(
        id: &str,
        section: SettingsSectionId,
        group: &'static str,
        title: &str,
        control: SettingControl,
    ) -> SettingRowSpec {
        SettingRowSpec {
            id: SettingItemId::from(id),
            section,
            group_title: group,
            title: title.to_owned(),
            description: Some("说明".to_owned()),
            keywords: &["kw"],
            control,
            enabled: true,
            saving: false,
            error: None,
        }
    }

    fn options() -> Vec<SelectOption> {
        vec![
            SelectOption {
                id: "default".to_owned(),
                label: "默认深色 (default)".to_owned(),
            },
            SelectOption {
                id: "light".to_owned(),
                label: "浅色终端 (light)".to_owned(),
            },
            SelectOption {
                id: "ansi".to_owned(),
                label: "终端 16 色 (ansi)".to_owned(),
            },
            SelectOption {
                id: "high".to_owned(),
                label: "高对比度 (high-contrast)".to_owned(),
            },
        ]
    }

    fn mock_catalog() -> SettingsCatalog {
        let mut general = vec![
            row(
                "general.switch",
                SettingsSectionId::General,
                "发送与输入",
                "开关项",
                SettingControl::Switch { value: false },
            ),
            row(
                "general.send_behavior",
                SettingsSectionId::General,
                "发送与输入",
                "默认发送行为",
                SettingControl::Select {
                    value_id: "steer".to_owned(),
                    value_label: "引导 (steer)".to_owned(),
                    options: vec![
                        SelectOption {
                            id: "steer".to_owned(),
                            label: "引导 (steer)".to_owned(),
                        },
                        SelectOption {
                            id: "interrupt".to_owned(),
                            label: "中断 (interrupt)".to_owned(),
                        },
                        SelectOption {
                            id: "queue".to_owned(),
                            label: "排队 (queue)".to_owned(),
                        },
                    ],
                },
            ),
            row(
                "general.large_select",
                SettingsSectionId::General,
                "发送与输入",
                "主题选择",
                SettingControl::Select {
                    value_id: "default".to_owned(),
                    value_label: "默认深色 (default)".to_owned(),
                    options: options(),
                },
            ),
            row(
                "general.text",
                SettingsSectionId::General,
                "编辑器",
                "文本项",
                SettingControl::Text {
                    value: "old".to_owned(),
                    placeholder: "占位".to_owned(),
                    preview: Some("old".to_owned()),
                },
            ),
            row(
                "general.multiline",
                SettingsSectionId::General,
                "编辑器",
                "多行项",
                SettingControl::MultilineText {
                    summary: "摘要".to_owned(),
                    value: "line1\nline2".to_owned(),
                },
            ),
            row(
                "general.action",
                SettingsSectionId::General,
                "动作",
                "普通动作",
                SettingControl::Action {
                    button_label: "执行动作".to_owned(),
                    destructive: false,
                },
            ),
            row(
                "general.reset",
                SettingsSectionId::General,
                "动作",
                "重置所有本地设置",
                SettingControl::Action {
                    button_label: "重置".to_owned(),
                    destructive: true,
                },
            ),
            row(
                "general.readonly",
                SettingsSectionId::General,
                "信息",
                "只读项",
                SettingControl::ReadOnly {
                    value: "readonly-value".to_owned(),
                },
            ),
            SettingRowSpec {
                saving: true,
                ..row(
                    "general.saving",
                    SettingsSectionId::General,
                    "信息",
                    "保存中项",
                    SettingControl::Switch { value: true },
                )
            },
            SettingRowSpec {
                enabled: false,
                ..row(
                    "general.disabled",
                    SettingsSectionId::General,
                    "信息",
                    "禁用项",
                    SettingControl::Switch { value: true },
                )
            },
        ];
        // keep deterministic index ordering
        general.truncate(10);
        let appearance = vec![row(
            "appearance.theme",
            SettingsSectionId::Appearance,
            "主题",
            "配色主题",
            SettingControl::Select {
                value_id: "default".to_owned(),
                value_label: "默认深色 (default)".to_owned(),
                options: options(),
            },
        )];
        let editor = vec![SettingRowSpec {
            keywords: &["editor", "nvim"],
            ..row(
                "editor.external_editor",
                SettingsSectionId::Editor,
                "编辑器",
                "外部编辑器命令",
                SettingControl::Text {
                    value: String::new(),
                    placeholder: "自动检测".to_owned(),
                    preview: Some("nvim".to_owned()),
                },
            )
        }];
        let mut rows = std::collections::HashMap::new();
        rows.insert(SettingsSectionId::General, general);
        rows.insert(SettingsSectionId::Appearance, appearance);
        rows.insert(SettingsSectionId::Editor, editor);
        SettingsCatalog {
            sections: vec![
                SettingsSectionId::General,
                SettingsSectionId::Appearance,
                SettingsSectionId::Editor,
                SettingsSectionId::OnlineService,
                SettingsSectionId::Shortcuts,
                SettingsSectionId::Diagnostics,
                SettingsSectionId::About,
            ],
            rows,
        }
    }

    fn test_state() -> AppState {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.open_settings_modal();
        state
    }

    fn modal(state: &AppState) -> &SettingsModal {
        match &state.modal {
            Some(Modal::Settings(modal)) => modal,
            _ => panic!("settings modal not open"),
        }
    }

    fn modal_mut(state: &mut AppState) -> &mut SettingsModal {
        match &mut state.modal {
            Some(Modal::Settings(modal)) => modal,
            _ => panic!("settings modal not open"),
        }
    }

    fn run_key(
        state: &mut AppState,
        event: KeyEvent,
        catalog: &SettingsCatalog,
        changes: &mut Vec<SettingChange>,
    ) -> Vec<Action> {
        let mut apply = |_: &mut AppState, change: SettingChange| {
            changes.push(change);
            Vec::new()
        };
        handle_settings_key_inner(state, event, false, false, catalog, &mut apply)
    }

    fn run_click(
        state: &mut AppState,
        pos: Position,
        catalog: &SettingsCatalog,
        changes: &mut Vec<SettingChange>,
    ) -> Vec<Action> {
        let mut apply = |_: &mut AppState, change: SettingChange| {
            changes.push(change);
            Vec::new()
        };
        handle_settings_click_inner(state, pos, catalog, &mut apply)
    }

    fn run_wheel(
        state: &mut AppState,
        delta: isize,
        pos: Position,
        catalog: &SettingsCatalog,
        changes: &mut Vec<SettingChange>,
    ) -> Vec<Action> {
        let mut apply = |_: &mut AppState, change: SettingChange| {
            changes.push(change);
            Vec::new()
        };
        handle_settings_mouse_wheel_inner(state, delta, pos, catalog, &mut apply)
    }

    fn sync_catalog(catalog: &mut SettingsCatalog, changes: &[SettingChange]) {
        for change in changes {
            for rows in catalog.rows.values_mut() {
                for row in rows {
                    if row.id != change.item_id {
                        continue;
                    }
                    match (&mut row.control, &change.value) {
                        (SettingControl::Switch { value }, SettingValue::Bool(next)) => {
                            *value = *next;
                        }
                        (
                            SettingControl::Select {
                                value_id,
                                value_label,
                                options,
                            },
                            SettingValue::Select(next),
                        ) => {
                            *value_id = next.clone();
                            if let Some(option) = options.iter().find(|option| option.id == *next) {
                                *value_label = option.label.clone();
                            }
                        }
                        (SettingControl::Text { value, .. }, SettingValue::Text(next)) => {
                            *value = next.clone();
                        }
                        (
                            SettingControl::MultilineText { value, summary, .. },
                            SettingValue::Text(next),
                        ) => {
                            *value = next.clone();
                            *summary = next.lines().next().unwrap_or("").to_owned();
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    fn run_key_sync(
        state: &mut AppState,
        event: KeyEvent,
        catalog: &mut SettingsCatalog,
        changes: &mut Vec<SettingChange>,
    ) -> Vec<Action> {
        let start = changes.len();
        let actions = run_key(state, event, catalog, changes);
        let fresh = changes[start..].to_vec();
        sync_catalog(catalog, &fresh);
        actions
    }

    fn render_mock(
        state: &mut AppState,
        catalog: &SettingsCatalog,
        width: u16,
        height: u16,
    ) {
        state.layout = crate::state::UiLayout::default();
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                let layout =
                    crate::ui::settings::render_settings_with_catalog(frame, area, state, catalog);
                state.layout.modal = Some(layout);
            })
            .unwrap();
    }

    #[test]
    fn navigation_keys_move_nav_and_reset_detail_selection() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        {
            let modal = modal_mut(&mut state);
            modal.detail_selected = 5;
            modal.detail_scroll = 4;
        }
        run_key(&mut state, key(KeyCode::Char('j')), &catalog, &mut changes);
        assert_eq!(modal(&state).nav_selected, 1);
        assert_eq!(modal(&state).section, SettingsSectionId::Appearance);
        assert_eq!(modal(&state).detail_selected, 0);
        assert_eq!(modal(&state).detail_scroll, 0);

        run_key(&mut state, key(KeyCode::Char('k')), &catalog, &mut changes);
        assert_eq!(modal(&state).section, SettingsSectionId::General);

        run_key(&mut state, key(KeyCode::Char('G')), &catalog, &mut changes);
        assert_eq!(modal(&state).section, SettingsSectionId::About);
        run_key(&mut state, key(KeyCode::Char('g')), &catalog, &mut changes);
        assert_eq!(modal(&state).section, SettingsSectionId::General);

        modal_mut(&mut state).nav_page_rows = 2;
        run_key(&mut state, key(KeyCode::PageDown), &catalog, &mut changes);
        assert_eq!(modal(&state).section, SettingsSectionId::Editor);
        run_key(&mut state, key(KeyCode::PageUp), &catalog, &mut changes);
        assert_eq!(modal(&state).section, SettingsSectionId::General);

        run_key(&mut state, key(KeyCode::Tab), &catalog, &mut changes);
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Detail);
        run_key(&mut state, key(KeyCode::Char('h')), &catalog, &mut changes);
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Nav);
        run_key(&mut state, key(KeyCode::Char('l')), &catalog, &mut changes);
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Detail);
        run_key(&mut state, key(KeyCode::BackTab), &catalog, &mut changes);
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Nav);
        run_key(&mut state, key(KeyCode::Down), &catalog, &mut changes);
        assert_eq!(modal(&state).section, SettingsSectionId::Appearance);
        run_key(&mut state, key(KeyCode::Up), &catalog, &mut changes);
        assert_eq!(modal(&state).section, SettingsSectionId::General);
    }

    #[test]
    fn narrow_layout_enter_detail_esc_back_and_tab_is_inert() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        modal_mut(&mut state).narrow = true;
        run_key(&mut state, key(KeyCode::Tab), &catalog, &mut changes);
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Nav);
        assert_eq!(modal(&state).narrow_view, SettingsNarrowView::Nav);

        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        assert_eq!(modal(&state).narrow_view, SettingsNarrowView::Detail);
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Detail);

        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);
        assert_eq!(modal(&state).narrow_view, SettingsNarrowView::Nav);
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Nav);
        assert!(matches!(state.modal, Some(Modal::Settings(_))));

        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        assert_eq!(modal(&state).narrow_view, SettingsNarrowView::Detail);
        run_key(&mut state, key(KeyCode::Backspace), &catalog, &mut changes);
        assert_eq!(modal(&state).narrow_view, SettingsNarrowView::Nav);
        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);
        assert!(state.modal.is_none());
    }

    #[test]
    fn detail_navigation_skips_readonly_and_pages_with_g_and_big_g() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        modal_mut(&mut state).focus = SettingsPaneFocus::Detail;
        run_key(&mut state, key(KeyCode::Char('j')), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 1);
        run_key(&mut state, key(KeyCode::Down), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 2);
        run_key(&mut state, key(KeyCode::Char('k')), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 1);
        run_key(&mut state, key(KeyCode::Up), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 0);

        modal_mut(&mut state).detail_selected = 6;
        run_key(&mut state, key(KeyCode::Char('j')), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 8); // skip row 7 readonly
        run_key(&mut state, key(KeyCode::Char('j')), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 9);
        run_key(&mut state, key(KeyCode::Char('k')), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 8);
        run_key(&mut state, key(KeyCode::Char('k')), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 6);

        run_key(&mut state, key(KeyCode::Char('g')), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 0);
        run_key(&mut state, key(KeyCode::Char('G')), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 9);

        modal_mut(&mut state).detail_selected = 0;
        modal_mut(&mut state).detail_page_rows = 2;
        run_key(&mut state, key(KeyCode::PageDown), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 2);
        run_key(&mut state, key(KeyCode::PageUp), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 0);
    }

    #[test]
    fn switch_select_space_enter_left_right_and_locks() {
        let mut catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        modal_mut(&mut state).focus = SettingsPaneFocus::Detail;
        modal_mut(&mut state).detail_selected = 0;

        run_key_sync(&mut state, key(KeyCode::Char(' ')), &mut catalog, &mut changes);
        assert_eq!(changes.last().unwrap().item_id.as_str(), "general.switch");
        assert_eq!(changes.last().unwrap().value, SettingValue::Bool(true));
        changes.clear();
        run_key_sync(&mut state, key(KeyCode::Enter), &mut catalog, &mut changes);
        assert_eq!(changes.last().unwrap().value, SettingValue::Bool(false));

        changes.clear();
        modal_mut(&mut state).detail_selected = 1;
        run_key_sync(&mut state, key(KeyCode::Right), &mut catalog, &mut changes);
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Select("interrupt".to_owned())
        );
        run_key_sync(&mut state, key(KeyCode::Right), &mut catalog, &mut changes);
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Select("queue".to_owned())
        );
        run_key_sync(&mut state, key(KeyCode::Right), &mut catalog, &mut changes);
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Select("steer".to_owned())
        );
        run_key_sync(&mut state, key(KeyCode::Left), &mut catalog, &mut changes);
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Select("queue".to_owned())
        );
        run_key_sync(&mut state, key(KeyCode::Char(' ')), &mut catalog, &mut changes);
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Select("steer".to_owned())
        );
        run_key_sync(&mut state, key(KeyCode::Enter), &mut catalog, &mut changes);
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Select("interrupt".to_owned())
        );

        changes.clear();
        // Read-only rows ignore activation.
        modal_mut(&mut state).detail_selected = 7;
        run_key_sync(&mut state, key(KeyCode::Enter), &mut catalog, &mut changes);
        run_key_sync(&mut state, key(KeyCode::Char(' ')), &mut catalog, &mut changes);
        assert!(changes.is_empty());
        assert!(matches!(modal(&state).subview, SettingsSubView::None));

        // Saving and disabled rows are locked.
        modal_mut(&mut state).detail_selected = 8;
        run_key_sync(&mut state, key(KeyCode::Enter), &mut catalog, &mut changes);
        run_key_sync(&mut state, key(KeyCode::Char(' ')), &mut catalog, &mut changes);
        assert!(changes.is_empty());
        modal_mut(&mut state).detail_selected = 9;
        run_key_sync(&mut state, key(KeyCode::Enter), &mut catalog, &mut changes);
        assert!(changes.is_empty());

        // Non-destructive action: Enter applies, Space is inert; click-like Enter.
        modal_mut(&mut state).detail_selected = 5;
        run_key_sync(&mut state, key(KeyCode::Char(' ')), &mut catalog, &mut changes);
        assert!(changes.is_empty());
        run_key_sync(&mut state, key(KeyCode::Enter), &mut catalog, &mut changes);
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Action
        );
        assert_eq!(changes.last().unwrap().item_id.as_str(), "general.action");
    }

    #[test]
    fn large_select_overlay_previews_filters_confirms_and_restores() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        modal_mut(&mut state).focus = SettingsPaneFocus::Detail;
        modal_mut(&mut state).detail_selected = 2;
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        assert!(matches!(
            modal(&state).subview,
            SettingsSubView::SelectOverlay { .. }
        ));
        // Down/Up previews each change and Esc restores the committed value.
        run_key(&mut state, key(KeyCode::Down), &catalog, &mut changes);
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Select("light".to_owned())
        );
        assert!(modal(&state).select_previewed);
        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Select("default".to_owned())
        );
        assert!(matches!(modal(&state).subview, SettingsSubView::None));
        assert!(!modal(&state).select_previewed);

        // Filtering + preview + Enter confirms without a duplicate apply.
        changes.clear();
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        for ch in "light".chars() {
            run_key(&mut state, key(KeyCode::Char(ch)), &catalog, &mut changes);
        }
        match &modal(&state).subview {
            SettingsSubView::SelectOverlay {
                filter, selected, ..
            } => {
                assert_eq!(filter, "light");
                assert_eq!(*selected, 1);
            }
            other => panic!("expected select overlay, got {other:?}"),
        }
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Select("light".to_owned())
        );
        let before_confirm = changes.len();
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        assert_eq!(changes.len(), before_confirm, "confirm must not re-apply previewed value");
        assert!(matches!(modal(&state).subview, SettingsSubView::None));

        // Page/backspace updates filter state.
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Char('l')), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Backspace), &catalog, &mut changes);
        match &modal(&state).subview {
            SettingsSubView::SelectOverlay { filter, .. } => assert_eq!(filter, ""),
            other => panic!("expected select overlay, got {other:?}"),
        }
        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);
    }

    #[test]
    fn inline_text_edit_handles_typing_paste_save_and_esc_discard() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        modal_mut(&mut state).focus = SettingsPaneFocus::Detail;
        modal_mut(&mut state).detail_selected = 3;
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        assert!(matches!(
            modal(&state).subview,
            SettingsSubView::InlineTextEdit { .. }
        ));

        let mut apply = |_: &mut AppState, change: SettingChange| {
            changes.push(change);
            Vec::new()
        };
        // Paste strips newlines/control chars in single-line editors.
        handle_settings_paste_inner(&mut state, " -u\nNONE", &catalog, &mut apply);
        assert!(matches!(
            &modal(&state).subview,
            SettingsSubView::InlineTextEdit { input, .. } if input.text() == "old -uNONE"
        ));
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Text("old -uNONE".to_owned())
        );
        assert!(matches!(modal(&state).subview, SettingsSubView::None));

        changes.clear();
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Char('!')), &catalog, &mut changes);
        assert!(matches!(
            &modal(&state).subview,
            SettingsSubView::InlineTextEdit { input, .. } if input.text() == "old!"
        ));
        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);
        assert!(matches!(modal(&state).subview, SettingsSubView::None));
        assert!(changes.is_empty());
    }

    #[test]
    fn multiline_edit_handles_newlines_paste_scroll_save_and_esc() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        modal_mut(&mut state).focus = SettingsPaneFocus::Detail;
        modal_mut(&mut state).detail_selected = 4;
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        assert!(matches!(
            modal(&state).subview,
            SettingsSubView::MultilineEdit { .. }
        ));
        run_key(&mut state, key(KeyCode::Char('X')), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        let mut apply = |_: &mut AppState, change: SettingChange| {
            changes.push(change);
            Vec::new()
        };
        handle_settings_paste_inner(&mut state, "pasted\nline", &catalog, &mut apply);
        match &modal(&state).subview {
            SettingsSubView::MultilineEdit { input, .. } => {
                assert_eq!(input.text(), "line1\nline2X\npasted\nline");
            }
            other => panic!("expected multiline edit, got {other:?}"),
        }
        run_key(&mut state, key(KeyCode::PageDown), &catalog, &mut changes);
        assert!(matches!(
            &modal(&state).subview,
            SettingsSubView::MultilineEdit { scroll, .. } if *scroll == PAGE_SCROLL_LINES as u16
        ));
        run_key(&mut state, key(KeyCode::PageUp), &catalog, &mut changes);
        assert!(matches!(
            &modal(&state).subview,
            SettingsSubView::MultilineEdit { scroll, .. } if *scroll == 0
        ));
        let last = run_key(&mut state, ctrl_key(KeyCode::Char('s')), &catalog, &mut changes);
        assert!(last.is_empty());
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Text("line1\nline2X\npasted\nline".to_owned())
        );
        assert!(matches!(modal(&state).subview, SettingsSubView::None));

        changes.clear();
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Char('!')), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);
        assert!(matches!(modal(&state).subview, SettingsSubView::None));
        assert!(changes.is_empty());
    }

    #[test]
    fn destructive_action_confirm_cancel_accept_and_pending_lock() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        modal_mut(&mut state).focus = SettingsPaneFocus::Detail;
        modal_mut(&mut state).detail_selected = 6;
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        assert!(matches!(
            modal(&state).subview,
            SettingsSubView::Confirm { pending: false, .. }
        ));
        assert!(changes.is_empty());

        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);
        assert!(matches!(modal(&state).subview, SettingsSubView::None));
        assert!(changes.is_empty());

        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Char('n')), &catalog, &mut changes);
        assert!(matches!(modal(&state).subview, SettingsSubView::None));
        assert!(changes.is_empty());

        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        assert_eq!(changes.last().unwrap().item_id.as_str(), "general.reset");
        assert_eq!(changes.last().unwrap().value, SettingValue::Action);
        assert!(matches!(modal(&state).subview, SettingsSubView::None));

        changes.clear();
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        if let SettingsSubView::Confirm { pending, .. } = &mut modal_mut(&mut state).subview {
            *pending = true;
        }
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Char('y')), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);
        assert!(changes.is_empty());
        assert!(matches!(
            modal(&state).subview,
            SettingsSubView::Confirm { pending: true, .. }
        ));
    }

    #[test]
    fn search_keyboard_paste_navigation_jump_and_escape() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        run_key(&mut state, key(KeyCode::Char('/')), &catalog, &mut changes);
        assert!(modal(&state).search_active);
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Search);

        for ch in "配色".chars() {
            run_key(&mut state, key(KeyCode::Char(ch)), &catalog, &mut changes);
        }
        assert_eq!(modal(&state).search.text(), "配色");
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Search);

        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        assert_eq!(modal(&state).section, SettingsSectionId::Appearance);
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Detail);
        assert!(!modal(&state).search_active);
        assert_eq!(modal(&state).search.text(), "");
        assert_eq!(modal(&state).detail_selected, 0);

        // Search spans keywords in other sections too, and paste routes to search.
        run_key(&mut state, key(KeyCode::Char('/')), &catalog, &mut changes);
        let mut apply = |_: &mut AppState, change: SettingChange| {
            changes.push(change);
            Vec::new()
        };
        handle_settings_paste_inner(&mut state, "nvim", &catalog, &mut apply);
        assert_eq!(modal(&state).search.text(), "nvim");
        run_key(&mut state, key(KeyCode::Char(',')), &catalog, &mut changes);
        assert_eq!(modal(&state).search.text(), "nvim,");
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);
        assert_eq!(modal(&state).search.text(), "");
        assert!(!modal(&state).search_active);
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Detail);

        // Multiple search results: arrows move selection and Esc restores focus.
        run_key(&mut state, key(KeyCode::Char('/')), &catalog, &mut changes);
        for ch in "项".chars() {
            run_key(&mut state, key(KeyCode::Char(ch)), &catalog, &mut changes);
        }
        assert!(!catalog.search_rows(modal(&state).search.text()).is_empty());
        let first = modal(&state).detail_selected;
        run_key(&mut state, key(KeyCode::Down), &catalog, &mut changes);
        let after_down = modal(&state).detail_selected;
        run_key(&mut state, key(KeyCode::Up), &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, first);
        let _ = after_down;

        // Slash inside search is inserted rather than re-focusing.
        run_key(&mut state, key(KeyCode::Char('/')), &catalog, &mut changes);
        assert_eq!(modal(&state).search.text(), "项/");
        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);
        assert!(state.modal.is_none());
    }

    #[test]
    fn comma_closes_modal_outside_search_but_types_inside_editors() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        run_key(&mut state, key(KeyCode::Char(',')), &catalog, &mut changes);
        assert!(state.modal.is_none());

        let mut state = test_state();
        modal_mut(&mut state).focus = SettingsPaneFocus::Detail;
        modal_mut(&mut state).detail_selected = 3;
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Char(',')), &catalog, &mut changes);
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
        assert!(matches!(
            &modal(&state).subview,
            SettingsSubView::InlineTextEdit { input, .. } if input.text() == "old,"
        ));
    }

    #[test]
    fn mouse_click_targets_search_nav_item_suboption_outside_and_confirm() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        render_mock(&mut state, &catalog, 120, 36);

        let search_rect = state.layout.modal.as_ref().unwrap().search_area.unwrap();
        let pos = Position::new(search_rect.x + 1, search_rect.y);
        run_click(&mut state, pos, &catalog, &mut changes);
        assert!(modal(&state).search_active);
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Search);
        // Exit search so nav click dispatch works normally.
        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);

        let appearance_rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::SettingsNavSection(SettingsSectionId::Appearance))
            .expect("appearance nav hit");
        run_click(
            &mut state,
            Position::new(appearance_rect.x + 1, appearance_rect.y),
            &catalog,
            &mut changes,
        );
        assert_eq!(modal(&state).section, SettingsSectionId::Appearance);
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Nav);

        // Click a switch row in General: selects and toggles it.
        render_mock(&mut state, &catalog, 120, 36);
        let general_rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::SettingsNavSection(SettingsSectionId::General))
            .unwrap();
        run_click(
            &mut state,
            Position::new(general_rect.x + 1, general_rect.y),
            &catalog,
            &mut changes,
        );
        assert_eq!(modal(&state).section, SettingsSectionId::General);
        render_mock(&mut state, &catalog, 120, 36);
        let switch_rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::SettingsItem(0))
            .expect("switch row hit");
        run_click(
            &mut state,
            Position::new(switch_rect.x + 2, switch_rect.y),
            &catalog,
            &mut changes,
        );
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Bool(true)
        );
        assert_eq!(modal(&state).focus, SettingsPaneFocus::Detail);

        // Click large select row -> overlay; click second option applies and closes.
        changes.clear();
        render_mock(&mut state, &catalog, 120, 36);
        let select_rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::SettingsItem(2))
            .expect("select row hit");
        run_click(
            &mut state,
            Position::new(select_rect.x + 2, select_rect.y),
            &catalog,
            &mut changes,
        );
        assert!(matches!(
            modal(&state).subview,
            SettingsSubView::SelectOverlay { .. }
        ));
        render_mock(&mut state, &catalog, 120, 36);
        let option_rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::SettingsSubOption(1))
            .expect("second option hit");
        run_click(
            &mut state,
            Position::new(option_rect.x + 2, option_rect.y),
            &catalog,
            &mut changes,
        );
        assert_eq!(
            changes.last().unwrap().value,
            SettingValue::Select("light".to_owned())
        );
        assert!(matches!(modal(&state).subview, SettingsSubView::None));

        // Clicking outside closes when no subview is open.
        let modal_rect = state.layout.modal.as_ref().unwrap().rect;
        let outside = if modal_rect.x > 0 {
            Position::new(0, 0)
        } else {
            Position::new(119, 35)
        };
        run_click(&mut state, outside, &catalog, &mut changes);
        assert!(state.modal.is_none());
    }

    #[test]
    fn confirm_clicks_and_outside_click_do_not_dismiss_subviews() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        modal_mut(&mut state).focus = SettingsPaneFocus::Detail;
        modal_mut(&mut state).detail_selected = 6;
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        render_mock(&mut state, &catalog, 120, 36);
        let modal_rect = state.layout.modal.as_ref().unwrap().rect;
        let outside = if modal_rect.x > 0 {
            Position::new(0, 0)
        } else {
            Position::new(119, 35)
        };
        run_click(&mut state, outside, &catalog, &mut changes);
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
        assert!(matches!(
            modal(&state).subview,
            SettingsSubView::Confirm { .. }
        ));

        render_mock(&mut state, &catalog, 120, 36);
        let accept = state
            .layout
            .hit_map
            .target_rect(&ClickKind::SettingsConfirmAccept)
            .expect("accept hit");
        run_click(
            &mut state,
            Position::new(accept.x + 1, accept.y),
            &catalog,
            &mut changes,
        );
        assert_eq!(changes.last().unwrap().value, SettingValue::Action);
        assert!(matches!(modal(&state).subview, SettingsSubView::None));

        // Cancel click keeps modal open with no action.
        changes.clear();
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        render_mock(&mut state, &catalog, 120, 36);
        let cancel = state
            .layout
            .hit_map
            .target_rect(&ClickKind::SettingsConfirmCancel)
            .expect("cancel hit");
        run_click(
            &mut state,
            Position::new(cancel.x + 1, cancel.y),
            &catalog,
            &mut changes,
        );
        assert!(changes.is_empty());
        assert!(matches!(modal(&state).subview, SettingsSubView::None));

        // Inline edit is also protected from outside-click dismissal.
        modal_mut(&mut state).detail_selected = 3;
        run_key(&mut state, key(KeyCode::Enter), &catalog, &mut changes);
        render_mock(&mut state, &catalog, 120, 36);
        let modal_rect = state.layout.modal.as_ref().unwrap().rect;
        let outside = if modal_rect.x > 0 {
            Position::new(0, 0)
        } else {
            Position::new(119, 35)
        };
        run_click(&mut state, outside, &catalog, &mut changes);
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
        assert!(matches!(
            modal(&state).subview,
            SettingsSubView::InlineTextEdit { .. }
        ));
    }

    #[test]
    fn mouse_wheel_scrolls_nav_detail_search_and_subviews() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        render_mock(&mut state, &catalog, 120, 36);
        let nav_area: Rect = state.layout.modal.as_ref().unwrap().settings_nav_area.unwrap();
        let nav_pos = Position::new(nav_area.x + 2, nav_area.y + 2);
        run_wheel(&mut state, 3, nav_pos, &catalog, &mut changes);
        assert_eq!(modal(&state).nav_selected, 1);
        run_wheel(&mut state, -3, nav_pos, &catalog, &mut changes);
        assert_eq!(modal(&state).nav_selected, 0);

        let detail_area: Rect = state
            .layout
            .modal
            .as_ref()
            .unwrap()
            .settings_detail_area
            .unwrap();
        let detail_pos = Position::new(detail_area.x + 4, detail_area.y + 4);
        modal_mut(&mut state).focus = SettingsPaneFocus::Detail;
        run_wheel(&mut state, 3, detail_pos, &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 1);
        run_wheel(&mut state, -3, detail_pos, &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 0);

        // Search results consume wheel movement.
        modal_mut(&mut state).search_active = true;
        modal_mut(&mut state).search.set_text("项");
        modal_mut(&mut state).detail_selected = 0;
        run_wheel(&mut state, 3, detail_pos, &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 1);
        run_wheel(&mut state, -3, detail_pos, &catalog, &mut changes);
        assert_eq!(modal(&state).detail_selected, 0);
        modal_mut(&mut state).clear_search();

        // Report view scrolls its own body.
        modal_mut(&mut state).subview = SettingsSubView::ReportView {
            title: "诊断".to_owned(),
            body: "a\nb\nc\nd\ne".to_owned(),
            scroll: 0,
            loading: false,
            error: None,
        };
        run_wheel(&mut state, 3, detail_pos, &catalog, &mut changes);
        assert!(matches!(
            &modal(&state).subview,
            SettingsSubView::ReportView { scroll, .. } if *scroll == 3
        ));
        run_wheel(&mut state, -3, detail_pos, &catalog, &mut changes);
        assert!(matches!(
            &modal(&state).subview,
            SettingsSubView::ReportView { scroll, .. } if *scroll == 0
        ));
    }

    #[test]
    fn hover_resolution_and_hover_paint_on_rows() {
        let catalog = mock_catalog();
        let mut state = test_state();
        render_mock(&mut state, &catalog, 120, 36);
        let row_rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::SettingsItem(1))
            .expect("row 1 hit");
        let pos = Position::new(row_rect.x + 2, row_rect.y);
        let mouse = MouseEvent {
            kind: MouseEventKind::Moved,
            column: pos.x,
            row: pos.y,
            modifiers: KeyModifiers::NONE,
        };
        crate::ui::input::handle_mouse(&mut state, mouse);
        assert_eq!(state.hover_target, Some(ClickKind::SettingsItem(1)));
        // Move away to an unregistered spot clears hover.
        let mouse = MouseEvent {
            kind: MouseEventKind::Moved,
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        };
        crate::ui::input::handle_mouse(&mut state, mouse);
        assert_eq!(state.hover_target, None);
    }

    #[test]
    fn retry_key_and_click_clear_errors_and_reapply_failed_row() {
        let mut catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        modal_mut(&mut state).focus = SettingsPaneFocus::Detail;
        modal_mut(&mut state).detail_selected = 0;
        modal_mut(&mut state).load_error = Some("offline".to_owned());
        run_key(&mut state, key(KeyCode::Char('r')), &catalog, &mut changes);
        assert!(modal(&state).load_error.is_none());
        assert!(changes.is_empty());

        // Row error retry re-applies the current control value.
        catalog.rows.get_mut(&SettingsSectionId::General).unwrap()[0].error =
            Some("保存失败".to_owned());
        changes.clear();
        run_key(&mut state, key(KeyCode::Char('r')), &catalog, &mut changes);
        assert_eq!(changes.last().unwrap().value, SettingValue::Bool(false));

        // Clicking the error-line retry target does the same.
        changes.clear();
        render_mock(&mut state, &catalog, 120, 36);
        let retry_rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::SettingsRetry)
            .expect("retry hit");
        run_click(
            &mut state,
            Position::new(retry_rect.x + 1, retry_rect.y),
            &catalog,
            &mut changes,
        );
        assert_eq!(changes.last().unwrap().value, SettingValue::Bool(false));

        // Local settings write errors are retried via update_user_settings.
        state.settings_save_error = Some("denied".to_owned());
        run_key(&mut state, key(KeyCode::Char('r')), &catalog, &mut changes);
        assert!(state.settings_save_error.is_none());
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
    }

    #[test]
    fn report_view_keys_scroll_and_escape_returns() {
        let catalog = mock_catalog();
        let mut state = test_state();
        let mut changes = Vec::new();
        modal_mut(&mut state).focus = SettingsPaneFocus::Detail;
        modal_mut(&mut state).subview = SettingsSubView::ReportView {
            title: "诊断".to_owned(),
            body: "line".to_owned(),
            scroll: 5,
            loading: false,
            error: None,
        };
        run_key(&mut state, key(KeyCode::Char('G')), &catalog, &mut changes);
        assert!(matches!(
            &modal(&state).subview,
            SettingsSubView::ReportView { scroll, .. } if *scroll == u16::MAX
        ));
        run_key(&mut state, key(KeyCode::Char('g')), &catalog, &mut changes);
        assert!(matches!(
            &modal(&state).subview,
            SettingsSubView::ReportView { scroll, .. } if *scroll == 0
        ));
        run_key(&mut state, key(KeyCode::PageDown), &catalog, &mut changes);
        assert!(matches!(
            &modal(&state).subview,
            SettingsSubView::ReportView { scroll, .. } if *scroll == PAGE_SCROLL_LINES as u16
        ));
        run_key(&mut state, key(KeyCode::PageUp), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Down), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Up), &catalog, &mut changes);
        run_key(&mut state, key(KeyCode::Esc), &catalog, &mut changes);
        assert!(matches!(modal(&state).subview, SettingsSubView::None));
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
    }
}
