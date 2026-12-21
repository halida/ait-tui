use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::client::protocol::{AgentSnapshot, TimelineEntry};
use crate::state::timeline::{
    ItemCategory, Row, Timeline, TimelineLineTarget as LineTarget, TimelineLinesCache,
    TimelineLinesKey, TimelineMode, collapsed_segment_key, item_category, item_role_label,
    item_text, item_type, tool_detail_lines, tool_summary, truncate_chars,
};
use crate::state::{ClickKind, TimelineView};
use crate::ui::{HOVER_BG, apply_line_hover_bg};
use crate::ui::markdown::{MarkdownCache, render_with_prefix};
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

/// Attach the timeline/bot bottom-border titles: the transient status message
/// on the left and an optional trailing hint (working spinner or last prompt)
/// on the right. The trailing hint has priority on narrow widths; the status
/// message is truncated or omitted rather than overlapping it.
pub(crate) fn with_bottom_titles<'a>(
    mut block: Block<'a>,
    area_width: u16,
    status_message: &str,
    trailing: Option<(String, Style)>,
) -> Block<'a> {
    let available = area_width.saturating_sub(2) as usize;
    if available == 0 {
        return block;
    }
    let status = status_message.trim();
    let status = if status.is_empty() {
        None
    } else {
        Some(format!(" {status} "))
    };
    match (status, trailing) {
        (None, None) => block,
        (None, Some((text, style))) => {
            let fitted = fit_text(&text, available);
            block.title_bottom(Line::from(Span::styled(fitted, style)).left_aligned())
        }
        (Some(status), None) => {
            let fitted = fit_text(&status, available);
            block.title_bottom(
                Line::from(Span::styled(fitted, Style::default().fg(Color::Cyan)))
                    .left_aligned(),
            )
        }
        (Some(status), Some((text, style))) => {
            let status_natural = status.chars().map(char_width).sum::<usize>();
            let trailing_natural = text.chars().map(char_width).sum::<usize>();
            let gap = 1usize;
            let (status_text, trailing_text) =
                if status_natural + gap + trailing_natural <= available {
                    (status, text)
                } else if available >= 12 {
                    // Share the row so a long trailing prompt cannot hide the
                    // status message completely. The trailing hint keeps the
                    // larger share; the status gets at most a third.
                    let status_budget = status_natural.min((available / 3).max(4));
                    let status_fitted = fit_text(&status, status_budget);
                    let status_width = status_fitted.chars().map(char_width).sum::<usize>();
                    let trailing_budget = available.saturating_sub(status_width + gap);
                    let trailing_fitted = fit_text(&text, trailing_budget);
                    (status_fitted, trailing_fitted)
                } else {
                    // Too narrow to show both: keep only the trailing hint.
                    (String::new(), fit_text(&text, available))
                };
            if !status_text.is_empty() {
                block = block.title_bottom(
                    Line::from(Span::styled(status_text, Style::default().fg(Color::Cyan)))
                        .left_aligned(),
                );
            }
            block.title_bottom(
                Line::from(Span::styled(trailing_text, style)).right_aligned(),
            )
        }
    }
}

const REWIND_BADGE: &str = " [z 回退]";

fn role_header_line_with_badge(
    selection_marker: &str,
    role: &str,
    color: Color,
    width: usize,
    badge: Option<&str>,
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
    let badge_width = badge
        .map(|text| text.chars().map(char_width).sum::<usize>())
        .unwrap_or(0);
    let show_badge = badge.is_some() && 1 + label_width + badge_width < width;
    let rule = if show_badge {
        width.saturating_sub(1 + label_width + badge_width)
    } else {
        width.saturating_sub(1 + label_width)
    };
    if rule > 0 {
        spans.push(Span::styled(
            "─".repeat(rule),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ));
    }
    if show_badge && let Some(badge) = badge {
        spans.push(Span::styled(
            badge.to_owned(),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ));
    }
    Line::from(spans)
}

pub(crate) fn role_header_line(
    selection_marker: &str,
    role: &str,
    color: Color,
    width: usize,
) -> Line<'static> {
    role_header_line_with_badge(selection_marker, role, color, width, None)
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

#[derive(Debug, Default)]
pub struct TimelineRenderRows {
    pub items: Vec<(u16, usize, bool)>,
    pub collapsed: Vec<(u16, usize, usize)>,
    pub rewind_button: Option<(Rect, usize)>,
}

fn line_is_hovered(meta: &Option<LineTarget>, hover_target: &ClickKind) -> bool {
    match (meta, hover_target) {
        (
            Some(LineTarget::Entry {
                index,
                is_tool: true,
            }),
            ClickKind::TimelineEntry {
                index: hover_index,
                is_tool: true,
            },
        ) => index == hover_index,
        (
            Some(LineTarget::Collapsed { start, end }),
            ClickKind::TimelineCollapsed {
                start: hover_start,
                end: hover_end,
            },
        ) => start == hover_start && end == hover_end,
        _ => false,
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
    can_rewind: bool,
    markdown_cache: &mut MarkdownCache,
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
            let show_rewind = kind == "user_message"
                && selected
                && can_rewind
                && entry.message_id().is_some();
            let badge = show_rewind.then_some(REWIND_BADGE);
            lines.push(role_header_line_with_badge(
                selection_marker,
                role,
                role_color,
                width,
                badge,
            ));
            let text = item_text(&entry.item);
            if !text.trim().is_empty() {
                let bar = if kind == "user_message" { "┃" } else { "│" };
                let bar_style = Style::default().fg(role_color).add_modifier(Modifier::BOLD);
                render_with_prefix(
                    lines,
                    markdown_cache,
                    &text,
                    width,
                    &format!("{bar} "),
                    bar_style,
                );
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

#[derive(Debug, Clone)]
pub(crate) struct ConversationAction {
    pub label: String,
    pub color: Color,
    pub hovered: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct ConversationFrameLayout {
    pub inner: Rect,
    pub top_right_actions: Vec<Option<Rect>>,
}

pub(crate) fn conversation_trailing_title(
    running: bool,
    initializing: bool,
    latest_prompt: Option<String>,
    animation_tick: u64,
) -> Option<(String, Style)> {
    if running {
        Some((
            format!(
                " {} 正在工作… · x / Ctrl+C 停止 ",
                working_spinner(animation_tick)
            ),
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        ))
    } else if !initializing
        && let Some(prompt) = latest_prompt
    {
        Some((
            format!(" You: {prompt} "),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
    } else {
        None
    }
}

/// Shared conversation box frame used by both ordinary Agent tabs and the Bot
/// Chat tab: top title, optional top-right action button (e.g. Bot `[设置]`),
/// focus-aware border, and bottom status / working-or-last-prompt hints.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_conversation_frame(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    focused: bool,
    running: bool,
    initializing: bool,
    latest_prompt: Option<String>,
    animation_tick: u64,
    status_message: &str,
    top_right_actions: &[ConversationAction],
) -> ConversationFrameLayout {
    let title_style = Style::default()
        .fg(Color::White)
        .add_modifier(Modifier::BOLD);
    let border_style = if focused {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let available = area.width.saturating_sub(2) as usize;
    let mut block = Block::bordered().border_style(border_style);
    let mut action_rects: Vec<Option<Rect>> = vec![None; top_right_actions.len()];

    let total_actions_width: usize = top_right_actions
        .iter()
        .map(|action| action.label.chars().map(char_width).sum::<usize>())
        .sum();

    if !top_right_actions.is_empty()
        && area.height >= 1
        && total_actions_width > 0
        && available >= total_actions_width
    {
        let title_budget = available.saturating_sub(total_actions_width + 1);
        if title_budget > 0 {
            block = block.title(Line::from(Span::styled(
                fit_text(title, title_budget),
                title_style,
            )));
        }
        let mut spans = Vec::with_capacity(top_right_actions.len());
        let mut cursor_x = area
            .x
            .saturating_add(area.width.saturating_sub(1))
            .saturating_sub(total_actions_width as u16);
        for (idx, action) in top_right_actions.iter().enumerate() {
            let width: usize = action.label.chars().map(char_width).sum();
            let mut action_style = Style::default()
                .fg(action.color)
                .add_modifier(Modifier::BOLD);
            if action.hovered {
                action_style.bg = Some(HOVER_BG);
            }
            spans.push(Span::styled(action.label.clone(), action_style));
            if width > 0 {
                action_rects[idx] = Some(Rect::new(cursor_x, area.y, width as u16, 1));
                cursor_x = cursor_x.saturating_add(width as u16);
            }
        }
        block = block.title_top(Line::from(spans).right_aligned());
    } else if available > 0 {
        block = block.title(Line::from(Span::styled(
            fit_text(title, available),
            title_style,
        )));
    }

    let trailing_title =
        conversation_trailing_title(running, initializing, latest_prompt, animation_tick);
    let block = with_bottom_titles(block, area.width, status_message, trailing_title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    ConversationFrameLayout {
        inner,
        top_right_actions: action_rects,
    }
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
    can_rewind: bool,
    animation_tick: u64,
    hover_target: Option<&ClickKind>,
    status_message: &str,
) -> TimelineRenderRows {
    let title = match agent {
        Some(agent) => format!(
            " Agent: {} [{} · {}] · {} ",
            agent.display_title(),
            agent.provider,
            agent.status,
            mode.label()
        ),
        None => format!(" Agent: (none) · {} ", mode.label()),
    };
    let entries: &[TimelineEntry] = timeline.map(|t| t.entries.as_slice()).unwrap_or(&[]);
    let running = agent.is_some_and(|agent| agent.status == "running");
    let initializing = agent.is_none_or(|agent| agent.status == "initializing");
    let latest_prompt = latest_user_prompt(entries);
    let inner = render_conversation_frame(
        frame,
        area,
        &title,
        focused,
        running,
        initializing,
        latest_prompt,
        animation_tick,
        status_message,
        &[],
    )
    .inner;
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
    let cache_key = TimelineLinesKey {
        entries_revision: timeline.map(|timeline| timeline.revision).unwrap_or(0),
        entries_len: entries.len(),
        width,
        mode,
        running,
        expanded: view.expanded.clone(),
        selected_entry: view.selected_entry,
        selected_collapsed: view.selected_collapsed,
        can_rewind,
    };
    let cache_hit = view
        .lines_cache
        .as_ref()
        .is_some_and(|cache| cache.key == cache_key);
    if !cache_hit {
        let previous_cache = view.lines_cache.take();
        let generation = previous_cache
            .as_ref()
            .map(|cache| cache.generation + 1)
            .unwrap_or(1);
        let mut markdown_cache = previous_cache
            .map(|cache| cache.markdown_cache)
            .unwrap_or_default();
        let mut lines: Vec<Line<'static>> = Vec::new();
        let mut line_meta: Vec<Option<LineTarget>> = Vec::new();
        {
            let rows = view.projection.rows(entries, mode, running);
            for row in rows {
                match row {
                    Row::Item(index) => {
                        let index = *index;
                        let entry = &entries[index];
                        let selected = view.selected_entry == Some(index)
                            && view.selected_collapsed.is_none();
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
                            can_rewind,
                            &mut markdown_cache,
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
                                let child_selected = view.selected_entry == Some(index)
                                    && view.selected_collapsed.is_none();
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
                                    can_rewind,
                                    &mut markdown_cache,
                                );
                            }
                        } else {
                            lines.push(Line::from(""));
                            line_meta.push(None);
                        }
                    }
                }
            }
        }
        view.lines_cache = Some(TimelineLinesCache {
            key: cache_key,
            generation,
            lines,
            line_meta,
            markdown_cache,
        });
    }

    let (total, scroll, top_entry) = {
        let cache = view.lines_cache.as_ref().expect("lines cache populated");
        let total = cache.lines.len();
        let scroll = if view.follow {
            total.saturating_sub(height)
        } else {
            let mut scroll = view.scroll;
            if let Some(anchor) = pending_anchor
                && let Some(line_index) = cache.line_meta.iter().position(|meta| match meta {
                    Some(LineTarget::Entry { index, .. }) => *index == anchor,
                    Some(LineTarget::Collapsed { start, end }) => {
                        *start <= anchor && anchor < *end
                    }
                    None => false,
                })
            {
                scroll = line_index;
            }
            scroll.min(total.saturating_sub(height))
        };
        let top_entry = cache
            .line_meta
            .get(scroll..total)
            .and_then(|rest| rest.iter().flatten().next().copied())
            .map(|target| match target {
                LineTarget::Entry { index, .. } => index,
                LineTarget::Collapsed { start, .. } => start,
            });
        (total, scroll, top_entry)
    };
    view.height = height;
    view.total_lines = total;
    view.scroll = scroll;
    view.top_entry = top_entry;

    let cache = view.lines_cache.as_ref().expect("lines cache populated");
    let start = scroll.min(total);
    let end = (start + height).min(total);
    let meta_slice = &cache.line_meta[start..end];
    let mut visible: Vec<Line<'static>> = cache.lines[start..end].to_vec();

    // Locate the inline `[z 回退]` button on the currently selected rewindable
    // user message header row, if it is within the visible viewport.
    let mut rewind_button = None;
    if can_rewind
        && view.selected_collapsed.is_none()
        && let Some(selected_idx) = view.selected_entry
        && let Some(entry) = entries.get(selected_idx)
        && item_type(&entry.item) == "user_message"
        && entry.message_id().is_some()
        && let Some(first_line_idx) = cache.line_meta.iter().position(|meta| {
            matches!(
                meta,
                Some(LineTarget::Entry { index, is_tool: false }) if *index == selected_idx
            )
        })
        && first_line_idx >= start
        && first_line_idx < end
    {
        let badge_w = REWIND_BADGE.chars().map(char_width).sum::<usize>();
        let label_w = " You ".chars().map(char_width).sum::<usize>();
        if 1 + label_w + badge_w < width {
            let offset = first_line_idx - start;
            let btn_x = inner.x + width.saturating_sub(badge_w) as u16;
            let btn_y = inner.y + offset as u16;
            rewind_button = Some((Rect::new(btn_x, btn_y, badge_w as u16, 1), selected_idx));
            if hover_target == Some(&ClickKind::TimelineRewind(selected_idx))
                && let Some(last_span) = visible[offset].spans.last_mut()
            {
                last_span.style = last_span
                    .style
                    .bg(HOVER_BG)
                    .add_modifier(Modifier::UNDERLINED);
            }
        }
    }

    if let Some(hover_target) = hover_target {
        for (line, meta) in visible.iter_mut().zip(meta_slice.iter()) {
            if line_is_hovered(meta, hover_target) {
                apply_line_hover_bg(line, width, true);
            }
        }
    }
    frame.render_widget(Paragraph::new(visible), inner);

    let mut rendered = TimelineRenderRows {
        rewind_button,
        ..Default::default()
    };
    for (offset, meta) in meta_slice.iter().enumerate() {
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
