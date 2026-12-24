use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::client::protocol::{AgentSnapshot, TimelineEntry};
use crate::quota::item_quota_failure_id;
use crate::state::timeline::{
    ItemCategory, Row, Timeline, TimelineLineTarget as LineTarget, TimelineMode, TurnEndMeta,
    assistant_turn_end_meta, collapsed_segment_key, entry_is_expanded, item_category,
    item_role_label, item_text, item_type, tool_detail_lines, tool_summary, truncate_chars,
};
use std::collections::HashMap;

use crate::state::{ClickKind, TimelineView, is_pending_agent_tab_id};
use crate::ui::apply_line_hover_bg;
use crate::ui::markdown::{self, MarkdownCache, render_with_prefix};
use crate::ui::sidebar::fit_text;
use crate::ui::theme;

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
    area: Rect,
    status_message: &str,
    trailing: Option<(String, Style)>,
    queued_clickable: bool,
    status_hovered: bool,
) -> (Block<'a>, Option<Rect>) {
    let available = area.width.saturating_sub(2) as usize;
    if available == 0 || area.height == 0 {
        return (block, None);
    }
    let status_core = status_message.trim();
    if status_core.is_empty() {
        return match trailing {
            None => (block, None),
            Some((text, style)) => {
                let fitted = fit_text(&text, available);
                let block =
                    block.title_bottom(Line::from(Span::styled(fitted, style)).left_aligned());
                (block, None)
            }
        };
    }
    let queued = queued_clickable && status_core == "Message queued";
    let status_core = if queued {
        format!("{status_core} [Q]")
    } else {
        status_core.to_owned()
    };
    let status = format!(" {status_core} ");
    let mut status_style = Style::default().fg(theme::active().accent);
    if queued {
        status_style = status_style.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
        if status_hovered {
            status_style = status_style
                .bg(theme::active().hover_bg)
                .fg(theme::active().hover_fg);
        }
    }
    let bottom_y = area.y + area.height - 1;
    let status_rect = |width: usize| -> Option<Rect> {
        (queued && width > 0).then(|| {
            Rect::new(
                area.x.saturating_add(1),
                bottom_y,
                width.min(available) as u16,
                1,
            )
        })
    };
    match trailing {
        None => {
            let fitted = fit_text(&status, available);
            let width = display_width(&fitted);
            let block =
                block.title_bottom(Line::from(Span::styled(fitted, status_style)).left_aligned());
            (block, status_rect(width))
        }
        Some((text, style)) => {
            let status_natural = display_width(&status);
            let trailing_natural = display_width(&text);
            let gap = 1usize;
            if status_natural + gap + trailing_natural <= available {
                block = block
                    .title_bottom(Line::from(Span::styled(status, status_style)).left_aligned());
                block = block.title_bottom(Line::from(Span::styled(text, style)).right_aligned());
                let rect = status_rect(status_natural);
                (block, rect)
            } else if available >= 12 {
                // Share the row so a long trailing prompt cannot hide the
                // status message completely. The trailing hint keeps the
                // larger share; the status gets at most a third.
                let status_budget = status_natural.min((available / 3).max(4));
                let status_fitted = fit_text(&status, status_budget);
                let status_width = display_width(&status_fitted);
                let trailing_budget = available.saturating_sub(status_width + gap);
                let trailing_fitted = fit_text(&text, trailing_budget);
                if status_width > 0 {
                    block = block.title_bottom(
                        Line::from(Span::styled(status_fitted, status_style)).left_aligned(),
                    );
                    block = block.title_bottom(
                        Line::from(Span::styled(trailing_fitted, style)).right_aligned(),
                    );
                    let rect = status_rect(status_width);
                    (block, rect)
                } else {
                    block = block.title_bottom(
                        Line::from(Span::styled(trailing_fitted, style)).right_aligned(),
                    );
                    (block, None)
                }
            } else {
                // Too narrow to show both: keep only the trailing hint.
                let fitted = fit_text(&text, available);
                let block =
                    block.title_bottom(Line::from(Span::styled(fitted, style)).right_aligned());
                (block, None)
            }
        }
    }
}

const REWIND_BADGE: &str = " [z 回退]";
const FORK_BADGE: &str = "[F 分叉]";
pub(crate) const COPY_BADGE: &str = "[复制]";
type BadgeRect = Option<(usize, usize)>;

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
            .fg(theme::active().on_accent)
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
                .fg(theme::active().warning)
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

fn display_width(text: &str) -> usize {
    text.chars().map(char_width).sum()
}

/// Assistant header with a right-aligned clickable `[复制]` action, turn end
/// time/duration, and optional `[F 分叉]` badge. `[复制]` always sits to the
/// left of the timestamp; extras degrade (drop duration, then fork badge,
/// then timestamp) instead of overflowing narrow terminals. Returns the line,
/// the copy badge `(start_column, width)`, and the fork badge.
pub(crate) fn assistant_header_line(
    selection_marker: &str,
    role: &str,
    color: Color,
    width: usize,
    meta: Option<&TurnEndMeta>,
    show_fork: bool,
) -> (Line<'static>, BadgeRect, BadgeRect) {
    let label = format!(" {role} ");
    let base_width = display_width(selection_marker) + display_width(&label);
    let available_right = width.saturating_sub(base_width + 1);
    let meta_full = meta.map(TurnEndMeta::full_text);
    let meta_short = meta.map(|meta| meta.end_time.clone());
    let copy_width = display_width(COPY_BADGE);
    let copy_block = 1 + copy_width;
    let fork_width = display_width(FORK_BADGE);
    let fork_block = 1 + fork_width;
    let meta_block = |width: usize| 1 + width;
    let fits = |total: usize| total > 0 && total <= available_right;
    let mut chosen_copy = false;
    let mut chosen_meta: Option<String> = None;
    let mut chosen_fork = false;

    if fits(copy_block) {
        chosen_copy = true;
        let budget = available_right - copy_block;
        let fits_extra = |total: usize| total <= budget;
        if show_fork {
            if let Some(full) = meta_full.as_ref()
                && fits_extra(meta_block(display_width(full)) + fork_block)
            {
                chosen_meta = Some(full.clone());
                chosen_fork = true;
            } else if let Some(short) = meta_short.as_ref()
                && fits_extra(meta_block(display_width(short)) + fork_block)
            {
                chosen_meta = Some(short.clone());
                chosen_fork = true;
            } else if let Some(short) = meta_short.as_ref()
                && fits_extra(meta_block(display_width(short)))
            {
                chosen_meta = Some(short.clone());
            } else if fits_extra(fork_block) {
                chosen_fork = true;
            }
        } else if let Some(full) = meta_full.as_ref()
            && fits_extra(meta_block(display_width(full)))
        {
            chosen_meta = Some(full.clone());
        } else if let Some(short) = meta_short.as_ref()
            && fits_extra(meta_block(display_width(short)))
        {
            chosen_meta = Some(short.clone());
        }
    } else if show_fork {
        // Extremely narrow: keep the previous metadata/fork degradation when
        // even the copy badge cannot fit.
        let combined = |width: usize| meta_block(width) + fork_block;
        if let Some(full) = meta_full.as_ref()
            && fits(combined(display_width(full)))
        {
            chosen_meta = Some(full.clone());
            chosen_fork = true;
        } else if let Some(short) = meta_short.as_ref()
            && fits(combined(display_width(short)))
        {
            chosen_meta = Some(short.clone());
            chosen_fork = true;
        } else if fits(fork_block) {
            chosen_fork = true;
        } else if let Some(short) = meta_short.as_ref()
            && fits(meta_block(display_width(short)))
        {
            chosen_meta = Some(short.clone());
        } else if let Some(full) = meta_full.as_ref()
            && fits(meta_block(display_width(full)))
        {
            chosen_meta = Some(full.clone());
        }
    } else if let Some(full) = meta_full.as_ref()
        && fits(meta_block(display_width(full)))
    {
        chosen_meta = Some(full.clone());
    } else if let Some(short) = meta_short.as_ref()
        && fits(meta_block(display_width(short)))
    {
        chosen_meta = Some(short.clone());
    }

    let copy_block_width = if chosen_copy { copy_block } else { 0 };
    let meta_width = chosen_meta
        .as_ref()
        .map(|meta| 1 + display_width(meta))
        .unwrap_or(0);
    let fork_block_width = if chosen_fork { fork_block } else { 0 };
    let right_width = copy_block_width + meta_width + fork_block_width;
    let rule = width.saturating_sub(base_width + right_width);

    let mut spans = Vec::with_capacity(8);
    spans.push(Span::styled(
        selection_marker.to_owned(),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    ));
    spans.push(Span::styled(
        label,
        Style::default()
            .bg(color)
            .fg(theme::active().on_accent)
            .add_modifier(Modifier::BOLD),
    ));
    if rule > 0 {
        spans.push(Span::styled(
            "─".repeat(rule),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ));
    }
    let mut cursor = base_width + rule;
    let mut copy_col = None;
    if chosen_copy {
        spans.push(Span::raw(" "));
        cursor += 1;
        copy_col = Some((cursor, copy_width));
        spans.push(Span::styled(
            COPY_BADGE.to_owned(),
            Style::default()
                .fg(theme::active().accent)
                .add_modifier(Modifier::BOLD),
        ));
        cursor += copy_width;
    }
    if let Some(meta) = chosen_meta {
        spans.push(Span::styled(
            format!(" {meta}"),
            Style::default().fg(theme::active().dim),
        ));
        cursor += meta_width;
    }
    let mut fork_col = None;
    if chosen_fork {
        spans.push(Span::raw(" "));
        cursor += 1;
        fork_col = Some((cursor, fork_width));
        spans.push(Span::styled(
            FORK_BADGE.to_owned(),
            Style::default()
                .fg(theme::active().accent)
                .add_modifier(Modifier::BOLD),
        ));
        cursor += fork_width;
    }
    debug_assert_eq!(cursor, width);
    (Line::from(spans), copy_col, fork_col)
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
    pub fork_button: Option<(Rect, usize)>,
    pub copy_buttons: Vec<(Rect, usize)>,
    pub file_links: Vec<(Rect, crate::file_links::FileLinkTarget)>,
    pub agent_id_button: Option<Rect>,
    pub status_click: Option<Rect>,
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

fn entry_role_color(kind: &str) -> Color {
    match kind {
        "user_message" => theme::active().accent,
        "assistant_message" => theme::active().success,
        "reasoning" => theme::active().warning,
        "tool_call" => theme::active().attention,
        "error" => theme::active().danger,
        "notification" => theme::active().heading,
        _ => theme::active().muted,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct EntryHeaderKey {
    entry_version: u64,
    width: usize,
    compact_key_event: bool,
    selected: bool,
    expanded: bool,
    can_rewind: bool,
    can_fork: bool,
    turn_meta_hash: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct EntryBodyKey {
    entry_version: u64,
    width: usize,
    compact_key_event: bool,
    expanded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CollapsedKey {
    start: usize,
    end: usize,
    summary_hash: u64,
    width: usize,
    selected: bool,
    expanded: bool,
}

#[derive(Debug, Clone)]
struct EntryRenderBlock {
    index: usize,
    is_tool: bool,
    header_key: EntryHeaderKey,
    body_key: EntryBodyKey,
    header: Vec<Line<'static>>,
    body: Vec<Line<'static>>,
    copy_badge: Option<(usize, usize)>,
    fork_badge: Option<(usize, usize)>,
}

impl EntryRenderBlock {
    fn line_count(&self) -> usize {
        self.header.len() + self.body.len() + 1
    }

    fn line(&self, offset: usize) -> Line<'static> {
        if offset < self.header.len() {
            self.header[offset].clone()
        } else if offset < self.header.len() + self.body.len() {
            self.body[offset - self.header.len()].clone()
        } else {
            Line::from("")
        }
    }

    fn meta(&self, offset: usize) -> Option<LineTarget> {
        (offset < self.header.len() + self.body.len()).then_some(LineTarget::Entry {
            index: self.index,
            is_tool: self.is_tool,
        })
    }
}

#[derive(Debug, Clone)]
struct CollapsedRenderBlock {
    key: CollapsedKey,
    lines: Vec<Line<'static>>,
}

#[derive(Debug, Clone)]
enum TimelineBlock {
    Entry(EntryRenderBlock),
    Collapsed(CollapsedRenderBlock),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum BlockIdentity {
    Entry(usize),
    Collapsed { start: usize, end: usize },
}

impl TimelineBlock {
    fn identity(&self) -> BlockIdentity {
        match self {
            Self::Entry(block) => BlockIdentity::Entry(block.index),
            Self::Collapsed(block) => BlockIdentity::Collapsed {
                start: block.key.start,
                end: block.key.end,
            },
        }
    }

    fn line_count(&self) -> usize {
        match self {
            Self::Entry(block) => block.line_count(),
            Self::Collapsed(block) => block.lines.len(),
        }
    }

    fn line(&self, offset: usize) -> Line<'static> {
        match self {
            Self::Entry(block) => block.line(offset),
            Self::Collapsed(block) => block
                .lines
                .get(offset)
                .cloned()
                .unwrap_or_else(|| Line::from("")),
        }
    }

    fn meta(&self, offset: usize) -> Option<LineTarget> {
        match self {
            Self::Entry(block) => block.meta(offset),
            Self::Collapsed(block) => (offset == 0).then_some(LineTarget::Collapsed {
                start: block.key.start,
                end: block.key.end,
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TimelineLayoutKey {
    entries_revision: u64,
    entries_len: usize,
    width: usize,
    mode: TimelineMode,
    running: bool,
    expanded: std::collections::HashSet<String>,
    selected_entry: Option<usize>,
    selected_collapsed: Option<usize>,
    can_rewind: bool,
    can_fork: bool,
    auto_expand_reasoning: bool,
    tool_call_detail_level: crate::settings::ToolCallDetailLevel,
}

/// Per-entry/row render cache for one timeline view. Unchanged entry blocks
/// are reused across selection, scroll, hover and streaming frames; only the
/// header or body of entries whose inputs changed is rebuilt. Line content is
/// immutable and cloned only for the visible viewport.
#[derive(Debug, Clone)]
pub struct TimelineLinesCache {
    pub generation: u64,
    pub markdown_cache: MarkdownCache,
    layout: TimelineLayoutKey,
    turn_meta_revision: u64,
    turn_meta_running: bool,
    turn_metas: Vec<Option<TurnEndMeta>>,
    blocks: Vec<TimelineBlock>,
    /// Prefix line offsets: `offsets[i]` is the first line of block `i`,
    /// with `offsets[blocks.len()]` equal to the total line count.
    offsets: Vec<usize>,
}

impl TimelineLinesCache {
    fn finish_offsets(&mut self) {
        self.offsets.clear();
        self.offsets.reserve(self.blocks.len() + 1);
        let mut total = 0usize;
        self.offsets.push(0);
        for block in &self.blocks {
            total += block.line_count();
            self.offsets.push(total);
        }
    }

    fn total_lines(&self) -> usize {
        self.offsets.last().copied().unwrap_or(0)
    }

    fn block_index_for_line(&self, line: usize) -> Option<usize> {
        if self.blocks.is_empty() || line >= self.total_lines() {
            return None;
        }
        let next = self.offsets.partition_point(|&offset| offset <= line);
        next.checked_sub(1)
            .filter(|&index| index < self.blocks.len())
    }

    fn visible_lines(
        &self,
        start: usize,
        end: usize,
    ) -> (Vec<Line<'static>>, Vec<Option<LineTarget>>) {
        let start = start.min(self.total_lines());
        let end = end.min(self.total_lines());
        let mut lines = Vec::with_capacity(end.saturating_sub(start));
        let mut metas = Vec::with_capacity(end.saturating_sub(start));
        let Some(mut block_index) = self.block_index_for_line(start) else {
            return (lines, metas);
        };
        let mut line = start;
        while line < end && block_index < self.blocks.len() {
            let block = &self.blocks[block_index];
            let block_start = self.offsets[block_index];
            let block_end = self.offsets[block_index + 1];
            let take_end = end.min(block_end);
            for absolute in line..take_end {
                let offset = absolute - block_start;
                lines.push(block.line(offset));
                metas.push(block.meta(offset));
            }
            line = take_end;
            block_index += 1;
        }
        (lines, metas)
    }

    fn find_anchor_line(&self, anchor: usize) -> Option<usize> {
        for (index, block) in self.blocks.iter().enumerate() {
            match block {
                TimelineBlock::Entry(entry) if entry.index == anchor => {
                    return Some(self.offsets[index]);
                }
                TimelineBlock::Collapsed(collapsed)
                    if collapsed.key.start <= anchor && anchor < collapsed.key.end =>
                {
                    return Some(self.offsets[index]);
                }
                _ => {}
            }
        }
        None
    }

    fn first_line_for_entry(&self, entry_index: usize) -> Option<usize> {
        for (index, block) in self.blocks.iter().enumerate() {
            if let TimelineBlock::Entry(entry) = block
                && entry.index == entry_index
                && !entry.is_tool
            {
                return Some(self.offsets[index]);
            }
        }
        None
    }

    fn fork_badge_for(&self, entry_index: usize) -> Option<(usize, (usize, usize))> {
        for (index, block) in self.blocks.iter().enumerate() {
            if let TimelineBlock::Entry(entry) = block
                && entry.index == entry_index
                && let Some(badge) = entry.fork_badge
            {
                return Some((self.offsets[index], badge));
            }
        }
        None
    }

    fn visible_copy_badges(&self, start: usize, end: usize) -> Vec<(usize, usize, (usize, usize))> {
        let mut out = Vec::new();
        for (block_index, block) in self.blocks.iter().enumerate() {
            if let TimelineBlock::Entry(entry) = block
                && let Some(badge) = entry.copy_badge
            {
                let line = self.offsets[block_index];
                if line >= start && line < end {
                    out.push((line, entry.index, badge));
                }
            }
        }
        out
    }

    fn first_target_from(&self, scroll: usize) -> Option<LineTarget> {
        let total = self.total_lines();
        if scroll >= total {
            return None;
        }
        let mut block_index = self.block_index_for_line(scroll)?;
        let mut line = scroll;
        while block_index < self.blocks.len() {
            let block = &self.blocks[block_index];
            let block_start = self.offsets[block_index];
            let start_offset = line.saturating_sub(block_start);
            for offset in start_offset..block.line_count() {
                if let Some(target) = block.meta(offset) {
                    return Some(target);
                }
            }
            block_index += 1;
            line = self.offsets[block_index];
        }
        None
    }
}

fn hash_opt_turn_meta(meta: Option<&TurnEndMeta>) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    meta.map(|meta| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        meta.hash(&mut hasher);
        hasher.finish()
    })
}

fn hash_summary(summary: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    summary.hash(&mut hasher);
    hasher.finish()
}

#[allow(clippy::too_many_arguments)]
fn render_entry_header(
    entry: &TimelineEntry,
    selected: bool,
    expanded: bool,
    width: usize,
    compact_key_event: bool,
    can_rewind: bool,
    can_fork: bool,
    turn_meta: Option<&TurnEndMeta>,
) -> (Vec<Line<'static>>, BadgeRect, BadgeRect) {
    let mut header = Vec::new();
    let selection_marker = if selected { "▌" } else { " " };
    let kind = item_type(&entry.item);
    let role = item_role_label(&entry.item);
    let role_color = entry_role_color(kind);
    if kind == "error" && item_quota_failure_id(&entry.item).is_some() {
        let hint = if expanded {
            "收起"
        } else {
            "查看原始错误"
        };
        let header_text = format!(
            "{selection_marker}[{role}] {}  <Enter {hint}>",
            crate::state::QUOTA_PAUSED_LABEL
        );
        let wrapped = wrap_limited(&header_text, width.max(1), 2);
        for (line_index, text) in wrapped.into_iter().enumerate() {
            let prefix = if line_index == 0 { "" } else { " " };
            header.push(Line::from(Span::styled(
                format!("{prefix}{text}"),
                Style::default()
                    .fg(role_color)
                    .add_modifier(if line_index == 0 {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            )));
        }
        return (header, None, None);
    }
    if compact_key_event {
        let text = item_text(&entry.item);
        let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let body = truncate_chars(&compact, 240);
        let header_text = if body.is_empty() {
            format!("{selection_marker}[{role}]")
        } else {
            format!("{selection_marker}[{role}] {body}")
        };
        header.push(Line::from(Span::styled(
            fit_text(&header_text, width.max(1)),
            Style::default().fg(role_color).add_modifier(Modifier::BOLD),
        )));
        return (header, None, None);
    }
    match kind {
        "user_message" | "assistant_message" => {
            if kind == "assistant_message" {
                let show_fork = selected && can_fork && entry.message_id().is_some();
                let (line, copy_cols, fork_cols) = assistant_header_line(
                    selection_marker,
                    role,
                    role_color,
                    width,
                    turn_meta,
                    show_fork,
                );
                header.push(line);
                (header, copy_cols, fork_cols)
            } else {
                let show_rewind = selected && can_rewind && entry.message_id().is_some();
                let badge = show_rewind.then_some(REWIND_BADGE);
                header.push(role_header_line_with_badge(
                    selection_marker,
                    role,
                    role_color,
                    width,
                    badge,
                ));
                (header, None, None)
            }
        }
        "tool_call" => {
            let marker = if expanded { "▾" } else { "▸" };
            let summary = tool_summary(&entry.item);
            let header_text = format!(
                "{marker} [Tool] {summary} <Enter {}>",
                if expanded { "折叠" } else { "展开" }
            );
            let wrapped = wrap_limited(&header_text, width, 6);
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
                header.push(Line::from(Span::styled(format!("{prefix}{text}"), style)));
            }
            (header, None, None)
        }
        "reasoning" => {
            let text = item_text(&entry.item);
            let marker = if expanded { "▾" } else { "▸" };
            let header_text = if expanded {
                format!("{marker} [{role}] <Enter 折叠>")
            } else {
                let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
                let summary = truncate_chars(&compact, 220);
                format!("{marker} [{role}] {summary} <Enter 展开>")
            };
            let wrapped = wrap_limited(&header_text, width, 8);
            for (line_index, text) in wrapped.into_iter().enumerate() {
                let prefix = if line_index == 0 {
                    selection_marker
                } else {
                    " "
                };
                header.push(Line::from(Span::styled(
                    format!("{prefix}{text}"),
                    Style::default()
                        .fg(role_color)
                        .add_modifier(Modifier::ITALIC),
                )));
            }
            (header, None, None)
        }
        _ => {
            header.push(Line::from(Span::styled(
                format!("{selection_marker}[{role}]"),
                Style::default().fg(role_color).add_modifier(Modifier::BOLD),
            )));
            (header, None, None)
        }
    }
}

fn render_entry_body(
    entry: &TimelineEntry,
    expanded: bool,
    width: usize,
    compact_key_event: bool,
    markdown_cache: &mut MarkdownCache,
) -> Vec<Line<'static>> {
    let mut body = Vec::new();
    let kind = item_type(&entry.item);
    let quota_notice = kind == "error" && item_quota_failure_id(&entry.item).is_some();
    if compact_key_event && !quota_notice {
        return body;
    }
    let role_color = entry_role_color(kind);
    match kind {
        "error" if quota_notice => {
            if expanded {
                let text = item_text(&entry.item);
                let wrapped = wrap_limited(&text, width.saturating_sub(2).max(1), 300);
                for line in wrapped {
                    body.push(Line::from(Span::styled(
                        format!("  {line}"),
                        Style::default().fg(role_color),
                    )));
                }
            }
        }
        "user_message" | "assistant_message" => {
            let text = item_text(&entry.item);
            if !text.trim().is_empty() {
                let bar = if kind == "user_message" { "┃" } else { "│" };
                let bar_style = Style::default().fg(role_color).add_modifier(Modifier::BOLD);
                render_with_prefix(
                    &mut body,
                    markdown_cache,
                    &text,
                    width,
                    &format!("{bar} "),
                    bar_style,
                );
            }
        }
        "tool_call" => {
            if expanded {
                let details = tool_detail_lines(&entry.item);
                let mut emitted = 0usize;
                for detail in details {
                    if emitted >= 80 {
                        body.push(Line::from(Span::styled(
                            "     … (truncated)",
                            Style::default().fg(theme::active().dim),
                        )));
                        break;
                    }
                    let wrapped = wrap_limited(&detail, width.saturating_sub(6).max(1), 40);
                    for text in wrapped {
                        body.push(Line::from(Span::styled(
                            format!("     {text}"),
                            Style::default().fg(theme::active().muted),
                        )));
                        emitted += 1;
                    }
                }
            }
        }
        "reasoning" => {
            if expanded {
                let text = item_text(&entry.item);
                let body_width = width.saturating_sub(2).max(1);
                let mut emitted = 0usize;
                'lines: for source_line in text.split('\n') {
                    for chunk in wrap_text(source_line, body_width) {
                        if emitted >= 300 {
                            body.push(Line::from(Span::styled(
                                "  … (truncated)",
                                Style::default().fg(theme::active().dim),
                            )));
                            break 'lines;
                        }
                        body.push(Line::from(Span::styled(
                            format!("  {chunk}"),
                            Style::default()
                                .fg(theme::active().muted)
                                .add_modifier(Modifier::ITALIC),
                        )));
                        emitted += 1;
                    }
                }
            }
        }
        _ => {
            let text = item_text(&entry.item);
            if !text.trim().is_empty() {
                let wrapped = wrap_limited(&text, width.saturating_sub(2).max(1), 300);
                for line in wrapped {
                    body.push(Line::from(Span::styled(
                        format!("  {line}"),
                        Style::default().fg(theme::active().fg),
                    )));
                }
            }
        }
    }
    body
}

#[allow(clippy::too_many_arguments)]
fn build_entry_block(
    old: Option<EntryRenderBlock>,
    index: usize,
    entry: &TimelineEntry,
    entry_version: u64,
    selected: bool,
    expanded: bool,
    width: usize,
    compact_key_event: bool,
    can_rewind: bool,
    can_fork: bool,
    turn_meta: Option<&TurnEndMeta>,
    markdown_cache: &mut MarkdownCache,
) -> EntryRenderBlock {
    let header_key = EntryHeaderKey {
        entry_version,
        width,
        compact_key_event,
        selected,
        expanded,
        can_rewind,
        can_fork,
        turn_meta_hash: hash_opt_turn_meta(turn_meta),
    };
    let body_key = EntryBodyKey {
        entry_version,
        width,
        compact_key_event,
        expanded,
    };
    let is_tool = entry.item_type() == "tool_call";
    let (header, copy_badge, fork_badge, body) = match old {
        Some(old) => {
            let (header, copy_badge, fork_badge) = if old.header_key == header_key {
                (old.header, old.copy_badge, old.fork_badge)
            } else {
                render_entry_header(
                    entry,
                    selected,
                    expanded,
                    width,
                    compact_key_event,
                    can_rewind,
                    can_fork,
                    turn_meta,
                )
            };
            let body = if old.body_key == body_key {
                let has_markdown_body =
                    matches!(entry.item_type(), "user_message" | "assistant_message")
                        && entry
                            .item
                            .get("text")
                            .and_then(serde_json::Value::as_str)
                            .is_some_and(|text| !text.trim().is_empty());
                if has_markdown_body {
                    markdown_cache.record_reuse();
                }
                old.body
            } else {
                render_entry_body(entry, expanded, width, compact_key_event, markdown_cache)
            };
            (header, copy_badge, fork_badge, body)
        }
        None => {
            let (header, copy_badge, fork_badge) = render_entry_header(
                entry,
                selected,
                expanded,
                width,
                compact_key_event,
                can_rewind,
                can_fork,
                turn_meta,
            );
            let body = render_entry_body(entry, expanded, width, compact_key_event, markdown_cache);
            (header, copy_badge, fork_badge, body)
        }
    };
    EntryRenderBlock {
        index,
        is_tool,
        header_key,
        body_key,
        header,
        body,
        copy_badge,
        fork_badge,
    }
}

enum OldBlocks {
    Ordered(std::vec::IntoIter<TimelineBlock>),
    Map(HashMap<BlockIdentity, TimelineBlock>),
}

impl OldBlocks {
    fn take(&mut self, identity: BlockIdentity) -> Option<TimelineBlock> {
        match self {
            Self::Ordered(iter) => iter.next(),
            Self::Map(map) => map.remove(&identity),
        }
    }
}

fn same_block_layout(
    rows: &[Row],
    entries: &[TimelineEntry],
    expanded_state: &std::collections::HashSet<String>,
    old_blocks: &[TimelineBlock],
) -> bool {
    let mut index = 0usize;
    let mut matches = |identity: BlockIdentity, blocks: &[TimelineBlock]| -> bool {
        let Some(block) = blocks.get(index) else {
            return false;
        };
        index += 1;
        block.identity() == identity
    };
    for row in rows {
        match row {
            Row::Item(entry_index) => {
                if !matches(BlockIdentity::Entry(*entry_index), old_blocks) {
                    return false;
                }
            }
            Row::Collapsed { range, .. } => {
                if !matches(
                    BlockIdentity::Collapsed {
                        start: range.start,
                        end: range.end,
                    },
                    old_blocks,
                ) {
                    return false;
                }
                let key = collapsed_segment_key(entries, range.start);
                if expanded_state.contains(&key) {
                    for entry_index in range.clone() {
                        if !matches(BlockIdentity::Entry(entry_index), old_blocks) {
                            return false;
                        }
                    }
                }
            }
        }
    }
    index == old_blocks.len()
}

#[allow(clippy::too_many_arguments)]
fn sync_lines_cache(
    previous: Option<TimelineLinesCache>,
    rows: &[Row],
    entries: &[TimelineEntry],
    entries_revision: u64,
    timeline: Option<&Timeline>,
    mode: TimelineMode,
    width: usize,
    running: bool,
    expanded_state: &std::collections::HashSet<String>,
    selected_entry: Option<usize>,
    selected_collapsed: Option<usize>,
    can_rewind: bool,
    can_fork: bool,
    auto_expand_reasoning: bool,
    tool_call_detail_level: crate::settings::ToolCallDetailLevel,
) -> TimelineLinesCache {
    let layout = TimelineLayoutKey {
        entries_revision,
        entries_len: entries.len(),
        width,
        mode,
        running,
        expanded: expanded_state.clone(),
        selected_entry,
        selected_collapsed,
        can_rewind,
        can_fork,
        auto_expand_reasoning,
        tool_call_detail_level,
    };
    let (previous_generation, mut markdown_cache, old_blocks, old_turn_metas, old_turn_meta_valid) =
        match previous {
            Some(mut cache) => {
                let generation = cache.generation;
                let markdown_cache = std::mem::take(&mut cache.markdown_cache);
                let turn_meta_valid = cache.turn_meta_revision == entries_revision
                    && cache.turn_meta_running == running;
                (
                    generation,
                    markdown_cache,
                    cache.blocks,
                    cache.turn_metas,
                    turn_meta_valid,
                )
            }
            None => (0, MarkdownCache::default(), Vec::new(), Vec::new(), false),
        };
    let turn_metas = if old_turn_meta_valid {
        old_turn_metas
    } else {
        assistant_turn_end_meta(entries, running)
    };
    let old_layout_same = previous_generation != 0
        && !old_blocks.is_empty()
        && same_block_layout(rows, entries, expanded_state, &old_blocks);
    let mut old_source = if old_layout_same {
        OldBlocks::Ordered(old_blocks.into_iter())
    } else {
        let mut map = HashMap::with_capacity(old_blocks.len());
        for block in old_blocks {
            map.insert(block.identity(), block);
        }
        OldBlocks::Map(map)
    };
    let mut blocks = Vec::with_capacity(rows.len().max(1));
    let entry_version = |index: usize| -> u64 {
        timeline
            .map(|timeline| timeline.entry_version_at(index))
            .unwrap_or(0)
    };
    for row in rows {
        match row {
            Row::Item(index) => {
                let index = *index;
                let entry = &entries[index];
                let selected = selected_entry == Some(index) && selected_collapsed.is_none();
                let expanded = entry_is_expanded(
                    entry,
                    auto_expand_reasoning,
                    tool_call_detail_level,
                    expanded_state,
                );
                let compact = mode == TimelineMode::Conversation
                    && item_category(item_type(&entry.item)) == ItemCategory::KeyEvent;
                let old = match old_source.take(BlockIdentity::Entry(index)) {
                    Some(TimelineBlock::Entry(block)) => Some(block),
                    _ => None,
                };
                let block = build_entry_block(
                    old,
                    index,
                    entry,
                    entry_version(index),
                    selected,
                    expanded,
                    width,
                    compact,
                    can_rewind,
                    can_fork,
                    turn_metas.get(index).and_then(Option::as_ref),
                    &mut markdown_cache,
                );
                blocks.push(TimelineBlock::Entry(block));
            }
            Row::Collapsed { range, summary } => {
                let range = range.clone();
                let key = collapsed_segment_key(entries, range.start);
                let segment_expanded = expanded_state.contains(&key);
                let selected = if segment_expanded {
                    selected_collapsed == Some(range.start)
                } else {
                    selected_collapsed == Some(range.start)
                        || selected_entry.is_some_and(|index| range.contains(&index))
                };
                let collapsed_key = CollapsedKey {
                    start: range.start,
                    end: range.end,
                    summary_hash: hash_summary(summary),
                    width,
                    selected,
                    expanded: segment_expanded,
                };
                let old = match old_source.take(BlockIdentity::Collapsed {
                    start: range.start,
                    end: range.end,
                }) {
                    Some(TimelineBlock::Collapsed(block)) if block.key == collapsed_key => {
                        Some(block)
                    }
                    _ => None,
                };
                let block = match old {
                    Some(block) => block,
                    None => {
                        let marker = if selected { "▌" } else { " " };
                        let arrow = if segment_expanded { "▾" } else { "▸" };
                        let action = if segment_expanded { "收起" } else { "展开" };
                        let header = format!("{marker}{arrow} {summary}  <Enter {action}>");
                        let style =
                            Style::default()
                                .fg(theme::active().muted)
                                .add_modifier(if selected {
                                    Modifier::BOLD
                                } else {
                                    Modifier::empty()
                                });
                        let mut lines = vec![Line::from(Span::styled(
                            fit_text(&header, width.max(1)),
                            style,
                        ))];
                        if !segment_expanded {
                            lines.push(Line::from(""));
                        }
                        CollapsedRenderBlock {
                            key: collapsed_key,
                            lines,
                        }
                    }
                };
                blocks.push(TimelineBlock::Collapsed(block));
                if segment_expanded {
                    for index in range {
                        let entry = &entries[index];
                        let child_selected =
                            selected_entry == Some(index) && selected_collapsed.is_none();
                        let child_expanded = entry_is_expanded(
                            entry,
                            auto_expand_reasoning,
                            tool_call_detail_level,
                            expanded_state,
                        );
                        let old = match old_source.take(BlockIdentity::Entry(index)) {
                            Some(TimelineBlock::Entry(block)) => Some(block),
                            _ => None,
                        };
                        let block = build_entry_block(
                            old,
                            index,
                            entry,
                            entry_version(index),
                            child_selected,
                            child_expanded,
                            width,
                            false,
                            can_rewind,
                            can_fork,
                            turn_metas.get(index).and_then(Option::as_ref),
                            &mut markdown_cache,
                        );
                        blocks.push(TimelineBlock::Entry(block));
                    }
                }
            }
        }
    }
    let generation = previous_generation.wrapping_add(1).max(1);
    let mut cache = TimelineLinesCache {
        generation,
        markdown_cache,
        layout,
        turn_meta_revision: entries_revision,
        turn_meta_running: running,
        turn_metas,
        blocks,
        offsets: Vec::new(),
    };
    cache.finish_offsets();
    cache
}

/// Top-right agent id action label. Shows the full id when there is room for
/// the title, otherwise truncates the visible id while clicks still copy the
/// complete id from `ClickKind::AgentIdCopy`.
fn agent_id_action_label(agent_id: &str, available_width: usize) -> Option<String> {
    const MIN_TITLE_WIDTH: usize = 12;
    let full = format!(" [{agent_id}] ");
    if display_width(&full) <= available_width.saturating_sub(MIN_TITLE_WIDTH) {
        return Some(full);
    }
    let budget = available_width.checked_sub(MIN_TITLE_WIDTH + 4)?;
    if budget < 4 {
        return None;
    }
    let short = fit_text(agent_id, budget);
    Some(format!(" [{short}] "))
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
    pub status_click: Option<Rect>,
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
                .fg(theme::active().success)
                .add_modifier(Modifier::BOLD),
        ))
    } else if !initializing && let Some(prompt) = latest_prompt {
        Some((
            format!(" You: {prompt} "),
            Style::default()
                .fg(theme::active().accent)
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
    status_hovered: bool,
) -> ConversationFrameLayout {
    let title_style = crate::ui::focus::focus_title_style(focused);
    let available = area.width.saturating_sub(2) as usize;
    let mut block = Block::bordered()
        .border_type(crate::ui::focus::focus_border_type(focused))
        .border_style(crate::ui::focus::focus_border_style(focused));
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
                action_style.bg = Some(theme::active().hover_bg);
                action_style.fg = Some(theme::active().hover_fg);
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
    let (block, status_click) = with_bottom_titles(
        block,
        area,
        status_message,
        trailing_title,
        true,
        status_hovered,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    ConversationFrameLayout {
        inner,
        top_right_actions: action_rects,
        status_click,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_timeline(
    frame: &mut Frame,
    area: Rect,
    agent: Option<&AgentSnapshot>,
    timeline: Option<&Timeline>,
    mode: TimelineMode,
    appearance: &crate::settings::AppearanceSettings,
    view: &mut TimelineView,
    focused: bool,
    can_rewind: bool,
    can_fork: bool,
    animation_tick: u64,
    hover_target: Option<&ClickKind>,
    status_message: &str,
) -> TimelineRenderRows {
    let auto_expand_reasoning = appearance.auto_expand_reasoning;
    let tool_call_detail_level = appearance.tool_call_detail_level;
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
    let agent_id = agent
        .map(|agent| agent.id.trim())
        .filter(|agent_id| !agent_id.is_empty() && !is_pending_agent_tab_id(agent_id));
    let available = area.width.saturating_sub(2) as usize;
    let mut actions = Vec::new();
    if let Some(agent_id) = agent_id
        && let Some(label) = agent_id_action_label(agent_id, available)
    {
        actions.push(ConversationAction {
            label,
            color: theme::active().accent,
            hovered: matches!(
                hover_target,
                Some(ClickKind::AgentIdCopy(hovered_id)) if hovered_id == agent_id
            ),
        });
    }
    let frame_layout = render_conversation_frame(
        frame,
        area,
        &title,
        focused,
        running,
        initializing,
        latest_prompt,
        animation_tick,
        status_message,
        &actions,
        matches!(hover_target, Some(ClickKind::QueuedStatus)),
    );
    let mut rendered = TimelineRenderRows {
        agent_id_button: frame_layout.top_right_actions.first().copied().flatten(),
        status_click: frame_layout.status_click,
        ..Default::default()
    };
    let inner = frame_layout.inner;
    if inner.width == 0 || inner.height < 1 {
        view.height = 0;
        view.total_lines = 0;
        return rendered;
    }

    let width = inner.width as usize;
    let height = inner.height as usize;
    if entries.is_empty() {
        let pending_agent = agent.filter(|agent| is_pending_agent_tab_id(&agent.id));
        let lines = if let Some(pending_agent) = pending_agent {
            let mut lines = vec![Line::from(Span::styled(
                "  正在启动 Agent… 等待创建完成",
                Style::default()
                    .fg(theme::active().warning)
                    .add_modifier(Modifier::BOLD),
            ))];
            let provider = if pending_agent.provider.trim().is_empty() {
                "-"
            } else {
                pending_agent.provider.trim()
            };
            let mut info = format!("  Provider: {provider}");
            if let Some(model) = pending_agent
                .model
                .as_deref()
                .filter(|model| !model.trim().is_empty())
            {
                info.push_str(&format!(" · Model: {}", model.trim()));
            }
            lines.push(Line::from(Span::styled(
                info,
                Style::default().fg(theme::active().muted),
            )));
            if !pending_agent.cwd.trim().is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("  cwd: {}", pending_agent.cwd.trim()),
                    Style::default().fg(theme::active().muted),
                )));
            }
            lines.push(Line::from(Span::styled(
                "  可切换其他 Tab，创建完成后会自动绑定此 Tab。",
                Style::default().fg(theme::active().dim),
            )));
            lines
        } else {
            vec![Line::from(Span::styled(
                if agent.is_some() {
                    "  No timeline entries yet."
                } else {
                    "  Select an agent in the sidebar."
                },
                Style::default().fg(theme::active().dim),
            ))]
        };
        view.height = height;
        view.total_lines = lines.len();
        view.scroll = 0;
        view.top_entry = None;
        view.pending_scroll_entry = None;
        frame.render_widget(Paragraph::new(lines), inner);
        return rendered;
    }

    let pending_anchor = view.pending_scroll_entry.take();
    let entries_revision = timeline.map(|timeline| timeline.revision).unwrap_or(0);
    let cache_hit = view.lines_cache.as_ref().is_some_and(|cache| {
        let layout = &cache.layout;
        layout.entries_revision == entries_revision
            && layout.entries_len == entries.len()
            && layout.width == width
            && layout.mode == mode
            && layout.running == running
            && layout.expanded == view.expanded
            && layout.selected_entry == view.selected_entry
            && layout.selected_collapsed == view.selected_collapsed
            && layout.can_rewind == can_rewind
            && layout.can_fork == can_fork
            && layout.auto_expand_reasoning == auto_expand_reasoning
            && layout.tool_call_detail_level == tool_call_detail_level
    });
    if !cache_hit {
        let previous_cache = view.lines_cache.take();
        let new_cache = {
            let rows = view.projection.rows(entries, mode, running);
            sync_lines_cache(
                previous_cache,
                rows,
                entries,
                entries_revision,
                timeline,
                mode,
                width,
                running,
                &view.expanded,
                view.selected_entry,
                view.selected_collapsed,
                can_rewind,
                can_fork,
                auto_expand_reasoning,
                tool_call_detail_level,
            )
        };
        view.lines_cache = Some(new_cache);
    }

    let (total, scroll, top_entry) = {
        let cache = view.lines_cache.as_ref().expect("lines cache populated");
        let total = cache.total_lines();
        let scroll = if view.follow {
            total.saturating_sub(height)
        } else {
            let mut scroll = view.scroll;
            if let Some(anchor) = pending_anchor
                && let Some(line_index) = cache.find_anchor_line(anchor)
            {
                scroll = line_index;
            }
            scroll.min(total.saturating_sub(height))
        };
        let top_entry = cache.first_target_from(scroll).map(|target| match target {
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
    let (mut visible, meta_slice) = cache.visible_lines(start, end);

    // Locate the inline `[z 回退]` button on the currently selected rewindable
    // user message header row, if it is within the visible viewport.
    let mut rewind_button = None;
    if can_rewind
        && view.selected_collapsed.is_none()
        && let Some(selected_idx) = view.selected_entry
        && let Some(entry) = entries.get(selected_idx)
        && item_type(&entry.item) == "user_message"
        && entry.message_id().is_some()
        && let Some(first_line_idx) = cache.first_line_for_entry(selected_idx)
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
                    .bg(theme::active().hover_bg)
                    .fg(theme::active().hover_fg)
                    .add_modifier(Modifier::UNDERLINED);
            }
        }
    }

    let mut fork_button = None;
    if can_fork
        && view.selected_collapsed.is_none()
        && let Some(selected_idx) = view.selected_entry
        && let Some((first_line_idx, (col, badge_w))) = cache.fork_badge_for(selected_idx)
        && first_line_idx >= start
        && first_line_idx < end
        && col + badge_w <= width
    {
        let offset = first_line_idx - start;
        let btn_x = inner.x + col as u16;
        let btn_y = inner.y + offset as u16;
        fork_button = Some((Rect::new(btn_x, btn_y, badge_w as u16, 1), selected_idx));
        if hover_target == Some(&ClickKind::TimelineFork(selected_idx))
            && let Some(last_span) = visible[offset].spans.last_mut()
        {
            last_span.style = last_span
                .style
                .bg(theme::active().hover_bg)
                .fg(theme::active().hover_fg)
                .add_modifier(Modifier::UNDERLINED);
        }
    }

    let mut copy_buttons = Vec::new();
    for (line_index, entry_index, (col, badge_w)) in cache.visible_copy_badges(start, end) {
        if col + badge_w > width {
            continue;
        }
        let offset = line_index - start;
        if hover_target == Some(&ClickKind::TimelineCopyReply(entry_index))
            && let Some(line) = visible.get_mut(offset)
        {
            for span in &mut line.spans {
                if span.content == COPY_BADGE {
                    span.style = span
                        .style
                        .bg(theme::active().hover_bg)
                        .fg(theme::active().hover_fg)
                        .add_modifier(Modifier::UNDERLINED);
                }
            }
        }
        copy_buttons.push((
            Rect::new(
                inner.x + col as u16,
                inner.y + offset as u16,
                badge_w as u16,
                1,
            ),
            entry_index,
        ));
    }

    if let Some(hover_target) = hover_target {
        for (line, meta) in visible.iter_mut().zip(meta_slice.iter()) {
            if line_is_hovered(meta, hover_target) {
                apply_line_hover_bg(line, width, true);
            }
        }
    }

    let mut file_links: Vec<(Rect, crate::file_links::FileLinkTarget)> = Vec::new();
    for (offset, line) in visible.iter_mut().enumerate() {
        let links = crate::file_links::scan_file_links(&markdown::line_text(line));
        if links.is_empty() {
            continue;
        }
        let base = file_links.len();
        let hovered_local = match hover_target {
            Some(ClickKind::FileLink(index)) if *index >= base && *index < base + links.len() => {
                Some(*index - base)
            }
            _ => None,
        };
        markdown::style_file_links(line, &links, hovered_local);
        for link in links {
            let x = inner.x.saturating_add(link.start_col as u16);
            let y = inner.y.saturating_add(offset as u16);
            file_links.push((Rect::new(x, y, link.width as u16, 1), link.target));
        }
    }
    frame.render_widget(Paragraph::new(visible), inner);

    rendered.rewind_button = rewind_button;
    rendered.fork_button = fork_button;
    rendered.copy_buttons = copy_buttons;
    rendered.file_links = file_links;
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
    fn agent_id_action_label_shows_full_id_when_wide_and_truncates_narrow() {
        let id = "12345678-1234-1234-1234-123456789abc";
        assert_eq!(agent_id_action_label(id, 70), Some(format!(" [{id}] ")));
        let narrow = agent_id_action_label(id, 30).expect("narrow label");
        assert!(display_width(&narrow) <= 30 - 12, "{narrow:?}");
        assert!(narrow.starts_with(" ["));
        assert!(narrow.contains('…'));
        assert!(!narrow.contains(id));
        assert!(agent_id_action_label(id, 10).is_none());
    }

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
    #[test]
    fn assistant_header_degrades_end_time_and_fork_badge_on_narrow_widths() {
        let meta = TurnEndMeta {
            end_time: "10:05".to_owned(),
            duration: Some("7s".to_owned()),
        };
        let render = |width: usize, meta: Option<&TurnEndMeta>, fork: bool| {
            let (line, copy_badge, badge) =
                assistant_header_line(" ", "Assistant", Color::Green, width, meta, fork);
            let text: String = line
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect();
            let mut used = 0usize;
            for span in &line.spans {
                used += display_width(&span.content);
            }
            (text, copy_badge, badge, used)
        };

        // Wide: full duration + end time + fork badge.
        let (text, copy_badge, badge, used) = render(60, Some(&meta), true);
        assert!(text.contains("7s · 10:05"), "{text}");
        assert!(text.contains(FORK_BADGE), "{text}");
        assert!(text.contains(COPY_BADGE), "{text}");
        assert!(copy_badge.is_some());
        assert!(badge.is_some());
        assert_eq!(used, 60, "{text}");
        let _ = copy_badge.expect("copy badge");
        assert!(text.find(COPY_BADGE).unwrap() < text.find("10:05").unwrap());

        // Medium: drops duration first, keeps copy + time, hides fork.
        let (text, copy_badge, badge, used) = render(32, Some(&meta), true);
        assert!(!text.contains("7s"), "{text}");
        assert!(text.contains("10:05"), "{text}");
        assert!(!text.contains(FORK_BADGE), "{text}");
        assert!(copy_badge.is_some());
        assert!(badge.is_none());
        assert_eq!(used, 32, "{text}");

        // Narrower: copy remains, timestamp/fork hidden.
        let (text, copy_badge, badge, used) = render(22, Some(&meta), true);
        assert!(!text.contains("10:05"), "{text}");
        assert!(text.contains(COPY_BADGE), "{text}");
        assert!(copy_badge.is_some());
        assert!(badge.is_none());
        assert_eq!(used, 22, "{text}");

        // Width 20 exactly fits marker+label+rule+copy.
        let (text, copy_badge, badge, used) = render(20, Some(&meta), true);
        assert!(text.contains(COPY_BADGE), "{text}");
        assert!(!text.contains("10:05"), "{text}");
        assert!(!text.contains("[F"), "{text}");
        assert!(copy_badge.is_some());
        assert!(badge.is_none());
        assert_eq!(used, 20, "{text}");

        // Width 19 cannot fit copy; falls back to the shortened time.
        let (text, copy_badge, badge, used) = render(19, Some(&meta), true);
        assert!(copy_badge.is_none());
        assert!(text.contains("10:05"), "{text}");
        assert!(badge.is_none());
        assert_eq!(used, 19, "{text}");

        // Tiny: nothing extra fits; header never overflows.
        let (text, copy_badge, badge, used) = render(15, Some(&meta), true);
        assert!(!text.contains("10:05"), "{text}");
        assert!(!text.contains("[F"), "{text}");
        assert!(!text.contains(COPY_BADGE), "{text}");
        assert!(copy_badge.is_none());
        assert!(badge.is_none());
        assert_eq!(used, 15, "{text}");

        // Missing timestamp hides time cleanly; copy and fork still fit.
        let (text, copy_badge, badge, used) = render(40, None, true);
        assert!(!text.contains("10:05"), "{text}");
        assert!(text.contains(COPY_BADGE), "{text}");
        assert!(text.contains(FORK_BADGE), "{text}");
        assert!(copy_badge.is_some());
        assert!(badge.is_some());
        assert_eq!(used, 40, "{text}");
    }

    #[test]
    fn copy_badge_renders_in_every_theme_and_no_color() {
        use crate::ui::theme::{Theme, ThemeId, with_active_theme};
        let meta = TurnEndMeta {
            end_time: "10:05".to_owned(),
            duration: Some("7s".to_owned()),
        };
        for id in ThemeId::ALL {
            let theme = Theme::resolve(id, false);
            with_active_theme(theme, || {
                let (line, copy, _) =
                    assistant_header_line(" ", "Assistant", Color::Green, 60, Some(&meta), false);
                let span = line
                    .spans
                    .iter()
                    .find(|span| span.content == COPY_BADGE)
                    .expect("copy badge");
                assert_eq!(span.style.fg, Some(theme.accent));
                assert!(span.style.add_modifier.contains(Modifier::BOLD));
                assert!(copy.is_some());
            });
        }
        let no_color = Theme::resolve(ThemeId::Default, true);
        with_active_theme(no_color, || {
            let (line, copy, _) =
                assistant_header_line(" ", "Assistant", Color::Green, 60, Some(&meta), false);
            let span = line
                .spans
                .iter()
                .find(|span| span.content == COPY_BADGE)
                .expect("copy badge");
            assert_eq!(span.style.fg, Some(Color::Reset));
            assert!(span.style.add_modifier.contains(Modifier::BOLD));
            assert!(copy.is_some());
        });
    }
}
