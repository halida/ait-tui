//! Shared focus-frame styling for every focusable pane.
//!
//! Focused panes use a thick bright-cyan frame with an inverted title badge so
//! the active pane stands out at a glance. Unfocused panes keep a thin plain
//! frame in dark gray with a muted title. The Insert Composer uses a distinct
//! green frame so navigation focus and text-input focus never look the same.

use ratatui::style::{Modifier, Style};
use ratatui::widgets::BorderType;

use crate::ui::theme;

pub fn focus_border_type(focused: bool) -> BorderType {
    if focused {
        BorderType::Thick
    } else {
        BorderType::Plain
    }
}

pub fn focus_border_style(focused: bool) -> Style {
    let theme = theme::active();
    if focused {
        Style::default()
            .fg(theme.focus_border)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.dim)
    }
}

pub fn focus_title_style(focused: bool) -> Style {
    let theme = theme::active();
    if focused {
        Style::default()
            .bg(theme.focus_title_bg)
            .fg(theme.focus_title_fg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.muted)
    }
}

/// Border style for the Composer while Insert mode is active.
pub fn insert_border_style() -> Style {
    Style::default()
        .fg(theme::active().insert_border)
        .add_modifier(Modifier::BOLD)
}

/// Title style for the Composer while Insert mode is active.
pub fn insert_title_style() -> Style {
    let theme = theme::active();
    Style::default()
        .bg(theme.insert_title_bg)
        .fg(theme.insert_title_fg)
        .add_modifier(Modifier::BOLD)
}

/// Border type for the Composer while Insert mode is active.
pub fn insert_border_type() -> BorderType {
    BorderType::Thick
}
