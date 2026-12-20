use chrono::{DateTime, Local};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::history::{HistoryDateBucket, HistoryEntry};
use crate::state::{AppState, ClickKind, HistoryConfirmArchive, HistoryFocus, Modal, ModalLayout};
use crate::ui::apply_line_hover_bg;
use crate::ui::composer::{cursor_line_spans, display_width};
use crate::ui::sidebar::{fit_text, status_symbol};

pub fn render_history(frame: &mut Frame, area: Rect, state: &AppState) -> ModalLayout {
    let mut layout = ModalLayout {
        rect: area,
        ..Default::default()
    };
    let Some(Modal::History(modal)) = state.modal.as_ref() else {
        return layout;
    };
    let title = if modal.loading && modal.entries.is_empty() {
        " 历史 · 加载中… ".to_owned()
    } else {
        let mut title = format!(
            " 历史 · {} 个会话 · 主机: {} ",
            modal.entries.len(),
            modal.host_filter_label()
        );
        if modal.search_supported && !modal.applied_search.trim().is_empty() {
            title.push_str(&format!("· 搜索: {} ", modal.applied_search.trim()));
        }
        title
    };
    frame.render_widget(Clear, area);
    let block = Block::bordered()
        .title(Span::styled(
            title,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }
    let width = inner.width as usize;

    let hints: Vec<&'static str> = match modal.focus {
        HistoryFocus::Search => vec![
            " 输入搜索  Enter 应用  Esc 返回列表  Ctrl+U 清空",
            " 支持粘贴 · ←/→ Home/End 移动光标",
        ],
        HistoryFocus::List => vec![
            " j/k 选择  Enter 打开  / 搜索  Tab 主机  r 刷新  + 加载更多",
            " a 归档  u 取消归档  x 清除搜索  Esc 关闭",
        ],
    };
    let mut footer_lines: Vec<Line<'static>> = Vec::new();
    if let Some(error) = modal.error.as_deref() {
        footer_lines.push(Line::from(Span::styled(
            fit_text(&format!(" ! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    for hint in hints {
        footer_lines.push(Line::from(Span::styled(
            fit_text(hint, width),
            Style::default().fg(Color::DarkGray),
        )));
    }
    let footer_height = (footer_lines.len() as u16).min(inner.height.saturating_sub(1));
    let footer_area = Rect {
        x: inner.x,
        y: inner.y + inner.height.saturating_sub(footer_height),
        width: inner.width,
        height: footer_height,
    };
    let mut content_top = inner.y;
    let mut content_height = inner.height.saturating_sub(footer_height);

    if modal.search_supported && content_height > 0 {
        let search_area = Rect {
            x: inner.x,
            y: content_top,
            width: inner.width,
            height: 1,
        };
        layout.search_area = Some(search_area);
        let prefix = " 搜索: ";
        let mut spans = vec![Span::styled(
            prefix,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )];
        let budget = width.saturating_sub(display_width(prefix)).max(1);
        if modal.focus == HistoryFocus::Search {
            spans.extend(cursor_line_spans(
                modal.search.text(),
                modal.search.cursor(),
                budget,
                Style::default().fg(Color::White),
            ));
        } else if modal.search.is_empty() {
            spans.push(Span::styled(
                fit_text("搜索历史（按 / 编辑）", budget),
                Style::default().fg(Color::DarkGray),
            ));
        } else {
            spans.push(Span::styled(
                fit_text(modal.search.text(), budget),
                Style::default().fg(Color::White),
            ));
        }
        let mut line = Line::from(spans);
        if state.is_hovered(&ClickKind::HistorySearch) {
            apply_line_hover_bg(&mut line, width, false);
        }
        frame.render_widget(Paragraph::new(vec![line]), search_area);
        content_top += 1;
        content_height -= 1;
    }

    let content_area = Rect {
        x: inner.x,
        y: content_top,
        width: inner.width,
        height: content_height,
    };
    let now = Local::now();
    let search_active = modal.search_supported && !modal.applied_search.trim().is_empty();
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut row_positions: Vec<(usize, usize)> = Vec::new();
    let mut selected_line: Option<usize> = None;

    if modal.entries.is_empty() {
        if modal.loading {
            lines.push(Line::from(Span::styled(
                "  加载历史中…",
                Style::default().fg(Color::Gray),
            )));
        } else {
            let empty_text = if search_active {
                "没有匹配的会话"
            } else if modal.host_filter != 0 {
                "该主机暂无会话"
            } else {
                "还没有会话"
            };
            lines.push(Line::from(Span::styled(
                format!("  {empty_text}"),
                Style::default().fg(Color::Gray),
            )));
            if search_active {
                lines.push(Line::from(Span::styled(
                    "  按 x 清除搜索，或按 / 修改搜索词",
                    Style::default().fg(Color::DarkGray),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    "  按 r 刷新",
                    Style::default().fg(Color::DarkGray),
                )));
            }
        }
    } else {
        let mut current_bucket: Option<HistoryDateBucket> = None;
        for (index, entry) in modal.entries.iter().enumerate() {
            let bucket = HistoryDateBucket::from_timestamp(entry.agent.updated_at.as_deref(), now);
            if current_bucket != Some(bucket) {
                current_bucket = Some(bucket);
                let count = modal
                    .entries
                    .iter()
                    .filter(|other| {
                        HistoryDateBucket::from_timestamp(other.agent.updated_at.as_deref(), now)
                            == bucket
                    })
                    .count();
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("▍{} ({count})", bucket.label()), width),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )));
            }
            let start_line = lines.len();
            push_entry_lines(
                &mut lines,
                entry,
                index == modal.selected,
                modal.host_label(&entry.host_id).as_str(),
                now,
                width,
                state.is_hovered(&ClickKind::HistoryRow(index)),
            );
            row_positions.push((start_line, index));
            if start_line + 1 < lines.len() {
                row_positions.push((start_line + 1, index));
            }
            if index == modal.selected {
                selected_line = Some(start_line);
            }
        }
        if search_active && modal.any_search_truncated() {
            lines.push(Line::from(Span::styled(
                "  匹配过多 — 请缩小搜索范围",
                Style::default().fg(Color::Yellow),
            )));
        } else if modal.loading_more() {
            lines.push(Line::from(Span::styled(
                "  加载更多中…",
                Style::default().fg(Color::Gray),
            )));
        } else if modal.any_has_more() {
            lines.push(Line::from(Span::styled(
                "  + 加载更多（按 + 或 =）",
                Style::default().fg(Color::DarkGray),
            )));
        }
    }

    let height = content_area.height as usize;
    let start = match selected_line {
        Some(line) if height > 0 && line >= height => (line + 2).saturating_sub(height),
        _ => 0,
    };
    let start = start.min(lines.len().saturating_sub(height.min(lines.len())));
    let visible: Vec<Line<'static>> = lines.into_iter().skip(start).take(height).collect();
    frame.render_widget(Paragraph::new(visible), content_area);
    if height > 0 {
        for (line_index, entry_index) in row_positions {
            if line_index >= start && line_index < start + height {
                let y = content_area.y + (line_index - start) as u16;
                if y < content_area.y + content_area.height {
                    layout.history_rows.push((y, entry_index));
                }
            }
        }
    }
    frame.render_widget(Paragraph::new(footer_lines), footer_area);
    if let Some(confirm) = &modal.confirm_archive {
        render_confirm_archive(frame, area, confirm);
    }
    layout
}

fn push_entry_lines(
    lines: &mut Vec<Line<'static>>,
    entry: &HistoryEntry,
    selected: bool,
    host_label: &str,
    now: DateTime<Local>,
    width: usize,
    hovered: bool,
) {
    let (symbol, symbol_color) = status_symbol(&entry.agent);
    let title_style = if selected {
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    };
    let mut first = vec![
        Span::styled(
            if selected { "▶ " } else { "  " },
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("{symbol} "), Style::default().fg(symbol_color)),
        Span::styled(entry.workspace_label(), Style::default().fg(Color::White)),
        Span::styled(" › ", Style::default().fg(Color::DarkGray)),
        Span::styled(entry.title(), title_style),
    ];
    if entry.is_archived() {
        first.push(Span::styled(
            " [已归档]",
            Style::default().fg(Color::Yellow),
        ));
    }
    let pending = entry.agent.pending_count();
    if pending > 0 {
        first.push(Span::styled(
            format!(" [待处理 {pending}]"),
            Style::default().fg(Color::Yellow),
        ));
    }
    let mut title_line = Line::from(first);
    if hovered {
        apply_line_hover_bg(&mut title_line, width, false);
    }
    lines.push(title_line);

    let mut meta = vec![entry.project_label(), host_label.to_owned()];
    if let Some(branch) = entry.branch_label() {
        meta.push(branch.to_owned());
    }
    meta.push(entry.updated_at_display(now));
    let mut meta_line = Line::from(Span::styled(
        fit_text(&format!("    {}", meta.join(" · ")), width),
        Style::default().fg(Color::DarkGray),
    ));
    if hovered {
        apply_line_hover_bg(&mut meta_line, width, false);
    }
    lines.push(meta_line);
}

fn render_confirm_archive(frame: &mut Frame, area: Rect, confirm: &HistoryConfirmArchive) {
    let width = area
        .width
        .saturating_sub(4)
        .min(64)
        .max(10.min(area.width))
        .min(area.width);
    let height = 9.min(area.height).max(6.min(area.height));
    let rect = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " 归档会话 ",
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Red));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let width = inner.width as usize;
    let lines = vec![
        Line::from(Span::styled(
            fit_text(&format!("“{}”仍在运行", confirm.title), width),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            fit_text("归档会停止该 Agent。", width),
            Style::default().fg(Color::Yellow),
        )),
        Line::from(Span::styled(
            fit_text(&format!("主机: {}", confirm.host_label), width),
            Style::default().fg(Color::Gray),
        )),
        Line::from(""),
        Line::from(Span::styled(
            fit_text("Enter / y 确认归档  Esc / n 取消", width),
            Style::default().fg(Color::DarkGray),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}
