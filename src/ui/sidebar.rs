use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::client::protocol::AgentSnapshot;
use crate::state::{AppState, ClickKind, SidebarWorkspaceItem, StatusBucket};
use crate::ui::{HOVER_BG, apply_line_hover_bg};

#[derive(Debug, Clone, Default)]
pub struct SidebarRenderResult {
    pub header: Rect,
    pub group_rows: Vec<(u16, String)>,
    pub workspace_rows: Vec<(u16, String)>,
    pub history_button: Option<Rect>,
    pub schedules_button: Option<Rect>,
    pub bot_button: Option<Rect>,
}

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

/// Agent 状态图例（名称、符号、中文含义、颜色），帮助面板与侧栏/Tab 共用同一份映射。
pub const AGENT_STATUS_LEGEND: &[(&str, &str, &str, Color)] = &[
    ("pending", "!", "待审批", Color::Yellow),
    ("running", "●", "运行中", Color::Green),
    ("idle", "○", "空闲/未知", Color::Gray),
    ("initializing", "◌", "初始化", Color::Yellow),
    ("error", "✕", "出错", Color::Red),
    ("closed", "·", "已关闭", Color::DarkGray),
];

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

fn group_header_color(bucket: Option<StatusBucket>, pinned: bool) -> Color {
    if pinned {
        return Color::Yellow;
    }
    match bucket {
        Some(StatusBucket::NeedsInput) => Color::Yellow,
        Some(StatusBucket::Failed) => Color::Red,
        Some(StatusBucket::Attention) => Color::Magenta,
        Some(StatusBucket::Running) => Color::Green,
        Some(StatusBucket::Done) => Color::DarkGray,
        None => Color::Cyan,
    }
}

fn bucket_symbol(bucket: StatusBucket) -> (&'static str, Color) {
    match bucket {
        StatusBucket::NeedsInput => ("!", Color::Yellow),
        StatusBucket::Failed => ("✕", Color::Red),
        StatusBucket::Attention => ("◈", Color::Magenta),
        StatusBucket::Running => ("●", Color::Green),
        StatusBucket::Done => ("○", Color::Gray),
    }
}

enum SidebarRowKind {
    Group(String),
    Workspace(String),
    Empty,
}

pub fn render_sidebar(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    focused: bool,
) -> SidebarRenderResult {
    let header = Rect::new(area.x, area.y, area.width, 1.min(area.height));
    let border_style = if focused {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let title = format!(" Workspaces [s:{}] ", state.sidebar_group_mode.label());
    let mut title_style = Style::default()
        .fg(Color::White)
        .add_modifier(Modifier::BOLD);
    if state.is_hovered(&ClickKind::SidebarHeader) {
        title_style = title_style.add_modifier(Modifier::UNDERLINED);
    }
    let block = Block::bordered()
        .title(Span::styled(title, title_style))
        .border_style(border_style);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return SidebarRenderResult {
            header,
            ..Default::default()
        };
    }

    // Fixed top menu row: clicking opens History / Schedules / global Bot directly.
    let menu_style = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let mut history_style = menu_style;
    if state.is_hovered(&ClickKind::SidebarHistory) {
        history_style.bg = Some(HOVER_BG);
    }
    let mut schedules_style = menu_style;
    if state.is_hovered(&ClickKind::SidebarSchedules) {
        schedules_style.bg = Some(HOVER_BG);
    }
    let mut bot_style = menu_style;
    if state.is_hovered(&ClickKind::SidebarBot) {
        bot_style.bg = Some(HOVER_BG);
    }
    let history_label = " 历史 ";
    let schedules_label = " 计划 ";
    let bot_label = " Bot ";
    let history_width = history_label.chars().map(char_width).sum::<usize>();
    let schedules_width = schedules_label.chars().map(char_width).sum::<usize>();
    let bot_width = bot_label.chars().map(char_width).sum::<usize>();
    let menu_line = Line::from(vec![
        Span::styled(history_label, history_style),
        Span::raw(" "),
        Span::styled(schedules_label, schedules_style),
        Span::raw(" "),
        Span::styled(bot_label, bot_style),
    ]);
    frame.render_widget(
        Paragraph::new(menu_line),
        Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: 1,
        },
    );
    let mut history_button = None;
    let mut schedules_button = None;
    let mut bot_button = None;
    let inner_width = inner.width as usize;
    if inner_width > 0 {
        let end = inner.x as usize + inner_width;
        let mut x = inner.x as usize;
        let mut allocate = |label_width: usize| -> Option<Rect> {
            if x >= end {
                x = x.saturating_add(label_width + 1);
                return None;
            }
            let visible = label_width.min(end - x) as u16;
            let rect = Rect::new(x as u16, inner.y, visible, 1);
            x = x.saturating_add(label_width + 1);
            Some(rect)
        };
        history_button = allocate(history_width);
        schedules_button = allocate(schedules_width);
        bot_button = allocate(bot_width);
    }
    let mut result = SidebarRenderResult {
        header,
        history_button,
        schedules_button,
        bot_button,
        ..Default::default()
    };
    if inner.height <= 1 {
        return result;
    }
    let list_area = Rect {
        x: inner.x,
        y: inner.y + 1,
        width: inner.width,
        height: inner.height - 1,
    };

    let width = inner.width as usize;
    let groups = state.sidebar_groups();
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut row_kinds: Vec<SidebarRowKind> = Vec::new();
    let mut selected_line: Option<usize> = None;

    for group in &groups {
        let arrow = if group.collapsed { "▸" } else { "▼" };
        let header_text = format!("{arrow} {} ({})", group.label, group.items.len());
        let color = group_header_color(group.bucket, group.pinned);
        let mut line = Line::from(Span::styled(
            fit_text(&header_text, width),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ));
        if state.is_hovered(&ClickKind::SidebarGroup(group.key.clone())) {
            apply_line_hover_bg(&mut line, width, false);
        }
        lines.push(line);
        row_kinds.push(SidebarRowKind::Group(group.key.clone()));

        if group.collapsed {
            continue;
        }
        for item in &group.items {
            let line_index = lines.len();
            let is_selected =
                state.selected_workspace.as_deref() == Some(item.workspace_id.as_str());
            if is_selected && selected_line.is_none() {
                selected_line = Some(line_index);
            }
            let hovered = state.is_hovered(&ClickKind::SidebarWorkspace(item.workspace_id.clone()));
            lines.push(workspace_line(item, width, is_selected, hovered));
            row_kinds.push(SidebarRowKind::Workspace(item.workspace_id.clone()));
        }
    }

    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (no workspaces)",
            Style::default().fg(Color::DarkGray),
        )));
        row_kinds.push(SidebarRowKind::Empty);
    }

    let height = list_area.height as usize;
    let start = match selected_line {
        Some(index) if index >= height => index + 1 - height,
        _ => 0,
    };
    let end = (start + height).min(lines.len());
    let visible = lines[start..end].to_vec();
    frame.render_widget(Paragraph::new(visible), list_area);

    let mut group_rows = Vec::new();
    let mut workspace_rows = Vec::new();
    for (offset, kind) in row_kinds[start..end].iter().enumerate() {
        let y = list_area.y + offset as u16;
        match kind {
            SidebarRowKind::Group(key) => group_rows.push((y, key.clone())),
            SidebarRowKind::Workspace(id) => workspace_rows.push((y, id.clone())),
            SidebarRowKind::Empty => {}
        }
    }

    result.group_rows = group_rows;
    result.workspace_rows = workspace_rows;
    result
}

fn workspace_line(
    item: &SidebarWorkspaceItem,
    width: usize,
    selected: bool,
    hovered: bool,
) -> Line<'static> {
    let (symbol, color) = bucket_symbol(item.bucket);
    let count_suffix = if item.agent_count > 1 {
        format!(" ({})", item.agent_count)
    } else {
        String::new()
    };
    let pending_mark = if item.pending_count > 0 && symbol != "!" {
        " !"
    } else {
        ""
    };
    let text = match item.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(proj) if proj != item.title => {
            format!(
                "  {symbol} {} · {proj}{count_suffix}{pending_mark}",
                item.title
            )
        }
        _ => format!("  {symbol} {}{count_suffix}{pending_mark}", item.title),
    };
    let fitted = fit_text(&text, width);
    let style = if selected {
        Style::default()
            .bg(Color::DarkGray)
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(color)
    };
    let mut spans = vec![Span::styled(fitted.clone(), style)];
    if !item.host_label.trim().is_empty() {
        let used: usize = fitted.chars().map(char_width).sum();
        let remaining = width.saturating_sub(used);
        if remaining > 0 {
            let suffix = fit_text(&format!(" · {}", item.host_label.trim()), remaining);
            if suffix != "…" {
                // Host name is secondary context: dim on unselected rows,
                // light gray on the selected row so it stays legible on the
                // highlight background.
                let host_color = if selected { Color::Gray } else { Color::DarkGray };
                spans.push(Span::styled(suffix, Style::default().fg(host_color)));
            }
        }
    }
    let mut line = Line::from(spans);
    if hovered {
        apply_line_hover_bg(&mut line, width, false);
    }
    line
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

    #[test]
    fn workspace_line_appends_dim_host_label() {
        let item = SidebarWorkspaceItem {
            workspace_id: "wks_1".to_owned(),
            title: "ait".to_owned(),
            subtitle: Some("repo".to_owned()),
            host_label: "t14".to_owned(),
            bucket: StatusBucket::Done,
            agent_count: 1,
            pending_count: 0,
        };
        let line = workspace_line(&item, 40, false, false);
        let text: String = line.spans.iter().map(|span| span.content.as_ref()).collect();
        assert!(text.ends_with(" · t14"), "text: {text}");
        let host_span = line.spans.last().expect("host span");
        assert_eq!(host_span.style.fg, Some(Color::DarkGray));
        // Selected row keeps the host readable on the highlight background.
        let selected = workspace_line(&item, 40, true, false);
        assert_eq!(
            selected.spans.last().unwrap().style.fg,
            Some(Color::Gray)
        );
        // Narrow width drops the host suffix instead of overflowing.
        let narrow = workspace_line(&item, 10, false, false);
        let narrow_text: String = narrow.spans.iter().map(|s| s.content.as_ref()).collect();
        let width: usize = narrow_text.chars().map(char_width).sum();
        assert!(width <= 10, "width {width}: {narrow_text}");
        assert!(!narrow_text.contains("t14"), "host dropped: {narrow_text}");
    }

    #[test]
    fn status_legend_matches_status_symbol() {
        for &(name, symbol, _description, color) in AGENT_STATUS_LEGEND {
            let mut agent = AgentSnapshot::default();
            if name == "pending" {
                agent.requires_attention = true;
                agent.attention_reason = Some("permission".to_owned());
            } else {
                agent.status = name.to_owned();
            }
            assert_eq!(status_symbol(&agent), (symbol, color), "status {name}");
        }
    }
}
