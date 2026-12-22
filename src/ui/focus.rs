//! Shared focus-frame styling for every focusable pane.
//!
//! Focused panes use a thick bright-cyan frame with an inverted title badge so
//! the active pane stands out at a glance. Unfocused panes keep a thin plain
//! frame in dark gray with a muted title. The Insert Composer uses a distinct
//! green frame so navigation focus and text-input focus never look the same.

use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::BorderType;

pub fn focus_border_type(focused: bool) -> BorderType {
    if focused {
        BorderType::Thick
    } else {
        BorderType::Plain
    }
}

pub fn focus_border_style(focused: bool) -> Style {
    if focused {
        Style::default()
            .fg(Color::LightCyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    }
}

pub fn focus_title_style(focused: bool) -> Style {
    if focused {
        Style::default()
            .bg(Color::Cyan)
            .fg(Color::Black)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    }
}

/// Border style for the Composer while Insert mode is active.
pub fn insert_border_style() -> Style {
    Style::default()
        .fg(Color::LightGreen)
        .add_modifier(Modifier::BOLD)
}

/// Title style for the Composer while Insert mode is active.
pub fn insert_title_style() -> Style {
    Style::default()
        .bg(Color::Green)
        .fg(Color::Black)
        .add_modifier(Modifier::BOLD)
}

/// Border type for the Composer while Insert mode is active.
pub fn insert_border_type() -> BorderType {
    BorderType::Thick
}
