//! Markdown rendering for Timeline and Bot Chat.
//!
//! Markdown parsing and visual rendering are delegated to `tui-markdown`
//! (backed by `pulldown-cmark`). This module only adapts the returned
//! `ratatui-core` text to the ratatui 0.29 types used by ait-tui, applies
//! Timeline width wrapping/truncation, and caches the finished lines.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui_core::style::{Color as CoreColor, Modifier as CoreModifier, Style as CoreStyle};
use tui_markdown::pulldown_cmark::{Event, Options as ParseOptions, Parser};
use tui_markdown::{AlertKind, ImageFallback, Options, StyleSheet};
use unicode_width::UnicodeWidthChar;

use crate::ui::theme;

const MAX_MARKDOWN_LINES: usize = 300;
const MAX_CODE_BLOCK_LINES: usize = 80;
const MAX_CACHE_ENTRIES: usize = 128;

fn char_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(0)
}

fn text_width(text: &str) -> usize {
    text.chars().map(char_width).sum()
}

pub(crate) fn line_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

/// Restyle the columns covered by `links` as underlined links and record
/// hover feedback for the hovered link on the line.
pub(crate) fn style_file_links(
    line: &mut Line<'static>,
    links: &[crate::file_links::ScannedFileLink],
    hovered_local: Option<usize>,
) {
    if links.is_empty() {
        return;
    }
    let theme = theme::active();
    let mut new_spans: Vec<Span<'static>> = Vec::new();
    let mut col = 0usize;
    for span in std::mem::take(&mut line.spans) {
        let original = span.style;
        let mut current = String::new();
        let mut current_style: Option<Style> = None;
        for ch in span.content.chars() {
            let width = char_width(ch);
            let link_idx = links
                .iter()
                .position(|link| col >= link.start_col && col < link.start_col + link.width);
            let mut style = original;
            if link_idx.is_some() {
                style.fg = Some(theme.link);
                style.add_modifier |= Modifier::UNDERLINED;
                if link_idx == hovered_local {
                    style.bg = Some(theme.hover_bg);
                    style.fg = Some(theme.hover_fg);
                }
            }
            if current_style == Some(style) {
                current.push(ch);
            } else {
                if let Some(previous) = current_style {
                    new_spans.push(Span::styled(std::mem::take(&mut current), previous));
                }
                current.push(ch);
                current_style = Some(style);
            }
            col += width;
        }
        if let Some(style) = current_style {
            new_spans.push(Span::styled(current, style));
        }
    }
    line.spans = new_spans;
}

fn line_width(line: &Line<'_>) -> usize {
    line.spans
        .iter()
        .map(|span| text_width(&span.content))
        .sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct MarkdownKey {
    hash: u64,
    len: usize,
    width: usize,
}

/// Cache of fully laid-out Markdown lines keyed by source hash + render width.
/// Timeline and Bot chat share the same renderer and cache type, so unchanged
/// entries stay cached across hover/selection/streaming frames.
#[derive(Debug, Clone, Default)]
pub struct MarkdownCache {
    entries: HashMap<MarkdownKey, Vec<Line<'static>>>,
    order: VecDeque<MarkdownKey>,
    hits: u64,
    misses: u64,
}

impl MarkdownCache {
    pub fn render(&mut self, text: &str, width: usize) -> Vec<Line<'static>> {
        let width = width.max(1);
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        let key = MarkdownKey {
            hash: hasher.finish(),
            len: text.len(),
            width,
        };
        if let Some(lines) = self.entries.get(&key) {
            self.hits += 1;
            return lines.clone();
        }
        self.misses += 1;
        let lines = render_markdown(text, width);
        if self.entries.len() >= MAX_CACHE_ENTRIES
            && let Some(oldest) = self.order.pop_front()
        {
            self.entries.remove(&oldest);
        }
        self.order.push_back(key);
        self.entries.insert(key, lines.clone());
        lines
    }

    /// Record reuse of already-parsed Markdown lines retained by a higher
    /// level render-block cache (without reparsing or cloning from here).
    pub fn record_reuse(&mut self) {
        self.hits += 1;
    }

    #[cfg(test)]
    pub fn hits(&self) -> u64 {
        self.hits
    }

    #[cfg(test)]
    pub fn misses(&self) -> u64 {
        self.misses
    }

    #[cfg(test)]
    pub fn cached_entries(&self) -> usize {
        self.entries.len()
    }
}

/// Render Markdown as lines with a leading prefix (role bar / Bot marker) and
/// the given content width. The prefix is applied to every rendered line.
pub fn render_with_prefix(
    lines: &mut Vec<Line<'static>>,
    cache: &mut MarkdownCache,
    text: &str,
    width: usize,
    prefix: &str,
    prefix_style: Style,
) {
    let prefix_width = text_width(prefix);
    let content_width = width.saturating_sub(prefix_width).max(1);
    for line in cache.render(text, content_width) {
        let mut spans = Vec::with_capacity(line.spans.len() + 1);
        if !prefix.is_empty() {
            spans.push(Span::styled(prefix.to_owned(), prefix_style));
        }
        spans.extend(line.spans);
        lines.push(Line::from(spans));
    }
}

/// Terminal palette and presentation symbols passed to `tui-markdown`.
#[derive(Debug, Clone, Copy, Default)]
struct AitStyleSheet;

fn to_core(color: Color) -> CoreColor {
    match color {
        Color::Reset => CoreColor::Reset,
        Color::Black => CoreColor::Black,
        Color::Red => CoreColor::Red,
        Color::Green => CoreColor::Green,
        Color::Yellow => CoreColor::Yellow,
        Color::Blue => CoreColor::Blue,
        Color::Magenta => CoreColor::Magenta,
        Color::Cyan => CoreColor::Cyan,
        Color::Gray => CoreColor::Gray,
        Color::DarkGray => CoreColor::DarkGray,
        Color::LightRed => CoreColor::LightRed,
        Color::LightGreen => CoreColor::LightGreen,
        Color::LightYellow => CoreColor::LightYellow,
        Color::LightBlue => CoreColor::LightBlue,
        Color::LightMagenta => CoreColor::LightMagenta,
        Color::LightCyan => CoreColor::LightCyan,
        Color::White => CoreColor::White,
        Color::Rgb(red, green, blue) => CoreColor::Rgb(red, green, blue),
        Color::Indexed(index) => CoreColor::Indexed(index),
    }
}

impl StyleSheet for AitStyleSheet {
    fn heading(&self, level: u8) -> CoreStyle {
        let theme = theme::active();
        let color = match level {
            1 | 2 => theme.heading,
            3 => theme.accent,
            4 => theme.success,
            5 => theme.muted,
            _ => theme.dim,
        };
        let mut style = CoreStyle::default()
            .fg(to_core(color))
            .add_modifier(CoreModifier::BOLD);
        if level == 1 {
            style = style.add_modifier(CoreModifier::UNDERLINED);
        }
        style
    }

    fn heading_marker(&self, _level: u8) -> &str {
        ""
    }

    fn code(&self) -> CoreStyle {
        let theme = theme::active();
        CoreStyle::default()
            .fg(to_core(theme.code_fg))
            .bg(to_core(theme.code_bg))
    }

    fn code_block_fence(&self) -> &str {
        ""
    }

    fn link(&self) -> CoreStyle {
        let theme = theme::active();
        CoreStyle::default()
            .fg(to_core(theme.link))
            .add_modifier(CoreModifier::UNDERLINED)
    }

    fn blockquote(&self) -> CoreStyle {
        CoreStyle::default().fg(to_core(theme::active().quote))
    }

    fn heading_meta(&self) -> CoreStyle {
        CoreStyle::default().fg(to_core(theme::active().dim))
    }

    fn metadata_block(&self) -> CoreStyle {
        CoreStyle::default().fg(to_core(theme::active().dim))
    }

    fn html(&self) -> CoreStyle {
        CoreStyle::default().fg(to_core(theme::active().dim))
    }

    fn alert(&self, kind: AlertKind) -> CoreStyle {
        let theme = theme::active();
        let color = match kind {
            AlertKind::Note => theme.accent,
            AlertKind::Tip => theme.success,
            AlertKind::Important => theme.attention,
            AlertKind::Warning => theme.warning,
            AlertKind::Caution => theme.danger,
        };
        CoreStyle::default().fg(to_core(color))
    }

    fn alert_icon(&self, _kind: AlertKind) -> &str {
        ""
    }

    fn alert_label(&self, kind: AlertKind) -> &str {
        match kind {
            AlertKind::Note => "NOTE",
            AlertKind::Tip => "TIP",
            AlertKind::Important => "IMPORTANT",
            AlertKind::Warning => "WARNING",
            AlertKind::Caution => "CAUTION",
        }
    }

    fn table_header(&self) -> CoreStyle {
        let theme = theme::active();
        CoreStyle::default()
            .fg(to_core(theme.code_fg))
            .bg(to_core(theme.table_header_bg))
            .add_modifier(CoreModifier::BOLD)
    }

    fn table_cell(&self) -> CoreStyle {
        CoreStyle::default().fg(to_core(theme::active().code_fg))
    }

    fn table_border(&self) -> CoreStyle {
        CoreStyle::default().fg(to_core(theme::active().dim))
    }

    fn list_marker(&self) -> CoreStyle {
        CoreStyle::default().fg(to_core(theme::active().muted))
    }

    fn image_alt(&self) -> CoreStyle {
        CoreStyle::default().fg(to_core(theme::active().dim))
    }
}

fn convert_color(color: CoreColor) -> Color {
    match color {
        CoreColor::Reset => Color::Reset,
        CoreColor::Black => Color::Black,
        CoreColor::Red => Color::Red,
        CoreColor::Green => Color::Green,
        CoreColor::Yellow => Color::Yellow,
        CoreColor::Blue => Color::Blue,
        CoreColor::Magenta => Color::Magenta,
        CoreColor::Cyan => Color::Cyan,
        CoreColor::Gray => Color::Gray,
        CoreColor::DarkGray => Color::DarkGray,
        CoreColor::LightRed => Color::LightRed,
        CoreColor::LightGreen => Color::LightGreen,
        CoreColor::LightYellow => Color::LightYellow,
        CoreColor::LightBlue => Color::LightBlue,
        CoreColor::LightMagenta => Color::LightMagenta,
        CoreColor::LightCyan => Color::LightCyan,
        CoreColor::White => Color::White,
        CoreColor::Rgb(red, green, blue) => Color::Rgb(red, green, blue),
        CoreColor::Indexed(index) => Color::Indexed(index),
    }
}

fn convert_modifier(modifier: CoreModifier) -> Modifier {
    let map = [
        (CoreModifier::BOLD, Modifier::BOLD),
        (CoreModifier::DIM, Modifier::DIM),
        (CoreModifier::ITALIC, Modifier::ITALIC),
        (CoreModifier::UNDERLINED, Modifier::UNDERLINED),
        (CoreModifier::SLOW_BLINK, Modifier::SLOW_BLINK),
        (CoreModifier::RAPID_BLINK, Modifier::RAPID_BLINK),
        (CoreModifier::REVERSED, Modifier::REVERSED),
        (CoreModifier::HIDDEN, Modifier::HIDDEN),
        (CoreModifier::CROSSED_OUT, Modifier::CROSSED_OUT),
    ];
    let mut out = Modifier::empty();
    for (source, target) in map {
        if modifier.contains(source) {
            out.insert(target);
        }
    }
    out
}

fn convert_style(style: CoreStyle) -> Style {
    Style {
        fg: style.fg.map(convert_color),
        bg: style.bg.map(convert_color),
        add_modifier: convert_modifier(style.add_modifier),
        sub_modifier: convert_modifier(style.sub_modifier),
        ..Style::default()
    }
}

fn convert_line(line: ratatui_core::text::Line<'_>) -> Line<'static> {
    let spans = line
        .spans
        .into_iter()
        .map(|span| Span::styled(span.content.into_owned(), convert_style(span.style)))
        .collect();
    Line {
        style: convert_style(line.style),
        alignment: None,
        spans,
    }
}

fn parse_options() -> ParseOptions {
    let mut options = ParseOptions::empty();
    options.insert(ParseOptions::ENABLE_STRIKETHROUGH);
    options.insert(ParseOptions::ENABLE_TASKLISTS);
    options.insert(ParseOptions::ENABLE_HEADING_ATTRIBUTES);
    options.insert(ParseOptions::ENABLE_YAML_STYLE_METADATA_BLOCKS);
    options.insert(ParseOptions::ENABLE_SUPERSCRIPT);
    options.insert(ParseOptions::ENABLE_SUBSCRIPT);
    options.insert(ParseOptions::ENABLE_MATH);
    options.insert(ParseOptions::ENABLE_FOOTNOTES);
    options.insert(ParseOptions::ENABLE_DEFINITION_LIST);
    options.insert(ParseOptions::ENABLE_GFM);
    options.insert(ParseOptions::ENABLE_TABLES);
    options
}

pub fn render_markdown(text: &str, width: usize) -> Vec<Line<'static>> {
    render_markdown_with_limits(text, width, MAX_MARKDOWN_LINES, MAX_CODE_BLOCK_LINES)
}

pub fn render_markdown_with_limits(
    text: &str,
    width: usize,
    max_lines: usize,
    max_code_block_lines: usize,
) -> Vec<Line<'static>> {
    let width = width.max(1);
    let max_lines = max_lines.max(2);
    let theme = theme::active();
    let code_bg = theme.code_bg;
    let normalized = if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_owned()
    };
    if normalized.is_empty() {
        return vec![Line::from("")];
    }
    let options = Options::new(AitStyleSheet)
        .table_width(width.min(u16::MAX as usize) as u16)
        .image_fallback(ImageFallback::AltTextAndUrl);
    // Ait renders soft line breaks as visible line breaks (`hardSoftBreaks`);
    // keep the same reading behavior and preserve existing plain-text newlines.
    let events = Parser::new_ext(&normalized, parse_options()).map(|event| match event {
        Event::SoftBreak => Event::HardBreak,
        other => other,
    });
    let rendered = options.render_events(events);
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut code_run_kept = 0usize;
    let mut code_run_omitted = 0usize;
    let mut truncated = false;
    for core_line in rendered.lines {
        if lines.len() >= max_lines {
            truncated = true;
            break;
        }
        let line = convert_line(core_line);
        let is_code = line.style.bg == Some(code_bg);
        if is_code && code_run_kept >= max_code_block_lines {
            code_run_omitted += 1;
            continue;
        }
        if !is_code && code_run_omitted > 0 {
            push_code_omitted_line(&mut lines, code_run_omitted, width, max_lines);
            code_run_kept = 0;
            code_run_omitted = 0;
        }
        if is_code {
            code_run_kept += 1;
        } else {
            code_run_kept = 0;
        }
        append_adapted_line(&mut lines, line, width);
        if lines.len() > max_lines {
            truncated = true;
            break;
        }
    }
    if code_run_omitted > 0 && lines.len() < max_lines {
        push_code_omitted_line(&mut lines, code_run_omitted, width, max_lines);
    }
    if truncated {
        if lines.len() >= max_lines {
            lines.truncate(max_lines - 1);
        }
        let indicator = Line::from(Span::styled(
            "… (内容过长，已截断)",
            Style::default().fg(theme.dim),
        ));
        lines.push(truncate_line_to_width(indicator, width));
    }
    if lines.is_empty() {
        lines.push(Line::from(""));
    }
    lines
}

fn push_code_omitted_line(
    lines: &mut Vec<Line<'static>>,
    omitted: usize,
    width: usize,
    max_lines: usize,
) {
    if lines.len() >= max_lines {
        return;
    }
    let theme = theme::active();
    let line = Line::from(Span::styled(
        format!("… 省略 {omitted} 行"),
        Style::default().fg(theme.muted).bg(theme.code_bg),
    ));
    lines.push(truncate_line_to_width(line, width));
}

fn append_adapted_line(lines: &mut Vec<Line<'static>>, line: Line<'static>, width: usize) {
    if line_width(&line) <= width {
        lines.push(line);
        return;
    }
    let text = line_text(&line);
    let is_code = line.style.bg == Some(theme::active().code_bg);
    let is_table = text
        .chars()
        .next()
        .is_some_and(|ch| "┌┬┐├┼┤└┴┘│".contains(ch));
    if is_code || is_table {
        lines.push(truncate_line_to_width(line, width));
        return;
    }
    lines.extend(wrap_line(line, width));
}

fn truncate_line_to_width(line: Line<'static>, width: usize) -> Line<'static> {
    let width = width.max(1);
    if line_width(&line) <= width {
        return line;
    }
    if width == 1 {
        let style = line
            .spans
            .first()
            .map(|span| span.style)
            .unwrap_or(line.style);
        return Line {
            style: line.style,
            alignment: line.alignment,
            spans: vec![Span::styled("…", style)],
        };
    }
    let target = width - 1;
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut used = 0usize;
    let mut last_style = line.style;
    'outer: for span in line.spans {
        let style = span.style;
        last_style = style;
        for ch in span.content.chars() {
            if ch == '\r' || ch == '\n' {
                continue;
            }
            let w = char_width(ch);
            if used + w > target {
                break 'outer;
            }
            append_char(&mut spans, ch, style);
            used += w;
        }
    }
    append_char(&mut spans, '…', last_style);
    Line {
        style: line.style,
        alignment: line.alignment,
        spans,
    }
}

fn wrap_line(line: Line<'static>, width: usize) -> Vec<Line<'static>> {
    let width = width.max(1);
    let text = line_text(&line);
    let detected_hang = detect_hang_width(&text);
    let hang_width = if detected_hang + 2 <= width {
        detected_hang
    } else {
        0
    };
    let line_style = line.style;
    let alignment = line.alignment;
    let mut out = Vec::new();
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut col = 0usize;

    let start_continuation = |spans: &mut Vec<Span<'static>>, col: &mut usize| {
        if hang_width > 0 {
            spans.push(Span::raw(" ".repeat(hang_width)));
        }
        *col = hang_width;
    };

    for span in line.spans {
        let style = span.style;
        for ch in span.content.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                out.push(Line {
                    style: line_style,
                    alignment,
                    spans: std::mem::take(&mut spans),
                });
                start_continuation(&mut spans, &mut col);
                continue;
            }
            let w = char_width(ch);
            if col > 0 && col + w > width {
                out.push(Line {
                    style: line_style,
                    alignment,
                    spans: std::mem::take(&mut spans),
                });
                start_continuation(&mut spans, &mut col);
            }
            append_char(&mut spans, ch, style);
            col += w;
        }
    }
    if !spans.is_empty() || out.is_empty() {
        out.push(Line {
            style: line_style,
            alignment,
            spans,
        });
    }
    out
}

/// Width of structural line prefixes (`> `, `- `, `1. `, `- [x] `,
/// nested indentation) so wrapped continuation lines stay aligned.
fn detect_hang_width(text: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0usize;
    let mut prefix_end = 0usize;
    loop {
        let start = index;
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        if index < chars.len() && chars[index] == '>' {
            index += 1;
            if index < chars.len() && chars[index] == ' ' {
                index += 1;
            }
            prefix_end = index;
            continue;
        }
        let digit_start = index;
        while index < chars.len() && chars[index].is_ascii_digit() {
            index += 1;
        }
        if index > digit_start
            && index + 1 < chars.len()
            && chars[index] == '.'
            && chars[index + 1] == ' '
        {
            index += 2;
            prefix_end = index;
            continue;
        }
        index = digit_start;
        if index + 1 < chars.len()
            && matches!(chars[index], '-' | '*' | '+')
            && chars[index + 1] == ' '
        {
            index += 2;
            if index + 3 < chars.len()
                && chars[index] == '['
                && chars[index + 2] == ']'
                && chars[index + 3] == ' '
            {
                index += 4;
            }
            prefix_end = index;
            continue;
        }
        if index > start {
            prefix_end = index;
        }
        break;
    }
    text_width(&chars[..prefix_end].iter().collect::<String>())
}

fn append_char(spans: &mut Vec<Span<'static>>, ch: char, style: Style) {
    if let Some(last) = spans.last_mut()
        && last.style == style
    {
        last.content.to_mut().push(ch);
        return;
    }
    spans.push(Span::styled(ch.to_string(), style));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines_text(lines: &[Line<'static>]) -> String {
        lines.iter().map(line_text).collect::<Vec<_>>().join("\n")
    }

    fn assert_width(lines: &[Line<'static>], width: usize) {
        for line in lines {
            let used = line_width(line);
            assert!(
                used <= width,
                "line too wide ({used} > {width}): {:?}",
                line_text(line)
            );
        }
    }

    fn has_span_style(line: &Line<'static>, needle: &str, modifier: Modifier) -> bool {
        line.spans
            .iter()
            .any(|span| span.content.contains(needle) && span.style.add_modifier.contains(modifier))
    }

    #[test]
    fn renders_headings_emphasis_code_and_strikethrough() {
        let lines = render_markdown(
            "# Title\n\n**bold** *italic* `code` ~~gone~~\n\n### Third",
            60,
        );
        let text = lines_text(&lines);
        assert!(text.contains("Title"));
        assert!(!text.contains("# Title"));
        assert!(text.contains("Third"));
        assert!(!text.contains("###"));
        assert!(text.contains("bold italic code gone"));
        assert!(!text.contains("**"));
        assert!(!text.contains("`"));
        assert!(!text.contains("~~"));
        let title = &lines[0];
        assert!(title.style.add_modifier.contains(Modifier::BOLD));
        assert!(title.style.add_modifier.contains(Modifier::UNDERLINED));
        assert!(
            lines
                .iter()
                .any(|line| has_span_style(line, "bold", Modifier::BOLD))
        );
        assert!(
            lines
                .iter()
                .any(|line| has_span_style(line, "italic", Modifier::ITALIC))
        );
        assert!(
            lines
                .iter()
                .any(|line| has_span_style(line, "gone", Modifier::CROSSED_OUT))
        );
        let code_bg = theme::Theme::default().code_bg;
        assert!(lines.iter().any(|line| {
            line.spans
                .iter()
                .any(|span| span.content.contains("code") && span.style.bg == Some(code_bg))
        }));
    }

    #[test]
    fn wraps_cjk_markdown_without_losing_text_or_width() {
        let source =
            "这是**加粗中文内容**和`行内代码`，后面还有一段比较长的说明文字用于测试自动折行。";
        let lines = render_markdown(source, 14);
        assert_width(&lines, 14);
        let text = lines_text(&lines).replace('\n', "");
        assert!(text.contains("加粗中文内容"));
        assert!(text.contains("行内代码"));
        assert!(!text.contains("**"));
        assert!(!text.contains("`"));
        assert!(lines.len() > 1);
    }

    #[test]
    fn renders_lists_task_lists_and_nested_indentation() {
        let source = "- one\n- two\n  - nested\n\n1. first\n2. second\n\n- [x] done\n- [ ] todo";
        let lines = render_markdown(source, 50);
        let text = lines_text(&lines);
        assert!(text.contains("- one"), "{text}");
        assert!(text.contains("nested"), "{text}");
        assert!(text.contains("1. first"), "{text}");
        assert!(text.contains("2. second"), "{text}");
        assert!(text.contains("[x] done"), "{text}");
        assert!(text.contains("[ ] todo"), "{text}");
        assert!(!text.contains("**"));
        assert_width(&lines, 50);
    }

    #[test]
    fn wraps_list_continuation_with_indent() {
        let lines = render_markdown("- 这是一条很长的列表项内容需要折行显示", 12);
        assert!(lines.len() > 1);
        let text = lines_text(&lines);
        assert!(text.lines().next().unwrap_or_default().starts_with("- "));
        for line in text.lines().skip(1) {
            assert!(line.starts_with("  "), "{line:?}");
        }
        assert_width(&lines, 12);
    }

    #[test]
    fn renders_quotes_and_admonitions() {
        let lines = render_markdown("> quoted line\n> second line", 40);
        let text = lines_text(&lines);
        assert!(text.contains("> quoted line"), "{text}");
        assert!(text.contains("> second line"), "{text}");
        let lines = render_markdown("> [!NOTE]\n> note body", 40);
        let text = lines_text(&lines);
        assert!(text.contains("> NOTE"), "{text}");
        assert!(text.contains("> note body"), "{text}");
    }

    #[test]
    fn renders_code_blocks_truncates_long_lines_and_caps_height() {
        let source = "```rust\nfn main() {\n    println!(\"hi\");\n}\n```";
        let lines = render_markdown(source, 30);
        let text = lines_text(&lines);
        assert!(text.contains("fn main() {"), "{text}");
        assert!(text.contains("println!(\"hi\");"), "{text}");
        assert!(!text.contains("```"));
        let code_bg = theme::Theme::default().code_bg;
        assert!(lines.iter().any(|line| line.style.bg == Some(code_bg)));
        assert_width(&lines, 30);

        let long = format!("```\n{}\n```", "x".repeat(80));
        let lines = render_markdown(&long, 20);
        assert!(lines_text(&lines).contains('…'));
        assert_width(&lines, 20);

        let many = format!(
            "```\n{}\n```",
            (0..100)
                .map(|i| format!("line {i}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        let lines = render_markdown(&many, 40);
        let text = lines_text(&lines);
        assert!(text.contains("… 省略 20 行"), "{text}");
        assert!(!text.contains("line 99"));
        assert_width(&lines, 40);
    }

    #[test]
    fn renders_links_tables_rules_and_literal_html() {
        let source = "[docs](https://example.com/docs) <https://example.com>\n\n| Name | Value |\n| :--- | ---: |\n| Answer | 42 |\n\n---\n\n<config>ok</config>";
        let lines = render_markdown(source, 60);
        let text = lines_text(&lines);
        assert!(text.contains("docs (https://example.com/docs)"), "{text}");
        assert!(text.contains("https://example.com"), "{text}");
        assert!(
            lines
                .iter()
                .any(|line| has_span_style(line, "docs", Modifier::UNDERLINED))
        );
        assert!(text.contains("│ Name"), "{text}");
        assert!(text.contains("│ Answer"), "{text}");
        assert!(text.contains("┌"), "{text}");
        assert!(text.contains("─"), "{text}");
        assert!(text.contains("<config>ok</config>"), "{text}");
        assert_width(&lines, 60);
    }

    #[test]
    fn wide_tables_fit_available_width_or_truncate_in_narrow_panes() {
        let source = "| Column one | Column two | Column three |\n|---|---|---|\n| a very long cell value | another long value | third value |";
        let lines = render_markdown(source, 40);
        assert_width(&lines, 40);
        let text = lines_text(&lines);
        assert!(text.contains('│'));
        let narrow = render_markdown(source, 8);
        assert_width(&narrow, 8);
        assert!(lines_text(&narrow).contains('…'));
    }

    #[test]
    fn caps_total_message_lines_and_soft_breaks_are_preserved() {
        let lines = render_markdown("line one\nline two", 30);
        assert_eq!(lines_text(&lines), "line one\nline two");
        let huge = "a".repeat(10000);
        let lines = render_markdown(&huge, 30);
        assert!(lines.len() <= MAX_MARKDOWN_LINES);
        assert!(lines_text(&lines).contains("已截断"));
        assert_width(&lines, 30);
    }

    #[test]
    fn cache_reuses_lines_and_separates_width_and_content() {
        let mut cache = MarkdownCache::default();
        let first = cache.render("# **hi**", 40);
        assert_eq!(cache.misses(), 1);
        assert_eq!(cache.hits(), 0);
        let second = cache.render("# **hi**", 40);
        assert_eq!(first.len(), second.len());
        assert_eq!(cache.misses(), 1);
        assert_eq!(cache.hits(), 1);
        let _ = cache.render("# **hi**", 20);
        assert_eq!(cache.misses(), 2);
        let _ = cache.render("# **bye**", 20);
        assert_eq!(cache.misses(), 3);
        assert_eq!(cache.cached_entries(), 3);
    }

    #[test]
    fn render_with_prefix_applies_prefix_to_every_line() {
        let mut cache = MarkdownCache::default();
        let mut lines = Vec::new();
        render_with_prefix(
            &mut lines,
            &mut cache,
            "**hello** world",
            12,
            "│ ",
            Style::default().fg(Color::Green),
        );
        assert!(!lines.is_empty());
        for line in &lines {
            assert!(line_text(line).starts_with("│ "), "{:?}", line_text(line));
        }
        assert_width(&lines, 12);
    }
}
