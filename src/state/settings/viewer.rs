//! Settings rows and change handlers for Appearance / Editor / Shortcuts:
//! theme & syntax theme, hover hints, reasoning/tool detail, external editor,
//! file preview defaults, Markdown & Git Diff defaults, and the read-only
//! Shortcuts section sourced from Help.
#![allow(dead_code)]

use crate::file_tab::{external_editor_preview, parse_external_editor_command};
use crate::settings::{
    SelectOption, SettingChange, SettingControl, SettingItemId, SettingRowSpec, SettingValue,
    SettingsSectionId, ToolCallDetailLevel,
};
use crate::state::{Action, AppState, Modal};
use crate::ui::modal::help::all_help_sections;
use crate::ui::theme::{self, SYNTAX_THEMES, ThemeId};

pub const ID_THEME: &str = "appearance.theme";
pub const ID_SYNTAX_THEME: &str = "appearance.syntax_theme";
pub const ID_SHOW_HOVER_HINTS: &str = "appearance.show_hover_hints";
pub const ID_AUTO_EXPAND_REASONING: &str = "appearance.auto_expand_reasoning";
pub const ID_TOOL_CALL_DETAIL_LEVEL: &str = "appearance.tool_call_detail_level";
pub const ID_EXTERNAL_EDITOR: &str = "editor.external_editor";
pub const ID_FILE_DEFAULT_WRAP: &str = "editor.file_default_wrap";
pub const ID_MARKDOWN_DEFAULT_VIEW: &str = "editor.markdown_default_view";
pub const ID_DIFF_COMPARE_MODE: &str = "editor.diff_compare_mode";
pub const ID_DIFF_IGNORE_WHITESPACE: &str = "editor.diff_ignore_whitespace";
pub const ID_DIFF_DEFAULT_WRAP: &str = "editor.diff_default_wrap";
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
    let theme_id = ThemeId::parse(&appearance.theme);
    let no_color = theme::no_color_env();
    let theme_description = if no_color {
        "终端语义色板（默认深色 / 浅色终端 / 终端 16 色 / 高对比度）。已设置 NO_COLOR：当前强制降级为无色并保持只读，移除 NO_COLOR 后可切换"
    } else {
        "终端语义色板（默认深色 / 浅色终端 / 终端 16 色 / 高对比度），立即应用到全部界面并失效 Markdown/Timeline 缓存；设置 NO_COLOR 时强制无色降级"
    };
    let syntax_current = if theme::is_known_syntax_theme(&appearance.syntax_theme) {
        appearance.syntax_theme.as_str()
    } else {
        "Base16OceanDark"
    };
    vec![
        SettingRowSpec {
            id: SettingItemId::from(ID_THEME),
            section: SettingsSectionId::Appearance,
            group_title: "颜色与主题",
            title: "配色主题".to_owned(),
            description: Some(theme_description.to_owned()),
            keywords: &[
                "appearance",
                "theme",
                "color",
                "palette",
                "light",
                "ansi",
                "high-contrast",
                "no_color",
                "主题",
                "配色",
                "浅色",
                "高对比",
            ],
            control: SettingControl::Select {
                value_id: theme_id.as_str().to_owned(),
                value_label: theme_id.label().to_owned(),
                options: ThemeId::ALL
                    .into_iter()
                    .map(|id| select_option(id.as_str(), id.label()))
                    .collect(),
            },
            enabled: !no_color,
            saving: false,
            error: None,
        },
        SettingRowSpec {
            id: SettingItemId::from(ID_SYNTAX_THEME),
            section: SettingsSectionId::Appearance,
            group_title: "颜色与主题",
            title: "代码高亮主题".to_owned(),
            description: Some(
                "文件预览 Tab 的 two-face 语法高亮主题（切换后立即清空渲染缓存并重绘）".to_owned(),
            ),
            keywords: &[
                "appearance",
                "syntax",
                "highlight",
                "theme",
                "two-face",
                "语法",
                "高亮",
                "代码",
            ],
            control: SettingControl::Select {
                value_id: syntax_current.to_owned(),
                value_label: syntax_current.to_owned(),
                options: SYNTAX_THEMES
                    .iter()
                    .map(|(id, label)| select_option(id, label))
                    .collect(),
            },
            enabled: true,
            saving: false,
            error: None,
        },
        SettingRowSpec {
            id: SettingItemId::from(ID_SHOW_HOVER_HINTS),
            section: SettingsSectionId::Appearance,
            group_title: "颜色与主题",
            title: "鼠标悬停快捷键提示".to_owned(),
            description: Some(
                "鼠标悬停在可点击区域时显示浮动 [<键>] 徽标（关闭后仍保留悬停高亮）".to_owned(),
            ),
            keywords: &[
                "appearance",
                "hover",
                "hint",
                "shortcut",
                "tooltip",
                "鼠标",
                "悬停",
                "提示",
                "快捷键",
            ],
            control: SettingControl::Switch {
                value: appearance.show_hover_hints,
            },
            enabled: true,
            saving: false,
            error: None,
        },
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
    let markdown_source = editor.markdown_default_view == "source";
    let markdown_value = if markdown_source {
        "source"
    } else {
        "rendered"
    };
    let markdown_label = if markdown_source {
        "源码 (source)"
    } else {
        "渲染 (rendered)"
    };
    let diff_mode = match editor.diff_compare_mode.as_str() {
        "base" => "base",
        "all" => "all",
        _ => "uncommitted",
    };
    let diff_label = match diff_mode {
        "base" => "对比基线 (base)",
        "all" => "全部 (all)",
        _ => "未提交 (uncommitted)",
    };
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
        SettingRowSpec {
            id: SettingItemId::from(ID_MARKDOWN_DEFAULT_VIEW),
            section: SettingsSectionId::Editor,
            group_title: "文件预览",
            title: "Markdown 默认预览模式".to_owned(),
            description: Some(
                "打开 .md / .markdown / .mdx 文件时默认渲染 Markdown 或显示源码（可在文件 Tab 内按 v 临时切换）"
                    .to_owned(),
            ),
            keywords: &[
                "editor",
                "markdown",
                "preview",
                "view",
                "rendered",
                "source",
                "md",
                "预览",
                "源码",
            ],
            control: SettingControl::Select {
                value_id: markdown_value.to_owned(),
                value_label: markdown_label.to_owned(),
                options: vec![
                    select_option("rendered", "渲染 (rendered)"),
                    select_option("source", "源码 (source)"),
                ],
            },
            enabled: true,
            saving: false,
            error: None,
        },
        SettingRowSpec {
            id: SettingItemId::from(ID_DIFF_COMPARE_MODE),
            section: SettingsSectionId::Editor,
            group_title: "Git Diff",
            title: "Git Diff 默认比较模式".to_owned(),
            description: Some(
                "打开 Git Changes / Diff 弹窗（D）时的默认比较基准（弹窗内可按 m 临时切换）"
                    .to_owned(),
            ),
            keywords: &[
                "editor",
                "git",
                "diff",
                "compare",
                "mode",
                "uncommitted",
                "base",
                "all",
                "比较",
                "差异",
            ],
            control: SettingControl::Select {
                value_id: diff_mode.to_owned(),
                value_label: diff_label.to_owned(),
                options: vec![
                    select_option("uncommitted", "未提交 (uncommitted)"),
                    select_option("base", "对比基线 (base)"),
                    select_option("all", "全部 (all)"),
                ],
            },
            enabled: true,
            saving: false,
            error: None,
        },
        SettingRowSpec {
            id: SettingItemId::from(ID_DIFF_IGNORE_WHITESPACE),
            section: SettingsSectionId::Editor,
            group_title: "Git Diff",
            title: "Git Diff 默认忽略空白".to_owned(),
            description: Some(
                "打开 Git Changes / Diff 弹窗时默认忽略空白变更（弹窗内可按 W 临时切换）"
                    .to_owned(),
            ),
            keywords: &[
                "editor",
                "git",
                "diff",
                "whitespace",
                "ignore",
                "空白",
                "忽略",
            ],
            control: SettingControl::Switch {
                value: editor.diff_ignore_whitespace,
            },
            enabled: true,
            saving: false,
            error: None,
        },
        SettingRowSpec {
            id: SettingItemId::from(ID_DIFF_DEFAULT_WRAP),
            section: SettingsSectionId::Editor,
            group_title: "Git Diff",
            title: "Git Diff 默认软换行".to_owned(),
            description: Some(
                "打开 Git Changes / Diff 弹窗时默认开启软换行（弹窗内可按 w 临时切换）"
                    .to_owned(),
            ),
            keywords: &[
                "editor",
                "git",
                "diff",
                "wrap",
                "soft",
                "换行",
                "折行",
            ],
            control: SettingControl::Switch {
                value: editor.diff_default_wrap,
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
                id: SettingItemId::new(format!("shortcuts.{section_index}.{entry_index}")),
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
        description: Some("在新弹窗中查看全部快捷键分区与终端颜色图例（全局快捷键 ?）".to_owned()),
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

fn invalidate_theme_caches(state: &mut AppState) {
    for view in state.timeline_views.values_mut() {
        view.lines_cache = None;
    }
    for bot in state.bot_tabs.values_mut() {
        bot.markdown_cache = Default::default();
    }
    if let Some(Modal::PermissionDetail(modal)) = state.modal.as_mut() {
        modal.markdown_cache = Default::default();
    }
    state.file_tab_caches.clear();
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
        (SettingsSectionId::Appearance, ID_THEME) => {
            let SettingValue::Select(value) = change.value else {
                invalid_value(state, ID_THEME);
                return Vec::new();
            };
            let id = match value.as_str() {
                "default" => ThemeId::Default,
                "light" => ThemeId::Light,
                "ansi" => ThemeId::Ansi16,
                "high-contrast" => ThemeId::HighContrast,
                _ => {
                    invalid_value(state, ID_THEME);
                    return Vec::new();
                }
            };
            state.update_user_settings(|settings| {
                settings.appearance.theme = id.as_str().to_owned();
            });
            invalidate_theme_caches(state);
        }
        (SettingsSectionId::Appearance, ID_SYNTAX_THEME) => {
            let SettingValue::Select(value) = change.value else {
                invalid_value(state, ID_SYNTAX_THEME);
                return Vec::new();
            };
            if !theme::is_known_syntax_theme(&value) {
                invalid_value(state, ID_SYNTAX_THEME);
                return Vec::new();
            }
            state.update_user_settings(|settings| {
                settings.appearance.syntax_theme = value;
            });
            state.file_tab_caches.clear();
        }
        (SettingsSectionId::Appearance, ID_SHOW_HOVER_HINTS) => {
            let SettingValue::Bool(value) = change.value else {
                invalid_value(state, ID_SHOW_HOVER_HINTS);
                return Vec::new();
            };
            state.update_user_settings(|settings| {
                settings.appearance.show_hover_hints = value;
            });
        }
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
        (SettingsSectionId::Editor, ID_MARKDOWN_DEFAULT_VIEW) => {
            let SettingValue::Select(value) = change.value else {
                invalid_value(state, ID_MARKDOWN_DEFAULT_VIEW);
                return Vec::new();
            };
            if !matches!(value.as_str(), "rendered" | "source") {
                invalid_value(state, ID_MARKDOWN_DEFAULT_VIEW);
                return Vec::new();
            }
            state.update_user_settings(|settings| {
                settings.editor.markdown_default_view = value;
            });
        }
        (SettingsSectionId::Editor, ID_DIFF_COMPARE_MODE) => {
            let SettingValue::Select(value) = change.value else {
                invalid_value(state, ID_DIFF_COMPARE_MODE);
                return Vec::new();
            };
            if !matches!(value.as_str(), "uncommitted" | "base" | "all") {
                invalid_value(state, ID_DIFF_COMPARE_MODE);
                return Vec::new();
            }
            state.update_user_settings(|settings| {
                settings.editor.diff_compare_mode = value;
            });
        }
        (SettingsSectionId::Editor, ID_DIFF_IGNORE_WHITESPACE) => {
            let SettingValue::Bool(value) = change.value else {
                invalid_value(state, ID_DIFF_IGNORE_WHITESPACE);
                return Vec::new();
            };
            state.update_user_settings(|settings| {
                settings.editor.diff_ignore_whitespace = value;
            });
        }
        (SettingsSectionId::Editor, ID_DIFF_DEFAULT_WRAP) => {
            let SettingValue::Bool(value) = change.value else {
                invalid_value(state, ID_DIFF_DEFAULT_WRAP);
                return Vec::new();
            };
            state.update_user_settings(|settings| {
                settings.editor.diff_default_wrap = value;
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
    use crate::client::protocol::{AgentSnapshot, TimelineEntry, Workspace};
    use crate::settings::{AppearanceSettings, UserSettings};
    use crate::state::timeline::{Timeline, TimelineMode, entry_is_expanded};
    use crate::state::{ClickKind, ConnectionStatus, FileViewMode, Focus};
    use crate::ui::theme::{Theme, ThemeId};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::layout::Position;
    use ratatui::style::Color;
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
        assert_eq!(appearance.len(), 5);
        let theme = row(&appearance, ID_THEME);
        let SettingControl::Select {
            value_id, options, ..
        } = &theme.control
        else {
            panic!("theme should be a select");
        };
        assert_eq!(value_id, "default");
        assert_eq!(options.len(), 4);
        let syntax = row(&appearance, ID_SYNTAX_THEME);
        let SettingControl::Select {
            value_id, options, ..
        } = &syntax.control
        else {
            panic!("syntax theme should be a select");
        };
        assert_eq!(value_id, "Base16OceanDark");
        assert_eq!(options.len(), 7);
        let hover = row(&appearance, ID_SHOW_HOVER_HINTS);
        assert!(matches!(
            hover.control,
            SettingControl::Switch { value: true }
        ));
        let reasoning = row(&appearance, ID_AUTO_EXPAND_REASONING);
        assert!(matches!(
            reasoning.control,
            SettingControl::Switch { value: false }
        ));
        let detail = row(&appearance, ID_TOOL_CALL_DETAIL_LEVEL);
        let SettingControl::Select {
            value_id, options, ..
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
        let md_view = row(&editor, ID_MARKDOWN_DEFAULT_VIEW);
        let SettingControl::Select {
            value_id, options, ..
        } = &md_view.control
        else {
            panic!("markdown default view should be a select");
        };
        assert_eq!(value_id, "rendered");
        assert_eq!(options.len(), 2);
        let diff_mode = row(&editor, ID_DIFF_COMPARE_MODE);
        let SettingControl::Select {
            value_id, options, ..
        } = &diff_mode.control
        else {
            panic!("diff compare mode should be a select");
        };
        assert_eq!(value_id, "uncommitted");
        assert_eq!(options.len(), 3);
        assert!(matches!(
            row(&editor, ID_DIFF_IGNORE_WHITESPACE).control,
            SettingControl::Switch { value: false }
        ));
        assert!(matches!(
            row(&editor, ID_DIFF_DEFAULT_WRAP).control,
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
        state.view_mut("a1").selected_entry = Some(1);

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
    fn colored_theme_state() -> AppState {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.21".to_owned(),
        };
        state.workspaces.push(Workspace {
            id: "ws1".to_owned(),
            name: "demo".to_owned(),
            title: Some("demo".to_owned()),
            workspace_directory: "/repo".to_owned(),
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            workspace_id: Some("ws1".to_owned()),
            provider: "codex".to_owned(),
            model: Some("gpt-5".to_owned()),
            status: "idle".to_owned(),
            title: Some("one".to_owned()),
            cwd: "/repo".to_owned(),
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "a2".to_owned(),
            workspace_id: Some("ws1".to_owned()),
            provider: "codex".to_owned(),
            status: "idle".to_owned(),
            title: Some("two".to_owned()),
            cwd: "/repo".to_owned(),
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("ws1".to_owned());
        state.selected_agent = Some("a1".to_owned());
        state.focus = Focus::Timeline;
        state.timelines.insert(
            "a1".to_owned(),
            Timeline {
                entries: vec![
                    entry(
                        1,
                        json!({"type": "user_message", "text": "hello **theme**"}),
                    ),
                    entry(
                        2,
                        json!({"type": "assistant_message", "text": "# Head\n\n`code`"}),
                    ),
                ],
                ..Default::default()
            },
        );
        state
    }

    fn draw_text(state: &mut AppState, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::ui::draw(frame, state))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..height {
            for x in 0..width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn draw_cells(state: &mut AppState, width: u16, height: u16) -> Vec<(Color, Color)> {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::ui::draw(frame, state))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| (cell.fg, cell.bg))
            .collect()
    }

    #[test]
    fn p1_theme_editor_settings_apply_invalidate_caches_and_persist() {
        let dir = std::env::temp_dir().join(format!(
            "ait-tui-viewer-p1-settings-test-{}",
            uuid::Uuid::new_v4()
        ));
        let path = dir.join("settings.json");
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.settings_path = Some(path.clone());

        let timeline = sample_timeline();
        let mut view = crate::state::TimelineView::default();
        let _ = render_timeline_text(&timeline, &mut view, &AppearanceSettings::default());
        assert!(view.lines_cache.is_some());
        view.expanded.insert("seq:2".to_owned());
        state.timeline_views.insert("a1".to_owned(), view);

        state.apply_setting_change(change(
            SettingsSectionId::Appearance,
            ID_THEME,
            SettingValue::Select("light".to_owned()),
        ));
        assert_eq!(state.settings.appearance.theme, "light");
        let view = state.timeline_views.get("a1").unwrap();
        assert!(
            view.lines_cache.is_none(),
            "theme switch must invalidate timeline cache"
        );
        assert!(
            view.expanded.contains("seq:2"),
            "theme switch keeps expansion state"
        );

        state.apply_setting_change(change(
            SettingsSectionId::Appearance,
            ID_THEME,
            SettingValue::Select("bogus".to_owned()),
        ));
        assert_eq!(state.settings.appearance.theme, "light");
        assert!(state.status_message.contains("无效的设置值"));

        state.apply_setting_change(change(
            SettingsSectionId::Appearance,
            ID_SYNTAX_THEME,
            SettingValue::Select("BogusTheme".to_owned()),
        ));
        assert_eq!(state.settings.appearance.syntax_theme, "Base16OceanDark");
        state.apply_setting_change(change(
            SettingsSectionId::Appearance,
            ID_SYNTAX_THEME,
            SettingValue::Select("SolarizedLight".to_owned()),
        ));
        assert_eq!(state.settings.appearance.syntax_theme, "SolarizedLight");

        state.apply_setting_change(change(
            SettingsSectionId::Appearance,
            ID_SHOW_HOVER_HINTS,
            SettingValue::Bool(false),
        ));
        assert!(!state.settings.appearance.show_hover_hints);

        state.apply_setting_change(change(
            SettingsSectionId::Editor,
            ID_MARKDOWN_DEFAULT_VIEW,
            SettingValue::Select("source".to_owned()),
        ));
        assert_eq!(state.settings.editor.markdown_default_view, "source");
        state.apply_setting_change(change(
            SettingsSectionId::Editor,
            ID_MARKDOWN_DEFAULT_VIEW,
            SettingValue::Select("bogus".to_owned()),
        ));
        assert_eq!(state.settings.editor.markdown_default_view, "source");

        state.apply_setting_change(change(
            SettingsSectionId::Editor,
            ID_DIFF_COMPARE_MODE,
            SettingValue::Select("all".to_owned()),
        ));
        assert_eq!(state.settings.editor.diff_compare_mode, "all");
        state.apply_setting_change(change(
            SettingsSectionId::Editor,
            ID_DIFF_IGNORE_WHITESPACE,
            SettingValue::Bool(true),
        ));
        assert!(state.settings.editor.diff_ignore_whitespace);
        state.apply_setting_change(change(
            SettingsSectionId::Editor,
            ID_DIFF_DEFAULT_WRAP,
            SettingValue::Bool(true),
        ));
        assert!(state.settings.editor.diff_default_wrap);

        let loaded = crate::settings::load_settings(&path);
        assert_eq!(loaded.settings, state.settings);
        let mut restored = AppState::new("ws://example.invalid".to_owned());
        restored.init_user_settings_from_path(path);
        assert_eq!(restored.settings, state.settings);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn markdown_default_view_applies_to_new_file_tabs() {
        let mut source = AppState::new("ws://example.invalid".to_owned());
        source.settings.editor.markdown_default_view = "source".to_owned();
        let _ = source.open_file_tab(
            "ws1".to_owned(),
            String::new(),
            "/repo".to_owned(),
            "README.md".to_owned(),
        );
        assert_eq!(
            source.active_file_tab().unwrap().view_mode,
            FileViewMode::Source
        );

        let mut rendered = AppState::new("ws://example.invalid".to_owned());
        let _ = rendered.open_file_tab(
            "ws1".to_owned(),
            String::new(),
            "/repo".to_owned(),
            "README.md".to_owned(),
        );
        assert_eq!(
            rendered.active_file_tab().unwrap().view_mode,
            FileViewMode::RenderedMarkdown
        );

        let mut code = AppState::new("ws://example.invalid".to_owned());
        code.settings.editor.markdown_default_view = "source".to_owned();
        let _ = code.open_file_tab(
            "ws1".to_owned(),
            String::new(),
            "/repo".to_owned(),
            "src/lib.rs".to_owned(),
        );
        assert_eq!(
            code.active_file_tab().unwrap().view_mode,
            FileViewMode::Source
        );
    }

    #[test]
    fn theme_palettes_render_into_ui_and_no_color_is_monochrome() {
        let mut state = colored_theme_state();
        for id in ThemeId::ALL {
            state.settings.appearance.theme = id.as_str().to_owned();
            let palette = Theme::resolve(id, false);
            let cells = draw_cells(&mut state, 110, 32);
            assert!(
                cells.iter().any(|(fg, _)| *fg == palette.accent),
                "{id:?} accent color was not rendered"
            );
            assert!(
                cells.iter().any(|(_, bg)| *bg == palette.tab_inactive_bg),
                "{id:?} inactive tab background was not rendered"
            );
            assert!(
                cells
                    .iter()
                    .any(|(fg, bg)| *fg == palette.on_selected && *bg == palette.selected_bg),
                "{id:?} selected list row tokens were not rendered"
            );
        }

        let timeline = sample_timeline();
        let appearance = AppearanceSettings::default();
        let mut view = crate::state::TimelineView::default();
        let no_color = Theme::resolve(ThemeId::Default, true);
        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        crate::ui::theme::with_active_theme(no_color, || {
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
                        Some(&timeline),
                        TimelineMode::All,
                        &appearance,
                        &mut view,
                        false,
                        false,
                        false,
                        0,
                        None,
                        "",
                    );
                })
                .unwrap();
        });
        let cells: Vec<(Color, Color)> = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| (cell.fg, cell.bg))
            .collect();
        assert!(
            cells
                .iter()
                .all(|(fg, bg)| *fg == Color::Reset && *bg == Color::Reset),
            "NO_COLOR rendering must not emit any foreground/background color"
        );
    }

    #[test]
    fn hover_shortcut_badge_respects_show_hover_hints() {
        let mut state = colored_theme_state();
        let _ = draw_text(&mut state, 110, 32);
        let settings_button = state.layout.sidebar_settings.expect("settings button");
        state.hover_pos = Some(Position::new(
            settings_button.x + settings_button.width / 2,
            settings_button.y,
        ));
        state.refresh_hover_target();
        assert_eq!(state.hover_target, Some(ClickKind::SidebarSettings));

        state.settings.appearance.show_hover_hints = true;
        let shown = draw_text(&mut state, 110, 32);
        assert!(
            shown.contains("[,]"),
            "hover shortcut badge missing: {shown}"
        );

        state.hover_pos = Some(Position::new(
            settings_button.x + settings_button.width / 2,
            settings_button.y,
        ));
        state.settings.appearance.show_hover_hints = false;
        let hidden = draw_text(&mut state, 110, 32);
        assert!(
            !hidden.contains("[,]"),
            "hover shortcut badge should be hidden when disabled: {hidden}"
        );
    }
}
