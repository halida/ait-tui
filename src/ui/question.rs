use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::state::{AppState, ClickKind, Modal, ModalLayout, QuestionFocus, QuestionModal};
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
        .saturating_sub(2)
        .min(max_height)
        .max(8.min(area.height));
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width: width.min(area.width),
        height: height.min(area.height),
    }
}

/// Word/character-aware wrapping for terminal display width (CJK-safe).
fn wrap_text(text: &str, max_width: usize) -> Vec<String> {
    let max_width = max_width.max(1);
    let mut out = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut current_w = 0usize;
        for ch in raw_line.chars() {
            let w = UnicodeWidthChar::width(ch).unwrap_or(0);
            if current_w > 0 && current_w + w > max_width {
                out.push(std::mem::take(&mut current));
                current_w = 0;
            }
            current.push(ch);
            current_w += w;
        }
        out.push(current);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

enum BodyTag {
    None,
    Option(usize),
    OtherInput,
}

struct BodyLine {
    line: Line<'static>,
    tag: BodyTag,
}

pub fn render_question(frame: &mut Frame, area: Rect, state: &mut AppState) -> ModalLayout {
    let hover = state.hover_target.clone();
    let Some(Modal::Question(modal)) = &mut state.modal else {
        return ModalLayout::default();
    };
    render_question_inner(frame, area, modal, hover.as_ref())
}

fn render_question_inner(
    frame: &mut Frame,
    area: Rect,
    modal: &mut QuestionModal,
    hover: Option<&ClickKind>,
) -> ModalLayout {
    let theme = crate::ui::theme::active();
    let rect = centered_rect(area, 78, 26);
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);

    let total_q = modal.form.questions.len();
    let title = if total_q > 1 {
        format!(" Question ({}/{}) ", modal.active_idx + 1, total_q)
    } else {
        " Question ".to_owned()
    };
    let border_color = if modal.uncertain {
        Color::Yellow
    } else if modal.error.is_some() {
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
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }

    let width = inner.width as usize;
    let mut y_cursor = inner.y;
    let inner_bottom = inner.y + inner.height;

    // 1. Multi-question header tabs (hidden for a single question).
    if total_q > 1 && y_cursor < inner_bottom {
        let mut spans: Vec<Span<'static>> = Vec::new();
        let mut x = inner.x;
        let max_x = inner.x + inner.width;
        for (idx, q) in modal.form.questions.iter().enumerate() {
            if idx > 0 {
                if x >= max_x {
                    break;
                }
                spans.push(Span::raw(" "));
                x = x.saturating_add(1);
            }
            let remaining = max_x.saturating_sub(x) as usize;
            if remaining < 4 {
                break;
            }
            let answered = modal.is_question_answered(idx);
            let check = if answered { "✓" } else { " " };
            let raw_label = format!("[{check}] {}", q.header);
            let label = fit_text(&raw_label, remaining);
            let label_w = display_width(&label) as u16;
            let active = idx == modal.active_idx;
            let hovered = hover == Some(&ClickKind::QuestionTab(idx));
            let style = if active {
                Style::default()
                    .bg(Color::Cyan)
                    .fg(Color::Black)
                    .add_modifier(Modifier::BOLD)
            } else if hovered {
                Style::default().bg(theme.hover_bg).fg(theme.hover_fg)
            } else if answered {
                Style::default().fg(Color::Green)
            } else {
                Style::default().fg(Color::Gray)
            };
            spans.push(Span::styled(label, style));
            if label_w > 0 {
                layout
                    .question_tabs
                    .push((Rect::new(x, y_cursor, label_w, 1), idx));
                x = x.saturating_add(label_w);
            }
        }
        frame.render_widget(
            Paragraph::new(Line::from(spans)),
            Rect::new(inner.x, y_cursor, inner.width, 1),
        );
        y_cursor = y_cursor.saturating_add(1);
        if y_cursor < inner_bottom {
            let sep = "─".repeat(width);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    sep,
                    Style::default().fg(Color::DarkGray),
                ))),
                Rect::new(inner.x, y_cursor, inner.width, 1),
            );
            y_cursor = y_cursor.saturating_add(1);
        }
    }

    // Reserve footer rows: optional status/error line + action button line + hint line.
    let has_status_line = modal.error.is_some() || modal.submitting || modal.uncertain;
    let footer_rows: u16 = if inner_bottom.saturating_sub(y_cursor) >= 4 {
        if has_status_line { 3 } else { 2 }
    } else if inner_bottom.saturating_sub(y_cursor) >= 2 {
        1
    } else {
        0
    };
    let footer_y = inner_bottom.saturating_sub(footer_rows);
    let body_height = footer_y.saturating_sub(y_cursor) as usize;

    // 2. Build scrollable body lines for the active question.
    let mut body_lines: Vec<BodyLine> = Vec::new();
    if let Some(q) = modal.active_question().cloned() {
        let q_idx = modal.active_idx;
        for line in wrap_text(&q.question, width) {
            body_lines.push(BodyLine {
                line: Line::from(Span::styled(
                    line,
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                )),
                tag: BodyTag::None,
            });
        }
        if let Some(desc) = q.description.as_deref().filter(|s| !s.trim().is_empty()) {
            for line in wrap_text(desc, width) {
                body_lines.push(BodyLine {
                    line: Line::from(Span::styled(line, Style::default().fg(Color::Gray))),
                    tag: BodyTag::None,
                });
            }
        }
        if !q.options.is_empty() || q.shows_text_input() {
            body_lines.push(BodyLine {
                line: Line::from(""),
                tag: BodyTag::None,
            });
        }

        let selected = modal.selections.get(q_idx);
        for (opt_idx, opt) in q.options.iter().enumerate() {
            let is_selected = selected.is_some_and(|set| set.contains(&opt_idx));
            let is_cursor =
                modal.focus == QuestionFocus::Options && modal.option_cursor == opt_idx;
            let is_hovered = hover == Some(&ClickKind::QuestionOption(opt_idx));
            let cursor_mark = if is_cursor { "❯ " } else { "  " };
            let box_mark = if q.multi_select {
                if is_selected { "[✓]" } else { "[ ]" }
            } else if is_selected {
                "(●)"
            } else {
                "( )"
            };
            let num_prefix = if opt_idx < 9 {
                format!("{}. ", opt_idx + 1)
            } else {
                String::new()
            };
            let prefix = format!("{cursor_mark}{box_mark} {num_prefix}");
            let prefix_w = display_width(&prefix);
            let label_width = width.saturating_sub(prefix_w).max(1);
            let mut row_style = if is_cursor {
                Style::default()
                    .bg(Color::Rgb(42, 52, 74))
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD)
            } else if is_hovered {
                Style::default().bg(theme.hover_bg).fg(theme.hover_fg)
            } else if is_selected {
                Style::default().fg(Color::Cyan)
            } else {
                Style::default().fg(Color::White)
            };
            if modal.submitting && !modal.uncertain {
                row_style = row_style.fg(Color::DarkGray);
            }
            let wrapped_label = wrap_text(&opt.label, label_width);
            for (li, seg) in wrapped_label.into_iter().enumerate() {
                let lead = if li == 0 {
                    prefix.clone()
                } else {
                    " ".repeat(prefix_w)
                };
                body_lines.push(BodyLine {
                    line: Line::from(Span::styled(format!("{lead}{seg}"), row_style)),
                    tag: BodyTag::Option(opt_idx),
                });
            }
            if let Some(desc) = opt.description.as_deref().filter(|s| !s.trim().is_empty()) {
                let indent = " ".repeat(prefix_w.min(width.saturating_sub(1)));
                let desc_w = width.saturating_sub(display_width(&indent)).max(1);
                let mut desc_style = Style::default().fg(Color::DarkGray);
                if is_cursor {
                    desc_style = desc_style.bg(Color::Rgb(42, 52, 74)).fg(Color::Gray);
                } else if is_hovered {
                    desc_style = desc_style.bg(theme.hover_bg).fg(theme.hover_fg);
                }
                for seg in wrap_text(desc, desc_w) {
                    body_lines.push(BodyLine {
                        line: Line::from(Span::styled(format!("{indent}{seg}"), desc_style)),
                        tag: BodyTag::Option(opt_idx),
                    });
                }
            }
        }

        if q.shows_text_input() {
            let composer = modal.other_inputs.get(q_idx);
            let text = composer.map(|c| c.text()).unwrap_or("");
            let cursor = composer.map(|c| c.cursor()).unwrap_or(0);
            let is_focused = modal.focus == QuestionFocus::TextInput;
            let is_cursor_other = modal.focus == QuestionFocus::Options && modal.is_cursor_on_other();
            let is_hovered = hover == Some(&ClickKind::QuestionOtherInput);
            let default_placeholder = if q.options.is_empty() {
                if q.allow_empty {
                    "Type your answer (optional)…"
                } else {
                    "Type your answer…"
                }
            } else {
                "Type a custom answer…"
            };
            let placeholder = q.placeholder.as_deref().unwrap_or(default_placeholder);

            if !q.options.is_empty() {
                let lead = if is_cursor_other || is_focused {
                    "❯ "
                } else {
                    "  "
                };
                let prefix = format!("{lead}Other: ");
                let prefix_w = display_width(&prefix);
                let input_w = width.saturating_sub(prefix_w).max(1);
                let label_style = if is_focused {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else if is_cursor_other {
                    Style::default()
                        .bg(Color::Rgb(42, 52, 74))
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else if is_hovered {
                    Style::default().bg(theme.hover_bg).fg(theme.hover_fg)
                } else {
                    Style::default().fg(Color::Gray)
                };
                let mut spans = vec![Span::styled(prefix, label_style)];
                if is_focused {
                    let text_style = Style::default().fg(Color::White);
                    spans.extend(cursor_line_spans(text, cursor, input_w, text_style));
                } else if text.is_empty() {
                    let mut ph_style = Style::default().fg(Color::DarkGray);
                    if is_cursor_other {
                        ph_style = ph_style.bg(Color::Rgb(42, 52, 74));
                    } else if is_hovered {
                        ph_style = ph_style.bg(theme.hover_bg).fg(theme.hover_fg);
                    }
                    spans.push(Span::styled(fit_text(placeholder, input_w), ph_style));
                } else {
                    let mut val_style = Style::default().fg(Color::White);
                    if is_cursor_other {
                        val_style = val_style.bg(Color::Rgb(42, 52, 74));
                    } else if is_hovered {
                        val_style = val_style.bg(theme.hover_bg).fg(theme.hover_fg);
                    }
                    spans.push(Span::styled(fit_text(text, input_w), val_style));
                }
                body_lines.push(BodyLine {
                    line: Line::from(spans),
                    tag: BodyTag::OtherInput,
                });
            } else {
                // Pure text-input question (single-line or multiline).
                let label = if q.multiline {
                    "Answer (multiline — Enter newline, Ctrl+Enter submit):"
                } else {
                    "Answer:"
                };
                body_lines.push(BodyLine {
                    line: Line::from(Span::styled(
                        fit_text(label, width),
                        if is_focused {
                            Style::default().fg(Color::Cyan)
                        } else {
                            Style::default().fg(Color::Gray)
                        },
                    )),
                    tag: BodyTag::OtherInput,
                });
                let content_w = width.saturating_sub(2).max(1);
                let lines: Vec<&str> = text.split('\n').collect();
                let cursor_line = text[..cursor.min(text.len())].matches('\n').count();
                let mut byte_offset = 0usize;
                for (li, line_text) in lines.iter().enumerate() {
                    let lead = Span::styled(
                        if li == 0 { "› " } else { "  " },
                        Style::default().fg(if is_focused { Color::Cyan } else { Color::DarkGray }),
                    );
                    let mut spans = vec![lead];
                    if is_focused && li == cursor_line {
                        let local_cursor = cursor.saturating_sub(byte_offset).min(line_text.len());
                        spans.extend(cursor_line_spans(
                            line_text,
                            local_cursor,
                            content_w,
                            Style::default().fg(Color::White),
                        ));
                    } else if text.is_empty() && li == 0 {
                        spans.push(Span::styled(
                            fit_text(placeholder, content_w),
                            Style::default().fg(Color::DarkGray),
                        ));
                    } else {
                        spans.push(Span::styled(
                            fit_text(line_text, content_w),
                            Style::default().fg(Color::White),
                        ));
                    }
                    body_lines.push(BodyLine {
                        line: Line::from(spans),
                        tag: BodyTag::OtherInput,
                    });
                    byte_offset = byte_offset.saturating_add(line_text.len() + 1);
                }
            }
        }
    }

    // Clamp scroll and render visible body slice.
    let max_scroll = body_lines.len().saturating_sub(body_height);
    if modal.scroll > max_scroll {
        modal.scroll = max_scroll;
    }
    let start = modal.scroll;
    let visible = &body_lines[start..body_lines.len().min(start + body_height)];
    let mut visible_lines: Vec<Line<'static>> = Vec::with_capacity(visible.len());
    for (row_offset, item) in visible.iter().enumerate() {
        let row_y = y_cursor + row_offset as u16;
        let row_rect = Rect::new(inner.x, row_y, inner.width, 1);
        match item.tag {
            BodyTag::Option(opt_idx) => {
                if let Some(existing) = layout
                    .question_options
                    .iter_mut()
                    .find(|(_, idx)| *idx == opt_idx)
                {
                    existing.0.height = existing.0.height.saturating_add(1);
                } else {
                    layout.question_options.push((row_rect, opt_idx));
                }
            }
            BodyTag::OtherInput => {
                if let Some(existing) = &mut layout.question_other_input {
                    existing.height = existing.height.saturating_add(1);
                } else {
                    layout.question_other_input = Some(row_rect);
                }
            }
            BodyTag::None => {}
        }
        visible_lines.push(item.line.clone());
    }
    if body_height > 0 {
        frame.render_widget(
            Paragraph::new(visible_lines),
            Rect::new(inner.x, y_cursor, inner.width, body_height as u16),
        );
    }

    // 3. Footer: status/error, buttons, and key hints.
    let mut fy = footer_y;
    if has_status_line && fy < inner_bottom {
        let (msg, color) = if let Some(err) = &modal.error {
            (format!("! {err}"), Color::Red)
        } else if modal.uncertain {
            (
                "Response timed out — press r to refresh, Enter to retry, or Esc to close"
                    .to_owned(),
                Color::Yellow,
            )
        } else {
            ("Submitting response…".to_owned(), Color::Yellow)
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                fit_text(&msg, width),
                Style::default().fg(color),
            ))),
            Rect::new(inner.x, fy, inner.width, 1),
        );
        fy = fy.saturating_add(1);
    }

    if fy < inner_bottom {
        let dismiss_label = format!("[d] {}", modal.dismiss_label());
        let is_last = modal.is_last_question();
        let primary_enabled = if is_last {
            modal.can_submit()
        } else {
            modal.can_edit() && modal.active_question_answered()
        };
        let primary_label = if is_last {
            if modal.uncertain {
                "[Enter] Retry Submit".to_owned()
            } else {
                "[Enter] Submit".to_owned()
            }
        } else {
            "[Enter] Next".to_owned()
        };

        let dismiss_style = if !modal.can_dismiss() {
            Style::default().fg(Color::DarkGray)
        } else if hover == Some(&ClickKind::QuestionDismiss) {
            Style::default()
                .bg(theme.hover_bg)
                .fg(theme.hover_fg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        let primary_style = if !primary_enabled {
            Style::default().fg(Color::DarkGray)
        } else if hover == Some(&ClickKind::QuestionPrimary) {
            Style::default()
                .bg(theme.hover_bg)
                .fg(theme.hover_fg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        };

        let dismiss_w = (display_width(&dismiss_label) as u16).min(inner.width);
        let gap = 3u16;
        let primary_x = inner.x.saturating_add(dismiss_w).saturating_add(gap);
        let primary_max_w = inner.x.saturating_add(inner.width).saturating_sub(primary_x);
        let primary_w = (display_width(&primary_label) as u16).min(primary_max_w);

        let mut btn_spans = vec![Span::styled(
            fit_text(&dismiss_label, dismiss_w as usize),
            dismiss_style,
        )];
        if dismiss_w > 0 {
            layout.question_dismiss = Some(Rect::new(inner.x, fy, dismiss_w, 1));
        }
        if primary_w > 0 {
            btn_spans.push(Span::raw("   "));
            btn_spans.push(Span::styled(
                fit_text(&primary_label, primary_w as usize),
                primary_style,
            ));
            layout.question_primary = Some(Rect::new(primary_x, fy, primary_w, 1));
        }
        frame.render_widget(
            Paragraph::new(Line::from(btn_spans)),
            Rect::new(inner.x, fy, inner.width, 1),
        );
        fy = fy.saturating_add(1);
    }

    if fy < inner_bottom {
        let is_multiline = modal.active_question().is_some_and(|q| q.multiline);
        let has_options = modal
            .active_question()
            .is_some_and(|q| !q.options.is_empty());
        let hint = if modal.uncertain {
            "r 刷新状态  Enter 重试  Esc 保存关闭"
        } else if modal.focus == QuestionFocus::TextInput {
            if is_multiline {
                "Enter 换行  Ctrl+Enter 提交  Ctrl+D 忽略  Esc 保存关闭"
            } else if has_options {
                "Enter 确认  Tab 切题/返回  Ctrl+D 忽略  Esc 返回选项"
            } else {
                "Enter 提交  Tab 切题  Ctrl+D 忽略  Esc 保存关闭"
            }
        } else if total_q > 1 {
            "↑/↓/j/k 移动  Space/1-9 选择  Tab 切题  Enter 确认  d 忽略  Esc 保存关闭"
        } else {
            "↑/↓/j/k 移动  Space/1-9 选择  Enter 确认  d 忽略  Esc 保存关闭"
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                fit_text(hint, width),
                Style::default().fg(Color::DarkGray),
            ))),
            Rect::new(inner.x, fy, inner.width, 1),
        );
    }

    layout
}

#[cfg(test)]
mod tests {
    use crate::state::RpcRequest;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use serde_json::json;

    use crate::client::LOCAL_HOST_ID;
    use crate::client::protocol::{AgentSnapshot, PendingPermission, Workspace};
    use crate::state::{Action, AppState, Modal, QuestionFocus};
    use crate::ui;
    use crate::ui::input::{handle_key, handle_mouse, handle_paste};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl_key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::CONTROL)
    }

    fn left_click(col: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: col,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn render_to_string(state: &mut AppState, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("terminal");
        terminal
            .draw(|frame| ui::draw(frame, state))
            .expect("draw");
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..height {
            for x in 0..width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn state_with_question(input: serde_json::Value) -> AppState {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.workspaces.push(Workspace {
            id: "w1".to_owned(),
            name: "demo".to_owned(),
            workspace_directory: "/tmp/demo".to_owned(),
            status: "needs_input".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        let perm = PendingPermission::from_value(&json!({
            "id": "q-1",
            "provider": "claude",
            "name": "AskUserQuestion",
            "kind": "question",
            "title": "Question",
            "input": input,
        }))
        .expect("perm");
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            provider: "claude".to_owned(),
            cwd: "/tmp/demo".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "running".to_owned(),
            title: Some("agent-1".to_owned()),
            pending_permissions: vec![perm],
            requires_attention: true,
            attention_reason: Some("permission".to_owned()),
            host_id: LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("a1".to_owned());
        state
    }

    #[test]
    fn permission_bar_renders_question_banner_and_click_opens_modal() {
        let mut state = state_with_question(json!({
            "questions": [{
                "header": "Database",
                "question": "Which database?",
                "options": [{"label": "Postgres"}, {"label": "SQLite"}],
                "multiSelect": false
            }]
        }));
        let screen = render_to_string(&mut state, 100, 24);
        assert!(screen.contains("! QUESTION"));
        assert!(screen.contains("Which database?"));
        assert!(screen.contains("[y] Answer"));
        assert!(!screen.contains("[y] Allow"));
        assert!(!screen.contains("[d] Deny"));
        assert!(state.layout.permission_allow.is_none());
        assert!(state.layout.permission_deny.is_none());
        let open_rect = state
            .layout
            .permission_question_open
            .expect("question open rect");

        let actions = handle_mouse(&mut state, left_click(open_rect.x + 1, open_rect.y + 1));
        assert!(actions.is_empty());
        assert!(matches!(state.modal, Some(Modal::Question(_))));
    }

    #[test]
    fn modal_keys_multi_question_auto_advance_other_and_submit() {
        let mut state = state_with_question(json!({
            "questions": [
                {
                    "header": "DB",
                    "question": "Which database?",
                    "options": [{"label": "Postgres"}, {"label": "SQLite"}],
                    "multiSelect": false
                },
                {
                    "header": "Notes",
                    "question": "Extra notes?",
                    "options": [{"label": "None"}],
                    "multiSelect": false,
                    "allowOther": true
                }
            ]
        }));
        state.open_question_modal();

        // Press '1' on Q1 (single-select) -> selects Postgres and auto-advances to Q2.
        handle_key(&mut state, key(KeyCode::Char('1')));
        let Some(Modal::Question(modal)) = &state.modal else {
            panic!("modal");
        };
        assert_eq!(modal.active_idx, 1);
        assert!(modal.selections[0].contains(&0));

        // Move down to Other row, Enter enters TextInput, type text, Esc returns to Options.
        handle_key(&mut state, key(KeyCode::Char('j')));
        handle_key(&mut state, key(KeyCode::Enter));
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(m)) if m.focus == QuestionFocus::TextInput
        ));
        handle_paste(&mut state, "Use WAL\nignored newline");
        let Some(Modal::Question(modal)) = &state.modal else {
            panic!("modal");
        };
        // Single-line paste strips newlines.
        assert!(!modal.other_inputs[1].text().contains('\n'));
        assert!(modal.other_inputs[1].text().contains("Use WAL"));

        // Esc in TextInput with options goes back to Options without closing modal.
        handle_key(&mut state, key(KeyCode::Esc));
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(m)) if m.focus == QuestionFocus::Options
        ));

        // Ctrl+Enter submits answers.
        let actions = handle_key(&mut state, ctrl_key(KeyCode::Enter));
        match actions.as_slice() {
            [Action::Rpc(RpcRequest { method, params, .. })] => {
                assert_eq!(method, "agent.permission.resolve.request");
                assert_eq!(params["response"]["behavior"], "allow");
                assert_eq!(
                    params["response"].get("updatedInput").and_then(|v| v.get("answers")),
                    Some(&json!({"DB": "Postgres", "Notes": "Use WALignored newline"}))
                );
            }
            other => panic!("unexpected actions: {other:?}"),
        }
    }

    #[test]
    fn multiline_question_enter_inserts_newline_and_ctrl_enter_submits() {
        let mut state = state_with_question(json!({
            "questions": [{
                "header": "Plan",
                "question": "Edit plan",
                "options": [],
                "allowOther": true,
                "multiline": true
            }]
        }));
        state.open_question_modal();
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(m)) if m.focus == QuestionFocus::TextInput
        ));
        handle_paste(&mut state, "Line 1");
        handle_key(&mut state, key(KeyCode::Enter));
        handle_paste(&mut state, "Line 2");

        let actions = handle_key(&mut state, ctrl_key(KeyCode::Enter));
        match actions.as_slice() {
            [Action::Rpc(RpcRequest { method, params, .. })] => {
                assert_eq!(method, "agent.permission.resolve.request");
                assert_eq!(
                    params["response"].get("updatedInput").and_then(|v| v.get("answers")),
                    Some(&json!({"Plan": "Line 1\nLine 2"}))
                );
            }
            other => panic!("unexpected actions: {other:?}"),
        }
    }

    #[test]
    fn modal_mouse_clicks_and_outside_click_saves_draft() {
        let mut state = state_with_question(json!({
            "questions": [
                {
                    "header": "Q1",
                    "question": "Pick one",
                    "options": [{"label": "Alpha"}, {"label": "Beta"}],
                    "multiSelect": true
                },
                {
                    "header": "Q2",
                    "question": "Pick another",
                    "options": [{"label": "Gamma"}]
                }
            ]
        }));
        state.open_question_modal();
        let screen = render_to_string(&mut state, 80, 24);
        assert!(screen.contains("Question (1/2)"));
        assert!(screen.contains("Alpha"));

        let opt0_rect = state
            .layout
            .modal
            .as_ref()
            .and_then(|m| m.question_options.first().map(|(r, _)| *r))
            .expect("opt0 rect");
        handle_mouse(&mut state, left_click(opt0_rect.x + 1, opt0_rect.y));
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(m)) if m.selections[0].contains(&0)
        ));

        // Click second tab.
        let tab1_rect = state
            .layout
            .modal
            .as_ref()
            .and_then(|m| m.question_tabs.get(1).map(|(r, _)| *r))
            .expect("tab1 rect");
        handle_mouse(&mut state, left_click(tab1_rect.x + 1, tab1_rect.y));
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(m)) if m.active_idx == 1
        ));

        // Click outside modal -> closes and saves draft.
        handle_mouse(&mut state, left_click(0, 0));
        assert!(state.modal.is_none());
        assert!(state.question_drafts.contains_key(&("a1".to_owned(), "q-1".to_owned())));
    }

    #[test]
    fn narrow_terminal_renders_question_modal_without_panic() {
        let mut state = state_with_question(json!({
            "questions": [{
                "header": "LongHeader",
                "question": "A fairly long question that needs wrapping on narrow terminals?",
                "description": "Helpful description text",
                "options": [
                    {"label": "Option one", "description": "First choice details"},
                    {"label": "Option two"}
                ],
                "allowOther": true
            }]
        }));
        state.open_question_modal();
        let screen = render_to_string(&mut state, 40, 14);
        assert!(screen.contains("Question"));
        assert!(screen.contains("[d]"));
    }

    #[test]
    fn page_keys_scroll_question_options_and_text_input() {
        let mut state = state_with_question(json!({
            "questions": [{
                "header": "Details",
                "question": "Pick one option",
                "options": [{"label": "Alpha"}],
                "allowOther": true,
                "multiSelect": false
            }]
        }));
        state.open_question_modal();
        // Options focus: j/k move the option cursor; PageUp/PageDown scroll.
        handle_key(&mut state, key(KeyCode::Char('j')));
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(modal)) if modal.option_cursor == 1
        ));
        handle_key(&mut state, key(KeyCode::Char('k')));
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(modal)) if modal.option_cursor == 0
        ));
        handle_key(&mut state, key(KeyCode::PageDown));
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(modal)) if modal.scroll == 10
        ));
        handle_key(&mut state, key(KeyCode::PageUp));
        handle_key(&mut state, key(KeyCode::PageUp));
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(modal)) if modal.scroll == 0
        ));

        // Move to Other row -> TextInput focus; PageUp/PageDown still scroll.
        handle_key(&mut state, key(KeyCode::Char('j')));
        handle_key(&mut state, key(KeyCode::Enter));
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(modal)) if modal.focus == QuestionFocus::TextInput
        ));
        handle_key(&mut state, key(KeyCode::PageDown));
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(modal)) if modal.scroll == 10
        ));
        handle_key(&mut state, key(KeyCode::PageUp));
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(modal)) if modal.scroll == 0
        ));
        handle_key(&mut state, key(KeyCode::Char('x')));
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(modal))
                if modal.other_inputs[0].text() == "x"
        ));
    }
}
