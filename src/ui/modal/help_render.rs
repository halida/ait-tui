use super::*;
use super::help::{HELP_KEY_WIDTH, HelpSection, help_left_sections, help_right_sections};

pub(super) fn char_width(ch: char) -> usize {
    unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0)
}

pub(super) fn wrap_text(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let chars: Vec<char> = paragraph.chars().collect();
        if chars.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut start = 0usize;
        while start < chars.len() {
            while start < chars.len() && chars[start] == ' ' {
                start += 1;
            }
            if start >= chars.len() {
                break;
            }
            let mut used = 0usize;
            let mut cursor = start;
            let mut last_space = None;
            while cursor < chars.len() {
                let w = char_width(chars[cursor]);
                if used + w > width && cursor > start {
                    break;
                }
                if chars[cursor] == ' ' {
                    last_space = Some(cursor);
                }
                used += w;
                cursor += 1;
                if used >= width {
                    break;
                }
            }
            let mut end = cursor;
            if cursor < chars.len()
                && let Some(space) = last_space
                && space > start
            {
                end = space;
            }
            if end <= start {
                end = (start + 1).min(chars.len());
            }
            let line: String = chars[start..end].iter().collect();
            lines.push(line.trim_end().to_owned());
            start = end;
            while start < chars.len() && chars[start] == ' ' {
                start += 1;
            }
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

pub(super) fn line_from_styled_cells(cells: &[(char, Style)]) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut current = String::new();
    let mut current_style: Option<Style> = None;
    for (ch, style) in cells {
        if current_style == Some(*style) {
            current.push(*ch);
        } else {
            if let Some(style) = current_style.take() {
                spans.push(Span::styled(std::mem::take(&mut current), style));
            }
            current_style = Some(*style);
            current.push(*ch);
        }
    }
    if let Some(style) = current_style {
        spans.push(Span::styled(current, style));
    }
    Line::from(spans)
}

pub(super) fn wrap_styled_spans(runs: &[(String, Style)], width: usize) -> Vec<Line<'static>> {
    if width == 0 {
        return Vec::new();
    }
    let cells: Vec<(char, Style)> = runs
        .iter()
        .flat_map(|(text, style)| text.chars().map(move |ch| (ch, *style)))
        .collect();
    if cells.is_empty() {
        return vec![Line::from("")];
    }
    let mut lines = Vec::new();
    let mut index = 0usize;
    while index < cells.len() {
        while index < cells.len() && cells[index].0 == ' ' {
            index += 1;
        }
        if index >= cells.len() {
            break;
        }
        let start = index;
        let mut used = 0usize;
        let mut last_space = None;
        let mut cursor = start;
        while cursor < cells.len() {
            let w = char_width(cells[cursor].0);
            if used + w > width && cursor > start {
                break;
            }
            if cells[cursor].0 == ' ' {
                last_space = Some(cursor);
            }
            used += w;
            cursor += 1;
            if used >= width {
                break;
            }
        }
        let mut end = cursor;
        if cursor < cells.len()
            && let Some(space) = last_space
            && space > start
        {
            end = space;
        }
        if end <= start {
            end = (start + 1).min(cells.len());
        }
        lines.push(line_from_styled_cells(&cells[start..end]));
        index = end;
        while index < cells.len() && cells[index].0 == ' ' {
            index += 1;
        }
    }
    if lines.is_empty() {
        lines.push(Line::from(""));
    }
    lines
}

pub(super) fn render_help_section(title: &str, width: usize) -> Vec<Line<'static>> {
    let style = Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD);
    wrap_text(&format!("▍{title}"), width)
        .into_iter()
        .map(|chunk| Line::from(Span::styled(chunk, style)))
        .collect()
}

pub(super) fn render_help_entry(key: &str, desc: &str, width: usize) -> Vec<Line<'static>> {
    let key_style = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let desc_style = Style::default().fg(Color::White);
    if width == 0 {
        return Vec::new();
    }
    let key_text = format!(" {key}");
    let key_w = display_width(&key_text);
    if width >= 28 && key_w + 8 <= width {
        let desired_indent = (HELP_KEY_WIDTH + 2).max(key_w + 1);
        let indent = desired_indent.min(width.saturating_sub(8));
        let indent = indent.max(key_w + 1).min(width.saturating_sub(1));
        let desc_width = width.saturating_sub(indent).max(1);
        let chunks = wrap_text(desc, desc_width);
        let mut lines = Vec::new();
        let pad = indent.saturating_sub(key_w);
        let prefix = format!("{key_text}{}", " ".repeat(pad));
        for (index, chunk) in chunks.into_iter().enumerate() {
            if index == 0 {
                lines.push(Line::from(vec![
                    Span::styled(prefix.clone(), key_style),
                    Span::styled(chunk, desc_style),
                ]));
            } else {
                lines.push(Line::from(vec![
                    Span::raw(" ".repeat(indent)),
                    Span::styled(chunk, desc_style),
                ]));
            }
        }
        lines
    } else {
        let mut lines = Vec::new();
        for chunk in wrap_text(&key_text, width) {
            lines.push(Line::from(Span::styled(chunk, key_style)));
        }
        let desc_width = width.saturating_sub(2).max(1);
        for chunk in wrap_text(desc, desc_width) {
            let mut spans = Vec::new();
            if width > 2 {
                spans.push(Span::raw("  "));
            }
            spans.push(Span::styled(chunk, desc_style));
            lines.push(Line::from(spans));
        }
        lines
    }
}

pub(super) fn render_help_sections(sections: &[HelpSection], width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for section in sections {
        lines.extend(render_help_section(section.title, width));
        for (key, desc) in section.entries {
            lines.extend(render_help_entry(key, desc, width));
        }
    }
    lines
}

pub(super) fn help_status_spans(items: &[(&str, &str, &str, Color)]) -> Vec<(String, Style)> {
    let mut runs = Vec::new();
    for (index, (name, symbol, description, color)) in items.iter().enumerate() {
        if index > 0 {
            runs.push(("  ".to_owned(), Style::default()));
        }
        runs.push((
            format!("{symbol} {name} {description}"),
            Style::default().fg(*color),
        ));
    }
    runs
}

pub(super) fn help_color_legend(width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut first = vec![(
        "▍颜色图例  ".to_owned(),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )];
    first.extend(help_status_spans(&AGENT_STATUS_LEGEND[0..3]));
    lines.extend(wrap_styled_spans(&first, width));
    let second = help_status_spans(&AGENT_STATUS_LEGEND[3..6]);
    lines.extend(wrap_styled_spans(&second, width));
    let third = vec![
        (
            " 选中 Tab：青底黑字 ".to_owned(),
            Style::default()
                .bg(Color::Cyan)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        ),
        ("  ".to_owned(), Style::default()),
        (
            " 未选中 Tab：深色底 + 状态色 ".to_owned(),
            Style::default().bg(Color::Rgb(36, 40, 59)).fg(Color::White),
        ),
    ];
    lines.extend(wrap_styled_spans(&third, width));
    lines
}

pub(super) fn render_help(
    frame: &mut Frame,
    area: Rect,
    scroll: &mut u16,
    page_rows: &mut u16,
) -> ModalLayout {
    let left_sections = help_left_sections();
    let right_sections = help_right_sections();
    let raw_content_rows = left_sections
        .iter()
        .map(|section| 1 + section.entries.len())
        .sum::<usize>()
        .max(
            right_sections
                .iter()
                .map(|section| 1 + section.entries.len())
                .sum::<usize>(),
        )
        + 3;
    let rect = help_rect(area, raw_content_rows);
    frame.render_widget(Clear, rect);
    let mut block = Block::bordered()
        .title(Span::styled(
            " Help — 快捷键与颜色图例（按界面位置分组） ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(rect);
    if inner.width == 0 || inner.height == 0 {
        frame.render_widget(block, rect);
        return ModalLayout {
            rect,
            ..Default::default()
        };
    }
    let inner_width = inner.width as usize;
    let inner_height = inner.height as usize;
    let legend_rows = help_color_legend(inner_width);
    let pin_legend = inner_height >= legend_rows.len() + 4;
    let body_height = if pin_legend {
        inner_height.saturating_sub(legend_rows.len())
    } else {
        inner_height
    };
    *page_rows = body_height.clamp(1, PAGE_SCROLL_LINES) as u16;
    let two_columns = inner_width >= 96;
    let rendered_left;
    let rendered_right;
    let combined;
    let (left_lines, right_lines, flow_lines, max_content_rows) = if two_columns {
        let col_width = inner_width.saturating_sub(3) / 2;
        let right_width = inner_width.saturating_sub(col_width + 3).max(1);
        rendered_left = render_help_sections(left_sections, col_width.max(1));
        let mut right = render_help_sections(right_sections, right_width);
        if !pin_legend {
            right.extend(legend_rows.iter().cloned());
        }
        rendered_right = right;
        let max_rows = rendered_left.len().max(rendered_right.len());
        (
            Some(rendered_left.as_slice()),
            Some(rendered_right.as_slice()),
            None,
            max_rows,
        )
    } else {
        let mut all = render_help_sections(left_sections, inner_width);
        all.extend(render_help_sections(right_sections, inner_width));
        if !pin_legend {
            all.extend(legend_rows.iter().cloned());
        }
        combined = all;
        (None, None, Some(combined.as_slice()), combined.len())
    };
    let max_scroll = max_content_rows.saturating_sub(body_height);
    let offset = (*scroll as usize).min(max_scroll);
    *scroll = offset as u16;

    let visible_count = body_height.min(max_content_rows.saturating_sub(offset));
    let page_label = if max_content_rows == 0 {
        "0/0".to_owned()
    } else if max_scroll == 0 {
        format!("{max_content_rows}/{max_content_rows}")
    } else {
        format!("{}-{}/{}", offset + 1, offset + visible_count, max_content_rows)
    };
    let full_footer = format!(
        " {page_label} · j/k ↑↓ PgUp/PgDn g/G 滚动 · Esc / ? / q / Enter 关闭 "
    );
    let compact_footer = format!(" {page_label} · PgUp/PgDn · Esc 关闭 ");
    let tiny_footer = format!(" {page_label} ");
    let footer = if display_width(&full_footer) <= rect.width as usize {
        full_footer
    } else if display_width(&compact_footer) <= rect.width as usize {
        compact_footer
    } else {
        tiny_footer
    };
    block = block.title_bottom(
        Line::from(Span::styled(footer, Style::default().fg(Color::DarkGray))).right_aligned(),
    );
    frame.render_widget(block, rect);

    if two_columns {
        let col_width = inner_width.saturating_sub(3) / 2;
        let left_area = Rect {
            x: inner.x,
            y: inner.y,
            width: col_width as u16,
            height: body_height as u16,
        };
        let right_area = Rect {
            x: inner.x + col_width as u16 + 3,
            y: inner.y,
            width: inner_width.saturating_sub(col_width + 3) as u16,
            height: body_height as u16,
        };
        let left_visible: Vec<Line<'static>> = left_lines
            .unwrap_or(&[])
            .iter()
            .skip(offset)
            .take(body_height)
            .cloned()
            .collect();
        let right_visible: Vec<Line<'static>> = right_lines
            .unwrap_or(&[])
            .iter()
            .skip(offset)
            .take(body_height)
            .cloned()
            .collect();
        frame.render_widget(Paragraph::new(left_visible), left_area);
        frame.render_widget(Paragraph::new(right_visible), right_area);
    } else {
        let visible: Vec<Line<'static>> = flow_lines
            .unwrap_or(&[])
            .iter()
            .skip(offset)
            .take(body_height)
            .cloned()
            .collect();
        frame.render_widget(Paragraph::new(visible), inner);
    }
    if pin_legend {
        let legend_area = Rect {
            x: inner.x,
            y: inner.y + body_height as u16,
            width: inner.width,
            height: legend_rows.len() as u16,
        };
        frame.render_widget(Paragraph::new(legend_rows), legend_area);
    }
    ModalLayout {
        rect,
        ..Default::default()
    }
}

pub(super) fn help_rect(area: Rect, content_rows: usize) -> Rect {
    let width = area
        .width
        .saturating_sub(2)
        .max(10.min(area.width))
        .min(area.width);
    let want_height = (content_rows as u16).saturating_add(2);
    let height = want_height
        .min(area.height)
        .max(6.min(area.height))
        .min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

