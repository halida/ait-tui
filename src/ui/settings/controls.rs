//! Declarative settings-row rendering helpers shared by the wide detail pane,
//! the narrow detail page and the flat search result list.
//!
//! Every `SettingControl` variant is rendered purely from the `SettingRowSpec`
//! contract; the shell never inspects concrete setting ids or behavior-owned
//! data.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

use crate::settings::{SelectOption, SettingControl, SettingRowSpec};
use crate::state::{SettingsModal, SettingsSubView};
use crate::ui::composer::{cursor_line_spans, display_width};
use crate::ui::sidebar::fit_text;
use crate::ui::theme;
use crate::ui::{apply_line_hover_bg, apply_selected_line};

pub(super) struct RowLines {
    pub lines: Vec<Line<'static>>,
    /// Indices into `lines` that should register `ClickKind::SettingsRetry`.
    pub retry_lines: Vec<usize>,
}

/// Case-insensitive option filter used by the SelectOverlay input engine and
/// renderer. Indices point into the original options vector.
pub(crate) fn filtered_option_indices(options: &[SelectOption], filter: &str) -> Vec<usize> {
    let needle = filter.trim().to_lowercase();
    if needle.is_empty() {
        return (0..options.len()).collect();
    }
    options
        .iter()
        .enumerate()
        .filter(|(_, option)| {
            option.id.to_lowercase().contains(&needle)
                || option.label.to_lowercase().contains(&needle)
        })
        .map(|(index, _)| index)
        .collect()
}

/// Rows that can hold selection in the detail pane. Read-only rows are
/// rendered and searchable but skipped by vertical navigation.
pub(crate) fn selectable_indices(rows: &[SettingRowSpec]) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| !matches!(row.control, SettingControl::ReadOnly { .. }))
        .map(|(index, _)| index)
        .collect()
}

fn char_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(0)
}

pub(super) fn wrap_text(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        let mut used = 0usize;
        for ch in paragraph.chars() {
            let width_ch = char_width(ch);
            if used + width_ch > width && !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                used = 0;
            }
            current.push(ch);
            used += width_ch;
        }
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn control_text(row: &SettingRowSpec) -> Option<(String, Color, bool)> {
    // Returns (text, color, bold).
    match &row.control {
        SettingControl::Switch { value } => Some((
            if *value {
                "[✓] 开启".to_owned()
            } else {
                "[ ] 关闭".to_owned()
            },
            if *value {
                theme::active().success
            } else {
                theme::active().dim
            },
            *value,
        )),
        SettingControl::Select {
            value_id: _,
            value_label,
            options,
        } => {
            if options.len() > 3 {
                Some((
                    format!("[ {value_label} ▾ ]"),
                    theme::active().accent,
                    false,
                ))
            } else if options.len() > 1 {
                Some((format!("◀ {value_label} ▶"), theme::active().accent, false))
            } else {
                Some((value_label.clone(), theme::active().muted, false))
            }
        }
        SettingControl::Text {
            value, placeholder, ..
        } => {
            let shown = if value.trim().is_empty() {
                if placeholder.is_empty() {
                    "(空)".to_owned()
                } else {
                    placeholder.clone()
                }
            } else {
                value.clone()
            };
            Some((
                format!("[ {shown} ]"),
                if value.trim().is_empty() {
                    theme::active().dim
                } else {
                    theme::active().fg
                },
                false,
            ))
        }
        SettingControl::MultilineText { summary, .. } => {
            let shown = if summary.trim().is_empty() {
                "(空)".to_owned()
            } else {
                summary.clone()
            };
            Some((
                format!("{shown}  [Enter 编辑]"),
                theme::active().accent,
                false,
            ))
        }
        SettingControl::Action {
            button_label,
            destructive,
        } => Some((
            format!("[ {button_label} ]"),
            if *destructive {
                theme::active().danger
            } else {
                theme::active().accent
            },
            true,
        )),
        SettingControl::ReadOnly { .. } => None,
    }
}

fn status_suffix(row: &SettingRowSpec) -> String {
    if row.saving {
        "  保存中…".to_owned()
    } else {
        String::new()
    }
}

/// Style one row into one or more terminal lines (title + control, wrapped
/// description/value, preview, saving/error status).
pub(super) fn build_row_lines(
    row: &SettingRowSpec,
    modal: &SettingsModal,
    width: usize,
    selected: bool,
    hovered: bool,
) -> RowLines {
    let width = width.max(4);
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut retry_lines = Vec::new();
    let disabled = !row.enabled;
    let inline_edit = match &modal.subview {
        SettingsSubView::InlineTextEdit { item_id, input, .. } if *item_id == row.id => Some(input),
        _ => None,
    };

    let prefix = if selected { "❯ " } else { "  " };
    let prefix_style = if selected && !disabled {
        Style::default()
            .fg(theme::active().accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::active().dim)
    };
    let title_style = if disabled {
        Style::default().fg(theme::active().dim)
    } else if selected {
        Style::default()
            .fg(theme::active().fg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::active().fg)
    };

    if let Some(input) = inline_edit {
        lines.push(Line::from(vec![
            Span::styled(prefix.to_owned(), prefix_style),
            Span::styled(fit_text(&row.title, width.saturating_sub(2)), title_style),
        ]));
        let input_prefix = "    > ";
        let budget = width.saturating_sub(display_width(input_prefix)).max(1);
        let mut spans = vec![Span::styled(
            input_prefix.to_owned(),
            Style::default()
                .fg(theme::active().accent)
                .add_modifier(Modifier::BOLD),
        )];
        spans.extend(cursor_line_spans(
            input.text(),
            input.cursor(),
            budget,
            Style::default().fg(theme::active().fg),
        ));
        lines.push(Line::from(spans));
        lines.push(Line::from(Span::styled(
            fit_text("    Enter 保存 · Esc 取消", width),
            Style::default().fg(theme::active().accent),
        )));
        if let SettingControl::Text {
            preview: Some(preview),
            ..
        } = &row.control
            && !preview.trim().is_empty()
        {
            for wrapped in wrap_text(&format!("当前：{preview}"), width.saturating_sub(4)) {
                lines.push(Line::from(Span::styled(
                    format!("    {wrapped}"),
                    Style::default().fg(theme::active().dim),
                )));
            }
        }
        if let Some(first) = lines.first_mut() {
            if selected {
                apply_selected_line(first, width);
            } else if hovered {
                apply_line_hover_bg(first, width, false);
            }
        }
        return RowLines { lines, retry_lines };
    }

    let mut control = control_text(row);
    if let Some((text, color, bold)) = control.as_mut() {
        if disabled {
            *color = theme::active().dim;
        }
        let suffix = status_suffix(row);
        if !suffix.is_empty() {
            text.push_str(&suffix);
        }
        let full_control = format!("{text}   ");
        let control_w = display_width(&full_control);
        let prefix_w = display_width(prefix);
        let title_budget = width.saturating_sub(prefix_w + control_w + 1);
        if title_budget >= 6 && row.title.chars().map(char_width).sum::<usize>() <= title_budget {
            let title_w = row.title.chars().map(char_width).sum::<usize>();
            let pad = width.saturating_sub(prefix_w + title_w + control_w);
            let spans = vec![
                Span::styled(prefix.to_owned(), prefix_style),
                Span::styled(row.title.clone(), title_style),
                Span::raw(" ".repeat(pad)),
                Span::styled(
                    fit_text(text, control_w.saturating_sub(3).max(1)),
                    Style::default().fg(*color).add_modifier(if *bold {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
                ),
            ];
            let mut line = Line::from(spans);
            if selected {
                apply_selected_line(&mut line, width);
            } else if hovered {
                apply_line_hover_bg(&mut line, width, false);
            }
            lines.push(line);
        } else {
            let mut title_line = Line::from(vec![
                Span::styled(prefix.to_owned(), prefix_style),
                Span::styled(
                    fit_text(&row.title, width.saturating_sub(prefix_w)),
                    title_style,
                ),
            ]);
            if selected {
                apply_selected_line(&mut title_line, width);
            } else if hovered {
                apply_line_hover_bg(&mut title_line, width, false);
            }
            lines.push(title_line);
            lines.push(Line::from(Span::styled(
                fit_text(&format!("    {text}"), width),
                Style::default().fg(*color).add_modifier(if *bold {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
            )));
        }
    } else {
        // Read-only rows: title line followed by wrapped value text.
        let mut title_line = Line::from(vec![
            Span::styled(prefix.to_owned(), prefix_style),
            Span::styled(
                fit_text(&row.title, width.saturating_sub(display_width(prefix))),
                title_style,
            ),
        ]);
        if selected {
            apply_selected_line(&mut title_line, width);
        } else if hovered {
            apply_line_hover_bg(&mut title_line, width, false);
        }
        lines.push(title_line);
        if let SettingControl::ReadOnly { value } = &row.control
            && !value.trim().is_empty()
        {
            for wrapped in wrap_text(value, width.saturating_sub(4)) {
                lines.push(Line::from(Span::styled(
                    format!("    {wrapped}"),
                    Style::default().fg(if disabled {
                        theme::active().dim
                    } else {
                        theme::active().muted
                    }),
                )));
            }
        }
    }

    // Secondary preview line for text settings (resolved editor command etc.).
    if let SettingControl::Text {
        preview: Some(preview),
        ..
    } = &row.control
        && !preview.trim().is_empty()
    {
        for wrapped in wrap_text(&format!("当前：{preview}"), width.saturating_sub(4)) {
            lines.push(Line::from(Span::styled(
                format!("    {wrapped}"),
                Style::default().fg(theme::active().dim),
            )));
        }
    }

    if let Some(description) = row.description.as_deref()
        && !description.trim().is_empty()
    {
        for wrapped in wrap_text(description, width.saturating_sub(4)) {
            lines.push(Line::from(Span::styled(
                format!("    {wrapped}"),
                Style::default().fg(theme::active().dim),
            )));
        }
    }

    if row.saving {
        lines.push(Line::from(Span::styled(
            fit_text("    保存中…", width),
            Style::default()
                .fg(theme::active().warning)
                .add_modifier(Modifier::BOLD),
        )));
    }

    if let Some(error) = row.error.as_deref()
        && !error.trim().is_empty()
    {
        let retry_index = lines.len();
        lines.push(Line::from(Span::styled(
            fit_text(&format!("    ! {error}  [r 重试]"), width),
            Style::default().fg(theme::active().danger),
        )));
        retry_lines.push(retry_index);
    }

    RowLines { lines, retry_lines }
}

/// Compact one-line search result: `[分组] 标题 · 控件摘要`.
pub(super) fn build_search_result_line(
    row: &SettingRowSpec,
    width: usize,
    selected: bool,
    hovered: bool,
) -> Line<'static> {
    let width = width.max(4);
    let prefix = if selected { "❯ " } else { "  " };
    let prefix_style = if selected {
        Style::default()
            .fg(theme::active().accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::active().dim)
    };
    let label = format!("[{}] ", row.section.label());
    let title_style = if row.enabled {
        Style::default()
            .fg(theme::active().fg)
            .add_modifier(if selected {
                Modifier::BOLD
            } else {
                Modifier::empty()
            })
    } else {
        Style::default().fg(theme::active().dim)
    };
    let summary = control_text(row)
        .map(|(text, _, _)| text)
        .unwrap_or_else(|| {
            if let SettingControl::ReadOnly { value } = &row.control {
                value.clone()
            } else {
                String::new()
            }
        });
    let suffix = status_suffix(row);
    let mut spans = vec![
        Span::styled(prefix.to_owned(), prefix_style),
        Span::styled(label.clone(), Style::default().fg(theme::active().warning)),
    ];
    let used = display_width(prefix) + display_width(&label);
    let summary_part = if summary.is_empty() {
        suffix
    } else if suffix.is_empty() {
        format!(" · {summary}")
    } else {
        format!(" · {summary}{suffix}")
    };
    let summary_budget = width.saturating_sub(used + 10);
    let (title_budget, show_summary) = if summary_part.is_empty() || summary_budget < 6 {
        (width.saturating_sub(used), false)
    } else {
        (
            width.saturating_sub(used + summary_budget.min(display_width(&summary_part)) + 1),
            true,
        )
    };
    spans.push(Span::styled(
        fit_text(&row.title, title_budget.max(1)),
        title_style,
    ));
    if show_summary {
        let title_w = display_width(&fit_text(&row.title, title_budget.max(1)));
        let remaining = width.saturating_sub(used + title_w);
        let fitted_summary = fit_text(&summary_part, remaining);
        let pad = remaining.saturating_sub(display_width(&fitted_summary));
        if pad > 0 {
            spans.push(Span::raw(" ".repeat(pad)));
        }
        spans.push(Span::styled(
            fitted_summary,
            Style::default().fg(theme::active().dim),
        ));
    }
    let mut line = Line::from(spans);
    if selected {
        apply_selected_line(&mut line, width);
    } else if hovered {
        apply_line_hover_bg(&mut line, width, false);
    }
    line
}
