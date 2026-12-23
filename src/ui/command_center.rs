use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::command_center::CommandCenterItem;
use crate::state::{AppState, ClickKind, CommandCenterScope, Modal, ModalLayout};
use crate::ui::apply_line_hover_bg;
use crate::ui::apply_selected_line;
use crate::ui::composer::{cursor_line_spans, display_width};
use crate::ui::sidebar::fit_text;

fn centered_rect(area: Rect, max_width: u16, max_height: u16) -> Rect {
    let width = area
        .width
        .saturating_sub(4)
        .min(max_width)
        .max(16.min(area.width));
    let height = area
        .height
        .saturating_sub(4)
        .min(max_height)
        .max(8.min(area.height));
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width: width.min(area.width),
        height: height.min(area.height),
    }
}

pub fn render_command_center(frame: &mut Frame, area: Rect, state: &mut AppState) -> ModalLayout {
    let rect = centered_rect(area, 86, 26);
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    let sections = state.command_center_sections();
    let flat_items: Vec<CommandCenterItem> = sections
        .iter()
        .flat_map(|s| s.items.iter().cloned())
        .collect();
    let selected_idx = state.command_center_selected_index(&flat_items);

    let Some(Modal::CommandCenter(modal)) = state.modal.as_ref() else {
        return layout;
    };

    let scope = modal.scope;
    let file_loading = modal.file_loading;
    let file_supported = modal.file_supported;
    let file_has_cwd = modal.file_cwd.is_some();
    let file_error = modal.file_error.clone();
    let query_text = modal.query.text().to_owned();
    let query_cursor = modal.query.cursor();
    let prev_scroll = modal.scroll;

    let title = match (scope, file_loading) {
        (CommandCenterScope::All, true) => " 搜索 / 命令面板 · 搜索文件中… ",
        (CommandCenterScope::All, false) => " 搜索 / 命令面板 ",
        (CommandCenterScope::Files, true) => " 搜索 · 文件 · 加载中… ",
        (CommandCenterScope::Files, false) => " 搜索 · 文件 ",
    };

    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            title,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }

    let width = inner.width as usize;

    // Top row: search input + scope toggle badge on the right.
    let scope_badge = format!("[{}]", scope.label());
    let scope_badge_w = display_width(&scope_badge);
    let search_area = Rect {
        x: inner.x,
        y: inner.y,
        width: inner.width,
        height: 1,
    };
    layout.search_area = Some(search_area);
    let theme = crate::ui::theme::active();
    let mut scope_style = Style::default().fg(if scope == CommandCenterScope::Files {
        Color::Yellow
    } else {
        Color::Cyan
    });
    scope_style = scope_style.add_modifier(Modifier::BOLD);
    if state.is_hovered(&ClickKind::CommandCenterScope) {
        scope_style = scope_style.bg(theme.hover_bg).fg(theme.hover_fg);
    }

    let show_scope_badge = width > scope_badge_w + 8;
    if show_scope_badge {
        layout.command_center_scope = Some(Rect {
            x: inner.x + inner.width.saturating_sub(scope_badge_w as u16),
            y: inner.y,
            width: scope_badge_w as u16,
            height: 1,
        });
    }

    let prefix = " > ";
    let prefix_w = display_width(prefix);
    let input_budget = if show_scope_badge {
        width.saturating_sub(prefix_w + scope_badge_w + 1).max(1)
    } else {
        width.saturating_sub(prefix_w).max(1)
    };
    let mut input_spans = vec![Span::styled(
        prefix,
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )];
    if query_text.is_empty() {
        let placeholder = match scope {
            CommandCenterScope::All => "搜索 Workspace / Agent / 动作 / 文件…",
            CommandCenterScope::Files => "输入文件名或路径搜索当前工作区…",
        };
        // Draw cursor block at start + muted placeholder
        input_spans.push(Span::styled(
            " ",
            Style::default().fg(Color::Black).bg(Color::White),
        ));
        let rest_budget = input_budget.saturating_sub(1);
        if rest_budget > 0 {
            input_spans.push(Span::styled(
                fit_text(placeholder, rest_budget),
                Style::default().fg(Color::DarkGray),
            ));
        }
    } else {
        input_spans.extend(cursor_line_spans(
            &query_text,
            query_cursor,
            input_budget,
            Style::default().fg(Color::White),
        ));
    }
    if show_scope_badge {
        let used: usize = input_spans
            .iter()
            .map(|s| display_width(&s.content))
            .sum();
        let pad = width.saturating_sub(used + scope_badge_w);
        if pad > 0 {
            input_spans.push(Span::raw(" ".repeat(pad)));
        }
        input_spans.push(Span::styled(scope_badge, scope_style));
    }
    let mut input_line = Line::from(input_spans);
    if state.is_hovered(&ClickKind::CommandCenterSearch) {
        apply_line_hover_bg(&mut input_line, width, false);
    }
    frame.render_widget(Paragraph::new(vec![input_line]), search_area);

    if inner.height <= 1 {
        return layout;
    }

    // Reserve 1 line for divider and 1 line for footer hint when space allows.
    let mut content_top = inner.y + 1;
    let mut content_height = inner.height.saturating_sub(1);

    if content_height >= 3 {
        let divider_area = Rect {
            x: inner.x,
            y: content_top,
            width: inner.width,
            height: 1,
        };
        let divider = "─".repeat(width);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                divider,
                Style::default().fg(Color::DarkGray),
            ))),
            divider_area,
        );
        content_top += 1;
        content_height -= 1;
    }

    let footer_height = if content_height >= 2 { 1 } else { 0 };
    let list_height = content_height.saturating_sub(footer_height);
    let list_area = Rect {
        x: inner.x,
        y: content_top,
        width: inner.width,
        height: list_height,
    };

    // Build list lines
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut item_line_map: Vec<(usize, usize)> = Vec::new();
    let mut selected_line: Option<usize> = None;

    if flat_items.is_empty() {
        if scope == CommandCenterScope::Files {
            if !file_supported {
                lines.push(Line::from(Span::styled(
                    fit_text(
                        "  当前主机不支持文件搜索（需升级 daemon 支持 directory.suggestions.request）",
                        width,
                    ),
                    Style::default().fg(Color::Yellow),
                )));
            } else if !file_has_cwd {
                lines.push(Line::from(Span::styled(
                    fit_text("  未选中 Workspace，无法搜索文件", width),
                    Style::default().fg(Color::Gray),
                )));
            } else if file_loading {
                lines.push(Line::from(Span::styled(
                    fit_text("  正在搜索当前工作区文件…", width),
                    Style::default().fg(Color::Gray),
                )));
            } else if let Some(err) = file_error.as_deref() {
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("  文件搜索失败: {err}"), width),
                    Style::default().fg(Color::Red),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    fit_text("  没有匹配的文件", width),
                    Style::default().fg(Color::Gray),
                )));
            }
        } else if file_loading {
            lines.push(Line::from(Span::styled(
                fit_text("  正在搜索文件…", width),
                Style::default().fg(Color::Gray),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                fit_text("  没有匹配结果", width),
                Style::default().fg(Color::Gray),
            )));
            lines.push(Line::from(Span::styled(
                fit_text("  按 Ctrl+U 清空搜索，或按 Tab 切换文件搜索", width),
                Style::default().fg(Color::DarkGray),
            )));
        }
    } else {
        let mut flat_index = 0usize;
        for section in &sections {
            lines.push(Line::from(Span::styled(
                fit_text(&format!("▍{} ({})", section.title, section.items.len()), width),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )));
            for item in &section.items {
                let is_selected = selected_idx == Some(flat_index);
                let is_hovered = state.is_hovered(&ClickKind::CommandCenterRow(flat_index));
                let line_idx = lines.len();
                if is_selected {
                    selected_line = Some(line_idx);
                }
                lines.push(render_item_line(item, width, is_selected, is_hovered));
                item_line_map.push((line_idx, flat_index));
                flat_index += 1;
            }
        }
        if file_loading {
            lines.push(Line::from(Span::styled(
                fit_text("  正在搜索当前工作区文件…", width),
                Style::default().fg(Color::DarkGray),
            )));
        } else if let Some(err) = file_error.as_deref() {
            lines.push(Line::from(Span::styled(
                fit_text(&format!("  ! 文件搜索失败: {err}"), width),
                Style::default().fg(Color::Red),
            )));
        } else if scope == CommandCenterScope::All
            && !query_text.trim().is_empty()
            && !file_supported
            && file_has_cwd
        {
            lines.push(Line::from(Span::styled(
                fit_text("  (当前主机不支持文件搜索)", width),
                Style::default().fg(Color::DarkGray),
            )));
        }
    }

    // Viewport scrolling keeping selected line visible.
    let visible_height = list_height as usize;
    let mut scroll = prev_scroll.min(lines.len().saturating_sub(visible_height));
    if let Some(sel) = selected_line
        && visible_height > 0
    {
        if sel < scroll {
            // Also reveal section header directly above if applicable.
            scroll = sel.saturating_sub(1);
        } else if sel >= scroll + visible_height {
            scroll = sel + 1 - visible_height;
        }
    }
    if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
        modal.scroll = scroll;
    }

    if visible_height > 0 {
        let end = (scroll + visible_height).min(lines.len());
        let visible = lines[scroll..end].to_vec();
        frame.render_widget(Paragraph::new(visible), list_area);

        for (line_idx, item_idx) in item_line_map {
            if line_idx >= scroll && line_idx < end {
                let y = list_area.y + (line_idx - scroll) as u16;
                layout.command_center_rows.push((y, item_idx));
            }
        }
    }

    if footer_height > 0 {
        let footer_area = Rect {
            x: inner.x,
            y: inner.y + inner.height.saturating_sub(1),
            width: inner.width,
            height: 1,
        };
        let hint = match scope {
            CommandCenterScope::All => {
                " ↑↓/Alt+jk PgUp/PgDn 选择  Enter 执行/打开  Ctrl+I 插入@路径  Tab 切文件  Esc 关闭"
            }
            CommandCenterScope::Files => {
                " ↑↓/Alt+jk PgUp/PgDn 选择  Enter 打开文件  Ctrl+I 插入@路径  Tab 返回全部  Esc 关闭"
            }
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                fit_text(hint, width),
                Style::default().fg(Color::DarkGray),
            ))),
            footer_area,
        );
    }

    layout
}

fn render_item_line(
    item: &CommandCenterItem,
    width: usize,
    selected: bool,
    hovered: bool,
) -> Line<'static> {
    let marker = if selected { "❯ " } else { "  " };
    let marker_style = if selected {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let (icon, icon_color, title, subtitle, shortcut) = match item {
        CommandCenterItem::Action {
            title,
            subtitle,
            shortcut,
            ..
        } => (
            "▸ ",
            Color::Cyan,
            title.clone(),
            subtitle.clone().unwrap_or_default(),
            shortcut.clone(),
        ),
        CommandCenterItem::Workspace {
            title, subtitle, ..
        } => ("◆ ", Color::Blue, title.clone(), subtitle.clone(), None),
        CommandCenterItem::Agent {
            title,
            subtitle,
            status,
            is_subagent,
            ..
        } => {
            let (sym, color) = agent_status_symbol(status);
            let display_title = if *is_subagent {
                format!("↳ {title}")
            } else {
                title.clone()
            };
            (sym, color, display_title, subtitle.clone(), None)
        }
        CommandCenterItem::File {
            name, directory, ..
        } => ("F ", Color::Green, name.clone(), directory.clone(), None),
    };

    let icon_str = if matches!(item, CommandCenterItem::Agent { .. }) {
        format!("{icon} ")
    } else {
        icon.to_owned()
    };

    let shortcut_tag = shortcut.map(|s| format!("[{s}]"));
    let shortcut_w = shortcut_tag
        .as_deref()
        .map_or(0, |s| display_width(s) + 1);
    let prefix_w = display_width(marker) + display_width(&icon_str);
    let show_shortcut = shortcut_tag.is_some() && width > prefix_w + shortcut_w + 10;
    let body_budget = if show_shortcut {
        width.saturating_sub(prefix_w + shortcut_w)
    } else {
        width.saturating_sub(prefix_w)
    };

    let title_style = if selected {
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };

    let mut spans = vec![
        Span::styled(marker.to_owned(), marker_style),
        Span::styled(icon_str, Style::default().fg(icon_color)),
    ];

    let title_fitted = fit_text(&title, body_budget);
    let title_w = display_width(&title_fitted);
    spans.push(Span::styled(title_fitted, title_style));

    if !subtitle.is_empty() && body_budget > title_w + 4 {
        let sep = " · ";
        let sep_w = display_width(sep);
        let sub_budget = body_budget.saturating_sub(title_w + sep_w);
        if sub_budget > 0 {
            spans.push(Span::styled(sep, Style::default().fg(Color::DarkGray)));
            spans.push(Span::styled(
                fit_text(&subtitle, sub_budget),
                Style::default().fg(Color::DarkGray),
            ));
        }
    }

    if show_shortcut && let Some(tag) = shortcut_tag {
        let used: usize = spans.iter().map(|s| display_width(&s.content)).sum();
        let tag_w = display_width(&tag);
        let pad = width.saturating_sub(used + tag_w);
        if pad > 0 {
            spans.push(Span::raw(" ".repeat(pad)));
        }
        spans.push(Span::styled(tag, Style::default().fg(Color::DarkGray)));
    }

    let mut line = Line::from(spans);
    if selected {
        apply_selected_line(&mut line, width);
    } else if hovered {
        apply_line_hover_bg(&mut line, width, false);
    }
    line
}

fn agent_status_symbol(status: &str) -> (&'static str, Color) {
    match status {
        "running" => ("●", Color::Green),
        "idle" => ("○", Color::Gray),
        "error" => ("✕", Color::Red),
        "initializing" => ("◌", Color::Yellow),
        "closed" => ("·", Color::DarkGray),
        _ => ("○", Color::Gray),
    }
}
