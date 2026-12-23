//! Settings modal state skeleton and the shared row/change routing contract.
//!
//! Wave 0 fixes these entry points so the behavior/viewer/UI workers can work
//! in parallel without editing each other's files:
//! - `behavior::{section_rows, apply_change}` for General / OnlineService /
//!   Diagnostics / About
//! - `viewer::{section_rows, apply_change}` for Appearance / Editor / Shortcuts
//! - `AppState::{settings_visible_sections, settings_rows_for_section,
//!   settings_search_rows, apply_setting_change}` as the single dispatch layer.
//!
//! Wave 0 intentionally lands the complete skeleton state/contract surface;
//! Worker A fills the navigation state machine and Wave 1 workers fill rows.
#![allow(dead_code)]

pub mod behavior;
pub mod host;
pub mod providers;
pub mod viewer;

use std::cmp::Ordering;

use crossterm::event::KeyEvent;
use ratatui::layout::Rect;

use crate::command_center::score_search_fields;
use crate::settings::{
    SelectOption, SettingChange, SettingItemId, SettingRowSpec, SettingsSectionId,
};
use crate::state::{Action, AppState, notifications};
use crate::ui::composer::Composer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPaneFocus {
    Search,
    #[default]
    Nav,
    Detail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsNarrowView {
    #[default]
    Nav,
    Detail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsConfirmAction {
    ResetLocalSettings,
    LogoutOnline,
    RestartDaemon,
}

#[derive(Debug, Clone, Default)]
pub enum SettingsSubView {
    #[default]
    None,
    /// Multi-option inline selector (themes, syntax themes, models, hosts...).
    SelectOverlay {
        item_id: SettingItemId,
        options: Vec<SelectOption>,
        selected: usize,
        filter: String,
    },
    /// Inline single-line text editor (external editor, git worktree command).
    InlineTextEdit {
        item_id: SettingItemId,
        input: Composer,
        original: String,
    },
    /// Multi-line text sub-view (append system prompt).
    MultilineEdit {
        item_id: SettingItemId,
        title: String,
        input: Composer,
        original: String,
        scroll: u16,
    },
    /// Inline destructive-action confirmation bar.
    Confirm {
        action: SettingsConfirmAction,
        message: String,
        pending: bool,
    },
    /// Read-only long report view (diagnostics).
    ReportView {
        title: String,
        body: String,
        scroll: u16,
        loading: bool,
        error: Option<String>,
    },
}

/// Wide-screen double column / narrow-screen stacked Settings modal.
/// Worker A owns the full navigation/search/scroll state machine in this type.
#[derive(Debug, Clone)]
pub struct SettingsModal {
    pub section: SettingsSectionId,
    pub focus: SettingsPaneFocus,
    pub narrow_view: SettingsNarrowView,
    pub search: Composer,
    pub search_active: bool,
    pub nav_selected: usize,
    pub detail_selected: usize,
    pub nav_scroll: u16,
    pub detail_scroll: u16,
    pub subview: SettingsSubView,
    /// Cached layout regions filled by the renderer (Worker A).
    pub nav_area: Option<Rect>,
    pub detail_area: Option<Rect>,
    /// Narrow layout flag refreshed from the terminal size by the renderer.
    pub narrow: bool,
    /// Section/global loading state (used by the host settings cache, P1).
    pub loading: bool,
    /// Refreshing cached rows without clearing them from the screen.
    pub refreshing: bool,
    /// Full-load error shown as an inline error card with `[r 重试]`.
    pub load_error: Option<String>,
    /// Previously committed value for a previewing select overlay.
    pub select_original: Option<String>,
    /// Whether the select overlay already applied a preview value.
    pub select_previewed: bool,
    /// Multi-line editor keeps the cursor scrolled into view unless the user
    /// explicitly pages/scrolled away.
    pub multiline_follow_cursor: bool,
    /// Row targeted by the current confirmation subview.
    pub confirm_target: Option<(SettingItemId, SettingsSectionId)>,
    /// Pane focus to restore after leaving search.
    pub search_prev_focus: SettingsPaneFocus,
    /// Page sizes reported by the renderer for selection paging.
    pub nav_page_rows: usize,
    pub detail_page_rows: usize,
}

impl Default for SettingsModal {
    fn default() -> Self {
        Self {
            section: SettingsSectionId::General,
            focus: SettingsPaneFocus::Nav,
            narrow_view: SettingsNarrowView::Nav,
            search: Composer::default(),
            search_active: false,
            nav_selected: 0,
            detail_selected: 0,
            nav_scroll: 0,
            detail_scroll: 0,
            subview: SettingsSubView::None,
            nav_area: None,
            detail_area: None,
            narrow: false,
            loading: false,
            refreshing: false,
            load_error: None,
            select_original: None,
            select_previewed: false,
            multiline_follow_cursor: true,
            confirm_target: None,
            search_prev_focus: SettingsPaneFocus::Nav,
            nav_page_rows: 8,
            detail_page_rows: 10,
        }
    }
}

impl SettingsModal {
    pub fn nav_index(&self, sections: &[SettingsSectionId]) -> usize {
        if sections.is_empty() {
            return 0;
        }
        sections
            .iter()
            .position(|section| *section == self.section)
            .unwrap_or_else(|| self.nav_selected.min(sections.len() - 1))
    }

    /// Select a visible navigation section by index; switching sections resets
    /// detail selection/scroll and closes any stale subview.
    pub fn select_nav(&mut self, index: usize, sections: &[SettingsSectionId]) -> bool {
        if sections.is_empty() {
            return false;
        }
        let index = index.min(sections.len() - 1);
        let section = sections[index];
        let changed = self.section != section || self.nav_selected != index;
        self.section = section;
        self.nav_selected = index;
        if changed {
            self.detail_selected = 0;
            self.detail_scroll = 0;
            self.subview = SettingsSubView::None;
            self.select_original = None;
            self.select_previewed = false;
            self.multiline_follow_cursor = true;
            self.confirm_target = None;
            self.loading = false;
            self.refreshing = false;
            self.load_error = None;
        }
        changed
    }

    pub fn move_nav(&mut self, delta: isize, sections: &[SettingsSectionId]) -> bool {
        if sections.is_empty() {
            return false;
        }
        let current = self.nav_index(sections) as isize;
        let next = (current + delta).clamp(0, sections.len() as isize - 1) as usize;
        self.select_nav(next, sections)
    }

    pub fn move_nav_page(&mut self, delta: isize, sections: &[SettingsSectionId], page: usize) -> bool {
        if sections.is_empty() {
            return false;
        }
        let current = self.nav_index(sections);
        let next = crate::state::page_selection(current, delta * page.max(1) as isize, sections.len());
        self.select_nav(next, sections)
    }

    pub fn nav_home(&mut self, sections: &[SettingsSectionId]) -> bool {
        self.select_nav(0, sections)
    }

    pub fn nav_end(&mut self, sections: &[SettingsSectionId]) -> bool {
        if sections.is_empty() {
            false
        } else {
            self.select_nav(sections.len() - 1, sections)
        }
    }

    /// Clamp/redirect detail selection onto one of the interactive rows.
    pub fn normalize_detail_selection(&mut self, selectable: &[usize]) -> bool {
        if selectable.is_empty() {
            return false;
        }
        if selectable.contains(&self.detail_selected) {
            return false;
        }
        self.detail_selected = selectable[0];
        self.detail_scroll = 0;
        true
    }

    pub fn move_detail(&mut self, delta: isize, selectable: &[usize]) -> bool {
        if selectable.is_empty() {
            return false;
        }
        self.normalize_detail_selection(selectable);
        let current = selectable
            .iter()
            .position(|index| *index == self.detail_selected)
            .unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, selectable.len() as isize - 1) as usize;
        let changed = self.detail_selected != selectable[next];
        self.detail_selected = selectable[next];
        changed
    }

    pub fn move_detail_page(&mut self, delta: isize, selectable: &[usize], page: usize) -> bool {
        if selectable.is_empty() {
            return false;
        }
        self.normalize_detail_selection(selectable);
        let current = selectable
            .iter()
            .position(|index| *index == self.detail_selected)
            .unwrap_or(0);
        let next = crate::state::page_selection(
            current,
            delta * page.max(1) as isize,
            selectable.len(),
        );
        let changed = self.detail_selected != selectable[next];
        self.detail_selected = selectable[next];
        changed
    }

    pub fn detail_home(&mut self, selectable: &[usize]) -> bool {
        if selectable.is_empty() {
            return false;
        }
        let changed = self.detail_selected != selectable[0];
        self.detail_selected = selectable[0];
        changed
    }

    pub fn detail_end(&mut self, selectable: &[usize]) -> bool {
        if selectable.is_empty() {
            return false;
        }
        let last = *selectable.last().expect("non-empty");
        let changed = self.detail_selected != last;
        self.detail_selected = last;
        changed
    }

    pub fn enter_search(&mut self) {
        if !self.search_active {
            self.search_prev_focus = self.focus;
        }
        self.search_active = true;
        self.focus = SettingsPaneFocus::Search;
    }

    /// Clear the search query/state and restore the pane that held focus before.
    pub fn clear_search(&mut self) {
        self.search = Composer::default();
        self.search_active = false;
        self.focus = match self.search_prev_focus {
            SettingsPaneFocus::Search => SettingsPaneFocus::Nav,
            pane => pane,
        };
        self.detail_selected = 0;
        self.detail_scroll = 0;
    }

    /// Close any open subview and clear its auxiliary state.
    pub fn close_subview(&mut self) {
        self.subview = SettingsSubView::None;
        self.select_original = None;
        self.select_previewed = false;
        self.multiline_follow_cursor = true;
        self.confirm_target = None;
    }

    /// Whether the field is awaiting a host RPC and must not accept edits.
    pub fn row_change_locked(row: &SettingRowSpec) -> bool {
        row.saving
    }
}

/// Visible application sections plus the P1 host group (notifications and
/// host settings are enabled in P1).
pub const P0_SECTIONS: [SettingsSectionId; 8] = [
    SettingsSectionId::General,
    SettingsSectionId::Appearance,
    SettingsSectionId::Editor,
    SettingsSectionId::Notifications,
    SettingsSectionId::OnlineService,
    SettingsSectionId::Shortcuts,
    SettingsSectionId::Diagnostics,
    SettingsSectionId::About,
];

/// P1 host sections mounted by `state::settings::host` (Worker G) and
/// `state::settings::providers` (Worker H).
pub const HOST_SECTIONS: [SettingsSectionId; 6] = [
    SettingsSectionId::HostOverview,
    SettingsSectionId::HostAgents,
    SettingsSectionId::HostMetadata,
    SettingsSectionId::HostWorkspaces,
    SettingsSectionId::HostProviders,
    SettingsSectionId::HostUsage,
];

/// Whether a section is owned by `state::settings::behavior` (vs `viewer`).
pub fn section_uses_behavior(section: SettingsSectionId) -> bool {
    matches!(
        section,
        SettingsSectionId::General
            | SettingsSectionId::OnlineService
            | SettingsSectionId::Diagnostics
            | SettingsSectionId::About
            | SettingsSectionId::HostOverview
            | SettingsSectionId::HostAgents
            | SettingsSectionId::HostMetadata
            | SettingsSectionId::HostWorkspaces
            | SettingsSectionId::HostProviders
            | SettingsSectionId::HostUsage
    )
}

/// Filter and rank setting rows for the top `/` search over all groups.
pub fn search_setting_rows(query: &str, rows: &[SettingRowSpec]) -> Vec<SettingRowSpec> {
    let needle = query.trim();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut matched: Vec<(crate::command_center::CommandCenterScore, usize, &SettingRowSpec)> =
        Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let mut visible = vec![row.title.as_str(), row.group_title];
        if let Some(description) = row.description.as_deref() {
            visible.push(description);
        }
        if let Some(score) = score_search_fields(needle, &visible, row.keywords) {
            matched.push((score, index, row));
        }
    }
    matched.sort_by(|left, right| {
        left.0
            .cmp_full(&right.0)
            .then_with(|| left.1.cmp(&right.1))
    });
    matched.into_iter().map(|(_, _, row)| row.clone()).collect()
}

impl AppState {
    pub fn open_settings_modal(&mut self) -> Vec<Action> {
        if !matches!(self.modal, Some(crate::state::Modal::Settings(_))) {
            self.modal = Some(crate::state::Modal::Settings(Box::default()));
        }
        Vec::new()
    }

    pub fn close_settings_modal(&mut self) {
        if matches!(self.modal, Some(crate::state::Modal::Settings(_))) {
            self.modal = None;
        }
    }

    /// Toggle the Settings modal (Normal `,`, global `Ctrl+,`, Command Center).
    pub fn toggle_settings_modal(&mut self) -> Vec<Action> {
        if matches!(self.modal, Some(crate::state::Modal::Settings(_))) {
            self.modal = None;
        } else if self.modal.is_none() {
            self.modal = Some(crate::state::Modal::Settings(Box::default()));
        }
        Vec::new()
    }

    pub fn settings_visible_sections(&self) -> Vec<SettingsSectionId> {
        let mut sections = P0_SECTIONS.to_vec();
        sections.extend(HOST_SECTIONS);
        sections
    }

    pub fn settings_rows_for_section(&self, section: SettingsSectionId) -> Vec<SettingRowSpec> {
        if section == SettingsSectionId::Notifications {
            notifications::section_rows(self, section)
        } else if matches!(
            section,
            SettingsSectionId::HostMetadata
                | SettingsSectionId::HostProviders
                | SettingsSectionId::HostUsage
        ) {
            providers::section_rows(self, section)
        } else if section.is_host() {
            host::section_rows(self, section)
        } else if section == SettingsSectionId::Diagnostics {
            let mut rows = behavior::section_rows(self, section);
            rows.extend(host::diagnostics_rows(self));
            rows
        } else if section_uses_behavior(section) {
            behavior::section_rows(self, section)
        } else {
            viewer::section_rows(self, section)
        }
    }

    pub fn settings_search_rows(&self, query: &str) -> Vec<SettingRowSpec> {
        let mut rows = Vec::new();
        for section in self.settings_visible_sections() {
            rows.extend(self.settings_rows_for_section(section));
        }
        search_setting_rows(query, &rows)
    }

    /// Apply one user-originated row change through the owning submodule.
    pub fn apply_setting_change(&mut self, change: SettingChange) -> Vec<Action> {
        if change.section == SettingsSectionId::Notifications {
            notifications::apply_change(self, change)
        } else if matches!(
            change.section,
            SettingsSectionId::HostMetadata
                | SettingsSectionId::HostProviders
                | SettingsSectionId::HostUsage
        ) {
            providers::apply_change(self, change)
        } else if change.section.is_host()
            || change.item_id.as_str().starts_with("diagnostics.host")
        {
            host::apply_change(self, change)
        } else if section_uses_behavior(change.section) {
            behavior::apply_change(self, change)
        } else {
            viewer::apply_change(self, change)
        }
    }

    /// W0 placeholder entry used by the modal key delegate; Worker A replaces
    /// the body in `ui/input/settings.rs`.
    pub fn handle_settings_key_stub(&mut self, key: KeyEvent) {
        if matches!(
            key.code,
            crossterm::event::KeyCode::Esc | crossterm::event::KeyCode::Char(',')
        ) {
            self.close_settings_modal();
        }
    }

    #[allow(dead_code)]
    pub(crate) fn settings_noop(_action: SettingsConfirmAction) {}

    #[allow(dead_code)]
    pub(crate) fn settings_ordering_is_total(left: &Ordering) -> bool {
        matches!(left, Ordering::Less | Ordering::Equal | Ordering::Greater)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::protocol::SelectOption;
    use crate::command_center::{CommandActionKind, CommandCenterItem};
    use crate::settings::{
        SettingChange, SettingControl, SettingItemId, SettingRowSpec, SettingValue,
        SettingsSectionId,
    };
    use crate::state::{ClickKind, InputMode, Modal};
    use crate::ui::input::{handle_key, handle_mouse};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::CONTROL)
    }

    #[test]
    fn comma_opens_settings_in_normal_and_esc_closes() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        assert!(state.modal.is_none());
        handle_key(&mut state, key(KeyCode::Char(',')));
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
        assert_eq!(state.mode, InputMode::Normal);

        handle_key(&mut state, key(KeyCode::Esc));
        assert!(state.modal.is_none());
    }

    #[test]
    fn comma_inside_settings_closes_and_ctrl_comma_toggles() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        handle_key(&mut state, ctrl(KeyCode::Char(',')));
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
        handle_key(&mut state, ctrl(KeyCode::Char(',')));
        assert!(state.modal.is_none());

        handle_key(&mut state, ctrl(KeyCode::Char(',')));
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
        handle_key(&mut state, key(KeyCode::Char(',')));
        assert!(state.modal.is_none());
    }

    #[test]
    fn command_center_open_settings_action_opens_modal() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        let item = CommandCenterItem::Action {
            id: "action:settings".to_owned(),
            kind: CommandActionKind::OpenSettings,
            title: "打开设置（Settings）".to_owned(),
            subtitle: None,
            shortcut: Some(",".to_owned()),
        };
        let actions = state.execute_command_center_item(item);
        assert!(actions.is_empty());
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
    }

    #[test]
    fn visible_sections_include_notifications_and_host_group() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        let sections = state.settings_visible_sections();
        let mut expected = P0_SECTIONS.to_vec();
        expected.extend(HOST_SECTIONS);
        assert_eq!(sections, expected);
        assert!(sections.contains(&SettingsSectionId::Notifications));
        assert!(sections.iter().any(|section| section.is_host()));
        for section in sections {
            if section_uses_behavior(section) {
                assert!(
                    !state.settings_rows_for_section(section).is_empty(),
                    "behavior-owned visible section {section:?} should declare rows"
                );
            }
            let actions = state.apply_setting_change(SettingChange {
                item_id: SettingItemId::from("test.item"),
                section,
                value: SettingValue::Bool(true),
            });
            assert!(actions.is_empty());
        }
        assert!(!state.settings_rows_for_section(SettingsSectionId::HostOverview).is_empty());
        assert!(!state.settings_rows_for_section(SettingsSectionId::HostAgents).is_empty());
    }

    #[test]
    fn row_search_matches_title_description_and_keywords() {
        let make_row = |id: &str,
                        section: SettingsSectionId,
                        title: &str,
                        description: Option<&str>,
                        keywords: &'static [&'static str]| SettingRowSpec {
            id: SettingItemId::from(id),
            section,
            group_title: "通用",
            title: title.to_owned(),
            description: description.map(str::to_owned),
            keywords,
            control: SettingControl::Switch { value: true },
            enabled: true,
            saving: false,
            error: None,
        };
        let rows = vec![
            make_row(
                "general.send_behavior",
                SettingsSectionId::General,
                "默认发送行为",
                Some("运行中按 Enter 的行为"),
                &["send", "steer"],
            ),
            make_row(
                "editor.external_editor",
                SettingsSectionId::Editor,
                "外部编辑器命令",
                None,
                &["editor", "nvim"],
            ),
        ];
        assert!(search_setting_rows("   ", &rows).is_empty());
        let hits = search_setting_rows("发送", &rows);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id.as_str(), "general.send_behavior");
        let hits = search_setting_rows("nvim", &rows);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id.as_str(), "editor.external_editor");
        let hits = search_setting_rows("enter", &rows);
        assert_eq!(hits.len(), 1);
        assert!(search_setting_rows("no-such-setting", &rows).is_empty());
    }

    #[test]
    fn update_user_settings_syncs_runtime_and_writes_when_path_set() {
        let dir = std::env::temp_dir().join(format!(
            "ait-tui-state-settings-test-{}",
            uuid::Uuid::new_v4()
        ));
        let path = dir.join("settings.json");
        let mut state = AppState::new("ws://example.invalid".to_owned());
        // Tests default to no settings path and never write to the real config.
        assert!(state.settings_path.is_none());
        assert_eq!(state.settings, crate::settings::UserSettings::default());
        state.update_user_settings(|settings| {
            settings.general.default_timeline_mode = "conversation".to_owned();
        });
        assert!(!path.exists());

        state.settings_path = Some(path.clone());
        state.update_user_settings(|settings| {
            settings.general.sidebar_group_mode = "project".to_owned();
            settings.general.default_timeline_mode = "conversation".to_owned();
            settings.usage.display_as = "remaining".to_owned();
            settings.usage.pins = Some(vec![crate::usage::UsagePin {
                provider_id: "claude".to_owned(),
                window_id: "5h".to_owned(),
            }]);
        });
        assert_eq!(state.sidebar_group_mode.label(), "Project");
        assert_eq!(
            state.timeline_mode,
            crate::state::timeline::TimelineMode::Conversation
        );
        assert_eq!(state.usage.display_as, crate::usage::UsageDisplayAs::Remaining);
        assert_eq!(
            state.usage.pins,
            Some(vec![crate::usage::UsagePin {
                provider_id: "claude".to_owned(),
                window_id: "5h".to_owned(),
            }])
        );
        assert!(state.settings_save_error.is_none());
        let loaded = crate::settings::load_settings(&path);
        assert_eq!(loaded.settings, state.settings);

        state.init_user_settings_from_path(path.clone());
        assert_eq!(state.settings_path.as_deref(), Some(path.as_path()));
        assert_eq!(state.settings.general.sidebar_group_mode, "project");
        assert_eq!(state.sidebar_group_mode.label(), "Project");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_section_is_listed_and_searchable_in_command_center() {
        let action = crate::command_center::ROOT_ACTIONS
            .iter()
            .find(|spec| spec.id == "action:settings")
            .expect("settings root action");
        assert_eq!(action.kind, CommandActionKind::OpenSettings);
        assert_eq!(action.shortcut, Some(","));
        assert!(action.always_visible);
    }

    #[test]
    fn sidebar_bottom_settings_label_renders_and_click_opens_settings() {
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let mut state = AppState::new("ws://example.invalid".to_owned());
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| crate::ui::draw(frame, &mut state)).unwrap();

        assert_eq!(ClickKind::SidebarSettings.shortcut_hint(), Some(","));
        let rect = state
            .layout
            .sidebar_settings
            .expect("sidebar settings button layout");
        let buffer = terminal.backend().buffer();
        let rendered: String = (rect.x..rect.x + rect.width)
            .map(|x| buffer[(x, rect.y)].symbol())
            .collect();
        assert!(
            rendered.contains(',')
                && rendered.contains('设')
                && rendered.contains('置')
                && rendered.contains(']'),
            "unexpected settings label: {rendered:?}"
        );

        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x + 1,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mut state, click);
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
    }

    #[test]
    fn missing_settings_file_loads_defaults_without_writing() {
        let dir = std::env::temp_dir().join(format!(
            "ait-tui-state-settings-missing-{}",
            uuid::Uuid::new_v4()
        ));
        let path = dir.join("settings.json");
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.init_user_settings_from_path(path.clone());
        assert_eq!(state.settings, crate::settings::UserSettings::default());
        assert_eq!(state.settings_path.as_deref(), Some(path.as_path()));
        assert!(state.settings_save_error.is_none());
        assert!(!path.exists());
    }

    #[test]
    fn save_failure_keeps_memory_change_and_records_error() {
        let dir = std::env::temp_dir().join(format!(
            "ait-tui-state-settings-fail-{}",
            uuid::Uuid::new_v4()
        ));
        // Point settings_path at an existing directory so atomic rename fails.
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.settings_path = Some(dir.clone());
        state.update_user_settings(|settings| {
            settings.general.task_board_sort = "oldest".to_owned();
        });
        assert_eq!(state.settings.general.task_board_sort, "oldest");
        assert!(state.settings_save_error.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_modal_subview_and_confirm_constructors_work() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.open_settings_modal();
        let Some(Modal::Settings(modal)) = state.modal.as_mut() else {
            panic!("settings modal should be open");
        };
        assert_eq!(modal.focus, SettingsPaneFocus::Nav);
        assert_eq!(modal.narrow_view, SettingsNarrowView::Nav);
        assert!(matches!(modal.subview, SettingsSubView::None));
        modal.subview = SettingsSubView::SelectOverlay {
            item_id: SettingItemId::from("appearance.theme"),
            options: vec![SelectOption {
                id: "default".to_owned(),
                label: "默认深色 (default)".to_owned(),
            }],
            selected: 0,
            filter: String::new(),
        };
        modal.subview = SettingsSubView::Confirm {
            action: SettingsConfirmAction::ResetLocalSettings,
            message: "确认重置本地设置？".to_owned(),
            pending: false,
        };
        state.close_settings_modal();
        assert!(state.modal.is_none());
    }
}
