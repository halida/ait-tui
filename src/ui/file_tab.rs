//! Read-only File Preview Tab renderer.
//!
//! Uses third-party crates for heavy lifting:
//! - `two-face` (`syntect-fancy`, pure Rust) + `syntect-tui` for syntax highlighting
//! - `tui-markdown` (via `crate::ui::markdown`) for Markdown rendering
//! - `tui-scrollview` for 2D scrollable viewport (horizontal scrolling + scrollbar)
//! - `ratatui::widgets::Scrollbar` for accurate full-document vertical scrollbar
//!
//! Performance design:
//! - Base highlighted / Markdown lines are cached behind `Arc` keyed by
//!   `(tab_id, cache_epoch, content_version, view_mode, wrap, width_key)` — O(1) lookup with
//!   zero per-frame content cloning or hashing.
//! - Search match line indices are cached separately behind `Arc`.
//! - Only the visible viewport slice (`scroll_y..scroll_y + viewport_h`) is
//!   materialized, search/jump highlighted, and rendered into a viewport-sized
//!   `ScrollView`, keeping scroll latency O(viewport_height) regardless of file size.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use ratatui::Frame;
use ratatui::layout::{Position, Rect, Size};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState};
use tui_scrollview::{ScrollView, ScrollViewState, ScrollbarVisibility};
use two_face::re_exports::syntect::easy::HighlightLines;
use two_face::re_exports::syntect::highlighting::Theme;
use two_face::re_exports::syntect::parsing::{SyntaxReference, SyntaxSet};
use two_face::re_exports::syntect::util::LinesWithEndings;
use two_face::theme::EmbeddedLazyThemeSet;
use unicode_width::UnicodeWidthChar;

use crate::client::LOCAL_HOST_ID;
use crate::file_tab::{FileEncoding, FileExplorerFile, FileKind, format_file_size};
use crate::state::{
    AppState, ClickKind, FileLoadState, FileViewMode, Focus, HitLayer, effective_host_id,
};
use crate::ui::composer::{cursor_line_spans, display_width};
use crate::ui::markdown::render_markdown_with_limits;
use crate::ui::sidebar::fit_text;
use crate::ui::theme;
use crate::ui::timeline::with_bottom_titles;

const FILE_MARKDOWN_MAX_LINES: usize = 20_000;
const FILE_MARKDOWN_MAX_CODE_LINES: usize = 20_000;
const MAX_SCROLLVIEW_WIDTH: usize = 1_024;
const MAX_RENDER_CACHE_ENTRIES: usize = 16;

static SYNTAX_SET: OnceLock<SyntaxSet> = OnceLock::new();
static THEME_SET: OnceLock<EmbeddedLazyThemeSet> = OnceLock::new();

fn syntax_set() -> &'static SyntaxSet {
    SYNTAX_SET.get_or_init(two_face::syntax::extra_newlines)
}

fn highlight_theme(syntax_theme: &str) -> &'static Theme {
    let themes = THEME_SET.get_or_init(two_face::theme::extra);
    &themes[theme::embedded_syntax_theme(syntax_theme)]
}

fn find_syntax<'a>(ps: &'a SyntaxSet, path: &str) -> &'a SyntaxReference {
    let p = Path::new(path);
    if let Some(ext) = p.extension().and_then(|e| e.to_str())
        && let Some(syntax) = ps.find_syntax_by_extension(ext)
    {
        return syntax;
    }
    if let Some(name) = p.file_name().and_then(|n| n.to_str())
        && let Some(syntax) = ps.find_syntax_by_token(name)
    {
        return syntax;
    }
    ps.find_syntax_plain_text()
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct BaseCacheKey {
    tab_id: String,
    cache_epoch: u64,
    content_version: u64,
    view_mode: u8,
    wrap: bool,
    width_key: usize,
    syntax_theme: String,
    theme_id: String,
    no_color: bool,
}

#[derive(Debug)]
struct CachedBaseLines {
    lines: Vec<Line<'static>>,
    max_width: usize,
    source_line_count: usize,
    source_line_to_visual: Vec<usize>,
}

#[derive(Default)]
struct BaseRenderCache {
    entries: HashMap<BaseCacheKey, Arc<CachedBaseLines>>,
    order: VecDeque<BaseCacheKey>,
}

impl BaseRenderCache {
    fn get(&self, key: &BaseCacheKey) -> Option<Arc<CachedBaseLines>> {
        self.entries.get(key).map(Arc::clone)
    }

    fn insert(&mut self, key: BaseCacheKey, value: Arc<CachedBaseLines>) {
        if self.entries.len() >= MAX_RENDER_CACHE_ENTRIES
            && let Some(oldest) = self.order.pop_front()
        {
            self.entries.remove(&oldest);
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, value);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SearchCacheKey {
    base: BaseCacheKey,
    query_lower: String,
}

#[derive(Default)]
struct SearchMatchCache {
    entries: HashMap<SearchCacheKey, Arc<Vec<usize>>>,
    order: VecDeque<SearchCacheKey>,
}

impl SearchMatchCache {
    fn get(&self, key: &SearchCacheKey) -> Option<Arc<Vec<usize>>> {
        self.entries.get(key).map(Arc::clone)
    }

    fn insert(&mut self, key: SearchCacheKey, value: Arc<Vec<usize>>) {
        if self.entries.len() >= MAX_RENDER_CACHE_ENTRIES
            && let Some(oldest) = self.order.pop_front()
        {
            self.entries.remove(&oldest);
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, value);
    }
}

/// Per-`AppState` file-tab render caches. Each instance owns its base-line
/// highlight cache, search-match cache and build counters; nothing mutable is
/// shared between independent states/tests.
#[derive(Default)]
pub struct FileTabRenderCaches {
    base: Mutex<BaseRenderCache>,
    search: Mutex<SearchMatchCache>,
    source_highlight_builds: AtomicU64,
    markdown_render_builds: AtomicU64,
}

impl FileTabRenderCaches {
    /// Drop all cached rendered lines and search matches; used when the theme
    /// or syntax theme changes so the next frame re-renders with new styles.
    pub fn clear(&self) {
        if let Ok(mut guard) = self.base.lock() {
            guard.entries.clear();
            guard.order.clear();
        }
        if let Ok(mut guard) = self.search.lock() {
            guard.entries.clear();
            guard.order.clear();
        }
    }

    #[cfg(test)]
    pub fn render_build_counts(&self) -> (u64, u64) {
        (
            self.source_highlight_builds.load(Ordering::Relaxed),
            self.markdown_render_builds.load(Ordering::Relaxed),
        )
    }

    fn get_or_build_base_lines(
        &self,
        key: &BaseCacheKey,
        path: &str,
        text: &str,
        view_mode: FileViewMode,
        wrap: bool,
        viewport_width: usize,
    ) -> Arc<CachedBaseLines> {
        if let Ok(guard) = self.base.lock()
            && let Some(hit) = guard.get(key)
        {
            return hit;
        }

        let source_line_count = text.lines().count().max(1);
        let mut lines: Vec<Line<'static>> = Vec::new();
        let mut source_line_to_visual: Vec<usize> = Vec::new();

        match view_mode {
            FileViewMode::RenderedMarkdown => {
                self.markdown_render_builds.fetch_add(1, Ordering::Relaxed);
                lines = render_markdown_with_limits(
                    text,
                    viewport_width.max(1),
                    FILE_MARKDOWN_MAX_LINES,
                    FILE_MARKDOWN_MAX_CODE_LINES,
                );
            }
            FileViewMode::Source => {
                self.source_highlight_builds.fetch_add(1, Ordering::Relaxed);
                let highlighted = highlight_source_lines_with_theme(path, text, &key.syntax_theme);
                let digits = highlighted.len().max(1).to_string().len().max(3);
                let gutter_width = digits + 3; // "{num:>digits} │ "
                let content_width = viewport_width.saturating_sub(gutter_width).max(1);
                let gutter_style = Style::default().fg(theme::active().dim);
                let blank_gutter = format!("{} │ ", " ".repeat(digits));
                source_line_to_visual.reserve(highlighted.len());

                for (src_idx, raw_line) in highlighted.into_iter().enumerate() {
                    source_line_to_visual.push(lines.len());
                    let chunks = if wrap {
                        wrap_styled_line(raw_line, content_width)
                    } else {
                        vec![raw_line]
                    };
                    for (sub_idx, chunk) in chunks.into_iter().enumerate() {
                        let gutter = if sub_idx == 0 {
                            format!("{:>width$} │ ", src_idx + 1, width = digits)
                        } else {
                            blank_gutter.clone()
                        };
                        let mut spans = Vec::with_capacity(chunk.spans.len() + 1);
                        spans.push(Span::styled(gutter, gutter_style));
                        spans.extend(chunk.spans);
                        lines.push(Line::from(spans));
                    }
                }
            }
        }

        let max_width = lines
            .iter()
            .map(line_display_width)
            .max()
            .unwrap_or(1)
            .max(1);
        let built = Arc::new(CachedBaseLines {
            lines,
            max_width,
            source_line_count,
            source_line_to_visual,
        });
        if let Ok(mut guard) = self.base.lock() {
            guard.insert(key.clone(), Arc::clone(&built));
        }
        built
    }

    fn get_or_build_search_matches(
        &self,
        base_key: &BaseCacheKey,
        base: &CachedBaseLines,
        search_query: &str,
    ) -> Option<Arc<Vec<usize>>> {
        let query_lower = search_query.trim().to_lowercase();
        if query_lower.is_empty() {
            return None;
        }
        let key = SearchCacheKey {
            base: base_key.clone(),
            query_lower: query_lower.clone(),
        };
        if let Ok(guard) = self.search.lock()
            && let Some(hit) = guard.get(&key)
        {
            return Some(hit);
        }
        let mut matches = Vec::new();
        for (idx, line) in base.lines.iter().enumerate() {
            if line_plain_text(line).to_lowercase().contains(&query_lower) {
                matches.push(idx);
            }
        }
        let built = Arc::new(matches);
        if let Ok(mut guard) = self.search.lock() {
            guard.insert(key, Arc::clone(&built));
        }
        Some(built)
    }
}

/// Highlight source code into styled lines using `two-face` + `syntect-tui`
/// with the user-selected embedded syntax theme.
pub fn highlight_source_lines_with_theme(
    path: &str,
    text: &str,
    syntax_theme: &str,
) -> Vec<Line<'static>> {
    let ps = syntax_set();
    let syntax = find_syntax(ps, path);
    let theme = highlight_theme(syntax_theme);
    let mut highlighter = HighlightLines::new(syntax, theme);
    let mut out = Vec::new();
    for raw_line in LinesWithEndings::from(text) {
        let line_clean = raw_line.trim_end_matches(['\r', '\n']);
        let spans = match highlighter.highlight_line(raw_line, ps) {
            Ok(ranges) => ranges
                .into_iter()
                .filter_map(|(style, segment)| {
                    let trimmed = segment.trim_end_matches(['\r', '\n']);
                    if trimmed.is_empty() {
                        return None;
                    }
                    match syntect_tui::into_span((style, trimmed)) {
                        Ok(mut span) => {
                            // Keep terminal background transparent while preserving syntax fg/modifiers.
                            span.style.bg = None;
                            Some(Span::styled(span.content.into_owned(), span.style))
                        }
                        Err(_) => Some(Span::raw(trimmed.to_owned())),
                    }
                })
                .collect::<Vec<_>>(),
            Err(_) => vec![Span::raw(line_clean.to_owned())],
        };
        out.push(Line::from(spans));
    }
    if out.is_empty() {
        out.push(Line::from(""));
    }
    out
}

fn line_display_width(line: &Line<'_>) -> usize {
    line.spans
        .iter()
        .map(|span| display_width(&span.content))
        .sum()
}

fn line_plain_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

fn wrap_styled_line(line: Line<'static>, width: usize) -> Vec<Line<'static>> {
    let width = width.max(1);
    if line_display_width(&line) <= width {
        return vec![line];
    }
    let mut out = Vec::new();
    let mut current: Vec<Span<'static>> = Vec::new();
    let mut col = 0usize;
    for span in line.spans {
        let style = span.style;
        let mut buf = String::new();
        for ch in span.content.chars() {
            let w = UnicodeWidthChar::width(ch).unwrap_or(0);
            if col > 0 && col + w > width {
                if !buf.is_empty() {
                    current.push(Span::styled(std::mem::take(&mut buf), style));
                }
                out.push(Line::from(std::mem::take(&mut current)));
                col = 0;
            }
            buf.push(ch);
            col += w;
        }
        if !buf.is_empty() {
            current.push(Span::styled(buf, style));
        }
    }
    if !current.is_empty() || out.is_empty() {
        out.push(Line::from(current));
    }
    out
}

fn apply_search_highlight_to_line(
    line: Line<'static>,
    needle_lower: &str,
    is_active: bool,
) -> (Line<'static>, bool) {
    if needle_lower.is_empty() {
        return (line, false);
    }
    let plain = line_plain_text(&line);
    let plain_lower = plain.to_lowercase();
    if !plain_lower.contains(needle_lower) {
        return (line, false);
    }

    let mut match_char_ranges: Vec<(usize, usize)> = Vec::new();
    let needle_vec: Vec<char> = needle_lower.chars().collect();
    if needle_vec.is_empty() {
        return (line, false);
    }
    let lower_chars: Vec<char> = plain
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let mut i = 0usize;
    while i + needle_vec.len() <= lower_chars.len() {
        if lower_chars[i..i + needle_vec.len()] == needle_vec[..] {
            match_char_ranges.push((i, i + needle_vec.len()));
            i += needle_vec.len();
        } else {
            i += 1;
        }
    }
    if match_char_ranges.is_empty() {
        return (line, false);
    }

    let active_theme = theme::active();
    let hl_style = if is_active {
        Style::default()
            .fg(active_theme.search_active_fg)
            .bg(active_theme.search_active_bg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(active_theme.search_match_fg)
            .bg(active_theme.search_match_bg)
    };

    let mut new_spans: Vec<Span<'static>> = Vec::new();
    let mut char_pos = 0usize;
    let mut range_idx = 0usize;
    for span in line.spans {
        let base_style = span.style;
        let mut run = String::new();
        let mut run_highlighted = false;
        for ch in span.content.chars() {
            while range_idx < match_char_ranges.len() && char_pos >= match_char_ranges[range_idx].1
            {
                range_idx += 1;
            }
            let in_match = range_idx < match_char_ranges.len()
                && char_pos >= match_char_ranges[range_idx].0
                && char_pos < match_char_ranges[range_idx].1;
            if in_match != run_highlighted && !run.is_empty() {
                let style = if run_highlighted {
                    hl_style
                } else {
                    base_style
                };
                new_spans.push(Span::styled(std::mem::take(&mut run), style));
            }
            run_highlighted = in_match;
            run.push(ch);
            char_pos += 1;
        }
        if !run.is_empty() {
            let style = if run_highlighted {
                hl_style
            } else {
                base_style
            };
            new_spans.push(Span::styled(run, style));
        }
    }
    (
        Line {
            style: line.style,
            alignment: line.alignment,
            spans: new_spans,
        },
        true,
    )
}

fn apply_jump_line_highlight(mut line: Line<'static>, fill_width: usize) -> Line<'static> {
    let mut used = 0usize;
    for span in &mut line.spans {
        used += display_width(&span.content);
        if span.style.bg.is_none() {
            span.style.bg = Some(theme::active().jump_bg);
        }
    }
    if used < fill_width {
        line.spans.push(Span::styled(
            " ".repeat(fill_width - used),
            Style::default().bg(theme::active().jump_bg),
        ));
    }
    line
}

fn make_base_cache_key(
    tab_id: &str,
    cache_epoch: u64,
    content_version: u64,
    view_mode: FileViewMode,
    wrap: bool,
    viewport_width: usize,
    syntax_theme: &str,
) -> BaseCacheKey {
    // In Source mode without soft wrap, highlighted lines are independent of viewport width.
    let width_key = match view_mode {
        FileViewMode::RenderedMarkdown => viewport_width,
        FileViewMode::Source if wrap => viewport_width,
        FileViewMode::Source => 0,
    };
    let active_theme = theme::active();
    BaseCacheKey {
        tab_id: tab_id.to_owned(),
        cache_epoch,
        content_version,
        view_mode: match view_mode {
            FileViewMode::RenderedMarkdown => 0,
            FileViewMode::Source => 1,
        },
        wrap,
        width_key,
        syntax_theme: syntax_theme.to_owned(),
        theme_id: active_theme.id.as_str().to_owned(),
        no_color: active_theme.no_color,
    }
}

pub fn render_file_tab(frame: &mut Frame, area: Rect, state: &mut AppState) {
    let focused = state.focus == Focus::Timeline;
    let show_host = state.hosts.len() > 1;
    let status_message = state.status_message.clone();

    let inner_width = area.width.saturating_sub(2) as usize;
    let inner_height = area.height.saturating_sub(2) as usize;
    let preview_width = inner_width.saturating_sub(1).max(1); // Reserve 1 col for vertical scrollbar

    // Phase 1: borrow active file tab immutably (ZERO cloning of 512 KiB content).
    let syntax_theme = state.settings.appearance.syntax_theme.clone();
    let tab_snapshot = {
        let caches = &state.file_tab_caches;
        state.active_file_tab().map(|tab| {
            let base_key = make_base_cache_key(
                &tab.id,
                tab.cache_epoch,
                tab.content_version,
                tab.view_mode,
                tab.wrap,
                preview_width,
                &syntax_theme,
            );
            let (base_cached, search_matches_arc, loaded_empty_text) =
                if let Some(text) = tab.loaded_text() {
                    if text.is_empty() {
                        (None, None, true)
                    } else {
                        let base = caches.get_or_build_base_lines(
                            &base_key,
                            &tab.rel_path,
                            text,
                            tab.view_mode,
                            tab.wrap,
                            preview_width,
                        );
                        let matches =
                            caches.get_or_build_search_matches(&base_key, &base, &tab.search_query);
                        (Some(base), matches, false)
                    }
                } else {
                    (None, None, false)
                };
            (
                tab.id.clone(),
                tab.host_id.clone(),
                tab.rel_path.clone(),
                tab.view_mode,
                tab.wrap,
                tab.stale,
                tab.request_inflight,
                tab.subscribe_supported,
                tab.is_markdown(),
                tab.search_active,
                tab.goto_line_active,
                tab.search_query.clone(),
                tab.jump_highlight_line,
                base_cached,
                search_matches_arc,
                loaded_empty_text,
            )
        })
    };
    let Some((
        tab_id,
        host_id,
        rel_path,
        view_mode,
        wrap,
        stale,
        request_inflight,
        subscribe_supported,
        is_markdown,
        search_active,
        goto_line_active,
        search_query,
        jump_highlight_line,
        base_cached,
        search_matches_arc,
        loaded_empty_text,
    )) = tab_snapshot
    else {
        let block = Block::bordered().title(" 文件预览 ");
        frame.render_widget(Paragraph::new("未打开文件").block(block), area);
        return;
    };
    let _ = tab_id;

    let host_label = if show_host {
        Some(state.host_display_label(&host_id))
    } else {
        None
    };

    let show_input_bar = goto_line_active || search_active || !search_query.is_empty();
    let info_rows = usize::from(inner_height >= 2);
    let input_rows = usize::from(show_input_bar && inner_height >= info_rows + 2);
    let preview_height = inner_height.saturating_sub(info_rows + input_rows).max(1);

    let mut updated_total_lines = 0usize;
    let mut updated_source_lines = 0usize;
    let mut updated_max_scroll_y = 0u16;
    let mut updated_max_scroll_x = 0u16;
    let mut pos_hint: Option<(String, Style)> = None;

    if let Some(ref base) = base_cached {
        updated_total_lines = base.lines.len();
        updated_source_lines = base.source_line_count;
        updated_max_scroll_y = base
            .lines
            .len()
            .saturating_sub(preview_height)
            .min(u16::MAX as usize) as u16;
        updated_max_scroll_x = if wrap {
            0
        } else {
            let needs_vbar = base.lines.len() > preview_height && inner_width > 1;
            let content_viewport_width = if needs_vbar {
                preview_width
            } else {
                inner_width
            };
            let content_width = base
                .max_width
                .max(content_viewport_width)
                .min(MAX_SCROLLVIEW_WIDTH.max(content_viewport_width));
            content_width
                .saturating_sub(content_viewport_width)
                .min(u16::MAX as usize) as u16
        };
    }

    // Phase 2: sync viewport bounds and search matches back into state.
    if let Some(tab) = state.active_file_tab_mut() {
        tab.viewport_height = preview_height;
        tab.viewport_width = preview_width;
        tab.total_lines = updated_total_lines;
        tab.source_line_count = updated_source_lines;
        if let Some(ref base) = base_cached
            && tab.source_line_to_visual.len() != base.source_line_to_visual.len()
        {
            tab.source_line_to_visual = base.source_line_to_visual.clone();
        } else if base_cached.is_none() {
            tab.source_line_to_visual.clear();
        }
        tab.max_scroll_y = updated_max_scroll_y;
        tab.max_scroll_x = updated_max_scroll_x;
        tab.scroll_y = tab.scroll_y.min(updated_max_scroll_y);
        tab.scroll_x = tab.scroll_x.min(updated_max_scroll_x);
        if tab.loaded_text().is_some()
            && let Some(line) = tab.pending_jump_line.take()
        {
            tab.jump_to_line_number(line);
        }

        if let Some(ref matches_arc) = search_matches_arc {
            if tab.search_matches.as_slice() != matches_arc.as_slice() {
                let had_cur = tab.search_current.is_some();
                let prev_len = tab.search_matches.len();
                tab.update_search_matches(matches_arc.as_ref().clone());
                if !had_cur && !tab.search_matches.is_empty() && prev_len == 0 {
                    tab.jump_to_match(0);
                    tab.scroll_y = tab.scroll_y.min(updated_max_scroll_y);
                }
            }
        } else if !tab.search_matches.is_empty() {
            tab.search_matches.clear();
            tab.search_current = None;
        }
    }

    let (scroll_y, scroll_x, match_count, match_current, active_match_line) =
        state.active_file_tab().map_or((0, 0, 0, None, None), |t| {
            let active_line = t
                .search_current
                .and_then(|idx| t.search_matches.get(idx).copied());
            (
                t.scroll_y,
                t.scroll_x,
                t.search_matches.len(),
                t.search_current,
                active_line,
            )
        });

    if updated_total_lines > 0 {
        let cur_line = (usize::from(scroll_y) + 1).min(updated_total_lines);
        pos_hint = Some((
            format!(" {cur_line}/{updated_total_lines} 行 "),
            Style::default().fg(theme::active().dim),
        ));
    }

    let mode_tag = match view_mode {
        FileViewMode::RenderedMarkdown => "Markdown",
        FileViewMode::Source => "源码",
    };
    let wrap_tag = if wrap { " · 折行" } else { "" };
    let stale_tag = if stale { " · 已变更" } else { "" };
    let loading_tag = if request_inflight {
        " · 加载中…"
    } else {
        ""
    };
    let title = format!(" {rel_path} [{mode_tag}{wrap_tag}{stale_tag}{loading_tag}] ");

    let copyable = state
        .active_file_tab()
        .is_some_and(|tab| tab.can_copy_content());
    let copy_hovered = state.is_hovered(&ClickKind::FileCopyContent);
    let copy_label = " [复制] ";
    let copy_width = display_width(copy_label);
    let mut copy_rect = None;
    let mut block = Block::bordered()
        .border_type(crate::ui::focus::focus_border_type(focused))
        .border_style(crate::ui::focus::focus_border_style(focused));
    if inner_width >= copy_width {
        let title_budget = inner_width.saturating_sub(copy_width + 1);
        if title_budget > 0 {
            block = block.title(Span::styled(
                fit_text(&title, title_budget),
                crate::ui::focus::focus_title_style(focused),
            ));
        }
        let mut action_style = if copyable {
            Style::default()
                .fg(theme::active().accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme::active().dim)
        };
        if copy_hovered {
            action_style.bg = Some(theme::active().hover_bg);
            action_style.fg = Some(theme::active().hover_fg);
        }
        let cursor_x = area
            .x
            .saturating_add(area.width.saturating_sub(1))
            .saturating_sub(copy_width as u16);
        copy_rect = Some(Rect::new(cursor_x, area.y, copy_width as u16, 1));
        block = block.title_top(Line::from(Span::styled(copy_label, action_style)).right_aligned());
    } else {
        block = block.title(Span::styled(
            fit_text(&title, inner_width),
            crate::ui::focus::focus_title_style(focused),
        ));
    }
    state.layout.file_copy_button = copy_rect;
    if let Some(rect) = copy_rect {
        state
            .layout
            .hit_map
            .push(HitLayer::Overlay, rect, ClickKind::FileCopyContent);
    }
    let (block, _) = with_bottom_titles(block, area, &status_message, pos_hint, false, false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let mut cur_y = inner.y;
    let mut rem_h = inner.height;

    // 1. Info bar
    if info_rows > 0 && rem_h > 0 {
        let info_area = Rect::new(inner.x, cur_y, inner.width, 1);
        let file_meta = state
            .active_file_tab()
            .and_then(|t| t.loaded_file().map(|f| (f.size, f.mime_type.clone())));
        render_info_bar(
            frame,
            info_area,
            &host_id,
            host_label.as_deref(),
            file_meta.as_ref().map(|(s, _)| *s),
            file_meta.as_ref().and_then(|(_, m)| m.as_deref()),
            base_cached.as_ref().map(|b| b.source_line_count),
            subscribe_supported,
            is_markdown,
        );
        cur_y += 1;
        rem_h -= 1;
    }

    // 2. Optional goto-line bar or in-file search bar
    if input_rows > 0 && rem_h > 0 {
        let input_area = Rect::new(inner.x, cur_y, inner.width, 1);
        if let Some(tab) = state.active_file_tab() {
            if tab.goto_line_active {
                let max_target = if !tab.source_line_to_visual.is_empty() {
                    tab.source_line_to_visual.len()
                } else {
                    tab.total_lines.max(1)
                };
                render_goto_line_bar(frame, input_area, tab, max_target);
            } else {
                render_search_bar(frame, input_area, tab, match_current, match_count);
            }
        }
        cur_y += 1;
        rem_h -= 1;
    }

    if rem_h == 0 {
        return;
    }
    let preview_area = Rect::new(inner.x, cur_y, inner.width, rem_h);

    // 3. Body: virtualized viewport rendering via tui-scrollview + vertical Scrollbar.
    if let Some(base) = base_cached {
        render_virtualized_viewport(
            frame,
            preview_area,
            &base,
            wrap,
            scroll_x,
            scroll_y,
            &search_query,
            active_match_line,
            jump_highlight_line,
        );
        return;
    }
    if loaded_empty_text {
        let line = Line::from(Span::styled(
            "  (空文件 — 按 e 本地编辑，按 r 刷新)",
            Style::default().fg(theme::active().dim),
        ));
        frame.render_widget(Paragraph::new(line), preview_area);
        return;
    }

    let Some(tab) = state.active_file_tab() else {
        return;
    };
    match &tab.load_state {
        FileLoadState::Loading => {
            render_info_card(
                frame,
                preview_area,
                "正在读取文件…",
                theme::active().accent,
                &[
                    ("路径", rel_path),
                    (
                        "主机",
                        host_label.unwrap_or_else(|| "本机 (local)".to_owned()),
                    ),
                ],
                "请稍候，按 Ctrl+W 关闭 Tab",
            );
        }
        FileLoadState::Error(err) => {
            let hint = if effective_host_id(&host_id) == LOCAL_HOST_ID {
                "按 r 重试 · e 本地外部编辑器打开 · Ctrl+W 关闭"
            } else {
                "按 r 重试 · Ctrl+W 关闭（远端文件仅支持只读预览）"
            };
            render_info_card(
                frame,
                preview_area,
                "无法预览文件",
                theme::active().danger,
                &[
                    ("路径", rel_path),
                    (
                        "主机",
                        host_label.unwrap_or_else(|| "本机 (local)".to_owned()),
                    ),
                    ("原因", err.clone()),
                ],
                hint,
            );
        }
        FileLoadState::Loaded(file) => {
            render_non_text_card(frame, preview_area, &host_id, host_label.as_deref(), file);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_virtualized_viewport(
    frame: &mut Frame,
    area: Rect,
    base: &CachedBaseLines,
    wrap: bool,
    scroll_x: u16,
    scroll_y: u16,
    search_query: &str,
    active_match_line: Option<usize>,
    jump_highlight_line: Option<usize>,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let total_lines = base.lines.len();
    let needs_vbar = total_lines > area.height as usize && area.width > 1;
    let content_area = if needs_vbar {
        Rect::new(area.x, area.y, area.width - 1, area.height)
    } else {
        area
    };

    let needs_hbar =
        !wrap && base.max_width > content_area.width as usize && content_area.height > 1;
    let visible_rows = if needs_hbar {
        (content_area.height as usize).saturating_sub(1).max(1)
    } else {
        content_area.height as usize
    };

    let start = (scroll_y as usize).min(total_lines.saturating_sub(1));
    let end = (start + visible_rows).min(total_lines);
    let needle_lower = search_query.trim().to_lowercase();
    let content_w = if wrap {
        content_area.width.max(1)
    } else {
        base.max_width
            .max(content_area.width as usize)
            .min(MAX_SCROLLVIEW_WIDTH.max(content_area.width as usize)) as u16
    };

    // Materialize ONLY the visible lines (~20-60 lines), applying search & jump highlights on the fly.
    let mut visible_lines: Vec<Line<'static>> = Vec::with_capacity(end.saturating_sub(start));
    for (offset, src_line) in base.lines[start..end].iter().enumerate() {
        let visual_idx = start + offset;
        let mut line = src_line.clone();
        if !needle_lower.is_empty() {
            let is_active = active_match_line == Some(visual_idx);
            let (hl, _) = apply_search_highlight_to_line(line, &needle_lower, is_active);
            line = hl;
        }
        if jump_highlight_line == Some(visual_idx) {
            line = apply_jump_line_highlight(line, content_w as usize);
        }
        visible_lines.push(line);
    }

    // Use tui-scrollview sized strictly to the visible viewport height for O(viewport) rendering
    // while preserving horizontal scrolling + horizontal scrollbar.
    let slice_h = visible_rows.max(1).min(u16::MAX as usize) as u16;
    let mut scroll_view = ScrollView::new(Size::new(content_w, slice_h))
        .vertical_scrollbar_visibility(ScrollbarVisibility::Never)
        .horizontal_scrollbar_visibility(if wrap {
            ScrollbarVisibility::Never
        } else {
            ScrollbarVisibility::Automatic
        });
    scroll_view.render_widget(
        Paragraph::new(visible_lines),
        Rect::new(0, 0, content_w, slice_h),
    );
    let mut sv_state = ScrollViewState::default();
    sv_state.set_offset(Position::new(scroll_x, 0));
    frame.render_stateful_widget(scroll_view, content_area, &mut sv_state);

    if needs_vbar {
        let max_scroll = total_lines.saturating_sub(visible_rows);
        let mut v_state = ScrollbarState::new(max_scroll.saturating_add(1))
            .position((scroll_y as usize).min(max_scroll));
        let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight);
        frame.render_stateful_widget(scrollbar, area, &mut v_state);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_info_bar(
    frame: &mut Frame,
    area: Rect,
    host_id: &str,
    host_label: Option<&str>,
    file_size: Option<u64>,
    mime_type: Option<&str>,
    line_count: Option<usize>,
    subscribe_supported: bool,
    is_markdown: bool,
) {
    let width = area.width as usize;
    let mut parts: Vec<String> = Vec::new();
    if let Some(host) = host_label {
        parts.push(format!("主机:{host}"));
    }
    if let Some(size) = file_size {
        parts.push(format_file_size(size));
    }
    if let Some(lines) = line_count {
        parts.push(format!("{lines} 行"));
    }
    if let Some(mime) = mime_type {
        parts.push(mime.to_owned());
    }
    if !subscribe_supported {
        parts.push("手动刷新(r)".to_owned());
    }
    let meta = parts.join(" · ");
    let mut hints = Vec::new();
    if effective_host_id(host_id) == LOCAL_HOST_ID {
        hints.push("e编辑");
    }
    hints.push("/搜索");
    hints.push(":跳行");
    hints.push("w折行");
    if is_markdown {
        hints.push("v源码/渲染");
    }
    hints.push("r刷新");
    let hint_text = hints.join(" ");

    let line_text = if meta.is_empty() {
        format!(" {hint_text}")
    } else {
        format!(" {meta}  │  {hint_text}")
    };
    let line = Line::from(Span::styled(
        fit_text(&line_text, width),
        Style::default()
            .fg(theme::active().muted)
            .bg(theme::active().info_bar_bg),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

fn render_goto_line_bar(
    frame: &mut Frame,
    area: Rect,
    tab: &crate::state::FileTabState,
    max_line: usize,
) {
    let width = area.width as usize;
    let prefix = " 跳转到行: ";
    let status = format!("  [1-{max_line} · Enter 跳转 · Esc 取消]");
    let prefix_w = display_width(prefix);
    let status_w = display_width(&status);
    let budget = width.saturating_sub(prefix_w + status_w).max(1);

    let mut spans = vec![Span::styled(
        prefix,
        Style::default()
            .fg(theme::active().accent)
            .add_modifier(Modifier::BOLD),
    )];
    if tab.goto_line_input.is_empty() {
        spans.push(Span::styled(
            " ",
            Style::default()
                .fg(theme::active().input_cursor_fg)
                .bg(theme::active().input_cursor_bg),
        ));
        let rest = budget.saturating_sub(1);
        if rest > 0 {
            spans.push(Span::styled(
                fit_text("输入行号…", rest),
                Style::default().fg(theme::active().dim),
            ));
        }
    } else {
        spans.extend(cursor_line_spans(
            tab.goto_line_input.text(),
            tab.goto_line_input.cursor(),
            budget,
            Style::default().fg(theme::active().fg),
        ));
    }
    if width > prefix_w + 4 {
        spans.push(Span::styled(
            status,
            Style::default().fg(theme::active().dim),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_search_bar(
    frame: &mut Frame,
    area: Rect,
    tab: &crate::state::FileTabState,
    match_current: Option<usize>,
    match_count: usize,
) {
    let width = area.width as usize;
    let prefix = " / ";
    let status = if tab.search_query.is_empty() && !tab.search_active {
        String::new()
    } else if !tab.search_active {
        if match_count == 0 {
            "  [0 匹配 · Esc 清除]".to_owned()
        } else {
            let idx = match_current.map_or(1, |i| i + 1);
            format!("  [{idx}/{match_count} · n/N 跳转 · Esc 清除]")
        }
    } else {
        "  [Enter 应用 · Esc 取消]".to_owned()
    };
    let status_w = display_width(&status);
    let prefix_w = display_width(prefix);
    let budget = width.saturating_sub(prefix_w + status_w).max(1);

    let mut spans = vec![Span::styled(
        prefix,
        Style::default()
            .fg(theme::active().warning)
            .add_modifier(Modifier::BOLD),
    )];
    if tab.search_active {
        if tab.search_input.is_empty() {
            spans.push(Span::styled(
                " ",
                Style::default()
                    .fg(theme::active().input_cursor_fg)
                    .bg(theme::active().input_cursor_bg),
            ));
            let rest = budget.saturating_sub(1);
            if rest > 0 {
                spans.push(Span::styled(
                    fit_text("输入搜索词…", rest),
                    Style::default().fg(theme::active().dim),
                ));
            }
        } else {
            spans.extend(cursor_line_spans(
                tab.search_input.text(),
                tab.search_input.cursor(),
                budget,
                Style::default().fg(theme::active().fg),
            ));
        }
    } else {
        spans.push(Span::styled(
            fit_text(&tab.search_query, budget),
            Style::default().fg(theme::active().fg),
        ));
    }
    if !status.is_empty() && width > prefix_w + 4 {
        spans.push(Span::styled(
            status,
            Style::default().fg(theme::active().dim),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_non_text_card(
    frame: &mut Frame,
    area: Rect,
    host_id: &str,
    host_label: Option<&str>,
    file: &FileExplorerFile,
) {
    let title = match file.kind {
        FileKind::Image => "图片文件（暂不支持终端内嵌预览）",
        FileKind::Binary => "二进制文件（不支持文本预览）",
        FileKind::Text if file.encoding != FileEncoding::Utf8 => {
            "非 UTF-8 编码文件（无法文本预览）"
        }
        FileKind::Text => "文件信息",
    };
    let mime = file
        .mime_type
        .clone()
        .unwrap_or_else(|| "application/octet-stream".to_owned());
    let mut rows = vec![
        ("路径", file.path.clone()),
        ("类型", mime),
        ("大小", format_file_size(file.size)),
    ];
    if let Some(host) = host_label {
        rows.push(("主机", host.to_owned()));
    }
    if !file.modified_at.is_empty() {
        rows.push(("修改时间", file.modified_at.clone()));
    }
    let hint = if effective_host_id(host_id) == LOCAL_HOST_ID {
        "按 e 用本地外部编辑器打开 · r 刷新 · Ctrl+W 关闭"
    } else {
        "按 r 刷新 · Ctrl+W 关闭（远端文件仅支持只读预览）"
    };
    render_info_card(frame, area, title, theme::active().warning, &rows, hint);
}

fn render_info_card(
    frame: &mut Frame,
    area: Rect,
    heading: &str,
    accent: Color,
    rows: &[(&str, String)],
    footer: &str,
) {
    let width = area.width as usize;
    let mut lines = Vec::new();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        fit_text(&format!("  {heading}"), width),
        Style::default().fg(accent).add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(""));
    for (label, value) in rows {
        let label_text = format!("  {label}: ");
        let label_w = display_width(&label_text);
        let val_budget = width.saturating_sub(label_w).max(1);
        lines.push(Line::from(vec![
            Span::styled(label_text, Style::default().fg(theme::active().dim)),
            Span::styled(
                fit_text(value, val_budget),
                Style::default().fg(theme::active().fg),
            ),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        fit_text(&format!("  {footer}"), width),
        Style::default().fg(theme::active().dim),
    )));
    frame.render_widget(Paragraph::new(lines), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::protocol::{AgentSnapshot, Workspace};
    use crate::file_tab::{FS_EXPLORER_METHOD, FS_FILE_SUBSCRIBE_METHOD};
    use crate::state::ConnectionStatus;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use serde_json::json;

    fn render_to_string(state: &mut AppState, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::ui::draw(frame, state))
            .unwrap();
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..height {
            let mut x = 0u16;
            while x < width {
                let sym = buf[(x, y)].symbol();
                out.push_str(sym);
                let w = display_width(sym).max(1) as u16;
                x = x.saturating_add(w);
            }
            out.push('\n');
        }
        out
    }

    fn sample_file_state() -> AppState {
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.21".to_owned(),
        };
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                FS_EXPLORER_METHOD.to_owned(),
                FS_FILE_SUBSCRIBE_METHOD.to_owned(),
            ],
        );
        state.workspaces.push(Workspace {
            id: "ws_1".to_owned(),
            name: "demo".to_owned(),
            workspace_directory: "/repo".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "ag_1".to_owned(),
            workspace_id: Some("ws_1".to_owned()),
            cwd: "/repo".to_owned(),
            status: "idle".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("ws_1".to_owned());
        state.selected_agent = Some("ag_1".to_owned());
        state
    }

    #[test]
    fn renders_highlighted_code_hides_composer_and_supports_search() {
        let mut state = sample_file_state();
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "src/lib.rs".to_owned(),
        );
        state.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "/repo",
                "path": "src/lib.rs",
                "mode": "file",
                "file": {
                    "path": "src/lib.rs",
                    "kind": "text",
                    "encoding": "utf-8",
                    "content": "pub fn answer() -> usize {\n    42\n}\n",
                    "mimeType": "text/x-rust",
                    "size": 36,
                    "modifiedAt": "2026-12-21T00:00:00Z"
                },
                "error": null
            }),
        );

        let screen = render_to_string(&mut state, 100, 28);
        assert!(screen.contains("src/lib.rs"), "{screen}");
        assert!(screen.contains("pub fn answer()"), "{screen}");
        assert!(screen.contains("1 │"), "{screen}");
        assert!(!screen.contains("Composer ·"), "{screen}");
        assert!(state.layout.composer.is_none());

        state.open_file_tab_search();
        state
            .active_file_tab_mut()
            .unwrap()
            .search_input
            .insert_str("answer");
        state.apply_file_tab_search();
        let screen_search = render_to_string(&mut state, 100, 28);
        assert!(screen_search.contains("[1/1"), "{screen_search}");
        assert_eq!(state.active_file_tab().unwrap().search_matches, vec![0]);
    }

    #[test]
    fn renders_long_markdown_without_300_line_truncation_and_toggles_source() {
        let mut state = sample_file_state();
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "README.md".to_owned(),
        );
        let long_md = (1..=350)
            .map(|i| format!("- item {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        state.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "/repo",
                "path": "README.md",
                "mode": "file",
                "file": {
                    "path": "README.md",
                    "kind": "text",
                    "encoding": "utf-8",
                    "content": format!("# Heading\n\n{long_md}\n"),
                    "size": 4000,
                    "modifiedAt": "2026-12-21T00:00:00Z"
                },
                "error": null
            }),
        );

        let screen = render_to_string(&mut state, 100, 24);
        assert!(screen.contains("[Markdown]"), "{screen}");
        assert!(state.active_file_tab().unwrap().total_lines > 300);

        state.active_file_tab_mut().unwrap().toggle_view_mode();
        let src_screen = render_to_string(&mut state, 100, 24);
        assert!(src_screen.contains("[源码]"), "{src_screen}");
        assert!(src_screen.contains("# Heading"), "{src_screen}");
    }

    #[test]
    fn renders_binary_error_and_narrow_terminal_without_panic() {
        let mut state = sample_file_state();
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "assets/bin.dat".to_owned(),
        );
        state.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "/repo",
                "path": "assets/bin.dat",
                "mode": "file",
                "file": {
                    "path": "assets/bin.dat",
                    "kind": "binary",
                    "encoding": "none",
                    "mimeType": "application/octet-stream",
                    "size": 2048,
                    "modifiedAt": "2026-12-21T00:00:00Z"
                },
                "error": null
            }),
        );
        let screen = render_to_string(&mut state, 90, 24);
        assert!(screen.contains("二进制文件"), "{screen}");
        assert!(screen.contains("application/octet-stream"), "{screen}");

        let _ = render_to_string(&mut state, 32, 10);
    }

    #[test]
    fn external_file_read_error_renders_path_and_reason() {
        let mut state = sample_file_state();
        let tilde_path = "~/Dropbox/projects/my_agents/doc/cloudflare-pages.md";
        let _ = state.open_file_link(&crate::file_links::FileLinkTarget {
            path: tilde_path.to_owned(),
            line: None,
        });
        state.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "~",
                "path": "Dropbox/projects/my_agents/doc/cloudflare-pages.md",
                "mode": "file",
                "file": null,
                "error": "No such file or directory (os error 2)"
            }),
        );
        let screen = render_to_string(&mut state, 120, 36);
        assert!(screen.contains("无法预览文件"), "{screen}");
        assert!(screen.contains(tilde_path), "{screen}");
        assert!(screen.contains("文件不存在"), "{screen}");
        assert!(
            state.status_message.contains("无法预览文件"),
            "{}",
            state.status_message
        );
    }

    #[test]
    fn scrolling_and_goto_line_do_not_rebuild_highlight_or_markdown_cache() {
        let mut state = sample_file_state();
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "src/perf_cache_test.rs".to_owned(),
        );
        let content = (1..=600)
            .map(|i| format!("pub fn func_{i}() -> usize {{ {i} }}"))
            .collect::<Vec<_>>()
            .join("\n");
        state.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "/repo",
                "path": "src/perf_cache_test.rs",
                "mode": "file",
                "file": {
                    "path": "src/perf_cache_test.rs",
                    "kind": "text",
                    "encoding": "utf-8",
                    "content": content,
                    "size": 22000,
                    "modifiedAt": "2026-12-21T00:00:00Z"
                },
                "error": null
            }),
        );

        // First render populates base syntax highlight cache.
        let _ = render_to_string(&mut state, 100, 26);
        let (src_after_first, _) = state.file_tab_caches.render_build_counts();

        // Scroll 25 times, page down/up, and jump to line 420 -> zero rebuilds!
        for _ in 0..25 {
            state.scroll_current_down(3);
            let _ = render_to_string(&mut state, 100, 26);
        }
        state.page_down_current();
        let _ = render_to_string(&mut state, 100, 26);
        state.open_file_tab_goto_line();
        state
            .active_file_tab_mut()
            .unwrap()
            .goto_line_input
            .insert_str("420");
        state.apply_file_tab_goto_line();
        let jumped_screen = render_to_string(&mut state, 100, 26);
        assert!(jumped_screen.contains("420 │"), "{jumped_screen}");
        assert_eq!(
            state.active_file_tab().unwrap().jump_highlight_line,
            Some(419)
        );

        let (src_after_scrolls, _) = state.file_tab_caches.render_build_counts();
        assert_eq!(
            src_after_first, src_after_scrolls,
            "scrolling and goto-line must not re-run syntax highlighting"
        );
    }

    #[test]
    fn goto_line_bar_renders_clamps_and_highlights_target_row() {
        let mut state = sample_file_state();
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "src/goto_test.rs".to_owned(),
        );
        let content = (1..=80)
            .map(|i| format!("let v{i} = {i};"))
            .collect::<Vec<_>>()
            .join("\n");
        state.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "/repo",
                "path": "src/goto_test.rs",
                "mode": "file",
                "file": {
                    "path": "src/goto_test.rs",
                    "kind": "text",
                    "encoding": "utf-8",
                    "content": content,
                    "size": 1200,
                    "modifiedAt": "2026-12-21T00:00:00Z"
                },
                "error": null
            }),
        );
        let _ = render_to_string(&mut state, 90, 22);

        state.open_file_tab_goto_line();
        let prompt_screen = render_to_string(&mut state, 90, 22);
        assert!(prompt_screen.contains("跳转到行:"), "{prompt_screen}");

        // Out-of-bounds line 9999 clamps to last line (80)
        state
            .active_file_tab_mut()
            .unwrap()
            .goto_line_input
            .insert_str("9999");
        state.apply_file_tab_goto_line();
        assert_eq!(state.status_message, "已跳转到第 80 行");
        assert_eq!(
            state.active_file_tab().unwrap().jump_highlight_line,
            Some(79)
        );
        let end_screen = render_to_string(&mut state, 90, 22);
        assert!(end_screen.contains("80 │"), "{end_screen}");
    }

    #[test]
    fn reopening_same_file_rebuilds_cache_after_close() {
        let mut state = sample_file_state();
        let path = "src/reopen_cache.rs";
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            path.to_owned(),
        );
        state.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "/repo", "path": path, "mode": "file",
                "file": {
                    "path": path, "kind": "text", "encoding": "utf-8",
                    "content": "pub fn old_symbol() {}\n", "size": 20,
                    "modifiedAt": "2026-12-21T00:00:00Z"
                },
                "error": null
            }),
        );
        let first = render_to_string(&mut state, 100, 26);
        assert!(first.contains("old_symbol"));
        let (builds_before, _) = state.file_tab_caches.render_build_counts();
        let _ = state.close_agent_tab(crate::state::file_tab_id("ws_1", path));
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            path.to_owned(),
        );
        state.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "/repo", "path": path, "mode": "file",
                "file": {
                    "path": path, "kind": "text", "encoding": "utf-8",
                    "content": "pub fn new_symbol() {}\n", "size": 20,
                    "modifiedAt": "2026-12-21T00:01:00Z"
                },
                "error": null
            }),
        );
        let second = render_to_string(&mut state, 100, 26);
        assert!(second.contains("new_symbol"), "{second}");
        assert!(!second.contains("old_symbol"), "{second}");
        let (builds_after, _) = state.file_tab_caches.render_build_counts();
        assert!(
            builds_after > builds_before,
            "reopened file must not reuse stale cache"
        );
    }

    #[test]
    fn horizontal_scroll_cap_respects_scrollview_limit() {
        let mut state = sample_file_state();
        let long_line = "x".repeat(2000);
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "src/wide.rs".to_owned(),
        );
        state.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "/repo", "path": "src/wide.rs", "mode": "file",
                "file": {
                    "path": "src/wide.rs", "kind": "text", "encoding": "utf-8",
                    "content": long_line, "size": 2000,
                    "modifiedAt": "2026-12-21T00:00:00Z"
                },
                "error": null
            }),
        );
        let _ = render_to_string(&mut state, 60, 20);
        let tab = state.active_file_tab().unwrap();
        assert!(tab.max_scroll_x > 0);
        assert!(usize::from(tab.max_scroll_x) <= MAX_SCROLLVIEW_WIDTH);
    }

    #[test]
    fn render_caches_are_instance_isolated_between_states() {
        fn state_with_file(path: &str, content: &str) -> AppState {
            let mut state = sample_file_state();
            let _ = state.open_file_tab(
                "ws_1".to_owned(),
                LOCAL_HOST_ID.to_owned(),
                "/repo".to_owned(),
                path.to_owned(),
            );
            state.on_rpc_result(
                FS_EXPLORER_METHOD,
                json!({
                    "cwd": "/repo", "path": path, "mode": "file",
                    "file": {
                        "path": path, "kind": "text", "encoding": "utf-8",
                        "content": content, "size": content.len(),
                        "modifiedAt": "2026-12-21T00:00:00Z"
                    },
                    "error": null
                }),
            );
            state
        }

        let path = "src/instance_cache_isolation.rs";
        let content = "pub fn alpha() {}\npub fn beta() {}\n";
        let mut first = state_with_file(path, content);
        let mut second = state_with_file(path, content);
        assert_eq!(first.file_tab_caches.render_build_counts(), (0, 0));
        assert_eq!(second.file_tab_caches.render_build_counts(), (0, 0));

        // Each state builds its own highlight cache; neither shares the other.
        let _ = render_to_string(&mut first, 100, 26);
        assert_eq!(first.file_tab_caches.render_build_counts(), (1, 0));
        assert_eq!(second.file_tab_caches.render_build_counts(), (0, 0));
        let _ = render_to_string(&mut second, 100, 26);
        assert_eq!(second.file_tab_caches.render_build_counts(), (1, 0));

        // Repeated renders reuse only their own instance cache.
        let _ = render_to_string(&mut first, 100, 26);
        let _ = render_to_string(&mut second, 100, 26);
        assert_eq!(first.file_tab_caches.render_build_counts(), (1, 0));
        assert_eq!(second.file_tab_caches.render_build_counts(), (1, 0));

        // Markdown caches/counters are likewise instance-scoped.
        let md_path = "README.md";
        let mut md_first = state_with_file(md_path, "# Hello\n\n- item\n");
        let mut md_second = state_with_file(md_path, "# Hello\n\n- item\n");
        let _ = render_to_string(&mut md_first, 100, 24);
        assert_eq!(md_first.file_tab_caches.render_build_counts(), (0, 1));
        assert_eq!(md_second.file_tab_caches.render_build_counts(), (0, 0));
        let _ = render_to_string(&mut md_second, 100, 24);
        assert_eq!(md_second.file_tab_caches.render_build_counts(), (0, 1));
    }

    #[test]
    fn syntax_theme_and_theme_changes_clear_file_preview_caches() {
        use crate::settings::{SettingChange, SettingItemId, SettingValue, SettingsSectionId};

        let change = |section, id, value| SettingChange {
            item_id: SettingItemId::from(id),
            section,
            value,
        };

        let mut source = sample_file_state();
        let _ = source.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "src/syntax_theme_cache.rs".to_owned(),
        );
        source.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "/repo", "path": "src/syntax_theme_cache.rs", "mode": "file",
                "file": {
                    "path": "src/syntax_theme_cache.rs", "kind": "text", "encoding": "utf-8",
                    "content": "pub fn alpha() -> usize { 1 }\n",
                    "size": 32, "modifiedAt": "2026-12-21T00:00:00Z"
                },
                "error": null
            }),
        );
        let _ = render_to_string(&mut source, 100, 26);
        assert_eq!(source.file_tab_caches.render_build_counts(), (1, 0));
        let _ = render_to_string(&mut source, 100, 26);
        assert_eq!(
            source.file_tab_caches.render_build_counts(),
            (1, 0),
            "unchanged syntax theme reuses cache"
        );

        source.apply_setting_change(change(
            SettingsSectionId::Appearance,
            "appearance.syntax_theme",
            SettingValue::Select("SolarizedLight".to_owned()),
        ));
        assert_eq!(source.settings.appearance.syntax_theme, "SolarizedLight");
        let _ = render_to_string(&mut source, 100, 26);
        assert_eq!(
            source.file_tab_caches.render_build_counts(),
            (2, 0),
            "syntax theme switch must rebuild highlighted lines"
        );

        let mut markdown = sample_file_state();
        let _ = markdown.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "README.md".to_owned(),
        );
        markdown.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "/repo", "path": "README.md", "mode": "file",
                "file": {
                    "path": "README.md", "kind": "text", "encoding": "utf-8",
                    "content": "# Title\n\n- item\n",
                    "size": 19, "modifiedAt": "2026-12-21T00:00:00Z"
                },
                "error": null
            }),
        );
        let _ = render_to_string(&mut markdown, 100, 24);
        assert_eq!(markdown.file_tab_caches.render_build_counts(), (0, 1));
        markdown.apply_setting_change(change(
            SettingsSectionId::Appearance,
            "appearance.theme",
            SettingValue::Select("light".to_owned()),
        ));
        let _ = render_to_string(&mut markdown, 100, 24);
        assert_eq!(
            markdown.file_tab_caches.render_build_counts(),
            (0, 2),
            "theme switch must rebuild rendered markdown lines"
        );
    }
}
