use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use serde_json::Value;
use unicode_width::UnicodeWidthChar;

use crate::state::{
    AppState, ClickKind, Modal, ModalLayout, PermissionActionEmphasis, PermissionDetailModal,
};
use crate::ui::composer::display_width;
use crate::ui::sidebar::fit_text;

const CODE_BG: Color = Color::Rgb(38, 40, 50);
const MAX_DETAIL_LINES: usize = 200;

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

fn wrap_text(text: &str, max_width: usize) -> Vec<String> {
    let max_width = max_width.max(1);
    let mut out = Vec::new();
    for raw_line in text.split('\n') {
        let raw_line = raw_line.trim_end_matches('\r');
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

fn push_wrapped(
    lines: &mut Vec<BodyLine>,
    text: &str,
    width: usize,
    style: Style,
    limit: usize,
) {
    let wrapped = wrap_text(text, width);
    let total = wrapped.len();
    for line in wrapped.into_iter().take(limit) {
        lines.push(BodyLine {
            line: Line::from(Span::styled(line, style)),
            is_plan_header: false,
        });
    }
    if total > limit {
        lines.push(BodyLine {
            line: Line::from(Span::styled(
                format!("… 省略 {} 行", total - limit),
                Style::default().fg(Color::DarkGray),
            )),
            is_plan_header: false,
        });
    }
}

fn push_labeled_value(lines: &mut Vec<BodyLine>, label: &str, value: &str, width: usize) {
    let prefix = format!("{label}: ");
    let prefix_w = display_width(&prefix);
    let content_w = width.saturating_sub(prefix_w).max(1);
    for (idx, chunk) in wrap_text(value, content_w).into_iter().enumerate() {
        if idx == 0 {
            lines.push(BodyLine {
                line: Line::from(vec![
                    Span::styled(prefix.clone(), Style::default().fg(Color::DarkGray)),
                    Span::styled(chunk, Style::default().fg(Color::Cyan)),
                ]),
                is_plan_header: false,
            });
        } else {
            lines.push(BodyLine {
                line: Line::from(vec![
                    Span::raw(" ".repeat(prefix_w)),
                    Span::styled(chunk, Style::default().fg(Color::Cyan)),
                ]),
                is_plan_header: false,
            });
        }
    }
}

fn push_diff_lines(lines: &mut Vec<BodyLine>, diff_text: &str, width: usize) {
    let mut emitted = 0usize;
    for raw in diff_text.lines() {
        if emitted >= MAX_DETAIL_LINES {
            lines.push(BodyLine {
                line: Line::from(Span::styled(
                    "… (diff 过长，已截断)",
                    Style::default().fg(Color::DarkGray),
                )),
                is_plan_header: false,
            });
            break;
        }
        let style = if raw.starts_with("+++") || raw.starts_with("---") {
            Style::default()
                .fg(Color::Gray)
                .add_modifier(Modifier::BOLD)
        } else if raw.starts_with("@@") {
            Style::default().fg(Color::Cyan)
        } else if raw.starts_with('+') {
            Style::default().fg(Color::Green)
        } else if raw.starts_with('-') {
            Style::default().fg(Color::Red)
        } else {
            Style::default().fg(Color::White)
        };
        for chunk in wrap_text(raw, width) {
            if emitted >= MAX_DETAIL_LINES {
                break;
            }
            lines.push(BodyLine {
                line: Line::from(Span::styled(chunk, style)),
                is_plan_header: false,
            });
            emitted += 1;
        }
    }
}

fn build_simple_diff(old_str: &str, new_str: &str) -> String {
    let mut out = String::new();
    for line in old_str.lines() {
        out.push('-');
        out.push_str(line);
        out.push('\n');
    }
    for line in new_str.lines() {
        out.push('+');
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn append_detail_sections(
    lines: &mut Vec<BodyLine>,
    detail: Option<&Value>,
    input: &Value,
    width: usize,
) {
    let code_style = Style::default().fg(Color::White).bg(CODE_BG);
    let plain_style = Style::default().fg(Color::White);
    let muted_style = Style::default().fg(Color::Gray);

    if let Some(detail) = detail {
        let kind = detail.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "shell" => {
                if let Some(cwd) = detail
                    .get("cwd")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_labeled_value(lines, "CWD", cwd, width);
                }
                if let Some(command) = detail
                    .get("command")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    let cmd_text = format!("$ {}", command.trim_end_matches('\n'));
                    push_wrapped(lines, &cmd_text, width, code_style, MAX_DETAIL_LINES);
                }
                if let Some(output) = detail
                    .get("output")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    lines.push(BodyLine {
                        line: Line::from(""),
                        is_plan_header: false,
                    });
                    push_wrapped(lines, output.trim_start_matches('\n'), width, muted_style, 80);
                }
                return;
            }
            "edit" => {
                if let Some(path) = detail
                    .get("filePath")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_labeled_value(lines, "File", path, width);
                }
                if let Some(unified) = detail
                    .get("unifiedDiff")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_diff_lines(lines, unified, width);
                } else {
                    let old_s = detail.get("oldString").and_then(Value::as_str).unwrap_or("");
                    let new_s = detail.get("newString").and_then(Value::as_str).unwrap_or("");
                    if !old_s.is_empty() || !new_s.is_empty() {
                        let diff = build_simple_diff(old_s, new_s);
                        push_diff_lines(lines, &diff, width);
                    }
                }
                return;
            }
            "write" => {
                if let Some(path) = detail
                    .get("filePath")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_labeled_value(lines, "File", path, width);
                }
                if let Some(content) = detail
                    .get("content")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    push_wrapped(lines, content, width, code_style, MAX_DETAIL_LINES);
                }
                return;
            }
            "read" => {
                if let Some(path) = detail
                    .get("filePath")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_labeled_value(lines, "File", path, width);
                }
                if let Some(content) = detail
                    .get("content")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    push_wrapped(lines, content, width, plain_style, MAX_DETAIL_LINES);
                }
                return;
            }
            "search" => {
                if let Some(query) = detail
                    .get("query")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_labeled_value(lines, "Query", query, width);
                }
                if let Some(path) = detail
                    .get("path")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_labeled_value(lines, "Path", path, width);
                }
                if let Some(content) = detail
                    .get("content")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_wrapped(lines, content, width, plain_style, MAX_DETAIL_LINES);
                } else if let Some(paths) = detail.get("filePaths").and_then(Value::as_array) {
                    let joined: Vec<&str> = paths.iter().filter_map(Value::as_str).collect();
                    if !joined.is_empty() {
                        push_wrapped(lines, &joined.join("\n"), width, plain_style, 80);
                    }
                }
                return;
            }
            "fetch" => {
                if let Some(url) = detail
                    .get("url")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_labeled_value(lines, "URL", url, width);
                }
                if let Some(result) = detail
                    .get("result")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_wrapped(lines, result, width, plain_style, MAX_DETAIL_LINES);
                }
                return;
            }
            "worktree_setup" => {
                if let Some(branch) = detail.get("branchName").and_then(Value::as_str) {
                    push_labeled_value(lines, "Branch", branch, width);
                }
                if let Some(path) = detail.get("worktreePath").and_then(Value::as_str) {
                    push_labeled_value(lines, "Worktree", path, width);
                }
                if let Some(log) = detail
                    .get("log")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_wrapped(lines, log, width, code_style, MAX_DETAIL_LINES);
                }
                return;
            }
            "sub_agent" => {
                if let Some(kind_name) = detail.get("subAgentType").and_then(Value::as_str) {
                    push_labeled_value(lines, "Subagent", kind_name, width);
                }
                if let Some(desc) = detail.get("description").and_then(Value::as_str) {
                    push_labeled_value(lines, "Task", desc, width);
                }
                if let Some(log) = detail
                    .get("log")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_wrapped(lines, log, width, plain_style, MAX_DETAIL_LINES);
                }
                return;
            }
            "plain_text" => {
                if let Some(text) = detail
                    .get("text")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    push_wrapped(lines, text, width, plain_style, MAX_DETAIL_LINES);
                }
                return;
            }
            "plan" => {
                // Rendered via PlanCard section above.
                return;
            }
            "unknown" => {
                if let Some(inner_input) = detail.get("input").filter(|v| !v.is_null()) {
                    if let Some(s) = inner_input.as_str() {
                        push_wrapped(lines, s, width, plain_style, MAX_DETAIL_LINES);
                    } else if let Ok(pretty) = serde_json::to_string_pretty(inner_input) {
                        push_wrapped(lines, &pretty, width, code_style, 120);
                    }
                    return;
                }
            }
            _ => {}
        }
    }

    // Fallback to raw `input` when structured detail is absent or unknown.
    if !input.is_null() {
        if let Some(s) = input.as_str() {
            if !s.trim().is_empty() {
                push_wrapped(lines, s, width, plain_style, MAX_DETAIL_LINES);
            }
        } else if let Ok(pretty) = serde_json::to_string_pretty(input)
            && pretty != "{}"
            && pretty != "[]"
        {
            push_wrapped(lines, &pretty, width, code_style, 120);
        }
    }
}

struct BodyLine {
    line: Line<'static>,
    is_plan_header: bool,
}

struct ActionButtonChip {
    idx: usize,
    text: String,
    width: usize,
    style: Style,
}

/// Lay out action buttons into wrapped lines that fit `max_width`.
fn wrap_action_buttons(
    modal: &PermissionDetailModal,
    hover: Option<&ClickKind>,
    max_width: usize,
) -> Vec<Vec<ActionButtonChip>> {
    let max_width = max_width.max(1);
    let theme = crate::ui::theme::active();
    let mut rows: Vec<Vec<ActionButtonChip>> = Vec::new();
    let mut current_row: Vec<ActionButtonChip> = Vec::new();
    let mut row_w = 0usize;

    for (idx, action) in modal.actions.iter().enumerate() {
        let num = if idx < 9 {
            format!("[{}] ", idx + 1)
        } else {
            String::new()
        };
        let busy = modal.submitting && modal.submitting_action_id.as_deref() == Some(action.id.as_str());
        let cursor = if modal.action_cursor == idx { "❯ " } else { "" };
        let raw_label = if busy {
            format!(" {cursor}{num}{}… ", action.label)
        } else {
            format!(" {cursor}{num}{} ", action.label)
        };
        let text = fit_text(&raw_label, max_width);
        let w = display_width(&text);
        let hovered = hover == Some(&ClickKind::PermissionModalAction(idx));
        let selected = modal.action_cursor == idx;
        let disabled = modal.submitting && !modal.uncertain;

        let style = if disabled {
            Style::default().fg(Color::DarkGray)
        } else if selected {
            match action.emphasis() {
                PermissionActionEmphasis::Primary => Style::default()
                    .bg(Color::Cyan)
                    .fg(Color::Black)
                    .add_modifier(Modifier::BOLD),
                PermissionActionEmphasis::Outline => Style::default()
                    .bg(Color::Rgb(58, 72, 108))
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
                PermissionActionEmphasis::Deny => Style::default()
                    .bg(Color::Red)
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            }
        } else if hovered {
            Style::default()
                .bg(theme.hover_bg)
                .fg(theme.hover_fg)
                .add_modifier(Modifier::BOLD)
        } else {
            match action.emphasis() {
                PermissionActionEmphasis::Primary => Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
                PermissionActionEmphasis::Outline => Style::default().fg(Color::Cyan),
                PermissionActionEmphasis::Deny => Style::default().fg(Color::Red),
            }
        };

        let gap = if current_row.is_empty() { 0 } else { 1 };
        if !current_row.is_empty() && row_w + gap + w > max_width {
            rows.push(std::mem::take(&mut current_row));
            row_w = 0;
        }
        if !current_row.is_empty() {
            row_w += 1;
        }
        row_w += w;
        current_row.push(ActionButtonChip {
            idx,
            text,
            width: w,
            style,
        });
    }
    if !current_row.is_empty() {
        rows.push(current_row);
    }
    rows
}

pub fn render_permission_detail(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
) -> ModalLayout {
    let hover = state.hover_target.clone();
    let total_pending = state.total_pending_permissions();
    let current_pos = state.current_permission_position();
    let Some(Modal::PermissionDetail(modal)) = &mut state.modal else {
        return ModalLayout::default();
    };
    render_permission_detail_inner(frame, area, modal, hover.as_ref(), current_pos, total_pending)
}

fn render_permission_detail_inner(
    frame: &mut Frame,
    area: Rect,
    modal: &mut PermissionDetailModal,
    hover: Option<&ClickKind>,
    current_pos: Option<(usize, usize)>,
    total_pending: usize,
) -> ModalLayout {
    let theme = crate::ui::theme::active();
    let rect = centered_rect(area, 88, 32);
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);

    let base_title = if modal.is_plan_request() {
        "Plan Approval"
    } else {
        "Permission Details"
    };
    let count_part = match current_pos {
        Some((pos, count)) if count > 1 || total_pending > 1 => {
            if total_pending > count {
                format!(" ({pos}/{count} · {total_pending} pending)")
            } else {
                format!(" ({pos}/{count})")
            }
        }
        _ if total_pending > 1 => format!(" ({total_pending} pending)"),
        _ => String::new(),
    };
    let title = format!(" {base_title}{count_part} ");
    let border_color = if modal.uncertain {
        Color::Yellow
    } else if modal.error.is_some() {
        Color::Red
    } else if modal.is_plan_request() {
        Color::Cyan
    } else {
        Color::Yellow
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

    // 1. Metadata header row (Agent / Kind / Tool + optional Prev/Next queue buttons).
    if y_cursor < inner_bottom {
        let mut meta_parts: Vec<String> = Vec::new();
        if !modal.agent_title.is_empty() {
            meta_parts.push(format!("Agent: {}", modal.agent_title));
        }
        if !modal.permission.kind.is_empty() {
            meta_parts.push(format!("Kind: {}", modal.permission.kind));
        }
        if !modal.permission.name.is_empty() {
            meta_parts.push(format!("Tool: {}", modal.permission.name));
        }
        let meta_text = meta_parts.join(" · ");

        let show_nav = total_pending > 1 && width >= 26;
        let prev_label = "[‹ Prev]";
        let next_label = "[Next ›]";
        let prev_width = display_width(prev_label);
        let next_width = display_width(next_label);
        let nav_width = if show_nav {
            prev_width + 1 + next_width + 1
        } else {
            0
        };
        let left_width = width.saturating_sub(nav_width);
        let left_text = fit_text(&meta_text, left_width);
        let left_used = display_width(&left_text);

        let mut spans = vec![Span::styled(left_text, Style::default().fg(Color::Gray))];
        if show_nav {
            let pad = width.saturating_sub(left_used + prev_width + 1 + next_width);
            if pad > 0 {
                spans.push(Span::raw(" ".repeat(pad)));
            }
            let prev_x = inner.x + (left_used + pad) as u16;
            let mut prev_style = Style::default().fg(Color::Cyan);
            if hover == Some(&ClickKind::PermissionModalPrev) {
                prev_style.bg = Some(theme.hover_bg);
                prev_style.fg = Some(theme.hover_fg);
            }
            spans.push(Span::styled(prev_label, prev_style));
            layout.permission_prev =
                Some(Rect::new(prev_x, y_cursor, prev_width as u16, 1));

            spans.push(Span::raw(" "));
            let next_x = prev_x + prev_width as u16 + 1;
            let mut next_style = Style::default().fg(Color::Cyan);
            if hover == Some(&ClickKind::PermissionModalNext) {
                next_style.bg = Some(theme.hover_bg);
                next_style.fg = Some(theme.hover_fg);
            }
            spans.push(Span::styled(next_label, next_style));
            layout.permission_next =
                Some(Rect::new(next_x, y_cursor, next_width as u16, 1));
        }
        frame.render_widget(
            Paragraph::new(Line::from(spans)),
            Rect::new(inner.x, y_cursor, inner.width, 1),
        );
        y_cursor = y_cursor.saturating_add(1);
    }

    // Divider line below metadata header.
    if y_cursor < inner_bottom {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "─".repeat(width),
                Style::default().fg(Color::DarkGray),
            ))),
            Rect::new(inner.x, y_cursor, inner.width, 1),
        );
        y_cursor = y_cursor.saturating_add(1);
    }

    // Pre-calculate action button rows so footer height is accurate.
    let action_rows = wrap_action_buttons(modal, hover, width);
    let has_status_line =
        modal.error.is_some() || modal.uncertain || modal.slow || modal.submitting;
    let footer_sep_rows: u16 = 1;
    let status_rows: u16 = if has_status_line { 1 } else { 0 };
    let buttons_rows: u16 = action_rows.len().min(4) as u16;
    let hint_rows: u16 = 1;
    let desired_footer = footer_sep_rows + status_rows + buttons_rows + hint_rows;
    let avail_for_body_and_footer = inner_bottom.saturating_sub(y_cursor);
    let footer_rows = if avail_for_body_and_footer > desired_footer {
        desired_footer
    } else if avail_for_body_and_footer > buttons_rows {
        buttons_rows + status_rows.min(avail_for_body_and_footer.saturating_sub(buttons_rows))
    } else {
        avail_for_body_and_footer.min(buttons_rows)
    };
    let footer_y = inner_bottom.saturating_sub(footer_rows);
    let body_height = footer_y.saturating_sub(y_cursor) as usize;

    // 2. Build scrollable body lines.
    let mut body_lines: Vec<BodyLine> = Vec::new();
    let header_title = modal.permission.header_title();
    for line in wrap_text(&header_title, width) {
        body_lines.push(BodyLine {
            line: Line::from(Span::styled(
                line,
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            )),
            is_plan_header: false,
        });
    }
    if let Some(desc) = modal
        .permission
        .description
        .as_deref()
        .filter(|d| !d.trim().is_empty() && d.trim() != header_title.trim())
    {
        for line in wrap_text(desc, width) {
            body_lines.push(BodyLine {
                line: Line::from(Span::styled(line, Style::default().fg(Color::Gray))),
                is_plan_header: false,
            });
        }
    }

    let plan_md = modal.plan_markdown();
    let status_text = modal.plan_status_text();
    if let Some(plan_text) = plan_md.as_deref() {
        body_lines.push(BodyLine {
            line: Line::from(""),
            is_plan_header: false,
        });
        let chevron = if modal.plan_expanded { "▾" } else { "▸" };
        let toggle_hint = if modal.plan_expanded {
            "[Space 折叠]"
        } else {
            "[Space 展开]"
        };
        let status_suffix = status_text
            .map(|s| format!(" · {s}"))
            .unwrap_or_default();
        let header_str = fit_text(
            &format!("{chevron} Plan{status_suffix}  {toggle_hint}"),
            width,
        );
        let mut header_style = Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD);
        if hover == Some(&ClickKind::PermissionModalPlanToggle) {
            header_style.bg = Some(theme.hover_bg);
            header_style.fg = Some(theme.hover_fg);
        }
        body_lines.push(BodyLine {
            line: Line::from(Span::styled(header_str, header_style)),
            is_plan_header: true,
        });
        if modal.plan_expanded {
            for md_line in modal.markdown_cache.render(plan_text, width) {
                body_lines.push(BodyLine {
                    line: md_line,
                    is_plan_header: false,
                });
            }
        }
    }

    let effective_detail = modal.permission.effective_detail();
    let show_tool_detail = !modal.is_plan_request() || plan_md.is_none();
    if show_tool_detail {
        let before_len = body_lines.len();
        if before_len > 0 {
            body_lines.push(BodyLine {
                line: Line::from(""),
                is_plan_header: false,
            });
        }
        let after_spacer = body_lines.len();
        append_detail_sections(
            &mut body_lines,
            effective_detail.as_ref(),
            modal.permission.input(),
            width,
        );
        if body_lines.len() == after_spacer && before_len > 0 {
            body_lines.pop();
        }
    }

    // Clamp scroll and render visible body lines.
    let total_body = body_lines.len();
    let max_scroll = total_body.saturating_sub(body_height);
    if modal.scroll > max_scroll {
        modal.scroll = max_scroll;
    }
    let scroll = modal.scroll;
    let mut visible_lines: Vec<Line<'static>> = Vec::with_capacity(body_height);
    for (row_offset, item) in body_lines
        .into_iter()
        .skip(scroll)
        .take(body_height)
        .enumerate()
    {
        let row_y = y_cursor + row_offset as u16;
        if item.is_plan_header {
            layout.permission_plan_toggle = Some(Rect::new(inner.x, row_y, inner.width, 1));
        }
        visible_lines.push(item.line);
    }
    if body_height > 0 {
        frame.render_widget(
            Paragraph::new(visible_lines),
            Rect::new(inner.x, y_cursor, inner.width, body_height as u16),
        );
    }

    // 3. Footer: divider (with scroll indicator) + status/error + actions + hint.
    let mut fy = footer_y;
    if footer_rows >= desired_footer && fy < inner_bottom {
        let scroll_label = if total_body > body_height && body_height > 0 {
            let start = scroll + 1;
            let end = (scroll + body_height).min(total_body);
            format!(" L{start}-{end}/{total_body} ")
        } else {
            String::new()
        };
        let line_str = if scroll_label.is_empty() || scroll_label.len() >= width {
            "─".repeat(width)
        } else {
            format!(
                "{}{}",
                "─".repeat(width.saturating_sub(scroll_label.len())),
                scroll_label
            )
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                line_str,
                Style::default().fg(Color::DarkGray),
            ))),
            Rect::new(inner.x, fy, inner.width, 1),
        );
        fy = fy.saturating_add(1);
    }

    if has_status_line && fy < inner_bottom {
        if let Some(err) = &modal.error {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    fit_text(&format!("! {err}"), width),
                    Style::default().fg(Color::Red),
                ))),
                Rect::new(inner.x, fy, inner.width, 1),
            );
        } else if modal.uncertain {
            let check_label = "[r] Check status";
            let msg = "Response unconfirmed (5s timeout) — ";
            let mut spans = vec![Span::styled(
                fit_text(msg, width.saturating_sub(check_label.len())),
                Style::default().fg(Color::Yellow),
            )];
            let used = display_width(&spans[0].content);
            if used + check_label.len() <= width {
                let mut btn_style = Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD);
                if hover == Some(&ClickKind::PermissionModalCheckStatus) {
                    btn_style.bg = Some(theme.hover_bg);
                    btn_style.fg = Some(theme.hover_fg);
                }
                layout.permission_check_status = Some(Rect::new(
                    inner.x + used as u16,
                    fy,
                    check_label.len() as u16,
                    1,
                ));
                spans.push(Span::styled(check_label, btn_style));
            }
            frame.render_widget(
                Paragraph::new(Line::from(spans)),
                Rect::new(inner.x, fy, inner.width, 1),
            );
        } else if modal.slow {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    fit_text("Waiting for host…", width),
                    Style::default().fg(Color::Yellow),
                ))),
                Rect::new(inner.x, fy, inner.width, 1),
            );
        } else if modal.submitting {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    fit_text("Submitting response…", width),
                    Style::default().fg(Color::Cyan),
                ))),
                Rect::new(inner.x, fy, inner.width, 1),
            );
        }
        fy = fy.saturating_add(1);
    }

    for row in action_rows.into_iter().take(buttons_rows as usize) {
        if fy >= inner_bottom {
            break;
        }
        let mut spans: Vec<Span<'static>> = Vec::new();
        let mut x = inner.x;
        for (i, chip) in row.into_iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw(" "));
                x = x.saturating_add(1);
            }
            let chip_w = chip.width as u16;
            if chip_w > 0 && x < inner.x + inner.width {
                let clamped_w = chip_w.min((inner.x + inner.width).saturating_sub(x));
                layout
                    .permission_actions
                    .push((Rect::new(x, fy, clamped_w, 1), chip.idx));
            }
            spans.push(Span::styled(chip.text, chip.style));
            x = x.saturating_add(chip_w);
        }
        frame.render_widget(
            Paragraph::new(Line::from(spans)),
            Rect::new(inner.x, fy, inner.width, 1),
        );
        fy = fy.saturating_add(1);
    }

    if fy < inner_bottom {
        let hint = if modal.plan_markdown().is_some() {
            "↑/↓/Tab 选动作 · Enter/1-9 提交 · y/d 主/次动作 · j/k/PgUp/PgDn 滚动 · Space 折叠Plan · p/P 切队列 · Esc 关闭"
        } else {
            "↑/↓/Tab 选动作 · Enter/1-9 提交 · y/d 主/次动作 · j/k/PgUp/PgDn 滚动 · p/P 切队列 · Esc 关闭"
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
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use serde_json::json;

    use crate::client::LOCAL_HOST_ID;
    use crate::client::protocol::{AgentSnapshot, PendingPermission};
    use crate::state::AppState;

    fn render_to_string(state: &mut AppState, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                state.layout.modal = Some(super::render_permission_detail(frame, area, state));
            })
            .unwrap();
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

    #[test]
    fn renders_shell_detail_cwd_and_all_actions() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            provider: "claude".to_owned(),
            status: "running".to_owned(),
            title: Some("Builder".to_owned()),
            pending_permissions: vec![
                PendingPermission::from_value(&json!({
                    "id": "p1",
                    "provider": "claude",
                    "name": "Bash",
                    "kind": "tool",
                    "title": "Run tests",
                    "description": "Verify crate",
                    "detail": {"type": "shell", "command": "cargo test --all", "cwd": "/work/repo"},
                    "actions": [
                        {"id": "deny", "label": "Deny", "behavior": "deny", "variant": "danger", "intent": "dismiss"},
                        {"id": "once", "label": "Allow once", "behavior": "allow", "variant": "primary"},
                        {"id": "always", "label": "Allow always", "behavior": "allow", "variant": "outline"}
                    ]
                }))
                .unwrap(),
            ],
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        state.open_permission_detail_modal();

        let rendered = render_to_string(&mut state, 90, 28);
        assert!(rendered.contains("Permission Details"), "{rendered}");
        assert!(rendered.contains("Run tests"), "{rendered}");
        assert!(rendered.contains("/work/repo"), "{rendered}");
        assert!(rendered.contains("$ cargo test --all"), "{rendered}");
        assert!(rendered.contains("Allow once"), "{rendered}");
        assert!(rendered.contains("Allow always"), "{rendered}");
        assert!(rendered.contains("Deny"), "{rendered}");
        let layout = state.layout.modal.as_ref().unwrap();
        assert_eq!(layout.permission_actions.len(), 3);
    }

    #[test]
    fn renders_plan_markdown_and_collapses_on_toggle() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            provider: "codex".to_owned(),
            status: "running".to_owned(),
            title: Some("Planner".to_owned()),
            pending_permissions: vec![
                PendingPermission::from_value(&json!({
                    "id": "p-plan",
                    "provider": "codex",
                    "name": "CodexPlanApproval",
                    "kind": "plan",
                    "metadata": {"planText": "# Migration Plan\n\n- Update schema\n- Run tests"},
                    "actions": [
                        {"id": "dismiss", "label": "Dismiss", "behavior": "deny", "intent": "dismiss"},
                        {"id": "implement", "label": "Implement", "behavior": "allow", "variant": "primary", "intent": "implement"}
                    ]
                }))
                .unwrap(),
            ],
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        state.open_permission_detail_modal();

        let expanded = render_to_string(&mut state, 86, 26);
        assert!(expanded.contains("Plan Approval"), "{expanded}");
        assert!(expanded.contains("Pending approval"), "{expanded}");
        assert!(expanded.contains("Migration Plan"), "{expanded}");
        assert!(expanded.contains("Update schema"), "{expanded}");
        assert!(
            state
                .layout
                .modal
                .as_ref()
                .unwrap()
                .permission_plan_toggle
                .is_some()
        );

        state.toggle_permission_detail_plan();
        let collapsed = render_to_string(&mut state, 86, 26);
        assert!(collapsed.contains("▸ Plan"), "{collapsed}");
        assert!(!collapsed.contains("Update schema"), "{collapsed}");
    }

    #[test]
    fn renders_narrow_terminal_without_panicking() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            provider: "claude".to_owned(),
            status: "running".to_owned(),
            pending_permissions: vec![
                PendingPermission::from_value(&json!({
                    "id": "p-edit",
                    "provider": "claude",
                    "name": "Edit",
                    "kind": "tool",
                    "detail": {
                        "type": "edit",
                        "filePath": "/very/long/path/to/some/module/file.rs",
                        "oldString": "let x = 1;",
                        "newString": "let x = 2;"
                    },
                    "actions": [
                        {"id": "deny", "label": "Deny", "behavior": "deny"},
                        {"id": "once", "label": "Allow once", "behavior": "allow", "variant": "primary"},
                        {"id": "session", "label": "Allow session", "behavior": "allow", "variant": "outline"}
                    ]
                }))
                .unwrap(),
            ],
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        state.open_permission_detail_modal();

        let rendered = render_to_string(&mut state, 36, 14);
        assert!(rendered.contains("Permission"), "{rendered}");
        assert!(!state.layout.modal.as_ref().unwrap().permission_actions.is_empty());
    }

    #[test]
    fn renders_uncertain_error_diff_and_queue_nav_hotspots() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            provider: "claude".to_owned(),
            status: "running".to_owned(),
            title: Some("Editor".to_owned()),
            pending_permissions: vec![
                PendingPermission::from_value(&json!({
                    "id": "p1",
                    "provider": "claude",
                    "name": "Edit",
                    "kind": "tool",
                    "detail": {
                        "type": "edit",
                        "filePath": "src/main.rs",
                        "unifiedDiff": "@@ -1,2 +1,2 @@\n-old line\n+new line"
                    },
                    "actions": [
                        {"id": "deny", "label": "Deny", "behavior": "deny"},
                        {"id": "allow", "label": "Allow", "behavior": "allow", "variant": "primary"}
                    ]
                }))
                .unwrap(),
                PendingPermission::from_value(&json!({
                    "id": "p2",
                    "provider": "claude",
                    "name": "Bash",
                    "kind": "tool",
                    "detail": {"type": "shell", "command": "echo hi"}
                }))
                .unwrap(),
            ],
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        state.open_permission_detail_modal();
        if let Some(crate::state::Modal::PermissionDetail(modal)) = &mut state.modal {
            modal.submitting = true;
            modal.slow = true;
            modal.uncertain = true;
        }
        let rendered = render_to_string(&mut state, 90, 26);
        assert!(rendered.contains("(1/2)"), "{rendered}");
        assert!(rendered.contains("src/main.rs"), "{rendered}");
        assert!(rendered.contains("-old line"), "{rendered}");
        assert!(rendered.contains("+new line"), "{rendered}");
        assert!(rendered.contains("[r] Check status"), "{rendered}");
        let layout = state.layout.modal.as_ref().unwrap();
        assert!(layout.permission_prev.is_some());
        assert!(layout.permission_next.is_some());
        assert!(layout.permission_check_status.is_some());

        if let Some(crate::state::Modal::PermissionDetail(modal)) = &mut state.modal {
            modal.uncertain = false;
            modal.submitting = false;
            modal.error = Some("permission expired".to_owned());
        }
        let rendered_err = render_to_string(&mut state, 90, 26);
        assert!(rendered_err.contains("permission expired"), "{rendered_err}");
    }
}
