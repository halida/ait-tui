use chrono::{DateTime, Local};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::history::{HistoryDateBucket, HistoryEntry};
use crate::state::{AppState, ClickKind, HistoryConfirmArchive, HistoryFocus};
use crate::ui::apply_line_hover_bg;
use crate::ui::composer::{cursor_line_spans, display_width};
use crate::ui::sidebar::{SidebarRenderResult, fit_text, render_top_menu, status_symbol};

pub fn render_history_sidebar(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    focused: bool,
) -> SidebarRenderResult {
    let header = Rect::new(area.x, area.y, area.width, 1.min(area.height));
    let Some(modal) = state.history_panel.as_deref() else {
        return SidebarRenderResult {
            header,
            ..Default::default()
        };
    };
    let border_style = if focused {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let raw_title = if modal.loading && modal.entries.is_empty() {
        " 历史 · 加载中… ".to_owned()
    } else if modal.hosts.len() > 1 {
        format!(
            " 历史 ({}) · {} ",
            modal.entries.len(),
            modal.host_filter_label()
        )
    } else {
        format!(" 历史 ({}) ", modal.entries.len())
    };
    let title = fit_text(&raw_title, area.width.saturating_sub(2) as usize);
    let block = Block::bordered()
        .title(Span::styled(
            title,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(border_style);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return SidebarRenderResult {
            header,
            ..Default::default()
        };
    }

    let (tasks_button, search_button, history_button, schedules_button, bot_button) =
        render_top_menu(frame, inner, state);
    let mut result = SidebarRenderResult {
        header,
        tasks_button,
        search_button,
        history_button,
        schedules_button,
        bot_button,
        ..Default::default()
    };
    if inner.height <= 1 {
        return result;
    }

    let body_area = Rect {
        x: inner.x,
        y: inner.y + 1,
        width: inner.width,
        height: inner.height - 1,
    };
    let width = body_area.width as usize;

    let hints: Vec<&'static str> = match modal.focus {
        HistoryFocus::Search => vec!["Enter应用 Esc返回 ^U清空"],
        HistoryFocus::List => {
            if body_area.height >= 8 {
                vec![
                    "Enter打开 /搜索 Tab主机 r刷新",
                    "a归档 u恢复 +更多 Esc返回",
                ]
            } else {
                vec!["Enter打开 /搜索 a归档 Esc返回"]
            }
        }
    };
    let mut footer_lines: Vec<Line<'static>> = Vec::new();
    if let Some(error) = modal.error.as_deref() {
        footer_lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    for hint in hints {
        footer_lines.push(Line::from(Span::styled(
            fit_text(hint, width),
            Style::default().fg(Color::DarkGray),
        )));
    }
    let footer_height = (footer_lines.len() as u16).min(body_area.height.saturating_sub(1));
    let footer_area = Rect {
        x: body_area.x,
        y: body_area.y + body_area.height.saturating_sub(footer_height),
        width: body_area.width,
        height: footer_height,
    };
    let mut content_top = body_area.y;
    let mut content_height = body_area.height.saturating_sub(footer_height);

    if modal.search_supported && content_height > 0 {
        let search_area = Rect {
            x: body_area.x,
            y: content_top,
            width: body_area.width,
            height: 1,
        };
        result.history_search = Some(search_area);
        let prefix = "搜索: ";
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
                fit_text("按 / 搜索历史", budget),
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
        x: body_area.x,
        y: content_top,
        width: body_area.width,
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
                fit_text("  加载历史中…", width),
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
                fit_text(&format!("  {empty_text}"), width),
                Style::default().fg(Color::Gray),
            )));
            if search_active {
                lines.push(Line::from(Span::styled(
                    fit_text("  按 x 清除搜索，或按 / 修改", width),
                    Style::default().fg(Color::DarkGray),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    fit_text("  按 r 刷新", width),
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
                fit_text("  匹配过多 — 请缩小搜索范围", width),
                Style::default().fg(Color::Yellow),
            )));
        } else if modal.loading_more() {
            lines.push(Line::from(Span::styled(
                fit_text("  加载更多中…", width),
                Style::default().fg(Color::Gray),
            )));
        } else if modal.any_has_more() {
            lines.push(Line::from(Span::styled(
                fit_text("  + 加载更多（按 + 或 =）", width),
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
                    result.history_rows.push((y, entry_index));
                }
            }
        }
    }
    frame.render_widget(Paragraph::new(footer_lines), footer_area);
    if let Some(confirm) = &modal.confirm_archive {
        render_confirm_archive(frame, body_area, confirm);
        result.history_search = None;
        result.history_rows.clear();
    }
    result
}

fn pad_selected_line(line: &mut Line<'static>, width: usize) {
    let used: usize = line
        .spans
        .iter()
        .map(|span| display_width(&span.content))
        .sum();
    if used < width {
        line.spans.push(Span::styled(
            " ".repeat(width - used),
            Style::default().bg(Color::DarkGray),
        ));
    }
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
    let selected_bg = selected.then_some(Color::DarkGray);
    let mut prefix_style = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let mut symbol_style = Style::default().fg(symbol_color);
    let mut title_style = if selected {
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };
    let mut badge_style = Style::default().fg(Color::Yellow);
    if let Some(bg) = selected_bg {
        prefix_style.bg = Some(bg);
        symbol_style.bg = Some(bg);
        title_style.bg = Some(bg);
        badge_style.bg = Some(bg);
    }

    let prefix = if selected { "▶ " } else { "  " };
    let symbol_text = format!("{symbol} ");
    let mut badges = String::new();
    if entry.is_archived() {
        badges.push_str(" [已归档]");
    }
    let pending = entry.agent.pending_count();
    if pending > 0 {
        badges.push_str(&format!(" [待处理 {pending}]"));
    }

    let fixed_w = display_width(prefix) + display_width(&symbol_text);
    let badge_w = display_width(&badges);
    let title_budget = width.saturating_sub(fixed_w + badge_w);
    let mut first = vec![
        Span::styled(prefix, prefix_style),
        Span::styled(symbol_text, symbol_style),
    ];
    if title_budget > 0 {
        first.push(Span::styled(
            fit_text(&entry.title(), title_budget),
            title_style,
        ));
        if !badges.is_empty() {
            first.push(Span::styled(badges, badge_style));
        }
    } else {
        let rest_budget = width.saturating_sub(fixed_w);
        first.push(Span::styled(
            fit_text(&format!("{}{badges}", entry.title()), rest_budget),
            title_style,
        ));
    }
    let mut title_line = Line::from(first);
    if hovered {
        apply_line_hover_bg(&mut title_line, width, false);
    } else if selected {
        pad_selected_line(&mut title_line, width);
    }
    lines.push(title_line);

    let mut meta = vec![entry.workspace_label()];
    let project = entry.project_label();
    if project != entry.workspace_label() {
        meta.push(project);
    }
    meta.push(host_label.to_owned());
    if let Some(branch) = entry.branch_label() {
        meta.push(branch.to_owned());
    }
    meta.push(entry.updated_at_display(now));
    let mut meta_style = Style::default().fg(if selected {
        Color::Gray
    } else {
        Color::DarkGray
    });
    if let Some(bg) = selected_bg {
        meta_style.bg = Some(bg);
    }
    let mut meta_line = Line::from(Span::styled(
        fit_text(&format!("  {}", meta.join(" · ")), width),
        meta_style,
    ));
    if hovered {
        apply_line_hover_bg(&mut meta_line, width, false);
    } else if selected {
        pad_selected_line(&mut meta_line, width);
    }
    lines.push(meta_line);
}

fn wrap_narrow_lines(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for raw in text.split('\n') {
        if raw.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut used = 0usize;
        for ch in raw.chars() {
            let w = UnicodeWidthChar::width(ch).unwrap_or(0);
            if !current.is_empty() && used + w > width {
                out.push(std::mem::take(&mut current));
                used = 0;
            }
            current.push(ch);
            used += w;
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn render_confirm_archive(frame: &mut Frame, area: Rect, confirm: &HistoryConfirmArchive) {
    let width = area.width.max(1);
    let height = area.height.min(11).max(6.min(area.height));
    let rect = Rect {
        x: area.x,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            fit_text(" 归档会话 ", width.saturating_sub(2) as usize),
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Red));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let w = inner.width as usize;
    let mut lines = Vec::new();
    for line in wrap_narrow_lines(&format!("“{}”仍在运行", confirm.title), w) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )));
    }
    for line in wrap_narrow_lines("归档会停止该 Agent。", w) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default().fg(Color::Yellow),
        )));
    }
    lines.push(Line::from(Span::styled(
        fit_text(&format!("主机: {}", confirm.host_label), w),
        Style::default().fg(Color::Gray),
    )));
    lines.push(Line::from(""));
    for line in wrap_narrow_lines("Enter/y 确认  Esc/n 取消", w) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines.truncate(inner.height as usize);
    frame.render_widget(Paragraph::new(lines), inner);
}
