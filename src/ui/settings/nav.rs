//! Left navigation pane (wide layout) and narrow nav page: section groups,
//! optional host group + host picker, selection marker and click hit zones.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use crate::settings::SettingsSectionId;
use crate::state::SettingsModal;
use crate::state::{AppState, ClickKind, HitLayer};
use crate::ui::apply_line_hover_bg;
use crate::ui::focus::{focus_border_style, focus_border_type, focus_title_style};
use crate::ui::sidebar::fit_text;

use super::SettingsCatalog;
use crate::ui::theme;

struct NavLine {
    line: Line<'static>,
    section: Option<(usize, SettingsSectionId)>,
    host_picker: bool,
}

pub(super) fn render_nav_pane(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
    modal: &mut SettingsModal,
    catalog: &SettingsCatalog,
    focused: bool,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let has_host = catalog.sections.iter().any(|section| section.is_host());
    let inner_width = area.width.saturating_sub(2) as usize;
    let mut entries: Vec<NavLine> = Vec::new();

    if has_host {
        entries.push(NavLine {
            line: Line::from(Span::styled(
                "应用",
                Style::default()
                    .fg(theme::active().warning)
                    .add_modifier(Modifier::BOLD),
            )),
            section: None,
            host_picker: false,
        });
    }

    for (index, section) in catalog.sections.iter().copied().enumerate() {
        if section.is_host() {
            continue;
        }
        entries.push(nav_section_line(index, section, modal, state, inner_width));
    }

    let host_sections: Vec<(usize, SettingsSectionId)> = catalog
        .sections
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, section)| section.is_host())
        .collect();
    if !host_sections.is_empty() {
        entries.push(NavLine {
            line: Line::from(Span::styled(
                "────────────",
                Style::default().fg(theme::active().dim),
            )),
            section: None,
            host_picker: false,
        });
        entries.push(NavLine {
            line: Line::from(Span::styled(
                "主机",
                Style::default()
                    .fg(theme::active().warning)
                    .add_modifier(Modifier::BOLD),
            )),
            section: None,
            host_picker: false,
        });
        let host_label = state
            .hosts
            .first()
            .map(|host| match host.version.as_deref() {
                Some(version) if !version.is_empty() => {
                    format!("{} (v{})", host.label, version)
                }
                _ => host.label.clone(),
            })
            .unwrap_or_else(|| "Local".to_owned());
        let picker_text = format!("[◈ {host_label} ▾]");
        let picker_hovered = state.is_hovered(&ClickKind::SettingsHostPicker);
        let mut picker_line = Line::from(Span::styled(
            fit_text(&picker_text, area.width.saturating_sub(4) as usize),
            Style::default()
                .fg(theme::active().accent)
                .add_modifier(Modifier::BOLD),
        ));
        if picker_hovered {
            apply_line_hover_bg(
                &mut picker_line,
                area.width.saturating_sub(2) as usize,
                false,
            );
        }
        entries.push(NavLine {
            line: picker_line,
            section: None,
            host_picker: true,
        });
        for (index, section) in host_sections {
            entries.push(nav_section_line(index, section, modal, state, inner_width));
        }
    }

    // Position selection marker / scroll.
    let selected_line = entries
        .iter()
        .position(|entry| {
            entry
                .section
                .is_some_and(|(_, section)| section == modal.section)
        })
        .unwrap_or(0);
    let title = if has_host { " 设置 " } else { " 应用 " };
    let block = Block::bordered()
        .border_type(focus_border_type(focused))
        .border_style(focus_border_style(focused))
        .title(Span::styled(title, focus_title_style(focused)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let visible_height = inner.height as usize;
    modal.nav_page_rows = visible_height.max(1);
    let max_scroll = entries.len().saturating_sub(visible_height);
    let mut scroll = (modal.nav_scroll as usize).min(max_scroll);
    if selected_line < scroll {
        scroll = selected_line;
    } else if selected_line >= scroll + visible_height {
        scroll = selected_line + 1 - visible_height;
    }
    scroll = scroll.min(max_scroll);
    modal.nav_scroll = scroll as u16;

    let end = (scroll + visible_height).min(entries.len());
    let mut hit_rows: Vec<(Rect, ClickKind)> = Vec::new();
    let visible: Vec<Line<'static>> = entries
        .iter()
        .enumerate()
        .skip(scroll)
        .take(end.saturating_sub(scroll))
        .map(|(line_index, entry)| {
            let y = inner.y + (line_index - scroll) as u16;
            let row_rect = Rect::new(inner.x, y, inner.width, 1);
            if let Some((_, section)) = entry.section {
                hit_rows.push((row_rect, ClickKind::SettingsNavSection(section)));
            } else if entry.host_picker {
                hit_rows.push((row_rect, ClickKind::SettingsHostPicker));
            }
            entry.line.clone()
        })
        .collect();
    frame.render_widget(Paragraph::new(visible), inner);
    for (rect, kind) in hit_rows {
        state.layout.hit_map.push(HitLayer::Modal, rect, kind);
    }
}

fn nav_section_line(
    index: usize,
    section: SettingsSectionId,
    modal: &SettingsModal,
    state: &AppState,
    width: usize,
) -> NavLine {
    let selected = section == modal.section;
    let hovered = state.is_hovered(&ClickKind::SettingsNavSection(section));
    let marker = if selected { "▶ " } else { "  " };
    let marker_style = if selected {
        Style::default()
            .fg(theme::active().accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::active().dim)
    };
    let label_style = if selected {
        Style::default()
            .fg(theme::active().fg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::active().muted)
    };
    let mut line = Line::from(vec![
        Span::styled(marker.to_owned(), marker_style),
        Span::styled(section.label().to_owned(), label_style),
    ]);
    if selected || hovered {
        apply_line_hover_bg(&mut line, width, false);
    }
    NavLine {
        line,
        section: Some((index, section)),
        host_picker: false,
    }
}
