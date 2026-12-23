//! Settings modal rendering skeleton. Worker A replaces this placeholder with
//! the full responsive double-column/stacked shell, nav, search, controls and
//! subviews while keeping `render_settings_modal` as the stable entry point.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::state::{AppState, Modal, ModalLayout};
use crate::ui::sidebar::fit_text;

fn centered_rect(area: Rect, max_width: u16, max_height: u16) -> Rect {
    let width = area
        .width
        .saturating_sub(4)
        .min(max_width)
        .max(10.min(area.width));
    let height = area
        .height
        .saturating_sub(4)
        .min(max_height)
        .max(6.min(area.height));
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width: width.min(area.width),
        height: height.min(area.height),
    }
}

/// Minimal placeholder Settings popup for Wave 0: bordered title, current
/// section hint, close hint, and optional local-save error. Opens/closes
/// cleanly so the entry hooks can be exercised end to end.
pub fn render_settings_modal(frame: &mut Frame, area: Rect, state: &mut AppState) -> ModalLayout {
    let modal_rect = centered_rect(area, 96, 30);
    frame.render_widget(Clear, modal_rect);
    let block = Block::bordered()
        .title(Span::styled(
            " 设置 ",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(modal_rect);
    frame.render_widget(block, modal_rect);
    if inner.width == 0 || inner.height == 0 {
        return ModalLayout {
            rect: modal_rect,
            ..Default::default()
        };
    }

    let mut lines = Vec::new();
    if let Some(Modal::Settings(modal)) = state.modal.as_ref() {
        lines.push(Line::from(vec![
            Span::styled("Settings", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
            Span::styled(
                format!("  ·  {}  ", crate::settings::SettingsSectionId::label(modal.section)),
                Style::default().fg(Color::Gray),
            ),
        ]));
    }
    lines.push(Line::from(Span::styled(
        "Wave 0 Foundation 占位弹窗 · 按 Esc 或 , 关闭",
        Style::default().fg(Color::DarkGray),
    )));
    if let Some(error) = state.settings_save_error.as_deref() {
        lines.push(Line::from(Span::styled(
            format!("! {error}"),
            Style::default().fg(Color::Red),
        )));
    }
    let width = inner.width as usize;
    let rendered: Vec<Line<'static>> = lines
        .into_iter()
        .map(|line| {
            let text: String = line
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect();
            let style = line
                .spans
                .first()
                .map(|span| span.style)
                .unwrap_or_default();
            Line::from(Span::styled(fit_text(&text, width), style))
        })
        .collect();
    frame.render_widget(Paragraph::new(rendered), inner);
    ModalLayout {
        rect: modal_rect,
        ..Default::default()
    }
}
