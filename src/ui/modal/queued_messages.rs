use super::*;

use crate::state::QueuedMessageKind;
use crate::ui::composer::{Composer, cursor_line_spans};
use crate::ui::timeline::wrap_text;

fn queued_time_label(created_at: Option<&str>) -> String {
    created_at
        .and_then(crate::state::timeline::format_local_hhmm)
        .map(|time| format!("排队于 {time}"))
        .unwrap_or_else(|| "时间未知".to_owned())
}

fn item_color(kind: QueuedMessageKind) -> Color {
    match kind {
        QueuedMessageKind::NextTurn | QueuedMessageKind::BotQueued => Color::Yellow,
        QueuedMessageKind::NextStep => Color::Magenta,
        QueuedMessageKind::LocalPending
        | QueuedMessageKind::LocalQueued
        | QueuedMessageKind::BotPending => Color::Cyan,
    }
}

fn render_queued_editor(frame: &mut Frame, area: Rect, composer: &Composer) {
    let block = Block::bordered()
        .title(Span::styled(
            " 编辑排队消息 ",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ))
        .title_bottom(Line::from(Span::styled(
            " Enter/Ctrl+S 保存 · Alt+Enter 换行 · Esc 取消 ",
            Style::default().fg(Color::DarkGray),
        )))
        .border_style(Style::default().fg(Color::Yellow));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let text = composer.text();
    let cursor = composer.cursor().min(text.len());
    let mut lines_with_offsets: Vec<(usize, usize, &str)> = Vec::new();
    let mut start = 0usize;
    for chunk in text.split('\n') {
        let end = start + chunk.len();
        lines_with_offsets.push((start, end, chunk));
        start = end + 1;
    }
    let cursor_line_idx = lines_with_offsets
        .iter()
        .position(|&(s, e, _)| cursor >= s && cursor <= e)
        .unwrap_or(0);
    let max_lines = inner.height as usize;
    let scroll = cursor_line_idx.saturating_sub(max_lines.saturating_sub(1));
    let style = Style::default().fg(Color::White);
    let visible: Vec<Line<'static>> = lines_with_offsets
        .into_iter()
        .enumerate()
        .skip(scroll)
        .take(max_lines)
        .map(|(idx, (s, _, chunk))| {
            if idx == cursor_line_idx {
                let col = cursor.saturating_sub(s);
                Line::from(cursor_line_spans(chunk, col, inner.width as usize, style))
            } else {
                Line::from(Span::styled(
                    fit_text(chunk, inner.width as usize),
                    style,
                ))
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(visible), inner);
}

pub(super) fn render_queued_messages(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
) -> ModalLayout {
    let (target, selected_idx, editing, pending_action, modal_error) = match &state.modal {
        Some(Modal::QueuedMessages(modal)) => (
            modal.target.clone(),
            modal.selected_idx,
            modal.editing.clone(),
            modal.pending_action.clone(),
            modal.error.clone(),
        ),
        _ => return ModalLayout::default(),
    };
    let rect = centered_rect(area, 76, 28);
    let layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let base = Block::bordered()
        .title(Span::styled(
            " 排队消息 (Queued Messages) ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = base.inner(rect);
    if inner.width == 0 || inner.height == 0 {
        frame.render_widget(base, rect);
        return layout;
    }
    let width = inner.width as usize;
    let view = state.queued_messages_view(&target);
    let can_manage = view.as_ref().is_some_and(|v| v.can_manage);
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut selected_range: Option<(usize, usize)> = None;
    match view {
        Some(view) => {
            lines.push(Line::from(Span::styled(
                fit_text(
                    &format!("{}: {}", view.target_kind, view.target_title),
                    width,
                ),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )));
            lines.push(Line::from(Span::styled(
                fit_text(
                    &format!(
                        "ID: {} · Host: {} · {}",
                        view.target_id, view.host_id, view.detail
                    ),
                    width,
                ),
                Style::default().fg(Color::Gray),
            )));
            lines.push(Line::from(Span::styled(
                fit_text(&format!("排队消息: {} 条", view.items.len()), width),
                Style::default().fg(Color::White),
            )));
            if let Some(action) = pending_action.as_deref() {
                let label = match action {
                    "edit" => "正在提交编辑…",
                    "remove" => "正在移出队列…",
                    "steer" => "正在转为当前回合引导…",
                    _ => "正在更新队列…",
                };
                lines.push(Line::from(Span::styled(
                    fit_text(label, width),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )));
            }
            if let Some(err) = modal_error.as_deref() {
                for chunk in wrap_text(&format!("错误: {err}"), width) {
                    lines.push(Line::from(Span::styled(
                        chunk,
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                    )));
                }
            }
            if !view.snapshot_supported {
                for chunk in wrap_text(
                    "当前 Host 未上报队列快照，仅显示本客户端提交的排队消息。",
                    width,
                ) {
                    lines.push(Line::from(Span::styled(
                        chunk,
                        Style::default().fg(Color::DarkGray),
                    )));
                }
            }
            if view.items.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    fit_text("当前没有排队消息。", width),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )));
                for chunk in wrap_text(
                    "已发送或已开始执行的消息不在队列中；Ctrl+J 可在 Agent 运行时将消息排队到下一轮。",
                    width,
                ) {
                    lines.push(Line::from(Span::styled(
                        chunk,
                        Style::default().fg(Color::DarkGray),
                    )));
                }
            } else {
                lines.push(Line::from(""));
                let total = view.items.len();
                let clamped_selected = selected_idx.min(total - 1);
                for (idx, item) in view.items.iter().enumerate() {
                    let selected = view.can_manage && idx == clamped_selected;
                    let item_start = lines.len();
                    let color = item_color(item.kind);
                    let prefix = if selected { "❯ " } else { "" };
                    let mut header_line = Line::from(Span::styled(
                        fit_text(
                            &format!(
                                "{prefix}#{}/{} · {} · {} · {}",
                                idx + 1,
                                total,
                                item.kind.label(),
                                item.position_label,
                                queued_time_label(item.created_at.as_deref()),
                            ),
                            width,
                        ),
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ));
                    if selected {
                        apply_selected_line(&mut header_line, width);
                    }
                    lines.push(header_line);
                    let message_width = width.saturating_sub(2).max(1);
                    let text = if item.text.trim().is_empty() {
                        "(空消息)".to_owned()
                    } else {
                        item.text.clone()
                    };
                    for chunk in wrap_text(&text, message_width) {
                        lines.push(Line::from(Span::styled(
                            format!("  {chunk}"),
                            Style::default().fg(Color::White),
                        )));
                    }
                    let mut meta = format!("  Agent: {} ({})", view.target_title, view.target_id);
                    if item.image_count > 0 {
                        meta.push_str(&format!(" · 图片 {}", item.image_count));
                    }
                    if item.attachment_count > 0 {
                        meta.push_str(&format!(" · 附件 {}", item.attachment_count));
                    }
                    for chunk in wrap_text(&meta, width) {
                        lines.push(Line::from(Span::styled(
                            chunk,
                            Style::default().fg(Color::DarkGray),
                        )));
                    }
                    if selected {
                        selected_range = Some((item_start, lines.len()));
                    }
                    if idx + 1 < total {
                        lines.push(Line::from(""));
                    }
                }
            }
        }
        None => {
            lines.push(Line::from(Span::styled(
                fit_text("目标 Agent / Bot 已不可用或已关闭。", width),
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            )));
        }
    }

    let (list_area, editor_area) = if editing.is_some() && inner.height >= 8 {
        let editor_height = 6u16.min(inner.height.saturating_sub(3));
        let list_height = inner.height.saturating_sub(editor_height);
        (
            Rect::new(inner.x, inner.y, inner.width, list_height),
            Some(Rect::new(
                inner.x,
                inner.y + list_height,
                inner.width,
                editor_height,
            )),
        )
    } else {
        (inner, None)
    };
    let height = list_area.height as usize;
    let total_lines = lines.len();
    let max_scroll = total_lines.saturating_sub(height);
    let (mut scroll, follow_selection) = match &state.modal {
        Some(Modal::QueuedMessages(modal)) => (modal.scroll, modal.follow_selection),
        _ => (0, false),
    };
    if follow_selection
        && height > 0
        && let Some((start, end)) = selected_range
    {
        if start < scroll {
            scroll = start;
        } else if end > scroll + height {
            scroll = end.saturating_sub(height);
        }
    }
    scroll = scroll.min(max_scroll);
    if let Some(Modal::QueuedMessages(modal)) = &mut state.modal {
        modal.viewport_rows = height;
        modal.max_scroll = max_scroll;
        modal.scroll = scroll;
        modal.follow_selection = false;
    }
    let visible: Vec<Line<'static>> = lines.into_iter().skip(scroll).take(height).collect();
    let position_hint = if total_lines > height {
        format!(
            " {}-{} / {} ",
            scroll + 1,
            (scroll + height).min(total_lines),
            total_lines
        )
    } else {
        format!(" {total_lines} 行 ")
    };
    let hint = if can_manage {
        fit_text(
            &format!("{position_hint}· j/k ↑/↓ 选择 · e 编辑 · s 引导 · d 移除 · PgUp/PgDn 翻页 · Esc 关闭 "),
            width,
        )
    } else {
        fit_text(
            &format!("{position_hint}· Esc / Enter 关闭 · j/k ↑/↓ 滚动 · PgUp/PgDn 翻页 "),
            width,
        )
    };
    let block = base.title_bottom(Line::from(Span::styled(
        hint,
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(block, rect);
    frame.render_widget(Paragraph::new(visible), list_area);
    if let (Some(composer), Some(editor_rect)) = (editing.as_ref(), editor_area) {
        render_queued_editor(frame, editor_rect, composer);
    }
    layout
}
