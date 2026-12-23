use super::*;

pub(super) fn render_rewind(
    frame: &mut Frame,
    area: Rect,
    modal: &crate::rewind::RewindModal,
    hover_target: Option<&ClickKind>,
) -> ModalLayout {
    use crate::rewind::RewindStep;

    let theme = crate::ui::theme::active();
    let rect = centered_rect(area, 70, 17);
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let border_color = match modal.step {
        RewindStep::SelectMode => Color::Yellow,
        RewindStep::Confirm => Color::Red,
    };
    let block = Block::bordered()
        .title(Span::styled(
            " 回退到此消息 (Rewind) ",
            Style::default()
                .fg(border_color)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(border_color));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }

    let width = inner.width as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();

    let preview = if modal.message_preview.is_empty() {
        "(空消息)"
    } else {
        modal.message_preview.as_str()
    };
    lines.push(Line::from(Span::styled(
        fit_text(&format!("目标消息: “{preview}”"), width),
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        fit_text("警告：此操作无法撤销。", width),
        Style::default()
            .fg(Color::Red)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(""));

    match modal.step {
        RewindStep::SelectMode => {
            lines.push(Line::from(Span::styled(
                "选择回退范围：",
                Style::default().fg(Color::Cyan),
            )));
            for (idx, mode) in modal.options.iter().enumerate() {
                let selected = idx == modal.selected_idx;
                let hovered = hover_target == Some(&ClickKind::RewindOption(idx));
                let mark = if selected { "❯" } else { " " };
                let label = format!("{mark} [{}] {} ({})", idx + 1, mode.label(), mode.as_str());
                let style = if selected {
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                let row_y = inner.y + lines.len() as u16;
                if row_y < inner.y + inner.height {
                    layout.rewind_rows.push((row_y, idx));
                }
                let mut line = Line::from(Span::styled(fit_text(&label, width), style));
                if hovered {
                    apply_line_hover_bg(&mut line, width, false);
                } else if selected {
                    apply_selected_line(&mut line, width);
                }
                lines.push(line);
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("      {}", mode.impact_summary()), width),
                    Style::default().fg(Color::Gray),
                )));
            }
            if let Some(error) = &modal.error {
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("! {error}"), width),
                    Style::default().fg(Color::Red),
                )));
            }
            let footer_y = inner.y + lines.len() as u16;
            if footer_y < inner.y + inner.height {
                let cancel_label = "[取消 (Esc)]";
                let cancel_w = display_width(cancel_label);
                let mut cancel_style = Style::default().fg(Color::Gray);
                if hover_target == Some(&ClickKind::RewindCancel) {
                    cancel_style = cancel_style
                        .bg(theme.hover_bg)
                        .fg(theme.hover_fg)
                        .add_modifier(Modifier::UNDERLINED);
                }
                layout.rewind_cancel = Some(Rect::new(inner.x, footer_y, cancel_w as u16, 1));
                lines.push(Line::from(vec![
                    Span::styled(cancel_label, cancel_style),
                    Span::styled(
                        fit_text(
                            "  ↑/↓ j/k PgUp/PgDn 1-3 选择 · Enter 下一步",
                            width.saturating_sub(cancel_w),
                        ),
                        Style::default().fg(Color::DarkGray),
                    ),
                ]));
            }
        }
        RewindStep::Confirm => {
            if let Some(mode) = modal.selected_mode() {
                lines.push(Line::from(Span::styled(
                    fit_text(
                        &format!("确认执行：{} ({})", mode.label(), mode.as_str()),
                        width,
                    ),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )));
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("影响：{}", mode.impact_summary()), width),
                    Style::default().fg(Color::Gray),
                )));
                lines.push(Line::from(""));
            }
            if let Some(error) = &modal.error {
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("! {error}"), width),
                    Style::default().fg(Color::Red),
                )));
            }
            if modal.pending {
                lines.push(Line::from(Span::styled(
                    "正在回退…",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )));
            } else {
                let btn_y = inner.y + lines.len() as u16;
                let confirm_label = "[确认回退 (Enter/y)]";
                let back_label = "[返回 (Backspace/n)]";
                let cancel_label = "[取消 (Esc)]";
                let confirm_w = display_width(confirm_label);
                let back_w = display_width(back_label);
                let cancel_w = display_width(cancel_label);
                let mut confirm_style = Style::default()
                    .bg(Color::Red)
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD);
                if hover_target == Some(&ClickKind::RewindConfirm) {
                    confirm_style = confirm_style.add_modifier(Modifier::UNDERLINED);
                }
                let mut back_style = Style::default().fg(Color::Cyan);
                if hover_target == Some(&ClickKind::RewindBack) {
                    back_style = back_style
                        .bg(theme.hover_bg)
                        .fg(theme.hover_fg)
                        .add_modifier(Modifier::UNDERLINED);
                }
                let mut cancel_style = Style::default().fg(Color::Gray);
                if hover_target == Some(&ClickKind::RewindCancel) {
                    cancel_style = cancel_style
                        .bg(theme.hover_bg)
                        .fg(theme.hover_fg)
                        .add_modifier(Modifier::UNDERLINED);
                }
                if btn_y < inner.y + inner.height {
                    let mut x = inner.x;
                    let remaining = (inner.x + inner.width).saturating_sub(x);
                    if remaining > 0 {
                        layout.rewind_confirm = Some(Rect::new(
                            x,
                            btn_y,
                            (confirm_w as u16).min(remaining),
                            1,
                        ));
                    }
                    x = x.saturating_add(confirm_w as u16 + 2);
                    if x < inner.x + inner.width {
                        layout.rewind_back = Some(Rect::new(
                            x,
                            btn_y,
                            (back_w as u16).min(inner.x + inner.width - x),
                            1,
                        ));
                    }
                    x = x.saturating_add(back_w as u16 + 2);
                    if x < inner.x + inner.width {
                        layout.rewind_cancel = Some(Rect::new(
                            x,
                            btn_y,
                            (cancel_w as u16).min(inner.x + inner.width - x),
                            1,
                        ));
                    }
                }
                lines.push(Line::from(vec![
                    Span::styled(confirm_label, confirm_style),
                    Span::raw("  "),
                    Span::styled(back_label, back_style),
                    Span::raw("  "),
                    Span::styled(cancel_label, cancel_style),
                ]));
            }
        }
    }

    let max_lines = inner.height as usize;
    if lines.len() > max_lines {
        lines.truncate(max_lines);
    }
    frame.render_widget(Paragraph::new(lines), inner);
    layout
}
