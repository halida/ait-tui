use std::collections::HashMap;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::bot::{
    BOT_WAKE_SCOPE_HINT, BotAgentFeatureValue, BotPermissions, BotStateKind, BotTicket,
    BotTicketSummary, BotTurn, BotWakeScope, MAX_BOT_AGENT_CONFIGS, count_open_tickets,
    is_ticket_closed,
    ticket_pull_state_label, ticket_report_kind_label, ticket_report_source_label,
    ticket_status_label, ticket_status_symbol, ticket_waiting_label,
};
use crate::client::protocol::{ModelInfo, ProviderFeatureKind};
use crate::state::timeline::{TimelineMode, TurnEndMeta, format_local_hhmm};
use crate::state::{
    AppState, BotAgentConfigField, BotChatRow, BotEditorField, BotPane, BotTicketInputMode,
    ClickKind, Focus, HitLayer, InputMode, ModalLayout, bot_chat_rows,
};
use crate::ui::composer::{cursor_line_spans, display_width};
use crate::ui::markdown::{MarkdownCache, render_with_prefix};
use crate::ui::sidebar::fit_text;
use crate::ui::timeline::{
    COPY_BADGE, ConversationAction, assistant_header_line, render_conversation_frame,
    role_header_line, wrap_text,
};
use crate::ui::{apply_line_hover_bg, apply_selected_line};

fn bot_title(view: BotPane, editing: bool, workspace: &str, detail_title: Option<&str>) -> String {
    let section = match view {
        BotPane::Chat => "Bot",
        BotPane::Setup if editing => "编辑模型",
        BotPane::Setup => "设置 Bot",
        BotPane::Settings => "设置",
        BotPane::Tickets => "任务",
        BotPane::TicketDetail => detail_title
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or("任务详情"),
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

struct BotHintsContext<'a> {
    view: BotPane,
    pending: bool,
    ticket_input: Option<&'a BotTicketInputMode>,
    ticket_closed: bool,
    ticket_answerable: bool,
    wake_scope_focused: bool,
    wake_scope_editable: bool,
    setup_has_wake_scope: bool,
}

fn hints_for(ctx: BotHintsContext<'_>) -> Vec<&'static str> {
    match ctx.view {
        // Chat renders through the shared Agent Tab layout (shared composer),
        // so it has no Bot-only hint block here.
        BotPane::Chat => Vec::new(),
        BotPane::Settings if ctx.pending => vec!["正在提交，请稍候…"],
        BotPane::Settings if ctx.wake_scope_focused => vec![
            "←/→ · ↑/↓ · Space/Enter 切换并保存通知唤醒范围  w 快速切换",
            "Tab/Esc 退出焦点  r 刷新  c/q 返回对话",
        ],
        BotPane::Settings if ctx.wake_scope_editable => vec![
            "t 任务  e 改模型  w 唤醒范围  m 编辑记忆  a 添加Agent  [/] 选Agent  Enter/E 编  x 删",
            "Space/点击 开启/关闭 Bot  Tab 聚焦唤醒范围  R 重置  d 移除  c 对话  r 刷新  PgUp/Dn  Esc 返回",
        ],
        BotPane::Settings => vec![
            "t 任务  e 改模型  m 编辑记忆  a 添加Agent  [/] 选Agent  Enter/E 编  x 删",
            "Space/点击 开启/关闭 Bot  R 重置对话  d 移除  c 对话  r 刷新  PgUp/Dn 翻页  Esc 返回",
        ],
        BotPane::Tickets => vec![
            "↑/↓ j/k PgUp/Dn 选择  Enter 查看详情  c 显示/隐藏已关闭  r 刷新  Esc 返回",
        ],
        BotPane::TicketDetail if ctx.pending => vec!["正在提交任务操作，请稍候…"],
        BotPane::TicketDetail => match ctx.ticket_input {
            Some(BotTicketInputMode::Answer) => {
                vec!["Enter / Ctrl+S 发送回答  Esc 取消输入  支持粘贴与光标移动"]
            }
            Some(BotTicketInputMode::CloseOutcome { status }) => {
                if matches!(*status, "cancelled" | "failed") {
                    vec!["输入结果说明（可选）  Enter 下一步确认  Esc 取消"]
                } else {
                    vec!["输入完成说明（可选）  Enter / Ctrl+S 提交  Esc 取消"]
                }
            }
            Some(BotTicketInputMode::ConfirmClose { .. }) => {
                vec!["Enter / y 确认操作  Esc / n 取消"]
            }
            None if ctx.ticket_closed => vec![
                "o 重开任务  ↑/↓ j/k PgUp/Dn 滚动  r 刷新  Esc 返回列表",
            ],
            None if ctx.ticket_answerable => vec![
                "w 回答问题  d 标记完成  x 取消任务  f 标记失败  ↑/↓ PgUp/Dn 滚动  r 刷新  Esc 返回",
            ],
            None => vec![
                "d 标记完成  x 取消任务  f 标记失败  ↑/↓ j/k PgUp/Dn 滚动  r 刷新  Esc 返回列表",
            ],
        },
        BotPane::Setup if ctx.pending => vec!["正在保存 Bot，请稍候…"],
        BotPane::Setup if ctx.setup_has_wake_scope => vec![
            "↑/↓ j/k PgUp/Dn 选择  Tab 切字段  ←/→·Space 切唤醒范围  / 搜索模型  Ctrl+U 清空",
            "Enter 确认/保存  Ctrl+S 保存  Esc 返回",
        ],
        BotPane::Setup => vec![
            "↑/↓ j/k PgUp/Dn 选择  Tab 切字段  / 搜索模型  Ctrl+U 清空搜索",
            "Enter 确认/保存  Ctrl+S 保存  Esc 返回",
        ],
        BotPane::AgentConfigEdit if ctx.pending => vec!["正在保存 Bot 权限，请稍候…"],
        BotPane::AgentConfigEdit => vec![
            "↑/↓ j/k 选值  Tab 切字段  / 搜索模型  Ctrl+U 清空搜索  Space 切开关",
            "Enter 下一项/保存  Ctrl+S 保存  r 重试功能加载  Esc 返回设置",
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
    selected: bool,
) -> Option<(usize, usize, usize)> {
    let marker = if selected { "▌" } else { " " };
    let mut copy_badge = None;
    if turn.has_wake() {
        lines.push(Line::from(vec![
            Span::styled(
                marker.to_owned(),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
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
        lines.push(role_header_line(marker, "You", Color::Cyan, width));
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
        let meta = format_local_hhmm(&turn.created_at).map(|end_time| TurnEndMeta {
            end_time,
            duration: None,
        });
        let (header, badge, _) =
            assistant_header_line(" ", "Bot", Color::Green, width, meta.as_ref(), false);
        if let Some((col, badge_width)) = badge {
            copy_badge = Some((lines.len(), col, badge_width));
        }
        lines.push(header);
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
    copy_badge
}

#[derive(Debug, Clone)]
enum BotChatLineTarget {
    Entry(usize),
    Collapsed { key: String, anchor: usize },
}

struct BotChatLines {
    lines: Vec<Line<'static>>,
    targets: Vec<Option<BotChatLineTarget>>,
    anchors: HashMap<usize, (usize, usize)>,
    collapsed_anchors: HashMap<String, (usize, usize)>,
    /// `(line_index, turn_index, column, width)` of visible reply copy badges.
    copy_headers: Vec<(usize, usize, usize, usize)>,
    entry_count: usize,
}

impl BotChatLines {
    fn new() -> Self {
        Self {
            lines: Vec::new(),
            targets: Vec::new(),
            anchors: HashMap::new(),
            collapsed_anchors: HashMap::new(),
            copy_headers: Vec::new(),
            entry_count: 0,
        }
    }

    fn push(&mut self, line: Line<'static>, target: Option<BotChatLineTarget>) {
        self.lines.push(line);
        self.targets.push(target);
    }
}

fn build_chat_lines(
    modal: &mut crate::state::BotModal,
    width: usize,
    mode: TimelineMode,
) -> BotChatLines {
    let mut out = BotChatLines::new();
    if !modal.supported {
        out.push(
            Line::from(Span::styled(
                "  此主机不支持 Bot（需更新主机或连接支持 Bot 的 Host）",
                Style::default().fg(Color::Yellow),
            )),
            None,
        );
        return out;
    }
    if !modal.loaded && modal.loading {
        out.push(
            Line::from(Span::styled(
                "  加载 Bot 中…",
                Style::default().fg(Color::Gray),
            )),
            None,
        );
        return out;
    }
    let Some(bot) = &modal.bot else {
        out.push(
            Line::from(Span::styled(
                "  尚未设置 Bot",
                Style::default().fg(Color::Yellow),
            )),
            None,
        );
        out.push(
            Line::from(Span::styled(
                "  按 s 选择 provider / model 并启用 Bot",
                Style::default().fg(Color::Gray),
            )),
            None,
        );
        return out;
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
    out.push(Line::from(status_spans), None);
    if !bot.state.is_active() {
        out.push(
            Line::from(Span::styled(
                if bot.state.is_paused() {
                    "  Bot 已关闭（暂停）；到 Bot 设置开启或按 Space 恢复后可继续对话"
                } else {
                    "  Bot 当前不可用"
                },
                Style::default().fg(Color::Yellow),
            )),
            None,
        );
    }
    out.push(Line::from(""), None);
    if modal.turns.is_empty() {
        if modal.history_loading {
            out.push(
                Line::from(Span::styled(
                    "  加载对话中…",
                    Style::default().fg(Color::Gray),
                )),
                None,
            );
        } else if modal.history_loaded {
            out.push(
                Line::from(Span::styled(
                    "  发送一条消息，开始与 Bot 对话。",
                    Style::default().fg(Color::Gray),
                )),
                None,
            );
        }
    }
    let rows = bot_chat_rows(&modal.turns, mode, &modal.expanded_entries);
    for row in rows {
        let line_start = out.lines.len();
        match row {
            BotChatRow::Collapsed {
                start,
                end,
                key,
                count,
                expanded,
            } => {
                let selected = modal.selected_collapsed == Some(start)
                    || (!expanded
                        && modal
                            .selected_entry
                            .is_some_and(|selected| start <= selected && selected < end));
                let marker = if selected { "▌" } else { " " };
                let arrow = if expanded { "▾" } else { "▸" };
                let action = if expanded { "收起" } else { "展开" };
                let header =
                    format!("{marker}{arrow} ⋯ {count} 条工作区事件唤醒  <Enter {action}>");
                let style = Style::default().fg(Color::Gray).add_modifier(if selected {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                });
                out.push(
                    Line::from(Span::styled(fit_text(&header, width.max(1)), style)),
                    Some(BotChatLineTarget::Collapsed {
                        key: key.clone(),
                        anchor: start,
                    }),
                );
                out.collapsed_anchors
                    .insert(key, (line_start, 1));
                out.entry_count += 1;
                if expanded {
                    for index in start..end {
                        let child_start = out.lines.len();
                        let Some(turn) = modal.turns.get(index) else {
                            continue;
                        };
                        let selected =
                            modal.selected_entry == Some(index) && modal.selected_collapsed.is_none();
                        let mut turn_lines = Vec::new();
                        let copy_badge = push_turn_lines(
                            &mut turn_lines,
                            turn,
                            width,
                            &mut modal.markdown_cache,
                            selected,
                        );
                        let line_base = out.lines.len();
                        for line in turn_lines {
                            out.push(line, Some(BotChatLineTarget::Entry(index)));
                        }
                        if let Some((relative_line, col, badge_width)) = copy_badge {
                            out.copy_headers.push((
                                line_base + relative_line,
                                index,
                                col,
                                badge_width,
                            ));
                        }
                        let count_lines = (out.lines.len() - child_start).max(1);
                        out.anchors.insert(index, (child_start, count_lines));
                        out.entry_count += 1;
                    }
                } else {
                    out.push(Line::from(""), None);
                }
            }
            BotChatRow::Turn { index } => {
                let Some(turn) = modal.turns.get(index) else {
                    continue;
                };
                let selected =
                    modal.selected_entry == Some(index) && modal.selected_collapsed.is_none();
                let mut turn_lines = Vec::new();
                let copy_badge = push_turn_lines(
                    &mut turn_lines,
                    turn,
                    width,
                    &mut modal.markdown_cache,
                    selected,
                );
                let line_base = out.lines.len();
                for line in turn_lines {
                    out.push(line, Some(BotChatLineTarget::Entry(index)));
                }
                if let Some((relative_line, col, badge_width)) = copy_badge {
                    out.copy_headers.push((line_base + relative_line, index, col, badge_width));
                }
                let count_lines = (out.lines.len() - line_start).max(1);
                out.anchors.insert(index, (line_start, count_lines));
                out.entry_count += 1;
            }
        }
    }
    out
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
    Tickets,
    PauseToggle,
    WakeScopeOption(BotWakeScope),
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

fn push_wake_scope_section(
    out: &mut SettingsLines,
    modal: &crate::state::BotModal,
    raw_scope: &str,
    can_edit: bool,
    retired: bool,
    hovered: Option<&ClickKind>,
    width: usize,
) {
    out.push(Line::from(""));
    out.push_section("通知");
    if !can_edit {
        out.push(Line::from(Span::styled(
            fit_text(
                &format!("  通知唤醒范围: {}", BotWakeScope::display_label(raw_scope)),
                width,
            ),
            Style::default().fg(Color::Gray),
        )));
        let reason = if retired {
            "  （Bot 已移除，无法修改通知唤醒范围）"
        } else {
            "  （此主机不支持修改通知唤醒范围）"
        };
        out.push(Line::from(Span::styled(
            fit_text(reason, width),
            Style::default().fg(Color::DarkGray),
        )));
        return;
    }

    let saving = modal.wake_scope_pending.is_some();
    let focused = modal.wake_scope_focused;
    let header_prefix = if focused { "❯ " } else { "  " };
    let header_style = if focused {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };
    let mut header_spans = vec![Span::styled(
        format!("{header_prefix}通知唤醒范围"),
        header_style,
    )];
    if saving {
        header_spans.push(Span::styled("  保存中…", Style::default().fg(Color::Yellow)));
    } else {
        header_spans.push(Span::styled(
            "  [w 切换 · Tab 聚焦]",
            Style::default().fg(Color::DarkGray),
        ));
    }
    out.push(Line::from(header_spans));

    let effective = modal
        .wake_scope_pending
        .map(BotWakeScope::as_str)
        .unwrap_or(raw_scope);
    for scope in [BotWakeScope::Own, BotWakeScope::All] {
        let selected = effective == scope.as_str();
        let bullet = if selected { "●" } else { "○" };
        let prefix = if focused && selected { "❯ " } else { "  " };
        let text = fit_text(&format!("{prefix}{bullet} {}", scope.label()), width);
        let style = if selected {
            Style::default()
                .fg(if saving { Color::Yellow } else { Color::Green })
                .add_modifier(Modifier::BOLD)
        } else if focused {
            Style::default().fg(Color::White)
        } else {
            Style::default().fg(Color::Gray)
        };
        let mut line = Line::from(Span::styled(text, style));
        if !saving && hovered == Some(&ClickKind::BotWakeScopeOption(scope)) {
            apply_line_hover_bg(&mut line, width, false);
        }
        out.push_tagged(line, SettingsLineTag::WakeScopeOption(scope));
    }
    if BotWakeScope::parse(raw_scope).is_none() && modal.wake_scope_pending.is_none() {
        out.push(Line::from(Span::styled(
            fit_text(&format!("  当前值: {raw_scope}"), width),
            Style::default().fg(Color::Gray),
        )));
    }
    out.push_wrapped(
        "  ",
        BOT_WAKE_SCOPE_HINT,
        width,
        Style::default().fg(Color::DarkGray),
    );
    if saving {
        out.push(Line::from(Span::styled(
            "  正在保存通知唤醒范围…",
            Style::default().fg(Color::Yellow),
        )));
    }
    if let Some(error) = modal.wake_scope_error.as_deref() {
        out.push_wrapped("! ", error, width, Style::default().fg(Color::Red));
    }
}

struct BotSettingsCapabilities {
    supports_tickets: bool,
    supports_agent_configs: bool,
    can_edit_agent_configs: bool,
    can_edit_wake_scope: bool,
    pause_supported: bool,
}

fn build_settings_lines(
    modal: &crate::state::BotModal,
    capabilities: BotSettingsCapabilities,
    hovered: Option<&ClickKind>,
    width: usize,
) -> SettingsLines {
    let BotSettingsCapabilities {
        supports_tickets,
        supports_agent_configs,
        can_edit_agent_configs,
        can_edit_wake_scope,
        pause_supported,
    } = capabilities;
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
    let active = bot.state.is_active();
    let toggle_available = pause_supported && !modal.pending && (active || bot.state.is_paused());
    let toggle_label = if active {
        "[✓] 开启 Bot"
    } else {
        "[ ] 开启 Bot"
    };
    let toggle_color = if !pause_supported {
        Color::DarkGray
    } else if active {
        Color::Green
    } else {
        Color::Yellow
    };
    let mut toggle_style = Style::default()
        .fg(toggle_color)
        .add_modifier(Modifier::BOLD);
    if toggle_available && hovered == Some(&ClickKind::BotPauseToggle) {
        toggle_style = toggle_style.add_modifier(Modifier::UNDERLINED);
    }
    let mut toggle_spans = vec![
        Span::styled(format!("  {toggle_label}"), toggle_style),
        Span::styled(
            format!("  {} {}", bot.state.symbol(), bot.state.label()),
            Style::default()
                .fg(toggle_color)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if modal.pending {
        toggle_spans.push(Span::styled(
            "  提交中…",
            Style::default().fg(Color::Yellow),
        ));
    }
    let mut toggle_line = Line::from(toggle_spans);
    if toggle_available && hovered == Some(&ClickKind::BotPauseToggle) {
        apply_line_hover_bg(&mut toggle_line, width, false);
    }
    if toggle_available {
        out.push_tagged(toggle_line, SettingsLineTag::PauseToggle);
    } else {
        out.push(toggle_line);
    }
    if !pause_supported {
        out.push_wrapped(
            "  ",
            "（此主机不支持开启/关闭 Bot，请升级 aitd）",
            width,
            Style::default().fg(Color::DarkGray),
        );
    }
    if matches!(&bot.state, BotStateKind::Paused { reason } if reason == "directory_missing") {
        out.push_wrapped(
            "  ",
            "Workspace 目录缺失，Bot 无法开启；恢复目录后再试",
            width,
            Style::default().fg(Color::Yellow),
        );
    }
    out.push(Line::from(Span::styled(
        format!("  Provider · Model: {}", bot.execution.display()),
        Style::default().fg(Color::White),
    )));
    if supports_tickets {
        let (open, waiting) = count_open_tickets(&modal.tickets.summaries);
        let summary = if waiting > 0 {
            format!("  任务 (Tickets): 进行中 {open} 个 · {waiting} 个等待处理")
        } else {
            format!("  任务 (Tickets): 进行中 {open} 个")
        };
        let mut style = Style::default()
            .fg(if waiting > 0 { Color::Yellow } else { Color::Cyan })
            .add_modifier(Modifier::BOLD);
        if hovered == Some(&ClickKind::BotSettingsTickets) {
            style = style.add_modifier(Modifier::UNDERLINED);
        }
        out.push_tagged(
            Line::from(Span::styled(
                fit_text(&format!("{summary}  [查看任务] (t)"), width),
                style,
            )),
            SettingsLineTag::Tickets,
        );
    }
    if let Some(scope) = bot.wake_scope.as_deref() {
        if can_edit_wake_scope {
            push_wake_scope_section(
                &mut out,
                modal,
                scope,
                true,
                bot.state.is_retired(),
                hovered,
                width,
            );
        } else {
            let reason = if bot.state.is_retired() {
                "Bot 已移除，不可修改"
            } else {
                "此主机不支持修改"
            };
            out.push(Line::from(Span::styled(
                fit_text(
                    &format!(
                        "  通知唤醒范围: {}（{reason}）",
                        BotWakeScope::display_label(scope)
                    ),
                    width,
                ),
                Style::default().fg(Color::DarkGray),
            )));
        }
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

#[derive(Default)]
struct AgentConfigEditorLayout {
    search_area: Option<usize>,
    search_rows: Vec<(usize, usize)>,
    provider_rows: Vec<(usize, usize)>,
    model_rows: Vec<(usize, usize)>,
    wake_scope_rows: Vec<(usize, BotWakeScope)>,
}

fn build_agent_config_editor_lines(
    modal: &crate::state::BotModal,
    models_cache: &HashMap<String, Vec<ModelInfo>>,
    hovered: Option<&ClickKind>,
    width: usize,
) -> (Vec<Line<'static>>, AgentConfigEditorLayout) {
    let mut lines = Vec::new();
    let mut editor_layout = AgentConfigEditorLayout::default();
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
        return (lines, editor_layout);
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
            let focused = editor.field == BotAgentConfigField::Provider;
            let style = if selected {
                let mut style = Style::default()
                    .fg(if provider.available {
                        Color::Green
                    } else {
                        Color::Red
                    })
                    .add_modifier(Modifier::BOLD);
                if !focused {
                    style = style.bg(Color::Black);
                }
                style
            } else if provider.available {
                Style::default().fg(Color::White)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            let line_index = lines.len();
            editor_layout.provider_rows.push((line_index, index));
            let mut line = Line::from(Span::styled(fit_text(&text, width), style));
            if hovered == Some(&ClickKind::BotAgentConfigProviderRow(index)) {
                apply_line_hover_bg(&mut line, width, false);
            } else if selected && focused {
                apply_selected_line(&mut line, width);
            }
            lines.push(line);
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
    // Cross-provider model search (same interaction model as New Agent).
    editor_layout.search_area = Some(lines.len());
    let mut search_style = if editor.field == BotAgentConfigField::Search {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    if hovered == Some(&ClickKind::BotAgentConfigSearchArea) {
        search_style = search_style.add_modifier(Modifier::UNDERLINED);
    }
    let search_text = if editor.field == BotAgentConfigField::Search {
        format!("  ⌕ {}█", editor.search_filter)
    } else if editor.search_filter.is_empty() {
        "  ⌕ 搜索模型（跨全部服务提供方） [Tab]".to_owned()
    } else {
        format!("  ⌕ {}", editor.search_filter)
    };
    lines.push(Line::from(Span::styled(
        fit_text(&search_text, width),
        search_style,
    )));
    if editor.field == BotAgentConfigField::Search {
        let matches = editor.global_matches(models_cache);
        if matches.is_empty() {
            lines.push(Line::from(Span::styled(
                fit_text("  (无匹配模型)", width),
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            let window = 4usize;
            let selected = editor.search_idx.min(matches.len() - 1);
            let start = selected
                .saturating_sub(window.saturating_sub(1))
                .min(matches.len().saturating_sub(window));
            for (index, (provider, model)) in matches.iter().enumerate().skip(start).take(window) {
                let is_selected = index == selected;
                let text = format!(
                    "{} [{}] {}",
                    if is_selected { "❯" } else { " " },
                    provider,
                    model.display()
                );
                let style = if is_selected {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                let line_index = lines.len();
                editor_layout.search_rows.push((line_index, index));
                let mut line = Line::from(Span::styled(fit_text(&text, width), style));
                if hovered == Some(&ClickKind::BotAgentConfigSearchRow(index)) {
                    apply_line_hover_bg(&mut line, width, false);
                } else if is_selected {
                    apply_selected_line(&mut line, width);
                }
                lines.push(line);
            }
        }
    } else if editor.models.is_empty() {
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
            let focused = editor.field == BotAgentConfigField::Model;
            let style = if selected {
                let mut style = Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD);
                if !focused {
                    style = style.bg(Color::Black);
                }
                style
            } else {
                Style::default().fg(Color::White)
            };
            let line_index = lines.len();
            editor_layout.model_rows.push((line_index, index));
            let mut line = Line::from(Span::styled(fit_text(&text, width), style));
            if hovered == Some(&ClickKind::BotAgentConfigModelRow(index)) {
                apply_line_hover_bg(&mut line, width, false);
            } else if selected && focused {
                apply_selected_line(&mut line, width);
            }
            lines.push(line);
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
            let focused = editor.field == BotAgentConfigField::Thinking;
            let style = if selected {
                let mut style = Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD);
                if !focused {
                    style = style.bg(Color::Black);
                }
                style
            } else {
                Style::default().fg(Color::White)
            };
            let mut line = Line::from(Span::styled(fit_text(&text, width), style));
            if selected && focused {
                apply_selected_line(&mut line, width);
            }
            lines.push(line);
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
            let focused = editor.field == BotAgentConfigField::Mode;
            let style = if selected {
                let mut style = Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD);
                if !focused {
                    style = style.bg(Color::Black);
                }
                style
            } else {
                Style::default().fg(Color::White)
            };
            let mut line = Line::from(Span::styled(fit_text(&text, width), style));
            if selected && focused {
                apply_selected_line(&mut line, width);
            }
            lines.push(line);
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
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };
            let mut line = Line::from(Span::styled(fit_text(&text, width), style));
            if focused {
                apply_selected_line(&mut line, width);
            }
            lines.push(line);
        }
    }

    if modal.pending {
        lines.push(Line::from(Span::styled(
            "  正在保存…",
            Style::default().fg(Color::Yellow),
        )));
    }
    (lines, editor_layout)
}

fn build_editor_lines(
    modal: &crate::state::BotModal,
    models_cache: &HashMap<String, Vec<ModelInfo>>,
    supports_notifications: bool,
    hovered: Option<&ClickKind>,
    width: usize,
) -> (Vec<Line<'static>>, AgentConfigEditorLayout) {
    let mut lines = Vec::new();
    let mut editor_layout = AgentConfigEditorLayout::default();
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
        return (lines, editor_layout);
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
    let show_wake_scope = !editor.editing && supports_notifications;
    let list_window = if show_wake_scope { 3usize } else { 4usize };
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
        let window = list_window;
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
            let focused = editor.field == BotEditorField::Provider;
            let style = if selected {
                let mut style = Style::default()
                    .fg(if provider.available {
                        Color::Green
                    } else {
                        Color::Red
                    })
                    .add_modifier(Modifier::BOLD);
                if !focused {
                    style = style.bg(Color::Black);
                }
                style
            } else if provider.available {
                Style::default().fg(Color::White)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            let line_index = lines.len();
            editor_layout.provider_rows.push((line_index, index));
            let mut line = Line::from(Span::styled(fit_text(&text, width), style));
            if hovered == Some(&ClickKind::BotSelfModelProviderRow(index)) {
                apply_line_hover_bg(&mut line, width, false);
            } else if selected && focused {
                apply_selected_line(&mut line, width);
            }
            lines.push(line);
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
    // Cross-provider model search (same interaction model as New Agent).
    editor_layout.search_area = Some(lines.len());
    let mut search_style = if editor.field == BotEditorField::Search {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    if hovered == Some(&ClickKind::BotSelfModelSearchArea) {
        search_style = search_style.add_modifier(Modifier::UNDERLINED);
    }
    let search_text = if editor.field == BotEditorField::Search {
        format!("  ⌕ {}█", editor.search_filter)
    } else if editor.search_filter.is_empty() {
        "  ⌕ 搜索模型（跨全部服务提供方） [Tab]".to_owned()
    } else {
        format!("  ⌕ {}", editor.search_filter)
    };
    lines.push(Line::from(Span::styled(
        fit_text(&search_text, width),
        search_style,
    )));
    if editor.field == BotEditorField::Search {
        let matches = editor.global_matches(models_cache);
        if matches.is_empty() {
            let text = if editor.providers_loading || editor.models_loading {
                "  (加载中…)"
            } else {
                "  (无匹配模型)"
            };
            lines.push(Line::from(Span::styled(
                fit_text(text, width),
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            let window = list_window;
            let selected = editor.search_idx.min(matches.len() - 1);
            let start = selected
                .saturating_sub(window.saturating_sub(1))
                .min(matches.len().saturating_sub(window));
            for (index, (provider, model)) in matches.iter().enumerate().skip(start).take(window) {
                let is_selected = index == selected;
                let text = format!(
                    "{} [{}] {}",
                    if is_selected { "❯" } else { " " },
                    provider,
                    model.display()
                );
                let style = if is_selected {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                let line_index = lines.len();
                editor_layout.search_rows.push((line_index, index));
                let mut line = Line::from(Span::styled(fit_text(&text, width), style));
                if hovered == Some(&ClickKind::BotSelfModelSearchRow(index)) {
                    apply_line_hover_bg(&mut line, width, false);
                } else if is_selected {
                    apply_selected_line(&mut line, width);
                }
                lines.push(line);
            }
        }
    } else if editor.models.is_empty() {
        lines.push(Line::from(Span::styled(
            if editor.models_loading {
                "  (loading…)"
            } else {
                "  (provider 默认模型；无可用模型列表)"
            },
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        let window = list_window;
        let start = editor
            .model_idx
            .saturating_sub(window.saturating_sub(1))
            .min(editor.models.len().saturating_sub(window));
        for (index, model) in editor.models.iter().enumerate().skip(start).take(window) {
            let selected = index == editor.model_idx;
            let text = format!("{} {}", if selected { "❯" } else { " " }, model.display());
            let focused = editor.field == BotEditorField::Model;
            let style = if selected {
                let mut style = Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD);
                if !focused {
                    style = style.bg(Color::Black);
                }
                style
            } else {
                Style::default().fg(Color::White)
            };
            let line_index = lines.len();
            editor_layout.model_rows.push((line_index, index));
            let mut line = Line::from(Span::styled(fit_text(&text, width), style));
            if hovered == Some(&ClickKind::BotSelfModelModelRow(index)) {
                apply_line_hover_bg(&mut line, width, false);
            } else if selected && focused {
                apply_selected_line(&mut line, width);
            }
            lines.push(line);
        }
    }
    if show_wake_scope {
        lines.push(Line::from(Span::styled(
            "通知唤醒范围 [Tab]",
            label_style(editor.field == BotEditorField::WakeScope),
        )));
        for scope in [BotWakeScope::Own, BotWakeScope::All] {
            let selected = editor.wake_scope == scope;
            let focused = editor.field == BotEditorField::WakeScope;
            let mark = if selected && focused { "❯" } else { " " };
            let bullet = if selected { "●" } else { "○" };
            let text = format!("{mark} {bullet} {}", scope.label());
            let style = if selected {
                let mut style = Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD);
                if !focused {
                    style = style.bg(Color::Black);
                }
                style
            } else {
                Style::default().fg(Color::White)
            };
            let line_index = lines.len();
            editor_layout.wake_scope_rows.push((line_index, scope));
            let mut line = Line::from(Span::styled(fit_text(&text, width), style));
            if hovered == Some(&ClickKind::BotSetupWakeScope(scope)) {
                apply_line_hover_bg(&mut line, width, false);
            } else if selected && focused {
                apply_selected_line(&mut line, width);
            }
            lines.push(line);
        }
        push_wrapped_styled(
            &mut lines,
            "  ",
            BOT_WAKE_SCOPE_HINT,
            width,
            Style::default().fg(Color::DarkGray),
        );
    }
    if modal.pending {
        lines.push(Line::from(Span::styled(
            "  正在保存…",
            Style::default().fg(Color::Yellow),
        )));
    }
    (lines, editor_layout)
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
        let cursor_in_line = if cursor >= line_start && cursor <= line_end {
            Some(cursor - line_start)
        } else {
            None
        };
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

fn ticket_status_color(status: &str) -> Color {
    match status {
        "waiting" => Color::Yellow,
        "done" => Color::Green,
        "failed" => Color::Red,
        "cancelled" => Color::DarkGray,
        _ => Color::Cyan,
    }
}

#[derive(Debug, Clone)]
enum TicketListTag {
    Row(usize),
    ToggleClosed,
}

struct TicketListBuilt {
    lines: Vec<Line<'static>>,
    tags: Vec<Option<TicketListTag>>,
    selected_line_range: Option<(usize, usize)>,
}

fn push_ticket_summary_rows(
    out: &mut TicketListBuilt,
    index: usize,
    ticket: &BotTicketSummary,
    selected: bool,
    hovered: Option<&ClickKind>,
    width: usize,
) {
    let start_line = out.lines.len();
    let mark = if selected { "❯ " } else { "  " };
    let symbol = ticket_status_symbol(&ticket.status);
    let color = ticket_status_color(&ticket.status);
    let title_budget = width.saturating_sub(display_width(mark) + 2).max(1);
    let title_text = fit_text(&ticket.title, title_budget);
    let title_style = if selected {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else if ticket.status == "waiting" {
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };
    let mut header = Line::from(vec![
        Span::styled(mark, title_style),
        Span::styled(
            format!("{symbol} "),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(title_text, title_style),
    ]);
    if hovered == Some(&ClickKind::BotTicketRow(index)) {
        apply_line_hover_bg(&mut header, width, false);
    }
    out.lines.push(header);
    out.tags.push(Some(TicketListTag::Row(index)));

    let state_text = if ticket.status == "waiting" {
        ticket_waiting_label(ticket.waiting.as_ref())
    } else {
        ticket_status_label(&ticket.status)
    };
    let facts = format!(
        "    {state_text} · {} 个 Agent{}",
        ticket.assignments.len(),
        if ticket.pulls.is_empty() {
            String::new()
        } else {
            format!(" · {} 个 PR", ticket.pulls.len())
        }
    );
    let facts_style = if ticket.status == "waiting" {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default().fg(Color::Gray)
    };
    out.lines.push(Line::from(Span::styled(
        fit_text(&facts, width),
        facts_style,
    )));
    out.tags.push(Some(TicketListTag::Row(index)));

    if let Some(latest) = &ticket.latest_report {
        let body = latest.text.trim();
        let preview = if body.is_empty() {
            ticket_report_kind_label(&latest.kind).to_owned()
        } else {
            body.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let line_text = format!(
            "    {}: {preview}",
            ticket_report_source_label(&latest.source)
        );
        out.lines.push(Line::from(Span::styled(
            fit_text(&line_text, width),
            Style::default().fg(Color::DarkGray),
        )));
        out.tags.push(Some(TicketListTag::Row(index)));
    }
    if selected {
        out.selected_line_range = Some((start_line, out.lines.len()));
    }
}

fn build_tickets_list_lines(
    modal: &crate::state::BotModal,
    supported: bool,
    hovered: Option<&ClickKind>,
    width: usize,
) -> TicketListBuilt {
    let mut out = TicketListBuilt {
        lines: Vec::new(),
        tags: Vec::new(),
        selected_line_range: None,
    };

    if !supported {
        out.lines.push(Line::from(Span::styled(
            fit_text("  此主机不支持 Bot 任务（请升级 Host）", width),
            Style::default().fg(Color::Yellow),
        )));
        out.tags.push(None);
        return out;
    }
    if let Some(error) = modal.tickets.error.as_deref() {
        let mut buf = Vec::new();
        push_wrapped_styled(&mut buf, "! ", error, width, Style::default().fg(Color::Red));
        for line in buf {
            out.lines.push(line);
            out.tags.push(None);
        }
        out.lines.push(Line::from(""));
        out.tags.push(None);
    }
    if modal.tickets.loading && !modal.tickets.loaded {
        out.lines.push(Line::from(Span::styled(
            "  加载任务中…",
            Style::default().fg(Color::Gray),
        )));
        out.tags.push(None);
        return out;
    }

    let ordered = modal.tickets.ordered_summaries();
    let open: Vec<(usize, &BotTicketSummary)> = ordered
        .iter()
        .enumerate()
        .filter(|(_, t)| !is_ticket_closed(&t.status))
        .collect();
    let closed: Vec<(usize, &BotTicketSummary)> = ordered
        .iter()
        .enumerate()
        .filter(|(_, t)| is_ticket_closed(&t.status))
        .collect();

    let (open_count, waiting_count) = count_open_tickets(&ordered);
    let header_title = if waiting_count > 0 {
        format!("进行中（{open_count}，{waiting_count} 个等待处理）")
    } else {
        format!("进行中（{open_count}）")
    };
    let mut sec = Vec::new();
    push_section_title(&mut sec, &header_title);
    for line in sec {
        out.lines.push(line);
        out.tags.push(None);
    }

    if open.is_empty() {
        out.lines.push(Line::from(Span::styled(
            "  暂无进行中的任务",
            Style::default().fg(Color::DarkGray),
        )));
        out.tags.push(None);
    } else {
        for (idx, ticket) in open {
            push_ticket_summary_rows(
                &mut out,
                idx,
                ticket,
                idx == modal.tickets.selected,
                hovered,
                width,
            );
        }
    }

    if modal.tickets.include_closed {
        out.lines.push(Line::from(""));
        out.tags.push(None);
        let mut sec = Vec::new();
        push_section_title(&mut sec, &format!("已关闭（{}）", closed.len()));
        for line in sec {
            out.lines.push(line);
            out.tags.push(None);
        }
        if closed.is_empty() {
            out.lines.push(Line::from(Span::styled(
                if modal.tickets.loading {
                    "  加载已关闭任务中…"
                } else {
                    "  暂无已关闭的任务"
                },
                Style::default().fg(Color::DarkGray),
            )));
            out.tags.push(None);
        } else {
            for (idx, ticket) in closed {
                push_ticket_summary_rows(
                    &mut out,
                    idx,
                    ticket,
                    idx == modal.tickets.selected,
                    hovered,
                    width,
                );
            }
        }
    }

    out.lines.push(Line::from(""));
    out.tags.push(None);
    let toggle_label = if modal.tickets.include_closed {
        "  [隐藏已关闭任务] (c)"
    } else {
        "  [显示已关闭任务] (c)"
    };
    let mut toggle_style = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    if hovered == Some(&ClickKind::BotTicketToggleClosed) {
        toggle_style = toggle_style.add_modifier(Modifier::UNDERLINED);
    }
    out.lines.push(Line::from(Span::styled(toggle_label, toggle_style)));
    out.tags.push(Some(TicketListTag::ToggleClosed));

    out
}

struct TicketDetailBuilt {
    lines: Vec<Line<'static>>,
    agent_links: Vec<Option<String>>,
}

fn push_detail_line(
    out: &mut TicketDetailBuilt,
    line: Line<'static>,
    agent_link: Option<String>,
) {
    out.lines.push(line);
    out.agent_links.push(agent_link);
}

fn push_detail_markdown(
    out: &mut TicketDetailBuilt,
    cache: &mut MarkdownCache,
    text: &str,
    width: usize,
    prefix: &str,
    prefix_style: Style,
) {
    let before = out.lines.len();
    render_with_prefix(&mut out.lines, cache, text, width, prefix, prefix_style);
    out.agent_links.resize(out.lines.len(), None);
    if out.lines.len() == before {
        push_detail_line(out, Line::from(""), None);
    }
}

fn build_ticket_detail_lines(
    ticket: &BotTicket,
    workspace_id: &str,
    agent_names: &[(String, String)],
    markdown_cache: &mut MarkdownCache,
    hovered: Option<&ClickKind>,
    width: usize,
) -> TicketDetailBuilt {
    let mut out = TicketDetailBuilt {
        lines: Vec::new(),
        agent_links: Vec::new(),
    };
    let resolve_agent = |id: &str| -> String {
        agent_names
            .iter()
            .find(|(aid, _)| aid == id)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| format!("Agent {}", id.chars().take(8).collect::<String>()))
    };

    // Status line
    let status_color = ticket_status_color(&ticket.status);
    let status_text = if ticket.status == "waiting" {
        format!(
            "{} · {}",
            ticket_status_label(&ticket.status),
            ticket_waiting_label(ticket.waiting.as_ref())
        )
    } else {
        ticket_status_label(&ticket.status).to_owned()
    };
    push_detail_line(
        &mut out,
        Line::from(vec![
            Span::styled(
                format!(" {} ", ticket_status_symbol(&ticket.status)),
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                status_text,
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        None,
    );
    push_detail_line(&mut out, Line::from(""), None);

    // Waiting question (highlighted)
    if ticket.status == "waiting"
        && let Some(question) = ticket
            .waiting
            .as_ref()
            .and_then(|w| w.question.as_deref())
    {
        let mut sec = Vec::new();
        push_section_title(&mut sec, "等待回答的问题");
        for line in sec {
            push_detail_line(&mut out, line, None);
        }
        push_detail_markdown(
            &mut out,
            markdown_cache,
            question,
            width,
            "┃ ",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        );
        push_detail_line(&mut out, Line::from(""), None);
    }

    // Outcome (when closed)
    if is_ticket_closed(&ticket.status) {
        let mut sec = Vec::new();
        push_section_title(&mut sec, "结果");
        for line in sec {
            push_detail_line(&mut out, line, None);
        }
        if let Some(outcome) = ticket.outcome.as_deref() {
            push_detail_markdown(
                &mut out,
                markdown_cache,
                outcome,
                width,
                "│ ",
                Style::default().fg(Color::Green),
            );
        } else {
            push_detail_line(
                &mut out,
                Line::from(Span::styled(
                    "  （无结果说明）",
                    Style::default().fg(Color::DarkGray),
                )),
                None,
            );
        }
        push_detail_line(&mut out, Line::from(""), None);
    }

    // Request
    {
        let mut sec = Vec::new();
        push_section_title(&mut sec, "任务请求");
        for line in sec {
            push_detail_line(&mut out, line, None);
        }
        let body = if ticket.request.trim().is_empty() {
            ticket.title.as_str()
        } else {
            ticket.request.as_str()
        };
        push_detail_markdown(
            &mut out,
            markdown_cache,
            body,
            width,
            "  ",
            Style::default().fg(Color::Gray),
        );
        push_detail_line(&mut out, Line::from(""), None);
    }

    // Assigned Agents
    {
        let mut sec = Vec::new();
        push_section_title(&mut sec, "分配的 Agent");
        for line in sec {
            push_detail_line(&mut out, line, None);
        }
        if ticket.assignments.is_empty() {
            push_detail_line(
                &mut out,
                Line::from(Span::styled(
                    "  （暂无分配）",
                    Style::default().fg(Color::DarkGray),
                )),
                None,
            );
        } else {
            for assignment in &ticket.assignments {
                let name = resolve_agent(&assignment.agent_id);
                let in_workspace = assignment.workspace_id == workspace_id;
                if in_workspace {
                    let mut style = Style::default().fg(Color::Cyan);
                    if hovered == Some(&ClickKind::BotTicketAgent(assignment.agent_id.clone())) {
                        style = style.add_modifier(Modifier::UNDERLINED | Modifier::BOLD);
                    }
                    push_detail_line(
                        &mut out,
                        Line::from(Span::styled(
                            fit_text(&format!("  ↳ {name} [打开]"), width),
                            style,
                        )),
                        Some(assignment.agent_id.clone()),
                    );
                } else {
                    push_detail_line(
                        &mut out,
                        Line::from(Span::styled(
                            fit_text(&format!("  · {name}"), width),
                            Style::default().fg(Color::White),
                        )),
                        None,
                    );
                }
            }
        }
        push_detail_line(&mut out, Line::from(""), None);
    }

    // Followed Pull Requests
    if !ticket.pulls.is_empty() {
        let mut sec = Vec::new();
        push_section_title(&mut sec, "跟踪的 PR");
        for line in sec {
            push_detail_line(&mut out, line, None);
        }
        for pull in &ticket.pulls {
            let mut facts = vec![ticket_pull_state_label(&pull.state).to_owned()];
            if let Some(checks) = &pull.checks {
                if checks.failing > 0 {
                    facts.push(format!("{} 项检查失败", checks.failing));
                } else if checks.pending > 0 {
                    facts.push(format!("{} 项检查运行中", checks.pending));
                } else if checks.total > 0 {
                    facts.push(format!("{} 项检查通过", checks.total));
                }
            }
            push_detail_line(
                &mut out,
                Line::from(Span::styled(
                    fit_text(&format!("  #{} {}", pull.number, pull.title), width),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                )),
                None,
            );
            push_detail_line(
                &mut out,
                Line::from(Span::styled(
                    fit_text(&format!("    {}", facts.join(" · ")), width),
                    Style::default().fg(Color::Gray),
                )),
                None,
            );
            if !pull.url.is_empty() {
                push_detail_line(
                    &mut out,
                    Line::from(Span::styled(
                        fit_text(&format!("    {}", pull.url), width),
                        Style::default().fg(Color::DarkGray),
                    )),
                    None,
                );
            }
            if let Some(error) = pull.error.as_deref() {
                let mut buf = Vec::new();
                push_wrapped_styled(
                    &mut buf,
                    "    ! ",
                    error,
                    width,
                    Style::default().fg(Color::Red),
                );
                for line in buf {
                    push_detail_line(&mut out, line, None);
                }
            }
        }
        push_detail_line(&mut out, Line::from(""), None);
    }

    // Report History
    {
        let mut sec = Vec::new();
        push_section_title(&mut sec, "报告历史");
        for line in sec {
            push_detail_line(&mut out, line, None);
        }
        if ticket.reports.is_empty() {
            push_detail_line(
                &mut out,
                Line::from(Span::styled(
                    "  （暂无报告记录）",
                    Style::default().fg(Color::DarkGray),
                )),
                None,
            );
        } else {
            for report in &ticket.reports {
                let who = ticket_report_source_label(&report.source);
                let author = match report.agent_id.as_deref() {
                    Some(aid) => format!("{who} · {}", resolve_agent(aid)),
                    None => who.to_owned(),
                };
                let kind = ticket_report_kind_label(&report.kind);
                let moved = report
                    .status
                    .as_deref()
                    .map(|s| format!(" · 变更为 {}", ticket_status_label(s)))
                    .unwrap_or_default();
                let meta = format!("  {author} · {} · {kind}{moved}", report.at);
                push_detail_line(
                    &mut out,
                    Line::from(Span::styled(
                        fit_text(&meta, width),
                        Style::default().fg(Color::DarkGray),
                    )),
                    None,
                );
                if !report.text.trim().is_empty() {
                    push_detail_markdown(
                        &mut out,
                        markdown_cache,
                        &report.text,
                        width,
                        "  │ ",
                        Style::default().fg(Color::Gray),
                    );
                }
            }
        }
    }

    out
}

pub fn render_bot_chat(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
    focused: bool,
) -> (Option<Rect>, Option<Rect>) {
    let (host_id, workspace_title, supported, has_bot, running, initializing, latest_prompt, open_tickets, waiting_tickets) = {
        let Some(modal) = state.active_bot() else {
            return (None, None);
        };
        let (open, waiting) = count_open_tickets(&modal.tickets.summaries);
        (
            modal.host_id.clone(),
            modal.workspace_title.clone(),
            modal.supported,
            modal.bot.is_some(),
            modal.turns.iter().any(|turn| turn.is_pending()),
            !modal.loaded && modal.loading,
            latest_bot_user_prompt(&modal.turns),
            open,
            waiting,
        )
    };
    let (provider, status) = state
        .current_agent()
        .map(|agent| (agent.provider.clone(), agent.status.clone()))
        .unwrap_or_else(|| ("bot".to_owned(), "idle".to_owned()));
    let mode_label = state.timeline_mode.label();
    let title = if workspace_title.trim().is_empty() {
        format!(" Bot [{provider} · {status}] · {mode_label} ")
    } else {
        format!(" Bot: {workspace_title} [{provider} · {status}] · {mode_label} ")
    };

    let mut actions = Vec::new();
    let show_tickets = supported && has_bot && state.bot_supports_tickets(&host_id);
    let settings_label = " [设置] ";
    let available = area.width.saturating_sub(2) as usize;
    let tickets_action = if show_tickets {
        let label = if waiting_tickets > 0 {
            format!(" [任务 {waiting_tickets}待答·{open_tickets}] ")
        } else if open_tickets > 0 {
            format!(" [任务 {open_tickets}] ")
        } else {
            " [任务] ".to_owned()
        };
        let total = display_width(&label) + display_width(settings_label);
        if available >= total {
            Some(ConversationAction {
                label,
                color: if waiting_tickets > 0 {
                    Color::Yellow
                } else {
                    Color::Cyan
                },
                hovered: state.is_hovered(&ClickKind::BotTicketsButton),
            })
        } else {
            None
        }
    } else {
        None
    };
    let has_tickets_action = tickets_action.is_some();
    if let Some(action) = tickets_action {
        actions.push(action);
    }
    if supported {
        actions.push(ConversationAction {
            label: settings_label.to_owned(),
            color: Color::Cyan,
            hovered: state.is_hovered(&ClickKind::BotSettingsButton),
        });
    }

    let frame_layout = render_conversation_frame(
        frame,
        area,
        &title,
        focused,
        running,
        initializing,
        latest_prompt,
        state.animation_tick,
        &state.status_message,
        &actions,
        state.is_hovered(&ClickKind::QueuedStatus),
    );
    if let Some(rect) = frame_layout.status_click {
        state
            .layout
            .hit_map
            .push(HitLayer::Overlay, rect, ClickKind::QueuedStatus);
    }
    let (tickets_rect, settings_rect) = if has_tickets_action {
        (
            frame_layout.top_right_actions.first().copied().flatten(),
            frame_layout.top_right_actions.get(1).copied().flatten(),
        )
    } else {
        (
            None,
            frame_layout.top_right_actions.first().copied().flatten(),
        )
    };
    let inner = frame_layout.inner;
    if inner.width == 0 || inner.height == 0 {
        return (tickets_rect, settings_rect);
    }
    let width = inner.width as usize;
    let mode = state.timeline_mode;
    let hover_target = state.hover_target.clone();
    let (built, scroll, height) = {
        let Some(modal) = state.active_bot_mut() else {
            return (tickets_rect, settings_rect);
        };
        let built = build_chat_lines(modal, width, mode);
        let height = inner.height as usize;
        let total = built.lines.len();
        let max_scroll = total.saturating_sub(height);
        let scroll = if modal.follow {
            max_scroll
        } else {
            modal.scroll.min(max_scroll)
        };
        modal.scroll = scroll;
        modal.viewport_height = height;
        modal.total_lines = total;
        modal.entry_count = built.entry_count;
        (built, scroll, height)
    };
    if let Some(modal) = state.active_bot_mut() {
        modal.entry_anchors = built.anchors.clone();
        modal.collapsed_anchors = built.collapsed_anchors.clone();
    }
    let total = built.lines.len();
    let end = (scroll + height).min(total);
    let copy_headers = built.copy_headers.clone();
    let mut visible: Vec<Line<'static>> =
        built.lines.into_iter().skip(scroll).take(end.saturating_sub(scroll)).collect();
    let visible_targets: Vec<Option<BotChatLineTarget>> = built
        .targets
        .into_iter()
        .skip(scroll)
        .take(end.saturating_sub(scroll))
        .collect();
    let mut copy_buttons = Vec::new();
    for (line_index, turn_index, col, badge_width) in copy_headers {
        if line_index < scroll || line_index >= end || col + badge_width > width {
            continue;
        }
        let offset = line_index - scroll;
        if hover_target == Some(ClickKind::BotCopyReply(turn_index))
            && let Some(line) = visible.get_mut(offset)
        {
            for span in &mut line.spans {
                if span.content == COPY_BADGE {
                    span.style = span
                        .style
                        .bg(crate::ui::theme::active().hover_bg)
                        .fg(crate::ui::theme::active().hover_fg)
                        .add_modifier(Modifier::UNDERLINED);
                }
            }
        }
        copy_buttons.push((
            Rect::new(
                inner.x + col as u16,
                inner.y + offset as u16,
                badge_width as u16,
                1,
            ),
            turn_index,
        ));
    }
    if let Some(ClickKind::BotChatCollapsed { key: hovered_key, .. }) = hover_target.as_ref() {
        for (offset, target) in visible_targets.iter().enumerate() {
            if let Some(BotChatLineTarget::Collapsed { key, .. }) = target
                && key == hovered_key
                && let Some(line) = visible.get_mut(offset)
            {
                apply_line_hover_bg(line, width, true);
            }
        }
    }
    let mut file_links: Vec<(Rect, crate::file_links::FileLinkTarget)> = Vec::new();
    for (offset, line) in visible.iter_mut().enumerate() {
        let links =
            crate::file_links::scan_file_links(&crate::ui::markdown::line_text(line));
        if links.is_empty() {
            continue;
        }
        let base = file_links.len();
        let hovered_local = match hover_target.as_ref() {
            Some(ClickKind::FileLink(index))
                if *index >= base && *index < base + links.len() =>
            {
                Some(*index - base)
            }
            _ => None,
        };
        crate::ui::markdown::style_file_links(line, &links, hovered_local);
        for link in links {
            let x = inner.x.saturating_add(link.start_col as u16);
            let y = inner.y.saturating_add(offset as u16);
            file_links.push((Rect::new(x, y, link.width as u16, 1), link.target));
        }
    }
    frame.render_widget(Paragraph::new(visible), inner);
    for (offset, target) in visible_targets.iter().enumerate() {
        let Some(target) = target else {
            continue;
        };
        let y = inner.y.saturating_add(offset as u16);
        let rect = Rect::new(inner.x, y, inner.width, 1);
        match target {
            BotChatLineTarget::Entry(index) => {
                state.layout.hit_map.push(
                    HitLayer::Base,
                    rect,
                    ClickKind::BotChatEntry { index: *index },
                );
            }
            BotChatLineTarget::Collapsed { key, anchor } => {
                state.layout.hit_map.push(
                    HitLayer::Base,
                    rect,
                    ClickKind::BotChatCollapsed {
                        key: key.clone(),
                        anchor: *anchor,
                    },
                );
            }
        }
    }
    for (index, (rect, _)) in file_links.iter().enumerate() {
        state
            .layout
            .hit_map
            .push(HitLayer::Overlay, *rect, ClickKind::FileLink(index));
    }
    for (rect, turn_index) in &copy_buttons {
        state
            .layout
            .hit_map
            .push(HitLayer::Overlay, *rect, ClickKind::BotCopyReply(*turn_index));
    }
    state.layout.file_links = file_links;
    state.layout.bot_copy_buttons = copy_buttons;
    (tickets_rect, settings_rect)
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
        let focused = state.focus == Focus::Timeline && state.mode != InputMode::Insert;
        let _ = render_bot_chat(frame, area, state, focused);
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
    let pending = if view == BotPane::TicketDetail {
        modal.tickets.action_pending
    } else {
        modal.pending
    };
    let detail_title = modal.tickets.detail.as_ref().map(|t| t.title.clone());
    let ticket_input = modal.tickets.input_mode.clone();
    let ticket_closed = modal
        .tickets
        .detail
        .as_ref()
        .is_some_and(|t| is_ticket_closed(&t.status));
    let ticket_answerable = modal
        .tickets
        .detail
        .as_ref()
        .is_some_and(BotTicket::is_waiting_blocked)
        && state.bot_supports_ticket_answers(&modal.host_id);
    let wake_scope_focused = view == BotPane::Settings && modal.wake_scope_focused;
    let wake_scope_editable = view == BotPane::Settings
        && modal
            .bot
            .as_ref()
            .is_some_and(|bot| !bot.state.is_retired() && state.bot_can_edit_wake_scope(&modal.host_id, bot));
    let setup_has_wake_scope =
        view == BotPane::Setup && !editing && state.bot_supports_notifications(&modal.host_id);
    let title = bot_title(view, editing, &modal.workspace_title, detail_title.as_deref());
    let hints = hints_for(BotHintsContext {
        view,
        pending,
        ticket_input: ticket_input.as_ref(),
        ticket_closed,
        ticket_answerable,
        wake_scope_focused,
        wake_scope_editable,
        setup_has_wake_scope,
    });
    frame.render_widget(Clear, area);
    let focused = state.focus == Focus::Timeline && state.mode != InputMode::Insert;
    let (border_type, border_style, title_style) = if view == BotPane::ConfirmRemove {
        (
            if focused {
                ratatui::widgets::BorderType::Thick
            } else {
                ratatui::widgets::BorderType::Plain
            },
            if focused {
                Style::default().fg(Color::LightRed).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Red)
            },
            if focused {
                Style::default().bg(Color::Red).fg(Color::Black).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::LightRed).add_modifier(Modifier::BOLD)
            },
        )
    } else {
        (
            crate::ui::focus::focus_border_type(focused),
            crate::ui::focus::focus_border_style(focused),
            crate::ui::focus::focus_title_style(focused),
        )
    };
    let block = Block::bordered()
        .border_type(border_type)
        .title(Span::styled(title, title_style))
        .border_style(border_style);
    let (block, status_click) = crate::ui::timeline::with_bottom_titles(
        block,
        area,
        &state.status_message,
        None,
        true,
        state.is_hovered(&ClickKind::QueuedStatus),
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if let Some(rect) = status_click {
        state
            .layout
            .hit_map
            .push(HitLayer::Overlay, rect, ClickKind::QueuedStatus);
    }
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
            let hovered = state.hover_target.clone();
            let (lines, built_layout) = state
                .active_bot()
                .map(|modal| {
                    let host_id = modal.host_id.clone();
                    let cache = state.bot_catalog_models_for_host(&host_id);
                    let supports_notifications = state.bot_supports_notifications(&host_id);
                    build_editor_lines(
                        modal,
                        &cache,
                        supports_notifications,
                        hovered.as_ref(),
                        width,
                    )
                })
                .unwrap_or_else(|| (Vec::new(), AgentConfigEditorLayout::default()));
            let max = content_area.height as usize;
            let visible_count = lines.len().min(max);
            let visible: Vec<Line<'static>> = lines.into_iter().take(max).collect();
            let row_rect = |line_index: usize| Rect {
                x: content_area.x,
                y: content_area.y + line_index as u16,
                width: content_area.width,
                height: 1,
            };
            let search_area = built_layout
                .search_area
                .filter(|line| *line < visible_count)
                .map(row_rect);
            let search_rows: Vec<(Rect, usize)> = built_layout
                .search_rows
                .into_iter()
                .filter(|(line, _)| *line < visible_count)
                .map(|(line, index)| (row_rect(line), index))
                .collect();
            let provider_rows: Vec<(Rect, usize)> = built_layout
                .provider_rows
                .into_iter()
                .filter(|(line, _)| *line < visible_count)
                .map(|(line, index)| (row_rect(line), index))
                .collect();
            let model_rows: Vec<(Rect, usize)> = built_layout
                .model_rows
                .into_iter()
                .filter(|(line, _)| *line < visible_count)
                .map(|(line, index)| (row_rect(line), index))
                .collect();
            let wake_scope_rows: Vec<(Rect, BotWakeScope)> = built_layout
                .wake_scope_rows
                .into_iter()
                .filter(|(line, _)| *line < visible_count)
                .map(|(line, scope)| (row_rect(line), scope))
                .collect();
            state.layout.bot_self_model_search_area = search_area;
            state.layout.bot_self_model_search_rows = search_rows.clone();
            state.layout.bot_self_model_provider_rows = provider_rows.clone();
            state.layout.bot_self_model_model_rows = model_rows.clone();
            state.layout.bot_setup_wake_scope_rows = wake_scope_rows.clone();
            let hit_map = &mut state.layout.hit_map;
            hit_map.push_opt(HitLayer::Overlay, search_area, ClickKind::BotSelfModelSearchArea);
            for (rect, index) in search_rows {
                hit_map.push(HitLayer::Overlay, rect, ClickKind::BotSelfModelSearchRow(index));
            }
            for (rect, index) in provider_rows {
                hit_map.push(
                    HitLayer::Overlay,
                    rect,
                    ClickKind::BotSelfModelProviderRow(index),
                );
            }
            for (rect, index) in model_rows {
                hit_map.push(
                    HitLayer::Overlay,
                    rect,
                    ClickKind::BotSelfModelModelRow(index),
                );
            }
            for (rect, scope) in wake_scope_rows {
                hit_map.push(HitLayer::Overlay, rect, ClickKind::BotSetupWakeScope(scope));
            }
            frame.render_widget(Paragraph::new(visible), content_area);
        }
        BotPane::AgentConfigEdit => {
            let hovered = state.hover_target.clone();
            let (lines, built_layout) = state
                .active_bot()
                .map(|modal| {
                    let host_id = modal.host_id.clone();
                    let cache = state.bot_catalog_models_for_host(&host_id);
                    build_agent_config_editor_lines(modal, &cache, hovered.as_ref(), width)
                })
                .unwrap_or_else(|| (Vec::new(), AgentConfigEditorLayout::default()));
            let max = content_area.height as usize;
            let visible_count = lines.len().min(max);
            let visible: Vec<Line<'static>> = lines.into_iter().take(max).collect();
            let row_rect = |line_index: usize| Rect {
                x: content_area.x,
                y: content_area.y + line_index as u16,
                width: content_area.width,
                height: 1,
            };
            let search_area = built_layout
                .search_area
                .filter(|line| *line < visible_count)
                .map(row_rect);
            let search_rows: Vec<(Rect, usize)> = built_layout
                .search_rows
                .into_iter()
                .filter(|(line, _)| *line < visible_count)
                .map(|(line, index)| (row_rect(line), index))
                .collect();
            let provider_rows: Vec<(Rect, usize)> = built_layout
                .provider_rows
                .into_iter()
                .filter(|(line, _)| *line < visible_count)
                .map(|(line, index)| (row_rect(line), index))
                .collect();
            let model_rows: Vec<(Rect, usize)> = built_layout
                .model_rows
                .into_iter()
                .filter(|(line, _)| *line < visible_count)
                .map(|(line, index)| (row_rect(line), index))
                .collect();
            state.layout.bot_agent_config_search_area = search_area;
            state.layout.bot_agent_config_search_rows = search_rows.clone();
            state.layout.bot_agent_config_provider_rows = provider_rows.clone();
            state.layout.bot_agent_config_model_rows = model_rows.clone();
            let hit_map = &mut state.layout.hit_map;
            hit_map.push_opt(
                HitLayer::Overlay,
                search_area,
                ClickKind::BotAgentConfigSearchArea,
            );
            for (rect, index) in search_rows {
                hit_map.push(
                    HitLayer::Overlay,
                    rect,
                    ClickKind::BotAgentConfigSearchRow(index),
                );
            }
            for (rect, index) in provider_rows {
                hit_map.push(
                    HitLayer::Overlay,
                    rect,
                    ClickKind::BotAgentConfigProviderRow(index),
                );
            }
            for (rect, index) in model_rows {
                hit_map.push(
                    HitLayer::Overlay,
                    rect,
                    ClickKind::BotAgentConfigModelRow(index),
                );
            }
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
            let (
                supports_tickets,
                supports_agent_configs,
                can_edit_agent_configs,
                can_edit_wake_scope,
            ) = state
                .active_bot()
                .and_then(|modal| {
                    modal.bot.as_ref().map(|bot| {
                        (
                            state.bot_supports_tickets(&modal.host_id),
                            state.bot_supports_agent_configs(&modal.host_id, bot),
                            state.bot_can_edit_agent_configs(&modal.host_id, bot),
                            !bot.state.is_retired()
                                && state.bot_can_edit_wake_scope(&modal.host_id, bot),
                        )
                    })
                })
                .unwrap_or((false, false, false, false));
            let hovered = state.hover_target.clone();
            let built = state
                .active_bot()
                .map(|modal| {
                    build_settings_lines(
                        modal,
                        BotSettingsCapabilities {
                            supports_tickets,
                            supports_agent_configs,
                            can_edit_agent_configs,
                            can_edit_wake_scope,
                            pause_supported: state.bot_supports_pause_toggle(&modal.host_id),
                        },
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
                        state.layout.hit_map.push(
                            HitLayer::Base,
                            row_rect,
                            ClickKind::BotAgentConfigRow(index),
                        );
                        if let Some((start, end)) = edit_range
                            && start < content_area.width
                        {
                            let rect = Rect {
                                x: content_area.x + start,
                                y,
                                width: end
                                    .saturating_sub(start)
                                    .min(content_area.width - start),
                                height: 1,
                            };
                            state.layout.bot_agent_config_edit_btns.push((rect, index));
                            state.layout.hit_map.push(
                                HitLayer::Overlay,
                                rect,
                                ClickKind::BotAgentConfigEdit(index),
                            );
                        }
                        if let Some((start, end)) = remove_range
                            && start < content_area.width
                        {
                            let rect = Rect {
                                x: content_area.x + start,
                                y,
                                width: end
                                    .saturating_sub(start)
                                    .min(content_area.width - start),
                                height: 1,
                            };
                            state.layout.bot_agent_config_remove_btns.push((rect, index));
                            state.layout.hit_map.push(
                                HitLayer::Overlay,
                                rect,
                                ClickKind::BotAgentConfigRemove(index),
                            );
                        }
                    }
                    SettingsLineTag::Add => {
                        state.layout.bot_agent_config_add = Some(row_rect);
                        state.layout.hit_map.push(
                            HitLayer::Overlay,
                            row_rect,
                            ClickKind::BotAgentConfigAdd,
                        );
                    }
                    SettingsLineTag::ClearLegacy => {
                        state.layout.hit_map.push(
                            HitLayer::Overlay,
                            row_rect,
                            ClickKind::BotAgentConfigClearLegacy,
                        );
                    }
                    SettingsLineTag::Tickets => {
                        state.layout.hit_map.push(
                            HitLayer::Overlay,
                            row_rect,
                            ClickKind::BotSettingsTickets,
                        );
                    }
                    SettingsLineTag::PauseToggle => {
                        state.layout.bot_pause_toggle = Some(row_rect);
                        state.layout.hit_map.push(
                            HitLayer::Overlay,
                            row_rect,
                            ClickKind::BotPauseToggle,
                        );
                    }
                    SettingsLineTag::WakeScopeOption(scope) => {
                        state.layout.bot_wake_scope_rows.push((row_rect, scope));
                        state.layout.hit_map.push(
                            HitLayer::Overlay,
                            row_rect,
                            ClickKind::BotWakeScopeOption(scope),
                        );
                    }
                }
            }
            let visible: Vec<Line<'static>> =
                built.lines.into_iter().skip(scroll).take(height).collect();
            frame.render_widget(Paragraph::new(visible), content_area);
        }
        BotPane::Tickets => {
            let host_id = state
                .active_bot()
                .map(|modal| modal.host_id.clone())
                .unwrap_or_default();
            let supported = state.bot_supports_tickets(&host_id);
            let hovered = state.hover_target.clone();
            let built = state
                .active_bot()
                .map(|modal| build_tickets_list_lines(modal, supported, hovered.as_ref(), width))
                .unwrap_or(TicketListBuilt {
                    lines: Vec::new(),
                    tags: Vec::new(),
                    selected_line_range: None,
                });
            let total = built.lines.len();
            let height = content_area.height as usize;
            let max_scroll = total.saturating_sub(height);
            let scroll = match state.active_bot_mut() {
                Some(modal) => {
                    let mut scroll = modal.scroll.min(max_scroll);
                    if let Some((sel_start, sel_end)) = built.selected_line_range {
                        if sel_start < scroll {
                            scroll = sel_start;
                        } else if sel_end > scroll + height {
                            scroll = sel_end.saturating_sub(height);
                        }
                    }
                    scroll = scroll.min(max_scroll);
                    modal.scroll = scroll;
                    scroll
                }
                None => 0,
            };
            for (row_offset, tag) in built.tags.into_iter().skip(scroll).take(height).enumerate() {
                let Some(tag) = tag else {
                    continue;
                };
                let rect = Rect {
                    x: content_area.x,
                    y: content_area.y + row_offset as u16,
                    width: content_area.width,
                    height: 1,
                };
                match tag {
                    TicketListTag::Row(idx) => {
                        state.layout.hit_map.push(
                            HitLayer::Overlay,
                            rect,
                            ClickKind::BotTicketRow(idx),
                        );
                    }
                    TicketListTag::ToggleClosed => {
                        state.layout.hit_map.push(
                            HitLayer::Overlay,
                            rect,
                            ClickKind::BotTicketToggleClosed,
                        );
                    }
                }
            }
            let visible: Vec<Line<'static>> =
                built.lines.into_iter().skip(scroll).take(height).collect();
            frame.render_widget(Paragraph::new(visible), content_area);
        }
        BotPane::TicketDetail => {
            // Prepare bottom action/input panel lines first so we know how much height to reserve.
            let mut footer_lines: Vec<Line<'static>> = Vec::new();
            if let Some(modal) = state.active_bot() {
                if let Some(err) = modal.tickets.action_error.as_deref() {
                    push_wrapped_styled(
                        &mut footer_lines,
                        "! ",
                        err,
                        width,
                        Style::default().fg(Color::Red),
                    );
                }
                if modal.tickets.answer_queued_notice {
                    footer_lines.push(Line::from(Span::styled(
                        fit_text("回答已记录，worker 空闲后将自动投递。", width),
                        Style::default().fg(Color::Yellow),
                    )));
                }
                if modal.tickets.action_pending {
                    footer_lines.push(Line::from(Span::styled(
                        "  正在提交…",
                        Style::default().fg(Color::Yellow),
                    )));
                }
                match &modal.tickets.input_mode {
                    Some(BotTicketInputMode::Answer) => {
                        footer_lines.push(Line::from(Span::styled(
                            "回答 worker 问题：",
                            Style::default()
                                .fg(Color::Yellow)
                                .add_modifier(Modifier::BOLD),
                        )));
                        let text = modal.tickets.input.text().replace('\n', " ");
                        let prefix = "› ";
                        let budget = width.saturating_sub(display_width(prefix)).max(1);
                        let style = Style::default().fg(Color::White);
                        let mut spans = vec![Span::styled(prefix, style)];
                        spans.extend(cursor_line_spans(
                            &text,
                            modal.tickets.input.cursor(),
                            budget,
                            style,
                        ));
                        footer_lines.push(Line::from(spans));
                    }
                    Some(BotTicketInputMode::CloseOutcome { status }) => {
                        let prompt = match *status {
                            "done" => "完成说明（可选，直接 Enter 提交）：",
                            "cancelled" => "取消原因（可选，Enter 进入确认）：",
                            "failed" => "失败说明（可选，Enter 进入确认）：",
                            _ => "说明（可选）：",
                        };
                        footer_lines.push(Line::from(Span::styled(
                            prompt,
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD),
                        )));
                        let text = modal.tickets.input.text().replace('\n', " ");
                        let prefix = "› ";
                        let budget = width.saturating_sub(display_width(prefix)).max(1);
                        let style = Style::default().fg(Color::White);
                        let mut spans = vec![Span::styled(prefix, style)];
                        spans.extend(cursor_line_spans(
                            &text,
                            modal.tickets.input.cursor(),
                            budget,
                            style,
                        ));
                        footer_lines.push(Line::from(spans));
                    }
                    Some(BotTicketInputMode::ConfirmClose { status, outcome }) => {
                        let label = if *status == "cancelled" {
                            "确认取消此任务？"
                        } else {
                            "确认将此任务标记为失败？"
                        };
                        footer_lines.push(Line::from(Span::styled(
                            label,
                            Style::default()
                                .fg(Color::Red)
                                .add_modifier(Modifier::BOLD),
                        )));
                        if !outcome.is_empty() {
                            footer_lines.push(Line::from(Span::styled(
                                fit_text(&format!("  说明: {outcome}"), width),
                                Style::default().fg(Color::Gray),
                            )));
                        }
                    }
                    None => {}
                }
            }

            let footer_height = (footer_lines.len() as u16)
                .min(content_area.height.saturating_sub(1));
            let body_height = content_area.height.saturating_sub(footer_height);
            let body_area = Rect {
                height: body_height,
                ..content_area
            };
            let footer_area = Rect {
                y: content_area.y + body_height,
                height: footer_height,
                ..content_area
            };

            let (host_id, workspace_id, detail_opt, detail_loading, detail_error) =
                match state.active_bot() {
                    Some(modal) => (
                        modal.host_id.clone(),
                        modal.workspace_id.clone(),
                        modal.tickets.detail.clone(),
                        modal.tickets.detail_loading,
                        modal.tickets.detail_error.clone(),
                    ),
                    None => (String::new(), String::new(), None, false, None),
                };
            let hovered = state.hover_target.clone();
            let built = if let Some(ticket) = detail_opt {
                let mut agent_names = Vec::new();
                for a in &ticket.assignments {
                    agent_names.push((
                        a.agent_id.clone(),
                        state.bot_ticket_agent_name(&host_id, &a.agent_id),
                    ));
                }
                for r in &ticket.reports {
                    if let Some(aid) = r.agent_id.as_deref()
                        && !agent_names.iter().any(|(id, _)| id == aid)
                    {
                        agent_names
                            .push((aid.to_owned(), state.bot_ticket_agent_name(&host_id, aid)));
                    }
                }
                state
                    .active_bot_mut()
                    .map(|modal| {
                        build_ticket_detail_lines(
                            &ticket,
                            &workspace_id,
                            &agent_names,
                            &mut modal.markdown_cache,
                            hovered.as_ref(),
                            width,
                        )
                    })
                    .unwrap_or(TicketDetailBuilt {
                        lines: Vec::new(),
                        agent_links: Vec::new(),
                    })
            } else {
                let mut lines = Vec::new();
                if let Some(err) = detail_error.as_deref() {
                    push_wrapped_styled(&mut lines, "! ", err, width, Style::default().fg(Color::Red));
                } else if detail_loading {
                    lines.push(Line::from(Span::styled(
                        "  加载任务详情中…",
                        Style::default().fg(Color::Gray),
                    )));
                } else {
                    lines.push(Line::from(Span::styled(
                        "  未找到任务详情",
                        Style::default().fg(Color::DarkGray),
                    )));
                }
                let len = lines.len();
                TicketDetailBuilt {
                    lines,
                    agent_links: vec![None; len],
                }
            };

            let total = built.lines.len();
            let height = body_area.height as usize;
            let max_scroll = total.saturating_sub(height);
            let scroll = match state.active_bot_mut() {
                Some(modal) => {
                    let scroll = modal.tickets.detail_scroll.min(max_scroll);
                    modal.tickets.detail_scroll = scroll;
                    scroll
                }
                None => 0,
            };
            for (row_offset, link) in built
                .agent_links
                .into_iter()
                .skip(scroll)
                .take(height)
                .enumerate()
            {
                if let Some(agent_id) = link {
                    let rect = Rect {
                        x: body_area.x,
                        y: body_area.y + row_offset as u16,
                        width: body_area.width,
                        height: 1,
                    };
                    state.layout.hit_map.push(
                        HitLayer::Overlay,
                        rect,
                        ClickKind::BotTicketAgent(agent_id),
                    );
                }
            }
            let visible: Vec<Line<'static>> =
                built.lines.into_iter().skip(scroll).take(height).collect();
            frame.render_widget(Paragraph::new(visible), body_area);
            if footer_height > 0 {
                frame.render_widget(Paragraph::new(footer_lines), footer_area);
            }
        }
        BotPane::Chat => {
            let _ = render_bot_chat(frame, content_area, state, focused);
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
