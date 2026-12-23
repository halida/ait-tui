use super::*;

use crate::state::QueuedMessageKind;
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

pub(super) fn render_queued_messages(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
) -> ModalLayout {
    let target = match &state.modal {
        Some(Modal::QueuedMessages(modal)) => modal.target.clone(),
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
    let mut lines: Vec<Line<'static>> = Vec::new();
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
                for (idx, item) in view.items.iter().enumerate() {
                    let color = item_color(item.kind);
                    lines.push(Line::from(Span::styled(
                        fit_text(
                            &format!(
                                "#{}/{} · {} · {} · {}",
                                idx + 1,
                                total,
                                item.kind.label(),
                                item.position_label,
                                queued_time_label(item.created_at.as_deref()),
                            ),
                            width,
                        ),
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    )));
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
    let height = inner.height as usize;
    let total_lines = lines.len();
    let max_scroll = total_lines.saturating_sub(height);
    let scroll = match &state.modal {
        Some(Modal::QueuedMessages(modal)) => modal.scroll.min(max_scroll),
        _ => 0,
    };
    if let Some(Modal::QueuedMessages(modal)) = &mut state.modal {
        modal.viewport_rows = height;
        modal.max_scroll = max_scroll;
        modal.scroll = scroll;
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
    let hint = fit_text(
        &format!("{position_hint}· Esc / Enter 关闭 · j/k ↑/↓ 滚动 · PgUp/PgDn 翻页 "),
        width,
    );
    let block = base.title_bottom(Line::from(Span::styled(
        hint,
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(block, rect);
    frame.render_widget(Paragraph::new(visible), inner);
    layout
}
