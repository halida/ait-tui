use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::client::protocol::AgentSnapshot;
use crate::state::{
    AppState, BotDirectoryEntry, BotDirectoryState, ClickKind, SidebarPanelKind,
    SidebarWorkspaceItem, StatusBucket, WorkspaceDiffStats,
};
use crate::ui::apply_line_hover_bg;
use crate::ui::theme;

#[derive(Debug, Clone, Default)]
pub struct SidebarRenderResult {
    pub header: Rect,
    pub group_rows: Vec<(u16, String)>,
    pub workspace_rows: Vec<(u16, String)>,
    pub bot_rows: Vec<(u16, usize)>,
    pub history_search: Option<Rect>,
    pub history_rows: Vec<(u16, usize)>,
    pub schedule_rows: Vec<(u16, usize)>,
    pub schedule_run_rows: Vec<(u16, usize)>,
    pub task_search: Option<Rect>,
    pub task_rows: Vec<(u16, String)>,
    pub workspaces_button: Option<Rect>,
    pub tasks_button: Option<Rect>,
    pub search_button: Option<Rect>,
    pub history_button: Option<Rect>,
    pub schedules_button: Option<Rect>,
    pub bot_button: Option<Rect>,
    pub settings_button: Option<Rect>,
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
        return ("!", theme::active().warning);
    }
    match agent.status.as_str() {
        "file" => ("F", theme::active().accent),
        "file_loading" => ("◌", theme::active().accent),
        "file_stale" => ("F", theme::active().warning),
        "file_error" => ("F", theme::active().danger),
        "running" => ("●", theme::active().success),
        "idle" => ("○", theme::active().muted),
        "error" => ("✕", theme::active().danger),
        "initializing" => ("◌", theme::active().warning),
        "closed" => ("·", theme::active().dim),
        _ => ("○", theme::active().muted),
    }
}

fn group_header_color(bucket: Option<StatusBucket>, pinned: bool) -> Color {
    if pinned {
        return theme::active().warning;
    }
    match bucket {
        Some(StatusBucket::NeedsInput) => theme::active().warning,
        Some(StatusBucket::Failed) => theme::active().danger,
        Some(StatusBucket::Attention) => theme::active().attention,
        Some(StatusBucket::Running) => theme::active().success,
        Some(StatusBucket::Done) => theme::active().dim,
        None => theme::active().accent,
    }
}

fn bucket_symbol(bucket: StatusBucket) -> (&'static str, Color) {
    match bucket {
        StatusBucket::NeedsInput => ("!", theme::active().warning),
        StatusBucket::Failed => ("✕", theme::active().danger),
        StatusBucket::Attention => ("◈", theme::active().attention),
        StatusBucket::Running => ("●", theme::active().success),
        StatusBucket::Done => ("○", theme::active().muted),
    }
}

enum SidebarRowKind {
    Group(String),
    Workspace(String),
    Empty,
}

pub(crate) type SidebarMenuButtons = (
    Option<Rect>,
    Option<Rect>,
    Option<Rect>,
    Option<Rect>,
    Option<Rect>,
    Option<Rect>,
);

pub(crate) fn render_top_menu(
    frame: &mut Frame,
    inner: Rect,
    state: &AppState,
) -> SidebarMenuButtons {
    let active_panel = state.active_sidebar_panel();
    let menu_style = Style::default()
        .fg(theme::active().accent)
        .add_modifier(Modifier::BOLD);
    let active_style = Style::default()
        .fg(theme::active().on_accent)
        .bg(theme::active().accent)
        .add_modifier(Modifier::BOLD);
    let button_style = |active: bool, click: &ClickKind| {
        let mut style = if active { active_style } else { menu_style };
        if state.is_hovered(click) {
            style.bg = Some(theme::active().hover_bg);
            if active {
                style.fg = Some(theme::active().fg);
            }
        }
        style
    };
    let workspaces_style = button_style(
        active_panel == SidebarPanelKind::Workspaces,
        &ClickKind::SidebarWorkspaces,
    );
    let tasks_style = button_style(
        active_panel == SidebarPanelKind::TaskBoard,
        &ClickKind::SidebarTasks,
    );
    let search_style = button_style(false, &ClickKind::SidebarSearch);
    let history_style = button_style(
        active_panel == SidebarPanelKind::History,
        &ClickKind::SidebarHistory,
    );
    let schedules_style = button_style(
        active_panel == SidebarPanelKind::Schedules,
        &ClickKind::SidebarSchedules,
    );
    let bot_style = button_style(
        active_panel == SidebarPanelKind::BotDirectory,
        &ClickKind::SidebarBot,
    );
    // Wide labels include one-space padding around each item plus one separator
    // column between items: 工作区(8) + 4*任务/搜索/历史/计划(6) + Bot(5) + 5 gaps = 42.
    let compact_menu = (inner.width as usize) < 42;
    let (workspaces_label, tasks_label, search_label, history_label, schedules_label, bot_label) =
        if compact_menu {
            ("工作区", "任务", "搜索", "历史", "计划", "Bot")
        } else {
            (" 工作区 ", " 任务 ", " 搜索 ", " 历史 ", " 计划 ", " Bot ")
        };
    let workspaces_width = workspaces_label.chars().map(char_width).sum::<usize>();
    let tasks_width = tasks_label.chars().map(char_width).sum::<usize>();
    let search_width = search_label.chars().map(char_width).sum::<usize>();
    let history_width = history_label.chars().map(char_width).sum::<usize>();
    let schedules_width = schedules_label.chars().map(char_width).sum::<usize>();
    let bot_width = bot_label.chars().map(char_width).sum::<usize>();
    let menu_gap = usize::from(!compact_menu);
    let separator = if compact_menu { "" } else { " " };
    let menu_line = Line::from(vec![
        Span::styled(workspaces_label, workspaces_style),
        Span::raw(separator),
        Span::styled(tasks_label, tasks_style),
        Span::raw(separator),
        Span::styled(search_label, search_style),
        Span::raw(separator),
        Span::styled(history_label, history_style),
        Span::raw(separator),
        Span::styled(schedules_label, schedules_style),
        Span::raw(separator),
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
    let mut workspaces_button = None;
    let mut tasks_button = None;
    let mut search_button = None;
    let mut history_button = None;
    let mut schedules_button = None;
    let mut bot_button = None;
    let inner_width = inner.width as usize;
    if inner_width > 0 {
        let end = inner.x as usize + inner_width;
        let mut x = inner.x as usize;
        let mut allocate = |label_width: usize| -> Option<Rect> {
            if x >= end {
                x = x.saturating_add(label_width + menu_gap);
                return None;
            }
            let visible = label_width.min(end - x) as u16;
            let rect = Rect::new(x as u16, inner.y, visible, 1);
            x = x.saturating_add(label_width + menu_gap);
            Some(rect)
        };
        workspaces_button = allocate(workspaces_width);
        tasks_button = allocate(tasks_width);
        search_button = allocate(search_width);
        history_button = allocate(history_width);
        schedules_button = allocate(schedules_width);
        bot_button = allocate(bot_width);
    }
    (
        workspaces_button,
        tasks_button,
        search_button,
        history_button,
        schedules_button,
        bot_button,
    )
}

pub fn render_sidebar(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
    focused: bool,
) -> SidebarRenderResult {
    match state.active_sidebar_panel() {
        SidebarPanelKind::BotDirectory => {
            if let Some(dir) = state.bot_directory() {
                return render_bot_directory_sidebar(frame, area, state, dir, focused);
            }
        }
        SidebarPanelKind::History => {
            return crate::ui::history::render_history_sidebar(frame, area, state, focused);
        }
        SidebarPanelKind::Schedules => {
            return crate::ui::schedules::render_schedules_sidebar(frame, area, state, focused);
        }
        SidebarPanelKind::TaskBoard => {
            return crate::ui::task_board::render_task_board_sidebar(frame, area, state, focused);
        }
        SidebarPanelKind::Workspaces => {}
    }

    let header = Rect::new(area.x, area.y, area.width, 1.min(area.height));
    let title = format!(" Workspaces [s:{}] ", state.sidebar_group_mode.label());
    let mut title_style = crate::ui::focus::focus_title_style(focused);
    if state.is_hovered(&ClickKind::SidebarHeader) {
        title_style = title_style.add_modifier(Modifier::UNDERLINED);
    }
    let settings_label = "[ , 设置 ]";
    let settings_width = settings_label.chars().map(char_width).sum::<usize>();
    let settings_hovered = state.is_hovered(&ClickKind::SidebarSettings);
    let mut settings_style = Style::default().fg(theme::active().accent);
    if settings_hovered {
        settings_style = settings_style
            .bg(theme::active().hover_bg)
            .fg(theme::active().fg)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
    }
    let mut block = Block::bordered()
        .border_type(crate::ui::focus::focus_border_type(focused))
        .title(Span::styled(title, title_style))
        .border_style(crate::ui::focus::focus_border_style(focused));
    let settings_fits = area.width >= 2 && area.height >= 2 && settings_width < area.width as usize;
    if settings_fits {
        block = block
            .title_bottom(Line::from(Span::styled(settings_label, settings_style)).right_aligned());
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let settings_button = settings_fits.then(|| {
        let width = settings_width.min(area.width.saturating_sub(1) as usize) as u16;
        Rect::new(
            area.x + area.width.saturating_sub(1).saturating_sub(width),
            area.y + area.height.saturating_sub(1),
            width,
            1,
        )
    });
    if inner.width == 0 || inner.height == 0 {
        return SidebarRenderResult {
            header,
            settings_button,
            ..Default::default()
        };
    }

    // Fixed top menu row: clicking opens Workspaces / Tasks / Search / History / Schedules / global Bot directly.
    let (
        workspaces_button,
        tasks_button,
        search_button,
        history_button,
        schedules_button,
        bot_button,
    ) = render_top_menu(frame, inner, state);
    let mut result = SidebarRenderResult {
        header,
        workspaces_button,
        tasks_button,
        search_button,
        history_button,
        schedules_button,
        bot_button,
        settings_button,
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
            let diff_stats = state.workspace_diff_stats.get(&item.workspace_id).copied();
            lines.push(workspace_line(
                item,
                width,
                is_selected,
                hovered,
                diff_stats,
            ));
            row_kinds.push(SidebarRowKind::Workspace(item.workspace_id.clone()));
        }
    }

    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (no workspaces)",
            Style::default().fg(theme::active().dim),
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

fn render_bot_directory_sidebar(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    dir: &BotDirectoryState,
    focused: bool,
) -> SidebarRenderResult {
    let header = Rect::new(area.x, area.y, area.width, 1.min(area.height));
    let raw_title = if dir.loading {
        " Bots · 加载中… ".to_owned()
    } else {
        format!(" Bots ({}) ", dir.rows.len())
    };
    let title = fit_text(&raw_title, area.width.saturating_sub(2) as usize);
    let mut title_style = crate::ui::focus::focus_title_style(focused);
    if state.is_hovered(&ClickKind::SidebarHeader) {
        title_style = title_style.add_modifier(Modifier::UNDERLINED);
    }
    let block = Block::bordered()
        .border_type(crate::ui::focus::focus_border_type(focused))
        .title(Span::styled(title, title_style))
        .border_style(crate::ui::focus::focus_border_style(focused));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return SidebarRenderResult {
            header,
            ..Default::default()
        };
    }

    let (
        workspaces_button,
        tasks_button,
        search_button,
        history_button,
        schedules_button,
        bot_button,
    ) = render_top_menu(frame, inner, state);
    let mut result = SidebarRenderResult {
        header,
        workspaces_button,
        tasks_button,
        search_button,
        history_button,
        schedules_button,
        bot_button,
        ..Default::default()
    };
    if inner.height <= 1 {
        return result;
    }

    let body_area = Rect {
        x: inner.x,
        y: inner.y + 1,
        width: inner.width,
        height: inner.height - 1,
    };
    let width = body_area.width as usize;
    let show_hint = body_area.height >= 4;
    let hint_height = u16::from(show_hint);
    let content_area = Rect {
        height: body_area.height.saturating_sub(hint_height).max(1),
        ..body_area
    };

    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut row_entries: Vec<Option<usize>> = Vec::new();
    for error in &dir.errors {
        lines.push(Line::from(Span::styled(
            fit_text(&format!(" ! {error}"), width),
            Style::default().fg(theme::active().warning),
        )));
        row_entries.push(None);
    }

    if dir.loading && dir.rows.is_empty() {
        lines.push(Line::from(Span::styled(
            fit_text("  加载 Bot 列表中…", width),
            Style::default().fg(theme::active().muted),
        )));
        row_entries.push(None);
    } else if dir.rows.is_empty() && dir.loaded {
        lines.push(Line::from(Span::styled(
            fit_text("  暂无 Bot（按 b 创建）", width),
            Style::default().fg(theme::active().muted),
        )));
        row_entries.push(None);
    }

    if !dir.rows.is_empty() {
        let reserved = lines.len();
        let avail = (content_area.height as usize).saturating_sub(reserved);
        let row_height = 2usize;
        let window = (avail.saturating_sub(1) / row_height).max(1);
        let selected = dir.selected.min(dir.rows.len() - 1);
        let start = selected
            .saturating_sub(window.saturating_sub(1))
            .min(dir.rows.len().saturating_sub(window));
        if start > 0 {
            lines.push(Line::from(Span::styled(
                fit_text(&format!("  ↑ 还有 {start} 个"), width),
                Style::default().fg(theme::active().dim),
            )));
            row_entries.push(None);
        }
        for (index, entry) in dir.rows.iter().enumerate().skip(start).take(window) {
            let is_selected = index == selected;
            let hovered = state.is_hovered(&ClickKind::SidebarBotEntry(index));
            let (first, second) = bot_directory_lines(entry, width, is_selected, hovered);
            lines.push(first);
            row_entries.push(Some(index));
            lines.push(second);
            row_entries.push(Some(index));
        }
        let remaining = dir.rows.len().saturating_sub(start + window);
        if remaining > 0 {
            lines.push(Line::from(Span::styled(
                fit_text(&format!("  ↓ 还有 {remaining} 个"), width),
                Style::default().fg(theme::active().dim),
            )));
            row_entries.push(None);
        }
    }

    let max = content_area.height as usize;
    lines.truncate(max);
    row_entries.truncate(max);
    frame.render_widget(Paragraph::new(lines), content_area);

    for (offset, entry_idx) in row_entries.into_iter().enumerate() {
        if let Some(index) = entry_idx {
            result
                .bot_rows
                .push((content_area.y + offset as u16, index));
        }
    }

    if show_hint {
        let hint_area = Rect {
            x: body_area.x,
            y: body_area.y + content_area.height,
            width: body_area.width,
            height: 1,
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                fit_text(" Enter打开 r刷新 B/Esc返回", width),
                Style::default().fg(theme::active().dim),
            ))),
            hint_area,
        );
    }

    result
}

fn bot_directory_lines(
    entry: &BotDirectoryEntry,
    width: usize,
    selected: bool,
    hovered: bool,
) -> (Line<'static>, Line<'static>) {
    let state_color = if entry.bot.state.is_active() {
        theme::active().success
    } else {
        theme::active().warning
    };
    let prefix = if selected { "▶ " } else { "  " };
    let state_badge = if entry.bot.state.is_active() {
        String::new()
    } else {
        format!(" [{}]", entry.bot.state.label())
    };
    let head = format!(
        "{prefix}{} {}{state_badge}",
        entry.bot.state.symbol(),
        entry.workspace_title
    );
    let fitted_head = fit_text(&head, width);
    let base_style = if selected {
        Style::default()
            .bg(theme::active().dim)
            .fg(theme::active().fg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(state_color)
    };
    let mut head_spans = vec![Span::styled(fitted_head.clone(), base_style)];
    if !entry.host_label.trim().is_empty() {
        let used: usize = fitted_head.chars().map(char_width).sum();
        let remaining = width.saturating_sub(used);
        if remaining > 0 {
            let suffix = fit_text(&format!(" · {}", entry.host_label.trim()), remaining);
            if suffix != "…" {
                let mut host_style = Style::default().fg(if selected {
                    theme::active().muted
                } else {
                    theme::active().dim
                });
                if selected {
                    host_style.bg = Some(theme::active().dim);
                }
                head_spans.push(Span::styled(suffix, host_style));
            }
        }
    }
    let mut first = Line::from(head_spans);
    let mut exec_style = Style::default().fg(if selected {
        theme::active().fg
    } else {
        theme::active().muted
    });
    if selected {
        exec_style.bg = Some(theme::active().dim);
    }
    let mut second = Line::from(Span::styled(
        fit_text(&format!("    {}", entry.bot.execution.display()), width),
        exec_style,
    ));
    if hovered {
        apply_line_hover_bg(&mut first, width, false);
        apply_line_hover_bg(&mut second, width, false);
    } else if selected {
        let pad_line = |line: &mut Line<'static>| {
            let used: usize = line
                .spans
                .iter()
                .map(|span| span.content.chars().map(char_width).sum::<usize>())
                .sum();
            if used < width {
                line.spans.push(Span::styled(
                    " ".repeat(width - used),
                    Style::default().bg(theme::active().dim),
                ));
            }
        };
        pad_line(&mut first);
        pad_line(&mut second);
    }
    (first, second)
}

fn workspace_line(
    item: &SidebarWorkspaceItem,
    width: usize,
    selected: bool,
    hovered: bool,
    diff_stats: Option<WorkspaceDiffStats>,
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
            .bg(theme::active().dim)
            .fg(theme::active().fg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(color)
    };
    let mut spans = vec![Span::styled(fitted.clone(), style)];
    let mut used: usize = fitted.chars().map(char_width).sum();
    if !item.host_label.trim().is_empty() {
        let remaining = width.saturating_sub(used);
        if remaining > 0 {
            let suffix = fit_text(&format!(" · {}", item.host_label.trim()), remaining);
            if suffix != "…" {
                // Host name is secondary context: dim on unselected rows,
                // light gray on the selected row so it stays legible on the
                // highlight background.
                let host_color = if selected {
                    theme::active().muted
                } else {
                    theme::active().dim
                };
                used += suffix.chars().map(char_width).sum::<usize>();
                spans.push(Span::styled(suffix, Style::default().fg(host_color)));
            }
        }
    }
    if let Some(stats) = diff_stats
        && (stats.additions > 0 || stats.deletions > 0)
    {
        let add_str = format!(" +{}", stats.additions);
        let del_str = format!(" -{}", stats.deletions);
        let stats_w = add_str.len() + del_str.len();
        if width.saturating_sub(used) >= stats_w {
            let mut add_style = Style::default().fg(theme::active().success);
            let mut del_style = Style::default().fg(theme::active().danger);
            if selected {
                add_style = add_style.bg(theme::active().dim);
                del_style = del_style.bg(theme::active().dim);
            }
            spans.push(Span::styled(add_str, add_style));
            spans.push(Span::styled(del_str, del_style));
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
        let line = workspace_line(&item, 40, false, false, None);
        let text: String = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert!(text.ends_with(" · t14"), "text: {text}");
        let host_span = line.spans.last().expect("host span");
        assert_eq!(host_span.style.fg, Some(Color::DarkGray));
        // Selected row keeps the host readable on the highlight background.
        let selected = workspace_line(&item, 40, true, false, None);
        assert_eq!(selected.spans.last().unwrap().style.fg, Some(Color::Gray));
        // Narrow width drops the host suffix instead of overflowing.
        let narrow = workspace_line(&item, 10, false, false, None);
        let narrow_text: String = narrow.spans.iter().map(|s| s.content.as_ref()).collect();
        let width: usize = narrow_text.chars().map(char_width).sum();
        assert!(width <= 10, "width {width}: {narrow_text}");
        assert!(!narrow_text.contains("t14"), "host dropped: {narrow_text}");
        // Cached diff stats appear when there is room.
        let with_stats = workspace_line(
            &item,
            40,
            false,
            false,
            Some(WorkspaceDiffStats {
                file_count: 2,
                additions: 12,
                deletions: 3,
            }),
        );
        let stats_text: String = with_stats
            .spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect();
        assert!(stats_text.contains("+12"), "stats_text: {stats_text}");
        assert!(stats_text.contains("-3"), "stats_text: {stats_text}");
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
