use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::client::protocol::{AgentSnapshot, TimelineEntry};
use crate::state::timeline::{
    ItemCategory, Row, Timeline, TimelineMode, collapsed_segment_key, item_category,
    item_role_label, item_text, item_type, tool_detail_lines, tool_summary, truncate_chars,
};
use crate::state::{ClickKind, TimelineView};
use crate::ui::apply_line_hover_bg;
use crate::ui::sidebar::fit_text;

fn char_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(0)
}

/// Wrap arbitrary text to a display width, respecting CJK wide characters.
pub fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    if text.is_empty() {
        return vec![String::new()];
    }
    for source_line in text.split('\n') {
        if source_line.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut col = 0usize;
        for ch in source_line.chars() {
            let w = char_width(ch);
            if col + w > width && !current.is_empty() {
                out.push(std::mem::take(&mut current));
                col = 0;
            }
            current.push(ch);
            col += w;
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

fn wrap_limited(text: &str, width: usize, max_lines: usize) -> Vec<String> {
    let mut lines = wrap_text(text, width);
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        let last = lines.last_mut().expect("non-empty");
        if !last.ends_with('…') {
            last.push('…');
        }
    }
    lines
}

const WORKING_SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn working_spinner(tick: u64) -> &'static str {
    WORKING_SPINNER[(tick % WORKING_SPINNER.len() as u64) as usize]
}

fn role_header_line(
    selection_marker: &str,
    role: &str,
    color: Color,
    width: usize,
) -> Line<'static> {
    let mut spans = Vec::new();
    spans.push(Span::styled(
        selection_marker.to_owned(),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    ));
    let label = format!(" {role} ");
    let label_width: usize = label.chars().map(char_width).sum();
    spans.push(Span::styled(
        label,
        Style::default()
            .bg(color)
            .fg(Color::Black)
            .add_modifier(Modifier::BOLD),
    ));
    let rule = width.saturating_sub(1 + label_width);
    if rule > 0 {
        spans.push(Span::styled(
            "─".repeat(rule),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ));
    }
    Line::from(spans)
}

fn latest_user_prompt(entries: &[TimelineEntry]) -> Option<String> {
    entries
        .iter()
        .rev()
        .find(|entry| item_type(&entry.item) == "user_message")
        .map(|entry| item_text(&entry.item))
        .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|text| !text.is_empty())
}

#[derive(Debug, Clone, Copy)]
enum LineTarget {
    Entry { index: usize, is_tool: bool },
    Collapsed { start: usize, end: usize },
}

#[derive(Debug, Default)]
pub struct TimelineRenderRows {
    pub items: Vec<(u16, usize, bool)>,
    pub collapsed: Vec<(u16, usize, usize)>,
}

fn entry_anchor(target: LineTarget) -> usize {
    match target {
        LineTarget::Entry { index, .. } => index,
        LineTarget::Collapsed { start, .. } => start,
    }
}

#[allow(clippy::too_many_arguments)]
fn push_entry_lines(
    lines: &mut Vec<Line<'static>>,
    line_meta: &mut Vec<Option<LineTarget>>,
    index: usize,
    entry: &TimelineEntry,
    selected: bool,
    expanded: bool,
    width: usize,
    compact_key_event: bool,
) {
    let selection_marker = if selected { "▌" } else { " " };
    let kind = item_type(&entry.item);
    let role = item_role_label(&entry.item);
    let role_color = match kind {
        "user_message" => Color::Cyan,
        "assistant_message" => Color::Green,
        "reasoning" => Color::Yellow,
        "tool_call" => Color::Magenta,
        "error" => Color::Red,
        "notification" => Color::LightYellow,
        _ => Color::Gray,
    };
    let is_tool = kind == "tool_call";
    if compact_key_event {
        let text = item_text(&entry.item);
        let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let body = truncate_chars(&compact, 240);
        let header = if body.is_empty() {
            format!("{selection_marker}[{role}]")
        } else {
            format!("{selection_marker}[{role}] {body}")
        };
        lines.push(Line::from(Span::styled(
            fit_text(&header, width.max(1)),
            Style::default().fg(role_color).add_modifier(Modifier::BOLD),
        )));
        line_meta.resize(lines.len(), Some(LineTarget::Entry { index, is_tool }));
        lines.push(Line::from(""));
        line_meta.push(None);
        return;
    }
    match kind {
        "user_message" | "assistant_message" => {
            lines.push(role_header_line(selection_marker, role, role_color, width));
            let text = item_text(&entry.item);
            if !text.trim().is_empty() {
                let bar = if kind == "user_message" { "┃" } else { "│" };
                let bar_style = Style::default().fg(role_color).add_modifier(Modifier::BOLD);
                let wrapped = wrap_limited(&text, width.saturating_sub(2).max(1), 300);
                for line in wrapped {
                    lines.push(Line::from(vec![
                        Span::styled(format!("{bar} "), bar_style),
                        Span::styled(line, Style::default().fg(Color::White)),
                    ]));
                }
            }
        }
        "tool_call" => {
            let marker = if expanded { "▾" } else { "▸" };
            let summary = tool_summary(&entry.item);
            let header = format!(
                "{marker} [Tool] {summary} <Enter {}>",
                if expanded { "折叠" } else { "展开" }
            );
            let wrapped = wrap_limited(&header, width, 6);
            for (line_index, text) in wrapped.into_iter().enumerate() {
                let style = if line_index == 0 {
                    Style::default().fg(role_color).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(role_color)
                };
                let prefix = if line_index == 0 {
                    selection_marker
                } else {
                    " "
                };
                lines.push(Line::from(Span::styled(format!("{prefix}{text}"), style)));
            }
            if expanded {
                let details = tool_detail_lines(&entry.item);
                let mut emitted = 0usize;
                for detail in details {
                    if emitted >= 80 {
                        lines.push(Line::from(Span::styled(
                            "     … (truncated)",
                            Style::default().fg(Color::DarkGray),
                        )));
                        break;
                    }
                    let wrapped = wrap_limited(&detail, width.saturating_sub(6).max(1), 40);
                    for text in wrapped {
                        lines.push(Line::from(Span::styled(
                            format!("     {text}"),
                            Style::default().fg(Color::Gray),
                        )));
                        emitted += 1;
                    }
                }
            }
        }
        "reasoning" => {
            let text = item_text(&entry.item);
            let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let summary = truncate_chars(&compact, 220);
            let header = format!("[{role}] {summary}");
            let wrapped = wrap_limited(&header, width, 8);
            for (line_index, text) in wrapped.into_iter().enumerate() {
                let prefix = if line_index == 0 {
                    selection_marker
                } else {
                    " "
                };
                lines.push(Line::from(Span::styled(
                    format!("{prefix}{text}"),
                    Style::default()
                        .fg(role_color)
                        .add_modifier(Modifier::ITALIC),
                )));
            }
        }
        _ => {
            let header = format!("[{role}]");
            lines.push(Line::from(Span::styled(
                format!("{selection_marker}{header}"),
                Style::default().fg(role_color).add_modifier(Modifier::BOLD),
            )));
            let text = item_text(&entry.item);
            if !text.trim().is_empty() {
                let wrapped = wrap_limited(&text, width.saturating_sub(2).max(1), 300);
                for line in wrapped {
                    lines.push(Line::from(Span::styled(
                        format!("  {line}"),
                        Style::default().fg(Color::White),
                    )));
                }
            }
        }
    }
    line_meta.resize(lines.len(), Some(LineTarget::Entry { index, is_tool }));
    lines.push(Line::from(""));
    line_meta.push(None);
}

#[allow(clippy::too_many_arguments)]
pub fn render_timeline(
    frame: &mut Frame,
    area: Rect,
    agent: Option<&AgentSnapshot>,
    timeline: Option<&Timeline>,
    mode: TimelineMode,
    view: &mut TimelineView,
    focused: bool,
    animation_tick: u64,
    hover_target: Option<&ClickKind>,
) -> TimelineRenderRows {
    let title_style = Style::default()
        .fg(Color::White)
        .add_modifier(Modifier::BOLD);
    let title = match agent {
        Some(agent) => Line::from(Span::styled(
            format!(
                " Agent: {} [{} · {}] · {} ",
                agent.display_title(),
                agent.provider,
                agent.status,
                mode.label()
            ),
            title_style,
        )),
        None => Line::from(Span::styled(
            format!(" Agent: (none) · {} ", mode.label()),
            title_style,
        )),
    };
    let entries: &[TimelineEntry] = timeline.map(|t| t.entries.as_slice()).unwrap_or(&[]);
    let running = agent.is_some_and(|agent| agent.status == "running");
    let border_style = if focused {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let mut block = Block::bordered().title(title).border_style(border_style);
    if running {
        block = block.title_bottom(Line::from(Span::styled(
            format!(
                " {} 正在工作… · x / Ctrl+C 停止 ",
                working_spinner(animation_tick)
            ),
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )));
    } else if agent.is_some_and(|agent| !matches!(agent.status.as_str(), "initializing"))
        && let Some(prompt) = latest_user_prompt(entries)
    {
        let text = fit_text(
            &format!(" You: {prompt} "),
            area.width.saturating_sub(2) as usize,
        );
        block = block.title_bottom(Line::from(Span::styled(
            text,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )));
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height < 1 {
        view.height = 0;
        view.total_lines = 0;
        return TimelineRenderRows::default();
    }

    let width = inner.width as usize;
    let height = inner.height as usize;
    if entries.is_empty() {
        view.height = height;
        view.total_lines = 1;
        view.scroll = 0;
        view.top_entry = None;
        view.pending_scroll_entry = None;
        let line = Line::from(Span::styled(
            if agent.is_some() {
                "  No timeline entries yet."
            } else {
                "  Select an agent in the sidebar."
            },
            Style::default().fg(Color::DarkGray),
        ));
        frame.render_widget(Paragraph::new(vec![line]), inner);
        return TimelineRenderRows::default();
    }

    let pending_anchor = view.pending_scroll_entry.take();
    let rows = view.projection.rows(entries, mode, running);
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut line_meta: Vec<Option<LineTarget>> = Vec::new();
    for row in rows {
        match row {
            Row::Item(index) => {
                let index = *index;
                let entry = &entries[index];
                let selected =
                    view.selected_entry == Some(index) && view.selected_collapsed.is_none();
                let expanded = view.expanded.contains(&entry.entry_key());
                let compact = mode == TimelineMode::Conversation
                    && item_category(item_type(&entry.item)) == ItemCategory::KeyEvent;
                push_entry_lines(
                    &mut lines,
                    &mut line_meta,
                    index,
                    entry,
                    selected,
                    expanded,
                    width,
                    compact,
                );
            }
            Row::Collapsed { range, summary } => {
                let range = range.clone();
                let key = collapsed_segment_key(entries, range.start);
                let expanded = view.expanded.contains(&key);
                let selected = if expanded {
                    view.selected_collapsed == Some(range.start)
                } else {
                    view.selected_collapsed == Some(range.start)
                        || view.selected_entry.is_some_and(|i| range.contains(&i))
                };
                let marker = if selected { "▌" } else { " " };
                let arrow = if expanded { "▾" } else { "▸" };
                let action = if expanded { "收起" } else { "展开" };
                let header = format!("{marker}{arrow} {summary}  <Enter {action}>");
                let style = Style::default().fg(Color::Gray).add_modifier(if selected {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                });
                lines.push(Line::from(Span::styled(
                    fit_text(&header, width.max(1)),
                    style,
                )));
                line_meta.push(Some(LineTarget::Collapsed {
                    start: range.start,
                    end: range.end,
                }));
                if expanded {
                    for index in range {
                        let entry = &entries[index];
                        let child_selected =
                            view.selected_entry == Some(index) && view.selected_collapsed.is_none();
                        let child_expanded = view.expanded.contains(&entry.entry_key());
                        push_entry_lines(
                            &mut lines,
                            &mut line_meta,
                            index,
                            entry,
                            child_selected,
                            child_expanded,
                            width,
                            false,
                        );
                    }
                } else {
                    lines.push(Line::from(""));
                    line_meta.push(None);
                }
            }
        }
    }

    for (line, meta) in lines.iter_mut().zip(line_meta.iter()) {
        let hovered = match (meta, hover_target) {
            (
                Some(LineTarget::Entry { index, is_tool }),
                Some(ClickKind::TimelineEntry {
                    index: hover_index,
                    is_tool: hover_is_tool,
                }),
            ) => index == hover_index && is_tool == hover_is_tool,
            (
                Some(LineTarget::Collapsed { start, end }),
                Some(ClickKind::TimelineCollapsed {
                    start: hover_start,
                    end: hover_end,
                }),
            ) => start == hover_start && end == hover_end,
            _ => false,
        };
        if hovered {
            apply_line_hover_bg(line, width, true);
        }
    }

    let total = lines.len();
    view.height = height;
    view.total_lines = total;
    if view.follow {
        view.scroll = total.saturating_sub(height);
    } else {
        if let Some(anchor) = pending_anchor
            && let Some(line_index) = line_meta.iter().position(|meta| match meta {
                Some(LineTarget::Entry { index, .. }) => *index == anchor,
                Some(LineTarget::Collapsed { start, end }) => *start <= anchor && anchor < *end,
                None => false,
            })
        {
            view.scroll = line_index;
        }
        view.scroll = view.scroll.min(total.saturating_sub(height));
    }
    let start = view.scroll.min(total);
    let end = (start + height).min(total);
    view.top_entry = line_meta
        .get(start..total)
        .and_then(|rest| rest.iter().flatten().next().copied())
        .map(entry_anchor);
    let visible: Vec<Line> = lines[start..end].to_vec();
    frame.render_widget(Paragraph::new(visible), inner);

    let mut rendered = TimelineRenderRows::default();
    for (offset, meta) in line_meta[start..end].iter().enumerate() {
        match meta {
            Some(LineTarget::Entry { index, is_tool }) => {
                rendered
                    .items
                    .push((inner.y + offset as u16, *index, *is_tool))
            }
            Some(LineTarget::Collapsed { start, end }) => {
                rendered
                    .collapsed
                    .push((inner.y + offset as u16, *start, *end))
            }
            None => {}
        }
    }
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cjk_wrap_respects_display_width() {
        let text = "请帮我检查登录超时问题，并修复认证模块中的边界条件。";
        let lines = wrap_text(text, 12);
        assert!(lines.len() > 1);
        for line in &lines {
            let width: usize = line.chars().map(char_width).sum();
            assert!(width <= 12, "line too wide: {line:?} ({width})");
        }
        assert_eq!(lines.join(""), text);
    }

    #[test]
    fn wrap_handles_newlines_and_empty() {
        let lines = wrap_text("a\n\n中文 English", 6);
        assert!(
            lines
                .iter()
                .all(|line| line.chars().map(char_width).sum::<usize>() <= 6)
        );
        assert_eq!(wrap_text("", 10), vec![String::new()]);
    }
}
