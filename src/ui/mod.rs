pub mod bot;
pub mod command_center;
pub mod composer;
pub mod file_tab;
pub mod focus;
pub mod git_diff;
pub mod history;
pub mod input;
pub mod markdown;
pub mod modal;
pub mod permission;
pub mod question;
pub mod quota_resume;
pub mod schedules;
pub mod settings;
pub mod sidebar;
pub mod task_board;
pub mod theme;
pub mod timeline;
pub mod usage;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::online::Phase as OnlinePhase;
use crate::state::{
    AppState, BotPane, ClickKind, ClickTarget, ConnectionStatus, Focus, HitLayer, InputMode,
    SchedulesView, SidebarPanelKind, UiLayout,
};
use crate::ui::composer::display_width;
use crate::ui::sidebar::{fit_text, status_symbol};

pub fn draw(frame: &mut Frame, state: &mut AppState) {
    let resolved = theme::Theme::resolve_from_settings(&state.settings.appearance);
    theme::with_active_theme(resolved, || draw_with_active_theme(frame, state));
}

fn draw_with_active_theme(frame: &mut Frame, state: &mut AppState) {
    state.sync_synthetic_agents();
    state.sync_quota_resume_ui();
    state.layout = UiLayout::default();
    let area = frame.area();
    if area.width < 20 || area.height < 8 {
        let line = Line::from(Span::styled(
            "Ait TUI: terminal too small",
            Style::default().fg(theme::active().warning),
        ));
        frame.render_widget(Paragraph::new(line), area);
        return;
    }

    // One compact top row: title, connection, optional online-service hint,
    // counts and pending badge. The daemon WebSocket URL is no longer shown.
    let [header_area, body_area, status_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .areas(area);

    state.layout.pending_badge = render_header(frame, header_area, state);

    let bot_subview = state
        .active_bot()
        .is_some_and(|modal| modal.view != BotPane::Chat);
    let insert_active =
        state.mode == InputMode::Insert && !state.is_file_tab_active() && !bot_subview;

    let (sidebar_area, right_area) = if state.sidebar_visible {
        let sidebar_pct = if state
            .schedules_panel()
            .is_some_and(|modal| matches!(modal.view, SchedulesView::Detail | SchedulesView::Form))
        {
            36
        } else {
            28
        };
        // Keep the compact top menu (25 inner cells incl. 工作区) clickable on
        // narrow terminals (27 cells with borders), while preserving at least
        // 20 columns for the right pane and 28%/36% width on regular sizes.
        let body_width = body_area.width as usize;
        let pct_width = (body_width * sidebar_pct as usize + 50) / 100;
        let max_for_right_min = body_width.saturating_sub(20);
        let sidebar_width = if body_width >= 47 {
            pct_width.max(27).min(max_for_right_min)
        } else {
            pct_width.min(max_for_right_min)
        } as u16;
        let [left, right] =
            Layout::horizontal([Constraint::Length(sidebar_width), Constraint::Min(20)])
                .areas(body_area);
        (Some(left), right)
    } else {
        (None, body_area)
    };

    if let Some(sidebar_area) = sidebar_area {
        let sidebar_result = sidebar::render_sidebar(
            frame,
            sidebar_area,
            state,
            state.focus == Focus::Sidebar && !insert_active,
        );
        let workspaces_panel = state.active_sidebar_panel() == SidebarPanelKind::Workspaces;
        {
            let hit_map = &mut state.layout.hit_map;
            hit_map.push_opt(
                HitLayer::Overlay,
                sidebar_result.workspaces_button,
                ClickKind::SidebarWorkspaces,
            );
            hit_map.push_opt(
                HitLayer::Overlay,
                sidebar_result.tasks_button,
                ClickKind::SidebarTasks,
            );
            hit_map.push_opt(
                HitLayer::Overlay,
                sidebar_result.search_button,
                ClickKind::SidebarSearch,
            );
            hit_map.push_opt(
                HitLayer::Overlay,
                sidebar_result.history_button,
                ClickKind::SidebarHistory,
            );
            hit_map.push_opt(
                HitLayer::Overlay,
                sidebar_result.schedules_button,
                ClickKind::SidebarSchedules,
            );
            hit_map.push_opt(
                HitLayer::Overlay,
                sidebar_result.bot_button,
                ClickKind::SidebarBot,
            );
            hit_map.push_opt(
                HitLayer::Overlay,
                sidebar_result.settings_button,
                ClickKind::SidebarSettings,
            );
            if workspaces_panel {
                hit_map.push(
                    HitLayer::Overlay,
                    sidebar_result.header,
                    ClickKind::SidebarHeader,
                );
            }
            for (y, group_key) in &sidebar_result.group_rows {
                hit_map.push(
                    HitLayer::Overlay,
                    inner_row_rect(sidebar_area, *y),
                    ClickKind::SidebarGroup(group_key.clone()),
                );
            }
            for (y, workspace_id) in &sidebar_result.workspace_rows {
                hit_map.push(
                    HitLayer::Overlay,
                    inner_row_rect(sidebar_area, *y),
                    ClickKind::SidebarWorkspace(workspace_id.clone()),
                );
            }
            for (y, index) in &sidebar_result.bot_rows {
                hit_map.push(
                    HitLayer::Overlay,
                    inner_row_rect(sidebar_area, *y),
                    ClickKind::SidebarBotEntry(*index),
                );
            }
            hit_map.push_opt(
                HitLayer::Overlay,
                sidebar_result.history_search,
                ClickKind::HistorySearch,
            );
            for (y, index) in &sidebar_result.history_rows {
                hit_map.push(
                    HitLayer::Overlay,
                    inner_row_rect(sidebar_area, *y),
                    ClickKind::HistoryRow(*index),
                );
            }
            for (y, index) in &sidebar_result.schedule_rows {
                hit_map.push(
                    HitLayer::Overlay,
                    inner_row_rect(sidebar_area, *y),
                    ClickKind::ScheduleRow(*index),
                );
            }
            for (y, index) in &sidebar_result.schedule_run_rows {
                hit_map.push(
                    HitLayer::Overlay,
                    inner_row_rect(sidebar_area, *y),
                    ClickKind::ScheduleRunRow(*index),
                );
            }
            hit_map.push_opt(
                HitLayer::Overlay,
                sidebar_result.task_search,
                ClickKind::TaskBoardSearch,
            );
            for (y, key) in &sidebar_result.task_rows {
                hit_map.push(
                    HitLayer::Overlay,
                    inner_row_rect(sidebar_area, *y),
                    ClickKind::TaskBoardRow(key.clone()),
                );
            }
        }
        state.layout.sidebar = Some(sidebar_area);
        state.layout.sidebar_header = Some(sidebar_result.header);
        state.layout.sidebar_workspaces = sidebar_result.workspaces_button;
        state.layout.sidebar_tasks = sidebar_result.tasks_button;
        state.layout.sidebar_search = sidebar_result.search_button;
        state.layout.sidebar_history = sidebar_result.history_button;
        state.layout.sidebar_schedules = sidebar_result.schedules_button;
        state.layout.sidebar_bot = sidebar_result.bot_button;
        state.layout.sidebar_settings = sidebar_result.settings_button;
        state.layout.sidebar_group_rows = sidebar_result.group_rows;
        state.layout.sidebar_rows = sidebar_result.workspace_rows;
        state.layout.sidebar_bot_rows = sidebar_result.bot_rows;
        state.layout.sidebar_history_search = sidebar_result.history_search;
        state.layout.sidebar_history_rows = sidebar_result.history_rows;
        state.layout.sidebar_schedule_rows = sidebar_result.schedule_rows;
        state.layout.sidebar_schedule_run_rows = sidebar_result.schedule_run_rows;
        state.layout.sidebar_task_rows = sidebar_result.task_rows;
    }

    let [tab_bar_area, below_tabs_area] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(3)]).areas(right_area);
    state.layout.tab_bar = Some(tab_bar_area);
    render_agent_tabs(frame, tab_bar_area, state);

    if state.is_file_tab_active() {
        state.layout.timeline = Some(below_tabs_area);
        file_tab::render_file_tab(frame, below_tabs_area, state);
    } else if bot_subview {
        let _ = bot::render_bot(frame, below_tabs_area, state);
    } else {
        let total_pending = state.total_pending_permissions();
        let permission_height = if let Some((_, permission)) = state.current_permission() {
            if permission.question_form.is_some() || permission.is_plan() {
                4
            } else {
                let inner_width = below_tabs_area.width.saturating_sub(2) as usize;
                let max_summary_lines = if below_tabs_area.height >= 14 { 2 } else { 1 };
                let lines =
                    permission_bar_summary_lines(permission, inner_width, max_summary_lines);
                (lines.len() as u16).saturating_add(3)
            }
        } else if total_pending > 0 {
            3
        } else {
            0
        };
        let quota_view = state.current_quota_resume_view();
        let quota_desired = quota_view
            .as_ref()
            .map(quota_resume::height_for_view)
            .unwrap_or(0);
        let quota_available = below_tabs_area
            .height
            .saturating_sub(permission_height)
            .saturating_sub(4)
            .saturating_sub(3);
        let quota_height = quota_desired.min(quota_available);
        let quota_height = if quota_height >= 3 { quota_height } else { 0 };
        let [timeline_area, permission_area, quota_area, composer_area] = Layout::vertical([
            Constraint::Min(3),
            Constraint::Length(permission_height),
            Constraint::Length(quota_height),
            Constraint::Length(4),
        ])
        .areas(below_tabs_area);

        state.layout.timeline = Some(timeline_area);
        render_conversation_area(frame, timeline_area, state, insert_active);
        if permission_height > 0 {
            state.layout.permission_bar = Some(permission_area);
            render_permission(frame, permission_area, state);
        }
        if quota_height > 0
            && let Some(view) = quota_view.as_ref()
        {
            quota_resume::render(frame, quota_area, state, view);
        }
        state.layout.composer = Some(composer_area);
        let composer_title = match state.mode {
            InputMode::Insert => {
                "Composer · Insert (Enter 发送 · Ctrl+J 暂存 · Shift/Alt+Enter 换行 · Esc 返回)"
                    .to_owned()
            }
            InputMode::Normal if state.current_agent_awaiting_confirmation() => {
                "Composer · Normal (按 i/a 或点击输入 · y 同意/继续 · d 拒绝)".to_owned()
            }
            InputMode::Normal => "Composer · Normal (按 i/a 或点击输入)".to_owned(),
        };
        let mut composer_title = if state.draft_attachments.is_empty() {
            composer_title
        } else {
            let names: Vec<String> = state
                .draft_attachments
                .iter()
                .map(|attachment| attachment.file_name.clone())
                .collect();
            format!("{composer_title} · 附件: {}", names.join("、"))
        };
        if let Some(context) = state.current_fork_context() {
            composer_title = format!(
                "{composer_title} · Fork 上下文: {} 条（下一条消息附带）",
                context.item_count
            );
        }
        let current_agent = state.current_agent().cloned();
        let subagents = state.current_subagents();
        let prompt_suggestion = state.current_prompt_suggestion().map(str::to_owned);
        let show_thinking_default =
            state.is_bot_tab_active() && state.active_bot_thinking_options().is_some();
        let controls_layout = composer::render_composer(
            frame,
            composer_area,
            &state.composer,
            insert_active,
            &composer_title,
            current_agent.as_ref(),
            &subagents,
            state.hover_target.as_ref(),
            prompt_suggestion.as_deref(),
            show_thinking_default,
        );
        state.layout.composer_model = controls_layout.model;
        state.layout.composer_thinking = controls_layout.thinking;
        state.layout.composer_mode = controls_layout.mode;
        state.layout.composer_subagents = controls_layout.subagents;
        state.layout.composer_context_usage = controls_layout.context_usage;
        let composer_rect = state.layout.composer;
        let hit_map = &mut state.layout.hit_map;
        hit_map.push_opt(
            HitLayer::Overlay,
            controls_layout.model,
            ClickKind::ComposerModel,
        );
        hit_map.push_opt(
            HitLayer::Overlay,
            controls_layout.thinking,
            ClickKind::ComposerThinking,
        );
        hit_map.push_opt(
            HitLayer::Overlay,
            controls_layout.mode,
            ClickKind::ComposerMode,
        );
        hit_map.push_opt(
            HitLayer::Overlay,
            controls_layout.subagents,
            ClickKind::ComposerSubagents,
        );
        hit_map.push_opt(
            HitLayer::Overlay,
            controls_layout.context_usage,
            ClickKind::ComposerContextUsage,
        );
        hit_map.push_opt(HitLayer::Base, composer_rect, ClickKind::Composer);
        state.composer_autocomplete_overlay_visible = false;
        if let Some(view) = state.composer_autocomplete_view()
            && let Some(ac_layout) = composer::render_composer_autocomplete(
                frame,
                below_tabs_area,
                composer_area,
                &view,
                state.hover_target.as_ref(),
            )
        {
            state.layout.composer_autocomplete_rect = Some(ac_layout.rect);
            let rows = ac_layout.rows;
            let rect = ac_layout.rect;
            for &(y, index) in &rows {
                state.layout.hit_map.push(
                    HitLayer::Overlay,
                    inner_row_rect(rect, y),
                    ClickKind::ComposerAutocompleteRow(index),
                );
            }
            state.layout.composer_autocomplete_rows = rows;
            state.composer_autocomplete_overlay_visible = true;
        }
    }
    render_status(frame, status_area, state);
    state.layout.modal = modal::render_modal(frame, area, state);
    state.refresh_hover_target();
    render_hover_shortcut(frame, area, state);
}

/// Floating hover badge for the clickable item under the mouse: an explanatory
/// annotation when the target defines one, otherwise its keyboard shortcut.
fn render_hover_shortcut(frame: &mut Frame, area: Rect, state: &AppState) {
    if !state.settings.appearance.show_hover_hints {
        return;
    }
    let Some(kind) = state.hover_target.as_ref() else {
        return;
    };
    let raw_label = if let Some(tip) = kind.hover_tip() {
        format!(" {tip} ")
    } else if let Some(shortcut) = kind.shortcut_hint() {
        format!(" [{shortcut}] ")
    } else {
        return;
    };
    let target = state
        .layout
        .hit_map
        .target_rect(kind)
        .map(|rect| ClickTarget {
            kind: kind.clone(),
            rect,
        });
    let Some(target) = target else {
        return;
    };
    if area.width == 0 || area.height == 0 {
        return;
    }
    let label = fit_text(&raw_label, area.width as usize);
    let width = display_width(&label) as u16;
    if width == 0 {
        return;
    }
    let rect = hover_shortcut_rect(area, target.rect, width);
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            label,
            Style::default()
                .fg(theme::active().on_accent)
                .bg(theme::active().accent)
                .add_modifier(Modifier::BOLD),
        ))),
        rect,
    );
}

fn hover_shortcut_rect(area: Rect, target: Rect, width: u16) -> Rect {
    let x = target
        .x
        .clamp(area.x, area.x + area.width.saturating_sub(width));
    let below = target.y.saturating_add(1);
    let y = if below >= area.y && below < area.bottom() {
        below
    } else if target.y > area.y {
        target.y.saturating_sub(1)
    } else {
        area.y
    };
    let y = y.min(area.bottom().saturating_sub(1));
    Rect::new(x, y, width, 1)
}

/// Paint the whole clickable row with the semantic hover background and a
/// readable foreground token. Existing span backgrounds/foregrounds (badges)
/// are preserved when requested.
pub(crate) fn apply_line_hover_bg(
    line: &mut Line<'static>,
    width: usize,
    preserve_existing_bg: bool,
) {
    let theme = theme::active();
    let fg = theme.hover_fg;
    let bg = theme.hover_bg;
    let mut used = 0usize;
    for span in &mut line.spans {
        used += display_width(&span.content);
        if !preserve_existing_bg || span.style.bg.is_none() {
            span.style.bg = Some(bg);
            span.style.fg = Some(fg);
        }
    }
    if used < width {
        line.spans.push(Span::styled(
            " ".repeat(width - used),
            Style::default().fg(fg).bg(bg),
        ));
    }
}

/// Shared selected-list-row style: paint the whole row with the semantic
/// selection background and a guaranteed-readable foreground token.
pub(crate) fn apply_selected_line(line: &mut Line<'static>, width: usize) {
    let theme = theme::active();
    let fg = theme.on_selected;
    let bg = theme.selected_bg;
    let mut used = 0usize;
    for span in &mut line.spans {
        used += display_width(&span.content);
        span.style.bg = Some(bg);
        span.style.fg = Some(fg);
    }
    if used < width {
        line.spans.push(Span::styled(
            " ".repeat(width - used),
            Style::default().fg(fg).bg(bg),
        ));
    }
}

fn inner_row_rect(container: Rect, y: u16) -> Rect {
    Rect::new(
        container.x.saturating_add(1),
        y,
        container.width.saturating_sub(2),
        1,
    )
}

/// True once browser sign-in has completed (account name known) and the Hub
/// link is connecting, connected, or retrying — i.e. actually signed in.
fn online_header_visible(state: &AppState) -> bool {
    state.online_active
        && matches!(
            state.online.phase,
            OnlinePhase::Connecting | OnlinePhase::Online | OnlinePhase::Retrying(_)
        )
}

/// Compact online-service hint for the single header row:
/// `● 在线 <name> · 主机 N`; the status word is omitted while online (the
/// colored dot carries it) and only shown while connecting/retrying.
fn online_service_spans(state: &AppState) -> Option<(Vec<Span<'static>>, usize)> {
    if !online_header_visible(state) {
        return None;
    }
    let snapshot = &state.online;
    let (status_text, status_color): (Option<&str>, Color) = match &snapshot.phase {
        OnlinePhase::Online => (None, theme::active().success),
        OnlinePhase::Connecting => (Some("Connecting"), theme::active().blue),
        OnlinePhase::Retrying(_) => (Some("Retrying"), theme::active().warning),
        _ => return None,
    };
    let name = if snapshot.name.trim().is_empty() {
        "Ait account".to_owned()
    } else {
        fit_text(snapshot.name.trim(), 16)
    };
    let dot = || Span::styled(" · ", Style::default().fg(theme::active().dim));
    let mut spans = vec![
        Span::styled(
            "● ",
            Style::default()
                .fg(status_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("在线 {name}"),
            Style::default()
                .fg(theme::active().fg)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if let Some(status_text) = status_text {
        spans.push(dot());
        spans.push(Span::styled(
            status_text.to_owned(),
            Style::default()
                .fg(status_color)
                .add_modifier(Modifier::BOLD),
        ));
    }
    spans.push(dot());
    spans.push(Span::styled(
        format!("主机 {}", snapshot.hosts.len()),
        Style::default().fg(theme::active().muted),
    ));
    let width = spans
        .iter()
        .map(|span| display_width(&span.content))
        .sum::<usize>();
    Some((spans, width))
}

/// Build the shared left part of the top row starting at `start_x`: title,
/// connection status, and the optional compressed online-service hint.
/// Returns the spans plus clickable rects for the status and online segments.
fn header_left_spans(
    state: &AppState,
    status_formatted: &str,
    status_color: Color,
    start_x: u16,
    y: u16,
    max_x: u16,
) -> (Vec<Span<'static>>, Option<Rect>, Option<Rect>) {
    let sep = || Span::styled(" │ ", Style::default().fg(theme::active().dim));
    let title_color = if state.connection.is_connected() {
        theme::active().accent
    } else {
        theme::active().dim
    };
    let mut spans = vec![
        Span::styled(
            " Ait TUI ",
            Style::default()
                .fg(title_color)
                .add_modifier(Modifier::BOLD),
        ),
        sep(),
    ];
    let mut x = start_x as usize + display_width(" Ait TUI ") + display_width(" │ ");
    let max_x = max_x as usize;

    let status_width = display_width(status_formatted);
    let header_status =
        (x < max_x).then(|| Rect::new(x as u16, y, status_width.min(max_x - x) as u16, 1));
    let mut status_style = Style::default()
        .fg(status_color)
        .add_modifier(Modifier::BOLD);
    if state.is_hovered(&ClickKind::HeaderStatus) {
        status_style = status_style.add_modifier(Modifier::UNDERLINED);
    }
    spans.push(Span::styled(status_formatted.to_owned(), status_style));
    x += status_width;

    let mut online_header = None;
    if let Some((online_spans, online_width)) = online_service_spans(state) {
        spans.push(sep());
        x += display_width(" │ ");
        let visible = online_width.min(max_x.saturating_sub(x));
        if visible > 0 {
            online_header = Some(Rect::new(x as u16, y, visible as u16, 1));
        }
        let online_hovered = state.is_hovered(&ClickKind::OnlineHeader);
        spans.extend(online_spans.into_iter().map(|mut span| {
            if online_hovered {
                span.style = span.style.add_modifier(Modifier::UNDERLINED);
            }
            span
        }));
    }
    (spans, header_status, online_header)
}

fn process_count_labels(state: &AppState) -> (String, String) {
    match state.header_process_counts() {
        Some((processes, working)) => (processes.to_string(), working.to_string()),
        None => ("-".to_owned(), "-".to_owned()),
    }
}

fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|span| display_width(&span.content)).sum()
}

/// `Agents: <all> / <live> / <working>` header segment with distinct colors
/// and per-number hover targets.
fn header_count_spans(
    state: &AppState,
    prefix: &str,
    include_workspaces: bool,
    start_x: u16,
    y: u16,
    max_x: u16,
) -> (Vec<Span<'static>>, Vec<(ClickKind, Rect)>) {
    let (processes, working) = process_count_labels(state);
    let label_style = Style::default().fg(theme::active().fg);
    let separator_style = Style::default().fg(theme::active().dim);
    let count_style = |color: Color, kind: &ClickKind| {
        let mut style = Style::default().fg(color);
        if state.is_hovered(kind) {
            style = style.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
        }
        style
    };
    let mut spans = Vec::new();
    let mut rects = Vec::new();
    let mut x = start_x as usize;
    let max_x = max_x as usize;
    let mut push = |text: String, style: Style, kind: Option<ClickKind>| {
        let width = display_width(&text);
        if let Some(kind) = kind
            && x < max_x
        {
            let visible = width.min(max_x - x);
            if visible > 0 {
                rects.push((kind, Rect::new(x as u16, y, visible as u16, 1)));
            }
        }
        spans.push(Span::styled(text, style));
        x += width;
    };
    push(prefix.to_owned(), label_style, None);
    push(
        state.agents.len().to_string(),
        count_style(theme::active().accent, &ClickKind::HeaderAgentsCount),
        Some(ClickKind::HeaderAgentsCount),
    );
    push(" / ".to_owned(), separator_style, None);
    push(
        processes,
        count_style(theme::active().success, &ClickKind::HeaderProcessCount),
        Some(ClickKind::HeaderProcessCount),
    );
    push(" / ".to_owned(), separator_style, None);
    push(
        working,
        count_style(theme::active().warning, &ClickKind::HeaderWorkingCount),
        Some(ClickKind::HeaderWorkingCount),
    );
    if include_workspaces {
        push(
            format!("  Workspaces:{}", state.workspaces.len()),
            label_style,
            None,
        );
    }
    (spans, rects)
}

fn render_header(frame: &mut Frame, area: Rect, state: &mut AppState) -> Option<Rect> {
    // Connected is the normal state, so it shows only the daemon version;
    // the transitional/error states keep their words.
    let (status_label, status_color) = match &state.connection {
        ConnectionStatus::Connected { version } => (format!("v{version}"), theme::active().success),
        ConnectionStatus::Connecting => (state.connection.short_label(), theme::active().warning),
        ConnectionStatus::Disconnected { .. } => {
            (state.connection.short_label(), theme::active().danger)
        }
    };
    if area.width == 0 || area.height == 0 {
        return None;
    }

    let pending = state.total_pending_permissions();
    let mut badge_style = if pending > 0 {
        Style::default()
            .fg(theme::active().warning)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::active().dim)
    };
    if pending > 0 && state.is_hovered(&ClickKind::PendingBadge) {
        badge_style.bg = Some(theme::active().hover_bg);
        badge_style.fg = Some(theme::active().hover_fg);
    }
    let badge_text = if pending > 0 {
        format!("! {pending} Pending Approval")
    } else {
        "! 0 Pending Approval".to_owned()
    };

    if area.width > 84 {
        let right_width = (badge_text.chars().count() as u16 + 1).min(area.width / 2);
        let [left_area, right_area] =
            Layout::horizontal([Constraint::Min(20), Constraint::Length(right_width)]).areas(area);
        let status_formatted = format!("[{status_label}]");
        let (mut spans, header_status, online_header) = header_left_spans(
            state,
            &status_formatted,
            status_color,
            left_area.x,
            left_area.y,
            left_area.x + left_area.width,
        );
        state.layout.header_status = header_status;
        state.layout.online_header = online_header;
        state
            .layout
            .hit_map
            .push_opt(HitLayer::Overlay, header_status, ClickKind::HeaderStatus);
        state
            .layout
            .hit_map
            .push_opt(HitLayer::Overlay, online_header, ClickKind::OnlineHeader);
        let counts_x = left_area.x.saturating_add(spans_width(&spans) as u16);
        let (count_spans, count_rects) = header_count_spans(
            state,
            " │ Agents: ",
            true,
            counts_x,
            left_area.y,
            left_area.x + left_area.width,
        );
        spans.extend(count_spans);
        for (kind, rect) in count_rects {
            state.layout.hit_map.push(HitLayer::Overlay, rect, kind);
        }
        frame.render_widget(Paragraph::new(Line::from(spans)), left_area);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(badge_text, badge_style)))
                .alignment(ratatui::layout::Alignment::Right),
            right_area,
        );
        if pending > 0 {
            state
                .layout
                .hit_map
                .push(HitLayer::Overlay, right_area, ClickKind::PendingBadge);
        }
        Some(right_area)
    } else {
        let status_formatted = format!("[{status_label}]");
        let (mut spans, header_status, online_header) = header_left_spans(
            state,
            &status_formatted,
            status_color,
            area.x,
            area.y,
            area.x + area.width,
        );
        state.layout.header_status = header_status;
        state.layout.online_header = online_header;
        state
            .layout
            .hit_map
            .push_opt(HitLayer::Overlay, header_status, ClickKind::HeaderStatus);
        state
            .layout
            .hit_map
            .push_opt(HitLayer::Overlay, online_header, ClickKind::OnlineHeader);
        let counts_x = area.x.saturating_add(spans_width(&spans) as u16);
        let (count_spans, count_rects) = header_count_spans(
            state,
            " Agents: ",
            false,
            counts_x,
            area.y,
            area.x + area.width,
        );
        spans.extend(count_spans);
        for (kind, rect) in count_rects {
            state.layout.hit_map.push(HitLayer::Overlay, rect, kind);
        }
        spans.push(Span::raw(" "));
        spans.push(Span::styled(format!("!{pending}"), badge_style));
        frame.render_widget(Paragraph::new(Line::from(spans)), area);
        None
    }
}

fn render_agent_tabs(frame: &mut Frame, area: Rect, state: &mut AppState) {
    let ws_title = state
        .current_workspace()
        .map(|w| w.display_name().to_owned())
        .or_else(|| {
            (state.selected_workspace.as_deref() == Some(crate::state::OTHER_WORKSPACE_ID))
                .then(|| "Other Agents".to_owned())
        })
        .unwrap_or_else(|| "(no workspace)".to_owned());
    let agents: Vec<_> = state.current_workspace_tabs();
    let header_title = format!(
        " {ws_title} · {} Tab(s) [h/l · 1-9 · Alt+h/l] ",
        agents.len()
    );
    let block = Block::bordered()
        .title(Span::styled(
            fit_text(&header_title, area.width.saturating_sub(2) as usize),
            Style::default()
                .fg(theme::active().accent)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(theme::active().dim));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let new_btn_label = " [+] ";
    let new_btn_w = display_width(new_btn_label);
    let max_tabs_width = (inner.width as usize).saturating_sub(new_btn_w + 1);

    let selected_idx = state
        .selected_agent
        .as_deref()
        .and_then(|id| agents.iter().position(|a| a.id == id))
        .unwrap_or(0);
    let max_tab_title = 20usize;
    let tabs: Vec<(String, String, Color, bool)> = agents
        .iter()
        .enumerate()
        .map(|(idx, agent)| {
            let (sym, color) = status_symbol(agent);
            let prefix = if agent.parent_agent_id.is_some() || agent.is_bot_dispatched() {
                "↳ "
            } else {
                ""
            };
            let title = fit_text(&agent.display_title(), max_tab_title);
            let label = format!(" {sym} {prefix}{title} × ");
            (agent.id.clone(), label, color, idx == selected_idx)
        })
        .collect();

    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut cursor_x = inner.x;

    if tabs.is_empty() {
        let empty_text = " (no agents — press n or click [+]) ";
        let fitted = fit_text(empty_text, max_tabs_width);
        let w = display_width(&fitted) as u16;
        spans.push(Span::styled(
            fitted,
            Style::default().fg(theme::active().dim),
        ));
        cursor_x = cursor_x.saturating_add(w);
    } else {
        let selected_idx = selected_idx.min(tabs.len() - 1);

        // Pick a visible slice that always includes `selected_idx`.
        let mut start = 0usize;
        let mut end = tabs.len();
        let total_w = |s: usize, e: usize| -> usize {
            tabs[s..e]
                .iter()
                .map(|(_, label, _, _)| display_width(label) + 1)
                .sum()
        };
        while start < selected_idx && total_w(start, end) > max_tabs_width {
            start += 1;
        }
        while end > selected_idx + 1 && total_w(start, end) > max_tabs_width {
            end -= 1;
        }

        let has_left = start > 0;
        let has_right = end < tabs.len();
        if has_left && max_tabs_width >= 2 {
            spans.push(Span::styled("‹ ", Style::default().fg(theme::active().dim)));
            cursor_x = cursor_x.saturating_add(2);
        }

        let limit_x =
            inner.x + (max_tabs_width as u16).saturating_sub(if has_right { 2 } else { 0 });
        for (agent_id, label, color, active) in &tabs[start..end] {
            let avail = limit_x.saturating_sub(cursor_x) as usize;
            if avail == 0 {
                break;
            }
            let rendered = fit_text(label, avail);
            let w = display_width(&rendered) as u16;
            let base_style = if *active {
                Style::default()
                    .bg(theme::active().accent)
                    .fg(theme::active().on_accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .bg(theme::active().tab_inactive_bg)
                    .fg(*color)
            };
            let hover_style = |mut style: Style| {
                style.bg = Some(theme::active().hover_bg);
                style.fg = Some(theme::active().hover_fg);
                style
            };
            let hover_tab = state.is_hovered(&ClickKind::TabSelect(agent_id.clone()));
            let hover_close = state.is_hovered(&ClickKind::TabClose(agent_id.clone()));
            let rect = Rect::new(cursor_x, inner.y, w, 1);
            state.layout.tab_items.push((rect, agent_id.clone()));
            state
                .layout
                .hit_map
                .push(HitLayer::Base, rect, ClickKind::TabSelect(agent_id.clone()));
            if rendered.ends_with("× ") && w >= 2 {
                let close_rect = Rect::new(cursor_x + w - 2, inner.y, 2, 1);
                state
                    .layout
                    .tab_close_buttons
                    .push((close_rect, agent_id.clone()));
                state.layout.hit_map.push(
                    HitLayer::Overlay,
                    close_rect,
                    ClickKind::TabClose(agent_id.clone()),
                );
                let main = &rendered[..rendered.len() - "× ".len()];
                let main_style = if hover_tab {
                    hover_style(base_style)
                } else {
                    base_style
                };
                let close_style = if hover_close || hover_tab {
                    hover_style(base_style)
                } else {
                    base_style
                };
                spans.push(Span::styled(main.to_owned(), main_style));
                spans.push(Span::styled("× ".to_owned(), close_style));
            } else {
                spans.push(Span::styled(
                    rendered,
                    if hover_tab {
                        hover_style(base_style)
                    } else {
                        base_style
                    },
                ));
            }
            cursor_x = cursor_x.saturating_add(w);
            if cursor_x < limit_x {
                spans.push(Span::raw(" "));
                cursor_x = cursor_x.saturating_add(1);
            }
        }

        if has_right && cursor_x + 2 <= inner.x + inner.width {
            spans.push(Span::styled("› ", Style::default().fg(theme::active().dim)));
            cursor_x = cursor_x.saturating_add(2);
        }
    }

    if cursor_x + (new_btn_w as u16) <= inner.x + inner.width {
        let btn_rect = Rect::new(cursor_x, inner.y, new_btn_w as u16, 1);
        state.layout.tab_new_button = Some(btn_rect);
        state
            .layout
            .hit_map
            .push(HitLayer::Overlay, btn_rect, ClickKind::TabNew);
        let mut btn_style = Style::default()
            .fg(theme::active().accent)
            .add_modifier(Modifier::BOLD);
        if state.is_hovered(&ClickKind::TabNew) {
            btn_style.bg = Some(theme::active().hover_bg);
            btn_style.fg = Some(theme::active().hover_fg);
        }
        spans.push(Span::styled(new_btn_label, btn_style));
    }

    frame.render_widget(Paragraph::new(Line::from(spans)), inner);
}

fn render_conversation_area(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
    insert_active: bool,
) {
    if state.is_bot_tab_active() {
        let focused = state.focus == Focus::Timeline && !insert_active;
        let (tickets_btn, settings_btn) = bot::render_bot_chat(frame, area, state, focused);
        state.layout.bot_tickets_button = tickets_btn;
        state.layout.bot_settings_button = settings_btn;
        state
            .layout
            .hit_map
            .push_opt(HitLayer::Overlay, tickets_btn, ClickKind::BotTicketsButton);
        state.layout.hit_map.push_opt(
            HitLayer::Overlay,
            settings_btn,
            ClickKind::BotSettingsButton,
        );
    } else {
        let timeline_rows = render_timeline_area(frame, area, state, insert_active);
        let agent_id = state.current_agent().map(|agent| agent.id.clone());
        {
            let hit_map = &mut state.layout.hit_map;
            for (index, (rect, _)) in timeline_rows.file_links.iter().enumerate() {
                hit_map.push(HitLayer::Overlay, *rect, ClickKind::FileLink(index));
            }
            if let Some((rect, index)) = timeline_rows.rewind_button {
                hit_map.push(HitLayer::Overlay, rect, ClickKind::TimelineRewind(index));
            }
            if let Some((rect, index)) = timeline_rows.fork_button {
                hit_map.push(HitLayer::Overlay, rect, ClickKind::TimelineFork(index));
            }
            for (rect, index) in &timeline_rows.copy_buttons {
                hit_map.push(HitLayer::Overlay, *rect, ClickKind::TimelineCopyReply(*index));
            }
            if let (Some(rect), Some(agent_id)) = (timeline_rows.agent_id_button, agent_id) {
                hit_map.push(HitLayer::Overlay, rect, ClickKind::AgentIdCopy(agent_id));
            }
            hit_map.push_opt(
                HitLayer::Overlay,
                timeline_rows.status_click,
                ClickKind::QueuedStatus,
            );
            for (y, start, end) in &timeline_rows.collapsed {
                hit_map.push(
                    HitLayer::Base,
                    inner_row_rect(area, *y),
                    ClickKind::TimelineCollapsed {
                        start: *start,
                        end: *end,
                    },
                );
            }
            for (y, index, is_tool) in &timeline_rows.items {
                hit_map.push(
                    HitLayer::Base,
                    inner_row_rect(area, *y),
                    ClickKind::TimelineEntry {
                        index: *index,
                        is_tool: *is_tool,
                    },
                );
            }
        }
        state.layout.timeline_rows = timeline_rows.items;
        state.layout.timeline_collapsed_rows = timeline_rows.collapsed;
        state.layout.timeline_rewind_button = timeline_rows.rewind_button;
        state.layout.timeline_fork_button = timeline_rows.fork_button;
        state.layout.timeline_copy_buttons = timeline_rows.copy_buttons;
        state.layout.file_links = timeline_rows.file_links;
        state.layout.agent_id_button = timeline_rows.agent_id_button;
    }
}

fn render_timeline_area(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
    insert_active: bool,
) -> timeline::TimelineRenderRows {
    let agent_id = state.selected_agent.clone();
    let mut view = agent_id
        .as_ref()
        .map(|id| state.timeline_views.remove(id).unwrap_or_default())
        .unwrap_or_default();
    let can_rewind = state
        .current_agent()
        .is_some_and(|agent| state.can_rewind_agent(agent));
    let can_fork = state
        .current_agent()
        .is_some_and(|agent| state.can_fork_agent(agent));
    let rows = timeline::render_timeline(
        frame,
        area,
        state.current_agent(),
        state.current_timeline(),
        state.timeline_mode,
        &state.settings.appearance,
        &mut view,
        state.focus == Focus::Timeline && !insert_active,
        can_rewind,
        can_fork,
        state.animation_tick,
        state.hover_target.as_ref(),
        &state.status_message,
    );
    if let Some(id) = agent_id {
        state.timeline_views.insert(id, view);
    }
    rows
}

fn permission_bar_summary_lines(
    permission: &crate::client::protocol::PendingPermission,
    inner_width: usize,
    max_lines: usize,
) -> Vec<String> {
    let text_width = inner_width.saturating_sub(2).max(1);
    let max_lines = max_lines.max(1);
    let summary = if permission.is_plan() {
        let mut detail = permission.header_title();
        detail.push_str(" [Pending approval]");
        if let Some(description) = permission
            .description
            .as_deref()
            .filter(|d| !d.trim().is_empty() && !detail.contains(*d))
        {
            detail.push_str(" — ");
            detail.push_str(description);
        }
        detail
    } else {
        permission.bar_summary()
    };
    let wrapped = crate::ui::timeline::wrap_text(&summary, text_width);
    if wrapped.is_empty() {
        return vec![String::new()];
    }
    if wrapped.len() <= max_lines {
        return wrapped;
    }
    let mut out = wrapped[..max_lines - 1].to_vec();
    let rest = wrapped[max_lines - 1..].join(" ");
    out.push(fit_text(&rest, text_width));
    out
}

fn render_permission(frame: &mut Frame, area: Rect, state: &mut AppState) {
    let total = state.total_pending_permissions();
    let current_pos = state.current_permission_position();
    if let Some((agent, permission)) = state.current_permission() {
        let agent_title = agent.display_title();
        if let Some(form) = permission.question_form() {
            let first_question = form
                .questions
                .first()
                .map(|q| q.question.clone())
                .unwrap_or_else(|| permission.display_title());
            let q_count = form.questions.len();
            let block = Block::bordered()
                .title(Span::styled(
                    " ! QUESTION ",
                    Style::default()
                        .fg(theme::active().warning)
                        .add_modifier(Modifier::BOLD),
                ))
                .border_style(Style::default().fg(theme::active().warning));
            let inner = block.inner(area);
            frame.render_widget(block, area);
            if inner.height == 0 || inner.width == 0 {
                return;
            }
            let width = inner.width as usize;
            let headline = if q_count > 1 {
                format!("{first_question} ({q_count} questions)")
            } else {
                first_question
            };
            let line1 = Line::from(vec![
                Span::styled(
                    "?",
                    Style::default()
                        .fg(theme::active().accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
                Span::styled(
                    fit_text(&headline, width.saturating_sub(2)),
                    Style::default()
                        .fg(theme::active().warning)
                        .add_modifier(Modifier::BOLD),
                ),
            ]);
            let answer_label = "[y] Answer";
            let next_label = "[p] Next pending";
            let plain_style = Style::default().fg(theme::active().fg);
            let mut answer_style = Style::default()
                .fg(theme::active().accent)
                .add_modifier(Modifier::BOLD);
            if state.is_hovered(&ClickKind::PermissionQuestionOpen) {
                answer_style.bg = Some(theme::active().hover_bg);
                answer_style.fg = Some(theme::active().hover_fg);
            }
            let mut next_style = plain_style;
            if state.is_hovered(&ClickKind::PermissionNext) {
                next_style.bg = Some(theme::active().hover_bg);
                next_style.fg = Some(theme::active().hover_fg);
            }
            let count_suffix = match current_pos {
                Some((pos, count)) if count > 1 => {
                    format!("   Agent: {agent_title} ({pos}/{count}, {total} pending)")
                }
                _ => format!("   Agent: {agent_title} ({total} pending)"),
            };
            let segments = [
                (answer_label.to_owned(), answer_style),
                ("   ".to_owned(), plain_style),
                (next_label.to_owned(), next_style),
                (count_suffix, plain_style),
            ];
            let mut line2_spans = Vec::new();
            let mut used = 0usize;
            for (text, style) in segments {
                if used >= width {
                    break;
                }
                let clipped = fit_text(&text, width - used);
                let w = display_width(&clipped);
                let truncated = clipped != text && clipped.ends_with('…');
                line2_spans.push(Span::styled(clipped, style));
                used += w;
                if truncated {
                    break;
                }
            }
            let line2 = Line::from(line2_spans);
            frame.render_widget(Paragraph::new(vec![line1, line2]), inner);
            // Whole bar opens the question form; `[p] Next pending` is an
            // Overlay target so it still wins over this Base target.
            state.layout.permission_question_open = Some(inner);
            state
                .layout
                .hit_map
                .push(HitLayer::Base, inner, ClickKind::PermissionQuestionOpen);
            if inner.height >= 2 {
                let btn_y = inner.y + 1;
                let next_x = inner.x.saturating_add(answer_label.len() as u16 + 3);
                if next_x < inner.x + inner.width {
                    let next_w = (next_label.len() as u16).min(inner.x + inner.width - next_x);
                    let rect = Rect::new(next_x, btn_y, next_w, 1);
                    state.layout.permission_next = Some(rect);
                    state
                        .layout
                        .hit_map
                        .push(HitLayer::Overlay, rect, ClickKind::PermissionNext);
                }
            }
            return;
        }
        let is_plan = permission.is_plan();
        let extra_actions = permission.extra_action_count();
        let allow_action_label = permission
            .preferred_action(true)
            .map(|a| a.label)
            .filter(|l| !l.trim().is_empty())
            .unwrap_or_else(|| {
                if is_plan {
                    "Implement".to_owned()
                } else {
                    "Allow".to_owned()
                }
            });
        let deny_action_label = permission
            .preferred_action(false)
            .map(|a| a.label)
            .filter(|l| !l.trim().is_empty())
            .unwrap_or_else(|| {
                if is_plan {
                    "Dismiss".to_owned()
                } else {
                    "Deny".to_owned()
                }
            });
        let border_color = if is_plan {
            theme::active().accent
        } else {
            theme::active().warning
        };
        let bar_title = if is_plan {
            " ! PLAN APPROVAL ".to_owned()
        } else if !permission.kind.is_empty() && permission.kind != "other" {
            format!(" ! PERMISSION · {} ", permission.kind)
        } else if !permission.name.is_empty() {
            format!(" ! PERMISSION · {} ", permission.name)
        } else {
            " ! PERMISSION REQUIRED ".to_owned()
        };
        let block = Block::bordered()
            .title(Span::styled(
                bar_title,
                Style::default()
                    .fg(border_color)
                    .add_modifier(Modifier::BOLD),
            ))
            .border_style(Style::default().fg(border_color));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        if inner.height == 0 || inner.width == 0 {
            return;
        }
        let width = inner.width as usize;
        let max_summary_lines = if is_plan {
            1
        } else {
            inner.height.saturating_sub(1).clamp(1, 2) as usize
        };
        let summary_lines = permission_bar_summary_lines(permission, width, max_summary_lines);
        let mut summary_style = Style::default()
            .fg(border_color)
            .add_modifier(Modifier::BOLD);
        if state.is_hovered(&ClickKind::PermissionDetails) {
            summary_style.bg = Some(theme::active().hover_bg);
            summary_style.fg = Some(theme::active().hover_fg);
        }
        let mut all_lines = Vec::with_capacity(summary_lines.len() + 1);
        for (idx, text) in summary_lines.iter().enumerate() {
            if idx == 0 {
                all_lines.push(Line::from(vec![
                    Span::styled(
                        "!",
                        Style::default()
                            .fg(theme::active().danger)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(" "),
                    Span::styled(text.clone(), summary_style),
                ]));
            } else {
                all_lines.push(Line::from(vec![
                    Span::raw("  "),
                    Span::styled(text.clone(), summary_style),
                ]));
            }
        }
        let allow_label = format!("[y] {allow_action_label}");
        let deny_label = format!("[d] {deny_action_label}");
        let details_label = if extra_actions > 0 {
            format!("[Enter] Details (+{extra_actions})")
        } else {
            "[Enter] Details".to_owned()
        };
        let next_label = "[p] Next".to_owned();
        let plain_style = Style::default().fg(theme::active().fg);
        let button_style = |kind: ClickKind, base: Style| {
            let mut style = base;
            if state.is_hovered(&kind) {
                style.bg = Some(theme::active().hover_bg);
                style.fg = Some(theme::active().hover_fg);
            }
            style
        };
        let count_suffix = match current_pos {
            Some((pos, count)) if count > 1 => {
                format!("  Agent: {agent_title} ({pos}/{count}, {total} pending)")
            }
            _ => format!("  Agent: {agent_title} ({total} pending)"),
        };
        let segments: [(String, Style, Option<ClickKind>); 8] = [
            (
                allow_label,
                button_style(
                    ClickKind::PermissionAllow,
                    Style::default().fg(theme::active().success),
                ),
                Some(ClickKind::PermissionAllow),
            ),
            ("  ".to_owned(), plain_style, None),
            (
                deny_label,
                button_style(
                    ClickKind::PermissionDeny,
                    Style::default().fg(theme::active().danger),
                ),
                Some(ClickKind::PermissionDeny),
            ),
            ("  ".to_owned(), plain_style, None),
            (
                details_label,
                button_style(
                    ClickKind::PermissionDetails,
                    Style::default()
                        .fg(theme::active().accent)
                        .add_modifier(Modifier::BOLD),
                ),
                None,
            ),
            ("  ".to_owned(), plain_style, None),
            (
                next_label,
                button_style(ClickKind::PermissionNext, plain_style),
                Some(ClickKind::PermissionNext),
            ),
            (count_suffix, plain_style, None),
        ];
        let mut line2_spans = Vec::new();
        let mut used = 0usize;
        let btn_y = inner.y.saturating_add(summary_lines.len() as u16);
        for (text, style, click_kind) in segments {
            if used >= width {
                break;
            }
            let clipped = fit_text(&text, width - used);
            let w = display_width(&clipped);
            let truncated = clipped != text && clipped.ends_with('…');
            if btn_y < inner.y + inner.height && w > 0 {
                let rect = Rect::new(inner.x.saturating_add(used as u16), btn_y, w as u16, 1);
                match click_kind {
                    Some(ClickKind::PermissionAllow) => {
                        state.layout.permission_allow = Some(rect);
                        state.layout.hit_map.push(
                            HitLayer::Overlay,
                            rect,
                            ClickKind::PermissionAllow,
                        );
                    }
                    Some(ClickKind::PermissionDeny) => {
                        state.layout.permission_deny = Some(rect);
                        state.layout.hit_map.push(
                            HitLayer::Overlay,
                            rect,
                            ClickKind::PermissionDeny,
                        );
                    }
                    Some(ClickKind::PermissionNext) => {
                        state.layout.permission_next = Some(rect);
                        state.layout.hit_map.push(
                            HitLayer::Overlay,
                            rect,
                            ClickKind::PermissionNext,
                        );
                    }
                    _ => {}
                }
            }
            line2_spans.push(Span::styled(clipped, style));
            used += w;
            if truncated {
                break;
            }
        }
        all_lines.push(Line::from(line2_spans));
        frame.render_widget(Paragraph::new(all_lines), inner);
        // Whole bar opens the details modal; Allow/Deny/Next are Overlay
        // targets so those buttons still trigger directly.
        state.layout.permission_details = Some(inner);
        state
            .layout
            .hit_map
            .push(HitLayer::Base, inner, ClickKind::PermissionDetails);
    } else if total > 0 {
        let block = Block::bordered()
            .title(Span::styled(
                " ! Pending Approval ",
                Style::default()
                    .fg(theme::active().warning)
                    .add_modifier(Modifier::BOLD),
            ))
            .border_style(Style::default().fg(theme::active().warning));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        if inner.height > 0 && inner.width > 0 {
            let text =
                format!("! {total} pending approval(s) on other agents — press p or click to jump");
            let mut style = Style::default().fg(theme::active().warning);
            if state.is_hovered(&ClickKind::PermissionNext) {
                style.bg = Some(theme::active().hover_bg);
                style.fg = Some(theme::active().hover_fg);
            }
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    fit_text(&text, inner.width as usize),
                    style,
                ))),
                inner,
            );
            state.layout.permission_next = Some(inner);
            state
                .layout
                .hit_map
                .push(HitLayer::Overlay, inner, ClickKind::PermissionNext);
        }
    }
}

fn render_status(frame: &mut Frame, area: Rect, state: &mut AppState) {
    let running = state.current_agent_running();
    let hints = match state.mode {
        InputMode::Insert if running => {
            " [Enter]发送 [Ctrl+J]暂存 [Shift/Alt+Enter]换行 [Esc]导航 [Ctrl+C]停止Agent [Ctrl+Q]退出 "
        }
        InputMode::Insert => {
            " [Enter]发送 [Ctrl+J]暂存 [Shift/Alt+Enter]换行 [Esc]导航 [Ctrl+Q]退出 "
        }
        InputMode::Normal if state.focus == Focus::Sidebar && state.is_bot_directory_open() => {
            " [j/k]选择Bot [Enter]打开Bot [r]刷新 [B/Esc]返回工作区 [Tab]切焦点 [?]帮助 [q]退出 "
        }
        InputMode::Normal if state.focus == Focus::Sidebar && state.is_history_open() => {
            " [j/k]选择历史 [Enter]打开 [/]搜索 [Tab]主机 [a]归档 [u]恢复 [r]刷新 [Esc/q]返回工作区 "
        }
        InputMode::Normal if state.focus == Focus::Sidebar && state.is_schedules_open() => {
            " [j/k]选择计划 [Enter]详情 [Space]暂停/恢复 [R]立即运行 [n]新建 [e]编辑 [d]删除 [Esc/q]返回 "
        }
        InputMode::Normal if state.focus == Focus::Sidebar && state.is_task_board_open() => {
            " [j/k]选任务 [Enter/o]打开 [x]停止 [Space]已读 [a]归档 [c]子任务 [Tab]主机 [p]项目 [s]排序 [/]搜索 [Esc/q]返回 "
        }
        InputMode::Normal if state.is_file_tab_active() => {
            " [j/k/↑↓]滚动 [←/→]横滚 [w]折行 [/]搜索 [:]跳行 [n/N]匹配 [v]源码/MD [r]刷新 [e]编辑 [Ctrl+W]关闭 "
        }
        InputMode::Normal if running => {
            " [i]输入 [j/k]工作区 [H/L]切Tab [s]分组 [n]新建 [x/Ctrl+C]停止 [b]侧栏 [r]刷新 [?]帮助 [q]退出 "
        }
        InputMode::Normal if state.current_agent_awaiting_confirmation() => {
            " [y]同意/继续 [d]拒绝 [i]输入 [j/k]工作区 [H/L]切Tab [s]分组 [n]新建 [x]取消/停止 [b]侧栏 [r]刷新 [?]帮助 [q]退出 "
        }
        InputMode::Normal => {
            " [i]输入 [j/k]工作区 [H/L]切Tab [s]分组 [n]新建 [x]取消/停止 [b]侧栏 [r]刷新 [?]帮助 [q]退出 "
        }
    };
    let mode = match state.mode {
        InputMode::Normal => state.focus_label(),
        InputMode::Insert => "INSERT",
    };
    let width = area.width as usize;
    // Keep the bottom hint row intact on narrow terminals or with many pins:
    // hide the badge below 72 columns, drop window labels below 90 columns,
    // and fall back to hiding/compact if the reserved hints would not fit.
    const MIN_STATUS_HINTS_WIDTH: usize = 36;
    let fits =
        |badge_width: usize| badge_width > 0 && badge_width + 1 + MIN_STATUS_HINTS_WIDTH <= width;
    let compact_badge =
        || usage::status_badge_spans(state, false).filter(|(_, badge_width)| fits(*badge_width));
    let badge = if width >= 90 {
        let full = usage::status_badge_spans(state, true);
        if full
            .as_ref()
            .is_some_and(|(_, badge_width)| fits(*badge_width))
        {
            full
        } else {
            compact_badge()
        }
    } else if width >= 72 {
        compact_badge()
    } else {
        None
    };
    let badge_width = badge
        .as_ref()
        .map(|(_, badge_width)| *badge_width)
        .unwrap_or(0);
    let gap = usize::from(badge_width > 0 && width > badge_width);
    let hints_width = width.saturating_sub(badge_width + gap);
    let text = if width > 70 {
        hints.to_owned()
    } else {
        format!("{hints} [{mode}]")
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            fit_text(&text, hints_width),
            Style::default().fg(theme::active().muted),
        ))),
        Rect::new(area.x, area.y, hints_width as u16, area.height.min(1)),
    );
    if let Some((spans, badge_width)) = badge {
        let badge_area = Rect::new(
            area.x
                .saturating_add(area.width.saturating_sub(badge_width as u16)),
            area.y,
            badge_width as u16,
            1,
        );
        let mut line = Line::from(spans);
        if state.is_hovered(&ClickKind::StatusUsageBadge) {
            apply_line_hover_bg(&mut line, badge_width, true);
        }
        frame.render_widget(Paragraph::new(line).alignment(Alignment::Right), badge_area);
        state.layout.status_usage_badge = Some(badge_area);
        state
            .layout
            .hit_map
            .push(HitLayer::Overlay, badge_area, ClickKind::StatusUsageBadge);
    }
}

trait FocusLabel {
    fn focus_label(&self) -> &'static str;
}

impl FocusLabel for AppState {
    fn focus_label(&self) -> &'static str {
        match self.focus {
            Focus::Sidebar => "SIDEBAR",
            Focus::Timeline => "TIMELINE",
        }
    }
}

#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod tests;
