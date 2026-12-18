pub mod composer;
pub mod input;
pub mod modal;
pub mod sidebar;
pub mod timeline;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use crate::state::{AppState, ConnectionStatus, Focus, InputMode};
use crate::ui::sidebar::fit_text;

pub fn draw(frame: &mut Frame, state: &mut AppState) {
    let area = frame.area();
    if area.width < 20 || area.height < 8 {
        let line = Line::from(Span::styled(
            "Ait TUI: terminal too small",
            Style::default().fg(Color::Yellow),
        ));
        frame.render_widget(Paragraph::new(line), area);
        return;
    }

    let [header_area, body_area, status_area] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .areas(area);

    render_header(frame, header_area, state);

    let (sidebar_area, right_area) = if state.sidebar_visible {
        let [left, right] =
            Layout::horizontal([Constraint::Percentage(28), Constraint::Min(20)]).areas(body_area);
        (Some(left), right)
    } else {
        (None, body_area)
    };

    if let Some(sidebar_area) = sidebar_area {
        sidebar::render_sidebar(frame, sidebar_area, state);
    }

    let current_has_permission = state.current_permission().is_some();
    let total_pending = state.total_pending_permissions();
    let permission_height = if current_has_permission {
        4
    } else if total_pending > 0 {
        3
    } else {
        0
    };
    let [timeline_area, permission_area, composer_area] = Layout::vertical([
        Constraint::Min(3),
        Constraint::Length(permission_height),
        Constraint::Length(4),
    ])
    .areas(right_area);

    render_timeline_area(frame, timeline_area, state);
    if permission_height > 0 {
        render_permission(frame, permission_area, state);
    }
    let composer_title = match state.mode {
        InputMode::Insert => "Composer · Insert (Enter 发送 · Shift+Enter 换行 · Esc 返回)",
        InputMode::Normal => "Composer · Normal (按 i/a 输入)",
    };
    composer::render_composer(
        frame,
        composer_area,
        &state.composer,
        state.mode == InputMode::Insert,
        composer_title,
    );
    render_status(frame, status_area, state);
    modal::render_modal(frame, area, state);
}

fn render_header(frame: &mut Frame, area: Rect, state: &AppState) {
    let (status_text, status_color) = match &state.connection {
        ConnectionStatus::Connected { .. } => (state.connection.short_label(), Color::Green),
        ConnectionStatus::Connecting => (state.connection.short_label(), Color::Yellow),
        ConnectionStatus::Disconnected { .. } => (state.connection.short_label(), Color::Red),
    };
    let version = match &state.connection {
        ConnectionStatus::Connected { version } => format!(" v{version}"),
        _ => String::new(),
    };
    let border_color = if state.connection.is_connected() {
        Color::Cyan
    } else {
        Color::DarkGray
    };
    let block = Block::bordered()
        .title(Span::styled(
            " Ait TUI ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(border_color));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let left = Line::from(vec![
        Span::styled(state.url.clone(), Style::default().fg(Color::Gray)),
        Span::raw(" │ "),
        Span::styled(
            format!("[{status_text}{version}]"),
            Style::default()
                .fg(status_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" │ "),
        Span::styled(
            format!(
                "Agents: {}  Workspaces: {}",
                state.agents.len(),
                state.workspaces.len()
            ),
            Style::default().fg(Color::White),
        ),
    ]);
    let pending = state.total_pending_permissions();
    let badge_style = if pending > 0 {
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let badge_text = if pending > 0 {
        format!("! {pending} Pending Approval")
    } else {
        "! 0 Pending Approval".to_owned()
    };

    if inner.width > 62 {
        let [left_area, right_area] =
            Layout::horizontal([Constraint::Min(20), Constraint::Length(24)]).areas(inner);
        frame.render_widget(Paragraph::new(left), left_area);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(badge_text, badge_style)))
                .alignment(ratatui::layout::Alignment::Right),
            right_area,
        );
    } else {
        let line = Line::from(vec![
            Span::styled(state.url.clone(), Style::default().fg(Color::Gray)),
            Span::raw(" "),
            Span::styled(
                format!("[{status_text}]"),
                Style::default().fg(status_color),
            ),
            Span::raw(" "),
            Span::styled(format!("Agents:{}", state.agents.len()), Style::default()),
            Span::raw(" "),
            Span::styled(format!("!{pending}"), badge_style),
        ]);
        frame.render_widget(Paragraph::new(line), inner);
    }
}

fn render_timeline_area(frame: &mut Frame, area: Rect, state: &mut AppState) {
    let agent = state.current_agent().cloned();
    let timeline = state.current_timeline().cloned();
    let agent_id = state.selected_agent.clone();
    let mut view = agent_id
        .as_ref()
        .map(|id| state.timeline_views.remove(id).unwrap_or_default())
        .unwrap_or_default();
    timeline::render_timeline(
        frame,
        area,
        agent.as_ref(),
        timeline.as_ref(),
        &mut view,
        state.focus == Focus::Timeline,
    );
    if let Some(id) = agent_id {
        state.timeline_views.insert(id, view);
    }
}

fn render_permission(frame: &mut Frame, area: Rect, state: &AppState) {
    let total = state.total_pending_permissions();
    if let Some((agent, permission)) = state.current_permission() {
        let block = Block::bordered()
            .title(Span::styled(
                " ! PERMISSION REQUIRED ",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ))
            .border_style(Style::default().fg(Color::Yellow));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        if inner.height == 0 || inner.width == 0 {
            return;
        }
        let width = inner.width as usize;
        let mut detail = permission.display_title();
        if let Some(description) = permission
            .description
            .as_deref()
            .filter(|d| !d.trim().is_empty() && !detail.contains(*d))
        {
            detail.push_str(" — ");
            detail.push_str(description);
        }
        let line1 = Line::from(vec![
            Span::styled(
                "!",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(
                fit_text(&detail, width.saturating_sub(2)),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]);
        let line2_text = format!(
            "[y] Allow   [d] Deny   [p] Next pending   Agent: {} ({} pending)",
            agent.display_title(),
            total
        );
        let line2 = Line::from(Span::styled(
            fit_text(&line2_text, width),
            Style::default().fg(Color::White),
        ));
        frame.render_widget(Paragraph::new(vec![line1, line2]), inner);
    } else if total > 0 {
        let block = Block::bordered()
            .title(Span::styled(
                " ! Pending Approval ",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ))
            .border_style(Style::default().fg(Color::Yellow));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        if inner.height > 0 && inner.width > 0 {
            let text = format!("! {total} pending approval(s) on other agents — press p to jump");
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    fit_text(&text, inner.width as usize),
                    Style::default().fg(Color::Yellow),
                ))),
                inner,
            );
        }
    }
}

fn render_status(frame: &mut Frame, area: Rect, state: &AppState) {
    let hints = " [i]输入 [j/k]移动 [Tab]切焦点 [n]新建 [x]取消 [b]侧栏 [r]刷新 [?]帮助 [q]退出 ";
    let mode = match state.mode {
        InputMode::Normal => state.focus_label(),
        InputMode::Insert => "INSERT",
    };
    let status = if state.status_message.is_empty() {
        String::new()
    } else {
        format!("{} ", state.status_message)
    };
    let width = area.width as usize;
    let left = Line::from(Span::styled(hints, Style::default().fg(Color::Gray)));
    if width > 70 && !status.is_empty() {
        let status_width = (width / 3).clamp(12, 48);
        let hint_width = width.saturating_sub(status_width);
        let [left_area, right_area] = Layout::horizontal([
            Constraint::Length(hint_width as u16),
            Constraint::Length(status_width as u16),
        ])
        .areas(area);
        frame.render_widget(Paragraph::new(left), left_area);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                fit_text(&status, status_width.saturating_sub(1)),
                Style::default().fg(Color::Cyan),
            )))
            .alignment(ratatui::layout::Alignment::Right),
            right_area,
        );
    } else {
        let text = format!("{hints} [{mode}] {status}", mode = mode);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                fit_text(&text, width),
                Style::default().fg(Color::Gray),
            ))),
            area,
        );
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
mod tests {
    use super::*;
    use crate::client::protocol::{AgentSnapshot, PendingPermission, TimelineEntry, Workspace};
    use crate::state::Modal;
    use crate::state::timeline::Timeline;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use serde_json::json;

    fn sample_state() -> AppState {
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.21".to_owned(),
        };
        state.workspaces.push(Workspace {
            id: "wks_1".to_owned(),
            project_id: "prj_1".to_owned(),
            name: "ait".to_owned(),
            title: Some("ait".to_owned()),
            project_display_name: "ait".to_owned(),
            workspace_directory: "/tmp/ait".to_owned(),
            status: "done".to_owned(),
            labels: vec![],
        });
        state.agents = vec![
            AgentSnapshot {
                id: "agent-1".to_owned(),
                provider: "codex".to_owned(),
                cwd: "/tmp/ait".to_owned(),
                workspace_id: Some("wks_1".to_owned()),
                model: Some("gpt-5".to_owned()),
                status: "running".to_owned(),
                title: Some("fix-login-bug".to_owned()),
                pending_permissions: vec![PendingPermission {
                    id: "perm-1".to_owned(),
                    provider: "codex".to_owned(),
                    name: "bash".to_owned(),
                    kind: "tool".to_owned(),
                    title: None,
                    description: None,
                    detail: Some(json!({"type":"shell","command":"cargo test"})),
                    owner_agent_id: None,
                    requesting_agent_id: None,
                    raw: json!({}),
                }],
                requires_attention: true,
                attention_reason: Some("permission".to_owned()),
                updated_at: None,
                last_error: None,
                active_turn: None,
            },
            AgentSnapshot {
                id: "agent-2".to_owned(),
                provider: "antigravity".to_owned(),
                cwd: "/tmp/ait".to_owned(),
                workspace_id: Some("wks_1".to_owned()),
                model: None,
                status: "idle".to_owned(),
                title: Some("summarize-doc".to_owned()),
                pending_permissions: vec![],
                requires_attention: false,
                attention_reason: None,
                updated_at: None,
                last_error: None,
                active_turn: None,
            },
        ];
        state.selected_agent = Some("agent-1".to_owned());
        let timeline = Timeline {
            entries: vec![
                TimelineEntry {
                    provider: "codex".to_owned(),
                    item: json!({"type":"user_message","text":"请帮我检查登录超时问题"}),
                    timestamp: "t1".to_owned(),
                    turn_id: Some("turn-1".to_owned()),
                    seq_start: 1,
                    seq_end: 1,
                },
                TimelineEntry {
                    provider: "codex".to_owned(),
                    item: json!({"type":"assistant_message","text":"我先读取认证模块代码并分析超时配置，然后给出修复建议。"}),
                    timestamp: "t2".to_owned(),
                    turn_id: Some("turn-1".to_owned()),
                    seq_start: 2,
                    seq_end: 2,
                },
                TimelineEntry {
                    provider: "codex".to_owned(),
                    item: json!({"type":"reasoning","text":"Checking auth timeout configuration in detail."}),
                    timestamp: "t3".to_owned(),
                    turn_id: Some("turn-1".to_owned()),
                    seq_start: 3,
                    seq_end: 3,
                },
                TimelineEntry {
                    provider: "codex".to_owned(),
                    item: json!({"type":"tool_call","callId":"call-1","name":"bash","status":"completed",
                    "detail":{"type":"shell","command":"cargo test","output":"test result: ok"}}),
                    timestamp: "t4".to_owned(),
                    turn_id: Some("turn-1".to_owned()),
                    seq_start: 4,
                    seq_end: 4,
                },
                TimelineEntry {
                    provider: "codex".to_owned(),
                    item: json!({"type":"mystery","payload":"unknown item"}),
                    timestamp: "t5".to_owned(),
                    turn_id: None,
                    seq_start: 5,
                    seq_end: 5,
                },
            ],
            ..Default::default()
        };
        state.timelines.insert("agent-1".to_owned(), timeline);
        state.composer.set_text("输入消息…");
        state.status_message = "Connected to server 0.3.21".to_owned();
        state
    }

    fn render(state: &mut AppState, width: u16, height: u16) {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, state)).unwrap();
    }

    #[test]
    fn renders_main_layout_at_common_terminal_sizes() {
        for (width, height) in [(120, 36), (80, 24)] {
            let mut state = sample_state();
            state.focus = Focus::Timeline;
            render(&mut state, width, height);
            // Expanded tool call also renders without panic.
            state
                .timeline_views
                .entry("agent-1".to_owned())
                .or_default()
                .expanded
                .insert("tool:call-1".to_owned());
            render(&mut state, width, height);
            // Sidebar collapsed.
            state.sidebar_visible = false;
            render(&mut state, width, height);
        }
    }

    #[test]
    fn renders_permission_bar_composer_and_modals() {
        let mut state = sample_state();
        render(&mut state, 120, 36);

        state.modal = Some(Modal::NewAgent(crate::state::NewAgentModal {
            providers: vec![crate::client::protocol::ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            }],
            models: vec![crate::client::protocol::ModelInfo {
                id: "gpt-5".to_owned(),
                label: "GPT-5".to_owned(),
            }],
            ..Default::default()
        }));
        render(&mut state, 120, 36);
        render(&mut state, 80, 24);

        state.modal = Some(Modal::Help);
        render(&mut state, 120, 36);

        // Only another agent has a pending approval.
        state.modal = None;
        state.selected_agent = Some("agent-2".to_owned());
        render(&mut state, 120, 36);

        // Tiny terminal fallback.
        render(&mut state, 16, 6);
    }
}
