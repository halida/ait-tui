use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use crate::quota;
use crate::state::{AppState, ClickKind, HitLayer, QuotaResumeView};
use crate::ui::composer::display_width;
use crate::ui::sidebar::fit_text;
use crate::ui::theme;

const TITLE_PAUSED: &str = " 因额度上限暂停 ";
const TITLE_SCHEDULED: &str = " 自动继续已预约 ";
const TITLE_UNAVAILABLE: &str = " 自动继续不可用 ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ButtonRole {
    Primary,
    Secondary,
    Danger,
}

#[derive(Debug, Clone)]
struct CardButton {
    label: String,
    kind: ClickKind,
    role: ButtonRole,
}

#[derive(Debug, Clone)]
enum CardLine {
    Summary(String),
    Hint(String),
    Error(String),
    Input,
    Actions {
        buttons: Vec<CardButton>,
        extra: Option<String>,
    },
    Retry {
        error: String,
    },
}

fn summary_text(view: &QuotaResumeView) -> String {
    if let Some(reservation) = &view.reservation {
        let next = reservation
            .next_run_at
            .as_deref()
            .and_then(crate::schedules::parse_iso_ms);
        let mut text = match next {
            Some(next) if next <= view.now_ms => "自动继续 · 即将触发".to_owned(),
            Some(next) => format!(
                "已定时继续 · {} 自动继续 · {} 后",
                quota::local_hhmm_ms(next),
                quota::format_remaining_ms(next - view.now_ms)
            ),
            None => "已定时继续".to_owned(),
        };
        if view.submitting {
            text.push_str(" · 提交中…");
        }
        if view.deleting {
            text.push_str(" · 取消中…");
        }
        return text;
    }
    let mut text = format!("{} 已达上限", quota::provider_label(&view.provider));
    if let Some(window) = view.failure.window.as_deref() {
        text.push_str(&format!(" [{window}]"));
    }
    match view.failure.reset_ms() {
        Some(reset) if reset <= view.now_ms => text.push_str(" · 重置时间已过"),
        Some(reset) => text.push_str(&format!(
            " · 重置 {} · {} 后",
            quota::local_hhmm_ms(reset),
            quota::format_remaining_ms(reset - view.now_ms)
        )),
        None => text.push_str(" · 服务方未提供重置时间"),
    }
    if view.submitting {
        text.push_str(" · 提交中…");
    }
    if view.deleting {
        text.push_str(" · 取消中…");
    }
    text
}

fn card_lines(view: &QuotaResumeView) -> Vec<CardLine> {
    let mut lines = vec![CardLine::Summary(summary_text(view))];
    if !view.supported {
        lines.push(CardLine::Hint(
            "当前主机不支持自动继续（请升级 aitd）".to_owned(),
        ));
        return lines;
    }
    if view.reservation.is_some() {
        if let Some(error) = view.error.as_ref().or(view.list_error.as_ref()) {
            lines.push(CardLine::Error(error.clone()));
        }
        let buttons = if view.submitting || view.deleting {
            Vec::new()
        } else {
            vec![CardButton {
                label: "[x] 取消预约".to_owned(),
                kind: ClickKind::QuotaResumeCancel,
                role: ButtonRole::Danger,
            }]
        };
        let mut extra = Some("可在计划(S)中查看".to_owned());
        if let Some(error) = &view.list_error
            && view.error.is_none()
        {
            let mut buttons = buttons;
            buttons.push(CardButton {
                label: "[r] 重试".to_owned(),
                kind: ClickKind::QuotaResumeRetry,
                role: ButtonRole::Secondary,
            });
            extra = Some(error.clone());
            lines.push(CardLine::Actions { buttons, extra });
        } else if view.deleting {
            lines.push(CardLine::Actions {
                buttons,
                extra: Some("正在取消预约…".to_owned()),
            });
        } else {
            lines.push(CardLine::Actions { buttons, extra });
        }
        return lines;
    }
    if view.list_loading && !view.list_loaded {
        lines.push(CardLine::Hint("正在加载计划…".to_owned()));
        return lines;
    }
    if let Some(error) = &view.list_error {
        lines.push(CardLine::Retry {
            error: error.clone(),
        });
        if let Some(inline) = &view.error {
            lines.push(CardLine::Error(inline.clone()));
        }
        return lines;
    }
    if !view.list_loaded {
        lines.push(CardLine::Hint("正在加载计划…".to_owned()));
        return lines;
    }
    if view.custom_edit {
        lines.push(CardLine::Input);
    }
    if let Some(error) = &view.error {
        lines.push(CardLine::Error(error.clone()));
    }
    if view.submitting {
        lines.push(CardLine::Hint("正在安排自动继续…".to_owned()));
        return lines;
    }
    if view.custom_edit {
        let buttons = vec![
            CardButton {
                label: "[Enter] 确认".to_owned(),
                kind: ClickKind::QuotaResumeConfirm,
                role: ButtonRole::Primary,
            },
            CardButton {
                label: "[Esc] 返回".to_owned(),
                kind: ClickKind::QuotaResumeCustom,
                role: ButtonRole::Secondary,
            },
        ];
        lines.push(CardLine::Actions {
            buttons,
            extra: Some("YYYY-MM-DD HH:mm".to_owned()),
        });
    } else if let Some(auto) = view.auto_resume_ms {
        let buttons = vec![
            CardButton {
                label: format!("[e] {} 继续", quota::local_hhmm_ms(auto)),
                kind: ClickKind::QuotaResumeConfirm,
                role: ButtonRole::Primary,
            },
            CardButton {
                label: "[E] 指定时间".to_owned(),
                kind: ClickKind::QuotaResumeCustom,
                role: ButtonRole::Secondary,
            },
        ];
        lines.push(CardLine::Actions {
            buttons,
            extra: None,
        });
    } else {
        let buttons = vec![CardButton {
            label: "[E] 指定时间".to_owned(),
            kind: ClickKind::QuotaResumeCustom,
            role: ButtonRole::Primary,
        }];
        lines.push(CardLine::Actions {
            buttons,
            extra: None,
        });
    }
    lines
}

/// Height of the bordered quota card for the current view (border plus inner lines).
pub fn height_for_view(view: &QuotaResumeView) -> u16 {
    (2 + card_lines(view).len()) as u16
}

#[allow(clippy::too_many_arguments)]
fn add_button_span(
    spans: &mut Vec<Span<'static>>,
    used: &mut usize,
    width: usize,
    line_y: u16,
    inner_x: u16,
    button: &CardButton,
    state: &AppState,
    hits: &mut Vec<(Rect, ClickKind)>,
) {
    if *used >= width {
        return;
    }
    let remaining = width - *used;
    let label = fit_text(&button.label, remaining);
    let w = display_width(&label);
    if w == 0 {
        return;
    }
    let theme = theme::active();
    let base_color = match button.role {
        ButtonRole::Primary => theme.accent,
        ButtonRole::Secondary => theme.fg,
        ButtonRole::Danger => theme.danger,
    };
    let mut style = Style::default().fg(base_color).add_modifier(Modifier::BOLD);
    if state.is_hovered(&button.kind) {
        style = style.bg(theme.hover_bg).fg(theme.hover_fg);
    }
    let rect = Rect::new(inner_x.saturating_add(*used as u16), line_y, w as u16, 1);
    hits.push((rect, button.kind.clone()));
    spans.push(Span::styled(label, style));
    *used += w;
}

fn push_text(
    spans: &mut Vec<Span<'static>>,
    used: &mut usize,
    width: usize,
    text: &str,
    style: Style,
) {
    if *used >= width {
        return;
    }
    let fitted = fit_text(text, width - *used);
    let w = display_width(&fitted);
    if w == 0 {
        return;
    }
    spans.push(Span::styled(fitted, style));
    *used += w;
}

fn render_input_line(
    spans: &mut Vec<Span<'static>>,
    used: &mut usize,
    width: usize,
    view: &QuotaResumeView,
) {
    let theme = theme::active();
    push_text(
        spans,
        used,
        width,
        "时间 ",
        Style::default().fg(theme.muted),
    );
    if *used >= width {
        return;
    }
    let text = view.custom_time.as_str();
    let mut cursor = view.custom_cursor.min(text.len());
    while cursor > 0 && !text.is_char_boundary(cursor) {
        cursor -= 1;
    }
    let before = &text[..cursor];
    let after = &text[cursor..];
    if !before.is_empty() {
        push_text(
            spans,
            used,
            width,
            before,
            Style::default().fg(theme.fg).add_modifier(Modifier::BOLD),
        );
    }
    if *used < width {
        spans.push(Span::styled(
            "▏",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
        *used += display_width("▏");
    }
    if !after.is_empty() {
        push_text(
            spans,
            used,
            width,
            after,
            Style::default().fg(theme.fg).add_modifier(Modifier::BOLD),
        );
    } else if text.is_empty() {
        push_text(
            spans,
            used,
            width,
            " YYYY-MM-DD HH:mm",
            Style::default().fg(theme.dim),
        );
    }
}

pub fn render(frame: &mut Frame, area: Rect, state: &mut AppState, view: &QuotaResumeView) {
    let theme = theme::active();
    let lines = card_lines(view);
    let desired_inner = lines.len().min(area.height.saturating_sub(2) as usize);
    if area.width < 2 || desired_inner == 0 {
        return;
    }
    let (title, border_color): (&str, Color) = if !view.supported {
        (TITLE_UNAVAILABLE, theme.dim)
    } else if view.reservation.is_some() {
        (TITLE_SCHEDULED, theme.success)
    } else {
        (TITLE_PAUSED, theme.warning)
    };
    let title_color = if view.error.is_some() || view.list_error.is_some() {
        theme.danger
    } else {
        border_color
    };
    let block = Block::bordered()
        .title(Span::styled(
            title,
            Style::default()
                .fg(title_color)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(border_color));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    state.layout.quota_resume_bar = Some(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let width = inner.width as usize;
    let mut rendered = Vec::with_capacity(desired_inner);
    let mut hits: Vec<(Rect, ClickKind)> = Vec::new();
    for (row_idx, spec) in lines.iter().take(desired_inner).enumerate() {
        let y = inner.y + row_idx as u16;
        let mut spans = Vec::new();
        let mut used = 0usize;
        match spec {
            CardLine::Summary(text) => {
                let marker = if view.reservation.is_some() && view.supported {
                    "✓ "
                } else {
                    "! "
                };
                let marker_color = if !view.supported {
                    theme.dim
                } else if view.reservation.is_some() {
                    theme.success
                } else {
                    theme.warning
                };
                push_text(
                    &mut spans,
                    &mut used,
                    width,
                    marker,
                    Style::default()
                        .fg(marker_color)
                        .add_modifier(Modifier::BOLD),
                );
                let text_color = if !view.supported {
                    theme.dim
                } else if view.reservation.is_some() {
                    theme.success
                } else {
                    theme.fg
                };
                push_text(
                    &mut spans,
                    &mut used,
                    width,
                    text,
                    Style::default().fg(text_color).add_modifier(Modifier::BOLD),
                );
            }
            CardLine::Hint(text) => {
                let color = if !view.supported {
                    theme.dim
                } else {
                    theme.muted
                };
                push_text(
                    &mut spans,
                    &mut used,
                    width,
                    "  ",
                    Style::default().fg(color),
                );
                push_text(
                    &mut spans,
                    &mut used,
                    width,
                    text,
                    Style::default().fg(color),
                );
            }
            CardLine::Error(text) => {
                push_text(
                    &mut spans,
                    &mut used,
                    width,
                    "! ",
                    Style::default()
                        .fg(theme.danger)
                        .add_modifier(Modifier::BOLD),
                );
                push_text(
                    &mut spans,
                    &mut used,
                    width,
                    text,
                    Style::default().fg(theme.danger),
                );
            }
            CardLine::Input => {
                render_input_line(&mut spans, &mut used, width, view);
            }
            CardLine::Actions { buttons, extra } => {
                push_text(&mut spans, &mut used, width, "  ", Style::default());
                for (index, button) in buttons.iter().enumerate() {
                    if index > 0 {
                        push_text(&mut spans, &mut used, width, "  ", Style::default());
                    }
                    add_button_span(
                        &mut spans, &mut used, width, y, inner.x, button, state, &mut hits,
                    );
                }
                if let Some(extra) = extra {
                    let sep = if buttons.is_empty() { "" } else { " · " };
                    push_text(
                        &mut spans,
                        &mut used,
                        width,
                        &format!("{sep}{extra}"),
                        Style::default().fg(theme.muted),
                    );
                }
            }
            CardLine::Retry { error } => {
                push_text(&mut spans, &mut used, width, "  ", Style::default());
                let button = CardButton {
                    label: "[r] 重试加载计划".to_owned(),
                    kind: ClickKind::QuotaResumeRetry,
                    role: ButtonRole::Primary,
                };
                add_button_span(
                    &mut spans, &mut used, width, y, inner.x, &button, state, &mut hits,
                );
                push_text(
                    &mut spans,
                    &mut used,
                    width,
                    &format!(" · {error}"),
                    Style::default().fg(theme.danger),
                );
            }
        }
        rendered.push(Line::from(spans));
    }
    for (rect, kind) in hits {
        match &kind {
            ClickKind::QuotaResumeConfirm => state.layout.quota_resume_confirm = Some(rect),
            ClickKind::QuotaResumeCustom => state.layout.quota_resume_custom = Some(rect),
            ClickKind::QuotaResumeCancel => state.layout.quota_resume_cancel = Some(rect),
            ClickKind::QuotaResumeRetry => state.layout.quota_resume_retry = Some(rect),
            _ => {}
        }
        state.layout.hit_map.push(HitLayer::Overlay, rect, kind);
    }
    frame.render_widget(Paragraph::new(rendered), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::LOCAL_HOST_ID;
    use crate::client::protocol::{AgentSnapshot, TimelineEntry, Workspace};
    use crate::schedules;
    use crate::state::timeline::Timeline;
    use crate::state::{Action, ConnectionStatus, Focus, InputMode, Modal, RpcRequest};
    use crate::ui::draw;
    use crate::ui::input::{handle_key, handle_mouse, handle_paste};
    use chrono::{Duration, SecondsFormat, Utc};
    use crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use serde_json::{Value, json};

    const FAILURE_ID: &str = "22222222-2222-4222-8222-222222222222";
    const AGENT_ID: &str = "agent-1";
    const WORKSPACE_ID: &str = "wks_1";

    fn future_iso(offset_seconds: i64) -> String {
        (Utc::now() + Duration::seconds(offset_seconds)).to_rfc3339_opts(SecondsFormat::Secs, true)
    }

    fn quota_state(reset: Option<String>) -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.27".to_owned(),
        };
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                schedules::SCHEDULE_LIST_METHOD.to_owned(),
                schedules::SCHEDULE_CREATE_METHOD.to_owned(),
                schedules::SCHEDULE_DELETE_METHOD.to_owned(),
            ],
        );
        state.workspaces.push(Workspace {
            id: WORKSPACE_ID.to_owned(),
            project_id: "prj_1".to_owned(),
            name: "ait".to_owned(),
            title: Some("ait".to_owned()),
            project_display_name: "ait".to_owned(),
            workspace_directory: "/tmp/ait".to_owned(),
            status: "done".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: AGENT_ID.to_owned(),
            provider: "claude".to_owned(),
            cwd: "/tmp/ait".to_owned(),
            workspace_id: Some(WORKSPACE_ID.to_owned()),
            status: "error".to_owned(),
            title: Some("quota task".to_owned()),
            host_id: LOCAL_HOST_ID.to_owned(),
            quota_failure: Some(crate::quota::QuotaFailure {
                id: FAILURE_ID.to_owned(),
                resets_at: reset,
                window: Some("5h".to_owned()),
            }),
            ..Default::default()
        });
        state.selected_agent = Some(AGENT_ID.to_owned());
        state.selected_workspace = Some(WORKSPACE_ID.to_owned());
        state.focus = Focus::Timeline;
        state
    }

    fn schedule_value(id: &str, status: &str) -> Value {
        json!({
            "id": id,
            "workspaceId": WORKSPACE_ID,
            "name": "自动继续",
            "prompt": crate::quota::SCHEDULE_PROMPT,
            "cadence": {"type": "once", "at": future_iso(7200)},
            "target": {"type": "agent", "agentId": AGENT_ID},
            "status": status,
            "createdAt": "2026-12-24T08:00:00Z",
            "updatedAt": "2026-12-24T08:00:00Z",
            "quotaFailureId": FAILURE_ID,
            "nextRunAt": future_iso(7320),
            "maxRuns": 1
        })
    }

    fn load_quota_list(state: &mut AppState, schedules: Vec<Value>) {
        let (actions, _) = state.poll_quota_resume();
        let Some(Action::Rpc(request)) = actions.into_iter().next() else {
            panic!("expected quota schedule.list request");
        };
        assert_eq!(request.method, schedules::SCHEDULE_LIST_METHOD);
        let pending = state
            .take_pending_request(&request.request_id)
            .expect("pending list request");
        let follow = state.on_rpc_result_for_host_with_context(
            schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": schedules, "error": null}),
            LOCAL_HOST_ID,
            Some(&pending),
        );
        assert!(follow.is_empty());
    }

    fn render_frame(state: &mut AppState, width: u16, height: u16) -> ratatui::buffer::Buffer {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, state)).unwrap();
        terminal.backend().buffer().clone()
    }

    fn frame_text(buffer: &ratatui::buffer::Buffer, width: u16, height: u16) -> String {
        let mut out = String::new();
        for y in 0..height {
            for x in 0..width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn squash(text: &str) -> String {
        text.chars().filter(|ch| !ch.is_whitespace()).collect()
    }

    fn left_click(rect: Rect) -> MouseEvent {
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x + 1,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn rpc_method(actions: &[Action]) -> Option<(&str, &Value)> {
        actions.iter().find_map(|action| match action {
            Action::Rpc(RpcRequest { method, params, .. }) => Some((method.as_str(), params)),
            _ => None,
        })
    }

    #[test]
    fn renders_card_above_composer_and_click_confirms_quota_continuation() {
        let reset = future_iso(3600);
        let reset_ms = schedules::parse_iso_ms(&reset).unwrap();
        let mut state = quota_state(Some(reset));
        load_quota_list(&mut state, Vec::new());
        let buffer = render_frame(&mut state, 120, 36);
        let text = squash(&frame_text(&buffer, 120, 36));
        assert!(text.contains("因额度上限暂停"), "frame:\n{text}");
        assert!(text.contains("Claude已达上限"), "frame:\n{text}");
        assert!(text.contains("[5h]"), "frame:\n{text}");
        assert!(text.contains("重置"), "frame:\n{text}");
        assert!(text.contains("[e]"), "frame:\n{text}");
        assert!(text.contains("继续"), "frame:\n{text}");
        assert!(text.contains("[E]指定时间"), "frame:\n{text}");

        let bar = state.layout.quota_resume_bar.expect("quota bar rect");
        let timeline = state.layout.timeline.expect("timeline rect");
        let composer = state.layout.composer.expect("composer rect");
        assert!(timeline.y < bar.y, "timeline above quota bar");
        assert!(
            bar.y + bar.height <= composer.y,
            "quota bar directly above composer"
        );
        assert_eq!(bar.x, timeline.x);
        let confirm = state.layout.quota_resume_confirm.expect("confirm hotspot");
        let custom = state.layout.quota_resume_custom.expect("custom hotspot");
        assert!(state.layout.quota_resume_cancel.is_none());
        assert!(confirm.x >= bar.x && confirm.x + confirm.width <= bar.x + bar.width);
        assert!(custom.x > confirm.x);

        let actions = handle_mouse(&mut state, left_click(confirm));
        let Some((method, params)) = rpc_method(&actions) else {
            panic!("click should emit schedule.create.request");
        };
        assert_eq!(method, schedules::SCHEDULE_CREATE_METHOD);
        assert_eq!(params["quotaFailureId"], FAILURE_ID);
        assert_eq!(
            params["target"],
            json!({"type": "agent", "agentId": AGENT_ID})
        );
        assert_eq!(
            schedules::parse_iso_ms(params["cadence"]["at"].as_str().unwrap()),
            Some(reset_ms + crate::quota::RESET_GRACE_MS)
        );
        // While submitting the card shows progress and has no duplicate action.
        let buffer = render_frame(&mut state, 120, 36);
        let text = squash(&frame_text(&buffer, 120, 36));
        assert!(text.contains("正在安排自动继续"), "frame:\n{text}");
        assert!(state.layout.quota_resume_confirm.is_none());
        assert!(state.submit_quota_resume().is_empty());
    }

    #[test]
    fn renders_scheduled_reservation_and_click_cancels() {
        let mut state = quota_state(Some(future_iso(3600)));
        load_quota_list(&mut state, vec![schedule_value("sched-1", "active")]);
        let buffer = render_frame(&mut state, 120, 36);
        let text = squash(&frame_text(&buffer, 120, 36));
        assert!(text.contains("自动继续已预约"), "frame:\n{text}");
        assert!(text.contains("已定时继续"), "frame:\n{text}");
        assert!(text.contains("取消预约"), "frame:\n{text}");
        assert!(state.layout.quota_resume_confirm.is_none());
        let cancel = state.layout.quota_resume_cancel.expect("cancel hotspot");
        let actions = handle_mouse(&mut state, left_click(cancel));
        let (method, params) = rpc_method(&actions).expect("cancel action");
        assert_eq!(method, schedules::SCHEDULE_DELETE_METHOD);
        assert_eq!(params["scheduleId"], "sched-1");
        // While deleting the card locks the cancel button.
        let buffer = render_frame(&mut state, 120, 36);
        let text = squash(&frame_text(&buffer, 120, 36));
        assert!(text.contains("取消中"), "frame:\n{text}");
        assert!(state.layout.quota_resume_cancel.is_none());
        assert!(state.cancel_quota_resume().is_empty());
    }

    #[test]
    fn renders_custom_time_input_error_retry_and_unsupported_states() {
        // Custom editor: E opens the prefilled local input.
        let mut state = quota_state(Some(future_iso(3600)));
        load_quota_list(&mut state, Vec::new());
        let _ = handle_key(&mut state, key(KeyCode::Char('E')));
        let view = state.current_quota_resume_view().unwrap();
        assert!(view.custom_edit);
        let buffer = render_frame(&mut state, 120, 36);
        let text = squash(&frame_text(&buffer, 120, 36));
        assert!(text.contains("时间"), "frame:\n{text}");
        assert!(text.contains("YYYY-MM-DDHH:mm"), "frame:\n{text}");
        assert!(text.contains("[Enter]确认"), "frame:\n{text}");
        assert!(text.contains("[Esc]返回"), "frame:\n{text}");
        assert!(state.layout.quota_resume_confirm.is_some());
        assert!(state.layout.quota_resume_custom.is_some());

        // Create failure shows an inline error and unlocks retry/confirm.
        let actions = handle_key(&mut state, key(KeyCode::Enter));
        let Some(Action::Rpc(request)) = actions.into_iter().find(|action| {
            matches!(
                action,
                Action::Rpc(RpcRequest { method, .. }) if method == schedules::SCHEDULE_CREATE_METHOD
            )
        }) else {
            panic!("expected create action");
        };
        let pending = state.take_pending_request(&request.request_id).unwrap();
        let follow = state.on_rpc_result_for_host_with_context(
            schedules::SCHEDULE_CREATE_METHOD,
            json!({"schedule": null, "error": "schedule exists"}),
            LOCAL_HOST_ID,
            Some(&pending),
        );
        assert!(follow.is_empty());
        let buffer = render_frame(&mut state, 120, 36);
        let text = squash(&frame_text(&buffer, 120, 36));
        assert!(text.contains("安排自动继续失败"), "frame:\n{text}");
        assert!(text.contains("scheduleexists"), "frame:\n{text}");
        assert!(text.contains("[Enter]确认"), "frame:\n{text}");

        // List failure offers an explicit retry button and error text.
        let mut state = quota_state(Some(future_iso(3600)));
        let (actions, _) = state.poll_quota_resume();
        let Some(Action::Rpc(request)) = actions.into_iter().next() else {
            panic!("list request")
        };
        let pending = state.take_pending_request(&request.request_id).unwrap();
        state.fail_pending_request_with_code(
            pending,
            "schedule.list.request failed: timeout: timeout",
            "timeout",
            "timeout",
        );
        let buffer = render_frame(&mut state, 120, 36);
        let text = squash(&frame_text(&buffer, 120, 36));
        assert!(text.contains("重试加载计划"), "frame:\n{text}");
        assert!(text.contains("timeout"), "frame:\n{text}");
        let retry = state.layout.quota_resume_retry.expect("retry hotspot");
        let actions = handle_mouse(&mut state, left_click(retry));
        assert_eq!(
            rpc_method(&actions).map(|(method, _)| method),
            Some(schedules::SCHEDULE_LIST_METHOD)
        );

        // Old daemon / missing schedule capabilities renders a read-only gate.
        let mut state = quota_state(Some(future_iso(3600)));
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                schedules::SCHEDULE_LIST_METHOD.to_owned(),
                schedules::SCHEDULE_CREATE_METHOD.to_owned(),
            ],
        );
        let buffer = render_frame(&mut state, 120, 36);
        let text = squash(&frame_text(&buffer, 120, 36));
        assert!(text.contains("自动继续不可用"), "frame:\n{text}");
        assert!(text.contains("请升级aitd"), "frame:\n{text}");
        assert!(state.layout.quota_resume_confirm.is_none());
        assert!(state.layout.quota_resume_cancel.is_none());

        // No failure fact (old daemon) renders no card; tiny heights degrade
        // by hiding the card instead of crowding Timeline/Composer.
        let mut state = quota_state(Some(future_iso(3600)));
        state.agents[0].quota_failure = None;
        let _ = render_frame(&mut state, 120, 36);
        assert!(state.layout.quota_resume_bar.is_none());

        let mut state = quota_state(Some(future_iso(3600)));
        load_quota_list(&mut state, Vec::new());
        let _ = render_frame(&mut state, 40, 12);
        assert!(state.layout.quota_resume_bar.is_none());
        assert!(state.layout.composer.is_some());
        assert!(state.layout.timeline.is_some());
    }

    #[test]
    fn keyboard_and_paste_drive_inline_custom_time_and_gates() {
        let mut state = quota_state(Some(future_iso(3600)));
        load_quota_list(&mut state, Vec::new());
        let actions = handle_key(&mut state, key(KeyCode::Char('e')));
        assert_eq!(
            rpc_method(&actions).map(|(method, _)| method),
            Some(schedules::SCHEDULE_CREATE_METHOD)
        );

        let mut state = quota_state(Some(future_iso(3600)));
        load_quota_list(&mut state, Vec::new());
        let _ = handle_key(&mut state, key(KeyCode::Char('E')));
        assert!(state.current_quota_resume_view().unwrap().custom_edit);
        let ctrl_u = KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL);
        let actions = handle_key(&mut state, ctrl_u);
        assert!(actions.is_empty());
        assert_eq!(state.current_quota_resume_view().unwrap().custom_time, "");
        let future_ms = (Utc::now().timestamp_millis() + 2 * 3_600_000).div_euclid(60_000) * 60_000;
        let local = crate::quota::local_datetime_ms(future_ms);
        let actions = handle_paste(&mut state, &format!("{local}\nzzz"));
        assert!(actions.is_empty());
        assert_eq!(
            state.current_quota_resume_view().unwrap().custom_time,
            local
        );
        assert_eq!(state.composer.text(), "", "paste stays in quota input");
        let actions = handle_key(&mut state, key(KeyCode::Enter));
        let (method, params) = rpc_method(&actions).expect("custom create action");
        assert_eq!(method, schedules::SCHEDULE_CREATE_METHOD);
        assert_eq!(
            schedules::parse_iso_ms(params["cadence"]["at"].as_str().unwrap()),
            Some(future_ms)
        );

        // Esc leaves the inline editor; typing 'e' in Insert goes to Composer.
        let mut state = quota_state(Some(future_iso(3600)));
        load_quota_list(&mut state, Vec::new());
        let _ = handle_key(&mut state, key(KeyCode::Char('E')));
        handle_key(&mut state, key(KeyCode::Esc));
        assert!(!state.current_quota_resume_view().unwrap().custom_edit);
        state.mode = InputMode::Insert;
        let actions = handle_key(&mut state, key(KeyCode::Char('e')));
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "e");

        // Modal owns keys; quota shortcuts do not leak through.
        let mut state = quota_state(Some(future_iso(3600)));
        load_quota_list(&mut state, Vec::new());
        state.modal = Some(Modal::Help);
        let actions = handle_key(&mut state, key(KeyCode::Char('e')));
        assert!(actions.is_empty());

        // x cancels an existing reservation, r retries only on list errors.
        let mut state = quota_state(Some(future_iso(3600)));
        load_quota_list(&mut state, vec![schedule_value("sched-1", "active")]);
        let actions = handle_key(&mut state, key(KeyCode::Char('x')));
        let (method, params) = rpc_method(&actions).expect("x cancels reservation");
        assert_eq!(method, schedules::SCHEDULE_DELETE_METHOD);
        assert_eq!(params["scheduleId"], "sched-1");

        let mut state = quota_state(Some(future_iso(3600)));
        let (actions, _) = state.poll_quota_resume();
        let Some(Action::Rpc(request)) = actions.into_iter().next() else {
            panic!("list request")
        };
        let pending = state.take_pending_request(&request.request_id).unwrap();
        state.fail_pending_request_with_code(pending, "timeout", "timeout", "timeout");
        let actions = handle_key(&mut state, key(KeyCode::Char('r')));
        assert_eq!(
            rpc_method(&actions).map(|(method, _)| method),
            Some(schedules::SCHEDULE_LIST_METHOD)
        );
        // With no list error r falls through to normal refresh (no quota list fetch).
        let actions = handle_key(&mut state, key(KeyCode::Char('r')));
        assert!(
            rpc_method(&actions)
                .is_none_or(|(method, _)| method != schedules::SCHEDULE_LIST_METHOD)
        );
    }

    #[test]
    fn timeline_quota_error_folds_label_and_toggles_original_message() {
        let mut state = quota_state(None);
        state.agents[0].quota_failure = None;
        state.agents[0].status = "error".to_owned();
        let message = "You've hit your session limit";
        let folded_message = squash(message);
        let entry = TimelineEntry {
            provider: "claude".to_owned(),
            item: json!({"type":"error","message":message,"quotaFailureId":FAILURE_ID}),
            timestamp: "2030-01-01T09:00:00Z".to_owned(),
            turn_id: Some("turn-1".to_owned()),
            seq_start: 1,
            seq_end: 1,
        };
        state.timelines.insert(
            AGENT_ID.to_owned(),
            Timeline {
                entries: vec![entry],
                ..Default::default()
            },
        );
        state
            .timeline_views
            .entry(AGENT_ID.to_owned())
            .or_default()
            .selected_entry = Some(0);
        state.focus = Focus::Timeline;
        let buffer = render_frame(&mut state, 120, 36);
        let text = squash(&frame_text(&buffer, 120, 36));
        assert!(text.contains("因额度上限暂停"), "frame:\n{text}");
        assert!(
            !text.contains(&folded_message),
            "original error starts folded:\n{text}"
        );
        assert!(
            state.layout.quota_resume_bar.is_none(),
            "no card without failure fact"
        );

        let actions = handle_key(&mut state, key(KeyCode::Enter));
        assert!(actions.is_empty());
        let buffer = render_frame(&mut state, 120, 36);
        let text = squash(&frame_text(&buffer, 120, 36));
        assert!(
            text.contains(&folded_message),
            "expanded original error:\n{text}"
        );
        assert!(text.contains("收起"), "frame:\n{text}");

        // Conversation mode still allows expanding the folded quota notice.
        state.timeline_mode = crate::state::timeline::TimelineMode::Conversation;
        let buffer = render_frame(&mut state, 120, 36);
        let text = squash(&frame_text(&buffer, 120, 36));
        assert!(text.contains("因额度上限暂停"), "frame:\n{text}");
        assert!(text.contains(&folded_message), "frame:\n{text}");
        let _ = handle_key(&mut state, key(KeyCode::Char(' ')));
        let buffer = render_frame(&mut state, 120, 36);
        let text = squash(&frame_text(&buffer, 120, 36));
        assert!(text.contains("因额度上限暂停"), "frame:\n{text}");
        assert!(
            !text.contains(&folded_message),
            "Space folds original error again:\n{text}"
        );
    }

    #[test]
    fn help_lists_quota_resume_controls() {
        let state = quota_state(Some(future_iso(3600)));
        let help = crate::ui::modal::help::all_help_sections()
            .into_iter()
            .map(|section| {
                format!(
                    "{} {}",
                    section.title,
                    section
                        .entries
                        .iter()
                        .map(|(keys, action)| format!("{keys} {action}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        for needle in [
            "额度上限自动继续",
            "自动继续",
            "指定本地时间",
            "因额度上限暂停",
            "旧 daemon",
            "schedule.list",
        ] {
            assert!(help.contains(needle), "help missing {needle}:\n{help}");
        }
        assert_eq!(
            state.current_quota_resume_view().unwrap().provider,
            "claude"
        );
    }
}
