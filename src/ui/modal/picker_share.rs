use super::*;

pub(super) fn wrap_command(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![text.to_owned()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if !current.is_empty() && display_width(&current) + display_width(&ch.to_string()) > width {
            lines.push(std::mem::take(&mut current));
        }
        current.push(ch);
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines
}

pub(super) fn render_share_file(
    frame: &mut Frame,
    area: Rect,
    modal: &ShareFileModal,
    hover_target: Option<&ClickKind>,
) -> ModalLayout {
    // Full-page width so the (long) transfer commands stay on one line;
    // height stays centered and capped.
    let height = area.height.min(14);
    let rect = Rect {
        x: area.x,
        y: area.y + area
            .height
            .saturating_sub(height) / 2,
        width: area.width,
        height,
    };
    let layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " Share File ",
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
    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(Span::styled(
        fit_text("在本地终端执行命令，把文件传到本机后附加到当前对话", width),
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        fit_text("命令已复制到剪贴板，在本地终端粘贴执行（未生效时手动复制）：", width),
        Style::default().fg(Color::Gray),
    )));
    for line in wrap_command(&modal.command, width) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default().fg(Color::Yellow),
        )));
    }
    lines.push(Line::from(Span::styled(
        fit_text("或通用版（把路径换成你要传的文件）：", width),
        Style::default().fg(Color::Gray),
    )));
    for line in wrap_command(&modal.generic_command, width) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default().fg(Color::Yellow),
        )));
    }
    lines.push(Line::from(Span::styled(
        fit_text(&format!("投递目录：{}", modal.drop_dir.display()), width),
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(""));
    match &modal.received {
        Some(received) => {
            lines.push(Line::from(Span::styled(
                fit_text(
                    &format!(
                        "已收到：{}（{}），按 Enter 确认附加到当前对话",
                        received.file_name,
                        format_file_size(received.size)
                    ),
                    width,
                ),
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            )));
        }
        None => {
            lines.push(Line::from(Span::styled(
                fit_text("等待文件到达…（在本地终端执行命令后回到这里）", width),
                Style::default().fg(Color::Gray),
            )));
        }
    }
    if let Some(error) = &modal.error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    let mut hint_style = Style::default().fg(Color::DarkGray);
    if hover_target == Some(&ClickKind::ShareFileConfirm) {
        hint_style = hint_style.add_modifier(Modifier::UNDERLINED);
    }
    lines.push(Line::from(Span::styled(
        fit_text("Enter / 点击窗口 确认附加   Esc 关闭", width),
        hint_style,
    )));
    let max_lines = inner.height as usize;
    if lines.len() > max_lines {
        lines.truncate(max_lines);
    }
    frame.render_widget(Paragraph::new(lines), inner);
    layout
}

pub(super) fn render_picker(
    frame: &mut Frame,
    area: Rect,
    modal: &PickerModal,
    hover_target: Option<&ClickKind>,
) -> ModalLayout {
    let rect = centered_rect(area, 72, 20);
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            format!(" {} ", modal.title),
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
    let mut lines: Vec<Line<'static>> = Vec::new();
    let filter_line = if modal.filter.is_empty() {
        "Filter: (type to filter…)"
    } else {
        modal.filter.as_str()
    };
    lines.push(Line::from(vec![Span::styled(
        if modal.filter.is_empty() {
            fit_text(filter_line, width)
        } else {
            fit_text(&format!("Filter: {}█", modal.filter), width)
        },
        if modal.filter.is_empty() {
            Style::default().fg(Color::DarkGray)
        } else {
            Style::default().fg(Color::Yellow)
        },
    )]));

    if modal.loading {
        lines.push(Line::from(Span::styled(
            "  Loading options…",
            Style::default().fg(Color::Yellow),
        )));
    } else if let Some(error) = &modal.error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("  Error: {error}"), width),
            Style::default().fg(Color::Red),
        )));
    } else {
        let filtered = modal.filtered_indices();
        if filtered.is_empty() {
            lines.push(Line::from(Span::styled(
                "  (no matching options)",
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            let window = (inner.height as usize).saturating_sub(2).max(1);
            let selected = modal.selected_idx.min(filtered.len() - 1);
            let start = selected
                .saturating_sub(window.saturating_sub(1))
                .min(filtered.len().saturating_sub(window));
            for (filtered_pos, &orig_idx) in filtered.iter().enumerate().skip(start).take(window) {
                let opt = &modal.options[orig_idx];
                let is_selected = filtered_pos == selected;
                let is_current = modal.current_id.as_deref() == Some(opt.id.as_str());
                let mark = if is_selected { "❯" } else { " " };
                let check = if is_current { " ✓" } else { "" };
                let text = format!("{mark} {}{check}", opt.display());
                let style = if is_selected {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else if is_current {
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                let row_y = inner.y + lines.len() as u16;
                if row_y < inner.y + inner.height {
                    layout.picker_rows.push((row_y, filtered_pos));
                }
                let mut line = Line::from(Span::styled(fit_text(&text, width), style));
                if hover_target == Some(&ClickKind::PickerChoice(filtered_pos)) {
                    apply_line_hover_bg(&mut line, width, false);
                } else if is_selected {
                    apply_selected_line(&mut line, width);
                }
                lines.push(line);
            }
        }
    }

    let max_lines = inner.height as usize;
    if lines.len() >= max_lines {
        lines.truncate(max_lines.saturating_sub(1));
    }
    let hint = if matches!(modal.kind, PickerKind::Subagent { .. }) {
        "↑/↓ j/k PgUp/PgDn 选择  点击或 Enter 确认  输入文字过滤  Esc 取消"
    } else {
        "↑/↓ PgUp/PgDn 选择  点击或 Enter 确认  输入文字过滤  Esc 取消"
    };
    lines.push(Line::from(Span::styled(
        fit_text(hint, width),
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(Paragraph::new(lines), inner);
    layout
}
