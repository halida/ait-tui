use std::collections::HashSet;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::client::protocol::AgentSnapshot;
use crate::state::AppState;

fn char_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(0)
}

pub fn fit_text(text: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    if text.chars().map(char_width).sum::<usize>() <= max_width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut width = 0usize;
    for ch in text.chars() {
        let w = char_width(ch);
        if width + w + 1 > max_width {
            break;
        }
        out.push(ch);
        width += w;
    }
    out.push('…');
    out
}

pub fn status_symbol(agent: &AgentSnapshot) -> (&'static str, Color) {
    if agent.has_pending_permission() {
        return ("!", Color::Yellow);
    }
    match agent.status.as_str() {
        "running" => ("●", Color::Green),
        "idle" => ("○", Color::Gray),
        "error" => ("✕", Color::Red),
        "initializing" => ("◌", Color::Yellow),
        "closed" => ("·", Color::DarkGray),
        _ => ("○", Color::Gray),
    }
}

pub fn render_sidebar(frame: &mut Frame, area: Rect, state: &AppState) {
    let block = Block::bordered()
        .title(Span::styled(
            " Workspaces / Agents ",
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::DarkGray));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let width = inner.width as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut selected_line: Option<usize> = None;
    let mut seen: HashSet<String> = HashSet::new();

    for workspace in &state.workspaces {
        let title = workspace.display_name();
        lines.push(Line::from(Span::styled(
            fit_text(&format!("▼ {title}"), width),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )));
        for agent in &state.agents {
            if agent.workspace_id.as_deref() != Some(workspace.id.as_str()) {
                continue;
            }
            if !seen.insert(agent.id.clone()) {
                continue;
            }
            let line_index = lines.len();
            if state.selected_agent.as_deref() == Some(agent.id.as_str()) {
                selected_line = Some(line_index);
            }
            lines.push(agent_line(
                agent,
                width,
                state.selected_agent.as_deref() == Some(agent.id.as_str()),
            ));
        }
    }

    let leftovers: Vec<&AgentSnapshot> = state
        .agents
        .iter()
        .filter(|agent| !seen.contains(&agent.id))
        .collect();
    if !leftovers.is_empty() {
        let title = if state.workspaces.is_empty() {
            "▼ Agents"
        } else {
            "▼ Other"
        };
        lines.push(Line::from(Span::styled(
            fit_text(title, width),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )));
        for agent in leftovers {
            let line_index = lines.len();
            if state.selected_agent.as_deref() == Some(agent.id.as_str()) {
                selected_line = Some(line_index);
            }
            lines.push(agent_line(
                agent,
                width,
                state.selected_agent.as_deref() == Some(agent.id.as_str()),
            ));
        }
    }

    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (no workspaces)",
            Style::default().fg(Color::DarkGray),
        )));
    }

    let height = inner.height as usize;
    let start = match selected_line {
        Some(index) if index >= height => index + 1 - height,
        _ => 0,
    };
    let end = (start + height).min(lines.len());
    let visible = lines[start..end].to_vec();
    frame.render_widget(Paragraph::new(visible), inner);
}

fn agent_line(agent: &AgentSnapshot, width: usize, selected: bool) -> Line<'static> {
    let (symbol, color) = status_symbol(agent);
    let pending_mark = if agent.has_pending_permission() && symbol != "!" {
        " !"
    } else {
        ""
    };
    let text = format!("  {symbol} {}{pending_mark}", agent.display_title());
    let fitted = fit_text(&text, width);
    let style = if selected {
        Style::default()
            .bg(Color::DarkGray)
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(color)
    };
    Line::from(Span::styled(fitted, style))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_text_handles_cjk_width() {
        let fitted = fit_text("你好世界abc", 7);
        let width: usize = fitted.chars().map(char_width).sum();
        assert!(width <= 7);
        assert!(fitted.ends_with('…'));
    }
}
