//! Settings rows and change handlers owned by Worker C:
//! Appearance (reasoning/tool detail), Editor & Viewer (external editor,
//! default soft wrap), and the read-only Shortcuts section sourced from Help.
#![allow(dead_code)]

use crate::file_tab::{
    external_editor_preview, parse_external_editor_command,
};
use crate::settings::{
    SelectOption, SettingChange, SettingControl, SettingItemId, SettingRowSpec, SettingValue,
    SettingsSectionId, ToolCallDetailLevel,
};
use crate::state::{Action, AppState, Modal};
use crate::ui::modal::help::all_help_sections;

pub const ID_AUTO_EXPAND_REASONING: &str = "appearance.auto_expand_reasoning";
pub const ID_TOOL_CALL_DETAIL_LEVEL: &str = "appearance.tool_call_detail_level";
pub const ID_EXTERNAL_EDITOR: &str = "editor.external_editor";
pub const ID_FILE_DEFAULT_WRAP: &str = "editor.file_default_wrap";
pub const ID_OPEN_HELP: &str = "shortcuts.open_help";

fn select_option(id: &str, label: &str) -> SelectOption {
    SelectOption {
        id: id.to_owned(),
        label: label.to_owned(),
    }
}

fn appearance_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let appearance = &state.settings.appearance;
    let detail = appearance.tool_call_detail_level;
    let detail_id = detail.as_str();
    let detail_label = match detail {
        ToolCallDetailLevel::Overview => "摘要 (overview)",
        ToolCallDetailLevel::Detailed => "完整详情 (detailed)",
    };
    vec![
        SettingRowSpec {
            id: SettingItemId::from(ID_AUTO_EXPAND_REASONING),
            section: SettingsSectionId::Appearance,
            group_title: "思考与工具详情",
            title: "始终展开思考过程".to_owned(),
            description: Some(
                "Timeline 中的 Thinking 条目默认展开全文，而非固定截断摘要（仍可按 Enter 单条折叠）"
                    .to_owned(),
            ),
            keywords: &[
                "appearance",
                "reasoning",
                "thinking",
                "expand",
                "思考",
                "展开",
            ],
            control: SettingControl::Switch {
                value: appearance.auto_expand_reasoning,
            },
            enabled: true,
            saving: false,
            error: None,
        },
        SettingRowSpec {
            id: SettingItemId::from(ID_TOOL_CALL_DETAIL_LEVEL),
            section: SettingsSectionId::Appearance,
            group_title: "思考与工具详情",
            title: "工具调用默认详情".to_owned(),
            description: Some(
                "Timeline 工具调用条目默认折叠为摘要，或展开完整命令与输出详情（仍可按 Enter 单条切换）"
                    .to_owned(),
            ),
            keywords: &[
                "appearance",
                "tool",
                "call",
                "detail",
                "tool_call",
                "工具",
                "详情",
            ],
            control: SettingControl::Select {
                value_id: detail_id.to_owned(),
                value_label: detail_label.to_owned(),
                options: vec![
                    select_option("overview", "摘要 (overview)"),
                    select_option("detailed", "完整详情 (detailed)"),
                ],
            },
            enabled: true,
            saving: false,
            error: None,
        },
    ]
}

fn editor_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let editor = &state.settings.editor;
    vec![
        SettingRowSpec {
            id: SettingItemId::from(ID_EXTERNAL_EDITOR),
            section: SettingsSectionId::Editor,
            group_title: "外部编辑器",
            title: "外部编辑器命令".to_owned(),
            description: Some(
                "文件预览按 e 调用的外部编辑器命令（支持带参数，如 nvim -u NONE）；留空则沿用 $VISUAL → $EDITOR → nvim → vim → vi"
                    .to_owned(),
            ),
            keywords: &[
                "editor",
                "external",
                "nvim",
                "vim",
                "visual",
                "外部",
                "编辑器",
            ],
            control: SettingControl::Text {
                value: editor.external_editor.clone(),
                placeholder: "自动检测（$VISUAL / $EDITOR / nvim / vim / vi）".to_owned(),
                preview: Some(external_editor_preview(&editor.external_editor)),
            },
            enabled: true,
            saving: false,
            error: None,
        },
        SettingRowSpec {
            id: SettingItemId::from(ID_FILE_DEFAULT_WRAP),
            section: SettingsSectionId::Editor,
            group_title: "文件预览",
            title: "文件预览默认软换行".to_owned(),
            description: Some(
                "新打开文件预览 Tab 的默认软换行状态（可在文件 Tab 内按 w 临时切换）".to_owned(),
            ),
            keywords: &[
                "editor",
                "file",
                "wrap",
                "soft",
                "preview",
                "文件",
                "预览",
                "换行",
            ],
            control: SettingControl::Switch {
                value: editor.file_default_wrap,
            },
            enabled: true,
            saving: false,
            error: None,
        },
    ]
}

fn shortcut_rows() -> Vec<SettingRowSpec> {
    let mut rows = Vec::new();
    for (section_index, section) in all_help_sections().iter().enumerate() {
        for (entry_index, (key, description)) in section.entries.iter().enumerate() {
            rows.push(SettingRowSpec {
                id: SettingItemId::new(format!(
                    "shortcuts.{section_index}.{entry_index}"
                )),
                section: SettingsSectionId::Shortcuts,
                group_title: section.title,
                title: (*key).to_owned(),
                description: Some((*description).to_owned()),
                keywords: &[],
                control: SettingControl::ReadOnly {
                    value: String::new(),
                },
                enabled: true,
                saving: false,
                error: None,
            });
        }
    }
    rows.push(SettingRowSpec {
        id: SettingItemId::from(ID_OPEN_HELP),
        section: SettingsSectionId::Shortcuts,
        group_title: "完整帮助",
        title: "打开完整帮助与颜色图例".to_owned(),
        description: Some(
            "在新弹窗中查看全部快捷键分区与终端颜色图例（全局快捷键 ?）".to_owned(),
        ),
        keywords: &["help", "?", "快捷键", "帮助", "颜色图例"],
        control: SettingControl::Action {
            button_label: "? 打开帮助".to_owned(),
            destructive: false,
        },
        enabled: true,
        saving: false,
        error: None,
    });
    rows
}

pub fn section_rows(state: &AppState, section: SettingsSectionId) -> Vec<SettingRowSpec> {
    match section {
        SettingsSectionId::Appearance => appearance_rows(state),
        SettingsSectionId::Editor => editor_rows(state),
        SettingsSectionId::Shortcuts => shortcut_rows(),
        _ => Vec::new(),
    }
}

fn invalid_value(state: &mut AppState, item: &str) {
    state.status_message = format!("无效的设置值：{item}");
}

fn invalidate_timeline_views(state: &mut AppState) {
    for view in state.timeline_views.values_mut() {
        view.expanded.clear();
        view.lines_cache = None;
    }
}

fn validate_external_editor(raw: &str) -> Result<String, String> {
    if raw.chars().any(char::is_control) {
        return Err("不能包含换行或控制字符".to_owned());
    }
    let trimmed = raw.trim();
    if !trimmed.is_empty() && parse_external_editor_command(trimmed).is_none() {
        return Err("命令格式无效".to_owned());
    }
    Ok(trimmed.to_owned())
}

pub fn apply_change(state: &mut AppState, change: SettingChange) -> Vec<Action> {
    match (change.section, change.item_id.as_str()) {
        (SettingsSectionId::Appearance, ID_AUTO_EXPAND_REASONING) => {
            let SettingValue::Bool(value) = change.value else {
                invalid_value(state, ID_AUTO_EXPAND_REASONING);
                return Vec::new();
            };
            state.update_user_settings(|settings| {
                settings.appearance.auto_expand_reasoning = value;
            });
            invalidate_timeline_views(state);
        }
        (SettingsSectionId::Appearance, ID_TOOL_CALL_DETAIL_LEVEL) => {
            let SettingValue::Select(value) = change.value else {
                invalid_value(state, ID_TOOL_CALL_DETAIL_LEVEL);
                return Vec::new();
            };
            let level = match value.as_str() {
                "overview" => ToolCallDetailLevel::Overview,
                "detailed" => ToolCallDetailLevel::Detailed,
                _ => {
                    invalid_value(state, ID_TOOL_CALL_DETAIL_LEVEL);
                    return Vec::new();
                }
            };
            state.update_user_settings(|settings| {
                settings.appearance.tool_call_detail_level = level;
            });
            invalidate_timeline_views(state);
        }
        (SettingsSectionId::Editor, ID_EXTERNAL_EDITOR) => {
            let SettingValue::Text(raw) = change.value else {
                invalid_value(state, ID_EXTERNAL_EDITOR);
                return Vec::new();
            };
            let value = match validate_external_editor(&raw) {
                Ok(value) => value,
                Err(reason) => {
                    state.status_message = format!("外部编辑器命令无效：{reason}");
                    return Vec::new();
                }
            };
            state.update_user_settings(|settings| {
                settings.editor.external_editor = value;
            });
        }
        (SettingsSectionId::Editor, ID_FILE_DEFAULT_WRAP) => {
            let SettingValue::Bool(value) = change.value else {
                invalid_value(state, ID_FILE_DEFAULT_WRAP);
                return Vec::new();
            };
            state.update_user_settings(|settings| {
                settings.editor.file_default_wrap = value;
            });
        }
        (SettingsSectionId::Shortcuts, ID_OPEN_HELP) => {
            if !matches!(change.value, SettingValue::Action) {
                invalid_value(state, ID_OPEN_HELP);
                return Vec::new();
            }
            state.modal = Some(Modal::Help);
            state.help_scroll = 0;
            state.help_page_rows = 0;
        }
        _ => {}
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::protocol::{AgentSnapshot, TimelineEntry};
    use crate::settings::{AppearanceSettings, UserSettings};
    use crate::state::timeline::{Timeline, TimelineMode, entry_is_expanded};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use serde_json::json;

    fn row<'a>(rows: &'a [SettingRowSpec], id: &str) -> &'a SettingRowSpec {
        rows.iter()
            .find(|row| row.id.as_str() == id)
            .unwrap_or_else(|| panic!("missing row {id}"))
    }

    fn change(section: SettingsSectionId, id: &str, value: SettingValue) -> SettingChange {
        SettingChange {
            item_id: SettingItemId::from(id),
            section,
            value,
        }
    }

    #[test]
    fn rows_expose_appearance_editor_and_readonly_shortcuts() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.settings = UserSettings::default();

        let appearance = section_rows(&state, SettingsSectionId::Appearance);
        assert_eq!(appearance.len(), 2);
        let reasoning = row(&appearance, ID_AUTO_EXPAND_REASONING);
        assert!(matches!(
            reasoning.control,
            SettingControl::Switch { value: false }
        ));
        let detail = row(&appearance, ID_TOOL_CALL_DETAIL_LEVEL);
        let SettingControl::Select {
            value_id,
            options,
            ..
        } = &detail.control
        else {
            panic!("tool detail should be a select");
        };
        assert_eq!(value_id, "overview");
        assert_eq!(options.len(), 2);

        let editor = section_rows(&state, SettingsSectionId::Editor);
        let external = row(&editor, ID_EXTERNAL_EDITOR);
        let SettingControl::Text { preview, .. } = &external.control else {
            panic!("external editor should be text");
        };
        assert!(
            preview
                .as_deref()
                .is_some_and(|preview| preview.starts_with("当前生效:"))
        );
        let wrap = row(&editor, ID_FILE_DEFAULT_WRAP);
        assert!(matches!(
            wrap.control,
            SettingControl::Switch { value: false }
        ));

        let shortcuts = section_rows(&state, SettingsSectionId::Shortcuts);
        let help_sections = all_help_sections();
        let help_entries: usize = help_sections.iter().map(|s| s.entries.len()).sum();
        assert_eq!(shortcuts.len(), help_entries + 1);
        let mut ids = std::collections::HashSet::new();
        for row in &shortcuts {
            assert!(ids.insert(row.id.clone()), "duplicate id {}", row.id);
        }
        for section in &help_sections {
            for (key, desc) in section.entries {
                assert!(
                    shortcuts.iter().any(|row| row.group_title == section.title
                        && row.title == *key
                        && row.description.as_deref() == Some(*desc)),
                    "missing help row {key} / {desc}"
                );
            }
        }
        let help_action = shortcuts.last().unwrap();
        assert_eq!(help_action.id.as_str(), ID_OPEN_HELP);
        assert!(matches!(
            help_action.control,
            SettingControl::Action {
                destructive: false,
                ..
            }
        ));
        assert!(
            !state
                .settings_search_rows("Ctrl+Q")
                .iter()
                .all(|row| row.section != SettingsSectionId::Shortcuts)
        );
        assert!(
            state
                .settings_search_rows("展开思考")
                .iter()
                .any(|row| row.id.as_str() == ID_AUTO_EXPAND_REASONING)
        );
    }

    #[test]
    fn apply_change_updates_settings_validation_and_shortcuts_action() {
        let dir = std::env::temp_dir().join(format!(
            "ait-tui-viewer-settings-test-{}",
            uuid::Uuid::new_v4()
        ));
        let path = dir.join("settings.json");
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.settings_path = Some(path.clone());

        let mut view = crate::state::TimelineView::default();
        view.expanded.insert("seq:1".to_owned());
        state.timeline_views.insert("a1".to_owned(), view);

        state.apply_setting_change(change(
            SettingsSectionId::Appearance,
            ID_AUTO_EXPAND_REASONING,
            SettingValue::Bool(true),
        ));
        assert!(state.settings.appearance.auto_expand_reasoning);
        let stored = state.timeline_views.get("a1").unwrap();
        assert!(stored.expanded.is_empty());
        assert!(stored.lines_cache.is_none());

        state.apply_setting_change(change(
            SettingsSectionId::Appearance,
            ID_TOOL_CALL_DETAIL_LEVEL,
            SettingValue::Select("detailed".to_owned()),
        ));
        assert_eq!(
            state.settings.appearance.tool_call_detail_level,
            ToolCallDetailLevel::Detailed
        );

        // Invalid select value is rejected without touching settings.
        state.settings.appearance.tool_call_detail_level = ToolCallDetailLevel::Overview;
        state.apply_setting_change(change(
            SettingsSectionId::Appearance,
            ID_TOOL_CALL_DETAIL_LEVEL,
            SettingValue::Select("bogus".to_owned()),
        ));
        assert_eq!(
            state.settings.appearance.tool_call_detail_level,
            ToolCallDetailLevel::Overview
        );
        assert!(state.status_message.contains("无效的设置值"));

        state.apply_setting_change(change(
            SettingsSectionId::Editor,
            ID_EXTERNAL_EDITOR,
            SettingValue::Text("  nvim -u NONE  ".to_owned()),
        ));
        assert_eq!(state.settings.editor.external_editor, "nvim -u NONE");
        state.apply_setting_change(change(
            SettingsSectionId::Editor,
            ID_FILE_DEFAULT_WRAP,
            SettingValue::Bool(true),
        ));
        assert!(state.settings.editor.file_default_wrap);

        // Control characters and wrong value kinds are rejected.
        state.apply_setting_change(change(
            SettingsSectionId::Editor,
            ID_EXTERNAL_EDITOR,
            SettingValue::Text("nvim\n--bad".to_owned()),
        ));
        assert_eq!(state.settings.editor.external_editor, "nvim -u NONE");
        assert!(state.status_message.contains("外部编辑器命令无效"));
        state.apply_setting_change(change(
            SettingsSectionId::Editor,
            ID_FILE_DEFAULT_WRAP,
            SettingValue::Text("yes".to_owned()),
        ));
        assert!(state.settings.editor.file_default_wrap);

        // Persisted value round-trips from disk.
        let loaded = crate::settings::load_settings(&path);
        assert_eq!(loaded.settings, state.settings);

        // Shortcut action opens the Help modal.
        state.modal = Some(Modal::Settings(Box::default()));
        state.help_scroll = 9;
        state.apply_setting_change(change(
            SettingsSectionId::Shortcuts,
            ID_OPEN_HELP,
            SettingValue::Action,
        ));
        assert!(matches!(state.modal, Some(Modal::Help)));
        assert_eq!(state.help_scroll, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn entry(seq: u64, item: serde_json::Value) -> TimelineEntry {
        TimelineEntry {
            provider: "codex".to_owned(),
            item,
            timestamp: format!("t{seq}"),
            turn_id: Some("turn".to_owned()),
            seq_start: seq,
            seq_end: seq,
        }
    }

    fn sample_timeline() -> Timeline {
        Timeline {
            entries: vec![
                entry(1, json!({"type": "user_message", "text": "hi"})),
                entry(
                    2,
                    json!({
                        "type": "reasoning",
                        "text": format!("START {} TAIL_REASONING_MARKER", "x".repeat(300))
                    }),
                ),
                entry(
                    3,
                    json!({
                        "type": "tool_call",
                        "callId": "call-1",
                        "name": "bash",
                        "status": "completed",
                        "detail": {
                            "type": "shell",
                            "command": "cargo test",
                            "output": "TOOL_DETAIL_MARKER"
                        }
                    }),
                ),
            ],
            ..Default::default()
        }
    }

    fn render_timeline_text(
        timeline: &Timeline,
        view: &mut crate::state::TimelineView,
        appearance: &AppearanceSettings,
    ) -> String {
        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        let agent = AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            status: "idle".to_owned(),
            ..Default::default()
        };
        terminal
            .draw(|frame| {
                crate::ui::timeline::render_timeline(
                    frame,
                    frame.area(),
                    Some(&agent),
                    Some(timeline),
                    TimelineMode::All,
                    appearance,
                    view,
                    false,
                    false,
                    false,
                    0,
                    None,
                    "",
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..30 {
            for x in 0..100 {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn appearance_preferences_change_timeline_rendering_and_cache() {
        let timeline = sample_timeline();

        let mut defaults = AppearanceSettings::default();
        let mut view = crate::state::TimelineView::default();
        let collapsed = render_timeline_text(&timeline, &mut view, &defaults);
        assert!(!collapsed.contains("TAIL_REASONING_MARKER"));
        assert!(!collapsed.contains("TOOL_DETAIL_MARKER"));
        assert!(collapsed.contains("▸ [Thinking]"));
        let generation = view.lines_cache.as_ref().unwrap().generation;
        let _ = render_timeline_text(&timeline, &mut view, &defaults);
        assert_eq!(
            view.lines_cache.as_ref().unwrap().generation,
            generation,
            "same appearance should reuse the rendered line cache"
        );

        defaults.auto_expand_reasoning = true;
        let expanded_reasoning = render_timeline_text(&timeline, &mut view, &defaults);
        assert!(expanded_reasoning.contains("TAIL_REASONING_MARKER"));
        assert!(expanded_reasoning.contains("▾ [Thinking]"));
        assert!(!expanded_reasoning.contains("TOOL_DETAIL_MARKER"));
        assert!(view.lines_cache.as_ref().unwrap().generation > generation);

        defaults.tool_call_detail_level = ToolCallDetailLevel::Detailed;
        let detailed_tool = render_timeline_text(&timeline, &mut view, &defaults);
        assert!(detailed_tool.contains("TOOL_DETAIL_MARKER"));
    }

    #[test]
    fn settings_apply_invalidates_cached_timeline_lines() {
        let timeline = sample_timeline();
        let appearance = AppearanceSettings::default();
        let mut view = crate::state::TimelineView::default();
        let _ = render_timeline_text(&timeline, &mut view, &appearance);
        assert!(view.lines_cache.is_some());
        view.expanded.insert("seq:2".to_owned());

        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.timeline_views.insert("a1".to_owned(), view);
        state.apply_setting_change(change(
            SettingsSectionId::Appearance,
            ID_TOOL_CALL_DETAIL_LEVEL,
            SettingValue::Select("detailed".to_owned()),
        ));
        let view = state.timeline_views.get("a1").unwrap();
        assert!(view.lines_cache.is_none());
        assert!(view.expanded.is_empty());
    }

    #[test]
    fn reasoning_entries_expand_collapse_with_enter_and_space() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            status: "idle".to_owned(),
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        state.timelines.insert("a1".to_owned(), sample_timeline());
        state.focus = crate::state::Focus::Timeline;
        state.mode = crate::state::InputMode::Normal;
        state
            .view_mut("a1")
            .selected_entry = Some(1);

        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Enter));
        let reasoning = state.timelines.get("a1").unwrap().entries[1].clone();
        let view = state.timeline_views.get("a1").unwrap();
        assert!(view.expanded.contains(&reasoning.entry_key()));
        assert!(entry_is_expanded(
            &reasoning,
            false,
            ToolCallDetailLevel::Overview,
            &view.expanded
        ));
        let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Char(' ')));
        let view = state.timeline_views.get("a1").unwrap();
        assert!(!view.expanded.contains(&reasoning.entry_key()));

        // With auto-expand enabled, an empty toggle set means expanded and
        // Enter records an explicit collapse.
        let view = state.timeline_views.get("a1").unwrap();
        assert!(entry_is_expanded(
            &reasoning,
            true,
            ToolCallDetailLevel::Overview,
            &view.expanded
        ));
        let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Enter));
        let view = state.timeline_views.get("a1").unwrap();
        assert!(!entry_is_expanded(
            &reasoning,
            true,
            ToolCallDetailLevel::Overview,
            &view.expanded
        ));
    }
}
