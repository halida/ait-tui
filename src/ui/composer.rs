use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::UnicodeWidthChar;

/// Unicode-aware text input buffer with a byte cursor at a char boundary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Composer {
    text: String,
    cursor: usize,
}

impl Composer {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn take(&mut self) -> String {
        self.cursor = 0;
        std::mem::take(&mut self.text)
    }

    #[allow(dead_code)]
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor = self.text.len();
    }

    pub fn set_text_and_cursor(&mut self, text: impl Into<String>, cursor: usize) {
        self.text = text.into();
        self.cursor = clamp_cursor(&self.text, cursor);
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn insert_char(&mut self, ch: char) {
        if self.cursor > self.text.len() || !self.text.is_char_boundary(self.cursor) {
            self.cursor = self.text.len();
        }
        self.text.insert(self.cursor, ch);
        self.cursor += ch.len_utf8();
    }

    #[allow(dead_code)]
    pub fn insert_str(&mut self, value: &str) {
        if self.cursor > self.text.len() || !self.text.is_char_boundary(self.cursor) {
            self.cursor = self.text.len();
        }
        self.text.insert_str(self.cursor, value);
        self.cursor += value.len();
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let prev = self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map(|(index, _)| index)
            .unwrap_or(0);
        self.text.replace_range(prev..self.cursor, "");
        self.cursor = prev;
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.text.len() {
            return;
        }
        let next = self.text[self.cursor..]
            .char_indices()
            .nth(1)
            .map(|(index, _)| self.cursor + index)
            .unwrap_or(self.text.len());
        self.text.replace_range(self.cursor..next, "");
    }

    /// Readline-style kill-line: delete from the cursor to the end of the
    /// current line. At end of line, delete the newline (if any) to join the
    /// next line; at end of the buffer this is a no-op.
    pub fn kill_line(&mut self) {
        if self.cursor >= self.text.len() {
            return;
        }
        let line_end = self.text[self.cursor..]
            .find('\n')
            .map(|offset| self.cursor + offset)
            .unwrap_or(self.text.len());
        let end = if line_end == self.cursor && line_end < self.text.len() {
            line_end + 1
        } else {
            line_end
        };
        if end > self.cursor {
            self.text.replace_range(self.cursor..end, "");
        }
    }

    pub fn move_left(&mut self) {
        if self.cursor == 0 {
            return;
        }
        self.cursor = self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map(|(index, _)| index)
            .unwrap_or(0);
    }

    pub fn move_right(&mut self) {
        if self.cursor >= self.text.len() {
            return;
        }
        let next = self.text[self.cursor..]
            .char_indices()
            .nth(1)
            .map(|(index, _)| self.cursor + index)
            .unwrap_or(self.text.len());
        self.cursor = next;
    }

    pub fn move_home(&mut self) {
        let line_start = self.text[..self.cursor]
            .rfind('\n')
            .map(|index| index + 1)
            .unwrap_or(0);
        self.cursor = line_start;
    }

    pub fn move_end(&mut self) {
        self.cursor = self.text[self.cursor..]
            .find('\n')
            .map(|offset| self.cursor + offset)
            .unwrap_or(self.text.len());
    }

    pub fn move_document_start(&mut self) {
        self.cursor = 0;
    }

    pub fn move_document_end(&mut self) {
        self.cursor = self.text.len();
    }

    /// Move to the start of the previous word: skip whitespace backwards,
    /// then skip the word (any run of non-whitespace characters).
    pub fn move_left_word(&mut self) {
        let mut chars: Vec<(usize, char)> = self.text[..self.cursor].char_indices().collect();
        let mut target = self.cursor;
        while let Some(&(index, ch)) = chars.last() {
            if !ch.is_whitespace() {
                break;
            }
            target = index;
            chars.pop();
        }
        while let Some(&(index, ch)) = chars.last() {
            if ch.is_whitespace() {
                break;
            }
            target = index;
            chars.pop();
        }
        self.cursor = target;
    }

    /// Move to the end of the next word: skip whitespace forwards, then
    /// skip the word (any run of non-whitespace characters).
    pub fn move_right_word(&mut self) {
        let mut iter = self.text[self.cursor..].char_indices().peekable();
        let mut target = self.text.len();
        while let Some((index, ch)) = iter.next() {
            if ch.is_whitespace() {
                continue;
            }
            if let Some((_, next_ch)) = iter.peek()
                && !next_ch.is_whitespace()
            {
                continue;
            }
            target = self.cursor + index + ch.len_utf8();
            break;
        }
        self.cursor = target;
    }

    /// Move the cursor one logical line up, keeping the display column.
    pub fn move_up(&mut self) {
        let line_start = self.text[..self.cursor]
            .rfind('\n')
            .map(|index| index + 1)
            .unwrap_or(0);
        if line_start == 0 {
            return;
        }
        let column = display_width(&self.text[line_start..self.cursor]);
        let prev_line_end = line_start - 1;
        let prev_line_start = self.text[..prev_line_end]
            .rfind('\n')
            .map(|index| index + 1)
            .unwrap_or(0);
        self.cursor = byte_at_display_column(&self.text, prev_line_start, prev_line_end, column);
    }

    /// Move the cursor one logical line down, keeping the display column.
    pub fn move_down(&mut self) {
        let line_end = self.text[self.cursor..]
            .find('\n')
            .map(|offset| self.cursor + offset)
            .unwrap_or(self.text.len());
        if line_end >= self.text.len() {
            return;
        }
        let line_start = self.text[..self.cursor]
            .rfind('\n')
            .map(|index| index + 1)
            .unwrap_or(0);
        let column = display_width(&self.text[line_start..self.cursor]);
        let next_line_start = line_end + 1;
        let next_line_end = self.text[next_line_start..]
            .find('\n')
            .map(|offset| next_line_start + offset)
            .unwrap_or(self.text.len());
        self.cursor = byte_at_display_column(&self.text, next_line_start, next_line_end, column);
    }

    /// Apply editing keys that don't have mode-specific meaning (Enter/Esc are caller-owned).
    pub fn apply_edit_key(&mut self, key: &KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('a') if ctrl => self.move_home(),
            KeyCode::Char('e') if ctrl => self.move_end(),
            KeyCode::Char('u') if ctrl => {
                self.text.clear();
                self.cursor = 0;
            }
            KeyCode::Char('b') if ctrl && !alt => self.move_left(),
            KeyCode::Char('f') if ctrl && !alt => self.move_right(),
            KeyCode::Char('d') if ctrl && !alt => self.delete(),
            KeyCode::Char('h') if ctrl && !alt => self.backspace(),
            KeyCode::Char('k') if ctrl && !alt => self.kill_line(),
            KeyCode::Char('b') if alt => self.move_left_word(),
            KeyCode::Char('f') if alt => self.move_right_word(),
            KeyCode::Char(c) if !ctrl && !alt => self.insert_char(c),
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            KeyCode::Left if ctrl || alt => self.move_left_word(),
            KeyCode::Right if ctrl || alt => self.move_right_word(),
            KeyCode::Left => self.move_left(),
            KeyCode::Right => self.move_right(),
            KeyCode::Up => self.move_up(),
            KeyCode::Down => self.move_down(),
            KeyCode::Home if ctrl => self.move_document_start(),
            KeyCode::End if ctrl => self.move_document_end(),
            KeyCode::Home => self.move_home(),
            KeyCode::End => self.move_end(),
            _ => return false,
        }
        true
    }
}

/// Byte offset within `text[line_start..line_end]` at the given display
/// column, clamped to the line's end (wide characters stop before overflow).
fn byte_at_display_column(text: &str, line_start: usize, line_end: usize, column: usize) -> usize {
    let mut used = 0;
    let mut offset = line_start;
    for (index, ch) in text[line_start..line_end].char_indices() {
        let width = char_width(ch);
        if used + width > column {
            break;
        }
        used += width;
        offset = line_start + index + ch.len_utf8();
    }
    offset
}

fn char_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(0)
}

pub fn display_width(text: &str) -> usize {
    text.chars().map(char_width).sum()
}

use crate::autocomplete::{
    AutocompleteItem, AutocompleteMode, WorkspaceEntryKind, prompt_suggestion_ghost,
};
use crate::client::protocol::{AgentSnapshot, AgentUsage, ContextWindowLevel};
use crate::state::{ClickKind, ComposerAutocompleteView};
use crate::ui::apply_line_hover_bg;
use crate::ui::theme;

#[derive(Debug, Clone, Default)]
pub struct ComposerAutocompleteLayout {
    pub rect: Rect,
    pub rows: Vec<(u16, usize)>,
}

const AUTOCOMPLETE_MAX_VISIBLE_ROWS: usize = 8;

/// Renders the `/` slash command or `@` file mention overlay anchored directly
/// above `composer_area` without shifting the main layout.
pub fn render_composer_autocomplete(
    frame: &mut Frame,
    bounds: Rect,
    composer_area: Rect,
    view: &ComposerAutocompleteView,
    hover_target: Option<&ClickKind>,
) -> Option<ComposerAutocompleteLayout> {
    let available_above = composer_area.y.saturating_sub(bounds.y);
    if available_above < 3 || composer_area.width < 12 {
        return None;
    }

    let content_rows = if view.items.is_empty() {
        1
    } else {
        view.items.len().min(AUTOCOMPLETE_MAX_VISIBLE_ROWS)
    };
    let max_inner_rows = available_above.saturating_sub(2) as usize;
    let visible_rows = content_rows.min(max_inner_rows).max(1);
    let popup_height = (visible_rows as u16) + 2;
    let popup_y = composer_area.y.saturating_sub(popup_height);
    let popup_rect = Rect::new(composer_area.x, popup_y, composer_area.width, popup_height);

    frame.render_widget(Clear, popup_rect);

    let title = match view.mode {
        AutocompleteMode::Command => {
            if view.items.is_empty() {
                " Slash Commands · Esc 取消 ".to_owned()
            } else {
                format!(
                    " Slash Commands ({}/{}) · ↑↓ 选择 · Enter/Tab 应用 · Esc 取消 ",
                    view.selected_idx + 1,
                    view.items.len()
                )
            }
        }
        AutocompleteMode::File => {
            if view.items.is_empty() {
                " @ 文件引用 · Esc 取消 ".to_owned()
            } else {
                format!(
                    " @ 文件引用 ({}/{}) · ↑↓ 选择 · Enter/Tab 插入 · Esc 取消 ",
                    view.selected_idx + 1,
                    view.items.len()
                )
            }
        }
    };
    let title_budget = popup_rect.width.saturating_sub(2) as usize;
    let fitted_title = crate::ui::sidebar::fit_text(&title, title_budget);
    let block = Block::bordered()
        .title(Span::styled(
            fitted_title,
            Style::default()
                .fg(theme::active().accent)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(theme::active().accent));
    let inner = block.inner(popup_rect);
    frame.render_widget(block, popup_rect);
    if inner.width == 0 || inner.height == 0 {
        return Some(ComposerAutocompleteLayout {
            rect: popup_rect,
            rows: Vec::new(),
        });
    }

    let inner_width = inner.width as usize;
    if view.items.is_empty() {
        let (msg, style) = if view.loading {
            (
                match view.mode {
                    AutocompleteMode::Command => "Loading commands…",
                    AutocompleteMode::File => "Searching workspace…",
                },
                Style::default().fg(theme::active().warning),
            )
        } else if let Some(err) = view.error.as_deref() {
            (err, Style::default().fg(theme::active().danger))
        } else {
            (
                match view.mode {
                    AutocompleteMode::Command => "No matching commands",
                    AutocompleteMode::File => "No matching files",
                },
                Style::default().fg(theme::active().dim),
            )
        };
        let line = Line::from(Span::styled(
            crate::ui::sidebar::fit_text(msg, inner_width),
            style,
        ));
        frame.render_widget(Paragraph::new(vec![line]), inner);
        return Some(ComposerAutocompleteLayout {
            rect: popup_rect,
            rows: Vec::new(),
        });
    }

    let max_rows = inner.height as usize;
    let mut scroll = view.scroll.min(view.items.len().saturating_sub(max_rows));
    if view.selected_idx < scroll {
        scroll = view.selected_idx;
    } else if view.selected_idx >= scroll + max_rows {
        scroll = view.selected_idx + 1 - max_rows;
    }

    let mut lines: Vec<Line<'static>> = Vec::with_capacity(max_rows);
    let mut rows: Vec<(u16, usize)> = Vec::with_capacity(max_rows);
    for (row_offset, (idx, item)) in view
        .items
        .iter()
        .enumerate()
        .skip(scroll)
        .take(max_rows)
        .enumerate()
    {
        let selected = idx == view.selected_idx;
        let hovered = hover_target == Some(&ClickKind::ComposerAutocompleteRow(idx));
        let prefix = if selected { "▸ " } else { "  " };
        let mut spans: Vec<Span<'static>> = Vec::new();
        let mut used = display_width(prefix);
        let base_bg = if selected {
            Some(theme::active().selected_bg)
        } else {
            None
        };
        let base_fg = if selected {
            Some(theme::active().on_selected)
        } else {
            None
        };
        let with_bg = |mut style: Style| {
            if let Some(bg) = base_bg {
                style = style.bg(bg);
            }
            if let Some(fg) = base_fg {
                style = style.fg(fg);
            }
            style
        };

        spans.push(Span::styled(
            prefix.to_owned(),
            with_bg(if selected {
                Style::default()
                    .fg(theme::active().accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme::active().dim)
            }),
        ));

        match item {
            AutocompleteItem::Command(cmd) => {
                let primary = format!("/{}", cmd.name);
                let primary_budget = inner_width.saturating_sub(used);
                let primary_clipped = crate::ui::sidebar::fit_text(&primary, primary_budget);
                used += display_width(&primary_clipped);
                spans.push(Span::styled(
                    primary_clipped,
                    with_bg(
                        Style::default()
                            .fg(theme::active().accent)
                            .add_modifier(Modifier::BOLD),
                    ),
                ));

                if !cmd.argument_hint.is_empty() && used + 2 < inner_width {
                    let hint = format!(" {}", cmd.argument_hint);
                    let budget = inner_width.saturating_sub(used);
                    let clipped = crate::ui::sidebar::fit_text(&hint, budget);
                    used += display_width(&clipped);
                    spans.push(Span::styled(
                        clipped,
                        with_bg(Style::default().fg(theme::active().dim)),
                    ));
                }

                if !cmd.description.is_empty() && used + 3 < inner_width {
                    let desc = format!(" — {}", cmd.description);
                    let budget = inner_width.saturating_sub(used);
                    let clipped = crate::ui::sidebar::fit_text(&desc, budget);
                    used += display_width(&clipped);
                    spans.push(Span::styled(
                        clipped,
                        with_bg(Style::default().fg(theme::active().muted)),
                    ));
                }
            }
            AutocompleteItem::WorkspaceEntry(entry) => {
                let (tag, name_color) = match entry.kind {
                    WorkspaceEntryKind::Directory => ("dir ", theme::active().warning),
                    WorkspaceEntryKind::File => ("", theme::active().fg),
                };
                if !tag.is_empty() && used + 4 < inner_width {
                    used += display_width(tag);
                    spans.push(Span::styled(
                        tag.to_owned(),
                        with_bg(Style::default().fg(theme::active().warning)),
                    ));
                }
                let primary =
                    if entry.kind == WorkspaceEntryKind::Directory && !entry.name.ends_with('/') {
                        format!("{}/", entry.name)
                    } else {
                        entry.name.clone()
                    };
                let primary_budget = inner_width.saturating_sub(used);
                let primary_clipped = crate::ui::sidebar::fit_text(&primary, primary_budget);
                used += display_width(&primary_clipped);
                spans.push(Span::styled(
                    primary_clipped,
                    with_bg(Style::default().fg(name_color).add_modifier(if selected {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    })),
                ));

                if !entry.directory.is_empty() && used + 3 < inner_width {
                    let dir_text = format!("  {}", entry.directory);
                    let budget = inner_width.saturating_sub(used);
                    let clipped = crate::ui::sidebar::fit_text(&dir_text, budget);
                    used += display_width(&clipped);
                    spans.push(Span::styled(
                        clipped,
                        with_bg(Style::default().fg(theme::active().dim)),
                    ));
                }
            }
        }

        if let Some(bg) = base_bg
            && used < inner_width
        {
            spans.push(Span::styled(
                " ".repeat(inner_width - used),
                Style::default()
                    .bg(bg)
                    .fg(base_fg.unwrap_or(theme::active().on_selected)),
            ));
        }

        let mut line = Line::from(spans);
        if hovered && !selected {
            apply_line_hover_bg(&mut line, inner_width, false);
        }
        lines.push(line);
        rows.push((inner.y + row_offset as u16, idx));
    }

    frame.render_widget(Paragraph::new(lines), inner);
    Some(ComposerAutocompleteLayout {
        rect: popup_rect,
        rows,
    })
}

#[derive(Debug, Clone, Default)]
pub struct ComposerControlsLayout {
    pub model: Option<Rect>,
    pub thinking: Option<Rect>,
    pub mode: Option<Rect>,
    pub subagents: Option<Rect>,
    pub context_usage: Option<Rect>,
}

#[allow(clippy::too_many_arguments)]
pub fn render_composer(
    frame: &mut Frame,
    area: Rect,
    composer: &Composer,
    active: bool,
    title: &str,
    agent: Option<&AgentSnapshot>,
    subagents: &[&AgentSnapshot],
    hover_target: Option<&ClickKind>,
    prompt_suggestion: Option<&str>,
    show_thinking_default: bool,
) -> ComposerControlsLayout {
    let (border_type, border_style, mut title_style) = if active {
        (
            crate::ui::focus::insert_border_type(),
            crate::ui::focus::insert_border_style(),
            crate::ui::focus::insert_title_style(),
        )
    } else {
        (
            crate::ui::focus::focus_border_type(false),
            crate::ui::focus::focus_border_style(false),
            crate::ui::focus::focus_title_style(false),
        )
    };
    if hover_target == Some(&ClickKind::Composer) {
        title_style = title_style.add_modifier(Modifier::UNDERLINED);
    }
    let mut block = Block::bordered()
        .border_type(border_type)
        .title(Span::styled(format!(" {title} "), title_style))
        .border_style(border_style);
    let controls_layout = if area.width > 4 && area.height >= 2 {
        let (left_line, right_line, layout) = composer_toolbar_line(
            agent,
            subagents,
            area.x + 1,
            area.y + area.height - 1,
            area.width.saturating_sub(2) as usize,
            hover_target,
            show_thinking_default,
        );
        block = block.title_bottom(left_line);
        if let Some(right_line) = right_line {
            block = block.title_bottom(right_line.right_aligned());
        }
        layout
    } else {
        ComposerControlsLayout::default()
    };
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return controls_layout;
    }

    let prefix_width = 2usize;
    let content_width = (inner.width as usize).saturating_sub(prefix_width).max(1);
    let text = composer.text();
    let cursor = composer.cursor().min(text.len());

    if text.is_empty()
        && let Some(suggestion) = prompt_suggestion
    {
        let ghost = prompt_suggestion_ghost(suggestion);
        let keycap = " [Tab]";
        let keycap_width = display_width(keycap);
        let line_prefix = Span::styled("› ", Style::default().fg(theme::active().dim));
        let mut spans = vec![line_prefix];
        if active {
            let cursor_budget = content_width;
            spans.push(cursor_span("", cursor_budget));
            let remaining = content_width.saturating_sub(1);
            if remaining > keycap_width + 2 {
                let ghost_text = clip_line(&ghost, 0, remaining - keycap_width);
                if !ghost_text.is_empty() {
                    spans.push(Span::styled(
                        ghost_text,
                        Style::default().fg(theme::active().dim),
                    ));
                    spans.push(Span::styled(
                        keycap.to_owned(),
                        Style::default()
                            .fg(theme::active().muted)
                            .add_modifier(Modifier::DIM),
                    ));
                }
            } else if remaining > 0 {
                let ghost_text = clip_line(&ghost, 0, remaining);
                spans.push(Span::styled(
                    ghost_text,
                    Style::default().fg(theme::active().dim),
                ));
            }
        } else if content_width > keycap_width + 2 {
            let ghost_text = clip_line(&ghost, 0, content_width - keycap_width);
            spans.push(Span::styled(
                ghost_text,
                Style::default().fg(theme::active().dim),
            ));
            spans.push(Span::styled(
                keycap.to_owned(),
                Style::default()
                    .fg(theme::active().dim)
                    .add_modifier(Modifier::DIM),
            ));
        } else {
            spans.push(Span::styled(
                clip_line(&ghost, 0, content_width),
                Style::default().fg(theme::active().dim),
            ));
        }
        frame.render_widget(Paragraph::new(vec![Line::from(spans)]), inner);
        return controls_layout;
    }

    let cursor_line = text[..cursor].matches('\n').count();
    let lines: Vec<&str> = text.split('\n').collect();
    let line_count = lines.len().max(1);
    let input_height = inner.height as usize;
    let start_line = if line_count > input_height {
        cursor_line
            .saturating_sub(input_height - 1)
            .min(line_count - input_height)
    } else {
        0
    };

    let mut rendered = Vec::new();
    for (line_index, line) in lines.iter().enumerate().skip(start_line).take(input_height) {
        let is_cursor_line = line_index == cursor_line;
        let line_prefix = Span::styled(
            if line_index == 0 { "› " } else { "  " },
            Style::default().fg(theme::active().dim),
        );
        if !active || !is_cursor_line {
            let mut spans = vec![line_prefix];
            let visible = clip_line(line, 0, content_width);
            spans.push(Span::styled(
                visible,
                Style::default().fg(theme::active().fg),
            ));
            rendered.push(Line::from(spans));
            continue;
        }

        let line_start = line_byte_offset(text, line_index);
        let cursor_col = cursor.saturating_sub(line_start).min(line.len());
        let before = &line[..cursor_col.min(line.len())];
        let after = &line[cursor_col.min(line.len())..];

        // Horizontal scroll so the cursor stays visible.
        let before_width = display_width(before);
        if before_width >= content_width {
            let mut drop_chars = 0;
            let mut dropped_width = 0;
            for ch in before.chars() {
                let w = char_width(ch);
                if before_width - dropped_width < content_width {
                    break;
                }
                dropped_width += w;
                drop_chars += ch.len_utf8();
            }
            let visible_before = &before[drop_chars..];
            let mut spans = vec![line_prefix];
            spans.push(Span::styled(
                visible_before.to_owned(),
                Style::default().fg(theme::active().fg),
            ));
            spans.push(cursor_span(
                after,
                content_width.saturating_sub(display_width(visible_before)),
            ));
            rendered.push(Line::from(spans));
        } else {
            let budget = content_width.saturating_sub(before_width).max(1);
            let mut spans = vec![line_prefix];
            spans.push(Span::styled(
                before.to_owned(),
                Style::default().fg(theme::active().fg),
            ));
            spans.push(cursor_span(after, budget));
            // Remaining budget after cursor char if any.
            if let Some(next_char) = after.chars().next() {
                let rest = &after[next_char.len_utf8()..];
                let used = char_width(next_char).max(1);
                if budget > used {
                    spans.push(Span::styled(
                        clip_line(rest, 0, budget - used),
                        Style::default().fg(theme::active().fg),
                    ));
                }
            }
            rendered.push(Line::from(spans));
        }
    }

    if rendered.is_empty() {
        rendered.push(Line::from(""));
    }
    frame.render_widget(Paragraph::new(rendered), inner);
    controls_layout
}

#[derive(Clone, Copy)]
enum ControlSlot {
    Model,
    Thinking,
    Mode,
    Subagents,
}

/// Shared label/color for the Subagents control on the unified Agent/Bot
/// Composer footer.
pub fn subagent_control_label(subagents: &[&AgentSnapshot]) -> Option<(String, Color)> {
    if subagents.is_empty() {
        return None;
    }
    let total = subagents.len();
    let running = subagents
        .iter()
        .filter(|agent| matches!(agent.status.as_str(), "running" | "initializing"))
        .count();
    let pending = subagents
        .iter()
        .any(|agent| agent.has_pending_permission() || agent.status == "needs_input");
    let label = if running > 0 {
        format!(" Subagents: {total} ({running} running) ▾ ")
    } else {
        format!(" Subagents: {total} ▾ ")
    };
    let color = if pending {
        theme::active().warning
    } else if running > 0 {
        theme::active().success
    } else {
        theme::active().accent
    };
    Some((label, color))
}

/// Minimum Composer inner border width required before showing the right-aligned
/// context window / session cost indicator. Below this width it is hidden so the
/// model/thinking/mode controls stay legible.
const MIN_CONTEXT_INDICATOR_BAR_WIDTH: usize = 40;

pub(crate) fn context_level_color(level: ContextWindowLevel) -> Color {
    match level {
        ContextWindowLevel::Critical => theme::active().danger,
        ContextWindowLevel::High => theme::active().warning,
        ContextWindowLevel::Normal => theme::active().muted,
    }
}

/// Build the compact right-side context indicator (`full` includes session cost
/// when available; `compact` drops cost to fit narrower widths).
fn context_usage_indicator(
    usage: &AgentUsage,
    available: usize,
    hovered: bool,
) -> Option<(Line<'static>, usize)> {
    let cost = usage.positive_cost_usd().map(crate::usage::format_usd_cost);
    let (full, compact, color) = if let Some(pct) = usage.context_window_percentage() {
        let glyph = crate::usage::percent_glyph(pct);
        let pct_rounded = pct.round() as u64;
        let color = context_level_color(
            usage
                .context_window_level()
                .unwrap_or(ContextWindowLevel::Normal),
        );
        let compact = format!(" {glyph} {pct_rounded}% ");
        let full = match cost {
            Some(cost) => format!(" {glyph} {pct_rounded}% · {cost} "),
            None => compact.clone(),
        };
        (full, compact, color)
    } else {
        let cost = cost?;
        let text = format!(" {cost} ");
        (text.clone(), text, theme::active().muted)
    };

    let chosen = if display_width(&full) <= available {
        full
    } else if display_width(&compact) <= available {
        compact
    } else {
        return None;
    };
    let width = display_width(&chosen);
    let mut style = Style::default().fg(color);
    if matches!(
        usage.context_window_level(),
        Some(ContextWindowLevel::High | ContextWindowLevel::Critical)
    ) {
        style = style.add_modifier(Modifier::BOLD);
    }
    if hovered {
        style = style.add_modifier(Modifier::UNDERLINED);
    }
    Some((Line::from(Span::styled(chosen, style)), width))
}

fn composer_toolbar_line(
    agent: Option<&AgentSnapshot>,
    subagents: &[&AgentSnapshot],
    start_x: u16,
    bottom_y: u16,
    max_width: usize,
    hover_target: Option<&ClickKind>,
    show_thinking_default: bool,
) -> (Line<'static>, Option<Line<'static>>, ComposerControlsLayout) {
    let mut layout = ComposerControlsLayout::default();
    let Some(agent) = agent else {
        return (
            Line::from(Span::styled(
                " No agent ",
                Style::default().fg(theme::active().dim),
            )),
            None,
            layout,
        );
    };

    let mut parts: Vec<(ControlSlot, String, Style)> = Vec::new();

    let model_label = match agent.model.as_deref() {
        Some(model) => format!(" {} · {} ▾ ", agent.provider, model),
        None => format!(" {} ▾ ", agent.provider),
    };
    parts.push((
        ControlSlot::Model,
        model_label,
        Style::default()
            .fg(theme::active().accent)
            .add_modifier(Modifier::BOLD),
    ));

    if let Some(thinking) = agent.thinking.as_deref() {
        parts.push((
            ControlSlot::Thinking,
            format!(" Thinking: {thinking} ▾ "),
            Style::default().fg(theme::active().warning),
        ));
    } else if show_thinking_default {
        parts.push((
            ControlSlot::Thinking,
            " Thinking: default ▾ ".to_owned(),
            Style::default().fg(theme::active().warning),
        ));
    }

    if let Some(mode) = agent.mode.as_deref() {
        parts.push((
            ControlSlot::Mode,
            format!(" Mode: {mode} ▾ "),
            Style::default().fg(theme::active().success),
        ));
    } else if !agent.available_modes.is_empty() {
        parts.push((
            ControlSlot::Mode,
            " Mode ▾ ".to_owned(),
            Style::default().fg(theme::active().success),
        ));
    }

    if let Some((label, color)) = subagent_control_label(subagents) {
        parts.push((ControlSlot::Subagents, label, Style::default().fg(color)));
    }

    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut used = 0usize;
    for (idx, (slot, text, style)) in parts.into_iter().enumerate() {
        let sep = if idx == 0 { 0 } else { 1 };
        let budget = max_width.saturating_sub(used + sep);
        if budget == 0 {
            break;
        }
        if sep > 0 {
            spans.push(Span::styled("─", Style::default().fg(theme::active().dim)));
            used += sep;
        }
        let clipped = if display_width(&text) > budget {
            crate::ui::sidebar::fit_text(&text, budget)
        } else {
            text
        };
        let w = display_width(&clipped);
        let rect = Rect::new(start_x + used as u16, bottom_y, w as u16, 1);
        match slot {
            ControlSlot::Model => layout.model = Some(rect),
            ControlSlot::Thinking => layout.thinking = Some(rect),
            ControlSlot::Mode => layout.mode = Some(rect),
            ControlSlot::Subagents => layout.subagents = Some(rect),
        }
        let hovered = matches!(
            (slot, hover_target),
            (ControlSlot::Model, Some(ClickKind::ComposerModel))
                | (ControlSlot::Thinking, Some(ClickKind::ComposerThinking))
                | (ControlSlot::Mode, Some(ClickKind::ComposerMode))
                | (ControlSlot::Subagents, Some(ClickKind::ComposerSubagents))
        );
        let style = if hovered {
            style.add_modifier(Modifier::UNDERLINED)
        } else {
            style
        };
        used += w;
        spans.push(Span::styled(clipped, style));
    }

    let right_line = if max_width >= MIN_CONTEXT_INDICATOR_BAR_WIDTH {
        let remaining = max_width.saturating_sub(used + 1);
        agent.last_usage.as_ref().and_then(|usage| {
            let hovered = hover_target == Some(&ClickKind::ComposerContextUsage);
            let (line, width) = context_usage_indicator(usage, remaining, hovered)?;
            layout.context_usage = Some(Rect::new(
                start_x + (max_width - width) as u16,
                bottom_y,
                width as u16,
                1,
            ));
            Some(line)
        })
    } else {
        None
    };

    (Line::from(spans), right_line, layout)
}

fn line_byte_offset(text: &str, line_index: usize) -> usize {
    if line_index == 0 {
        return 0;
    }
    let mut seen = 0;
    for (index, ch) in text.char_indices() {
        if ch == '\n' {
            seen += 1;
            if seen == line_index {
                return index + 1;
            }
        }
    }
    text.len()
}

/// Clamp a byte offset to a char boundary within `text`.
fn clamp_cursor(text: &str, cursor: usize) -> usize {
    let mut cursor = cursor.min(text.len());
    while cursor > 0 && !text.is_char_boundary(cursor) {
        cursor -= 1;
    }
    cursor
}

/// Render a single logical line of `text` with the cursor at byte offset
/// `cursor`, horizontally scrolled within `max_width` so the cursor stays
/// visible. The character under the cursor (or a space at end of line) is
/// painted as a block cursor. Shared by every Composer-backed input so cursor
/// movement updates the display wherever editing happens.
pub fn cursor_line_spans(
    text: &str,
    cursor: usize,
    max_width: usize,
    style: Style,
) -> Vec<Span<'static>> {
    let max_width = max_width.max(1);
    let cursor = clamp_cursor(text, cursor);
    let before = &text[..cursor];
    let after = &text[cursor..];
    let mut remaining_before = display_width(before);
    let mut drop_bytes = 0usize;
    for (index, ch) in before.char_indices() {
        if remaining_before < max_width {
            break;
        }
        remaining_before = remaining_before.saturating_sub(char_width(ch));
        drop_bytes = index + ch.len_utf8();
    }
    let visible_before = &before[drop_bytes..];
    let mut spans = Vec::new();
    if !visible_before.is_empty() {
        spans.push(Span::styled(visible_before.to_owned(), style));
    }
    let budget = max_width
        .saturating_sub(display_width(visible_before))
        .max(1);
    spans.push(cursor_span(after, budget));
    if let Some(next_char) = after.chars().next() {
        let rest = &after[next_char.len_utf8()..];
        let used = char_width(next_char).max(1);
        if budget > used {
            let tail = clip_line(rest, 0, budget - used);
            if !tail.is_empty() {
                spans.push(Span::styled(tail, style));
            }
        }
    }
    spans
}

fn cursor_span(after: &str, budget: usize) -> Span<'static> {
    let ch = after.chars().next();
    match ch {
        Some(ch) => {
            let text = ch.to_string();
            if char_width(ch) > budget {
                Span::styled(
                    " ",
                    Style::default()
                        .bg(theme::active().accent)
                        .fg(theme::active().on_accent)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                Span::styled(
                    text,
                    Style::default()
                        .bg(theme::active().accent)
                        .fg(theme::active().on_accent)
                        .add_modifier(Modifier::BOLD),
                )
            }
        }
        None => Span::styled(
            " ",
            Style::default()
                .bg(theme::active().accent)
                .fg(theme::active().on_accent)
                .add_modifier(Modifier::BOLD),
        ),
    }
}

fn clip_line(line: &str, start_col: usize, max_width: usize) -> String {
    let mut out = String::new();
    let mut col = 0usize;
    let mut skipped = 0usize;
    for ch in line.chars() {
        let w = char_width(ch);
        if skipped < start_col {
            skipped += w;
            continue;
        }
        if col + w > max_width {
            break;
        }
        out.push(ch);
        col += w;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cjk_backspace_and_cursor_movement() {
        let mut composer = Composer::default();
        for ch in "你好abc".chars() {
            composer.insert_char(ch);
        }
        assert_eq!(composer.text(), "你好abc");
        composer.backspace();
        composer.backspace();
        composer.backspace();
        assert_eq!(composer.text(), "你好");
        // Cursor is after 好 (6 bytes); one backspace removes the wide character atomically.
        composer.backspace();
        assert_eq!(composer.text(), "你");
        composer.move_left();
        assert_eq!(composer.cursor(), 0);
        composer.move_right();
        composer.insert_char('好');
        assert_eq!(composer.text(), "你好");
        composer.move_home();
        composer.delete();
        assert_eq!(composer.text(), "好");
    }

    #[test]
    fn movement_keys_cover_words_lines_and_document_edges() {
        fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
            KeyEvent::new(code, modifiers)
        }
        let mut composer = Composer::default();
        composer.set_text("hello world\n第二行 abc");
        let ctrl = KeyModifiers::CONTROL;
        let alt = KeyModifiers::ALT;

        // ←/→ 单字符；Ctrl+A / Ctrl+E 当前行首尾；Ctrl+B / Ctrl+F 单字符左/右（emacs/readline）。
        composer.apply_edit_key(&key(KeyCode::Left, KeyModifiers::NONE));
        assert_eq!(composer.cursor(), "hello world\n第二行 ab".len());
        composer.apply_edit_key(&key(KeyCode::Right, KeyModifiers::NONE));
        assert_eq!(composer.cursor(), composer.text().len());
        composer.apply_edit_key(&key(KeyCode::Char('a'), ctrl));
        assert_eq!(composer.cursor(), "hello world\n".len());
        composer.apply_edit_key(&key(KeyCode::Char('e'), ctrl));
        assert_eq!(composer.cursor(), composer.text().len());
        composer.apply_edit_key(&key(KeyCode::Char('b'), ctrl));
        assert_eq!(composer.cursor(), composer.text().len() - 1);
        composer.apply_edit_key(&key(KeyCode::Char('f'), ctrl));
        assert_eq!(composer.cursor(), composer.text().len());
        // 文末 Ctrl+F 无操作；文档开头 Ctrl+B 无操作；行首 Ctrl+B 可跨到上一行行尾。
        composer.apply_edit_key(&key(KeyCode::Char('f'), ctrl));
        assert_eq!(composer.cursor(), composer.text().len());
        composer.apply_edit_key(&key(KeyCode::Home, ctrl));
        composer.apply_edit_key(&key(KeyCode::Char('b'), ctrl));
        assert_eq!(composer.cursor(), 0);
        composer.apply_edit_key(&key(KeyCode::End, ctrl));
        composer.apply_edit_key(&key(KeyCode::Char('a'), ctrl));
        assert_eq!(composer.cursor(), "hello world\n".len());
        composer.apply_edit_key(&key(KeyCode::Char('b'), ctrl));
        assert_eq!(composer.cursor(), "hello world".len());
        composer.apply_edit_key(&key(KeyCode::End, ctrl));
        assert_eq!(composer.cursor(), composer.text().len());

        // Ctrl/Alt+左：按词后退；Ctrl/Alt+右：按词前进（Alt+B/F 同义）。
        composer.apply_edit_key(&key(KeyCode::Left, ctrl));
        assert_eq!(composer.cursor(), "hello world\n第二行 ".len());
        composer.apply_edit_key(&key(KeyCode::Char('b'), alt));
        assert_eq!(composer.cursor(), "hello world\n".len());
        composer.apply_edit_key(&key(KeyCode::Char('f'), alt));
        assert_eq!(composer.cursor(), "hello world\n第二行".len());
        composer.apply_edit_key(&key(KeyCode::Right, alt));
        assert_eq!(composer.cursor(), composer.text().len());

        // ↑/↓：跨行移动并保持显示列（宽字符按宽度算）。
        // 末尾列宽 10 → 上一行 "hello world" 同一列（字节 10）。
        composer.apply_edit_key(&key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(composer.cursor(), 10);
        composer.apply_edit_key(&key(KeyCode::End, KeyModifiers::NONE));
        assert_eq!(composer.cursor(), "hello world".len());
        composer.apply_edit_key(&key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(composer.cursor(), "hello world\n第二行 abc".len());
        composer.apply_edit_key(&key(KeyCode::Home, KeyModifiers::NONE));
        composer.apply_edit_key(&key(KeyCode::Right, KeyModifiers::NONE));
        composer.apply_edit_key(&key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(composer.cursor(), 2);
        composer.apply_edit_key(&key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(composer.cursor(), "hello world\n第".len());

        // Ctrl+Home / Ctrl+End：全文首尾。
        composer.apply_edit_key(&key(KeyCode::Home, ctrl));
        assert_eq!(composer.cursor(), 0);
        composer.apply_edit_key(&key(KeyCode::End, ctrl));
        assert_eq!(composer.cursor(), composer.text().len());
    }

    #[test]
    fn line_editing_keys_cover_kill_delete_and_backspace_boundaries() {
        fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
            KeyEvent::new(code, modifiers)
        }
        let ctrl = KeyModifiers::CONTROL;
        let mut composer = Composer::default();

        // Ctrl+K：删除光标到当前行尾（保留换行与后续行）。
        composer.set_text_and_cursor("alpha beta\ngamma delta\n", 5);
        assert!(composer.apply_edit_key(&key(KeyCode::Char('k'), ctrl)));
        assert_eq!(composer.text(), "alpha\ngamma delta\n");
        assert_eq!(composer.cursor(), 5);
        // 位于行尾时删除换行，与下一行合并。
        assert!(composer.apply_edit_key(&key(KeyCode::Char('k'), ctrl)));
        assert_eq!(composer.text(), "alphagamma delta\n");
        assert_eq!(composer.cursor(), 5);
        // 从中间删到行尾。
        composer.apply_edit_key(&key(KeyCode::Char('k'), ctrl));
        assert_eq!(composer.text(), "alpha\n");
        assert_eq!(composer.cursor(), 5);
        // 空行处删除换行；文末无操作。
        composer.apply_edit_key(&key(KeyCode::Char('k'), ctrl));
        assert_eq!(composer.text(), "alpha");
        assert_eq!(composer.cursor(), 5);
        composer.apply_edit_key(&key(KeyCode::Char('k'), ctrl));
        assert_eq!(composer.text(), "alpha");
        assert_eq!(composer.cursor(), 5);

        composer.set_text_and_cursor("a\n\nb", 2);
        composer.apply_edit_key(&key(KeyCode::Char('k'), ctrl));
        assert_eq!(composer.text(), "a\nb");
        assert_eq!(composer.cursor(), 2);

        let mut empty = Composer::default();
        assert!(empty.apply_edit_key(&key(KeyCode::Char('k'), ctrl)));
        assert_eq!(empty.text(), "");
        assert_eq!(empty.cursor(), 0);

        // Ctrl+D：删除光标处字符（宽字符整字删除），文末/空文本无操作。
        composer.set_text_and_cursor("你好abc", 0);
        assert!(composer.apply_edit_key(&key(KeyCode::Char('d'), ctrl)));
        assert_eq!(composer.text(), "好abc");
        assert_eq!(composer.cursor(), 0);
        composer.set_text_and_cursor("你", 3);
        composer.apply_edit_key(&key(KeyCode::Char('d'), ctrl));
        assert_eq!(composer.text(), "你");
        assert_eq!(composer.cursor(), 3);
        empty.apply_edit_key(&key(KeyCode::Char('d'), ctrl));
        assert_eq!(empty.text(), "");

        // Ctrl+H：删除光标前一个字符（Backspace）。
        composer.set_text_and_cursor("你好abc", 9);
        assert!(composer.apply_edit_key(&key(KeyCode::Char('h'), ctrl)));
        assert_eq!(composer.text(), "你好ab");
        assert_eq!(composer.cursor(), 8);
        composer.set_text_and_cursor("你好", 3);
        composer.apply_edit_key(&key(KeyCode::Char('h'), ctrl));
        assert_eq!(composer.text(), "好");
        assert_eq!(composer.cursor(), 0);
        composer.apply_edit_key(&key(KeyCode::Char('h'), ctrl));
        assert_eq!(composer.text(), "好");
        assert_eq!(composer.cursor(), 0);
    }

    #[test]
    fn cursor_line_spans_tracks_cursor_and_scrolls() {
        let style = Style::default().fg(Color::White);
        let render = |text: &str, cursor: usize, width: usize| -> String {
            cursor_line_spans(text, cursor, width, style)
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        };
        let text = "abc";
        assert_eq!(render(text, 3, 10), "abc ");
        assert_eq!(render(text, 2, 10), "abc");
        assert_eq!(render(text, 1, 10), "abc");
        // Cursor cell is the 2nd glyph when cursor is before 'c'.
        let spans = cursor_line_spans(text, 2, 10, style);
        assert_eq!(spans[1].content.as_ref(), "c");
        assert_eq!(spans[1].style.bg, Some(Color::Cyan));
        // Long lines scroll so the cursor stays visible.
        let long = "0123456789abcdef";
        let scrolled = render(long, 16, 8);
        assert_eq!(display_width(&scrolled), 8);
        assert_eq!(render(long, 4, 8), "01234567");
        // CJK cursor stays on a char boundary.
        let cjk = "你好abc";
        let spans = cursor_line_spans(cjk, "你".len(), 10, style);
        assert_eq!(spans[1].content.as_ref(), "好");
        assert_eq!(spans[1].style.bg, Some(Color::Cyan));
    }

    #[test]
    fn multiline_edit_and_width() {
        let mut composer = Composer::default();
        composer.set_text("第一行\nsecond");
        assert_eq!(display_width("第一行"), 6);
        composer.move_home();
        composer.insert_str(">> ");
        assert_eq!(composer.text(), "第一行\n>> second");
        composer.take();
        assert!(composer.is_empty());
    }
}
