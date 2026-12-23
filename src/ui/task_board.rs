use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::state::{
    AppState, ClickKind, StatusBucket, TaskBoardConfirmArchive, TaskBoardFocus,
};
use crate::task_board::{
    TaskLane, TaskListRow, filter_task_board, flatten_visible_rows, lane_counts,
    task_awaiting_confirmation, task_lane,
};
use crate::ui::composer::{cursor_line_spans, display_width};
use crate::ui::sidebar::{SidebarRenderResult, fit_text, render_top_menu};
use crate::ui::apply_line_hover_bg;

fn char_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(0)
}

fn bucket_glyph(bucket: StatusBucket) -> (&'static str, Color) {
    match bucket {
        StatusBucket::NeedsInput => ("!", Color::Yellow),
        StatusBucket::Failed => ("✕", Color::Red),
        StatusBucket::Attention => ("◈", Color::Magenta),
        StatusBucket::Running => ("●", Color::Green),
        StatusBucket::Done => ("○", Color::Gray),
    }
}

fn lane_color(lane: TaskLane) -> Color {
    match lane {
        TaskLane::NeedsAction => Color::Yellow,
        TaskLane::Running => Color::Green,
        TaskLane::Review => Color::Magenta,
        TaskLane::Done => Color::DarkGray,
    }
}

fn pad_selected_line(line: &mut Line<'static>, width: usize) {
    let used: usize = line
        .spans
        .iter()
        .map(|span| display_width(&span.content))
        .sum();
    if used < width {
        line.spans.push(Span::styled(
            " ".repeat(width - used),
            Style::default().bg(Color::DarkGray),
        ));
    }
}

fn push_task_row_lines(
    lines: &mut Vec<Line<'static>>,
    row: &TaskListRow<'_>,
    selected: bool,
    hovered: bool,
    width: usize,
) {
    let task = row.task;
    let (symbol, symbol_color) = bucket_glyph(task.own_bucket);
    let mut badges = String::new();
    let pending = task.agent.pending_count();
    if pending > 0 {
        badges.push_str(&format!(" [!{pending}]"));
    }
    if pending == 0 && task.agent.requires_attention {
        if task_awaiting_confirmation(&task.agent) {
            badges.push_str(" [等待]");
        } else {
            badges.push_str(" [关注]");
        }
    }
    if task.agent.last_error.is_some() || matches!(task.agent.status.as_str(), "error" | "failed") {
        badges.push_str(" [失败]");
    }
    if task.agent.is_bot_dispatched() {
        badges.push_str(" [Bot]");
    }
    if row.depth == 0 && !task.children.is_empty() {
        badges.push_str(&format!(" +{}", task.children.len()));
    }

    let indent = if row.depth > 0 {
        format!("{}↳ ", "  ".repeat(row.depth.saturating_sub(1)))
    } else {
        String::new()
    };
    let prefix = format!("{}{}", if selected { "▶ " } else { "  " }, indent);
    let symbol_text = format!("{symbol} ");
    let symbol_w = display_width(&symbol_text);
    let prefix = fit_text(&prefix, width.saturating_sub(symbol_w));
    let fixed_w = display_width(&prefix) + symbol_w;
    let badge_w = display_width(&badges);
    let title = task.title();

    let selected_bg = selected.then_some(Color::DarkGray);
    let mut prefix_style = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let mut symbol_style = Style::default().fg(symbol_color);
    let mut title_style = if selected {
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };
    let mut badge_style = Style::default().fg(Color::Yellow);
    if let Some(bg) = selected_bg {
        prefix_style.bg = Some(bg);
        symbol_style.bg = Some(bg);
        title_style.bg = Some(bg);
        badge_style.bg = Some(bg);
    }

    let title_budget = width.saturating_sub(fixed_w + badge_w);
    let mut first = vec![
        Span::styled(prefix, prefix_style),
        Span::styled(symbol_text, symbol_style),
    ];
    if title_budget > 0 {
        first.push(Span::styled(fit_text(&title, title_budget), title_style));
        if !badges.is_empty() {
            first.push(Span::styled(badges, badge_style));
        }
    } else {
        let rest_budget = width.saturating_sub(fixed_w);
        first.push(Span::styled(
            fit_text(&format!("{title}{badges}"), rest_budget),
            title_style,
        ));
    }
    let mut title_line = Line::from(first);
    if hovered {
        apply_line_hover_bg(&mut title_line, width, false);
    } else if selected {
        pad_selected_line(&mut title_line, width);
    }
    lines.push(title_line);

    let mut parts: Vec<String> = vec![task.own_bucket.label().to_owned()];
    if let Some(parent) = row.parent_title.as_deref() {
        parts.push(format!("父:{parent}"));
    }
    parts.push(task.workspace_name.clone());
    if task.project_name != task.workspace_name {
        parts.push(task.project_name.clone());
    }
    parts.push(task.host_label.clone());
    if !task.agent.provider.trim().is_empty() {
        let provider = match task.agent.model.as_deref().filter(|model| !model.trim().is_empty()) {
            Some(model) => format!("{}/{model}", task.agent.provider),
            None => task.agent.provider.clone(),
        };
        parts.push(provider);
    }
    let mut meta_style = Style::default().fg(if selected {
        Color::Gray
    } else {
        Color::DarkGray
    });
    if let Some(bg) = selected_bg {
        meta_style.bg = Some(bg);
    }
    let mut meta_line = Line::from(Span::styled(
        fit_text(&format!("  {}", parts.join(" · ")), width),
        meta_style,
    ));
    if hovered {
        apply_line_hover_bg(&mut meta_line, width, false);
    } else if selected {
        pad_selected_line(&mut meta_line, width);
    }
    lines.push(meta_line);
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for raw in text.split('\n') {
        if raw.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut used = 0usize;
        for ch in raw.chars() {
            let w = char_width(ch);
            if !current.is_empty() && used + w > width {
                out.push(std::mem::take(&mut current));
                used = 0;
            }
            current.push(ch);
            used += w;
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn render_confirm_archive(
    frame: &mut Frame,
    area: Rect,
    confirm: &TaskBoardConfirmArchive,
) {
    let width = area.width.max(1);
    let height = area.height.min(11).max(6.min(area.height));
    let rect = Rect {
        x: area.x,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            fit_text(" 归档任务 ", width.saturating_sub(2) as usize),
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Red));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let w = inner.width as usize;
    let mut lines = Vec::new();
    for line in wrap_text(&format!("“{}”", confirm.title), w) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )));
    }
    for line in wrap_text("归档会关闭该 Agent 及其会话。", w) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default().fg(Color::Yellow),
        )));
    }
    lines.push(Line::from(Span::styled(
        fit_text(&format!("主机: {}", confirm.host_label), w),
        Style::default().fg(Color::Gray),
    )));
    lines.push(Line::from(""));
    for line in wrap_text("Enter/y 确认  Esc/n 取消", w) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines.truncate(inner.height as usize);
    frame.render_widget(Paragraph::new(lines), inner);
}

fn footer_hints(panel: &crate::state::TaskBoardModal, body_height: u16) -> Vec<&'static str> {
    if panel.focus == TaskBoardFocus::Search {
        vec!["Enter应用 Esc返回 Ctrl+U清空"]
    } else if body_height >= 14 {
        vec![
            "Enter/o打开 /搜索 r刷新",
            "x停止 Space已读 a归档",
            "Tab主机 p项目 c子任务 s排序 Esc返回",
        ]
    } else if body_height >= 9 {
        vec![
            "Enter/o打开 /搜索 Esc返回",
            "x停止 Space已读 a归档 c子任务",
            "Tab主机 p项目 s排序",
        ]
    } else {
        vec!["Enter/o打开 Esc返回"]
    }
}

pub fn render_task_board_sidebar(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
    focused: bool,
) -> SidebarRenderResult {
    let header = Rect::new(area.x, area.y, area.width, 1.min(area.height));
    let Some(panel) = state.task_board_panel().cloned() else {
        return SidebarRenderResult {
            header,
            ..Default::default()
        };
    };
    let model = state.task_board_model();
    let all_hosts_loaded = state
        .task_board_hosts()
        .iter()
        .all(|host| state.host_registry.agents_loaded(&host.id));
    let loading = model.len() == 0 && !all_hosts_loaded;
    let filters = state.task_board_filters(&panel);
    let visible = filter_task_board(&model.roots, &filters);
    let scope = {
        let mut parts: Vec<String> = Vec::new();
        if panel.host_filter > 0 {
            parts.push(state.task_board_host_filter_label());
        }
        if let Some(project_key) = panel.project_filter.as_deref() {
            parts.push(state.task_board_project_label(project_key));
        }
        parts.join("/")
    };
    let raw_title = if scope.is_empty() {
        format!(" 任务 ({}) ", visible.len())
    } else {
        format!(" 任务 ({}) · {scope} ", visible.len())
    };
    let title = fit_text(&raw_title, area.width.saturating_sub(2) as usize);
    let block = Block::bordered()
        .border_type(crate::ui::focus::focus_border_type(focused))
        .title(Span::styled(title, crate::ui::focus::focus_title_style(focused)))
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

    if let Some(confirm) = panel.confirm_archive.as_ref() {
        render_confirm_archive(frame, body_area, confirm);
        result.task_search = None;
        result.task_rows.clear();
        return result;
    }

    let mut footer_lines: Vec<Line<'static>> = Vec::new();
    if let Some(error) = panel.error.as_deref() {
        footer_lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    for hint in footer_hints(&panel, body_area.height) {
        footer_lines.push(Line::from(Span::styled(
            fit_text(hint, width),
            Style::default().fg(Color::DarkGray),
        )));
    }
    let footer_height = (footer_lines.len() as u16).min(body_area.height.saturating_sub(1));
    footer_lines.truncate(footer_height as usize);
    let footer_area = Rect {
        x: body_area.x,
        y: body_area.y + body_area.height.saturating_sub(footer_height),
        width: body_area.width,
        height: footer_height,
    };
    let mut content_top = body_area.y;
    let mut content_height = body_area.height.saturating_sub(footer_height);

    if content_height > 0 {
        let search_area = Rect {
            x: body_area.x,
            y: content_top,
            width: body_area.width,
            height: 1,
        };
        result.task_search = Some(search_area);
        let prefix = "搜索: ";
        let mut spans = vec![Span::styled(
            prefix,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )];
        let budget = width.saturating_sub(display_width(prefix)).max(1);
        if panel.focus == TaskBoardFocus::Search {
            spans.extend(cursor_line_spans(
                panel.search.text(),
                panel.search.cursor(),
                budget,
                Style::default().fg(Color::White),
            ));
        } else if panel.search.is_empty() {
            spans.push(Span::styled(
                fit_text("按 / 搜索任务", budget),
                Style::default().fg(Color::DarkGray),
            ));
        } else {
            spans.push(Span::styled(
                fit_text(panel.search.text(), budget),
                Style::default().fg(Color::White),
            ));
        }
        let mut line = Line::from(spans);
        if state.is_hovered(&ClickKind::TaskBoardSearch) {
            apply_line_hover_bg(&mut line, width, false);
        }
        frame.render_widget(Paragraph::new(vec![line]), search_area);
        content_top += 1;
        content_height -= 1;
    }

    let content_area = Rect {
        x: body_area.x,
        y: content_top,
        width: body_area.width,
        height: content_height,
    };
    let height = content_area.height as usize;

    {

        let rows = flatten_visible_rows(&visible, panel.show_children);
        let selected = if rows.is_empty() {
            0
        } else {
            panel.selected.min(rows.len() - 1)
        };
        let mut lines: Vec<Line<'static>> = Vec::new();
        let mut line_positions: Vec<(usize, String)> = Vec::new();
        let mut selected_line: Option<usize> = None;
        if rows.is_empty() {
            let (empty_text, hint_text) = if loading
                && panel.applied_search.trim().is_empty()
                && panel.project_filter.is_none()
            {
                ("加载任务中…", "等待主机返回 Agent 列表…")
            } else if !panel.applied_search.trim().is_empty() {
                ("没有匹配的任务", "按 Ctrl+U 清除搜索，或按 / 修改")
            } else if panel.project_filter.is_some() {
                ("该项目暂无任务", "按 p 切换项目，或按 r 刷新")
            } else if panel.host_filter != 0 {
                ("该主机暂无任务", "按 Tab 切换主机，或按 r 刷新")
            } else {
                ("还没有任务", "按 r 刷新，或按 n 新建 Agent")
            };
            lines.push(Line::from(Span::styled(
                fit_text(&format!("  {empty_text}"), width),
                Style::default().fg(Color::Gray),
            )));
            lines.push(Line::from(Span::styled(
                fit_text(&format!("  {hint_text}"), width),
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            let counts = lane_counts(&visible);
            let mut current_lane: Option<TaskLane> = None;
            for (row_index, row) in rows.iter().enumerate() {
                if row.depth == 0 {
                    let lane = task_lane(row.task.bucket);
                    if current_lane != Some(lane) {
                        current_lane = Some(lane);
                        let count = counts
                            .iter()
                            .find(|(item, _)| *item == lane)
                            .map(|(_, count)| *count)
                            .unwrap_or(0);
                        lines.push(Line::from(Span::styled(
                            fit_text(&format!("▍{} ({count})", lane.label()), width),
                            Style::default()
                                .fg(lane_color(lane))
                                .add_modifier(Modifier::BOLD),
                        )));
                    }
                }
                let start_line = lines.len();
                let hovered = state
                    .is_hovered(&ClickKind::TaskBoardRow(row.task.key.clone()));
                push_task_row_lines(
                    &mut lines,
                    row,
                    row_index == selected,
                    hovered,
                    width,
                );
                line_positions.push((start_line, row.task.key.clone()));
                if start_line + 1 < lines.len() {
                    line_positions.push((start_line + 1, row.task.key.clone()));
                }
                if row_index == selected {
                    selected_line = Some(start_line);
                }
            }
        }
        let start = match selected_line {
            Some(line) if height > 0 && line >= height => (line + 2).saturating_sub(height),
            _ => 0,
        };
        let start = start.min(lines.len().saturating_sub(height));
        let visible_lines: Vec<Line<'static>> =
            lines.into_iter().skip(start).take(height).collect();
        frame.render_widget(Paragraph::new(visible_lines), content_area);
        if height > 0 {
            for (line_index, key) in line_positions {
                if line_index >= start && line_index < start + height {
                    let y = content_area.y + (line_index - start) as u16;
                    if y < content_area.y + content_area.height {
                        result.task_rows.push((y, key));
                    }
                }
            }
        }
    }

    frame.render_widget(Paragraph::new(footer_lines), footer_area);
    result
}

#[cfg(test)]
mod tests {
    use crate::state::RpcRequest;
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use crate::client::LOCAL_HOST_ID;
    use crate::client::protocol::{AgentSnapshot, Workspace};
    use crate::command_center::CommandCenterItem;
    use crate::state::{Action, Focus, HostInfo, InputMode};
    use crate::ui::draw;
    use crate::ui::input;

    fn workspace(id: &str, title: &str, host: &str) -> Workspace {
        Workspace {
            id: id.to_owned(),
            project_id: "p1".to_owned(),
            name: title.to_owned(),
            title: Some(title.to_owned()),
            project_display_name: "Ait".to_owned(),
            workspace_directory: "/repo/ait".to_owned(),
            status: "done".to_owned(),
            host_id: host.to_owned(),
            ..Default::default()
        }
    }

    fn agent(
        id: &str,
        title: &str,
        host: &str,
        workspace: &str,
        status: &str,
        updated: &str,
    ) -> AgentSnapshot {
        AgentSnapshot {
            id: id.to_owned(),
            provider: "codex".to_owned(),
            cwd: "/repo/ait".to_owned(),
            workspace_id: Some(workspace.to_owned()),
            model: Some("gpt-5".to_owned()),
            status: status.to_owned(),
            title: Some(title.to_owned()),
            updated_at: Some(updated.to_owned()),
            host_id: host.to_owned(),
            ..Default::default()
        }
    }

    fn task_state() -> AppState {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.connection = crate::state::ConnectionStatus::Connected {
            version: "1.0".to_owned(),
        };
        state.hosts = vec![
            HostInfo {
                id: LOCAL_HOST_ID.to_owned(),
                label: "Local".to_owned(),
                server_id: "srv-local".to_owned(),
                version: None,
            },
            HostInfo {
                id: "node-b".to_owned(),
                label: "RemoteB".to_owned(),
                server_id: "srv-b".to_owned(),
                version: None,
            },
        ];
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![
            FIELD_METHOD.to_owned(),
            crate::task_board::AGENT_ATTENTION_CLEAR_METHOD.to_owned(),
        ]);
        state.workspaces = vec![
            workspace("w1", "ait", LOCAL_HOST_ID),
            workspace("w2", "docs", "node-b"),
        ];
        let mut needs = agent(
            "a-needs",
            "Fix permission",
            LOCAL_HOST_ID,
            "w1",
            "needs_input",
            "2026-12-21T10:00:00Z",
        );
        needs.requires_attention = true;
        needs.attention_reason = Some("permission".to_owned());
        needs.pending_permissions.push(
            crate::client::protocol::PendingPermission::from_value(&serde_json::json!({
                "id": "perm-1",
                "provider": "codex",
                "name": "commandExecution",
                "kind": "tool",
                "title": "Run tests"
            }))
            .expect("permission"),
        );
        let running = agent(
            "a-run",
            "Build feature",
            LOCAL_HOST_ID,
            "w1",
            "running",
            "2026-12-21T11:00:00Z",
        );
        let mut child = agent(
            "a-child",
            "Child helper",
            LOCAL_HOST_ID,
            "w1",
            "running",
            "2026-12-21T12:00:00Z",
        );
        child.parent_agent_id = Some("a-run".to_owned());
        let mut review = agent(
            "a-review",
            "Review diff",
            LOCAL_HOST_ID,
            "w1",
            "idle",
            "2026-12-21T09:00:00Z",
        );
        review.requires_attention = true;
        review.attention_reason = Some("finished".to_owned());
        let failed = agent(
            "a-failed",
            "Broken worker",
            "node-b",
            "w2",
            "error",
            "2026-12-21T08:00:00Z",
        );
        let done = agent(
            "a-done",
            "Ship docs",
            "node-b",
            "w2",
            "idle",
            "2026-12-21T07:00:00Z",
        );
        state.agents = vec![needs, running, child, review, failed, done];
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("a-done".to_owned());
        state.connection = crate::state::ConnectionStatus::Connected {
            version: "1.0".to_owned(),
        };
        state
    }

    const FIELD_METHOD: &str = "agent.list.request";

    fn render_text(state: &mut AppState, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, state)).unwrap();
        let buffer = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..height {
            for x in 0..width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn select_visible_task(state: &mut AppState, id: &str) {
        let suffix = format!("\u{1f}{id}");
        let keys = state.task_board_visible_keys();
        let position = keys
            .iter()
            .position(|key| key.ends_with(&suffix))
            .unwrap_or_else(|| panic!("task {id} not visible in {keys:?}"));
        state.task_board_panel_mut().unwrap().selected = position;
    }

    #[test]
    fn renders_in_left_sidebar_with_menu_order_active_highlight_and_right_pane() {
        let mut state = task_state();
        state.open_task_board();
        for (width, height) in [(120u16, 36u16), (80u16, 24u16)] {
            state.hover_pos = None;
            state.hover_target = None;
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            assert!(state.layout.modal.is_none());
            let tasks_btn = state.layout.sidebar_tasks.expect("tasks menu button");
            let search_btn = state.layout.sidebar_search.expect("search menu button");
            let history_btn = state.layout.sidebar_history.expect("history menu button");
            let schedules_btn = state.layout.sidebar_schedules.expect("schedules menu button");
            let bot_btn = state.layout.sidebar_bot.expect("bot menu button");
            assert!(tasks_btn.x < search_btn.x);
            assert!(search_btn.x < history_btn.x);
            assert!(history_btn.x < schedules_btn.x);
            assert!(schedules_btn.x < bot_btn.x);
            assert_eq!(tasks_btn.y, search_btn.y);
            let buffer = terminal.backend().buffer();
            assert_eq!(buffer[(tasks_btn.x, tasks_btn.y)].bg, Color::Cyan);
            let sidebar = state.layout.sidebar.expect("sidebar");
            let timeline = state.layout.timeline.expect("timeline");
            let composer = state.layout.composer.expect("composer");
            assert!(sidebar.x + sidebar.width <= timeline.x);
            assert!(sidebar.x + sidebar.width <= composer.x);

            let text = render_text(&mut state, width, height);
            let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
            assert!(flat.contains("任务"), "{text}");
            assert!(flat.contains("Needsaction(1)"), "lane header missing:\n{text}");
            if width >= 100 {
                assert!(flat.contains("Running(1)"), "{text}");
                assert!(flat.contains("Review(2)"), "{text}");
                assert!(flat.contains("Done(1)"), "{text}");
                assert!(flat.contains("Fixpermission"), "{text}");
                assert!(flat.contains("[!1]"), "pending badge missing:\n{text}");
                assert!(flat.contains("Childhelper"), "child row missing:\n{text}");
                assert!(flat.contains("Composer"), "right composer missing:\n{text}");
            }
        }
    }

    #[test]
    fn empty_search_filter_and_error_states_render() {
        let mut state = task_state();
        state.agents.clear();
        state.open_task_board();
        let text: String = render_text(&mut state, 120, 36)
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(text.contains("加载任务中"), "{text}");
        state.host_registry.mark_agents_loaded(LOCAL_HOST_ID);
        state.host_registry.mark_agents_loaded("node-b");
        let text: String = render_text(&mut state, 120, 36)
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(text.contains("还没有任务"), "{text}");

        let mut state = task_state();
        state.open_task_board();
        state.task_board_focus_search();
        state.task_board_search_paste("zzz-no-match");
        state.task_board_submit_search();
        let flat: String = render_text(&mut state, 120, 36)
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(flat.contains("没有匹配的任务"), "{flat}");

        state.task_board_clear_search();
        state.task_board_cycle_host_filter(true);
        state.task_board_cycle_project_filter(true);
        state.task_board_cycle_project_filter(true);
        state.task_board_toggle_sort();
        state.task_board_toggle_children();
        if let Some(panel) = state.task_board_panel_mut() {
            panel.error = Some("测试错误".to_owned());
        }
        let text = render_text(&mut state, 80, 24);
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("测试错误"), "{text}");
        // Narrow render stays within sidebar boundaries.
        let sidebar = state.layout.sidebar.expect("sidebar");
        let timeline = state.layout.timeline.expect("timeline");
        assert!(sidebar.x + sidebar.width <= timeline.x);
    }

    #[test]
    fn click_and_enter_jump_to_agent_tab_without_detail_page() {
        let mut state = task_state();
        state.open_task_board();
        let flat: String = render_text(&mut state, 120, 36)
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(flat.contains("Buildfeature"), "{flat}");
        assert!(flat.contains("父:Buildfeature"), "child row shows parent:
{flat}");
        assert!(flat.contains("Childhelper"), "{flat}");

        // Clicking a task row jumps straight to its Agent tab (no detail page).
        let (child_y, child_key) = state
            .layout
            .sidebar_task_rows
            .iter()
            .find(|(_, key)| key.ends_with("a-child"))
            .cloned()
            .expect("child row");
        let sidebar = state.layout.sidebar.expect("sidebar");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, sidebar.x + 2, child_y),
        );
        assert_eq!(state.hover_target, Some(ClickKind::TaskBoardRow(child_key)));
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), sidebar.x + 2, child_y),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("a-child"));
        assert_eq!(state.focus, Focus::Timeline);
        assert!(state.open_subagent_tabs.contains("a-child"));
        assert!(state.is_task_board_open());
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.timeline.set_subscription.request"
                    && params["agentIds"][0] == "a-child"
        )));

        // Returning focus to the sidebar and pressing Enter opens the selected root tab.
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(state.focus, Focus::Sidebar);
        select_visible_task(&mut state, "a-run");
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("a-run"));
        assert_eq!(state.focus, Focus::Timeline);
        assert!(!state.open_subagent_tabs.contains("a-run"));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.timeline.set_subscription.request"
                    && params["agentIds"][0] == "a-run"
        )));

        // Clicking a row in a narrow terminal still opens the tab and keeps layout intact.
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        state.task_board_selection_home();
        let narrow: String = render_text(&mut state, 80, 24)
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(narrow.contains("任务"), "{narrow}");
        let sidebar = state.layout.sidebar.expect("narrow sidebar");
        let timeline = state.layout.timeline.expect("narrow timeline");
        assert!(sidebar.x + sidebar.width <= timeline.x);
    }

    #[test]
    fn list_selection_shortcuts_and_confirm_overlay() {
        let mut state = task_state();
        // `K` opens the panel from Normal mode and focuses Sidebar.
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('K'), KeyModifiers::NONE),
        );
        assert!(state.is_task_board_open());
        assert_eq!(state.focus, Focus::Sidebar);
        render_text(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::ScrollDown, sidebar.x + 2, sidebar.y + 1),
        );
        assert_eq!(state.task_board_panel().unwrap().selected, 1);
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::ScrollUp, sidebar.x + 2, sidebar.y + 1),
        );
        assert_eq!(state.task_board_panel().unwrap().selected, 0);

        // j/k move the selection; the old detail-page shortcuts act on the selected task.
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
        assert!(state.task_board_selected_key().unwrap().ends_with("a-run"));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
        assert!(state.task_board_selected_key().unwrap().ends_with("a-child"));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE));
        assert!(state.task_board_selected_key().unwrap().ends_with("a-run"));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE));
        assert!(state.task_board_selected_key().unwrap().ends_with("a-needs"));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('G'), KeyModifiers::NONE));
        assert!(state.task_board_selected_key().unwrap().ends_with("a-done"));

        // Select a-review and archive with confirmation overlay.
        select_visible_task(&mut state, "a-review");
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
        assert!(state.task_board_panel().unwrap().confirm_archive.is_some());
        let flat: String = render_text(&mut state, 120, 36)
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(flat.contains("归档任务"), "{flat}");
        assert!(flat.contains("Enter/y确认"), "{flat}");
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.task_board_panel().unwrap().confirm_archive.is_none());
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.archive.request" && params["agentId"] == "a-review"
        )));

        // Space clears attention on the selected task.
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == crate::task_board::AGENT_ATTENTION_CLEAR_METHOD
                    && params["agentId"] == "a-review"
        )));

        // x stops a selected running task.
        select_visible_task(&mut state, "a-run");
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.cancel.request" && params["agentId"] == "a-run"
        )));

        // o opens the selected task's Agent tab and focuses Timeline.
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("a-run"));
        assert_eq!(state.focus, Focus::Timeline);
        assert!(actions.iter().any(|action| {
            action.rpc_method() == Some("agent.timeline.set_subscription.request")
        }));

        // K closes the panel from any focus; reopening starts at the same list.
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('K'), KeyModifiers::NONE),
        );
        assert!(!state.is_task_board_open());
    }

    #[test]
    fn search_filter_keys_page_navigation_and_sidebar_click_toggle() {
        let mut state = task_state();
        state.open_task_board();
        render_text(&mut state, 120, 36);
        let tasks_btn = state.layout.sidebar_tasks.expect("tasks button");
        // Clicking active Tasks button toggles it off.
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), tasks_btn.x + 1, tasks_btn.y),
        );
        assert!(!state.is_task_board_open());
        // Clicking again reopens it.
        render_text(&mut state, 120, 36);
        let tasks_btn = state.layout.sidebar_tasks.expect("tasks button");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), tasks_btn.x + 1, tasks_btn.y),
        );
        assert!(state.is_task_board_open());

        // `/` focuses search; typing + Enter filters; Esc in search returns list; Ctrl+U clears.
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
        assert_eq!(
            state.task_board_panel().unwrap().focus,
            TaskBoardFocus::Search
        );
        input::handle_paste(&mut state, "helper");
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            state.task_board_panel().unwrap().applied_search,
            "helper"
        );
        render_text(&mut state, 120, 36);
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        assert!(state.task_board_panel().unwrap().applied_search.is_empty());

        // Filters and toggles via keys.
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(state.task_board_host_filter_id().as_deref(), Some(LOCAL_HOST_ID));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE));
        assert!(state.task_board_panel().unwrap().project_filter.is_some());
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
        assert_eq!(
            state.task_board_panel().unwrap().sort,
            crate::task_board::TaskSort::Oldest
        );
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
        assert!(!state.task_board_panel().unwrap().show_children);
        // Esc returns panel state: first resets filters? no, closes panel when list.
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!state.is_task_board_open());

        // Ctrl+K / Command Center action opens Task Board.
        state.open_command_center();
        let item = state
            .command_center_flat_items()
            .into_iter()
            .find(|item| {
                matches!(
                    item,
                    CommandCenterItem::Action { kind: crate::command_center::CommandActionKind::OpenTaskBoard, .. }
                )
            })
            .expect("task board command center action");
        let _ = state.execute_command_center_item(item);
        assert!(state.is_task_board_open());
        assert!(state.modal.is_none());
        assert_eq!(state.focus, Focus::Sidebar);
        assert_eq!(state.mode, InputMode::Normal);
    }

    #[test]
    fn multiple_pending_badges_show_counts_in_list() {
        let mut state = task_state();
        let second = crate::client::protocol::PendingPermission::from_value(&serde_json::json!({
            "id": "perm-2",
            "provider": "codex",
            "name": "edit",
            "kind": "tool",
            "title": "Edit file"
        }))
        .expect("second permission");
        state
            .agents
            .iter_mut()
            .find(|agent| agent.id == "a-needs")
            .expect("needs agent")
            .pending_permissions
            .push(second);
        state.open_task_board();
        let flat: String = render_text(&mut state, 120, 36)
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(flat.contains("[!2]"), "{flat}");
    }
}
