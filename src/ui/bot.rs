use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::bot::{BotAgentFeatureValue, BotPermissions, BotTurn, MAX_BOT_AGENT_CONFIGS};
use crate::client::protocol::ProviderFeatureKind;
use crate::state::{
    AppState, BotAgentConfigField, BotEditorField, BotPane, ClickKind, Focus, ModalLayout,
};
use crate::ui::apply_line_hover_bg;
use crate::ui::composer::{cursor_line_spans, display_width};
use crate::ui::markdown::{MarkdownCache, render_with_prefix};
use crate::ui::sidebar::fit_text;
use crate::ui::timeline::{
    ConversationAction, render_conversation_frame, role_header_line, wrap_text,
};

fn bot_title(view: BotPane, editing: bool, workspace: &str) -> String {
    let section = match view {
        BotPane::Chat => "Bot",
        BotPane::Setup if editing => "编辑模型",
        BotPane::Setup => "设置 Bot",
        BotPane::Settings => "设置",
        BotPane::AgentConfigEdit if editing => "编辑可启动的 Agent",
        BotPane::AgentConfigEdit => "添加可启动的 Agent",
        BotPane::ConfirmRemove => "移除 Bot",
        BotPane::ConfirmReset => "重置对话",
        BotPane::MemoryEdit => "记忆",
    };
    if workspace.trim().is_empty() {
        format!(" Bot · {section} ")
    } else {
        format!(" Bot · {workspace} · {section} ")
    }
}

fn hints_for(view: BotPane, pending: bool) -> Vec<&'static str> {
    match view {
        // Chat renders through the shared Agent Tab layout (shared composer),
        // so it has no Bot-only hint block here.
        BotPane::Chat => Vec::new(),
        BotPane::Settings if pending => vec!["正在提交，请稍候…"],
        BotPane::Settings => vec![
            "e 改模型  m 编辑记忆  a 添加Agent  [/] 选Agent  Enter/E 编  x 删",
            "Space 暂停/恢复  R 重置对话  d 移除 Bot  c 对话  r 刷新  PgUp/Dn 翻页  Esc 返回",
        ],
        BotPane::Setup if pending => vec!["正在保存 Bot，请稍候…"],
        BotPane::Setup => vec![
            "↑/↓ j/k PgUp/Dn 选择  Tab 切字段  Enter 确认/保存",
            "Ctrl+S 保存  Esc 返回",
        ],
        BotPane::AgentConfigEdit if pending => vec!["正在保存 Bot 权限，请稍候…"],
        BotPane::AgentConfigEdit => vec![
            "↑/↓ j/k 选值  Tab 切字段  Space 切开关  Enter 下一项/保存",
            "Ctrl+S 保存  r 重试功能加载  Esc 返回设置",
        ],
        BotPane::ConfirmRemove => vec!["Enter / y 确认移除 Bot  Esc / n 取消"],
        BotPane::ConfirmReset => vec!["Enter / y 确认重置对话  Esc / n 取消"],
        BotPane::MemoryEdit => vec![
            "Ctrl+S 保存记忆  Esc 返回  Enter 换行",
            "PgUp/PgDn 翻页  支持粘贴；记忆最长 32 KiB",
        ],
    }
}

fn role_badge(text: &'static str, color: Color) -> Span<'static> {
    Span::styled(
        format!(" {text} "),
        Style::default()
            .fg(Color::Black)
            .bg(color)
            .add_modifier(Modifier::BOLD),
    )
}

fn push_wrapped_styled(
    lines: &mut Vec<Line<'static>>,
    prefix: &'static str,
    text: &str,
    width: usize,
    style: Style,
) {
    let budget = width.saturating_sub(display_width(prefix)).max(1);
    for (index, chunk) in wrap_text(text, budget).into_iter().enumerate() {
        let prefix = if index == 0 { prefix } else { "  " };
        lines.push(Line::from(Span::styled(format!("{prefix}{chunk}"), style)));
    }
}

fn push_turn_lines(
    lines: &mut Vec<Line<'static>>,
    turn: &BotTurn,
    width: usize,
    markdown_cache: &mut MarkdownCache,
) {
    if turn.has_wake() {
        lines.push(Line::from(vec![
            role_badge("事件", Color::Yellow),
            Span::styled(" Bot 被工作区事件唤醒", Style::default().fg(Color::Gray)),
        ]));
        for notification in &turn.wake {
            let title = notification.title.trim();
            let title = if title.is_empty() {
                notification.kind.as_str()
            } else {
                title
            };
            lines.push(Line::from(Span::styled(
                format!("  · {title}"),
                Style::default().fg(Color::White),
            )));
            if let Some(summary) = notification.summary.as_deref() {
                push_wrapped_styled(lines, "    ", summary, width, Style::default().fg(Color::DarkGray));
            }
        }
    } else {
        lines.push(role_header_line(" ", "You", Color::Cyan, width));
        render_with_prefix(
            lines,
            markdown_cache,
            &turn.text,
            width,
            "┃ ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        );
    }
    let messages = turn.visible_messages();
    if !messages.is_empty() {
        lines.push(role_header_line(" ", "Bot", Color::Green, width));
        for message in &messages {
            let marker = if message.status == "streaming" && turn.is_pending() {
                "┃ "
            } else {
                "│ "
            };
            render_with_prefix(
                lines,
                markdown_cache,
                &message.text,
                width,
                marker,
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            );
        }
    }
    if (turn.has_wake() || turn.passive) && turn.silent {
        lines.push(Line::from(Span::styled(
            "  （无需回复）",
            Style::default().fg(Color::DarkGray),
        )));
    }
    if turn.is_pending() {
        lines.push(Line::from(Span::styled(
            format!("  … {}", turn.status_label()),
            Style::default().fg(Color::Yellow),
        )));
    } else if turn.status != "completed" && !turn.status.is_empty() {
        let color = match turn.status.as_str() {
            "failed" | "uncertain" => Color::Red,
            "cancelled" => Color::Gray,
            _ => Color::DarkGray,
        };
        lines.push(Line::from(Span::styled(
            format!("  {}", turn.status_label()),
            Style::default().fg(color),
        )));
    }
    if let Some(error) = turn.error.as_deref() {
        push_wrapped_styled(lines, "  ! ", error, width, Style::default().fg(Color::Red));
    }
    lines.push(Line::from(""));
}

fn build_chat_lines(modal: &mut crate::state::BotModal, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if !modal.supported {
        lines.push(Line::from(Span::styled(
            "  此主机不支持 Bot（需更新主机或连接支持 Bot 的 Host）",
            Style::default().fg(Color::Yellow),
        )));
        return lines;
    }
    if !modal.loaded && modal.loading {
        lines.push(Line::from(Span::styled(
            "  加载 Bot 中…",
            Style::default().fg(Color::Gray),
        )));
        return lines;
    }
    let Some(bot) = &modal.bot else {
        lines.push(Line::from(Span::styled(
            "  尚未设置 Bot",
            Style::default().fg(Color::Yellow),
        )));
        lines.push(Line::from(Span::styled(
            "  按 s 选择 provider / model 并启用 Bot",
            Style::default().fg(Color::Gray),
        )));
        return lines;
    };
    let state_color = if bot.state.is_active() {
        Color::Green
    } else {
        Color::Yellow
    };
    let mut status_spans = vec![
        Span::styled(
            format!(" {} ", bot.state.symbol()),
            Style::default().fg(state_color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{} · {} ", bot.state.label(), bot.execution.display()),
            Style::default().fg(Color::White),
        ),
    ];
    if let Some(error) = modal.error.as_deref() {
        status_spans.push(Span::styled(
            format!("! {error}"),
            Style::default().fg(Color::Red),
        ));
    }
    lines.push(Line::from(status_spans));
    if !bot.state.is_active() {
        lines.push(Line::from(Span::styled(
            if bot.state.is_paused() {
                "  Bot 已暂停；按 Space 恢复后可继续对话"
            } else {
                "  Bot 当前不可用"
            },
            Style::default().fg(Color::Yellow),
        )));
    }
    lines.push(Line::from(""));
    if modal.turns.is_empty() {
        if modal.history_loading {
            lines.push(Line::from(Span::styled(
                "  加载对话中…",
                Style::default().fg(Color::Gray),
            )));
        } else if modal.history_loaded {
            lines.push(Line::from(Span::styled(
                "  发送一条消息，开始与 Bot 对话。",
                Style::default().fg(Color::Gray),
            )));
        }
    }
    for turn in &modal.turns {
        push_turn_lines(&mut lines, turn, width, &mut modal.markdown_cache);
    }
    lines
}

fn push_section_title(lines: &mut Vec<Line<'static>>, title: &str) {
    lines.push(Line::from(Span::styled(
        format!("▍{title}"),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
}

fn push_permissions(lines: &mut Vec<Line<'static>>, permissions: &BotPermissions) {
    lines.push(Line::from(Span::styled(
        format!("  等级: {}", permissions.preset_label()),
        Style::default().fg(Color::White),
    )));
    lines.push(Line::from(Span::styled(
        format!("  工具组: {}", permissions.groups_summary()),
        Style::default().fg(Color::Gray),
    )));
    if let Some(scope) = permissions.manage_scope.as_deref() {
        let label = match scope {
            "bot" => "只限 Bot 启动的 Agent",
            "all" => "所有 Agent",
            other => other,
        };
        lines.push(Line::from(Span::styled(
            format!("  管理范围: {label}"),
            Style::default().fg(Color::Gray),
        )));
    }
    if !permissions.modes.is_empty() {
        let modes = permissions
            .modes
            .iter()
            .map(|(provider, ids)| format!("{provider}=[{}]", ids.join(",")))
            .collect::<Vec<_>>()
            .join(" ");
        lines.push(Line::from(Span::styled(
            format!("  Agent 模式: {modes}"),
            Style::default().fg(Color::Gray),
        )));
    }
}

#[derive(Debug, Clone)]
enum SettingsLineTag {
    Row {
        index: usize,
        edit_range: Option<(u16, u16)>,
        remove_range: Option<(u16, u16)>,
    },
    Add,
    ClearLegacy,
}

struct SettingsLines {
    lines: Vec<Line<'static>>,
    tags: Vec<Option<SettingsLineTag>>,
}

impl SettingsLines {
    fn new() -> Self {
        Self {
            lines: Vec::new(),
            tags: Vec::new(),
        }
    }

    fn push(&mut self, line: Line<'static>) {
        self.lines.push(line);
        self.tags.push(None);
    }

    fn push_tagged(&mut self, line: Line<'static>, tag: SettingsLineTag) {
        self.lines.push(line);
        self.tags.push(Some(tag));
    }

    fn push_wrapped(&mut self, prefix: &'static str, text: &str, width: usize, style: Style) {
        let mut buf = Vec::new();
        push_wrapped_styled(&mut buf, prefix, text, width, style);
        for line in buf {
            self.push(line);
        }
    }

    fn push_section(&mut self, title: &str) {
        let mut buf = Vec::new();
        push_section_title(&mut buf, title);
        for line in buf {
            self.push(line);
        }
    }
}

fn push_launchable_agents(
    out: &mut SettingsLines,
    permissions: &BotPermissions,
    selected_idx: usize,
    supports_agent_configs: bool,
    can_edit_agent_configs: bool,
    hovered: Option<&ClickKind>,
    width: usize,
) {
    out.push_section("Bot 可启动的 Agent");
    if !supports_agent_configs {
        out.push_wrapped(
            "  ",
            "请升级 Host 后逐项配置 Agent。",
            width,
            Style::default().fg(Color::DarkGray),
        );
        return;
    }

    let configs = permissions.agent_configs_slice();
    if !permissions.modes.is_empty() {
        out.push_wrapped(
            "  ",
            "旧授权允许使用下列服务提供方的任意模型。添加第一条配置会替换全部旧授权。",
            width,
            Style::default().fg(Color::Yellow),
        );
        for (provider, modes) in &permissions.modes {
            let mode = modes.first().map(String::as_str).unwrap_or("-");
            out.push(Line::from(Span::styled(
                fit_text(&format!("    {provider} · {mode}"), width),
                Style::default().fg(Color::Gray),
            )));
        }
        if can_edit_agent_configs {
            let mut style = Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD);
            if hovered == Some(&ClickKind::BotAgentConfigClearLegacy) {
                style = style.add_modifier(Modifier::UNDERLINED);
            }
            out.push_tagged(
                Line::from(Span::styled("  [清空旧授权] (X)", style)),
                SettingsLineTag::ClearLegacy,
            );
        }
    } else if configs.is_empty() {
        out.push_wrapped(
            "  ",
            "列表为空，Bot 不能启动 Agent。每次添加一套完整的会话配置。",
            width,
            Style::default().fg(Color::DarkGray),
        );
    }

    for (index, config) in configs.iter().enumerate() {
        let selected = index == selected_idx;
        let mark = if selected { "❯ " } else { "  " };
        let edit_label = " [编辑]";
        let remove_label = " [移除]";
        let buttons_width = if can_edit_agent_configs {
            display_width(edit_label) + display_width(remove_label)
        } else {
            0
        };
        let title_budget = width
            .saturating_sub(display_width(mark) + buttons_width)
            .max(1);
        let title_text = fit_text(&config.title(), title_budget);
        let title_width = display_width(mark) + display_width(&title_text);

        let base_style = if selected {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let mut spans = vec![Span::styled(format!("{mark}{title_text}"), base_style)];
        let (edit_range, remove_range) = if can_edit_agent_configs {
            let edit_start = title_width as u16;
            let edit_end = edit_start + display_width(edit_label) as u16;
            let remove_start = edit_end;
            let remove_end = remove_start + display_width(remove_label) as u16;
            let mut edit_style = Style::default().fg(Color::Green);
            if hovered == Some(&ClickKind::BotAgentConfigEdit(index)) {
                edit_style = edit_style.add_modifier(Modifier::UNDERLINED | Modifier::BOLD);
            }
            let mut remove_style = Style::default().fg(Color::Red);
            if hovered == Some(&ClickKind::BotAgentConfigRemove(index)) {
                remove_style = remove_style.add_modifier(Modifier::UNDERLINED | Modifier::BOLD);
            }
            spans.push(Span::styled(edit_label, edit_style));
            spans.push(Span::styled(remove_label, remove_style));
            (
                Some((edit_start, edit_end)),
                Some((remove_start, remove_end)),
            )
        } else {
            (None, None)
        };
        let mut line = Line::from(spans);
        if hovered == Some(&ClickKind::BotAgentConfigRow(index)) {
            apply_line_hover_bg(&mut line, width, false);
        }
        out.push_tagged(
            line,
            SettingsLineTag::Row {
                index,
                edit_range,
                remove_range,
            },
        );

        let details = config.details_summary();
        if !details.is_empty() {
            out.push(Line::from(Span::styled(
                fit_text(&format!("    {details}"), width),
                Style::default().fg(Color::Gray),
            )));
        }
    }

    if can_edit_agent_configs {
        if configs.len() < MAX_BOT_AGENT_CONFIGS {
            let mut add_style = Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD);
            if hovered == Some(&ClickKind::BotAgentConfigAdd) {
                add_style = add_style.add_modifier(Modifier::UNDERLINED);
            }
            out.push_tagged(
                Line::from(Span::styled("  [+ 添加 Agent] (a)", add_style)),
                SettingsLineTag::Add,
            );
        } else {
            out.push(Line::from(Span::styled(
                format!("  已达上限（{MAX_BOT_AGENT_CONFIGS} 条）"),
                Style::default().fg(Color::DarkGray),
            )));
        }
    } else {
        out.push(Line::from(Span::styled(
            "  （此主机不支持修改 Bot 权限）",
            Style::default().fg(Color::DarkGray),
        )));
    }
}

fn build_settings_lines(
    modal: &crate::state::BotModal,
    supports_agent_configs: bool,
    can_edit_agent_configs: bool,
    hovered: Option<&ClickKind>,
    width: usize,
) -> SettingsLines {
    let mut out = SettingsLines::new();
    if let Some(error) = modal.error.as_deref() {
        out.push_wrapped("! ", error, width, Style::default().fg(Color::Red));
        out.push(Line::from(""));
    }
    let Some(bot) = &modal.bot else {
        out.push(Line::from(Span::styled(
            "  尚未设置 Bot；按 s 打开设置",
            Style::default().fg(Color::Gray),
        )));
        return out;
    };
    out.push_section("Bot 状态");
    let color = if bot.state.is_active() {
        Color::Green
    } else {
        Color::Yellow
    };
    out.push(Line::from(Span::styled(
        format!("  {} {}", bot.state.symbol(), bot.state.label()),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )));
    out.push(Line::from(Span::styled(
        format!("  Provider · Model: {}", bot.execution.display()),
        Style::default().fg(Color::White),
    )));
    if let Some(scope) = bot.wake_scope.as_deref() {
        let label = match scope {
            "own" => "仅 Bot 自己的工作",
            "all" => "整个工作区",
            other => other,
        };
        out.push(Line::from(Span::styled(
            format!("  通知唤醒范围: {label}"),
            Style::default().fg(Color::Gray),
        )));
    }
    out.push(Line::from(""));
    out.push_section("权限");
    if let Some(permissions) = &bot.permissions {
        let mut perm_lines = Vec::new();
        push_permissions(&mut perm_lines, permissions);
        for line in perm_lines {
            out.push(line);
        }
        out.push(Line::from(""));
        push_launchable_agents(
            &mut out,
            permissions,
            modal.selected_agent_config,
            supports_agent_configs,
            can_edit_agent_configs,
            hovered,
            width,
        );
    } else {
        out.push(Line::from(Span::styled(
            "  （此主机不支持 Bot 权限）",
            Style::default().fg(Color::DarkGray),
        )));
    }
    out.push(Line::from(""));
    out.push_section("记忆");
    if let Some((text, _)) = &modal.memory {
        if text.trim().is_empty() {
            out.push(Line::from(Span::styled(
                "  （空）按 m 编辑",
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            let preview: String = text.lines().take(4).collect::<Vec<_>>().join("\n");
            for line in wrap_text(&preview, width.saturating_sub(4).max(1)) {
                out.push(Line::from(Span::styled(
                    format!("  {line}"),
                    Style::default().fg(Color::Gray),
                )));
            }
            out.push(Line::from(Span::styled(
                "  按 m 编辑记忆",
                Style::default().fg(Color::DarkGray),
            )));
        }
    } else {
        out.push(Line::from(Span::styled(
            "  尚未加载",
            Style::default().fg(Color::DarkGray),
        )));
    }
    out.push(Line::from(""));
    out.push_section("外部 Channel");
    if modal.channels.is_empty() {
        out.push(Line::from(Span::styled(
            "  （无外部 Channel）",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for channel in &modal.channels {
            let state_label = if channel.enabled { "已启用" } else { "已停用" };
            let state_color = if channel.enabled {
                Color::Green
            } else {
                Color::DarkGray
            };
            out.push(Line::from(vec![
                Span::styled(
                    format!("  {} ", channel.kind_label()),
                    Style::default().fg(Color::White),
                ),
                Span::styled(
                    format!("[{state_label}]"),
                    Style::default().fg(state_color),
                ),
                Span::styled(
                    format!(" 权限: {}", channel.access_label()),
                    Style::default().fg(Color::Gray),
                ),
            ]));
        }
    }
    out
}

fn build_agent_config_editor_lines(
    modal: &crate::state::BotModal,
    width: usize,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        fit_text(&format!("Workspace: {}", modal.workspace_title), width),
        Style::default().fg(Color::Gray),
    )));
    if let Some(error) = modal.error.as_deref() {
        push_wrapped_styled(
            &mut lines,
            "! ",
            error,
            width,
            Style::default().fg(Color::Red),
        );
    }
    let Some(editor) = &modal.agent_config_editor else {
        lines.push(Line::from(Span::styled(
            "  (editor unavailable)",
            Style::default().fg(Color::DarkGray),
        )));
        return lines;
    };
    if let Some(error) = editor.error.as_deref() {
        push_wrapped_styled(
            &mut lines,
            "! ",
            error,
            width,
            Style::default().fg(Color::Red),
        );
    }
    let label_style = |focused: bool| {
        if focused {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        }
    };

    // Provider
    lines.push(Line::from(Span::styled(
        format!(
            "服务提供方 [Tab]{}",
            if editor.providers_loading {
                " 加载中…"
            } else {
                ""
            }
        ),
        label_style(editor.field == BotAgentConfigField::Provider),
    )));
    if editor.providers.is_empty() {
        lines.push(Line::from(Span::styled(
            if editor.providers_loading {
                "  (加载中…)"
            } else {
                "  还没有可用的服务提供方。"
            },
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        let window = 3usize;
        let start = editor
            .provider_idx
            .saturating_sub(window.saturating_sub(1))
            .min(editor.providers.len().saturating_sub(window));
        for (index, provider) in editor.providers.iter().enumerate().skip(start).take(window) {
            let selected = index == editor.provider_idx;
            let mark = if selected { "❯" } else { " " };
            let status = if provider.available {
                "available".to_owned()
            } else {
                format!(
                    "unavailable{}",
                    provider
                        .error
                        .as_deref()
                        .map(|e| format!(": {e}"))
                        .unwrap_or_default()
                )
            };
            let text = format!("{mark} {} [{status}]", provider.provider);
            let style = if selected {
                Style::default()
                    .bg(if editor.field == BotAgentConfigField::Provider {
                        Color::DarkGray
                    } else {
                        Color::Black
                    })
                    .fg(if provider.available {
                        Color::Green
                    } else {
                        Color::Red
                    })
                    .add_modifier(Modifier::BOLD)
            } else if provider.available {
                Style::default().fg(Color::White)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            lines.push(Line::from(Span::styled(fit_text(&text, width), style)));
        }
    }

    // Model
    lines.push(Line::from(Span::styled(
        format!(
            "模型{}",
            if editor.models_loading {
                " 加载中…"
            } else {
                ""
            }
        ),
        label_style(editor.field == BotAgentConfigField::Model),
    )));
    if editor.models.is_empty() {
        lines.push(Line::from(Span::styled(
            if editor.models_loading {
                "  (加载中…)"
            } else {
                "  当前无法选择这个模型或权限模式。"
            },
            Style::default().fg(if editor.models_loading {
                Color::DarkGray
            } else {
                Color::Yellow
            }),
        )));
    } else {
        let window = 3usize;
        let start = editor
            .model_idx
            .saturating_sub(window.saturating_sub(1))
            .min(editor.models.len().saturating_sub(window));
        for (index, model) in editor.models.iter().enumerate().skip(start).take(window) {
            let selected = index == editor.model_idx;
            let text = format!("{} {}", if selected { "❯" } else { " " }, model.display());
            let style = if selected {
                Style::default()
                    .bg(if editor.field == BotAgentConfigField::Model {
                        Color::DarkGray
                    } else {
                        Color::Black
                    })
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };
            lines.push(Line::from(Span::styled(fit_text(&text, width), style)));
        }
    }

    // Thinking (only when model exposes thinking options)
    let thinking_options = editor.thinking_options();
    if !thinking_options.is_empty() {
        lines.push(Line::from(Span::styled(
            "推理",
            label_style(editor.field == BotAgentConfigField::Thinking),
        )));
        let window = 3usize;
        let start = editor
            .thinking_idx
            .saturating_sub(window.saturating_sub(1))
            .min(thinking_options.len().saturating_sub(window));
        for (index, opt) in thinking_options.iter().enumerate().skip(start).take(window) {
            let selected = index == editor.thinking_idx;
            let label = if opt.label.is_empty() {
                opt.id.as_str()
            } else {
                opt.label.as_str()
            };
            let text = format!("{} {label}", if selected { "❯" } else { " " });
            let style = if selected {
                Style::default()
                    .bg(if editor.field == BotAgentConfigField::Thinking {
                        Color::DarkGray
                    } else {
                        Color::Black
                    })
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };
            lines.push(Line::from(Span::styled(fit_text(&text, width), style)));
        }
    }

    // Mode
    lines.push(Line::from(Span::styled(
        format!(
            "权限模式{}",
            if editor.modes_loading {
                " 加载中…"
            } else {
                ""
            }
        ),
        label_style(editor.field == BotAgentConfigField::Mode),
    )));
    if editor.modes.is_empty() {
        lines.push(Line::from(Span::styled(
            if editor.modes_loading {
                "  (加载中…)"
            } else {
                "  当前无法选择这个模型或权限模式。"
            },
            Style::default().fg(if editor.modes_loading {
                Color::DarkGray
            } else {
                Color::Yellow
            }),
        )));
    } else {
        let window = 3usize;
        let start = editor
            .mode_idx
            .saturating_sub(window.saturating_sub(1))
            .min(editor.modes.len().saturating_sub(window));
        for (index, mode) in editor.modes.iter().enumerate().skip(start).take(window) {
            let selected = index == editor.mode_idx;
            let text = format!("{} {}", if selected { "❯" } else { " " }, mode.display());
            let style = if selected {
                Style::default()
                    .bg(if editor.field == BotAgentConfigField::Mode {
                        Color::DarkGray
                    } else {
                        Color::Black
                    })
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };
            lines.push(Line::from(Span::styled(fit_text(&text, width), style)));
        }
    }

    // Features
    if editor.features_loading {
        lines.push(Line::from(Span::styled(
            "功能配置 加载中…",
            Style::default().fg(Color::Gray),
        )));
    } else if let Some(error) = editor.features_error.as_deref() {
        push_wrapped_styled(
            &mut lines,
            "! ",
            error,
            width,
            Style::default().fg(Color::Red),
        );
        lines.push(Line::from(Span::styled(
            "  按 r 重试加载功能配置",
            Style::default().fg(Color::Yellow),
        )));
    } else if !editor.features.is_empty() {
        lines.push(Line::from(Span::styled(
            "功能配置",
            Style::default().fg(Color::Gray),
        )));
        let resolved = editor.resolved_feature_values();
        for (index, feature) in editor.features.iter().enumerate() {
            let focused = editor.field == BotAgentConfigField::Feature(index);
            let value_label = match &feature.kind {
                ProviderFeatureKind::Toggle { default } => {
                    let on = match resolved.get(&feature.id) {
                        Some(BotAgentFeatureValue::Bool(v)) => *v,
                        _ => *default,
                    };
                    if on { "[✓] 开启" } else { "[ ] 关闭" }.to_owned()
                }
                ProviderFeatureKind::Select { default, options } => {
                    let chosen_id = match resolved.get(&feature.id) {
                        Some(BotAgentFeatureValue::String(id)) => Some(id.as_str()),
                        _ => default.as_deref(),
                    };
                    chosen_id
                        .and_then(|id| {
                            options
                                .iter()
                                .find(|opt| opt.id == id)
                                .map(|opt| opt.label.clone())
                                .or_else(|| Some(id.to_owned()))
                        })
                        .unwrap_or_else(|| "未选择".to_owned())
                }
            };
            let mark = if focused { "❯" } else { " " };
            let text = format!("{mark} {}: {value_label}", feature.label);
            let style = if focused {
                Style::default()
                    .bg(Color::DarkGray)
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };
            lines.push(Line::from(Span::styled(fit_text(&text, width), style)));
        }
    }

    if modal.pending {
        lines.push(Line::from(Span::styled(
            "  正在保存…",
            Style::default().fg(Color::Yellow),
        )));
    }
    lines
}

fn build_editor_lines(modal: &crate::state::BotModal, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        fit_text(&format!("Workspace: {}", modal.workspace_title), width),
        Style::default().fg(Color::Gray),
    )));
    if let Some(error) = modal.error.as_deref() {
        push_wrapped_styled(&mut lines, "! ", error, width, Style::default().fg(Color::Red));
    }
    let Some(editor) = &modal.editor else {
        lines.push(Line::from(Span::styled(
            "  (editor unavailable)",
            Style::default().fg(Color::DarkGray),
        )));
        return lines;
    };
    if let Some(error) = editor.error.as_deref() {
        push_wrapped_styled(&mut lines, "! ", error, width, Style::default().fg(Color::Red));
    }
    let label_style = |focused: bool| {
        if focused {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        }
    };
    lines.push(Line::from(Span::styled(
        format!(
            "Provider [Tab]{}",
            if editor.providers_loading {
                " loading…"
            } else {
                ""
            }
        ),
        label_style(editor.field == BotEditorField::Provider),
    )));
    if editor.providers.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (no providers loaded)",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        let window = 4usize;
        let start = editor
            .provider_idx
            .saturating_sub(window.saturating_sub(1))
            .min(editor.providers.len().saturating_sub(window));
        for (index, provider) in editor.providers.iter().enumerate().skip(start).take(window) {
            let selected = index == editor.provider_idx;
            let mark = if selected { "❯" } else { " " };
            let status = if provider.available {
                "available".to_owned()
            } else {
                format!(
                    "unavailable{}",
                    provider
                        .error
                        .as_deref()
                        .map(|e| format!(": {e}"))
                        .unwrap_or_default()
                )
            };
            let text = format!("{mark} {} [{status}]", provider.provider);
            let style = if selected {
                Style::default()
                    .bg(if editor.field == BotEditorField::Provider {
                        Color::DarkGray
                    } else {
                        Color::Black
                    })
                    .fg(if provider.available {
                        Color::Green
                    } else {
                        Color::Red
                    })
                    .add_modifier(Modifier::BOLD)
            } else if provider.available {
                Style::default().fg(Color::White)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            lines.push(Line::from(Span::styled(fit_text(&text, width), style)));
        }
    }
    lines.push(Line::from(Span::styled(
        if editor.models_loading {
            "Model loading…"
        } else {
            "Model"
        },
        label_style(editor.field == BotEditorField::Model),
    )));
    if editor.models.is_empty() {
        lines.push(Line::from(Span::styled(
            if editor.models_loading {
                "  (loading…)"
            } else {
                "  (provider 默认模型；无可用模型列表)"
            },
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        let window = 4usize;
        let start = editor
            .model_idx
            .saturating_sub(window.saturating_sub(1))
            .min(editor.models.len().saturating_sub(window));
        for (index, model) in editor.models.iter().enumerate().skip(start).take(window) {
            let selected = index == editor.model_idx;
            let text = format!("{} {}", if selected { "❯" } else { " " }, model.display());
            let style = if selected {
                Style::default()
                    .bg(if editor.field == BotEditorField::Model {
                        Color::DarkGray
                    } else {
                        Color::Black
                    })
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };
            lines.push(Line::from(Span::styled(fit_text(&text, width), style)));
        }
    }
    if modal.pending {
        lines.push(Line::from(Span::styled(
            "  正在保存…",
            Style::default().fg(Color::Yellow),
        )));
    }
    lines
}

/// Wrap the Bot memory draft and place the block cursor at the real byte
/// offset, wrapping across visual rows while keeping the cursor visible.
fn memory_draft_lines(composer: &crate::ui::composer::Composer, width: usize) -> Vec<Line<'static>> {
    let text = composer.text();
    let cursor = composer.cursor().min(text.len());
    let budget = width.saturating_sub(2).max(1);
    let style = Style::default().fg(Color::White);
    let mut lines = Vec::new();
    let mut line_start = 0usize;
    for raw in text.split('\n') {
        let line_end = line_start + raw.len();
        let cursor_in_line =
            (cursor >= line_start && cursor <= line_end).then_some(cursor - line_start);
        let mut chunks: Vec<(usize, usize)> = Vec::new();
        if raw.is_empty() {
            chunks.push((0, 0));
        } else {
            let mut chunk_start = 0usize;
            let mut used = 0usize;
            for (index, ch) in raw.char_indices() {
                let w = UnicodeWidthChar::width(ch).unwrap_or(0);
                if index > chunk_start && used + w > budget {
                    chunks.push((chunk_start, index));
                    chunk_start = index;
                    used = 0;
                }
                used += w;
            }
            chunks.push((chunk_start, raw.len()));
        }
        for (chunk_index, (start, end)) in chunks.iter().enumerate() {
            let prefix = if chunk_index == 0 { "› " } else { "  " };
            let chunk = &raw[*start..*end];
            let is_cursor_chunk = cursor_in_line.is_some_and(|offset| {
                if chunk_index + 1 == chunks.len() {
                    offset >= *start && offset <= *end
                } else {
                    offset >= *start && offset < *end
                }
            });
            if is_cursor_chunk {
                let local = cursor_in_line.expect("cursor chunk") - *start;
                let mut spans = vec![Span::styled(prefix, style)];
                spans.extend(cursor_line_spans(chunk, local, budget, style));
                lines.push(Line::from(spans));
            } else {
                lines.push(Line::from(Span::styled(format!("{prefix}{chunk}"), style)));
            }
        }
        line_start = line_end + 1;
    }
    lines
}

fn latest_bot_user_prompt(turns: &[BotTurn]) -> Option<String> {
    turns
        .iter()
        .rev()
        .filter(|turn| !turn.has_wake())
        .map(|turn| turn.text.split_whitespace().collect::<Vec<_>>().join(" "))
        .find(|text| !text.is_empty())
}

pub fn render_bot_chat(frame: &mut Frame, area: Rect, state: &mut AppState) -> Option<Rect> {
    let (workspace_title, supported, running, initializing, latest_prompt) = {
        let modal = state.active_bot()?;
        (
            modal.workspace_title.clone(),
            modal.supported,
            modal.turns.iter().any(|turn| turn.is_pending()),
            !modal.loaded && modal.loading,
            latest_bot_user_prompt(&modal.turns),
        )
    };
    let (provider, status) = state
        .current_agent()
        .map(|agent| (agent.provider.clone(), agent.status.clone()))
        .unwrap_or_else(|| ("bot".to_owned(), "idle".to_owned()));
    let title = if workspace_title.trim().is_empty() {
        format!(" Bot [{provider} · {status}] ")
    } else {
        format!(" Bot: {workspace_title} [{provider} · {status}] ")
    };
    let settings_action = supported.then(|| ConversationAction {
        label: " [设置] ",
        hovered: state.is_hovered(&ClickKind::BotSettingsButton),
    });
    let frame_layout = render_conversation_frame(
        frame,
        area,
        &title,
        state.focus == Focus::Timeline,
        running,
        initializing,
        latest_prompt,
        state.animation_tick,
        &state.status_message,
        settings_action,
    );
    let inner = frame_layout.inner;
    if inner.width == 0 || inner.height == 0 {
        return frame_layout.top_right_action;
    }
    let width = inner.width as usize;
    let lines = state
        .active_bot_mut()
        .map(|modal| build_chat_lines(modal, width))
        .unwrap_or_default();
    let height = inner.height as usize;
    let max_scroll = lines.len().saturating_sub(height);
    let Some(modal) = state.active_bot_mut() else {
        return frame_layout.top_right_action;
    };
    let scroll = if modal.follow {
        max_scroll
    } else {
        modal.scroll.min(max_scroll)
    };
    modal.scroll = scroll;
    let visible: Vec<Line<'static>> = lines.into_iter().skip(scroll).take(height).collect();
    frame.render_widget(Paragraph::new(visible), inner);
    frame_layout.top_right_action
}

pub fn render_bot(frame: &mut Frame, area: Rect, state: &mut AppState) -> ModalLayout {
    let layout = ModalLayout {
        rect: area,
        ..Default::default()
    };
    let Some(modal) = state.active_bot() else {
        return layout;
    };
    let view = modal.view;
    if view == BotPane::Chat {
        let _ = render_bot_chat(frame, area, state);
        return layout;
    }
    let editing = match view {
        BotPane::Setup => modal.editor.as_ref().is_some_and(|editor| editor.editing),
        BotPane::AgentConfigEdit => modal
            .agent_config_editor
            .as_ref()
            .is_some_and(|editor| editor.edit_index.is_some()),
        _ => false,
    };
    let pending = modal.pending;
    let title = bot_title(view, editing, &modal.workspace_title);
    let hints = hints_for(view, pending);
    frame.render_widget(Clear, area);
    let border_color = if view == BotPane::ConfirmRemove {
        Color::Red
    } else {
        Color::Cyan
    };
    let block = Block::bordered()
        .title(Span::styled(
            title,
            Style::default()
                .fg(border_color)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(border_color));
    let block = crate::ui::timeline::with_bottom_titles(
        block,
        area.width,
        &state.status_message,
        None,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }
    let width = inner.width as usize;
    let hint_height = (hints.len() as u16).min(inner.height.saturating_sub(1));
    let content_height = inner.height.saturating_sub(hint_height);
    let content_area = Rect {
        height: content_height,
        ..inner
    };
    let hint_area = Rect {
        y: inner.y + content_height,
        height: hint_height,
        ..inner
    };

    match view {
        BotPane::Setup => {
            let lines = state
                .active_bot()
                .map(|modal| build_editor_lines(modal, width))
                .unwrap_or_default();
            let max = content_area.height as usize;
            let visible: Vec<Line<'static>> = lines.into_iter().take(max).collect();
            frame.render_widget(Paragraph::new(visible), content_area);
        }
        BotPane::AgentConfigEdit => {
            let lines = state
                .active_bot()
                .map(|modal| build_agent_config_editor_lines(modal, width))
                .unwrap_or_default();
            let max = content_area.height as usize;
            let visible: Vec<Line<'static>> = lines.into_iter().take(max).collect();
            frame.render_widget(Paragraph::new(visible), content_area);
        }
        BotPane::ConfirmRemove | BotPane::ConfirmReset => {
            let mut lines = Vec::new();
            if let Some(error) = state.active_bot().and_then(|modal| modal.error.as_deref()) {
                push_wrapped_styled(&mut lines, "! ", error, width, Style::default().fg(Color::Red));
            }
            let text = if view == BotPane::ConfirmRemove {
                vec![
                    "移除此 Bot？",
                    "对话历史将不再可见，记忆会保留。",
                    "Telegram 和飞书等外部 Channel 连接会断开。",
                ]
            } else {
                vec![
                    "重置 Bot 对话？",
                    "消息历史、记忆和 Bot 设置会保留。",
                    "重置后 Bot 会应用当前配置并开启新会话。",
                ]
            };
            for (index, line) in text.iter().enumerate() {
                lines.push(Line::from(Span::styled(
                    fit_text(line, width),
                    if index == 0 {
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::Gray)
                    },
                )));
            }
            frame.render_widget(Paragraph::new(lines), content_area);
        }
        BotPane::MemoryEdit => {
            let lines = {
                let Some(modal) = state.active_bot() else {
                    return layout;
                };
                let mut lines = Vec::new();
                if let Some(error) = modal.error.as_deref() {
                    push_wrapped_styled(&mut lines, "! ", error, width, Style::default().fg(Color::Red));
                }
                let text = modal.memory_draft.text();
                if text.is_empty() {
                    lines.push(Line::from(Span::styled(
                        "› █（空，输入或粘贴记忆内容）",
                        Style::default().fg(Color::DarkGray),
                    )));
                } else {
                    lines.extend(memory_draft_lines(&modal.memory_draft, width));
                }
                if modal.pending {
                    lines.push(Line::from(Span::styled(
                        "  正在保存…",
                        Style::default().fg(Color::Yellow),
                    )));
                }
                lines
            };
            let height = content_area.height as usize;
            let total = lines.len();
            let max_scroll = total.saturating_sub(height);
            let scroll = match state.active_bot_mut() {
                Some(modal) => {
                    let scroll = if modal.follow {
                        max_scroll
                    } else {
                        modal.scroll.min(max_scroll)
                    };
                    modal.scroll = scroll;
                    scroll
                }
                None => 0,
            };
            let visible: Vec<Line<'static>> = lines.into_iter().skip(scroll).take(height).collect();
            frame.render_widget(Paragraph::new(visible), content_area);
        }
        BotPane::Settings => {
            let (supports_agent_configs, can_edit_agent_configs) = state
                .active_bot()
                .and_then(|modal| {
                    modal.bot.as_ref().map(|bot| {
                        (
                            state.bot_supports_agent_configs(&modal.host_id, bot),
                            state.bot_can_edit_agent_configs(&modal.host_id, bot),
                        )
                    })
                })
                .unwrap_or((false, false));
            let hovered = state.hover_target.clone();
            let built = state
                .active_bot()
                .map(|modal| {
                    build_settings_lines(
                        modal,
                        supports_agent_configs,
                        can_edit_agent_configs,
                        hovered.as_ref(),
                        width,
                    )
                })
                .unwrap_or_else(SettingsLines::new);
            let total = built.lines.len();
            let height = content_area.height as usize;
            let max_scroll = total.saturating_sub(height);
            let scroll = match state.active_bot_mut() {
                Some(modal) => {
                    let scroll = modal.scroll.min(max_scroll);
                    modal.scroll = scroll;
                    scroll
                }
                None => 0,
            };
            for (row_offset, tag) in built.tags.into_iter().skip(scroll).take(height).enumerate() {
                let Some(tag) = tag else {
                    continue;
                };
                let y = content_area.y + row_offset as u16;
                let row_rect = Rect {
                    x: content_area.x,
                    y,
                    width: content_area.width,
                    height: 1,
                };
                match tag {
                    SettingsLineTag::Row {
                        index,
                        edit_range,
                        remove_range,
                    } => {
                        state.layout.bot_agent_config_rows.push((row_rect, index));
                        if let Some((start, end)) = edit_range
                            && start < content_area.width
                        {
                            state.layout.bot_agent_config_edit_btns.push((
                                Rect {
                                    x: content_area.x + start,
                                    y,
                                    width: end
                                        .saturating_sub(start)
                                        .min(content_area.width - start),
                                    height: 1,
                                },
                                index,
                            ));
                        }
                        if let Some((start, end)) = remove_range
                            && start < content_area.width
                        {
                            state.layout.bot_agent_config_remove_btns.push((
                                Rect {
                                    x: content_area.x + start,
                                    y,
                                    width: end
                                        .saturating_sub(start)
                                        .min(content_area.width - start),
                                    height: 1,
                                },
                                index,
                            ));
                        }
                    }
                    SettingsLineTag::Add => {
                        state.layout.bot_agent_config_add = Some(row_rect);
                    }
                    SettingsLineTag::ClearLegacy => {
                        state.layout.bot_agent_config_clear_legacy = Some(row_rect);
                    }
                }
            }
            let visible: Vec<Line<'static>> =
                built.lines.into_iter().skip(scroll).take(height).collect();
            frame.render_widget(Paragraph::new(visible), content_area);
        }
        BotPane::Chat => {
            let _ = render_bot_chat(frame, content_area, state);
        }
    }

    let hint_lines: Vec<Line<'static>> = hints
        .into_iter()
        .map(|hint| {
            Line::from(Span::styled(
                fit_text(hint, width),
                Style::default().fg(Color::DarkGray),
            ))
        })
        .collect();
    frame.render_widget(Paragraph::new(hint_lines), hint_area);
    layout
}
