use super::*;

use crate::side_questions::{SideTopic, SideTurnStatus};
use crate::state::SideQuestionCompose;
use crate::ui::composer::Composer;
use crate::ui::timeline::wrap_text;

fn status_style(status: SideTurnStatus) -> Style {
    let color = match status {
        SideTurnStatus::Running => Color::Yellow,
        SideTurnStatus::Complete => Color::Green,
        SideTurnStatus::Cancelled => Color::Gray,
        SideTurnStatus::Error => Color::Red,
        SideTurnStatus::Interrupted => Color::Magenta,
    };
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

fn render_compose_box(frame: &mut Frame, area: Rect, compose: &SideQuestionCompose) {
    let title = if compose.record_id.is_some() {
        " 继续追问 (Follow-up) "
    } else {
        " 新侧边追问 (/btw) "
    };
    let block = Block::bordered()
        .title(Span::styled(
            title,
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ))
        .title_bottom(Line::from(Span::styled(
            " Enter/Ctrl+S 提交 · Alt+Enter 换行 · Esc 取消 ",
            Style::default().fg(Color::DarkGray),
        )))
        .border_style(Style::default().fg(Color::Yellow));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let composer: &Composer = &compose.composer;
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

fn build_detail_lines(topic: &SideTopic, width: usize) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let latest = topic.latest_status();
    let mut meta = format!("状态: {}", latest.label_zh());
    if let Some(strategy) = topic.strategy.as_deref() {
        meta.push_str(&format!(" · {strategy}"));
    }
    if topic.truncated {
        meta.push_str(" · 已截断");
    }
    lines.push(Line::from(Span::styled(
        fit_text(&meta, width),
        status_style(latest),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Q:",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    for chunk in wrap_text(&topic.question, width) {
        lines.push(Line::from(Span::styled(
            chunk,
            Style::default().fg(Color::White),
        )));
    }
    lines.push(Line::from(""));
    if !topic.answer.trim().is_empty() {
        lines.push(Line::from(Span::styled(
            "A:",
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )));
        for chunk in wrap_text(&topic.answer, width) {
            lines.push(Line::from(Span::styled(
                chunk,
                Style::default().fg(Color::White),
            )));
        }
    } else if topic.status.is_running() {
        lines.push(Line::from(Span::styled(
            "思考中…",
            Style::default().fg(Color::Yellow),
        )));
    } else if let Some(err) = topic.error.as_deref() {
        for chunk in wrap_text(&format!("错误: {err}"), width) {
            lines.push(Line::from(Span::styled(
                chunk,
                Style::default().fg(Color::Red),
            )));
        }
    } else {
        lines.push(Line::from(Span::styled(
            "(暂无回答)",
            Style::default().fg(Color::DarkGray),
        )));
    }

    for (idx, turn) in topic.follow_ups.iter().enumerate() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(
                format!("── 追问 #{} ", idx + 1),
                Style::default().fg(Color::DarkGray),
            ),
            Span::styled(turn.status.label_zh(), status_style(turn.status)),
        ]));
        for chunk in wrap_text(&format!("Q: {}", turn.question), width) {
            lines.push(Line::from(Span::styled(
                chunk,
                Style::default().fg(Color::White),
            )));
        }
        if !turn.answer.trim().is_empty() {
            for chunk in wrap_text(&format!("A: {}", turn.answer), width) {
                lines.push(Line::from(Span::styled(
                    chunk,
                    Style::default().fg(Color::White),
                )));
            }
        } else if turn.status.is_running() {
            lines.push(Line::from(Span::styled(
                "思考中…",
                Style::default().fg(Color::Yellow),
            )));
        } else if let Some(err) = turn.error.as_deref() {
            for chunk in wrap_text(&format!("错误: {err}"), width) {
                lines.push(Line::from(Span::styled(
                    chunk,
                    Style::default().fg(Color::Red),
                )));
            }
        }
    }
    lines
}

pub(super) fn render_side_questions(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
) -> ModalLayout {
    let snapshot = match &state.modal {
        Some(Modal::SideQuestions(modal)) => modal.clone(),
        _ => return ModalLayout::default(),
    };
    let effective = state.effective_side_questions(&snapshot);
    let rect = centered_rect(area, 96, 30);
    let layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);

    let title_suffix = if snapshot.submitting {
        " · 提交中…"
    } else if snapshot.cancelling {
        " · 取消中…"
    } else if snapshot.loading {
        " · 加载中…"
    } else {
        ""
    };
    let base = Block::bordered()
        .title(Span::styled(
            format!(" 侧边追问 (/btw){title_suffix} "),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .title_bottom(Line::from(Span::styled(
            fit_text(
                " j/k 选择 · Tab 切详情 · n 新追问 · f 继续追问 · x 取消 · Y 复制 · r 刷新 · Esc 关闭 ",
                rect.width.saturating_sub(2) as usize,
            ),
            Style::default().fg(Color::DarkGray),
        )))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = base.inner(rect);
    frame.render_widget(base, rect);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }

    let mut content_area = inner;
    let error_banner = snapshot
        .error
        .as_deref()
        .or_else(|| effective.as_ref().and_then(|s| s.error.as_deref()))
        .map(str::to_owned);
    if let Some(err) = error_banner.as_deref()
        && content_area.height > 2
    {
        let err_rect = Rect::new(content_area.x, content_area.y, content_area.width, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                fit_text(&format!("提示: {err}"), err_rect.width as usize),
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ))),
            err_rect,
        );
        content_area.y += 1;
        content_area.height = content_area.height.saturating_sub(1);
    }

    let editor_rect = if snapshot.compose.is_some() && content_area.height >= 8 {
        let editor_height = 5u16.min(content_area.height.saturating_sub(4));
        let main_height = content_area.height.saturating_sub(editor_height);
        let er = Rect::new(
            content_area.x,
            content_area.y + main_height,
            content_area.width,
            editor_height,
        );
        content_area.height = main_height;
        Some(er)
    } else {
        None
    };

    let (list_rect, detail_rect) = if content_area.width >= 68 {
        let left_w = ((content_area.width as usize) * 32 / 100).clamp(20, 34) as u16;
        let right_w = content_area.width.saturating_sub(left_w);
        (
            Rect::new(content_area.x, content_area.y, left_w, content_area.height),
            Rect::new(
                content_area.x + left_w,
                content_area.y,
                right_w,
                content_area.height,
            ),
        )
    } else {
        let top_h = (content_area.height / 3).max(4).min(content_area.height);
        let bottom_h = content_area.height.saturating_sub(top_h);
        (
            Rect::new(content_area.x, content_area.y, content_area.width, top_h),
            Rect::new(
                content_area.x,
                content_area.y + top_h,
                content_area.width,
                bottom_h,
            ),
        )
    };

    let records = effective
        .as_ref()
        .map(|s| s.records.as_slice())
        .unwrap_or(&[]);
    let selected_idx = if records.is_empty() {
        0
    } else {
        snapshot.selected_idx.min(records.len() - 1)
    };

    // Left / top topic list
    let list_border = if !snapshot.focus_detail {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let list_block = Block::bordered()
        .title(Span::styled(
            format!(" 主题 ({}) ", records.len()),
            list_border,
        ))
        .border_style(list_border);
    let list_inner = list_block.inner(list_rect);
    frame.render_widget(list_block, list_rect);

    let list_height = list_inner.height as usize;
    let mut list_scroll = snapshot.list_scroll;
    if records.is_empty() {
        if list_inner.width > 0 && list_inner.height > 0 {
            let msg = if snapshot.loading {
                "加载中…"
            } else if snapshot.submitting {
                "正在提交侧边追问…"
            } else {
                "暂无追问，按 n 发起"
            };
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    fit_text(msg, list_inner.width as usize),
                    Style::default().fg(Color::DarkGray),
                ))),
                list_inner,
            );
        }
        list_scroll = 0;
    } else if list_height > 0 {
        let max_list_scroll = records.len().saturating_sub(list_height);
        if snapshot.follow_selection {
            if selected_idx < list_scroll {
                list_scroll = selected_idx;
            } else if selected_idx >= list_scroll + list_height {
                list_scroll = selected_idx + 1 - list_height;
            }
        }
        list_scroll = list_scroll.min(max_list_scroll);
        let list_width = list_inner.width as usize;
        let visible_items: Vec<Line<'static>> = records
            .iter()
            .enumerate()
            .skip(list_scroll)
            .take(list_height)
            .map(|(idx, topic)| {
                let selected = idx == selected_idx;
                let status = topic.latest_status();
                let prefix = if selected { "❯ " } else { "  " };
                let badge = match status {
                    SideTurnStatus::Running => "…",
                    SideTurnStatus::Complete => "✓",
                    SideTurnStatus::Cancelled => "×",
                    SideTurnStatus::Error => "!",
                    SideTurnStatus::Interrupted => "~",
                };
                let label = format!("{prefix}{badge} {}", topic.display_title());
                let mut line = Line::from(Span::styled(
                    fit_text(&label, list_width),
                    if selected {
                        status_style(status)
                    } else {
                        Style::default().fg(Color::White)
                    },
                ));
                if selected {
                    apply_selected_line(&mut line, list_width);
                }
                line
            })
            .collect();
        frame.render_widget(Paragraph::new(visible_items), list_inner);
    }

    // Right / bottom detail panel
    let detail_border = if snapshot.focus_detail {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let detail_block = Block::bordered()
        .title(Span::styled(" 回答详情 ", detail_border))
        .border_style(detail_border);
    let detail_inner = detail_block.inner(detail_rect);
    frame.render_widget(detail_block, detail_rect);

    let detail_height = detail_inner.height as usize;
    let detail_width = detail_inner.width as usize;
    let detail_lines: Vec<Line<'static>> = if let Some(topic) = records.get(selected_idx) {
        build_detail_lines(topic, detail_width.max(1))
    } else if snapshot.submitting {
        vec![Line::from(Span::styled(
            "正在提交侧边追问…",
            Style::default().fg(Color::Yellow),
        ))]
    } else if let Some(reason) = effective
        .as_ref()
        .and_then(|s| s.unavailable_reason.as_deref())
    {
        wrap_text(&format!("暂不可用: {reason}"), detail_width.max(1))
            .into_iter()
            .map(|chunk| Line::from(Span::styled(chunk, Style::default().fg(Color::Yellow))))
            .collect()
    } else {
        vec![Line::from(Span::styled(
            "选择左侧主题查看问答详情，或按 n 发起新侧边追问。",
            Style::default().fg(Color::DarkGray),
        ))]
    };
    let detail_max_scroll = detail_lines.len().saturating_sub(detail_height);
    let detail_scroll = snapshot.detail_scroll.min(detail_max_scroll);
    if detail_inner.width > 0 && detail_inner.height > 0 {
        let visible: Vec<Line<'static>> = detail_lines
            .into_iter()
            .skip(detail_scroll)
            .take(detail_height)
            .collect();
        frame.render_widget(Paragraph::new(visible), detail_inner);
    }

    if let (Some(compose), Some(er)) = (snapshot.compose.as_ref(), editor_rect) {
        render_compose_box(frame, er, compose);
    }

    if let Some(Modal::SideQuestions(modal)) = &mut state.modal {
        modal.selected_idx = selected_idx;
        modal.list_scroll = list_scroll;
        modal.list_viewport_rows = list_height;
        modal.detail_scroll = detail_scroll;
        modal.detail_viewport_rows = detail_height;
        modal.detail_max_scroll = detail_max_scroll;
        modal.follow_selection = false;
    }

    layout
}
