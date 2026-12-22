pub mod bot;
pub mod command_center;
pub mod composer;
pub mod file_tab;
pub mod git_diff;
pub mod history;
pub mod input;
pub mod markdown;
pub mod modal;
pub mod permission;
pub mod question;
pub mod schedules;
pub mod sidebar;
pub mod task_board;
pub mod timeline;
pub mod usage;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::online::Phase as OnlinePhase;
use crate::state::{
    AppState, BotPane, ClickKind, ClickTarget, ConnectionStatus, Focus, InputMode, Modal,
    ModalLayout, SchedulesView, SidebarPanelKind, UiLayout,
};
use crate::ui::composer::display_width;
use crate::ui::sidebar::{fit_text, status_symbol};

pub fn draw(frame: &mut Frame, state: &mut AppState) {
    state.sync_synthetic_agents();
    state.layout = UiLayout::default();
    let area = frame.area();
    if area.width < 20 || area.height < 8 {
        let line = Line::from(Span::styled(
            "Ait TUI: terminal too small",
            Style::default().fg(Color::Yellow),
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

    let (sidebar_area, right_area) = if state.sidebar_visible {
        let sidebar_pct = if state
            .schedules_panel
            .as_ref()
            .is_some_and(|modal| matches!(modal.view, SchedulesView::Detail | SchedulesView::Form))
        {
            36
        } else {
            28
        };
        let [left, right] =
            Layout::horizontal([Constraint::Percentage(sidebar_pct), Constraint::Min(20)])
                .areas(body_area);
        (Some(left), right)
    } else {
        (None, body_area)
    };

    if let Some(sidebar_area) = sidebar_area {
        let sidebar_result =
            sidebar::render_sidebar(frame, sidebar_area, state, state.focus == Focus::Sidebar);
        state.layout.sidebar = Some(sidebar_area);
        state.layout.sidebar_header = Some(sidebar_result.header);
        state.layout.sidebar_tasks = sidebar_result.tasks_button;
        state.layout.sidebar_search = sidebar_result.search_button;
        state.layout.sidebar_history = sidebar_result.history_button;
        state.layout.sidebar_schedules = sidebar_result.schedules_button;
        state.layout.sidebar_bot = sidebar_result.bot_button;
        state.layout.sidebar_group_rows = sidebar_result.group_rows;
        state.layout.sidebar_rows = sidebar_result.workspace_rows;
        state.layout.sidebar_bot_rows = sidebar_result.bot_rows;
        state.layout.sidebar_history_search = sidebar_result.history_search;
        state.layout.sidebar_history_rows = sidebar_result.history_rows;
        state.layout.sidebar_schedule_rows = sidebar_result.schedule_rows;
        state.layout.sidebar_schedule_run_rows = sidebar_result.schedule_run_rows;
        state.layout.sidebar_task_search = sidebar_result.task_search;
        state.layout.sidebar_task_rows = sidebar_result.task_rows;
    }

    let [tab_bar_area, below_tabs_area] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(3)]).areas(right_area);
    state.layout.tab_bar = Some(tab_bar_area);
    render_agent_tabs(frame, tab_bar_area, state);

    let bot_subview = state
        .active_bot()
        .is_some_and(|modal| modal.view != BotPane::Chat);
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
        let [timeline_area, permission_area, composer_area] = Layout::vertical([
            Constraint::Min(3),
            Constraint::Length(permission_height),
            Constraint::Length(4),
        ])
        .areas(below_tabs_area);

        state.layout.timeline = Some(timeline_area);
        render_conversation_area(frame, timeline_area, state);
        if permission_height > 0 {
            state.layout.permission_bar = Some(permission_area);
            render_permission(frame, permission_area, state);
        }
        state.layout.composer = Some(composer_area);
        let composer_title = match state.mode {
            InputMode::Insert => {
                "Composer · Insert (Enter 发送 · Ctrl+J 暂存 · Shift+Enter 换行 · Esc 返回)"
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
        let controls_layout = composer::render_composer(
            frame,
            composer_area,
            &state.composer,
            state.mode == InputMode::Insert,
            &composer_title,
            current_agent.as_ref(),
            &subagents,
            state.hover_target.as_ref(),
            prompt_suggestion.as_deref(),
        );
        state.layout.composer_model = controls_layout.model;
        state.layout.composer_thinking = controls_layout.thinking;
        state.layout.composer_mode = controls_layout.mode;
        state.layout.composer_subagents = controls_layout.subagents;
        state.layout.composer_context_usage = controls_layout.context_usage;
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
            state.layout.composer_autocomplete_rows = ac_layout.rows;
            state.composer_autocomplete_overlay_visible = true;
        }
    }
    render_status(frame, status_area, state);
    state.layout.modal = modal::render_modal(frame, area, state);
    state.layout.click_targets = build_click_targets(state);
    state.refresh_hover_target();
    render_hover_shortcut(frame, area, state);
}

/// Floating shortcut badge for the clickable item under the mouse. Only shown
/// while hovered and only for targets that have a keyboard equivalent.
fn render_hover_shortcut(frame: &mut Frame, area: Rect, state: &AppState) {
    let Some(kind) = state.hover_target.as_ref() else {
        return;
    };
    let Some(shortcut) = kind.shortcut_hint() else {
        return;
    };
    let Some(target) = state
        .layout
        .click_targets
        .iter()
        .find(|target| &target.kind == kind)
    else {
        return;
    };
    let label = format!(" [{shortcut}] ");
    let width = display_width(&label) as u16;
    if width == 0 || width > area.width || area.height == 0 {
        return;
    }
    let rect = hover_shortcut_rect(area, target.rect, width);
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            label,
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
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

/// Shared hover background for clickable rows and buttons.
pub(crate) const HOVER_BG: Color = Color::Rgb(70, 82, 120);

/// Paint the whole clickable row with the hover background. Existing span
/// backgrounds (badges) are preserved when requested.
pub(crate) fn apply_line_hover_bg(
    line: &mut Line<'static>,
    width: usize,
    preserve_existing_bg: bool,
) {
    let mut used = 0usize;
    for span in &mut line.spans {
        used += display_width(&span.content);
        if !preserve_existing_bg || span.style.bg.is_none() {
            span.style.bg = Some(HOVER_BG);
        }
    }
    if used < width {
        line.spans.push(Span::styled(
            " ".repeat(width - used),
            Style {
                bg: Some(HOVER_BG),
                ..Default::default()
            },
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

fn modal_row_rect(modal: &ModalLayout, y: u16) -> Rect {
    inner_row_rect(modal.rect, y)
}

fn build_click_targets(state: &AppState) -> Vec<ClickTarget> {
    let layout = &state.layout;
    let mut targets = Vec::new();
    let mut push = |kind: ClickKind, rect: Option<Rect>| {
        if let Some(rect) = rect {
            targets.push(ClickTarget { kind, rect });
        }
    };

    if let Some(modal) = &state.modal {
        let Some(modal_layout) = &layout.modal else {
            return targets;
        };
        match modal {
            Modal::Online(_) if !state.online_active => {
                for (y, index) in &modal_layout.provider_rows {
                    push(
                        ClickKind::OnlineChoice(*index),
                        Some(modal_row_rect(modal_layout, *y)),
                    );
                }
            }
            Modal::Picker(_) => {
                for (y, filtered_pos) in &modal_layout.picker_rows {
                    push(
                        ClickKind::PickerChoice(*filtered_pos),
                        Some(modal_row_rect(modal_layout, *y)),
                    );
                }
            }
            Modal::NewAgent(_) => {
                push(ClickKind::NewAgentSearchArea, modal_layout.search_area);
                for (y, index) in &modal_layout.search_rows {
                    push(
                        ClickKind::NewAgentSearchRow(*index),
                        Some(modal_row_rect(modal_layout, *y)),
                    );
                }
                for (y, index) in &modal_layout.provider_rows {
                    push(
                        ClickKind::NewAgentProviderRow(*index),
                        Some(modal_row_rect(modal_layout, *y)),
                    );
                }
                for (y, index) in &modal_layout.model_rows {
                    push(
                        ClickKind::NewAgentModelRow(*index),
                        Some(modal_row_rect(modal_layout, *y)),
                    );
                }
                push(ClickKind::NewAgentPrompt, modal_layout.prompt_area);
            }
            Modal::ShareFile(_) => {
                push(ClickKind::ShareFileConfirm, Some(modal_layout.rect));
            }
            Modal::Question(_) => {
                for (rect, index) in &modal_layout.question_tabs {
                    push(ClickKind::QuestionTab(*index), Some(*rect));
                }
                for (rect, index) in &modal_layout.question_options {
                    push(ClickKind::QuestionOption(*index), Some(*rect));
                }
                push(ClickKind::QuestionOtherInput, modal_layout.question_other_input);
                push(ClickKind::QuestionDismiss, modal_layout.question_dismiss);
                push(ClickKind::QuestionPrimary, modal_layout.question_primary);
            }
            Modal::PermissionDetail(_) => {
                push(ClickKind::PermissionModalPrev, modal_layout.permission_prev);
                push(ClickKind::PermissionModalNext, modal_layout.permission_next);
                push(
                    ClickKind::PermissionModalPlanToggle,
                    modal_layout.permission_plan_toggle,
                );
                push(
                    ClickKind::PermissionModalCheckStatus,
                    modal_layout.permission_check_status,
                );
                for (rect, index) in &modal_layout.permission_actions {
                    push(ClickKind::PermissionModalAction(*index), Some(*rect));
                }
            }
            Modal::CommandCenter(_) => {
                push(ClickKind::CommandCenterScope, modal_layout.command_center_scope);
                push(ClickKind::CommandCenterSearch, modal_layout.search_area);
                for (y, index) in &modal_layout.command_center_rows {
                    push(
                        ClickKind::CommandCenterRow(*index),
                        Some(modal_row_rect(modal_layout, *y)),
                    );
                }
            }
            Modal::Rewind(_) => {
                for (y, index) in &modal_layout.rewind_rows {
                    push(
                        ClickKind::RewindOption(*index),
                        Some(modal_row_rect(modal_layout, *y)),
                    );
                }
                push(ClickKind::RewindConfirm, modal_layout.rewind_confirm);
                push(ClickKind::RewindBack, modal_layout.rewind_back);
                push(ClickKind::RewindCancel, modal_layout.rewind_cancel);
            }
            Modal::Fork(_) => {
                push(ClickKind::ForkConfirm, modal_layout.fork_confirm);
                push(ClickKind::ForkCancel, modal_layout.fork_cancel);
            }
            Modal::GitDiff(_) => {
                push(ClickKind::GitDiffMode, modal_layout.git_diff_mode_btn);
                push(ClickKind::GitDiffRefresh, modal_layout.git_diff_refresh_btn);
                if let Some(files_area) = modal_layout.git_diff_files_area {
                    for (y, index) in &modal_layout.git_diff_file_rows {
                        push(
                            ClickKind::GitDiffFileRow(*index),
                            Some(inner_row_rect(files_area, *y)),
                        );
                    }
                }
                push(ClickKind::GitDiffContent, modal_layout.git_diff_content_area);
            }
            _ => {}
        }
        return targets;
    }

    // Priority matches click dispatch: smaller controls before the areas
    // that contain them (close × before tab, composer controls before body).
    push(ClickKind::SidebarTasks, layout.sidebar_tasks);
    push(ClickKind::SidebarSearch, layout.sidebar_search);
    push(ClickKind::SidebarHistory, layout.sidebar_history);
    push(ClickKind::SidebarSchedules, layout.sidebar_schedules);
    push(ClickKind::SidebarBot, layout.sidebar_bot);
    push(ClickKind::BotTicketsButton, layout.bot_tickets_button);
    push(ClickKind::BotSettingsButton, layout.bot_settings_button);
    if let (Some(rect), Some(agent)) = (layout.agent_id_button, state.current_agent()) {
        push(ClickKind::AgentIdCopy(agent.id.clone()), Some(rect));
    }
    push(ClickKind::BotSettingsTickets, layout.bot_settings_tickets);
    for (rect, index) in &layout.bot_ticket_rows {
        push(ClickKind::BotTicketRow(*index), Some(*rect));
    }
    push(
        ClickKind::BotTicketToggleClosed,
        layout.bot_ticket_toggle_closed,
    );
    for (rect, agent_id) in &layout.bot_ticket_agent_links {
        push(ClickKind::BotTicketAgent(agent_id.clone()), Some(*rect));
    }
    for (rect, index) in &layout.bot_agent_config_edit_btns {
        push(ClickKind::BotAgentConfigEdit(*index), Some(*rect));
    }
    for (rect, index) in &layout.bot_agent_config_remove_btns {
        push(ClickKind::BotAgentConfigRemove(*index), Some(*rect));
    }
    for (rect, index) in &layout.bot_agent_config_rows {
        push(ClickKind::BotAgentConfigRow(*index), Some(*rect));
    }
    push(ClickKind::BotAgentConfigAdd, layout.bot_agent_config_add);
    push(
        ClickKind::BotAgentConfigClearLegacy,
        layout.bot_agent_config_clear_legacy,
    );
    push(
        ClickKind::BotAgentConfigSearchArea,
        layout.bot_agent_config_search_area,
    );
    for (rect, index) in &layout.bot_agent_config_search_rows {
        push(ClickKind::BotAgentConfigSearchRow(*index), Some(*rect));
    }
    for (rect, index) in &layout.bot_agent_config_provider_rows {
        push(ClickKind::BotAgentConfigProviderRow(*index), Some(*rect));
    }
    for (rect, index) in &layout.bot_agent_config_model_rows {
        push(ClickKind::BotAgentConfigModelRow(*index), Some(*rect));
    }
    push(
        ClickKind::BotSelfModelSearchArea,
        layout.bot_self_model_search_area,
    );
    for (rect, index) in &layout.bot_self_model_search_rows {
        push(ClickKind::BotSelfModelSearchRow(*index), Some(*rect));
    }
    for (rect, index) in &layout.bot_self_model_provider_rows {
        push(ClickKind::BotSelfModelProviderRow(*index), Some(*rect));
    }
    for (rect, index) in &layout.bot_self_model_model_rows {
        push(ClickKind::BotSelfModelModelRow(*index), Some(*rect));
    }
    push(ClickKind::HeaderStatus, layout.header_status);
    push(ClickKind::OnlineHeader, layout.online_header);
    push(ClickKind::StatusUsageBadge, layout.status_usage_badge);
    if state.total_pending_permissions() > 0 {
        push(ClickKind::PendingBadge, layout.pending_badge);
    }
    push(ClickKind::PermissionAllow, layout.permission_allow);
    push(ClickKind::PermissionDeny, layout.permission_deny);
    push(ClickKind::PermissionNext, layout.permission_next);
    push(ClickKind::PermissionDetails, layout.permission_details);
    push(
        ClickKind::PermissionQuestionOpen,
        layout.permission_question_open,
    );
    if let Some(ac_rect) = layout.composer_autocomplete_rect {
        for (y, index) in &layout.composer_autocomplete_rows {
            push(
                ClickKind::ComposerAutocompleteRow(*index),
                Some(inner_row_rect(ac_rect, *y)),
            );
        }
    }
    push(ClickKind::ComposerModel, layout.composer_model);
    push(ClickKind::ComposerThinking, layout.composer_thinking);
    push(ClickKind::ComposerMode, layout.composer_mode);
    push(ClickKind::ComposerSubagents, layout.composer_subagents);
    push(
        ClickKind::ComposerContextUsage,
        layout.composer_context_usage,
    );
    push(ClickKind::Composer, layout.composer);
    push(ClickKind::TabNew, layout.tab_new_button);
    for (rect, agent_id) in &layout.tab_close_buttons {
        push(ClickKind::TabClose(agent_id.clone()), Some(*rect));
    }
    for (rect, agent_id) in &layout.tab_items {
        push(ClickKind::TabSelect(agent_id.clone()), Some(*rect));
    }
    if let Some(sidebar) = layout.sidebar {
        if state.active_sidebar_panel() == SidebarPanelKind::Workspaces {
            push(ClickKind::SidebarHeader, layout.sidebar_header);
        }
        for (y, group_key) in &layout.sidebar_group_rows {
            push(
                ClickKind::SidebarGroup(group_key.clone()),
                Some(inner_row_rect(sidebar, *y)),
            );
        }
        for (y, workspace_id) in &layout.sidebar_rows {
            push(
                ClickKind::SidebarWorkspace(workspace_id.clone()),
                Some(inner_row_rect(sidebar, *y)),
            );
        }
        for (y, index) in &layout.sidebar_bot_rows {
            push(
                ClickKind::SidebarBotEntry(*index),
                Some(inner_row_rect(sidebar, *y)),
            );
        }
        push(ClickKind::HistorySearch, layout.sidebar_history_search);
        for (y, index) in &layout.sidebar_history_rows {
            push(
                ClickKind::HistoryRow(*index),
                Some(inner_row_rect(sidebar, *y)),
            );
        }
        for (y, index) in &layout.sidebar_schedule_rows {
            push(
                ClickKind::ScheduleRow(*index),
                Some(inner_row_rect(sidebar, *y)),
            );
        }
        for (y, index) in &layout.sidebar_schedule_run_rows {
            push(
                ClickKind::ScheduleRunRow(*index),
                Some(inner_row_rect(sidebar, *y)),
            );
        }
        push(ClickKind::TaskBoardSearch, layout.sidebar_task_search);
        for (y, key) in &layout.sidebar_task_rows {
            push(
                ClickKind::TaskBoardRow(key.clone()),
                Some(inner_row_rect(sidebar, *y)),
            );
        }
    }
    if let Some(timeline) = layout.timeline {
        for (index, (rect, _)) in layout.file_links.iter().enumerate() {
            push(ClickKind::FileLink(index), Some(*rect));
        }
        if let Some((rect, index)) = layout.timeline_rewind_button {
            push(ClickKind::TimelineRewind(index), Some(rect));
        }
        if let Some((rect, index)) = layout.timeline_fork_button {
            push(ClickKind::TimelineFork(index), Some(rect));
        }
        for (y, start, end) in &layout.timeline_collapsed_rows {
            push(
                ClickKind::TimelineCollapsed {
                    start: *start,
                    end: *end,
                },
                Some(inner_row_rect(timeline, *y)),
            );
        }
        for (y, index, is_tool) in &layout.timeline_rows {
            push(
                ClickKind::TimelineEntry {
                    index: *index,
                    is_tool: *is_tool,
                },
                Some(inner_row_rect(timeline, *y)),
            );
        }
    }

    targets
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
        OnlinePhase::Online => (None, Color::Green),
        OnlinePhase::Connecting => (Some("Connecting"), Color::Blue),
        OnlinePhase::Retrying(_) => (Some("Retrying"), Color::Yellow),
        _ => return None,
    };
    let name = if snapshot.name.trim().is_empty() {
        "Ait account".to_owned()
    } else {
        fit_text(snapshot.name.trim(), 16)
    };
    let dot = || Span::styled(" · ", Style::default().fg(Color::DarkGray));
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
                .fg(Color::White)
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
        Style::default().fg(Color::Gray),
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
    let sep = || Span::styled(" │ ", Style::default().fg(Color::DarkGray));
    let title_color = if state.connection.is_connected() {
        Color::Cyan
    } else {
        Color::DarkGray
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

fn render_header(frame: &mut Frame, area: Rect, state: &mut AppState) -> Option<Rect> {
    // Connected is the normal state, so it shows only the daemon version;
    // the transitional/error states keep their words.
    let (status_label, status_color) = match &state.connection {
        ConnectionStatus::Connected { version } => (format!("v{version}"), Color::Green),
        ConnectionStatus::Connecting => (state.connection.short_label(), Color::Yellow),
        ConnectionStatus::Disconnected { .. } => (state.connection.short_label(), Color::Red),
    };
    if area.width == 0 || area.height == 0 {
        return None;
    }

    let pending = state.total_pending_permissions();
    let mut badge_style = if pending > 0 {
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    if pending > 0 && state.is_hovered(&ClickKind::PendingBadge) {
        badge_style.bg = Some(HOVER_BG);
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
        spans.push(Span::styled(
            format!(
                " │ Agents: {}  Workspaces: {}",
                state.agents.len(),
                state.workspaces.len()
            ),
            Style::default().fg(Color::White),
        ));
        frame.render_widget(Paragraph::new(Line::from(spans)), left_area);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(badge_text, badge_style)))
                .alignment(ratatui::layout::Alignment::Right),
            right_area,
        );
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
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            format!("Agents:{}", state.agents.len()),
            Style::default(),
        ));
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
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::DarkGray));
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
        spans.push(Span::styled(fitted, Style::default().fg(Color::DarkGray)));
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
            spans.push(Span::styled("‹ ", Style::default().fg(Color::DarkGray)));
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
                    .bg(Color::Cyan)
                    .fg(Color::Black)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().bg(Color::Rgb(36, 40, 59)).fg(*color)
            };
            let hover_style = |mut style: Style| {
                style.bg = Some(HOVER_BG);
                if *active {
                    style.fg = Some(Color::White);
                }
                style
            };
            let hover_tab = state.is_hovered(&ClickKind::TabSelect(agent_id.clone()));
            let hover_close = state.is_hovered(&ClickKind::TabClose(agent_id.clone()));
            let rect = Rect::new(cursor_x, inner.y, w, 1);
            state.layout.tab_items.push((rect, agent_id.clone()));
            if rendered.ends_with("× ") && w >= 2 {
                let close_rect = Rect::new(cursor_x + w - 2, inner.y, 2, 1);
                state
                    .layout
                    .tab_close_buttons
                    .push((close_rect, agent_id.clone()));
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
            spans.push(Span::styled("› ", Style::default().fg(Color::DarkGray)));
            cursor_x = cursor_x.saturating_add(2);
        }
    }

    if cursor_x + (new_btn_w as u16) <= inner.x + inner.width {
        let btn_rect = Rect::new(cursor_x, inner.y, new_btn_w as u16, 1);
        state.layout.tab_new_button = Some(btn_rect);
        let mut btn_style = Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD);
        if state.is_hovered(&ClickKind::TabNew) {
            btn_style.bg = Some(HOVER_BG);
        }
        spans.push(Span::styled(new_btn_label, btn_style));
    }

    frame.render_widget(Paragraph::new(Line::from(spans)), inner);
}

fn render_conversation_area(frame: &mut Frame, area: Rect, state: &mut AppState) {
    if state.is_bot_tab_active() {
        let (tickets_btn, settings_btn) = bot::render_bot_chat(frame, area, state);
        state.layout.bot_tickets_button = tickets_btn;
        state.layout.bot_settings_button = settings_btn;
    } else {
        let timeline_rows = render_timeline_area(frame, area, state);
        state.layout.timeline_rows = timeline_rows.items;
        state.layout.timeline_collapsed_rows = timeline_rows.collapsed;
        state.layout.timeline_rewind_button = timeline_rows.rewind_button;
        state.layout.timeline_fork_button = timeline_rows.fork_button;
        state.layout.file_links = timeline_rows.file_links;
        state.layout.agent_id_button = timeline_rows.agent_id_button;
    }
}

fn render_timeline_area(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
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
        &mut view,
        state.focus == Focus::Timeline,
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
            let headline = if q_count > 1 {
                format!("{first_question} ({q_count} questions)")
            } else {
                first_question
            };
            let line1 = Line::from(vec![
                Span::styled(
                    "?",
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
                Span::styled(
                    fit_text(&headline, width.saturating_sub(2)),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ),
            ]);
            let answer_label = "[y] Answer";
            let next_label = "[p] Next pending";
            let plain_style = Style::default().fg(Color::White);
            let mut answer_style = Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD);
            if state.is_hovered(&ClickKind::PermissionQuestionOpen) {
                answer_style.bg = Some(HOVER_BG);
            }
            let mut next_style = plain_style;
            if state.is_hovered(&ClickKind::PermissionNext) {
                next_style.bg = Some(HOVER_BG);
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
            // Whole bar opens the question form; `[p] Next pending` is registered
            // ahead of it in click_targets so clicking Next still cycles.
            state.layout.permission_question_open = Some(inner);
            if inner.height >= 2 {
                let btn_y = inner.y + 1;
                let next_x = inner.x.saturating_add(answer_label.len() as u16 + 3);
                if next_x < inner.x + inner.width {
                    let next_w = (next_label.len() as u16).min(inner.x + inner.width - next_x);
                    state.layout.permission_next = Some(Rect::new(next_x, btn_y, next_w, 1));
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
        let border_color = if is_plan { Color::Cyan } else { Color::Yellow };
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
            summary_style.bg = Some(HOVER_BG);
        }
        let mut all_lines = Vec::with_capacity(summary_lines.len() + 1);
        for (idx, text) in summary_lines.iter().enumerate() {
            if idx == 0 {
                all_lines.push(Line::from(vec![
                    Span::styled(
                        "!",
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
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
        let plain_style = Style::default().fg(Color::White);
        let button_style = |kind: ClickKind, base: Style| {
            let mut style = base;
            if state.is_hovered(&kind) {
                style.bg = Some(HOVER_BG);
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
                button_style(ClickKind::PermissionAllow, Style::default().fg(Color::Green)),
                Some(ClickKind::PermissionAllow),
            ),
            ("  ".to_owned(), plain_style, None),
            (
                deny_label,
                button_style(ClickKind::PermissionDeny, Style::default().fg(Color::Red)),
                Some(ClickKind::PermissionDeny),
            ),
            ("  ".to_owned(), plain_style, None),
            (
                details_label,
                button_style(
                    ClickKind::PermissionDetails,
                    Style::default()
                        .fg(Color::Cyan)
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
                    Some(ClickKind::PermissionAllow) => state.layout.permission_allow = Some(rect),
                    Some(ClickKind::PermissionDeny) => state.layout.permission_deny = Some(rect),
                    Some(ClickKind::PermissionNext) => state.layout.permission_next = Some(rect),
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
        // Whole bar opens the details modal; Allow/Deny/Next are registered
        // ahead of it in click_targets so those buttons still trigger directly.
        state.layout.permission_details = Some(inner);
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
            let text =
                format!("! {total} pending approval(s) on other agents — press p or click to jump");
            let mut style = Style::default().fg(Color::Yellow);
            if state.is_hovered(&ClickKind::PermissionNext) {
                style.bg = Some(HOVER_BG);
            }
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    fit_text(&text, inner.width as usize),
                    style,
                ))),
                inner,
            );
            state.layout.permission_next = Some(inner);
        }
    }
}

fn render_status(frame: &mut Frame, area: Rect, state: &mut AppState) {
    let running = state.current_agent_running();
    let hints = match state.mode {
        InputMode::Insert if running => {
            " [Enter]发送 [Ctrl+J]暂存 [Shift+Enter]换行 [Esc]导航 [Ctrl+C]停止Agent [Ctrl+Q]退出 "
        }
        InputMode::Insert => {
            " [Enter]发送 [Ctrl+J]暂存 [Shift+Enter]换行 [Esc]导航 [Ctrl+Q]退出 "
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
    let fits = |badge_width: usize| {
        badge_width > 0 && badge_width + 1 + MIN_STATUS_HINTS_WIDTH <= width
    };
    let compact_badge = || {
        usage::status_badge_spans(state, false).filter(|(_, badge_width)| fits(*badge_width))
    };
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
    let badge_width = badge.as_ref().map(|(_, badge_width)| *badge_width).unwrap_or(0);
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
            Style::default().fg(Color::Gray),
        ))),
        Rect::new(
            area.x,
            area.y,
            hints_width as u16,
            area.height.min(1),
        ),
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
        frame.render_widget(
            Paragraph::new(line).alignment(Alignment::Right),
            badge_area,
        );
        state.layout.status_usage_badge = Some(badge_area);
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
            ..Default::default()
        });
        state.workspaces.push(Workspace {
            id: "wks_2".to_owned(),
            project_id: "prj_1".to_owned(),
            name: "ait-docs".to_owned(),
            title: Some("ait-docs".to_owned()),
            project_display_name: "ait".to_owned(),
            workspace_directory: "/tmp/ait-docs".to_owned(),
            status: "done".to_owned(),
            labels: vec![],
            ..Default::default()
        });
        state.agents = vec![
            AgentSnapshot {
                id: "agent-1".to_owned(),
                provider: "codex".to_owned(),
                cwd: "/tmp/ait".to_owned(),
                workspace_id: Some("wks_1".to_owned()),
                model: Some("gpt-5".to_owned()),
                thinking: Some("high".to_owned()),
                mode: Some("Auto".to_owned()),
                mode_id: Some("auto".to_owned()),
                available_modes: vec![
                    crate::client::protocol::SelectOption {
                        id: "auto".to_owned(),
                        label: "Auto".to_owned(),
                    },
                    crate::client::protocol::SelectOption {
                        id: "plan".to_owned(),
                        label: "Plan".to_owned(),
                    },
                ],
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
                    question_form: None,
                    raw: json!({}),
                }],
                requires_attention: true,
                attention_reason: Some("permission".to_owned()),
                updated_at: Some("2026-12-18T12:00:00Z".to_owned()),
                last_error: None,
                active_turn: None,
                host_id: String::new(),
                parent_agent_id: None,
                bot_scope: None,
                bot_dispatched: false,
                archived_at: None,
                last_usage: None,
                prompt_suggestion: None,
                rewind: Default::default(),
            },
            AgentSnapshot {
                id: "agent-2".to_owned(),
                provider: "antigravity".to_owned(),
                cwd: "/tmp/ait".to_owned(),
                workspace_id: Some("wks_1".to_owned()),
                model: None,
                thinking: None,
                mode: None,
                mode_id: None,
                available_modes: vec![],
                status: "idle".to_owned(),
                title: Some("summarize-doc".to_owned()),
                pending_permissions: vec![],
                requires_attention: false,
                attention_reason: None,
                updated_at: Some("2026-12-18T11:00:00Z".to_owned()),
                last_error: None,
                active_turn: None,
                host_id: String::new(),
                parent_agent_id: None,
                bot_scope: None,
                bot_dispatched: false,
                archived_at: None,
                last_usage: None,
                prompt_suggestion: None,
                rewind: Default::default(),
            },
            AgentSnapshot {
                id: "agent-3".to_owned(),
                provider: "opencode".to_owned(),
                cwd: "/tmp/ait-docs".to_owned(),
                workspace_id: Some("wks_2".to_owned()),
                model: None,
                thinking: None,
                mode: None,
                mode_id: None,
                available_modes: vec![],
                status: "idle".to_owned(),
                title: Some("update-readme".to_owned()),
                pending_permissions: vec![],
                requires_attention: false,
                attention_reason: None,
                updated_at: Some("2026-12-18T10:00:00Z".to_owned()),
                last_error: None,
                active_turn: None,
                host_id: String::new(),
                parent_agent_id: None,
                bot_scope: None,
                bot_dispatched: false,
                archived_at: None,
                last_usage: None,
                prompt_suggestion: None,
                rewind: Default::default(),
            },
        ];
        state.selected_workspace = Some("wks_1".to_owned());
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
    fn online_service_row_at_top_only_when_signed_in() {
        fn first_lines(state: &mut AppState) -> Vec<String> {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            (0..3)
                .map(|y| {
                    (0..120)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect::<String>()
                })
                .collect()
        }

        use crate::online::{Host, Snapshot as OnlineSnapshot};

        // Wide chars occupy two cells; squash whitespace like the help test.
        fn squash(text: &str) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }
        // Signed out: single header row, no online hint, no daemon WS URL,
        // and the normal Connected state shows only the version.
        let mut state = sample_state();
        let lines = first_lines(&mut state);
        assert!(lines[0].contains("Ait TUI"), "first line: {}", lines[0]);
        assert!(
            lines[0].contains("v0.3.21"),
            "version should be shown: {}",
            lines[0]
        );
        let top_squashed = squash(&lines[0]);
        assert!(
            !top_squashed.contains("Connected"),
            "local Connected word should be omitted: {}",
            lines[0]
        );
        assert!(
            !top_squashed.contains("在线"),
            "first line: {}",
            lines[0]
        );
        assert!(
            !top_squashed.contains("ws://127.0.0.1:7316/v1/ws"),
            "ws url must not be shown: {}",
            lines[0]
        );

        // Mid sign-in (browser callback still pending): still no online hint.
        state.online_active = true;
        state.online = OnlineSnapshot {
            phase: crate::online::Phase::SigningIn,
            ..Default::default()
        };
        let lines = first_lines(&mut state);
        assert!(lines[0].contains("Ait TUI"), "first line: {}", lines[0]);

        // Signed in and connected: the online hint is compressed into the
        // same single top row (no extra row, no service URL).
        state.online = OnlineSnapshot {
            phase: crate::online::Phase::Online,
            name: "Li Hua".to_owned(),
            center: "https://aitapp.cn".to_owned(),
            hosts: vec![Host::default(), Host::default()],
            ..Default::default()
        };
        let lines = first_lines(&mut state);
        let top = squash(&lines[0]);
        assert!(top.contains("AitTUI"), "top line: {}", lines[0]);
        assert!(
            top.contains("在线LiHua"),
            "online hint should be compressed to 在线 <name>: {}",
            lines[0]
        );
        assert!(
            !top.contains("在线服务"),
            "在线服务 should be shortened to 在线: {}",
            lines[0]
        );
        assert!(
            !top.contains("Connected"),
            "Connected word should be omitted: {}",
            lines[0]
        );
        assert!(top.contains("主机2"), "top line: {}", lines[0]);
        assert!(
            !top.contains("https://aitapp.cn"),
            "service url must not be shown: {}",
            lines[0]
        );
        assert!(lines[1].contains("┌"), "second line is body: {}", lines[1]);
    }

    #[test]
    fn online_login_modal_shows_full_url_and_file_fallback() {
        use crate::online::Snapshot as OnlineSnapshot;
        use crate::state::OnlineModal;

        let url = "https://ait.llj.click/api/v1/auth/authorize?redirect_uri=https%3A%2F%2Fait.llj.click%2Fdash&state=Ab3dEf7hIjKlMnOpQrStUv&code_challenge=abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ";
        let mut state = sample_state();
        state.apply_online_snapshot(OnlineSnapshot {
            phase: crate::online::Phase::SigningIn,
            browser_url: Some(url.to_owned()),
            manual_callback: true,
            awaiting_callback: true,
            ..Default::default()
        });
        state.modal = Some(Modal::Online(OnlineModal::default()));
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..36 {
            for x in 0..120 {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        // Drop whitespace and the modal's side borders so wrapped URL chunks
        // on consecutive lines reassemble into one contiguous string.
        let squashed: String = out
            .chars()
            .filter(|ch| !ch.is_whitespace() && *ch != '│')
            .collect();
        // Wrapped display chunks reassemble into the complete URL.
        assert!(squashed.contains(url), "modal missing full URL:\n{out}");
        assert!(
            squashed.contains("~/.config/ait-tui/login-url.txt"),
            "modal missing login-url file path:\n{out}"
        );
        assert!(
            squashed.contains("ssh<host>'cat~/.config/ait-tui/login-url.txt'|pbcopy"),
            "modal missing ssh retrieve command:\n{out}"
        );
    }

    #[test]
    fn clicking_header_status_or_online_row_opens_online_service_modal() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        fn squash(text: &str) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }

        fn frame_text(state: &mut AppState) -> String {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            squash(&out)
        }

        use crate::online::{Host, Snapshot as OnlineSnapshot};

        // Signed out: clicking `[v…]`/connection status still opens the modal
        // (which then shows the sign-in entry choices).
        let mut state = sample_state();
        render(&mut state, 120, 36);
        let status_rect = state.layout.header_status.expect("header status rect");
        input::handle_mouse(&mut state, left_click(status_rect.x + 1, status_rect.y));
        assert!(matches!(state.modal, Some(Modal::Online(_))));

        // Signed in: the top online row is clickable too, and the modal
        // carries the ait-app online service fields.
        state.modal = None;
        state.online_active = true;
        state.online = OnlineSnapshot {
            phase: crate::online::Phase::Online,
            name: "Li Hua".to_owned(),
            center: "https://aitapp.cn".to_owned(),
            hosts: vec![
                Host {
                    name: "t14".to_owned(),
                    state: "online".to_owned(),
                    node_id: Some("node-1".to_owned()),
                    server_id: Some("srv-1".to_owned()),
                    instance_id: Some("inst-1".to_owned()),
                    ..Default::default()
                },
                Host::default(),
            ],
            ..Default::default()
        };
        render(&mut state, 120, 36);
        let row = state.layout.online_header.expect("online header row");
        assert_eq!(row.y, 0);
        input::handle_mouse(&mut state, left_click(row.x + 2, row.y));
        assert!(matches!(state.modal, Some(Modal::Online(_))));
        let text = frame_text(&mut state);
        for expected in [
            "登录名:LiHua",
            "服务入口:",
            "当前连接地址:https://aitapp.cn",
            "账号到期时间:永不过期",
            "已登录在线服务",
            "1台在线·共2台",
        ] {
            assert!(text.contains(expected), "modal missing {expected}:\n{text}");
        }
    }

    #[test]
    fn new_agent_modal_defaults_to_last_agent_and_focuses_search() {
        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.selected_workspace = Some("wks_1".to_owned());
        let actions = state.open_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::FetchProviders]
        ));
        assert!(matches!(
            state.modal,
            Some(Modal::NewAgent(ref modal)) if modal.focus == crate::state::ModalFocus::Search
        ));
        render(&mut state, 120, 36);

        // 默认聚焦 Search：Tab 进入 Prompt 输入，再 Ctrl+S 用上次 Agent 的 provider/model 创建。
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
        );
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE),
        );
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE),
        );
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::CreateAgent { provider, model, prompt, .. }]
                if provider == "codex"
                    && model.as_deref() == Some("gpt-5")
                    && prompt == "hi"
        ));
        assert!(
            state.modal.is_none(),
            "Ctrl+S must close the New Agent modal immediately"
        );
        assert_eq!(state.status_message, "Creating agent with codex…");
        let text = render_text(&mut state, 120, 36);
        assert!(
            text.contains("Creating agent with codex"),
            "status line missing creating hint:\n{text}"
        );
    }

    #[test]
    fn share_file_modal_flow_attaches_received_file() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        state.server_capabilities = vec!["file.upload.request".to_owned()];

        // f 打开分享窗口：建投递目录、命令含 scp 与目录、并回复制到剪贴板。
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::CopyText { text }]
                if text.contains("scp") && text.contains("ait-tui-share")
        ));
        let drop_dir = match &state.modal {
            Some(Modal::ShareFile(modal)) => {
                assert!(modal.command.contains("wl-paste"));
                assert!(modal.command.contains("pbpaste"));
                assert!(modal.command.contains("basename"));
                assert!(modal.command.contains("scp"));
                assert!(modal.generic_command.contains("scp '<local file path>'"));
                assert!(modal.received.is_none());
                modal.drop_dir.clone()
            }
            other => panic!("share modal expected, got {other:?}"),
        };
        assert!(drop_dir.is_dir());
        render(&mut state, 120, 36);
        // 分享窗口占整页宽，命令尽量保持单行。
        assert_eq!(
            state.layout.modal.as_ref().map(|layout| layout.rect.width),
            Some(120)
        );
        render(&mut state, 80, 24);

        // 尚未收到文件时 Enter 只提示，不关闭、不附加。
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert!(matches!(state.modal, Some(Modal::ShareFile(_))));
        assert!(state.draft_attachments.is_empty());

        // 模拟本地把文件传到投递目录；两次 poll 后（大小稳定）才算收到。
        std::fs::write(drop_dir.join("note.txt"), b"hello").unwrap();
        state.poll_share_file();
        assert!(matches!(&state.modal, Some(Modal::ShareFile(modal)) if modal.received.is_none()));
        state.poll_share_file();
        assert!(matches!(
            &state.modal,
            Some(Modal::ShareFile(modal))
                if modal.received.as_ref().is_some_and(|file| file.file_name == "note.txt" && file.size == 5)
        ));
        render(&mut state, 120, 36);

        // Enter 确认：文件移入草稿存储、附加到草稿、关闭窗口、清理投递目录。
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert!(state.modal.is_none());
        assert_eq!(state.draft_attachments.len(), 1);
        assert_eq!(state.draft_attachments[0].file_name, "note.txt");
        assert_eq!(state.draft_attachments[0].mime_type, "text/plain");
        assert!(state.draft_attachments[0].path.is_file(), "stored attachment must exist");
        assert!(!drop_dir.exists(), "drop dir must be cleaned up");
        assert!(state.status_message.contains("note.txt"));
    }

    #[test]
    fn share_file_modal_esc_cleans_up_drop_dir() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE),
        );
        let drop_dir = match &state.modal {
            Some(Modal::ShareFile(modal)) => modal.drop_dir.clone(),
            other => panic!("share modal expected, got {other:?}"),
        };
        assert!(drop_dir.is_dir());
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert!(state.modal.is_none());
        assert!(!drop_dir.exists());
        assert!(state.draft_attachments.is_empty());
    }

    #[test]
    fn archive_workspace_opens_confirm_and_removes_workspace_on_success() {
        use crate::state::OTHER_WORKSPACE_ID;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.selected_agent = Some("agent-1".to_owned());

        // A 打开确认弹窗，预填当前 Workspace 与其 Agent 数。
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('A'), KeyModifiers::SHIFT),
        );
        assert!(actions.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::ArchiveWorkspace(modal))
                if modal.workspace_id == "wks_1"
                    && modal.title == "ait"
                    && modal.agent_count == 2
                    && !modal.pending
        ));
        render(&mut state, 120, 36);
        render(&mut state, 80, 24);

        // Esc 取消，不产生 Action。
        let actions = input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(actions.is_empty());
        assert!(state.modal.is_none());

        // 重新打开后 Enter 确认：发出 ArchiveWorkspace 且进入 pending。
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('A'), KeyModifiers::SHIFT),
        );
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::ArchiveWorkspace { workspace_id }]
                if workspace_id == "wks_1"
        ));
        assert!(matches!(
            state.modal,
            Some(Modal::ArchiveWorkspace(ref modal)) if modal.pending
        ));

        // 失败结果：弹窗保留、清除 pending 并显示错误。
        state.on_rpc_result(
            "workspace.archive.request",
            json!({"workspaceId": "wks_1", "archivedAt": null, "error": "Workspace not found: wks_1"}),
        );
        assert!(matches!(
            state.modal,
            Some(Modal::ArchiveWorkspace(ref modal))
                if !modal.pending
                    && modal.error.as_deref() == Some("Workspace not found: wks_1")
        ));
        assert!(state.workspaces.iter().any(|ws| ws.id == "wks_1"));

        // 成功结果：Workspace 与其 Agents 一并移除、弹窗关闭、自动选中邻位 Workspace。
        let actions = state.on_rpc_result(
            "workspace.archive.request",
            json!({"workspaceId": "wks_1", "archivedAt": "2026-12-19T12:00:00Z", "error": null}),
        );
        let _ = actions;
        assert!(state.modal.is_none());
        assert!(!state.workspaces.iter().any(|ws| ws.id == "wks_1"));
        assert!(!state.agents.iter().any(|agent| agent.id == "agent-1" || agent.id == "agent-2"));
        assert_eq!(state.selected_workspace.as_deref(), Some("wks_2"));
        assert_eq!(state.status_message, "Workspace archived");

        // 选中 __other__ 时不打开弹窗，只提示。
        let mut other = sample_state();
        other.selected_workspace = Some(OTHER_WORKSPACE_ID.to_owned());
        other.selected_agent = Some("agent-3".to_owned());
        let actions = other.open_archive_workspace_modal();
        assert!(actions.is_empty());
        assert!(other.modal.is_none());
        assert_eq!(other.status_message, "No workspace selected to archive");
    }

    #[test]
    fn new_workspace_modal_creates_directory_and_worktree_requests() {
        use crate::state::{Modal as StateModal, WorkspaceField, WorkspaceKind, WorktreeAction};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('N'), KeyModifiers::SHIFT),
        );
        assert!(actions.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::NewWorkspace(modal))
                if modal.kind == WorkspaceKind::Directory
                    && modal.field == WorkspaceField::Path
                    && modal.path.text() == "/tmp/ait"
        ));
        render(&mut state, 120, 36);
        render(&mut state, 80, 24);

        // Shift+Tab 切到 Kind，→ 切到 Worktree，再 Tab 回 Path。
        input::handle_key(&mut state, KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        assert!(matches!(
            state.modal,
            Some(Modal::NewWorkspace(ref modal)) if modal.field == WorkspaceField::Kind
        ));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        assert!(matches!(
            state.modal,
            Some(Modal::NewWorkspace(ref modal))
                if modal.kind == WorkspaceKind::Worktree
                    && modal.action == WorktreeAction::BranchOff
        ));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert!(matches!(
            state.modal,
            Some(Modal::NewWorkspace(ref modal)) if modal.field == WorkspaceField::Path
        ));

        // 空路径校验。
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
        );
        assert!(actions.is_empty());
        assert!(matches!(
            state.modal,
            Some(Modal::NewWorkspace(ref modal))
                if modal.error.as_deref() == Some("Enter a repository path")
        ));

        // Worktree branch-off 请求。
        if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
            modal.kind = WorkspaceKind::Worktree;
            modal.path.set_text("/tmp/repo");
            modal.branch.set_text("feat/new");
            modal.base_branch.set_text("main");
            modal.title.set_text("New Worktree");
        }
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Request { method, params }]
                if method == "workspace.create.request"
                    && params["source"]["kind"] == "worktree"
                    && params["source"]["cwd"] == "/tmp/repo"
                    && params["source"]["action"] == "branch-off"
                    && params["source"]["branchName"] == "feat/new"
                    && params["source"]["baseBranch"] == "main"
                    && params["title"] == "New Worktree"
                    && params["idempotencyKey"].as_str().is_some_and(|key| !key.is_empty())
        ));
        assert!(matches!(
            state.modal,
            Some(Modal::NewWorkspace(ref modal)) if modal.pending
        ));

        // 创建失败：保留弹窗并显示错误，同时换新的幂等键。
        let key_before = match &state.modal {
            Some(Modal::NewWorkspace(modal)) => modal.idempotency_key.clone(),
            _ => unreachable!(),
        };
        state.on_rpc_result(
            "workspace.create.request",
            json!({"workspace": null, "error": "Directory does not exist"}),
        );
        assert!(matches!(
            state.modal,
            Some(Modal::NewWorkspace(ref modal))
                if !modal.pending
                    && modal.error.as_deref() == Some("Directory does not exist")
                    && modal.idempotency_key != key_before
        ));

        // 成功：加入列表、关闭弹窗并选中新 Workspace。
        let actions = state.on_rpc_result(
            "workspace.create.request",
            json!({
                "workspace": {
                    "id": "wks_new",
                    "projectId": "prj_1",
                    "projectDisplayName": "repo",
                    "name": "new-worktree",
                    "title": "New Worktree",
                    "workspaceDirectory": "/tmp/new-worktree",
                    "status": "done",
                    "labels": []
                },
                "error": null
            }),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.selected_workspace.as_deref(), Some("wks_new"));
        assert!(state.workspaces.iter().any(|ws| ws.id == "wks_new"));
        assert_eq!(state.status_message, "Created workspace New Worktree");
        let _ = actions;

        // Directory kind 请求。
        let mut directory_modal = crate::state::NewWorkspaceModal {
            idempotency_key: "dir-key".to_owned(),
            ..Default::default()
        };
        directory_modal.path.set_text("/tmp/plain-dir");
        directory_modal.title.set_text("Plain Dir");
        state.modal = Some(StateModal::NewWorkspace(directory_modal));
        let actions = state.submit_new_workspace_modal();
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Request { method, params }]
                if method == "workspace.create.request"
                    && params["source"]["kind"] == "directory"
                    && params["source"]["path"] == "/tmp/plain-dir"
                    && params["title"] == "Plain Dir"
                    && params["idempotencyKey"] == "dir-key"
        ));
    }

    #[test]
    fn new_workspace_modal_routes_creation_to_selected_host() {
        use crate::state::{HostInfo, Modal as StateModal, WorkspaceField};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.hosts.push(HostInfo {
            id: "node-1".to_owned(),
            label: "t14".to_owned(),
            server_id: "srv-remote".to_owned(),
        });
        state.open_new_workspace_modal();
        // Default host is the current workspace's host (local here).
        assert!(matches!(
            &state.modal,
            Some(StateModal::NewWorkspace(modal))
                if modal.selected_host_id() == "local"
        ));
        render(&mut state, 120, 36);

        // Tab backwards from Path lands on Kind, then Host; → picks t14.
        input::handle_key(&mut state, KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        assert!(matches!(
            &state.modal,
            Some(StateModal::NewWorkspace(modal)) if modal.field == WorkspaceField::Host
        ));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        assert!(matches!(
            &state.modal,
            Some(StateModal::NewWorkspace(modal)) if modal.selected_host_id() == "node-1"
        ));
        // Paste while a toggle field is focused must not leak into Path.
        let path_before = match &state.modal {
            Some(StateModal::NewWorkspace(modal)) => modal.path.text().to_owned(),
            _ => unreachable!(),
        };
        input::handle_paste(&mut state, "/evil");
        assert!(matches!(
            &state.modal,
            Some(StateModal::NewWorkspace(modal)) if modal.path.text() == path_before
        ));

        if let Some(StateModal::NewWorkspace(modal)) = &mut state.modal {
            modal.path.set_text("/tmp/remote-proj");
        }
        let actions = state.submit_new_workspace_modal();
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::RequestTo { host_id, method, params }]
                if host_id == "node-1"
                    && method == "workspace.create.request"
                    && params["source"]["kind"] == "directory"
                    && params["source"]["path"] == "/tmp/remote-proj"
        ));

        // The created workspace is tagged with the routed host on success.
        state.on_rpc_result_for_host(
            "workspace.create.request",
            json!({
                "workspace": {
                    "id": "wks_remote_new",
                    "projectId": "prj_9",
                    "projectDisplayName": "remote-proj",
                    "name": "remote-proj",
                    "workspaceDirectory": "/tmp/remote-proj",
                    "status": "done",
                    "labels": []
                },
                "error": null
            }),
            "node-1",
        );
        let created = state
            .workspaces
            .iter()
            .find(|workspace| workspace.id == "wks_remote_new")
            .expect("created remote workspace");
        assert_eq!(created.host_id, "node-1");
        assert_eq!(state.selected_workspace.as_deref(), Some("wks_remote_new"));
    }

    #[test]
    fn ctrl_enter_sends_without_queueing_running_agent_message() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.mode = InputMode::Insert;
        state.composer.set_text("follow up after this turn");
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
        );
        assert!(
            matches!(
                actions.as_slice(),
                [crate::state::Action::SendMessage {
                    agent_id,
                    text,
                    active_turn_behavior,
                    ..
                }] if agent_id == "agent-1"
                    && text == "follow up after this turn"
                    && active_turn_behavior.is_none()
            ),
            "Ctrl+Enter 不再暂存，应按普通发送处理: {actions:?}"
        );
        assert_eq!(state.status_message, "Sending message…");
        assert!(state.composer.is_empty());

        state.on_rpc_result("agent.message.send.request", json!({ "accepted": true }));
        assert_eq!(state.status_message, "Message sent");
    }

    #[test]
    fn ctrl_j_queues_running_agent_message_and_shows_hint_when_running() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.mode = InputMode::Insert;

        // 运行态 Insert 底部提示也应包含暂存快捷键提示（只有 Ctrl+J）。
        let rendered = render_text(&mut state, 140, 36);
        assert!(
            rendered.contains("[Ctrl+J]") && rendered.contains("Ctrl+J 暂"),
            "running insert status bar and composer title should show queue hint:\n{rendered}"
        );
        assert!(
            !rendered.contains("Ctrl+Enter/J") && !rendered.contains("Ctrl+Enter/Ctrl+J"),
            "running insert hint should not mention Ctrl+Enter:\n{rendered}"
        );

        state.composer.set_text("queued via ctrl+j");
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::SendMessage {
                agent_id,
                text,
                active_turn_behavior,
                ..
            }] if agent_id == "agent-1"
                && text == "queued via ctrl+j"
                && active_turn_behavior.as_deref() == Some("queue")
        ));
        assert_eq!(state.status_message, "Message queued");
        assert!(state.composer.is_empty());

        state.on_rpc_result("agent.message.send.request", json!({ "accepted": true }));
        assert_eq!(state.status_message, "Message queued");

        // 空闲 Agent：Ctrl+J 等同普通发送。
        state.selected_agent = Some("agent-2".to_owned());
        state.composer.set_text("send via ctrl+j");
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::SendMessage {
                agent_id,
                text,
                active_turn_behavior,
                ..
            }] if agent_id == "agent-2"
                && text == "send via ctrl+j"
                && active_turn_behavior.is_none()
        ));
        assert_eq!(state.status_message, "Sending message…");
        state.on_rpc_result("agent.message.send.request", json!({ "accepted": true }));
        assert_eq!(state.status_message, "Message sent");
    }

    #[test]
    fn alt_h_l_moves_current_tab_in_tab_bar() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        render(&mut state, 120, 36);
        let before: Vec<String> = state
            .layout
            .tab_items
            .iter()
            .map(|(_, id)| id.clone())
            .collect();
        assert_eq!(before.len(), 2);
        state.selected_agent = Some(before[0].clone());

        // Alt+L 向右移动当前 Tab。
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('l'), KeyModifiers::ALT),
        );
        render(&mut state, 120, 36);
        let after: Vec<String> = state
            .layout
            .tab_items
            .iter()
            .map(|(_, id)| id.clone())
            .collect();
        assert_eq!(after, [before[1].clone(), before[0].clone()]);

        // Alt+H 移回原位。
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('h'), KeyModifiers::ALT),
        );
        render(&mut state, 120, 36);
        let restored: Vec<String> = state
            .layout
            .tab_items
            .iter()
            .map(|(_, id)| id.clone())
            .collect();
        assert_eq!(restored, before);
        assert_eq!(state.selected_agent.as_deref(), Some(before[0].as_str()));
    }

    #[test]
    fn lowercase_h_l_switches_tabs_and_upper_r_renames_current_tab() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        render(&mut state, 120, 36);
        let tabs: Vec<String> = state
            .layout
            .tab_items
            .iter()
            .map(|(_, id)| id.clone())
            .collect();
        assert_eq!(tabs.len(), 2);
        state.selected_agent = Some(tabs[0].clone());

        // 小写 h / l 切换 Tab。
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE),
        );
        assert_eq!(state.selected_agent.as_deref(), Some(tabs[1].as_str()));
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE),
        );
        assert_eq!(state.selected_agent.as_deref(), Some(tabs[0].as_str()));

        // 主区焦点下 R 打开重命名 Agent Tab 弹窗并预填标题；Ctrl+U 清空后输入新名并 Enter 提交。
        state.focus = crate::state::Focus::Timeline;
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('R'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameAgent(modal)) if !modal.name.text().is_empty()
        ));
        render(&mut state, 120, 36);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        for ch in "renamed".chars() {
            input::handle_key(
                &mut state,
                KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
            );
        }
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Request { method, params }]
                if method == "agent.update.request"
                    && params["agentId"] == tabs[0].as_str()
                    && params["name"] == "renamed"
        ));
        // 等待响应期间 Esc 不关闭弹窗。
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(matches!(state.modal, Some(Modal::RenameAgent(_))));

        state.on_rpc_result(
            "agent.update.request",
            json!({"agentId": tabs[0], "accepted": true}),
        );
        assert!(state.modal.is_none());
        assert_eq!(
            state.agent_by_id(&tabs[0]).unwrap().title.as_deref(),
            Some("renamed")
        );
    }

    #[test]
    fn upper_r_in_sidebar_renames_current_workspace() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        assert_eq!(state.focus, crate::state::Focus::Sidebar);

        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('R'), KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameWorkspace(modal))
                if modal.workspace_id == "wks_1" && modal.name.text() == "ait"
        ));
        render(&mut state, 120, 36);
        render(&mut state, 80, 24);

        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        for ch in "renamed-ws".chars() {
            input::handle_key(
                &mut state,
                KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
            );
        }
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::RequestTo { host_id, method, params }]
                if host_id == "local"
                    && method == "workspace.title.set.request"
                    && params["workspaceId"] == "wks_1"
                    && params["title"] == "renamed-ws"
        ));
        // 等待响应期间 Esc 不关闭弹窗。
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(matches!(state.modal, Some(Modal::RenameWorkspace(_))));

        state.on_rpc_result(
            "workspace.title.set.request",
            json!({"workspaceId": "wks_1", "accepted": true, "title": "renamed-ws"}),
        );
        assert!(state.modal.is_none());
        assert_eq!(
            state
                .workspaces
                .iter()
                .find(|workspace| workspace.id == "wks_1")
                .unwrap()
                .display_name(),
            "renamed-ws"
        );
        assert_eq!(state.status_message, "Workspace renamed");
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
                thinking_options: vec![],
            }],
            ..Default::default()
        }));
        render(&mut state, 120, 36);
        render(&mut state, 80, 24);

        // NewAgent global model search results render at 80x24 without panic.
        state.provider_models_cache.insert(
            "codex".to_owned(),
            vec![crate::client::protocol::ModelInfo {
                id: "gpt-5".to_owned(),
                label: "GPT-5".to_owned(),
                thinking_options: vec![],
            }],
        );
        state.modal = Some(Modal::NewAgent(crate::state::NewAgentModal {
            providers: vec![crate::client::protocol::ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            }],
            focus: crate::state::ModalFocus::Search,
            search_filter: "gpt".to_owned(),
            ..Default::default()
        }));
        render(&mut state, 80, 24);
        render(&mut state, 120, 36);

        state.modal = Some(Modal::Help);
        render(&mut state, 120, 36);

        // Only another agent has a pending approval.
        state.modal = None;
        state.selected_agent = Some("agent-2".to_owned());
        render(&mut state, 120, 36);

        // Tiny terminal fallback.
        render(&mut state, 16, 6);
    }

    fn frame_text_of(state: &mut AppState, width: u16, height: u16) -> String {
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

    fn render_help_text(width: u16, height: u16) -> String {
        let mut state = sample_state();
        state.modal = Some(Modal::Help);
        frame_text_of(&mut state, width, height)
    }

    fn collect_help_text(width: u16, height: u16) -> String {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut state = sample_state();
        state.modal = Some(Modal::Help);
        state.help_scroll = 0;
        state.help_page_rows = 0;
        let mut all = String::new();
        let mut last_scroll = None;
        loop {
            let frame = frame_text_of(&mut state, width, height);
            let scroll = state.help_scroll;
            if last_scroll == Some(scroll) {
                break;
            }
            // 逐页拼接时去掉模态框首尾边框/标题/翻页提示，避免跨页标题或条目被边框文本打断。
            let lines: Vec<&str> = frame.lines().collect();
            if lines.len() > 2 {
                for line in &lines[1..lines.len() - 1] {
                    all.push_str(line);
                    all.push('\n');
                }
            } else {
                all.push_str(&frame);
            }
            last_scroll = Some(scroll);
            input::handle_key(
                &mut state,
                KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
            );
        }
        all
    }

    fn flatten_help(text: &str) -> String {
        text.chars()
            .filter(|ch| {
                !ch.is_whitespace() && !matches!(ch, '┌' | '┐' | '└' | '┘' | '│' | '─' | '▍')
            })
            .collect()
    }

    #[test]
    fn help_modal_groups_by_ui_region_and_fits_80x24() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        // 80x24：单栏顺序展示左右两栏全部内容并支持滚动，底部固定颜色图例。
        let top = render_help_text(80, 24);
        let top_flat = flatten_help(&top);
        assert!(
            top_flat.contains(&flatten_help("全局（任意位置）")),
            "help should start with global section:\n{top}"
        );
        assert!(
            top.contains("1-19/")
                && top_flat.contains(&flatten_help("j/k ↑↓ PgUp/PgDn g/G 滚动")),
            "missing scroll position/hint:\n{top}"
        );
        assert!(
            top_flat.contains(&flatten_help("Esc / ? / q / Enter 关闭")),
            "missing close hint:\n{top}"
        );
        // PageDown 10 行后位置提示更新并显示后续内容。
        let mut state = sample_state();
        state.modal = Some(Modal::Help);
        let _ = frame_text_of(&mut state, 80, 24);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        );
        let scrolled = frame_text_of(&mut state, 80, 24);
        assert!(
            scrolled.contains("11-29/"),
            "missing updated scroll position:\n{scrolled}"
        );

        let flat = flatten_help(&collect_help_text(80, 24));
        for heading in [
            "全局（任意位置）",
            "Normal 功能键",
            "顶部 Tab 栏",
            "左侧 Sidebar",
            "History（历史）",
            "Schedules（计划）",
            "任务看板（Task Board）",
            "权限审批条（Timeline 下方）",
            "文件预览 Tab",
            "Picker",
            "新建 Agent",
            "重命名 Tab",
            "新建 Workspace",
            "归档 Workspace",
            "分享文件",
            "主区 Timeline",
            "底部 Composer",
            "Bot Tab",
            "命令面板",
            "Usage",
            "Context Usage",
            "Git Changes",
            "帮助",
            "Question",
            "Permission Details",
            "Rewind",
            "Online Service",
            "颜色图例",
        ] {
            assert!(
                flat.contains(&flatten_help(heading)),
                "help missing heading {heading}"
            );
        }
        for entry in [
            "Ctrl+Q / Ctrl+C",
            "Ctrl+K / /",
            "h / l",
            "Alt+h / l",
            "重命名当前 Tab",
            "1-9",
            "Ctrl+W",
            "PgUp / PgDn",
            "Shift+Enter",
            "Ctrl+J",
            "暂存消息到下一轮",
            "新建 Workspace",
            "归档当前 Workspace",
            "分享",
            "历史",
            "计划",
            "Ctrl+S",
            "Tab / Shift+Tab",
            "y / d",
            "o/u/D/f",
            "S/B/b/K",
            "全局 Bot 目录",
            "任务看板",
            "直接跳转对应 Agent Tab（无详情页）",
            "清除 attention / 归档确认",
            "聚焦搜索 / 应用搜索 / 清除搜索",
            "取消归档并打开 / 刷新",
            "切换字段 Host/Kind/Path/Action/Branch/Base/Title",
            "文件到达后确认附加到当前草稿",
            "回退选中 user_message（Rewind，两步确认）",
            "斜杠命令补全（行首/空白后）/ 文件与目录引用补全",
            "运行中暂存消息到下一轮（空闲时发送）",
            "Ctrl+←/→ · Alt+B/F",
            "仅关闭 Bot Tab 视图并回到 Agent Tab",
            "回答阻塞问题 / 刷新 / 返回列表",
            "确认移除或重置 / 返回设置",
            "选中文件向 Composer 插入 @路径 并进入 Insert",
            "点击底栏用度角标",
            "关闭并切换到账号级 Usage 额度弹窗",
            "比较模式 / 忽略空白 / 软换行 / 刷新",
            "滚轮滚动 3 行 / 任意点击关闭",
            "Dismiss / Skip",
            "检查状态（uncertain 时刷新）",
            "提交 agent.rewind.request（pending 锁定）",
            "复制登录 URL 到剪贴板（生成时自动复制）",
            "! pending",
            "● running",
            "○ idle",
            "空闲/未知",
            "◌ initializing",
            "✕ error",
            "· closed",
            "选中 Tab：青底黑字",
            "未选中 Tab：深色底 + 状态色",
            "Esc / Ctrl+A/E/U",
        ] {
            assert!(
                flat.contains(&flatten_help(entry)),
                "help missing entry {entry}"
            );
        }

        // 120x36 宽屏双栏：顶部同时可见左右两栏，滚动可到达底部与颜色图例。
        let wide_top = flatten_help(&render_help_text(120, 36));
        assert!(wide_top.contains(&flatten_help("全局（任意位置）")));
        assert!(wide_top.contains(&flatten_help("主区 Timeline")));
        let wide_all = flatten_help(&collect_help_text(120, 36));
        for heading in [
            "顶部 Tab 栏",
            "左侧 Sidebar",
            "History（历史）",
            "Schedules（计划）",
            "任务看板（Task Board）",
            "权限审批条（Timeline 下方）",
            "文件预览 Tab",
            "主区 Timeline",
            "底部 Composer",
            "Bot Tab",
            "命令面板",
            "Usage",
            "Context Usage",
            "Git Changes",
            "帮助",
            "Question",
            "Permission Details",
            "Rewind",
            "Online Service",
            "颜色图例",
        ] {
            assert!(
                wide_all.contains(&flatten_help(heading)),
                "wide help missing heading {heading}"
            );
        }

        // 窄屏 / 矮屏不丢右栏与图例，PageDown 按可见行数滚动不跳行。
        for (width, height) in [(40, 12), (24, 10)] {
            let narrow = flatten_help(&collect_help_text(width, height));
            assert!(
                narrow.contains(&flatten_help("主区 Timeline")),
                "{width}x{height} dropped right column"
            );
            assert!(
                narrow.contains(&flatten_help("Online Service")),
                "{width}x{height} dropped lower sections"
            );
            assert!(
                narrow.contains(&flatten_help("颜色图例")),
                "{width}x{height} dropped legend"
            );
        }
        // 低于应用最小尺寸时走全局 too-small 提示且不 panic。
        let _ = render_help_text(16, 6);
    }

    #[test]
    fn help_modal_uses_available_width_on_wide_terminals() {
        let mut state = sample_state();
        state.modal = Some(Modal::Help);
        let _ = frame_text_of(&mut state, 200, 50);
        let rect = state.layout.modal.as_ref().expect("help modal layout").rect;
        assert_eq!(
            rect.width, 198,
            "help modal should use terminal width minus 2-col margin"
        );
        // Wider columns fit long descriptions on one line instead of wrapping tightly.
        let wide = flatten_help(&frame_text_of(&mut state, 200, 50));
        assert!(
            wide.contains(&flatten_help("退出 / 取消当前运行（无运行时退出）")),
            "wide help should show full descriptions"
        );
    }

    #[test]
    fn usage_modal_renders_quotas_history_and_keys() {
        use crate::state::UsageModal;
        use crate::usage::{UsageLedgerSummary, UsageListResult, UsageRange};

        fn frame_text(state: &mut AppState, width: u16, height: u16) -> String {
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

        let mut state = sample_state();
        state.server_capabilities = vec![
            "provider.usage.list.request".to_owned(),
            "provider.usage.ledger.request".to_owned(),
        ];
        let actions = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('u'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        assert_eq!(actions.len(), 2);
        assert!(matches!(state.modal, Some(Modal::Usage(_))));
        state.usage.list = Some(UsageListResult::from_value(&json!({
            "fetchedAt": "2026-12-19T11:34:42Z",
            "providers": [{
                "providerId": "antigravity",
                "displayName": "Antigravity",
                "status": "available",
                "planLabel": "Pro",
                "accountLabel": "me@example.test",
                "sourceLabel": "Antigravity CLI /usage",
                "windows": [{
                    "id": "gemini-5h", "label": "Gemini Models · 5 hours",
                    "shortLabel": "5h", "usedPct": 27.7, "remainingPct": 72.3,
                    "resetsAt": "2099-12-19T12:06:36Z", "tone": "ok"
                }],
                "balances": [{
                    "id": "credits", "label": "Credits", "remaining": 400, "unit": "credits"
                }],
                "details": [{
                    "id": "api", "label": "API", "value": "Balance available"
                }]
            }]
        })));
        state.modal = Some(Modal::Usage(UsageModal {
            supports_list: true,
            supports_ledger: true,
            ledger: Some(UsageLedgerSummary::from_value(
                &json!({
                    "rows": [{
                        "key": {"provider": "codex", "model": "gpt-5", "day": "2026-12-18"},
                        "calls": 2, "failedCalls": 1, "requests": 2,
                        "inputTokens": 100, "outputTokens": 20,
                        "cacheReadTokens": 30, "cacheWriteTokens": 40,
                        "reportedCostUsd": 0.25, "costReportedRequests": 2
                    }],
                    "since": 1_700_000_000_000i64
                }),
                1_690_000_000_000i64,
            )),
            range: UsageRange::Days7,
            ledger_loading: false,
            ..Default::default()
        }));

        let text = frame_text(&mut state, 120, 40);
        assert!(text.contains("Plan Usage"), "{text}");
        assert!(text.contains("Antigravity"));
        assert!(text.contains("28% used"), "{text}");
        assert!(text.contains("Credits"));
        assert!(text.contains("Usage History"));
        assert!(text.contains("By Provider"));
        assert!(text.contains("Reported cost $0.25"));
        assert!(text.contains("7d"));

        // `t` switches percentages to remaining, `r` forces a refresh.
        input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('t'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        let text = frame_text(&mut state, 120, 40);
        assert!(text.contains("72% left"));

        let actions = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('r'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            crate::state::Action::Request { method, params }
                if method == "provider.usage.list.request"
                    && params == &json!({"forceRefresh": true})
        ));

        // `r` issued a fresh ledger request for 7d; answer it before switching range.
        state.on_rpc_result(
            "provider.usage.ledger.request",
            json!({ "rows": [], "since": 1_700_000_000_000i64 }),
        );

        // `1` switches the history range to 24h.
        let actions = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('1'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Request { method, params }]
                if method == "provider.usage.ledger.request"
                    && params["to"].as_i64().unwrap() - params["from"].as_i64().unwrap()
                        == UsageRange::Hours24.duration_ms()
        ));

        // PgDn scrolls the content; j/k now move the usage-window selection.
        let before = match &state.modal {
            Some(Modal::Usage(modal)) => modal.scroll,
            _ => 0,
        };
        input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::PageDown,
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        let after = match &state.modal {
            Some(Modal::Usage(modal)) => modal.scroll,
            _ => 0,
        };
        assert!(after > before);

        // Narrow terminal also renders without panic; Esc closes.
        let _ = frame_text(&mut state, 80, 24);
        input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Esc,
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        assert!(state.modal.is_none());
    }

    #[test]
    fn running_current_agent_shows_animated_working_indicator() {
        fn frame_text(state: &mut AppState) -> String {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
            }
            out.chars().filter(|ch| !ch.is_whitespace()).collect()
        }

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.animation_tick = 0;
        assert!(frame_text(&mut state).contains("⠋正在工作…"));
        assert!(frame_text(&mut state).contains("x/Ctrl+C停止"));
        state.animation_tick = 1;
        assert!(frame_text(&mut state).contains("⠙正在工作…"));

        // 非运行中的当前 Agent 不显示工作提示。
        state.selected_agent = Some("agent-2".to_owned());
        state.animation_tick = 0;
        assert!(!frame_text(&mut state).contains("正在工作"));
    }

    #[test]
    fn status_bar_usage_badge_renders_compactly_and_degrades_by_width() {
        fn footer(state: &mut AppState, width: u16) -> String {
            let backend = TestBackend::new(width, 24);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            (0..width)
                .map(|x| buffer[(x, 23)].symbol())
                .collect::<String>()
        }
        fn state_with_usage() -> AppState {
            let mut state = sample_state();
            state.server_capabilities = vec!["provider.usage.list.request".to_owned()];
            state.usage.list = Some(crate::usage::UsageListResult::from_value(&json!({
                "fetchedAt": "2026-12-19T11:34:42Z",
                "providers": [{
                    "providerId": "codex", "displayName": "Codex", "status": "available",
                    "windows": [
                        {"id": "5h", "label": "5-hour", "shortLabel": "5h", "usedPct": 27.7},
                        {"id": "wk", "label": "Weekly", "shortLabel": "wk", "usedPct": 80.0}
                    ]
                }]
            })));
            state
        }

        let squash = |text: &str| -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        };

        // Wide: account tag + one-cell braille percentage + period, right-aligned.
        let mut state = state_with_usage();
        let wide = footer(&mut state, 120);
        let wide_flat = squash(&wide);
        assert!(wide_flat.contains("[i]输入"), "hints missing: {wide}");
        assert!(wide_flat.contains("[q]退出"), "hints truncated by badge: {wide}");
        assert!(wide.trim_end().ends_with("CO ⠃ 5h"), "badge: {wide:?}");
        assert!(!wide.contains('%'), "percent text should be one glyph: {wide:?}");

        // Medium: drops the period to save space.
        let compact = footer(&mut state, 80);
        assert!(squash(&compact).contains("[i]输入"), "hints missing: {compact}");
        assert!(compact.trim_end().ends_with("CO ⠃"), "badge: {compact:?}");
        assert!(!compact.contains("⠃ 5h"));

        // Remaining preference mirrors ait's `t` toggle.
        state.usage.display_as = crate::usage::UsageDisplayAs::Remaining;
        let remaining = footer(&mut state, 120);
        assert!(remaining.trim_end().ends_with("CO ⠿ 5h"), "badge: {remaining:?}");
        state.usage.display_as = crate::usage::UsageDisplayAs::Used;

        // Different accounts keep distinct short abbreviations.
        let mut multi_account = state_with_usage();
        multi_account.usage.list = Some(crate::usage::UsageListResult::from_value(&json!({
            "fetchedAt": "2026-12-19T11:34:42Z",
            "providers": [{
                "providerId": "codex", "displayName": "Codex", "status": "available",
                "windows": [{"id": "5h", "label": "5h", "shortLabel": "5h", "usedPct": 27.7}]
            }, {
                "providerId": "deepseek-harness", "displayName": "DeepSeek Harness",
                "status": "available",
                "windows": [{"id": "5h", "label": "5h", "shortLabel": "5h", "usedPct": 43.0}]
            }]
        })));
        let accounts = footer(&mut multi_account, 120);
        assert!(
            accounts.trim_end().ends_with("CO ⠃ 5h  DH ⠇ 5h"),
            "multi-account badge: {accounts:?}"
        );

        // Narrow terminal hides the badge so the hint row is not covered.
        let narrow = footer(&mut state, 60);
        assert!(squash(&narrow).contains("[i]输入"), "hints missing: {narrow}");
        assert!(!narrow.contains('⠃') && !narrow.contains("CO "), "badge visible: {narrow:?}");

        // No data, unsupported capability, error-only report, or disconnected: hidden.
        let mut empty = sample_state();
        empty.server_capabilities = vec!["provider.usage.list.request".to_owned()];
        let row = footer(&mut empty, 120);
        assert!(!row.contains('⠃') && !row.contains("CO "), "badge visible: {row:?}");

        let mut unsupported = state_with_usage();
        unsupported.server_capabilities.clear();
        let row = footer(&mut unsupported, 120);
        assert!(!row.contains('⠃') && !row.contains("CO "), "badge visible: {row:?}");

        let mut errored = state_with_usage();
        errored.usage.list = Some(crate::usage::UsageListResult::from_value(&json!({
            "providers": [{
                "providerId": "codex", "displayName": "Codex", "status": "error",
                "error": "offline",
                "lastSuccessful": {
                    "fetchedAt": "2026-12-19T10:00:00Z",
                    "report": {
                        "status": "available",
                        "windows": [{"id": "5h", "label": "5h", "shortLabel": "5h", "usedPct": 27.7}]
                    }
                }
            }]
        })));
        let row = footer(&mut errored, 120);
        assert!(!row.contains('⠃') && !row.contains("CO "), "retained error badge shown: {row:?}");

        let mut disconnected = state_with_usage();
        disconnected.connection = ConnectionStatus::Disconnected {
            reason: "gone".to_owned(),
        };
        let row = footer(&mut disconnected, 120);
        assert!(!row.contains('⠃') && !row.contains("CO "), "disconnected badge shown: {row:?}");
    }

    #[test]
    fn clicking_status_usage_badge_opens_usage_modal() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.server_capabilities = vec!["provider.usage.list.request".to_owned()];
        state.usage.list = Some(crate::usage::UsageListResult::from_value(&json!({
            "fetchedAt": "2026-12-19T11:34:42Z",
            "providers": [{
                "providerId": "codex", "displayName": "Codex", "status": "available",
                "windows": [{"id": "5h", "label": "5h", "shortLabel": "5h", "usedPct": 27.7}]
            }]
        })));
        render(&mut state, 120, 36);
        let rect = state
            .layout
            .status_usage_badge
            .expect("clickable usage badge rect");
        assert_eq!(rect.y, 35);
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x + 1,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        };
        let actions = input::handle_mouse(&mut state, click);
        assert!(matches!(state.modal, Some(Modal::Usage(_))));
        assert!(!actions.is_empty(), "opening usage should kick off requests");
    }

    #[test]
    fn usage_modal_pin_selection_space_toggles_markers_and_badge() {
        fn render_buffers(
            state: &mut AppState,
        ) -> (String, String, ratatui::buffer::Buffer) {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer().clone();
            let modal_text: String = (1..35)
                .flat_map(|y| (1..119).map(move |x| (x, y)))
                .map(|(x, y)| buffer[(x, y)].symbol())
                .collect();
            let footer: String = (0..120).map(|x| buffer[(x, 35)].symbol()).collect();
            (modal_text, footer, buffer)
        }

        let mut state = sample_state();
        state.server_capabilities = vec![
            "provider.usage.list.request".to_owned(),
            "provider.usage.ledger.request".to_owned(),
        ];
        state.usage.list = Some(crate::usage::UsageListResult::from_value(&json!({
            "fetchedAt": "2026-12-19T11:34:42Z",
            "providers": [{
                "providerId": "codex", "displayName": "Codex", "status": "available",
                "windows": [
                    {"id": "5h", "label": "5-hour", "shortLabel": "5h", "usedPct": 27.7},
                    {"id": "weekly", "label": "Weekly", "shortLabel": "wk",
                     "usedPct": 43.0, "summary": true}
                ]
            }]
        })));
        input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('u'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        let key = |code| {
            crossterm::event::KeyEvent::new(code, crossterm::event::KeyModifiers::NONE)
        };

        // Default pin follows summary=true (weekly), first window is selected.
        let (text, footer, buffer) = render_buffers(&mut state);
        assert_eq!(text.matches('★').count(), 1, "pin marker: {text}");
        assert_eq!(text.matches('❯').count(), 1, "selection marker: {text}");
        let cursor_cell = buffer
            .content()
            .iter()
            .find(|cell| cell.symbol() == "❯")
            .expect("selected cursor cell");
        assert_eq!(
            cursor_cell.bg, HOVER_BG,
            "selected row should have a clear highlight"
        );
        assert!(text.contains("Space pin"), "pin hint missing: {text}");
        assert!(footer.trim_end().ends_with("CO ⠇ wk"), "badge: {footer:?}");

        // Move selection to weekly, unpin it: explicit empty pins hide the badge.
        input::handle_key(&mut state, key(crossterm::event::KeyCode::Down));
        input::handle_key(&mut state, key(crossterm::event::KeyCode::Char(' ')));
        let (text, footer, buffer) = render_buffers(&mut state);
        assert_eq!(text.matches('★').count(), 0, "pin marker: {text}");
        let cursor_cell = buffer
            .content()
            .iter()
            .find(|cell| cell.symbol() == "❯")
            .expect("selected cursor cell");
        assert_eq!(cursor_cell.bg, HOVER_BG);
        let footer_flat: String = footer.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(footer_flat.contains("[q]退出"), "hints: {footer:?}");
        assert!(!footer.contains('⠇') && !footer.contains("CO "), "badge: {footer:?}");

        // Pin weekly again, then add 5h: both indicators appear in pin order.
        input::handle_key(&mut state, key(crossterm::event::KeyCode::Char(' ')));
        input::handle_key(&mut state, key(crossterm::event::KeyCode::Up));
        input::handle_key(&mut state, key(crossterm::event::KeyCode::Char(' ')));
        let (text, footer, _) = render_buffers(&mut state);
        assert_eq!(text.matches('★').count(), 2, "pin markers: {text}");
        assert!(
            footer
                .trim_end()
                .ends_with("CO ⠇ wk  CO ⠃ 5h"),
            "multi-pin badge: {footer:?}"
        );
    }

    #[test]
    fn status_message_renders_left_of_timeline_bottom_border_above_composer() {
        fn render_buffer(state: &mut AppState, width: u16, height: u16) -> ratatui::buffer::Buffer {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            terminal.backend().buffer().clone()
        }
        fn row_text(buffer: &ratatui::buffer::Buffer, y: u16, width: u16) -> String {
            (0..width).map(|x| buffer[(x, y)].symbol()).collect()
        }
        fn squash(text: &str) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.status_message = "消息已发送".to_owned();
        let buffer = render_buffer(&mut state, 120, 36);
        let timeline = state.layout.timeline.expect("timeline area");
        let bottom_border_y = timeline.y + timeline.height - 1;
        let row = row_text(&buffer, bottom_border_y, 120);
        let flat = squash(&row);
        assert!(flat.contains("消息已发送"), "status missing from timeline footer: {row:?}");
        assert!(flat.contains("正在工作"), "working hint missing: {row:?}");
        let status_pos = flat.find("消息已发送").unwrap();
        let working_pos = flat.find("正在工作").unwrap();
        assert!(status_pos < working_pos, "status should stay left of working hint: {row:?}");
        let status_x = (timeline.x..timeline.x + timeline.width)
            .find(|x| buffer[(*x, bottom_border_y)].symbol() == "消")
            .expect("status start column");
        assert!(
            status_x <= timeline.x + 2,
            "status should be left-aligned on the timeline border, got x={status_x}, timeline x={}",
            timeline.x
        );

        // The global bottom status row keeps only the key hints.
        let footer = squash(&row_text(&buffer, 35, 120));
        assert!(!footer.contains("消息已发送"), "footer repeats status: {footer}");
        assert!(footer.contains("[i]输入"), "footer hints missing: {footer}");
    }

    #[test]
    fn status_message_truncates_on_narrow_timeline_and_keeps_working_hint() {
        fn row_text(state: &mut AppState, width: u16, height: u16) -> (String, u16) {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let timeline = state.layout.timeline.expect("timeline area");
            let y = timeline.y + timeline.height - 1;
            let row: String = (timeline.x..timeline.x + timeline.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            (row, y)
        }
        fn squash(text: &str) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }

        let long_status = "这是一条非常长的状态提示用于验证窄宽度截断";
        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.status_message = long_status.to_owned();
        let (row, _) = row_text(&mut state, 80, 24);
        let flat = squash(&row);
        assert!(flat.contains("正在工作"), "working hint missing: {row:?}");
        assert!(flat.contains("x/Ctrl+C停止"), "working hint should stay intact: {row:?}");
        assert!(flat.contains("这是一条"), "status should remain visible truncated: {row:?}");
        assert!(!flat.contains(long_status), "status should be truncated: {row:?}");
        assert!(flat.contains('…'), "truncated status should end with ellipsis: {row:?}");
        assert!(
            flat.find("这是一条").unwrap() < flat.find("正在工作").unwrap(),
            "status should not overwrite working hint: {row:?}"
        );

        // Ultra-narrow timeline drops the status instead of covering the spinner.
        let (row, _) = row_text(&mut state, 40, 24);
        let flat = squash(&row);
        assert!(flat.contains("正在工作"), "working hint missing at narrow width: {row:?}");
    }

    #[test]
    fn long_idle_prompt_does_not_hide_status_message() {
        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.agents[0].status = "idle".to_owned();
        state.agents[0].pending_permissions.clear();
        state.agents[0].requires_attention = false;
        state.agents[0].attention_reason = None;
        if let Some(timeline) = state.timelines.get_mut("agent-1") {
            timeline.entries[0].item = json!({
                "type": "user_message",
                "text": "请帮我检查登录超时问题并顺便看一下所有认证模块里还有没有其他边界条件和潜在的超时配置问题以及相关测试"
            });
        }
        state.status_message = "消息已发送".to_owned();
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        let timeline = state.layout.timeline.expect("timeline area");
        let y = timeline.y + timeline.height - 1;
        let row: String = (timeline.x..timeline.x + timeline.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect();
        let flat: String = row.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("消息已发送"), "long prompt hid status: {row:?}");
        assert!(flat.contains("You:"), "prompt hint should remain: {row:?}");
        assert!(
            flat.find("消息已发送").unwrap() < flat.find("You:").unwrap(),
            "status should stay left of the prompt: {row:?}"
        );
    }

    #[test]
    fn bot_subview_shows_status_on_its_bottom_border() {
        use crate::bot::{BotExecution, BotStateKind, BotView};
        use crate::state::{BotModal, BotPane};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Settings,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
                    execution: BotExecution {
                        provider: "codex".to_owned(),
                        model: Some("gpt-5".to_owned()),
                        ..Default::default()
                    },
                    builtin_channel_id: "chan-1".to_owned(),
                    state: BotStateKind::Active,
                    ..Default::default()
                }),
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();
        state.status_message = "Bot 设置已保存".to_owned();
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        let row_text = |y: u16| -> String { (0..120).map(|x| buffer[(x, y)].symbol()).collect() };
        let squash = |text: &str| -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        };
        let border = squash(&row_text(34));
        assert!(border.contains("Bot设置已保存"), "subview status missing: {border}");
        let bottom = squash(&row_text(35));
        assert!(!bottom.contains("Bot设置已保存"), "bottom bar repeats status: {bottom}");
    }

    #[test]
    fn status_message_does_not_shift_layout_when_permission_bar_appears() {
        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.status_message = "消息已发送".to_owned();
        let pending = state.agents[0].pending_permissions.clone();
        let attention = (
            state.agents[0].requires_attention,
            state.agents[0].attention_reason.clone(),
        );

        state.agents[0].pending_permissions.clear();
        state.agents[0].requires_attention = false;
        state.agents[0].attention_reason = None;
        render(&mut state, 120, 36);
        assert!(state.layout.permission_bar.is_none());
        let composer_without = state.layout.composer.expect("composer");
        let timeline_without = state.layout.timeline.expect("timeline");

        state.agents[0].pending_permissions = pending;
        state.agents[0].requires_attention = attention.0;
        state.agents[0].attention_reason = attention.1;
        render(&mut state, 120, 36);
        let permission = state.layout.permission_bar.expect("permission bar");
        let composer_with = state.layout.composer.expect("composer");
        let timeline_with = state.layout.timeline.expect("timeline");
        assert_eq!(composer_without, composer_with, "composer layout must stay fixed");
        assert_eq!(
            timeline_without.y + timeline_without.height - 1 - permission.height,
            timeline_with.y + timeline_with.height - 1,
            "only the permission bar should sit between timeline footer and composer"
        );
    }

    #[test]
    fn bot_tab_shows_status_on_chat_bottom_border_above_composer() {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotView};
        use crate::state::{BotModal, BotPane};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
                    execution: BotExecution {
                        provider: "codex".to_owned(),
                        model: Some("gpt-5".to_owned()),
                        ..Default::default()
                    },
                    builtin_channel_id: "chan-1".to_owned(),
                    state: BotStateKind::Active,
                    ..Default::default()
                }),
                conversation: Some(BotConversation {
                    id: "conv-1".to_owned(),
                    channel_id: "chan-1".to_owned(),
                    ..Default::default()
                }),
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();
        state.status_message = "消息已发送".to_owned();
        render(&mut state, 120, 36);
        let timeline = state.layout.timeline.expect("bot chat area");
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        let row_text = |y: u16| -> String {
            (0..120).map(|x| buffer[(x, y)].symbol()).collect()
        };
        let squash = |text: &str| -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        };
        let chat_footer = squash(&row_text(timeline.y + timeline.height - 1));
        assert!(chat_footer.contains("消息已发送"), "bot status missing: {chat_footer}");
        let bottom = squash(&row_text(35));
        assert!(!bottom.contains("消息已发送"), "bottom bar repeats status: {bottom}");
    }

    #[test]
    fn role_headers_are_prominent_and_completed_agent_shows_last_prompt() {
        fn render_frame(state: &mut AppState) -> (String, ratatui::buffer::Buffer) {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer().clone();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
            }
            let squashed = out.chars().filter(|ch| !ch.is_whitespace()).collect();
            (squashed, buffer)
        }

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        let (text, buffer) = render_frame(&mut state);
        assert!(buffer.content().iter().any(|cell| {
            cell.symbol() == "Y"
                && cell.bg == Color::Cyan
                && cell.fg == Color::Black
                && cell.modifier.contains(Modifier::BOLD)
        }));
        assert!(buffer.content().iter().any(|cell| {
            cell.symbol() == "A"
                && cell.bg == Color::Green
                && cell.fg == Color::Black
                && cell.modifier.contains(Modifier::BOLD)
        }));
        assert!(!text.contains("You:请帮我检查登录超时问题"));

        // 当前 Agent 完成（不再 running）后，底部边框保留最近一次用户输入。
        state.agents[0].status = "idle".to_owned();
        let (text, _) = render_frame(&mut state);
        assert!(text.contains("You:请帮我检查登录超时问题"));
    }

    #[test]
    fn mouse_clicks_navigate_sidebar_timeline_composer_permissions_and_modals() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        render(&mut state, 120, 36);

        // 1. Click tool_call row in timeline -> toggles expansion & focuses timeline.
        let timeline_rect = state.layout.timeline.expect("timeline rect");
        let (tool_y, _, _) = state
            .layout
            .timeline_rows
            .iter()
            .copied()
            .find(|(_, _, is_tool)| *is_tool)
            .expect("tool call row");
        input::handle_mouse(&mut state, left_click(timeline_rect.x + 2, tool_y));
        assert_eq!(state.focus, Focus::Timeline);
        assert!(
            state
                .timeline_views
                .get("agent-1")
                .is_some_and(|v| v.expanded.contains("tool:call-1"))
        );

        // 2. Click composer -> enters Insert mode.
        let composer_rect = state.layout.composer.expect("composer rect");
        input::handle_mouse(
            &mut state,
            left_click(composer_rect.x + 2, composer_rect.y + 1),
        );
        assert_eq!(state.mode, InputMode::Insert);

        // 3. Click agent-2 tab in top tab bar -> exits Insert, focuses Timeline, selects agent-2.
        let (tab2_rect, _) = state
            .layout
            .tab_items
            .iter()
            .find(|(_, id)| id == "agent-2")
            .cloned()
            .expect("agent-2 tab");
        let actions = input::handle_mouse(&mut state, left_click(tab2_rect.x + 1, tab2_rect.y));
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(state.focus, Focus::Timeline);
        assert_eq!(state.selected_agent.as_deref(), Some("agent-2"));
        assert!(!actions.is_empty());

        // 4. Click wks_2 in sidebar -> switches workspace & selects agent-3.
        let sidebar_rect = state.layout.sidebar.expect("sidebar rect");
        let (wks2_y, _) = state
            .layout
            .sidebar_rows
            .iter()
            .find(|(_, id)| id == "wks_2")
            .cloned()
            .expect("wks_2 row");
        input::handle_mouse(&mut state, left_click(sidebar_rect.x + 2, wks2_y));
        assert_eq!(state.focus, Focus::Sidebar);
        assert_eq!(state.selected_workspace.as_deref(), Some("wks_2"));
        assert_eq!(state.selected_agent.as_deref(), Some("agent-3"));

        // 5. Re-render on wks_2, then click pending badge -> jumps back to wks_1 / agent-1.
        render(&mut state, 120, 36);
        let badge = state.layout.pending_badge.expect("pending badge");
        input::handle_mouse(&mut state, left_click(badge.x + 1, badge.y));
        assert_eq!(state.selected_workspace.as_deref(), Some("wks_1"));
        assert_eq!(state.selected_agent.as_deref(), Some("agent-1"));

        // 6. Click [+] button in tab bar -> opens NewAgent modal.
        render(&mut state, 120, 36);
        let new_btn = state.layout.tab_new_button.expect("new tab button");
        input::handle_mouse(&mut state, left_click(new_btn.x + 1, new_btn.y));
        assert!(matches!(state.modal, Some(Modal::NewAgent(_))));
        state.modal = None;

        // 6b. Ctrl+W & click × -> emits ArchiveAgent and reselects neighbor on rpc result.
        let actions = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('w'),
                KeyModifiers::CONTROL,
            ),
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::ArchiveAgent { agent_id, .. } if agent_id == "agent-1"
        )));
        let (close2_rect, _) = state
            .layout
            .tab_close_buttons
            .iter()
            .find(|(_, id)| id == "agent-2")
            .cloned()
            .expect("agent-2 close button");
        let actions = input::handle_mouse(&mut state, left_click(close2_rect.x, close2_rect.y));
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::ArchiveAgent { agent_id, .. } if agent_id == "agent-2"
        )));

        // 7. Re-render on agent-1, click Allow button -> emits ResolvePermission(allow).
        render(&mut state, 120, 36);
        let allow_btn = state.layout.permission_allow.expect("allow button");
        let actions = input::handle_mouse(&mut state, left_click(allow_btn.x + 1, allow_btn.y));
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::ResolvePermission { behavior, .. } if behavior == "allow"
        )));

        // 6. NewAgent modal: click provider, model, prompt, and outside to close.
        state.modal = Some(Modal::NewAgent(crate::state::NewAgentModal {
            providers: vec![
                crate::client::protocol::ProviderInfo {
                    provider: "codex".to_owned(),
                    available: true,
                    error: None,
                },
                crate::client::protocol::ProviderInfo {
                    provider: "opencode".to_owned(),
                    available: true,
                    error: None,
                },
            ],
            models: vec![
                crate::client::protocol::ModelInfo {
                    id: "m1".to_owned(),
                    label: "Model 1".to_owned(),
                    thinking_options: vec![],
                },
                crate::client::protocol::ModelInfo {
                    id: "m2".to_owned(),
                    label: "Model 2".to_owned(),
                    thinking_options: vec![],
                },
            ],
            ..Default::default()
        }));
        render(&mut state, 120, 36);
        let modal_layout = state.layout.modal.clone().expect("modal layout");
        let (p1_y, _) = modal_layout.provider_rows[1];
        let actions = input::handle_mouse(&mut state, left_click(modal_layout.rect.x + 2, p1_y));
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::FetchModels { provider } if provider == "opencode"
        )));
        let prompt_area = modal_layout.prompt_area.expect("prompt area");
        input::handle_mouse(&mut state, left_click(prompt_area.x + 2, prompt_area.y));
        assert!(matches!(
            state.modal,
            Some(Modal::NewAgent(ref m)) if m.focus == crate::state::ModalFocus::Prompt
        ));
        // Click outside modal -> closes it.
        input::handle_mouse(&mut state, left_click(0, 0));
        assert!(state.modal.is_none());
    }

    #[test]
    fn sidebar_grouping_matches_ait_status_and_project_modes_with_collapse() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        // Default Status mode groups WORKSPACES: wks_1 (Needs input), wks_2 (Done).
        let groups = state.sidebar_groups();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].label, "Needs input");
        assert_eq!(groups[0].items[0].workspace_id, "wks_1");
        assert_eq!(groups[0].items[0].agent_count, 2);
        assert_eq!(groups[1].label, "Done");
        assert_eq!(groups[1].items[0].workspace_id, "wks_2");

        // Render and click group header -> collapses Needs input group.
        render(&mut state, 120, 36);
        let (group_y, group_key) = state.layout.sidebar_group_rows[0].clone();
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        input::handle_mouse(&mut state, left_click(sidebar.x + 2, group_y));
        assert!(state.collapsed_groups.contains(&group_key));
        // Collapsed group workspaces are skipped in ordered_workspace_ids.
        assert_eq!(state.ordered_workspace_ids(), vec!["wks_2".to_owned()]);

        // Click sidebar header -> switches to Project mode (both workspaces under project "ait").
        let header = state.layout.sidebar_header.expect("sidebar header");
        input::handle_mouse(&mut state, left_click(header.x + 2, header.y));
        assert_eq!(
            state.sidebar_group_mode,
            crate::state::SidebarGroupMode::Project
        );
        let project_groups = state.sidebar_groups();
        assert_eq!(project_groups.len(), 1);
        assert_eq!(project_groups[0].label, "ait");
        assert_eq!(project_groups[0].items.len(), 2);
    }

    #[test]
    fn composer_subagents_control_renders_hover_and_click_opens_picker() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn moved(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn frame_buffer(state: &mut AppState) -> ratatui::buffer::Buffer {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            terminal.backend().buffer().clone()
        }

        let mut state = sample_state();
        state.agents.push(AgentSnapshot {
            id: "agent-child".to_owned(),
            provider: "codex".to_owned(),
            cwd: "/tmp/ait".to_owned(),
            workspace_id: Some("wks_1".to_owned()),
            status: "running".to_owned(),
            title: Some("child-task".to_owned()),
            parent_agent_id: Some("agent-1".to_owned()),
            updated_at: Some("2026-12-20T09:00:00Z".to_owned()),
            ..Default::default()
        });
        state.selected_agent = Some("agent-1".to_owned());
        render(&mut state, 120, 36);
        let rect = state
            .layout
            .composer_subagents
            .expect("subagents control rect");
        let buffer = frame_buffer(&mut state);
        let mut row_text = String::new();
        for x in rect.x..rect.x + rect.width {
            row_text.push_str(buffer[(x, rect.y)].symbol());
        }
        assert!(
            row_text.contains("Subagents: 1 (1 running) ▾"),
            "unexpected subagents control text: {row_text:?}"
        );

        // Hovering underlines the control.
        input::handle_mouse(&mut state, moved(rect.x + 1, rect.y));
        assert_eq!(state.hover_target, Some(ClickKind::ComposerSubagents));
        let buffer = frame_buffer(&mut state);
        let underlined: String = (rect.x..rect.x + rect.width)
            .filter(|x| buffer[(*x, rect.y)].modifier.contains(Modifier::UNDERLINED))
            .map(|x| buffer[(x, rect.y)].symbol())
            .collect();
        assert!(underlined.contains("Subagents"), "{underlined:?}");

        // Clicking opens the subagent picker and Enter opens the child tab.
        let actions = input::handle_mouse(&mut state, left_click(rect.x + 1, rect.y));
        assert!(actions.is_empty());
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(matches!(
                    &picker.kind,
                    crate::state::PickerKind::Subagent { parent_agent_id }
                        if parent_agent_id == "agent-1"
                ));
                assert_eq!(picker.options[0].id, "agent-child");
            }
            other => panic!("expected subagent picker, got {other:?}"),
        }
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::SubscribeTimeline { agent_id } if agent_id == "agent-child"
        )));
        assert_eq!(state.selected_agent.as_deref(), Some("agent-child"));
        assert!(state.open_subagent_tabs.contains("agent-child"));

        render(&mut state, 120, 36);
        assert!(
            state
                .layout
                .tab_items
                .iter()
                .any(|(_, id)| id == "agent-child"),
            "opened subagent should appear in the tab bar"
        );
        let buffer = frame_buffer(&mut state);
        let mut frame_text = String::new();
        for y in 0..36 {
            for x in 0..120 {
                frame_text.push_str(buffer[(x, y)].symbol());
            }
        }
        assert!(frame_text.contains("↳ child-task"), "{frame_text}");

        // Closing the subagent tab via × only closes the view and returns to parent.
        let (close_rect, _) = state
            .layout
            .tab_close_buttons
            .iter()
            .find(|(_, id)| id == "agent-child")
            .cloned()
            .expect("subagent close button");
        let actions = input::handle_mouse(&mut state, left_click(close_rect.x, close_rect.y));
        assert!(!actions.iter().any(|action| matches!(
            action,
            crate::state::Action::ArchiveAgent { .. }
        )));
        assert!(!state.open_subagent_tabs.contains("agent-child"));
        assert_eq!(state.selected_agent.as_deref(), Some("agent-1"));
    }

    #[test]
    fn bot_tab_subagents_control_renders_hover_and_click_opens_shared_picker() {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotTurn, BotView};
        use crate::state::{BotModal, BotPane};
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };

        fn moved(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
                    execution: BotExecution {
                        provider: "codex".to_owned(),
                        model: Some("gpt-5".to_owned()),
                        ..Default::default()
                    },
                    builtin_channel_id: "chan-1".to_owned(),
                    state: BotStateKind::Active,
                    ..Default::default()
                }),
                conversation: Some(BotConversation {
                    id: "conv-1".to_owned(),
                    channel_id: "chan-1".to_owned(),
                    session_agent_id: Some("bot-session".to_owned()),
                    ..Default::default()
                }),
                turns: vec![BotTurn {
                    id: "turn-1".to_owned(),
                    conversation_id: "conv-1".to_owned(),
                    sequence: 1,
                    generation: 0,
                    status: "running".to_owned(),
                    created_at: "2026-12-20T10:00:00Z".to_owned(),
                    ..Default::default()
                }],
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();
        let bot_tab = crate::state::bot_tab_id("wks_1");

        render(&mut state, 120, 36);
        let rect = state
            .layout
            .composer_subagents
            .expect("bot subagents control rect");
        let buffer = {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            terminal.backend().buffer().clone()
        };
        let mut row_text = String::new();
        for x in rect.x..rect.x + rect.width {
            row_text.push_str(buffer[(x, rect.y)].symbol());
        }
        assert!(
            row_text.contains("Subagents: 1 (1 running) ▾"),
            "unexpected bot subagents control text: {row_text:?}"
        );

        input::handle_mouse(&mut state, moved(rect.x + 1, rect.y));
        assert_eq!(state.hover_target, Some(ClickKind::ComposerSubagents));
        let buffer = {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            terminal.backend().buffer().clone()
        };
        let underlined: String = (rect.x..rect.x + rect.width)
            .filter(|x| buffer[(*x, rect.y)].modifier.contains(Modifier::UNDERLINED))
            .map(|x| buffer[(x, rect.y)].symbol())
            .collect();
        assert!(underlined.contains("Subagents"), "{underlined:?}");

        // Clicking opens the shared subagent picker scoped to the Bot session.
        let actions = input::handle_mouse(&mut state, left_click(rect.x + 1, rect.y));
        assert!(actions.is_empty());
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(matches!(
                    &picker.kind,
                    crate::state::PickerKind::Subagent { parent_agent_id }
                        if *parent_agent_id == bot_tab
                ));
                assert_eq!(picker.options[0].id, "bot-session");
                assert!(picker.options[0].label.contains("Bot session"));
            }
            other => panic!("expected bot subagent picker, got {other:?}"),
        }
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::SubscribeTimeline { agent_id } if agent_id == "bot-session"
        )));
        assert_eq!(state.selected_agent.as_deref(), Some("bot-session"));
        assert!(!state.is_bot_tab_active());
        assert!(state.open_subagent_tabs.contains("bot-session"));

        // The opened hidden session renders as a subagent tab (↳ prefix) and
        // closing it is layout-only, returning to the Bot Tab.
        render(&mut state, 120, 36);
        let buffer = {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            terminal.backend().buffer().clone()
        };
        let mut frame_text = String::new();
        for y in 0..36 {
            for x in 0..120 {
                frame_text.push_str(buffer[(x, y)].symbol());
            }
            frame_text.push('\n');
        }
        assert!(frame_text.contains("↳ Bot session"), "{frame_text}");
        let (close_rect, _) = state
            .layout
            .tab_close_buttons
            .iter()
            .find(|(_, id)| id == "bot-session")
            .cloned()
            .expect("hidden session close button");
        let actions = input::handle_mouse(&mut state, left_click(close_rect.x, close_rect.y));
        assert!(
            !actions
                .iter()
                .any(|action| matches!(action, crate::state::Action::ArchiveAgent { .. }))
        );
        assert!(!state.open_subagent_tabs.contains("bot-session"));
        assert!(state.is_bot_tab_active());
    }

    #[test]
    fn bot_chat_renders_shared_composer_controls_and_quick_reply_hint() {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotView};
        use crate::state::{BotModal, BotPane};
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
                    execution: BotExecution {
                        provider: "codex".to_owned(),
                        model: Some("gpt-5".to_owned()),
                        ..Default::default()
                    },
                    builtin_channel_id: "chan-1".to_owned(),
                    state: BotStateKind::Active,
                    ..Default::default()
                }),
                conversation: Some(BotConversation {
                    id: "conv-1".to_owned(),
                    channel_id: "chan-1".to_owned(),
                    ..Default::default()
                }),
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();
        render(&mut state, 120, 36);
        assert!(state.layout.composer.is_some());
        let model_rect = state
            .layout
            .composer_model
            .expect("Bot chat uses the shared composer model control");
        let text = {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        };
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("codex·gpt-5"), "{text}");
        assert!(flat.contains("y同意/继续"), "{text}");

        // Clicking Model uses the Bot adapter to open its model editor through
        // the same click target as Agent tabs.
        let actions = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: model_rect.x + 1,
                row: model_rect.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, crate::state::Action::FetchProviders))
        );
        assert!(matches!(
            state.active_bot(),
            Some(modal)
                if modal.view == BotPane::Setup
                    && modal.editor.as_ref().is_some_and(|editor| editor.editing)
        ));
    }

    #[test]
    fn composer_bottom_controls_click_opens_picker_and_switches_agent_config() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        state.provider_models_cache.insert(
            "codex".to_owned(),
            vec![
                crate::client::protocol::ModelInfo {
                    id: "gpt-5".to_owned(),
                    label: "GPT-5".to_owned(),
                    thinking_options: vec![
                        crate::client::protocol::SelectOption {
                            id: "low".to_owned(),
                            label: "Low".to_owned(),
                        },
                        crate::client::protocol::SelectOption {
                            id: "high".to_owned(),
                            label: "High".to_owned(),
                        },
                    ],
                },
                crate::client::protocol::ModelInfo {
                    id: "gpt-5-mini".to_owned(),
                    label: "GPT-5 Mini".to_owned(),
                    thinking_options: vec![],
                },
            ],
        );

        render(&mut state, 120, 36);
        // 1. Click Model on bottom border -> opens model picker -> click second model.
        let model_rect = state.layout.composer_model.expect("model control rect");
        input::handle_mouse(&mut state, left_click(model_rect.x + 1, model_rect.y));
        assert!(matches!(state.modal, Some(Modal::Picker(_))));
        render(&mut state, 120, 36);
        let modal_layout = state.layout.modal.clone().expect("picker layout");
        let (row1_y, _) = modal_layout.picker_rows[1];
        let actions = input::handle_mouse(&mut state, left_click(modal_layout.rect.x + 2, row1_y));
        assert!(state.modal.is_none());
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::SetAgentModel { model_id, .. } if model_id == "gpt-5-mini"
        )));

        // 2. Click Thinking on bottom border -> opens thinking picker -> click first option ("low").
        render(&mut state, 120, 36);
        let thinking_rect = state
            .layout
            .composer_thinking
            .expect("thinking control rect");
        input::handle_mouse(&mut state, left_click(thinking_rect.x + 1, thinking_rect.y));
        assert!(matches!(state.modal, Some(Modal::Picker(_))));
        render(&mut state, 120, 36);
        let modal_layout = state.layout.modal.clone().expect("picker layout");
        let (row0_y, _) = modal_layout.picker_rows[0];
        let actions = input::handle_mouse(&mut state, left_click(modal_layout.rect.x + 2, row0_y));
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::SetAgentThinking { thinking_option_id, .. }
                if thinking_option_id.as_deref() == Some("low")
        )));

        // 3. Click Mode on bottom border -> opens mode picker -> click second option ("plan").
        render(&mut state, 120, 36);
        let mode_rect = state.layout.composer_mode.expect("mode control rect");
        input::handle_mouse(&mut state, left_click(mode_rect.x + 1, mode_rect.y));
        assert!(matches!(state.modal, Some(Modal::Picker(_))));
        render(&mut state, 120, 36);
        let modal_layout = state.layout.modal.clone().expect("picker layout");
        let (row1_y, _) = modal_layout.picker_rows[1];
        let actions = input::handle_mouse(&mut state, left_click(modal_layout.rect.x + 2, row1_y));
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::SetAgentMode { mode_id, .. } if mode_id == "plan"
        )));
    }

    #[test]
    fn online_modal_renders_login_choices_and_connected_hosts() {
        let mut state = sample_state();
        let key =
            |code| crossterm::event::KeyEvent::new(code, crossterm::event::KeyModifiers::NONE);
        let actions = input::handle_key(&mut state, key(crossterm::event::KeyCode::Char('o')));
        assert!(actions.is_empty());
        render(&mut state, 100, 32);
        assert!(matches!(state.modal, Some(Modal::Online(_))));
        let layout = state.layout.modal.clone().expect("online modal layout");
        assert_eq!(layout.provider_rows.len(), 4);
        let actions = input::handle_key(&mut state, key(crossterm::event::KeyCode::Enter));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::OnlineLogin {
                entry: crate::online::Entry::Auto,
                ..
            }]
        ));

        state.apply_online_snapshot(crate::online::Snapshot {
            center: "https://aitapp.cn/api".to_owned(),
            name: "User".to_owned(),
            phase: crate::online::Phase::Online,
            hosts: vec![crate::online::Host {
                host_id: "host".to_owned(),
                name: "Workstation".to_owned(),
                platform: Some("linux".to_owned()),
                node_id: Some("node".to_owned()),
                server_id: Some("server".to_owned()),
                instance_id: Some("instance".to_owned()),
                app_version: Some("0.3.21".to_owned()),
                state: "online".to_owned(),
                features: Vec::new(),
            }],
            ..Default::default()
        });
        render(&mut state, 100, 32);
        let actions = input::handle_key(&mut state, key(crossterm::event::KeyCode::Char('x')));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::OnlineLogout]
        ));
        assert!(!state.online_active);

        state.apply_online_snapshot(crate::online::Snapshot {
            center: "https://aitapp.cn/api".to_owned(),
            phase: crate::online::Phase::SigningIn,
            browser_url: Some("https://aitapp.cn/api/v1/auth/authorize?x=1".to_owned()),
            manual_callback: true,
            awaiting_callback: true,
            ..Default::default()
        });
        render(&mut state, 100, 32);
        let layout = state.layout.modal.clone().expect("online modal layout");
        assert_eq!(layout.rect.width, 100);
        let actions = input::handle_paste(&mut state, "https://aitapp.cn/dash?code=a&state=s");
        assert!(actions.is_empty());
        let actions = input::handle_key(&mut state, key(crossterm::event::KeyCode::Enter));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::OnlineCallback { url }] if url.contains("code=a")
        ));
    }

    #[test]
    fn conversation_view_toggles_folds_and_expands_process_segment() {
        fn frame_text(state: &mut AppState) -> String {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
            }
            out.chars().filter(|ch| !ch.is_whitespace()).collect()
        }
        let key =
            |code| crossterm::event::KeyEvent::new(code, crossterm::event::KeyModifiers::NONE);

        let mut state = sample_state();
        state.focus = Focus::Timeline;
        let text = frame_text(&mut state);
        assert!(text.contains("全部"), "{text}");
        assert!(
            state
                .layout
                .timeline_rows
                .iter()
                .any(|(_, idx, _)| *idx == 3),
            "all mode should render tool call row"
        );

        input::handle_key(&mut state, key(crossterm::event::KeyCode::Char('v')));
        assert_eq!(
            state.timeline_mode,
            crate::state::timeline::TimelineMode::Conversation
        );
        let text = frame_text(&mut state);
        assert!(text.contains("对话"), "{text}");
        assert!(text.contains("1个工具调用"), "{text}");
        assert!(text.contains("1段思考"), "{text}");
        assert!(text.contains("运行中:处理中"), "{text}");
        assert!(
            state
                .layout
                .timeline_collapsed_rows
                .iter()
                .any(|(_, start, end)| *start == 2 && *end == 5),
            "process entries 2..5 should fold into one row"
        );
        assert!(
            state
                .layout
                .timeline_rows
                .iter()
                .all(|(_, idx, _)| *idx < 2),
            "folded process entries should be hidden"
        );

        // Enter on a selected folded segment expands it in place, and again collapses it.
        state
            .timeline_views
            .entry("agent-1".to_owned())
            .or_default()
            .selected_entry = Some(2);
        input::handle_key(&mut state, key(crossterm::event::KeyCode::Enter));
        let expanded_key = "process:seq:3".to_owned();
        assert!(
            state
                .timeline_views
                .get("agent-1")
                .is_some_and(|view| view.expanded.contains(&expanded_key))
        );
        let text = frame_text(&mut state);
        assert!(text.contains("收起"), "{text}");
        assert!(text.contains("[Tool]"), "{text}");
        assert!(
            state
                .layout
                .timeline_rows
                .iter()
                .any(|(_, idx, _)| *idx == 3),
            "expanded segment should render process entries"
        );

        input::handle_key(&mut state, key(crossterm::event::KeyCode::Enter));
        assert!(
            state
                .timeline_views
                .get("agent-1")
                .is_some_and(|view| !view.expanded.contains(&expanded_key))
        );
        frame_text(&mut state);
        assert!(
            state
                .layout
                .timeline_rows
                .iter()
                .all(|(_, idx, _)| *idx < 2),
            "collapsed again hides process entries"
        );

        input::handle_key(&mut state, key(crossterm::event::KeyCode::Char('v')));
        assert_eq!(
            state.timeline_mode,
            crate::state::timeline::TimelineMode::All
        );
        let text = frame_text(&mut state);
        assert!(text.contains("全部"), "{text}");
    }

    fn squash_ui(text: &str) -> String {
        text.chars().filter(|ch| !ch.is_whitespace()).collect()
    }

    fn schedule_ui_state() -> AppState {
        let mut state = sample_state();
        state.server_capabilities = crate::schedules::SCHEDULE_METHODS
            .iter()
            .map(|method| (*method).to_owned())
            .chain([
                "provider.available.list.request".to_owned(),
                "provider.models.list.request".to_owned(),
            ])
            .collect();
        state
            .host_capabilities
            .insert("local".to_owned(), state.server_capabilities.clone());
        state
    }

    fn schedule_ui_json(id: &str, extra: serde_json::Value) -> serde_json::Value {
        let mut value = json!({
            "id": id,
            "workspaceId": "wks_1",
            "name": "每日报告",
            "prompt": "总结今天的进展",
            "cadence": {"type": "cron", "expression": "0 9 * * *", "timezone": "Asia/Shanghai"},
            "target": {"type": "new-agent", "config": {
                "provider": "claude", "cwd": "/tmp/ait", "model": "sonnet"
            }},
            "status": "active",
            "createdAt": "2026-12-19T10:00:00Z",
            "updatedAt": "2026-12-19T10:00:00Z",
            "nextRunAt": "2099-12-20T01:00:00Z",
            "lastRunAt": null,
            "pausedAt": null,
            "expiresAt": null,
            "maxRuns": null
        });
        if let (Some(dst), Some(src)) = (value.as_object_mut(), extra.as_object()) {
            for (key, item) in src {
                dst.insert(key.clone(), item.clone());
            }
        }
        value
    }

    #[test]
    fn schedules_modal_opens_empty_pauses_and_confirms_delete() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let frame_text = |state: &mut AppState, width: u16, height: u16| -> String {
            render(state, width, height);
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
        };

        let mut state = schedule_ui_state();
        let actions = input::handle_key(&mut state, key(KeyCode::Char('S')));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Request { method, .. }]
                if method == crate::schedules::SCHEDULE_LIST_METHOD
        ));
        assert!(state.is_schedules_open());
        assert!(state.modal.is_none());
        state.on_rpc_result(
            crate::schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [], "error": null}),
        );
        let text = frame_text(&mut state, 80, 24);
        let flat = squash_ui(&text);
        assert!(flat.contains("计划"), "{text}");
        assert!(flat.contains("进行中(0)"), "{text}");
        assert!(flat.contains("已结束(0)"), "{text}");
        assert!(flat.contains("暂无计划"), "{text}");
        // Right pane stays visible while Schedules is open in the left sidebar.
        assert!(flat.contains("Composer"), "{text}");

        state.on_rpc_result(
            crate::schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [schedule_ui_json("s1", json!({}))], "error": null}),
        );
        let text = frame_text(&mut state, 120, 36);
        let flat = squash_ui(&text);
        assert!(flat.contains("每日报告"), "{text}");
        assert!(text.contains("claude"), "{text}");
        assert!(text.contains("[active]"), "{text}");

        let actions = input::handle_key(&mut state, key(KeyCode::Char(' ')));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Request { method, params }]
                if method == crate::schedules::SCHEDULE_PAUSE_METHOD
                    && params["scheduleId"] == "s1"
        ));
        state.on_rpc_result(
            crate::schedules::SCHEDULE_PAUSE_METHOD,
            json!({
                "schedule": schedule_ui_json("s1", json!({"status": "paused"})),
                "error": null
            }),
        );
        let text = frame_text(&mut state, 100, 30);
        assert!(text.contains("[paused]"), "{text}");

        input::handle_key(&mut state, key(KeyCode::Char('d')));
        let text = frame_text(&mut state, 100, 30);
        let flat = squash_ui(&text);
        assert!(flat.contains("删除计划"), "{text}");
        assert!(flat.contains("每日报告"), "{text}");
        let actions = input::handle_key(&mut state, key(KeyCode::Char('y')));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Request { method, params }]
                if method == crate::schedules::SCHEDULE_DELETE_METHOD
                    && params["scheduleId"] == "s1"
        ));
        state.on_rpc_result(
            crate::schedules::SCHEDULE_DELETE_METHOD,
            json!({"scheduleId": "s1", "error": null}),
        );
        let text = frame_text(&mut state, 80, 24);
        assert!(squash_ui(&text).contains("暂无计划"), "{text}");
    }

    #[test]
    fn schedule_detail_opens_run_agent_and_form_renders() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let frame_text = |state: &mut AppState, width: u16, height: u16| -> String {
            render(state, width, height);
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
        };

        let mut state = schedule_ui_state();
        input::handle_key(&mut state, key(KeyCode::Char('S')));
        state.on_rpc_result(
            crate::schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [schedule_ui_json("s1", json!({
                "name": "检查任务",
                "prompt": "检查登录问题",
                "target": {"type": "agent", "agentId": "agent-1"}
            }))], "error": null}),
        );
        let actions = input::handle_key(&mut state, key(KeyCode::Enter));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Request { method, params }]
                if method == crate::schedules::SCHEDULE_INSPECT_METHOD
                    && params["scheduleId"] == "s1"
        ));
        state.on_rpc_result(
            crate::schedules::SCHEDULE_INSPECT_METHOD,
            json!({
                "schedule": schedule_ui_json("s1", json!({
                    "name": "检查任务",
                    "prompt": "检查登录问题",
                    "target": {"type": "agent", "agentId": "agent-1"},
                    "runs": [{
                        "id": "r1", "scheduledFor": "2026-12-19T10:00:00Z",
                        "startedAt": "2026-12-19T10:00:00Z",
                        "endedAt": "2026-12-19T10:00:05Z",
                        "status": "succeeded", "agentId": "agent-1",
                        "output": "done", "error": null
                    }]
                })),
                "error": null
            }),
        );
        let text = frame_text(&mut state, 100, 40);
        let flat = squash_ui(&text);
        assert!(flat.contains("检查任务"), "{text}");
        assert!(flat.contains("检查登录问题"), "{text}");
        assert!(flat.contains("运行记录(1)"), "{text}");
        assert!(text.contains("[succeeded]"), "{text}");
        assert!(flat.contains("agentagent-1"), "{text}");

        input::handle_key(&mut state, key(KeyCode::Enter));
        assert!(state.modal.is_none());
        assert_eq!(state.selected_agent.as_deref(), Some("agent-1"));
        assert_eq!(state.focus, Focus::Timeline);

        // Return to list and open the create form from the schedules list.
        state.close_schedules_panel();
        input::handle_key(&mut state, key(KeyCode::Char('S')));
        state.on_rpc_result(
            crate::schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [schedule_ui_json("s2", json!({}))], "error": null}),
        );
        input::handle_key(&mut state, key(KeyCode::Char('n')));
        assert!(matches!(
            state.schedules_panel.as_deref(),
            Some(modal) if modal.view == crate::state::SchedulesView::Form
        ));
        let text = frame_text(&mut state, 120, 40);
        let flat = squash_ui(&text);
        assert!(flat.contains("新建"), "{text}");
        assert!(flat.contains("工作区"), "{text}");
        assert!(flat.contains("提示词"), "{text}");
        assert!(flat.contains("触发方式"), "{text}");
        assert!(flat.contains("Cron表达式"), "{text}");
        assert!(flat.contains("^S提交"), "{text}");
        assert!(flat.contains("Composer"), "{text}");
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(matches!(
            state.schedules_panel.as_deref(),
            Some(modal) if modal.view == crate::state::SchedulesView::List
        ));
    }

    #[test]
    fn bot_modal_renders_chat_settings_editor_and_confirms() {
        use crate::bot::{
            BotChannel, BotConversation, BotExecution, BotPermissions, BotStateKind, BotTurn,
            BotTurnMessage, BotView,
        };
        use crate::state::{BotEditor, BotModal, BotPane};

        fn frame_text(state: &mut AppState, width: u16, height: u16) -> String {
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
        fn squash_ui(text: &str) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }

        let mut state = sample_state();
        let modal = BotModal {
            host_id: "local".to_owned(),
            workspace_id: "wks_1".to_owned(),
            workspace_title: "bot-workspace".to_owned(),
            supported: true,
            loaded: true,
            view: BotPane::Chat,
            follow: true,
            bot: Some(BotView {
                workspace_id: "wks_1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5".to_owned()),
                    mode_id: Some("auto".to_owned()),
                    thinking: Some("high".to_owned()),
                },
                builtin_channel_id: "chan-1".to_owned(),
                state: BotStateKind::Active,
                permissions: Some(BotPermissions {
                    groups: vec![
                        "observe".to_owned(),
                        "create_agents".to_owned(),
                        "manage_agents".to_owned(),
                        "stop".to_owned(),
                        "schedules".to_owned(),
                    ],
                    manage_scope: Some("bot".to_owned()),
                    modes: vec![("codex".to_owned(), vec!["auto".to_owned()])],
                    has_agent_configs: false,
                    agent_configs: None,
                }),
                wake_scope: Some("own".to_owned()),
                created_at: "t".to_owned(),
            }),
            conversation: Some(BotConversation {
                id: "conv-1".to_owned(),
                channel_id: "chan-1".to_owned(),
                ..Default::default()
            }),
            turns: vec![BotTurn {
                id: "t1".to_owned(),
                conversation_id: "conv-1".to_owned(),
                text: "帮我看看状态".to_owned(),
                messages: vec![BotTurnMessage {
                    id: "m1".to_owned(),
                    text: "一切正常".to_owned(),
                    status: "completed".to_owned(),
                }],
                status: "completed".to_owned(),
                ..Default::default()
            }],
            history_loaded: true,
            channels: vec![BotChannel {
                id: "chan-2".to_owned(),
                kind: "telegram".to_owned(),
                enabled: true,
                access: Some("observe".to_owned()),
            }],
            memory: Some(("remember this".to_owned(), "rev".to_owned())),
            ..Default::default()
        };
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert("wks_1".to_owned(), modal);
        state.select_bot_tab();
        state.composer.set_text("下一件事");
        let bot_tab = crate::state::bot_tab_id("wks_1");
        for (width, height) in [(120, 36), (80, 24)] {
            let text = frame_text(&mut state, width, height);
            let flat = squash_ui(&text);
            assert!(flat.contains("帮我看看状态"), "{text}");
            assert!(flat.contains("一切正常"), "{text}");
            assert!(flat.contains("已启用"), "{text}");
            assert!(flat.contains("下一件事"), "{text}");
            // The Bot pane replaces the right side only; the sidebar remains visible.
            assert!(flat.contains("ait"), "sidebar missing:\n{text}");
            let tab_bar = state.layout.tab_bar.expect("tab bar layout");
            assert!(
                tab_bar.x > 0 && tab_bar.width < width,
                "tab bar should stay on the right side"
            );
            assert!(
                state.layout.tab_items.iter().any(|(_, id)| id == &bot_tab),
                "Bot tab should be visible in tab bar"
            );
        }

        // Settings view shows permissions, memory and channels.
        if let Some(modal) = state.bot_tabs.get_mut("wks_1") {
            modal.view = BotPane::Settings;
        }
        let text = frame_text(&mut state, 100, 40);
        let flat = squash_ui(&text);
        assert!(flat.contains("助手"), "{text}");
        assert!(flat.contains("rememberthis"), "{text}");
        assert!(flat.contains("Telegram"), "{text}");

        // Setup editor shows provider/model selectors.
        if let Some(modal) = state.bot_tabs.get_mut("wks_1") {
            modal.view = BotPane::Setup;
            modal.editor = Some(BotEditor {
                providers: vec![crate::client::protocol::ProviderInfo {
                    provider: "codex".to_owned(),
                    available: true,
                    error: None,
                }],
                models: vec![crate::client::protocol::ModelInfo {
                    id: "gpt-5".to_owned(),
                    label: "GPT-5".to_owned(),
                    thinking_options: vec![],
                }],
                ..Default::default()
            });
        }
        let text = frame_text(&mut state, 100, 40);
        let flat = squash_ui(&text);
        assert!(flat.contains("Provider"), "{text}");
        assert!(flat.contains("gpt-5"), "{text}");

        // Confirm, memory edit and tiny terminal render without panic.
        for view in [
            BotPane::ConfirmRemove,
            BotPane::ConfirmReset,
            BotPane::MemoryEdit,
            BotPane::Chat,
        ] {
            if let Some(modal) = state.bot_tabs.get_mut("wks_1") {
                modal.view = view;
            }
            render(&mut state, 80, 24);
            render(&mut state, 120, 36);
        }
    }

    #[test]
    fn sidebar_menu_row_opens_schedules_and_bot_by_click() {
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: crossterm::event::KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        state.server_capabilities = crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .chain(["agent.history.get.request".to_owned()])
            .collect();
        render(&mut state, 120, 36);
        let history = state
            .layout
            .sidebar_history
            .expect("sidebar history menu rect");
        let schedules = state
            .layout
            .sidebar_schedules
            .expect("sidebar schedules menu rect");
        let bot = state.layout.sidebar_bot.expect("sidebar bot menu rect");
        assert!(
            history.y == schedules.y && schedules.y == bot.y,
            "menu items share one row"
        );
        assert!(history.x < schedules.x && schedules.x < bot.x);

        // Click History -> toggles History panel in the left sidebar (not a modal).
        let actions = input::handle_mouse(&mut state, left_click(history.x + 1, history.y));
        assert!(state.modal.is_none());
        assert!(state.is_history_open());
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Request { method, params }
                if method == "agent.history.get.request"
                    && params["sort"][0]["key"] == "updated_at"
        )));
        // Clicking History again restores the Workspace sidebar.
        let actions = input::handle_mouse(&mut state, left_click(history.x + 1, history.y));
        assert!(actions.is_empty());
        assert!(!state.is_history_open());

        // Click Bot -> toggles global Bot directory in the left sidebar (not a modal).
        let actions = input::handle_mouse(&mut state, left_click(bot.x + 1, bot.y));
        assert!(state.modal.is_none());
        assert!(state.is_bot_directory_open());
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Request { method, params }
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "wks_1"
        )));
        // Clicking Bot again restores the Workspace sidebar.
        let actions = input::handle_mouse(&mut state, left_click(bot.x + 1, bot.y));
        assert!(actions.is_empty());
        assert!(!state.is_bot_directory_open());

        // Workspace Bot pane (b) keeps the sidebar; clicking Schedules switches to left Schedules panel.
        input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('b'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        render(&mut state, 120, 36);
        assert!(state.layout.sidebar_bot.is_some());
        let schedules = state
            .layout
            .sidebar_schedules
            .expect("sidebar schedules menu rect");
        input::handle_mouse(&mut state, left_click(schedules.x + 1, schedules.y));
        assert!(state.modal.is_none());
        assert!(state.is_schedules_open());

        state.close_schedules_panel();
        render(&mut state, 120, 36);
        let text: String = {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        };
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("历史"), "{text}");
        assert!(flat.contains("计划"), "{text}");
        assert!(flat.contains("Bot"), "{text}");
    }

    #[test]
    fn history_modal_renders_search_groups_and_archive_controls() {
        use chrono::{Duration, Local};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn key(code: KeyCode) -> KeyEvent {
            KeyEvent::new(code, KeyModifiers::NONE)
        }
        fn entry(id: &str, title: &str, updated: &str, archived: bool) -> serde_json::Value {
            json!({
                "agent": {
                    "id": id,
                    "provider": "codex",
                    "status": if archived { "closed" } else { "idle" },
                    "title": title,
                    "cwd": "/tmp/ait",
                    "workspaceId": "wks_1",
                    "updatedAt": updated,
                    "archivedAt": if archived { json!("2026-12-19T09:00:00Z") } else { serde_json::Value::Null }
                },
                "project": {
                    "projectKey": "/tmp/ait",
                    "projectName": "ait",
                    "workspaceName": "ait",
                    "checkout": {"cwd": "/tmp/ait", "currentBranch": "main"}
                }
            })
        }

        let mut state = sample_state();
        state.server_capabilities = vec![
            "agent.history.get.request".to_owned(),
            "agent.archive.request".to_owned(),
            "agent.refresh.request".to_owned(),
        ];
        state.host_capabilities.insert(
            crate::client::LOCAL_HOST_ID.to_owned(),
            state.server_capabilities.clone(),
        );
        render(&mut state, 120, 40);
        let history_rect = state.layout.sidebar_history.expect("history menu rect");
        input::handle_mouse(&mut state, click(history_rect.x + 1, history_rect.y));
        assert!(state.is_history_open());
        assert!(state.modal.is_none());
        render(&mut state, 80, 24);
        let now = Local::now();
        let today = now.to_rfc3339();
        let yesterday = (now - Duration::days(1)).to_rfc3339();
        state.on_rpc_result(
            "agent.history.get.request",
            json!({
                "entries": [
                    entry("agent-1", "fix-login", &today, false),
                    entry("agent-old", "archived-task", &yesterday, true)
                ],
                "pageInfo": {"nextCursor": "cursor-2", "hasMore": true}
            }),
        );
        let text = {
            let backend = TestBackend::new(120, 40);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..40 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        };
        let flat = squash_ui(&text);
        for expected in [
            "历史",
            "搜索",
            "今天",
            "昨天",
            "fix-login",
            "archived-task",
            "[已归档]",
            "归档",
            "加载更多",
            "Composer",
        ] {
            assert!(flat.contains(&squash_ui(expected)), "missing {expected}:\n{text}");
        }
        assert!(!state.layout.sidebar_history_rows.is_empty());

        // Clicking the search field focuses search; typing and Enter queries the daemon.
        let search_rect = state.layout.sidebar_history_search.unwrap();
        input::handle_mouse(&mut state, click(search_rect.x + 2, search_rect.y));
        assert!(matches!(
            state.history_panel.as_deref(),
            Some(modal) if modal.focus == crate::state::HistoryFocus::Search
        ));
        input::handle_key(&mut state, key(KeyCode::Char('f')));
        input::handle_key(&mut state, key(KeyCode::Char('i')));
        let actions = input::handle_key(&mut state, key(KeyCode::Enter));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Request { method, params }]
                if method == "agent.history.get.request" && params["search"] == "fi"
        ));
        let actions = input::handle_key(&mut state, key(KeyCode::Char('x')));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Request { params, .. }]
                if params.get("search").is_none()
        ));

        // Archiving a running row opens inline confirmation in the sidebar, then y sends archive.
        state.on_rpc_result(
            "agent.history.get.request",
            json!({
                "entries": [{
                    "agent": {
                        "id": "agent-running",
                        "provider": "codex",
                        "status": "running",
                        "title": "running-task",
                        "cwd": "/tmp/ait",
                        "workspaceId": "wks_1",
                        "updatedAt": Local::now().to_rfc3339()
                    },
                    "project": {"projectKey": "/tmp/ait", "projectName": "ait", "workspaceName": "ait", "checkout": {"cwd": "/tmp/ait"}}
                }],
                "pageInfo": {"hasMore": false, "nextCursor": null}
            }),
        );
        render(&mut state, 120, 40);
        assert!(!state.layout.sidebar_history_rows.is_empty());
        let actions = input::handle_key(&mut state, key(KeyCode::Char('a')));
        assert!(actions.is_empty());
        assert!(matches!(
            state.history_panel.as_deref(),
            Some(modal) if modal.confirm_archive.is_some()
        ));
        render(&mut state, 120, 40);
        let actions = input::handle_key(&mut state, key(KeyCode::Char('y')));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Request { method, params }]
                if method == "agent.archive.request" && params["agentId"] == "agent-running"
        ));
        state.on_rpc_result(
            "agent.archive.request",
            json!({"agentId": "agent-running", "archivedAt": "2026-12-20T10:00:00Z"}),
        );
        let text = {
            let backend = TestBackend::new(120, 40);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..40 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        };
        assert!(squash_ui(&text).contains(&squash_ui("已归档")));
        // Esc closes the history sidebar panel.
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(!state.is_history_open());
        assert!(state.modal.is_none());
    }

    #[test]
    fn bot_tab_renders_in_tab_bar_and_mouse_switches_and_closes_without_remove() {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotView};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn click(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        let bot_tab = crate::state::bot_tab_id("wks_1");
        state.server_capabilities = crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect();

        // b opens the current workspace's Bot tab without hiding Agent tabs.
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Request { method, params }
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "wks_1"
        )));
        {
            let modal = state.active_bot_mut().expect("bot tab active");
            modal.loaded = true;
            modal.loading = false;
            modal.view = crate::state::BotPane::Chat;
            modal.bot = Some(BotView {
                workspace_id: "wks_1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5".to_owned()),
                    ..Default::default()
                },
                builtin_channel_id: "chan-1".to_owned(),
                state: BotStateKind::Active,
                ..Default::default()
            });
            modal.conversation = Some(BotConversation {
                id: "conv-1".to_owned(),
                channel_id: "chan-1".to_owned(),
                ..Default::default()
            });
            modal.history_loaded = true;
        }
        render(&mut state, 120, 36);
        assert_eq!(
            state.layout.tab_items.len(),
            3,
            "Agent tabs and Bot tab share the tab bar"
        );
        assert!(state.layout.tab_items.iter().any(|(_, id)| id == "agent-1"));
        assert!(state.layout.tab_items.iter().any(|(_, id)| id == "agent-2"));
        let bot_item_rect = |state: &AppState| {
            state
                .layout
                .tab_items
                .iter()
                .find(|(_, id)| id == &bot_tab)
                .map(|(rect, _)| *rect)
                .expect("Bot tab item")
        };
        let bot_close_rect = |state: &AppState| {
            state
                .layout
                .tab_close_buttons
                .iter()
                .find(|(_, id)| id == &bot_tab)
                .map(|(rect, _)| *rect)
                .expect("Bot tab close button")
        };
        let bot_item = bot_item_rect(&state);
        let _ = bot_close_rect(&state);
        assert!(
            state.layout.timeline.is_some(),
            "Bot chat uses the shared Agent Tab layout"
        );
        assert!(state.layout.tab_bar.is_some());
        let text = {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        };
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("fix-login-bug"), "{text}");
        assert!(flat.contains("summarize-doc"), "{text}");
        assert!(flat.contains("Bot"), "{text}");
        assert!(flat.contains("Tab(s)"), "{text}");

        // Click the Bot tab -> active; click an Agent tab -> back to Agent view.
        input::handle_mouse(
            &mut state,
            click(MouseEventKind::Down(MouseButton::Left), bot_item.x + 2, bot_item.y),
        );
        assert!(state.is_bot_tab_active());
        assert_eq!(state.focus, Focus::Timeline);
        render(&mut state, 120, 36);
        let (agent2_rect, _) = state
            .layout
            .tab_items
            .iter()
            .find(|(_, id)| id == "agent-2")
            .cloned()
            .expect("agent-2 tab");
        input::handle_mouse(
            &mut state,
            click(
                MouseEventKind::Down(MouseButton::Left),
                agent2_rect.x + 1,
                agent2_rect.y,
            ),
        );
        assert!(!state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some("agent-2"));

        // Click the Bot tab then its × -> only the view closes, no bot.remove.
        render(&mut state, 120, 36);
        let bot_item = bot_item_rect(&state);
        input::handle_mouse(
            &mut state,
            click(MouseEventKind::Down(MouseButton::Left), bot_item.x + 2, bot_item.y),
        );
        assert!(state.is_bot_tab_active());
        render(&mut state, 120, 36);
        let bot_close = bot_close_rect(&state);
        let actions = input::handle_mouse(
            &mut state,
            click(
                MouseEventKind::Down(MouseButton::Left),
                bot_close.x,
                bot_close.y,
            ),
        );
        assert!(
            !actions.iter().any(|action| match action {
                crate::state::Action::ArchiveAgent { .. } => true,
                crate::state::Action::Request { method, .. }
                | crate::state::Action::RequestTo { method, .. } => {
                    method == crate::bot::BOT_REMOVE_METHOD
                }
                _ => false,
            }),
            "closing Bot tab is view-only: {actions:?}"
        );
        assert!(!state.has_bot_tab("wks_1"));
        assert!(!state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some("agent-2"));
        render(&mut state, 120, 36);
        assert!(state.layout.timeline.is_some(), "Agent timeline returns");

        // Middle click the Bot tab item also closes only the Bot tab view.
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE),
        );
        render(&mut state, 120, 36);
        let bot_item = bot_item_rect(&state);
        let actions = input::handle_mouse(
            &mut state,
            click(
                MouseEventKind::Down(MouseButton::Middle),
                bot_item.x + 2,
                bot_item.y,
            ),
        );
        assert!(
            !actions
                .iter()
                .any(|action| matches!(action, crate::state::Action::ArchiveAgent { .. })),
            "closing Bot tab is view-only: {actions:?}"
        );
        assert!(!state.has_bot_tab("wks_1"));
        assert!(!state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some("agent-2"));
    }

    #[test]
    fn global_bot_directory_renders_in_left_sidebar_without_covering_right_pane() {
        use crate::bot::{BotExecution, BotStateKind, BotView};
        use crate::state::{BotDirectoryEntry, BotDirectoryState};
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.server_capabilities = crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect();
        let entry = |workspace_id: &str, title: &str, host: &str, active: bool| BotDirectoryEntry {
            host_label: host.to_owned(),
            workspace_id: workspace_id.to_owned(),
            workspace_title: title.to_owned(),
            bot: BotView {
                workspace_id: workspace_id.to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5".to_owned()),
                    ..Default::default()
                },
                builtin_channel_id: format!("chan-{workspace_id}"),
                state: if active {
                    BotStateKind::Active
                } else {
                    BotStateKind::Paused {
                        reason: "user".to_owned(),
                    }
                },
                ..Default::default()
            },
        };
        state.bot_directory = Some(BotDirectoryState {
            rows: vec![
                entry("wks_1", "ait", "Local", true),
                entry("wks_2", "ait-docs", "Remote", false),
            ],
            selected: 1,
            loading: false,
            loaded: true,
            ..Default::default()
        });
        for (width, height) in [(120, 36), (80, 24)] {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            assert!(state.layout.modal.is_none(), "no fullscreen modal");
            let sidebar = state.layout.sidebar.expect("sidebar rect");
            let timeline = state.layout.timeline.expect("timeline rect");
            let composer = state.layout.composer.expect("composer rect");
            assert!(sidebar.x + sidebar.width <= timeline.x);
            assert!(sidebar.x + sidebar.width <= composer.x);

            let buffer = terminal.backend().buffer();
            let mut left_text = String::new();
            let mut right_text = String::new();
            for y in sidebar.y..sidebar.y + sidebar.height {
                for x in sidebar.x..sidebar.x + sidebar.width {
                    left_text.push_str(buffer[(x, y)].symbol());
                }
                left_text.push('\n');
                for x in timeline.x..width {
                    right_text.push_str(buffer[(x, y)].symbol());
                }
                right_text.push('\n');
            }
            let flat_left: String = left_text.chars().filter(|ch| !ch.is_whitespace()).collect();
            assert!(flat_left.contains("Bots(2)"), "{left_text}");
            assert!(flat_left.contains("ait-docs"), "{left_text}");
            assert!(flat_left.contains("codex·gpt-5"), "{left_text}");
            assert!(
                right_text.contains("Composer"),
                "right pane Composer stays visible:\n{right_text}"
            );
        }

        // Clicking a Bot entry in the sidebar opens that workspace's Bot tab.
        let (row_y, _) = state
            .layout
            .sidebar_bot_rows
            .iter()
            .find(|(_, idx)| *idx == 0)
            .copied()
            .expect("bot row 0 click target");
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: sidebar.x + 2,
            row: row_y,
            modifiers: KeyModifiers::NONE,
        };
        let actions = input::handle_mouse(&mut state, click);
        assert!(matches!(state.active_bot(), Some(modal) if modal.workspace_id == "wks_1"));
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Request { method, params }
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "wks_1"
        )));

        // Mouse scroll over sidebar moves Bot directory selection.
        let scroll_down = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: sidebar.x + 2,
            row: row_y,
            modifiers: KeyModifiers::NONE,
        };
        input::handle_mouse(&mut state, scroll_down);
        assert_eq!(state.bot_directory.as_ref().unwrap().selected, 1);

        // Hovering a Bot entry highlights it via ClickKind::SidebarBotEntry.
        let moved = MouseEvent {
            kind: MouseEventKind::Moved,
            column: sidebar.x + 2,
            row: row_y,
            modifiers: KeyModifiers::NONE,
        };
        input::handle_mouse(&mut state, moved);
        assert_eq!(state.hover_target, Some(ClickKind::SidebarBotEntry(0)));
    }

    #[test]
    fn hover_highlights_rows_and_underlines_text_controls() {
        use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

        fn moved(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        fn frame_buffer(state: &mut AppState) -> ratatui::buffer::Buffer {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            terminal.backend().buffer().clone()
        }

        fn hover_bg_cells(buffer: &ratatui::buffer::Buffer) -> Vec<(u16, u16)> {
            let area = buffer.area;
            let mut cells = Vec::new();
            for y in area.y..area.y + area.height {
                for x in area.x..area.x + area.width {
                    if buffer[(x, y)].bg == HOVER_BG {
                        cells.push((x, y));
                    }
                }
            }
            cells
        }

        fn underlined_cells(buffer: &ratatui::buffer::Buffer) -> Vec<(u16, u16)> {
            let area = buffer.area;
            let mut cells = Vec::new();
            for y in area.y..area.y + area.height {
                for x in area.x..area.x + area.width {
                    if buffer[(x, y)].modifier.contains(Modifier::UNDERLINED) {
                        cells.push((x, y));
                    }
                }
            }
            cells
        }

        fn assert_bg_only_in(buffer: &ratatui::buffer::Buffer, rect: Rect, expected: &str) {
            let cells = hover_bg_cells(buffer);
            assert!(!cells.is_empty(), "hovered region must be highlighted");
            for (x, y) in &cells {
                assert!(
                    rect.contains(ratatui::layout::Position::new(*x, *y)),
                    "unexpected hover background at ({x},{y}) outside {rect:?}"
                );
            }
            let text: String = cells
                .iter()
                .map(|(x, y)| buffer[(*x, *y)].symbol())
                .collect();
            assert!(
                text.contains(expected),
                "highlighted text {text:?} should contain {expected:?}"
            );
        }

        fn assert_underlined_only_in(
            buffer: &ratatui::buffer::Buffer,
            rect: Rect,
            expected: &str,
        ) {
            let cells = underlined_cells(buffer);
            assert!(!cells.is_empty(), "hovered region must be underlined");
            for (x, y) in &cells {
                assert!(
                    rect.contains(ratatui::layout::Position::new(*x, *y)),
                    "unexpected underline at ({x},{y}) outside {rect:?}"
                );
            }
            let text: String = cells
                .iter()
                .map(|(x, y)| buffer[(*x, *y)].symbol())
                .collect();
            assert!(
                text.contains(expected),
                "underlined text {text:?} should contain {expected:?}"
            );
        }

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        render(&mut state, 120, 36);

        // Tab hover highlights the whole tab with a background.
        let tab = state
            .layout
            .tab_items
            .iter()
            .find(|(_, id)| id == "agent-1")
            .expect("selected tab rect")
            .0;
        input::handle_mouse(&mut state, moved(tab.x + 2, tab.y));
        let buffer = frame_buffer(&mut state);
        assert_bg_only_in(&buffer, tab, "fix-login-bug");
        assert!(underlined_cells(&buffer).is_empty());

        // Hovering the close button highlights only the close glyph.
        let close = state
            .layout
            .tab_close_buttons
            .iter()
            .find(|(_, id)| id == "agent-1")
            .expect("selected tab close rect")
            .0;
        input::handle_mouse(&mut state, moved(close.x, close.y));
        let buffer = frame_buffer(&mut state);
        assert_bg_only_in(&buffer, close, "×");
        assert_ne!(buffer[(tab.x + 2, tab.y)].bg, HOVER_BG);

        // Workspace row hover fills the whole row with the hover background.
        render(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        let (row_y, _) = state
            .layout
            .sidebar_rows
            .iter()
            .find(|(_, id)| id == "wks_2")
            .expect("workspace row")
            .clone();
        let row_rect = inner_row_rect(sidebar, row_y);
        input::handle_mouse(&mut state, moved(row_rect.x + 2, row_y));
        let buffer = frame_buffer(&mut state);
        assert_bg_only_in(&buffer, row_rect, "ait-docs");
        assert_eq!(buffer[(row_rect.x, row_y)].bg, HOVER_BG);

        // Composer control hover underlines the control label instead.
        let model_rect = state.layout.composer_model.expect("model control rect");
        input::handle_mouse(&mut state, moved(model_rect.x + 1, model_rect.y));
        let buffer = frame_buffer(&mut state);
        assert_underlined_only_in(&buffer, model_rect, "codex");
        assert!(hover_bg_cells(&buffer).is_empty());

        // Hovering the composer body underlines its clickable title.
        render(&mut state, 120, 36);
        let composer_rect = state.layout.composer.expect("composer rect");
        let title_row = Rect::new(
            composer_rect.x,
            composer_rect.y,
            composer_rect.width,
            1,
        );
        input::handle_mouse(&mut state, moved(composer_rect.x + 2, composer_rect.y + 1));
        let buffer = frame_buffer(&mut state);
        assert_underlined_only_in(&buffer, title_row, "Composer");

        // Non-clickable area: no hover decoration.
        input::handle_mouse(&mut state, moved(0, 35));
        let buffer = frame_buffer(&mut state);
        assert!(underlined_cells(&buffer).is_empty());
        assert!(hover_bg_cells(&buffer).is_empty());

        // Modal selectable rows get the hover background; the sidebar behind
        // stops being interactive while the modal is open.
        state.open_online_modal();
        render(&mut state, 120, 36);
        let modal_layout = state.layout.modal.clone().expect("online modal layout");
        let (row_y, _) = modal_layout
            .provider_rows
            .first()
            .copied()
            .expect("online choice row");
        let row_rect = modal_row_rect(&modal_layout, row_y);
        input::handle_mouse(&mut state, moved(row_rect.x + 2, row_y));
        let buffer = frame_buffer(&mut state);
        assert_bg_only_in(&buffer, row_rect, "自动");

        render(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        let (workspace_y, _) = state
            .layout
            .sidebar_rows
            .first()
            .cloned()
            .expect("workspace row behind modal");
        input::handle_mouse(&mut state, moved(sidebar.x + 2, workspace_y));
        let buffer = frame_buffer(&mut state);
        assert!(hover_bg_cells(&buffer).is_empty());
        assert!(underlined_cells(&buffer).is_empty());
    }

    #[test]
    fn hover_shortcut_badge_shows_key_for_hovered_clickable_item() {
        use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

        fn moved(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn compact_text(state: &mut AppState) -> String {
            render_text(state, 120, 36)
                .chars()
                .filter(|ch| !ch.is_whitespace())
                .collect()
        }

        let mut state = sample_state();
        render(&mut state, 120, 36);
        assert!(!compact_text(&mut state).contains("[K]"));

        let tasks = state.layout.sidebar_tasks.expect("tasks menu button");
        input::handle_mouse(&mut state, moved(tasks.x + 1, tasks.y));
        assert_eq!(state.hover_target, Some(ClickKind::SidebarTasks));
        let text = compact_text(&mut state);
        assert!(text.contains("[K]"), "tasks badge missing: {text}");

        render(&mut state, 120, 36);
        let model = state.layout.composer_model.expect("model control");
        input::handle_mouse(&mut state, moved(model.x + 1, model.y));
        assert_eq!(state.hover_target, Some(ClickKind::ComposerModel));
        let text = compact_text(&mut state);
        assert!(text.contains("[m]"), "model badge missing: {text}");
        assert!(!text.contains("[K]"), "stale badge kept: {text}");

        // History now has a shortcut badge.
        render(&mut state, 120, 36);
        let history = state.layout.sidebar_history.expect("history menu button");
        input::handle_mouse(&mut state, moved(history.x + 1, history.y));
        assert_eq!(state.hover_target, Some(ClickKind::SidebarHistory));
        let text = compact_text(&mut state);
        assert!(text.contains("[Ctrl+H]"), "history badge missing: {text}");

        // Directional navigation keys (j/k, h/l, etc.) are not shown as badges.
        assert!(ClickKind::SidebarWorkspace("wks_1".to_owned()).shortcut_hint().is_none());
        assert_eq!(
            ClickKind::TabSelect("agent-1".to_owned()).shortcut_hint(),
            Some("1-9")
        );
        assert_eq!(ClickKind::GitDiffContent.shortcut_hint(), Some("Tab"));
        render(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        let (workspace_y, workspace_id) =
            state.layout.sidebar_rows.first().expect("workspace row").clone();
        input::handle_mouse(&mut state, moved(sidebar.x + 2, workspace_y));
        assert_eq!(
            state.hover_target,
            Some(ClickKind::SidebarWorkspace(workspace_id))
        );

        // Moving away clears both hover and badge.
        input::handle_mouse(&mut state, moved(0, 35));
        assert_eq!(state.hover_target, None);
        let text = compact_text(&mut state);
        assert!(!text.contains("[Ctrl+H]") && !text.contains("[K]"));

        // Ctrl+H toggles the History panel in Normal mode.
        let actions = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('h'),
                crossterm::event::KeyModifiers::CONTROL,
            ),
        );
        assert!(actions.is_empty());
        assert!(state.is_history_open());
        let _ = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('h'),
                crossterm::event::KeyModifiers::CONTROL,
            ),
        );
        assert!(!state.is_history_open());
    }

    #[test]
    fn hover_shortcut_badge_position_stays_inside_terminal() {
        let area = Rect::new(0, 0, 60, 20);
        let near_right = hover_shortcut_rect(area, Rect::new(50, 3, 10, 1), 14);
        assert!(near_right.right() <= area.right());
        assert_eq!(near_right.y, 4);

        let bottom = hover_shortcut_rect(area, Rect::new(4, 19, 20, 1), 14);
        assert_eq!(bottom.y, 18);
        assert_eq!(bottom.x, 4);

        let top = hover_shortcut_rect(area, Rect::new(2, 0, 8, 1), 14);
        assert_eq!(top.y, 1);
        assert_eq!(top.x, 2);
    }

    #[test]
    fn timeline_plain_message_has_no_hover_highlight_but_click_selects() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        render(&mut state, 120, 36);
        let timeline_rect = state.layout.timeline.expect("timeline rect");
        let (plain_y, plain_idx, _) = state
            .layout
            .timeline_rows
            .iter()
            .copied()
            .find(|(_, _, is_tool)| !*is_tool)
            .expect("plain timeline row");

        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, timeline_rect.x + 2, plain_y),
        );
        assert_eq!(
            state.hover_target, None,
            "plain message must not become a hover target"
        );
        render(&mut state, 120, 36);
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        assert!(
            !buffer.content().iter().any(|cell| cell.bg == HOVER_BG),
            "plain message hover must not paint a hover background"
        );

        // Clicking the plain message still selects/focuses it.
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), timeline_rect.x + 2, plain_y),
        );
        assert_eq!(state.focus, Focus::Timeline);
        assert_eq!(
            state
                .timeline_views
                .get("agent-1")
                .and_then(|view| view.selected_entry),
            Some(plain_idx)
        );

        // Tool entries remain hover-highlighted.
        render(&mut state, 120, 36);
        let timeline_rect = state.layout.timeline.expect("timeline rect");
        let (tool_y, tool_idx, _) = state
            .layout
            .timeline_rows
            .iter()
            .copied()
            .find(|(_, _, is_tool)| *is_tool)
            .expect("tool timeline row");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, timeline_rect.x + 2, tool_y),
        );
        assert_eq!(
            state.hover_target,
            Some(ClickKind::TimelineEntry {
                index: tool_idx,
                is_tool: true,
            })
        );
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        assert!(buffer.content().iter().any(|cell| cell.bg == HOVER_BG));

        // Moving away clears hover without leaving stale background on cached lines.
        input::handle_mouse(&mut state, mouse(MouseEventKind::Moved, 0, 35));
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        assert!(!buffer.content().iter().any(|cell| cell.bg == HOVER_BG));
    }

    #[test]
    fn timeline_file_link_click_opens_file_tab_with_line_jump() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        state.server_capabilities = vec![crate::file_tab::FS_EXPLORER_METHOD.to_owned()];
        state
            .timelines
            .get_mut("agent-1")
            .unwrap()
            .entries
            .push(TimelineEntry {
                provider: "codex".to_owned(),
                item: json!({"type":"assistant_message","text":"见 [auth.rs](src/auth.rs:12)"}),
                timestamp: "t6".to_owned(),
                turn_id: None,
                seq_start: 6,
                seq_end: 6,
            });
        render(&mut state, 120, 36);
        let (rect, _) = state
            .layout
            .file_links
            .iter()
            .find(|(_, target)| target.path == "src/auth.rs" && target.line == Some(12))
            .cloned()
            .expect("file link rect");

        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, rect.x + 1, rect.y),
        );
        assert!(matches!(state.hover_target, Some(ClickKind::FileLink(_))));

        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                rect.x + 1,
                rect.y,
            ),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Request { method, params }
                if method == crate::file_tab::FS_EXPLORER_METHOD
                    && params["path"] == "src/auth.rs"
        )));
        let tab_id = crate::state::file_tab_id("wks_1", "src/auth.rs");
        assert_eq!(state.selected_agent.as_deref(), Some(tab_id.as_str()));
        let tab = state.file_tabs.get(&tab_id).expect("file tab");
        assert_eq!(tab.pending_jump_line, Some(12));
    }

    #[test]
    fn timeline_line_cache_hits_across_hover_scroll_tick_and_invalidates_on_layout_changes() {
        let generation = |state: &AppState| {
            state
                .timeline_views
                .get("agent-1")
                .and_then(|view| view.lines_cache.as_ref().map(|cache| cache.generation))
        };

        let mut state = sample_state();
        render(&mut state, 120, 36);
        assert_eq!(generation(&state), Some(1));

        // Hover, scroll and animation tick reuse cached wrapped lines.
        state.hover_target = Some(ClickKind::TimelineEntry {
            index: 3,
            is_tool: true,
        });
        render(&mut state, 120, 36);
        assert_eq!(generation(&state), Some(1));
        state
            .timeline_views
            .get_mut("agent-1")
            .unwrap()
            .scroll_up(1);
        state.animation_tick += 7;
        render(&mut state, 120, 36);
        assert_eq!(generation(&state), Some(1));

        // Expanded, selection, width, mode, running and timeline content changes invalidate.
        state
            .timeline_views
            .get_mut("agent-1")
            .unwrap()
            .expanded
            .insert("tool:call-1".to_owned());
        render(&mut state, 120, 36);
        assert_eq!(generation(&state), Some(2));

        state
            .timeline_views
            .get_mut("agent-1")
            .unwrap()
            .selected_entry = Some(1);
        render(&mut state, 120, 36);
        assert_eq!(generation(&state), Some(3));

        render(&mut state, 100, 36);
        assert_eq!(generation(&state), Some(4));

        state.timeline_mode = crate::state::timeline::TimelineMode::Conversation;
        render(&mut state, 100, 36);
        assert_eq!(generation(&state), Some(5));

        state.timelines.get_mut("agent-1").unwrap().append_live(
            TimelineEntry {
                provider: "codex".to_owned(),
                item: json!({"type":"user_message","text":"new message"}),
                timestamp: "t6".to_owned(),
                turn_id: None,
                seq_start: 6,
                seq_end: 6,
            },
            None,
        );
        render(&mut state, 100, 36);
        assert_eq!(generation(&state), Some(6));

        state.agents[0].status = "idle".to_owned();
        render(&mut state, 100, 36);
        assert_eq!(generation(&state), Some(7));
    }

    #[test]
    fn timeline_markdown_formats_messages_and_reuses_parse_cache() {
        let mut state = sample_state();
        {
            let timeline = state.timelines.get_mut("agent-1").unwrap();
            timeline.entries[1].item = json!({
                "type": "assistant_message",
                "text": "## 小结\n\n**重点** 与 `code`\n\n- 第一项\n- 第二项\n\n```rust\nlet x = 1;\n```"
            });
            timeline.revision = timeline.revision.wrapping_add(1);
        }
        let text = render_text(&mut state, 120, 40);
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("小结"), "{text}");
        assert!(!flat.contains("##小结"), "{text}");
        assert!(flat.contains("重点"), "{text}");
        assert!(!flat.contains("**重点**"), "{text}");
        assert!(flat.contains("-第一项"), "{text}");
        assert!(flat.contains("-第二项"), "{text}");
        assert!(flat.contains("letx=1;"), "{text}");
        assert!(!flat.contains("```"), "{text}");

        let markdown_stats = |state: &AppState| {
            let cache = &state
                .timeline_views
                .get("agent-1")
                .unwrap()
                .lines_cache
                .as_ref()
                .unwrap()
                .markdown_cache;
            (cache.hits(), cache.misses())
        };
        let (hits, misses) = markdown_stats(&state);
        assert!(misses >= 2, "initial markdown renders should miss");

        // Selection change rebuilds layout lines but reuses parsed Markdown.
        state
            .timeline_views
            .get_mut("agent-1")
            .unwrap()
            .selected_entry = Some(0);
        render(&mut state, 120, 40);
        let (next_hits, next_misses) = markdown_stats(&state);
        assert!(next_hits > hits, "unchanged markdown should hit cache");
        assert_eq!(next_misses, misses, "selection rebuild must not reparse");

        // Streaming/edit update reparses only the changed message.
        {
            let timeline = state.timelines.get_mut("agent-1").unwrap();
            timeline.entries[1].item = json!({
                "type": "assistant_message",
                "text": "## 更新\n\n新的**内容**"
            });
            timeline.revision = timeline.revision.wrapping_add(1);
        }
        let text = render_text(&mut state, 120, 40);
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("更新"), "{text}");
        assert!(!flat.contains("**内容**"), "{text}");
        let (_, updated_misses) = markdown_stats(&state);
        assert_eq!(
            updated_misses,
            next_misses + 1,
            "only changed message should parse again"
        );
    }

    #[test]
    fn bot_chat_markdown_uses_shared_renderer_and_cache() {
        use crate::bot::{BotExecution, BotStateKind, BotTurn, BotTurnMessage, BotView};
        use crate::state::{BotModal, BotPane};

        let mut state = sample_state();
        let modal = BotModal {
            host_id: "local".to_owned(),
            workspace_id: "wks_1".to_owned(),
            workspace_title: "bot-workspace".to_owned(),
            supported: true,
            loaded: true,
            view: BotPane::Chat,
            follow: true,
            bot: Some(BotView {
                workspace_id: "wks_1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    ..Default::default()
                },
                builtin_channel_id: "chan-1".to_owned(),
                state: BotStateKind::Active,
                permissions: None,
                wake_scope: None,
                created_at: "t".to_owned(),
            }),
            turns: vec![BotTurn {
                id: "t1".to_owned(),
                conversation_id: "conv-1".to_owned(),
                text: "**提问**".to_owned(),
                messages: vec![BotTurnMessage {
                    id: "m1".to_owned(),
                    text: "## 回复\n\n- `a`\n- **b**".to_owned(),
                    status: "completed".to_owned(),
                }],
                status: "completed".to_owned(),
                ..Default::default()
            }],
            history_loaded: true,
            ..Default::default()
        };
        state.bot_tabs.insert("wks_1".to_owned(), modal);
        state.select_bot_tab();
        let text = render_text(&mut state, 120, 36);
        let timeline = state.layout.timeline.expect("bot chat area");
        // Check rendered message body inside the conversation frame (excluding
        // the shared bottom border's `You: <raw last prompt>` summary).
        let body_lines: Vec<&str> = text
            .lines()
            .skip((timeline.y + 1) as usize)
            .take(timeline.height.saturating_sub(2) as usize)
            .collect();
        let body_flat: String = body_lines
            .join("\n")
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(body_flat.contains("提问"), "{text}");
        assert!(!body_flat.contains("**提问**"), "{text}");
        assert!(body_flat.contains("回复"), "{text}");
        assert!(!body_flat.contains("##回复"), "{text}");
        assert!(body_flat.contains("-a"), "{text}");
        assert!(body_flat.contains("-b"), "{text}");
        assert!(!body_flat.contains("**b**"), "{text}");
        assert!(!body_flat.contains("`a`"), "{text}");

        let stats = |state: &AppState| {
            let cache = &state.active_bot().unwrap().markdown_cache;
            (cache.hits(), cache.misses())
        };
        let (hits, misses) = stats(&state);
        render(&mut state, 120, 36);
        let (next_hits, next_misses) = stats(&state);
        assert!(next_hits > hits, "Bot Chat should reuse markdown cache");
        assert_eq!(next_misses, misses);
    }

    #[test]
    fn bot_chat_file_link_click_opens_file_tab() {
        use crate::bot::{BotExecution, BotStateKind, BotTurn, BotTurnMessage, BotView};
        use crate::state::{BotModal, BotPane};
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.server_capabilities = vec![crate::file_tab::FS_EXPLORER_METHOD.to_owned()];
        let modal = BotModal {
            host_id: "local".to_owned(),
            workspace_id: "wks_1".to_owned(),
            workspace_title: "bot-workspace".to_owned(),
            supported: true,
            loaded: true,
            view: BotPane::Chat,
            follow: true,
            bot: Some(BotView {
                workspace_id: "wks_1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    ..Default::default()
                },
                builtin_channel_id: "chan-1".to_owned(),
                state: BotStateKind::Active,
                permissions: None,
                wake_scope: None,
                created_at: "t".to_owned(),
            }),
            turns: vec![BotTurn {
                id: "t1".to_owned(),
                conversation_id: "conv-1".to_owned(),
                text: "问题".to_owned(),
                messages: vec![BotTurnMessage {
                    id: "m1".to_owned(),
                    text: "修改 [auth.rs](src/auth.rs:7)".to_owned(),
                    status: "completed".to_owned(),
                }],
                status: "completed".to_owned(),
                ..Default::default()
            }],
            history_loaded: true,
            ..Default::default()
        };
        state.bot_tabs.insert("wks_1".to_owned(), modal);
        state.select_bot_tab();
        render(&mut state, 120, 36);
        let (rect, _) = state
            .layout
            .file_links
            .iter()
            .find(|(_, target)| target.path == "src/auth.rs" && target.line == Some(7))
            .cloned()
            .expect("bot chat file link rect");

        let actions = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: rect.x + 1,
                row: rect.y,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Request { method, params }
                if method == crate::file_tab::FS_EXPLORER_METHOD
                    && params["path"] == "src/auth.rs"
        )));
        let tab_id = crate::state::file_tab_id("wks_1", "src/auth.rs");
        assert_eq!(state.selected_agent.as_deref(), Some(tab_id.as_str()));
        assert_eq!(
            state.file_tabs.get(&tab_id).unwrap().pending_jump_line,
            Some(7)
        );
    }

    fn cursor_cell(state: &mut AppState, width: u16, height: u16, area: Rect) -> (u16, u16) {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, state)).unwrap();
        let buffer = terminal.backend().buffer();
        let mut hits = Vec::new();
        for y in area.y..area.y.saturating_add(area.height) {
            for x in area.x..area.x.saturating_add(area.width) {
                let cell = &buffer[(x, y)];
                if cell.bg == Color::Cyan && cell.fg == Color::Black {
                    hits.push((x, y));
                }
            }
        }
        assert_eq!(hits.len(), 1, "expected one cursor cell, got {hits:?}");
        hits[0]
    }

    #[test]
    fn composer_cursor_position_updates_when_moving_left_right() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut state = sample_state();
        state.mode = InputMode::Insert;
        state.composer.set_text("abc");
        render(&mut state, 120, 36);
        let area = state.layout.composer.expect("composer rect");
        let end = cursor_cell(&mut state, 120, 36, area);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        );
        let left = cursor_cell(&mut state, 120, 36, area);
        assert_eq!(left.1, end.1);
        assert_eq!(left.0 + 1, end.0);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Right, KeyModifiers::NONE),
        );
        let right = cursor_cell(&mut state, 120, 36, area);
        assert_eq!(right, end);
    }

    #[test]
    fn bot_chat_and_memory_inputs_track_cursor_movement() {
        use crate::state::{BotModal, BotPane};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "bot".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                bot: Some(crate::bot::BotView::default()),
                ..Default::default()
            },
        );
        state.select_bot_tab();
        state.mode = InputMode::Insert;
        state.composer.set_text("abc");
        render(&mut state, 120, 36);
        let tab = state.layout.tab_bar.expect("tab bar");
        let area = Rect::new(0, tab.y + tab.height, 120, 36 - tab.y - tab.height - 1);
        let end = cursor_cell(&mut state, 120, 36, area);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        );
        let left = cursor_cell(&mut state, 120, 36, area);
        assert_eq!(left.1, end.1);
        assert_eq!(left.0 + 1, end.0);

        // Multi-line memory draft follows cursor across logical lines too.
        let mut draft = crate::ui::composer::Composer::default();
        draft.set_text("ab\ncd");
        if let Some(modal) = state.bot_tabs.get_mut("wks_1") {
            modal.view = BotPane::MemoryEdit;
            modal.memory_draft = draft;
        }
        let end = cursor_cell(&mut state, 120, 36, area);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        );
        let left = cursor_cell(&mut state, 120, 36, area);
        assert_eq!(left.1, end.1);
        assert_eq!(left.0 + 1, end.0);
    }

    #[test]
    fn modal_composer_inputs_track_cursor_movement() {
        use crate::state::{ModalFocus, NewAgentModal, RenameAgentModal};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut name = crate::ui::composer::Composer::default();
        name.set_text("abc");
        let mut state = sample_state();
        state.modal = Some(Modal::RenameAgent(RenameAgentModal {
            name,
            ..Default::default()
        }));
        render(&mut state, 120, 36);
        let area = state.layout.modal.as_ref().expect("modal").rect;
        let end = cursor_cell(&mut state, 120, 36, area);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        );
        let left = cursor_cell(&mut state, 120, 36, area);
        assert_eq!(left.1, end.1);
        assert_eq!(left.0 + 1, end.0);

        let mut prompt = crate::ui::composer::Composer::default();
        prompt.set_text("ab\ncd");
        let mut state = sample_state();
        state.modal = Some(Modal::NewAgent(NewAgentModal {
            focus: ModalFocus::Prompt,
            prompt,
            ..Default::default()
        }));
        render(&mut state, 120, 36);
        let area = state.layout.modal.as_ref().expect("modal").rect;
        let end = cursor_cell(&mut state, 120, 36, area);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        );
        let left = cursor_cell(&mut state, 120, 36, area);
        assert_eq!(left.1, end.1);
        assert_eq!(left.0 + 1, end.0);
    }

    #[test]
    fn command_center_keyboard_toggle_filter_scope_and_narrow_render() {
        use crate::state::CommandCenterScope;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.server_capabilities = vec![crate::command_center::DIRECTORY_SUGGESTIONS_METHOD.to_owned()];

        // Ctrl+K in Insert mode edits the Composer (kill to line end) instead of opening Command Center.
        state.mode = InputMode::Insert;
        state.composer.set_text_and_cursor("draft text", 5);
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(state.modal.is_none());
        assert_eq!(state.mode, InputMode::Insert);
        assert_eq!(state.composer.text(), "draft");
        state.composer.set_text("");
        // Normal Ctrl+K opens Command Center.
        state.mode = InputMode::Normal;
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(matches!(state.modal, Some(Modal::CommandCenter(_))));
        // Ctrl+K again closes it and preserves Insert mode.
        state.mode = InputMode::Insert;

        let text = render_text(&mut state, 110, 32);
        let squashed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(squashed.contains("搜索/命令面板"), "{text}");
        assert!(squashed.contains("[全部]"), "{text}");
        assert!(squashed.contains("动作"), "{text}");

        // Narrow terminal renders safely without panicking.
        let narrow = render_text(&mut state, 48, 16);
        let narrow_squashed: String = narrow.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(narrow_squashed.contains("搜索"), "{narrow}");

        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(state.modal.is_none());
        assert_eq!(state.mode, InputMode::Insert);

        // Normal `/` opens Command Center; Tab switches to Files scope; Backspace on empty returns to All.
        state.mode = InputMode::Normal;
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
        assert!(matches!(state.modal, Some(Modal::CommandCenter(_))));

        let actions = input::handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert!(matches!(
            state.modal,
            Some(Modal::CommandCenter(ref m)) if m.scope == CommandCenterScope::Files
        ));
        assert!(
            actions.iter().any(|a| matches!(
                a,
                crate::state::Action::Request { method, .. }
                    if method == crate::command_center::DIRECTORY_SUGGESTIONS_METHOD
            )),
            "expected immediate file search request on Files scope: {actions:?}"
        );
        let files_loading = render_text(&mut state, 100, 28);
        let files_squashed: String = files_loading
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert!(files_squashed.contains("搜索·文件"), "{files_loading}");

        // Backspace on empty query in Files scope returns to All.
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert!(matches!(
            state.modal,
            Some(Modal::CommandCenter(ref m)) if m.scope == CommandCenterScope::All
        ));

        // Alt+j moves selection down; Esc closes modal.
        let before = match &state.modal {
            Some(Modal::CommandCenter(m)) => m.selected_id.clone(),
            _ => None,
        };
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('j'), KeyModifiers::ALT));
        let after = match &state.modal {
            Some(Modal::CommandCenter(m)) => m.selected_id.clone(),
            _ => None,
        };
        assert_ne!(before, after);

        input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.modal.is_none());
    }

    #[test]
    fn command_center_sidebar_click_scope_click_row_click_and_outside_close() {
        use crate::state::CommandCenterScope;
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        render(&mut state, 120, 34);
        let search_btn = state.layout.sidebar_search.expect("sidebar search button");

        // Click sidebar Search menu button opens Command Center.
        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: search_btn.x,
                row: search_btn.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert!(matches!(state.modal, Some(Modal::CommandCenter(_))));

        render(&mut state, 120, 34);
        let modal_layout = state.layout.modal.clone().expect("modal layout");
        let scope_rect = modal_layout.command_center_scope.expect("scope badge rect");
        assert!(!modal_layout.command_center_rows.is_empty());

        // Hover over first row sets CommandCenterRow hover target.
        let (row_y, row_idx) = modal_layout.command_center_rows[0];
        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Moved,
                column: modal_layout.rect.x + 2,
                row: row_y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert_eq!(state.hover_target, Some(ClickKind::CommandCenterRow(row_idx)));

        // Click scope badge switches to Files scope (unsupported host shows hint).
        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: scope_rect.x,
                row: scope_rect.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert!(matches!(
            state.modal,
            Some(Modal::CommandCenter(ref m)) if m.scope == CommandCenterScope::Files
        ));
        let unsupported_text = render_text(&mut state, 120, 34);
        let unsupported_squashed: String = unsupported_text
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert!(
            unsupported_squashed.contains("当前主机不支持文件搜索"),
            "{unsupported_text}"
        );

        // Clicking outside modal closes it.
        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 0,
                row: 0,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert!(state.modal.is_none());
    }

    #[test]
    fn bot_chat_reuses_conversation_frame_focus_border_role_rules_and_bottom_hints() {
        use crate::bot::{
            BotConversation, BotExecution, BotNotification, BotStateKind, BotTurn, BotTurnMessage,
            BotView,
        };
        use crate::state::{BotModal, BotPane};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.focus = Focus::Timeline;
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
                    execution: BotExecution {
                        provider: "codex".to_owned(),
                        model: Some("gpt-5".to_owned()),
                        ..Default::default()
                    },
                    builtin_channel_id: "chan-1".to_owned(),
                    state: BotStateKind::Active,
                    ..Default::default()
                }),
                conversation: Some(BotConversation {
                    id: "conv-1".to_owned(),
                    channel_id: "chan-1".to_owned(),
                    ..Default::default()
                }),
                turns: vec![
                    BotTurn {
                        id: "t-wake".to_owned(),
                        conversation_id: "conv-1".to_owned(),
                        wake: vec![BotNotification {
                            id: "n1".to_owned(),
                            kind: "agent.done".to_owned(),
                            title: "Build finished".to_owned(),
                            summary: Some("All green".to_owned()),
                        }],
                        status: "completed".to_owned(),
                        ..Default::default()
                    },
                    BotTurn {
                        id: "t-user".to_owned(),
                        conversation_id: "conv-1".to_owned(),
                        text: "检查构建状态".to_owned(),
                        messages: vec![BotTurnMessage {
                            id: "m1".to_owned(),
                            text: "构建已通过".to_owned(),
                            status: "completed".to_owned(),
                        }],
                        status: "completed".to_owned(),
                        ..Default::default()
                    },
                ],
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();

        let draw_buf = |state: &mut AppState| -> ratatui::buffer::Buffer {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            terminal.backend().buffer().clone()
        };

        let buf_focused = draw_buf(&mut state);
        let timeline = state.layout.timeline.expect("bot chat area");
        assert_eq!(buf_focused[(timeline.x, timeline.y)].fg, Color::Cyan);
        let text: String = (0..36)
            .map(|y| {
                (0..120)
                    .map(|x| buf_focused[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        // Shared role headers with horizontal rules, plus Bot-specific wake event.
        assert!(text.contains("You ──"), "missing shared You rule:\n{text}");
        assert!(text.contains("Bot ──"), "missing shared Bot rule:\n{text}");
        assert!(flat.contains("事件") && flat.contains("Buildfinished"), "{text}");
        // Shared bottom trailing hint shows latest user prompt when idle.
        let footer: String = (timeline.x..timeline.x + timeline.width)
            .map(|x| buf_focused[(x, timeline.y + timeline.height - 1)].symbol())
            .collect();
        let footer_flat: String = footer.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(
            footer_flat.contains("You:检查构建状态"),
            "missing latest prompt hint: {footer}"
        );

        // Unfocused border turns DarkGray just like ordinary Agent timeline.
        state.focus = Focus::Sidebar;
        let buf_unfocused = draw_buf(&mut state);
        assert_eq!(buf_unfocused[(timeline.x, timeline.y)].fg, Color::DarkGray);

        // Pending Bot turn displays the shared working spinner on bottom border.
        if let Some(modal) = state.active_bot_mut() {
            modal.turns[1].status = "running".to_owned();
        }
        let buf_running = draw_buf(&mut state);
        let footer_running: String = (timeline.x..timeline.x + timeline.width)
            .map(|x| buf_running[(x, timeline.y + timeline.height - 1)].symbol())
            .collect();
        let footer_running_flat: String = footer_running
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(
            footer_running_flat.contains("正在工作…"),
            "missing running spinner on bot footer: {footer_running}"
        );
    }

    #[test]
    fn bot_chat_top_right_settings_button_renders_hovers_and_opens_settings() {
        use crate::bot::{
            BOT_CHANNEL_LIST_METHOD, BOT_MEMORY_GET_METHOD, BotConversation, BotExecution,
            BotStateKind, BotView,
        };
        use crate::state::{Action, BotModal, BotPane};
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.server_capabilities.extend([
            BOT_CHANNEL_LIST_METHOD.to_owned(),
            BOT_MEMORY_GET_METHOD.to_owned(),
        ]);
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
                    execution: BotExecution {
                        provider: "codex".to_owned(),
                        model: Some("gpt-5".to_owned()),
                        ..Default::default()
                    },
                    builtin_channel_id: "chan-1".to_owned(),
                    state: BotStateKind::Active,
                    ..Default::default()
                }),
                conversation: Some(BotConversation {
                    id: "conv-1".to_owned(),
                    channel_id: "chan-1".to_owned(),
                    ..Default::default()
                }),
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();

        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let timeline = state.layout.timeline.expect("bot chat area");
        let btn_rect = state
            .layout
            .bot_settings_button
            .expect("top-right settings button rect");
        assert_eq!(btn_rect.y, timeline.y);
        assert_eq!(btn_rect.x + btn_rect.width, timeline.x + timeline.width - 1);
        let rendered_btn: String = (btn_rect.x..btn_rect.x + btn_rect.width)
            .map(|x| terminal.backend().buffer()[(x, btn_rect.y)].symbol())
            .collect();
        let rendered_btn_flat: String = rendered_btn
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert_eq!(rendered_btn_flat, "[设置]", "button rect mismatch: {rendered_btn:?}");

        // Hover highlights the settings button with HOVER_BG.
        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Moved,
                column: btn_rect.x + 1,
                row: btn_rect.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert_eq!(state.hover_target, Some(ClickKind::BotSettingsButton));
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        assert_eq!(
            terminal.backend().buffer()[(btn_rect.x + 1, btn_rect.y)].bg,
            HOVER_BG
        );

        // Clicking the button (even from Insert mode) exits Insert and opens
        // BotPane::Settings through the shared `open_bot_settings` action.
        state.mode = InputMode::Insert;
        let actions = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: btn_rect.x + 1,
                row: btn_rect.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(
            state.active_bot().map(|modal| modal.view),
            Some(BotPane::Settings)
        );
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::Request { method, .. } | Action::RequestTo { method, .. }
                    if method == BOT_CHANNEL_LIST_METHOD
            )),
            "expected shared open_bot_settings channel request: {actions:?}"
        );
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::Request { method, .. } | Action::RequestTo { method, .. }
                    if method == BOT_MEMORY_GET_METHOD
            )),
            "expected shared open_bot_settings memory request: {actions:?}"
        );

        // Subviews (Settings / Setup / MemoryEdit) must not render or expose the button.
        for subview in [BotPane::Settings, BotPane::Setup, BotPane::MemoryEdit] {
            if let Some(modal) = state.active_bot_mut() {
                modal.view = subview;
            }
            render(&mut state, 120, 36);
            assert!(
                state.layout.bot_settings_button.is_none(),
                "settings button must not appear in {subview:?}"
            );
        }
    }

    #[test]
    fn bot_settings_button_hidden_for_ordinary_agent_unsupported_host_and_narrow_width_safe() {
        use crate::bot::{BotExecution, BotStateKind, BotView};
        use crate::state::{BotModal, BotPane};

        // Ordinary Agent Tab must not show the Bot settings button.
        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        let text = render_text(&mut state, 120, 36);
        assert!(state.layout.bot_settings_button.is_none());
        assert!(!text.contains("[设置]"));

        // Unsupported host in Bot Chat must not show the button.
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "very-long-workspace-name-for-narrow-test".to_owned(),
                supported: false,
                loaded: true,
                view: BotPane::Chat,
                ..Default::default()
            },
        );
        state.select_bot_tab();
        render(&mut state, 120, 36);
        assert!(state.layout.bot_settings_button.is_none());

        // Supported Bot on a narrow terminal truncates the title without overlapping `[设置]`.
        if let Some(modal) = state.active_bot_mut() {
            modal.supported = true;
            modal.bot = Some(BotView {
                workspace_id: "wks_1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5".to_owned()),
                    ..Default::default()
                },
                builtin_channel_id: "chan-1".to_owned(),
                state: BotStateKind::Active,
                ..Default::default()
            });
        }
        let backend = TestBackend::new(56, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let btn_rect = state
            .layout
            .bot_settings_button
            .expect("settings button still fits on narrow terminal");
        let rendered_btn: String = (btn_rect.x..btn_rect.x + btn_rect.width)
            .map(|x| terminal.backend().buffer()[(x, btn_rect.y)].symbol())
            .collect();
        let rendered_btn_flat: String = rendered_btn
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert_eq!(rendered_btn_flat, "[设置]");
    }

    #[test]
    fn history_and_schedules_render_in_left_sidebar_at_120x36_and_80x24_without_covering_right_pane() {
        use chrono::Local;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn key(code: KeyCode) -> KeyEvent {
            KeyEvent::new(code, KeyModifiers::NONE)
        }
        fn draw_buffer(state: &mut AppState, width: u16, height: u16) -> ratatui::buffer::Buffer {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            terminal.backend().buffer().clone()
        }
        fn buffer_text(buffer: &ratatui::buffer::Buffer, width: u16, height: u16) -> String {
            let mut out = String::new();
            for y in 0..height {
                for x in 0..width {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        }

        let mut state = schedule_ui_state();
        state.server_capabilities.push("agent.history.get.request".to_owned());
        state.host_capabilities.insert(
            crate::client::LOCAL_HOST_ID.to_owned(),
            state.server_capabilities.clone(),
        );

        // Open History via top menu: replaces left sidebar, right pane remains visible.
        render(&mut state, 120, 36);
        let history_btn = state.layout.sidebar_history.expect("history button");
        input::handle_mouse(&mut state, click(history_btn.x + 1, history_btn.y));
        assert!(state.is_history_open());
        assert!(state.modal.is_none());
        state.on_rpc_result(
            "agent.history.get.request",
            json!({
                "entries": [{
                    "agent": {
                        "id": "agent-1",
                        "provider": "codex",
                        "status": "idle",
                        "title": "Left History Item",
                        "cwd": "/tmp/ait",
                        "workspaceId": "wks_1",
                        "updatedAt": Local::now().to_rfc3339()
                    },
                    "project": {"projectKey": "/tmp/ait", "projectName": "ait", "workspaceName": "ait", "checkout": {"cwd": "/tmp/ait"}}
                }],
                "pageInfo": {"hasMore": false, "nextCursor": null}
            }),
        );

        for (w, h) in [(120u16, 36u16), (80u16, 24u16)] {
            state.hover_pos = None;
            state.hover_target = None;
            let buf = draw_buffer(&mut state, w, h);
            let text = buffer_text(&buf, w, h);
            let flat = squash_ui(&text);
            assert!(flat.contains("Composer"), "right composer missing at {w}x{h}:\n{text}");
            let sidebar = state.layout.sidebar.expect("sidebar rect");
            let timeline = state.layout.timeline.expect("timeline rect");
            assert!(sidebar.x + sidebar.width <= timeline.x, "sidebar overlaps timeline at {w}x{h}");
            // Active menu button ("历史") is highlighted with Cyan bg.
            let h_btn = state.layout.sidebar_history.expect("history btn");
            assert_eq!(buf[(h_btn.x, h_btn.y)].bg, Color::Cyan);
        }

        // Switch directly from History to Schedules: mutually exclusive.
        let schedules_btn = state.layout.sidebar_schedules.expect("schedules btn");
        input::handle_mouse(&mut state, click(schedules_btn.x + 1, schedules_btn.y));
        assert!(state.is_schedules_open());
        assert!(!state.is_history_open());
        assert!(state.modal.is_none());
        state.on_rpc_result(
            crate::schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [schedule_ui_json("s1", json!({"name": "每日汇总"}))], "error": null}),
        );

        for (w, h) in [(120u16, 36u16), (80u16, 24u16)] {
            state.hover_pos = None;
            state.hover_target = None;
            let buf = draw_buffer(&mut state, w, h);
            let text = buffer_text(&buf, w, h);
            let flat = squash_ui(&text);
            let expected_name = if w >= 100 { "每日汇总" } else { "每日汇" };
            assert!(flat.contains(expected_name), "schedule missing at {w}x{h}:\n{text}");
            assert!(text.contains("[active]"), "schedule badge missing at {w}x{h}:\n{text}");
            assert!(flat.contains("Composer"), "composer missing at {w}x{h}:\n{text}");
            let s_btn = state.layout.sidebar_schedules.expect("schedules btn");
            assert_eq!(buf[(s_btn.x, s_btn.y)].bg, Color::Cyan);
            let sidebar = state.layout.sidebar.expect("sidebar rect");
            let timeline = state.layout.timeline.expect("timeline rect");
            assert!(sidebar.x + sidebar.width <= timeline.x);
        }

        // Entering Schedule Form widens sidebar moderately without becoming fullscreen.
        input::handle_key(&mut state, key(KeyCode::Char('n')));
        assert!(matches!(
            state.schedules_panel.as_deref(),
            Some(modal) if modal.view == crate::state::SchedulesView::Form
        ));
        for (w, h) in [(120u16, 36u16), (80u16, 24u16)] {
            let buf = draw_buffer(&mut state, w, h);
            let text = buffer_text(&buf, w, h);
            assert!(squash_ui(&text).contains("Composer"), "composer covered in form at {w}x{h}:\n{text}");
            let sidebar = state.layout.sidebar.expect("sidebar rect");
            let timeline = state.layout.timeline.expect("timeline rect");
            assert!(sidebar.x + sidebar.width <= timeline.x);
            assert!(timeline.width >= 20);
        }

        // Esc exits form -> list, second Esc restores Workspaces sidebar.
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(state.is_schedules_open());
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(!state.is_schedules_open());
        assert_eq!(state.active_sidebar_panel(), crate::state::SidebarPanelKind::Workspaces);
    }

    #[test]
    fn left_sidebar_history_and_schedules_support_click_hover_and_independent_scroll() {
        use chrono::{Duration, Local};
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind, KeyModifiers};

        fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = schedule_ui_state();
        state.server_capabilities.push("agent.history.get.request".to_owned());
        state.host_capabilities.insert(
            crate::client::LOCAL_HOST_ID.to_owned(),
            state.server_capabilities.clone(),
        );

        // History scroll & click row -> opens in right pane and focuses Timeline.
        state.open_history_modal();
        let now = Local::now();
        state.on_rpc_result(
            "agent.history.get.request",
            json!({
                "entries": [
                    {
                        "agent": {"id": "agent-1", "provider": "codex", "status": "idle", "title": "First", "cwd": "/tmp/ait", "workspaceId": "wks_1", "updatedAt": now.to_rfc3339()},
                        "project": {"projectKey": "/tmp/ait", "projectName": "ait", "workspaceName": "ait", "checkout": {"cwd": "/tmp/ait"}}
                    },
                    {
                        "agent": {"id": "agent-2", "provider": "codex", "status": "idle", "title": "Second", "cwd": "/tmp/ait", "workspaceId": "wks_1", "updatedAt": (now - Duration::hours(1)).to_rfc3339()},
                        "project": {"projectKey": "/tmp/ait", "projectName": "ait", "workspaceName": "ait", "checkout": {"cwd": "/tmp/ait"}}
                    }
                ],
                "pageInfo": {"hasMore": false, "nextCursor": null}
            }),
        );
        render(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::ScrollDown, sidebar.x + 2, sidebar.y + 4),
        );
        assert_eq!(state.history_panel.as_deref().unwrap().selected, 1);

        let second_row_y = state
            .layout
            .sidebar_history_rows
            .iter()
            .find(|(_, idx)| *idx == 1)
            .map(|(y, _)| *y)
            .expect("second history row");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, sidebar.x + 2, second_row_y),
        );
        assert_eq!(state.hover_target, Some(ClickKind::HistoryRow(1)));
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), sidebar.x + 2, second_row_y),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("agent-2"));
        assert_eq!(state.focus, Focus::Timeline);
        assert!(state.is_history_open());

        // Clicking Composer on the right enters Insert mode while left History stays visible.
        let composer = state.layout.composer.expect("composer rect");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), composer.x + 2, composer.y + 1),
        );
        assert_eq!(state.mode, InputMode::Insert);
        assert!(state.is_history_open());

        // Switch to Schedules: hover & click a schedule row opens Detail; click run opens agent.
        state.open_schedules_modal();
        state.on_rpc_result(
            crate::schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [
                schedule_ui_json("s1", json!({"name": "计划A"})),
                schedule_ui_json("s2", json!({"name": "计划B"}))
            ], "error": null}),
        );
        render(&mut state, 120, 36);
        let sched_row_y = state
            .layout
            .sidebar_schedule_rows
            .iter()
            .find(|(_, idx)| *idx == 1)
            .map(|(y, _)| *y)
            .expect("second schedule row");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, sidebar.x + 2, sched_row_y),
        );
        assert_eq!(state.hover_target, Some(ClickKind::ScheduleRow(1)));
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), sidebar.x + 2, sched_row_y),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Request { method, .. }
                if method == crate::schedules::SCHEDULE_INSPECT_METHOD
        )));
        assert_eq!(
            state.schedules_panel.as_deref().unwrap().view,
            crate::state::SchedulesView::Detail
        );

        state.on_rpc_result(
            crate::schedules::SCHEDULE_INSPECT_METHOD,
            json!({
                "schedule": schedule_ui_json("s2", json!({
                    "name": "计划B",
                    "runs": [{
                        "id": "r1",
                        "scheduledFor": "2026-12-19T10:00:00Z",
                        "startedAt": "2026-12-19T10:00:00Z",
                        "endedAt": "2026-12-19T10:00:05Z",
                        "status": "succeeded",
                        "agentId": "agent-1",
                        "output": "ok",
                        "error": null
                    }]
                })),
                "error": null
            }),
        );
        render(&mut state, 120, 36);
        let run_y = state
            .layout
            .sidebar_schedule_run_rows
            .first()
            .map(|(y, _)| *y)
            .expect("schedule run row");
        let detail_sidebar = state.layout.sidebar.expect("detail sidebar rect");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, detail_sidebar.x + 2, run_y),
        );
        assert_eq!(state.hover_target, Some(ClickKind::ScheduleRunRow(0)));
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), detail_sidebar.x + 2, run_y),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("agent-1"));
        assert_eq!(state.focus, Focus::Timeline);
    }

    #[test]
    fn help_and_online_modal_page_keys_scroll_and_clamp_after_render() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        fn frame_text(state: &mut AppState, width: u16, height: u16) -> String {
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
        fn squash(text: &str) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);

        let mut state = sample_state();
        state.modal = Some(Modal::Help);
        let top_raw = frame_text(&mut state, 80, 24);
        assert!(top_raw.contains("1-19/"), "{top_raw}");
        let top = squash(&top_raw);
        assert!(!top.contains(&squash("点击底栏用度角标")), "{top}");
        let mut scrolled = String::new();
        for _ in 0..30 {
            input::handle_key(&mut state, key(KeyCode::PageDown));
            scrolled = squash(&frame_text(&mut state, 80, 24));
            if scrolled.contains(&squash("点击底栏用度角标")) {
                break;
            }
        }
        assert!(
            scrolled.contains(&squash("点击底栏用度角标")),
            "help PageDown should reveal lower entries: {scrolled}"
        );
        // Repeated PageDown clamps at the end instead of scrolling past it.
        for _ in 0..40 {
            input::handle_key(&mut state, key(KeyCode::PageDown));
        }
        let _ = frame_text(&mut state, 80, 24);
        let end_scroll = state.help_scroll;
        input::handle_key(&mut state, key(KeyCode::PageDown));
        let _ = frame_text(&mut state, 80, 24);
        assert_eq!(state.help_scroll, end_scroll);
        input::handle_key(&mut state, key(KeyCode::PageUp));
        assert!(state.help_scroll < end_scroll);
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(state.modal.is_none());
        assert_eq!(state.help_scroll, 0);
        assert_eq!(state.help_page_rows, 0);

        // Online modal: long logged-in host list scrolls and clamps at the end.
        state.apply_online_snapshot(crate::online::Snapshot {
            phase: crate::online::Phase::Online,
            name: "User".to_owned(),
            hosts: (0..30)
                .map(|index| crate::online::Host {
                    host_id: format!("node-{index:02}"),
                    name: format!("host-{index:02}"),
                    node_id: Some(format!("node-{index:02}")),
                    server_id: Some(format!("server-{index:02}")),
                    instance_id: Some(format!("instance-{index:02}")),
                    state: "online".to_owned(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
        state.modal = Some(Modal::Online(Default::default()));
        let top = squash(&frame_text(&mut state, 100, 20));
        assert!(!top.contains(&squash("host-29")), "{top}");
        input::handle_key(&mut state, key(KeyCode::PageDown));
        let scrolled = squash(&frame_text(&mut state, 100, 20));
        assert_ne!(scrolled, top, "online PageDown should scroll the host list");
        for _ in 0..5 {
            input::handle_key(&mut state, key(KeyCode::PageDown));
        }
        let bottom = squash(&frame_text(&mut state, 100, 20));
        assert!(bottom.contains(&squash("host-29")), "{bottom}");
        for _ in 0..10 {
            input::handle_key(&mut state, key(KeyCode::PageDown));
        }
        let _ = frame_text(&mut state, 100, 20);
        let end_scroll = match &state.modal {
            Some(Modal::Online(modal)) => modal.scroll,
            _ => panic!("online modal"),
        };
        input::handle_key(&mut state, key(KeyCode::PageDown));
        let _ = frame_text(&mut state, 100, 20);
        let after = match &state.modal {
            Some(Modal::Online(modal)) => modal.scroll,
            _ => panic!("online modal"),
        };
        assert_eq!(after, end_scroll);
    }

    #[test]
    fn bot_settings_renders_launchable_agents_empty_unsupported_populated_and_scrolls() {
        use crate::bot::{
            BOT_AGENT_CONFIGS_FEATURE, BOT_CORE_CAPABILITIES, BOT_PERMISSIONS_UPDATE_METHOD,
            BotAgentConfig, BotAgentFeatureValue, BotExecution, BotPermissions, BotStateKind,
            BotView,
        };
        use crate::state::{BotModal, BotPane};
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        use std::collections::BTreeMap;

        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        let make_state =
            |supports_feature: bool, supports_update: bool, permissions: BotPermissions| {
                let mut state = AppState::new("ws://local".to_owned());
                state.workspaces.push(Workspace {
                    id: "ws-1".to_owned(),
                    name: "alpha".to_owned(),
                    workspace_directory: "/tmp/alpha".to_owned(),
                    ..Default::default()
                });
                state.selected_workspace = Some("ws-1".to_owned());
                state.server_capabilities = BOT_CORE_CAPABILITIES
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect();
                if supports_update {
                    state
                        .server_capabilities
                        .push(BOT_PERMISSIONS_UPDATE_METHOD.to_owned());
                }
                if supports_feature {
                    state
                        .server_features
                        .push(BOT_AGENT_CONFIGS_FEATURE.to_owned());
                }
                let modal = BotModal {
                    host_id: "local".to_owned(),
                    workspace_id: "ws-1".to_owned(),
                    workspace_title: "alpha".to_owned(),
                    supported: true,
                    loaded: true,
                    view: BotPane::Settings,
                    bot: Some(BotView {
                        workspace_id: "ws-1".to_owned(),
                        execution: BotExecution {
                            provider: "codex".to_owned(),
                            model: Some("gpt-5".to_owned()),
                            ..Default::default()
                        },
                        builtin_channel_id: "ch-1".to_owned(),
                        state: BotStateKind::Active,
                        permissions: Some(permissions),
                        wake_scope: Some("own".to_owned()),
                        created_at: "t".to_owned(),
                    }),
                    ..Default::default()
                };
                state.bot_tabs.insert("ws-1".to_owned(), modal);
                state.sync_synthetic_agents();
                state.selected_agent = Some(crate::state::bot_tab_id("ws-1"));
                state
            };

        // 1. Unsupported host shows upgrade hint and no add button.
        let mut unsupported = make_state(
            false,
            false,
            BotPermissions {
                groups: vec!["observe".to_owned()],
                manage_scope: None,
                modes: Vec::new(),
                has_agent_configs: false,
                agent_configs: None,
            },
        );
        let text = render_text(&mut unsupported, 120, 36);
        let compact = text.replace(' ', "");
        assert!(compact.contains("Bot可启动的Agent"));
        assert!(compact.contains("请升级Host后逐项配置Agent。"));
        assert!(unsupported.layout.bot_agent_config_add.is_none());

        // 2. Empty supported list shows empty guidance and clickable add button.
        let mut empty = make_state(
            true,
            true,
            BotPermissions {
                groups: vec!["observe".to_owned(), "create_agents".to_owned()],
                manage_scope: Some("bot".to_owned()),
                modes: Vec::new(),
                has_agent_configs: true,
                agent_configs: Some(Vec::new()),
            },
        );
        let text = render_text(&mut empty, 120, 36);
        assert!(
            text.replace(' ', "")
                .contains("列表为空，Bot不能启动Agent。")
        );
        let add_rect = empty.layout.bot_agent_config_add.expect("add button rect");
        let actions = input::handle_mouse(
            &mut empty,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                add_rect.x + 2,
                add_rect.y,
            ),
        );
        assert_eq!(empty.active_bot().unwrap().view, BotPane::AgentConfigEdit);
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Request { method, .. } if method == "provider.available.list.request"
        )));

        // 3. Populated long list renders entries, supports click edit/remove, and scrolls.
        let configs: Vec<BotAgentConfig> = (0..8)
            .map(|i| {
                let mut features = BTreeMap::new();
                features.insert(
                    "fast_mode".to_owned(),
                    BotAgentFeatureValue::Bool(i % 2 == 0),
                );
                BotAgentConfig {
                    provider: "codex".to_owned(),
                    model: format!("gpt-5-long-model-name-{i}"),
                    mode_id: "auto".to_owned(),
                    thinking_option_id: Some("high".to_owned()),
                    feature_values: features,
                }
            })
            .collect();
        let mut populated = make_state(
            true,
            true,
            BotPermissions {
                groups: vec!["observe".to_owned(), "create_agents".to_owned()],
                manage_scope: Some("bot".to_owned()),
                modes: Vec::new(),
                has_agent_configs: true,
                agent_configs: Some(configs),
            },
        );
        let text = render_text(&mut populated, 100, 26);
        assert!(text.contains("codex / gpt-5-long-model-name-0"));
        assert!(text.contains("auto · high · fast_mode = true"));
        let edit_btn = populated
            .layout
            .bot_agent_config_edit_btns
            .first()
            .map(|(rect, _)| *rect)
            .expect("edit button rect");
        let remove_btn = populated
            .layout
            .bot_agent_config_remove_btns
            .first()
            .map(|(rect, _)| *rect)
            .expect("remove button rect");

        // Scroll down on compact viewport.
        populated.bot_scroll(10);
        let scrolled = render_text(&mut populated, 100, 26);
        assert!(scrolled.contains("gpt-5-long-model-name-7"));

        // Reset scroll and click edit button.
        populated.bot_scroll_home();
        render(&mut populated, 100, 26);
        let _ = input::handle_mouse(
            &mut populated,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                edit_btn.x + 1,
                edit_btn.y,
            ),
        );
        assert_eq!(
            populated.active_bot().unwrap().view,
            BotPane::AgentConfigEdit
        );
        assert_eq!(
            populated
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .edit_index,
            Some(0)
        );
        // Esc returns to Settings, then click remove triggers permissions update.
        input::handle_key(
            &mut populated,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );
        assert_eq!(populated.active_bot().unwrap().view, BotPane::Settings);
        render(&mut populated, 100, 26);
        let actions = input::handle_mouse(
            &mut populated,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                remove_btn.x + 1,
                remove_btn.y,
            ),
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Request { method, params }
                if method == BOT_PERMISSIONS_UPDATE_METHOD
                    && params["permissions"]["modes"] == serde_json::json!({})
                    && params["permissions"]["agentConfigs"].as_array().unwrap().len() == 7
        )));
    }

    #[test]
    fn bot_agent_config_editor_renders_search_and_supports_mouse_selection() {
        use crate::bot::{
            BOT_AGENT_CONFIGS_FEATURE, BOT_CORE_CAPABILITIES, BOT_PERMISSIONS_UPDATE_METHOD,
            BotExecution, BotPermissions, BotStateKind, BotView, PROVIDER_FEATURES_LIST_METHOD,
            PROVIDER_MODES_LIST_METHOD,
        };
        use crate::client::protocol::{
            ModelInfo, ProviderInfo, ProviderModeInfo, SelectOption, Workspace,
        };
        use crate::state::{
            BotAgentConfigEditor, BotAgentConfigField, BotModal, BotPane, bot_tab_id,
        };
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        let mut state = AppState::new("ws://local".to_owned());
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            name: "alpha".to_owned(),
            workspace_directory: "/tmp/alpha".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("ws-1".to_owned());
        state.server_capabilities = BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect();
        state
            .server_capabilities
            .push(BOT_PERMISSIONS_UPDATE_METHOD.to_owned());
        state
            .server_capabilities
            .push(PROVIDER_MODES_LIST_METHOD.to_owned());
        state
            .server_capabilities
            .push(PROVIDER_FEATURES_LIST_METHOD.to_owned());
        state
            .server_features
            .push(BOT_AGENT_CONFIGS_FEATURE.to_owned());

        let providers = vec![
            ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            },
            ProviderInfo {
                provider: "opencode".to_owned(),
                available: true,
                error: None,
            },
        ];
        let codex_models = vec![
            ModelInfo {
                id: "gpt-5.4".to_owned(),
                label: "GPT-5.4".to_owned(),
                thinking_options: vec![SelectOption {
                    id: "high".to_owned(),
                    label: "High".to_owned(),
                }],
            },
            ModelInfo {
                id: "gpt-4o".to_owned(),
                label: "GPT-4o".to_owned(),
                thinking_options: vec![],
            },
        ];
        let opencode_models = vec![ModelInfo {
            id: "claude-x".to_owned(),
            label: "Claude X".to_owned(),
            thinking_options: vec![],
        }];
        let modes = vec![ProviderModeInfo {
            id: "auto".to_owned(),
            label: "Auto".to_owned(),
            description: None,
        }];
        let key = state.bot_catalog_cache_key(crate::client::LOCAL_HOST_ID);
        state
            .bot_catalog_cache
            .providers
            .insert(key.clone(), providers.clone());
        state
            .bot_catalog_cache
            .models
            .entry(key.clone())
            .or_default()
            .insert("codex".to_owned(), codex_models.clone());
        state
            .bot_catalog_cache
            .models
            .entry(key.clone())
            .or_default()
            .insert("opencode".to_owned(), opencode_models.clone());
        state
            .bot_catalog_cache
            .modes
            .entry(key.clone())
            .or_default()
            .insert("codex".to_owned(), modes.clone());
        state
            .bot_catalog_cache
            .modes
            .entry(key)
            .or_default()
            .insert("opencode".to_owned(), modes.clone());

        let mut editor = BotAgentConfigEditor::for_add();
        editor.providers = providers;
        editor.providers_loading = false;
        editor.desired_provider = "codex".to_owned();
        editor.models = codex_models;
        editor.desired_model = "gpt-5.4".to_owned();
        editor.models_loading = false;
        editor.modes = modes;
        editor.desired_mode_id = "auto".to_owned();
        editor.modes_loading = false;
        editor.features_loaded = true;
        editor.field = BotAgentConfigField::Provider;

        let modal = BotModal {
            host_id: "local".to_owned(),
            workspace_id: "ws-1".to_owned(),
            workspace_title: "alpha".to_owned(),
            supported: true,
            loaded: true,
            view: BotPane::AgentConfigEdit,
            bot: Some(BotView {
                workspace_id: "ws-1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5.4".to_owned()),
                    ..Default::default()
                },
                builtin_channel_id: "ch-1".to_owned(),
                state: BotStateKind::Active,
                permissions: Some(BotPermissions {
                    groups: vec!["observe".to_owned(), "create_agents".to_owned()],
                    manage_scope: Some("bot".to_owned()),
                    modes: Vec::new(),
                    has_agent_configs: true,
                    agent_configs: Some(Vec::new()),
                }),
                wake_scope: Some("own".to_owned()),
                created_at: "t".to_owned(),
            }),
            agent_config_editor: Some(editor),
            ..Default::default()
        };
        state.bot_tabs.insert("ws-1".to_owned(), modal);
        state.sync_synthetic_agents();
        state.selected_agent = Some(bot_tab_id("ws-1"));

        let text = render_text(&mut state, 120, 36);
        assert!(
            text.replace(' ', "").contains("搜索模型"),
            "search row missing:\n{text}"
        );
        let search_area = state
            .layout
            .bot_agent_config_search_area
            .expect("search click target");
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                search_area.x + 2,
                search_area.y,
            ),
        );
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .field,
            BotAgentConfigField::Search
        );

        // Search results render across providers; no-match renders an empty hint.
        state.bot_agent_config_search_paste("claude");
        let text = render_text(&mut state, 120, 36);
        assert!(text.contains("Claude X"), "search match missing:\n{text}");
        assert!(text.contains("[opencode]"), "provider label missing:\n{text}");
        assert_eq!(state.layout.bot_agent_config_search_rows.len(), 1);
        state.bot_agent_config_search_clear();
        state.bot_agent_config_search_paste("no-such-model");
        let text = render_text(&mut state, 120, 36);
        assert!(
            text.replace(' ', "").contains("无匹配模型"),
            "empty search state missing:\n{text}"
        );

        // Clicking a search result applies provider/model from cache.
        state.bot_agent_config_search_clear();
        state.bot_agent_config_search_paste("claude");
        let _ = render_text(&mut state, 120, 36);
        let row = state.layout.bot_agent_config_search_rows[0].0;
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), row.x + 1, row.y),
        );
        assert!(
            !actions.iter().any(|action| matches!(
                action,
                crate::state::Action::Request { method, .. }
                    if method == "provider.models.list.request"
                        || method == PROVIDER_MODES_LIST_METHOD
            )),
            "cached search selection must not refetch catalogs: {actions:?}"
        );
        let editor = state
            .active_bot()
            .unwrap()
            .agent_config_editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.desired_provider, "opencode");
        assert_eq!(editor.desired_model, "claude-x");
        assert!(editor.search_filter.is_empty());

        // Clicking provider/model rows selects from cache.
        let _ = render_text(&mut state, 120, 36);
        let provider_row = state.layout.bot_agent_config_provider_rows[0].0;
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                provider_row.x + 1,
                provider_row.y,
            ),
        );
        let editor = state
            .active_bot()
            .unwrap()
            .agent_config_editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.desired_provider, "codex");
        assert_eq!(editor.models.len(), 2);

        let _ = render_text(&mut state, 120, 36);
        assert_eq!(state.layout.bot_agent_config_model_rows.len(), 2);
        let model_row = state.layout.bot_agent_config_model_rows[1].0;
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                model_row.x + 1,
                model_row.y,
            ),
        );
        let editor = state
            .active_bot()
            .unwrap()
            .agent_config_editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.field, BotAgentConfigField::Model);
        assert_eq!(editor.model_idx, 1);
        assert_eq!(editor.desired_model, "gpt-4o");
    }

    #[test]
    fn bot_self_model_editor_renders_search_and_supports_mouse_selection() {
        use crate::bot::{
            BOT_CORE_CAPABILITIES, BotExecution, BotStateKind, BotView,
        };
        use crate::client::protocol::{ModelInfo, ProviderInfo, Workspace};
        use crate::state::{BotEditor, BotEditorField, BotModal, BotPane, bot_tab_id};
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        let mut state = AppState::new("ws://local".to_owned());
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            name: "alpha".to_owned(),
            workspace_directory: "/tmp/alpha".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("ws-1".to_owned());
        state.server_capabilities = BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect();

        let providers = vec![
            ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            },
            ProviderInfo {
                provider: "opencode".to_owned(),
                available: true,
                error: None,
            },
        ];
        let codex_models = vec![
            ModelInfo {
                id: "gpt-5.4".to_owned(),
                label: "GPT-5.4".to_owned(),
                thinking_options: vec![],
            },
            ModelInfo {
                id: "gpt-4o".to_owned(),
                label: "GPT-4o".to_owned(),
                thinking_options: vec![],
            },
        ];
        let opencode_models = vec![ModelInfo {
            id: "claude-x".to_owned(),
            label: "Claude X".to_owned(),
            thinking_options: vec![],
        }];
        let key = state.bot_catalog_cache_key(crate::client::LOCAL_HOST_ID);
        state
            .bot_catalog_cache
            .providers
            .insert(key.clone(), providers.clone());
        {
            let models = state.bot_catalog_cache.models.entry(key).or_default();
            models.insert("codex".to_owned(), codex_models.clone());
            models.insert("opencode".to_owned(), opencode_models.clone());
        }

        let editor = BotEditor {
            editing: true,
            providers,
            provider_idx: 0,
            desired_provider: "codex".to_owned(),
            desired_model: "gpt-5.4".to_owned(),
            models: codex_models,
            field: BotEditorField::Provider,
            ..Default::default()
        };
        let modal = BotModal {
            host_id: "local".to_owned(),
            workspace_id: "ws-1".to_owned(),
            workspace_title: "alpha".to_owned(),
            supported: true,
            loaded: true,
            view: BotPane::Setup,
            bot: Some(BotView {
                workspace_id: "ws-1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5.4".to_owned()),
                    ..Default::default()
                },
                builtin_channel_id: "ch-1".to_owned(),
                state: BotStateKind::Active,
                ..Default::default()
            }),
            editor: Some(editor),
            ..Default::default()
        };
        state.bot_tabs.insert("ws-1".to_owned(), modal);
        state.sync_synthetic_agents();
        state.selected_agent = Some(bot_tab_id("ws-1"));

        let text = render_text(&mut state, 120, 36);
        assert!(
            text.replace(' ', "").contains("搜索模型"),
            "search row missing:\n{text}"
        );
        let search_area = state
            .layout
            .bot_self_model_search_area
            .expect("search click target");
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, search_area.x + 2, search_area.y),
        );
        assert_eq!(
            state.hover_target,
            Some(crate::state::ClickKind::BotSelfModelSearchArea)
        );
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                search_area.x + 2,
                search_area.y,
            ),
        );
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .field,
            BotEditorField::Search
        );

        // Search results render across providers; empty/no-match/error states render.
        state.bot_editor_search_paste("claude");
        let text = render_text(&mut state, 120, 36);
        assert!(text.contains("Claude X"), "search match missing:\n{text}");
        assert!(text.contains("[opencode]"), "provider label missing:\n{text}");
        assert_eq!(state.layout.bot_self_model_search_rows.len(), 1);
        state.bot_editor_search_clear();
        state.bot_editor_search_paste("loading-query");
        state.active_bot_mut().unwrap().editor.as_mut().unwrap().providers_loading = true;
        let text = render_text(&mut state, 120, 36);
        assert!(
            text.replace(' ', "").contains("加载中"),
            "loading search state missing:\n{text}"
        );
        state.active_bot_mut().unwrap().editor.as_mut().unwrap().providers_loading = false;
        state.bot_editor_search_clear();
        state.bot_editor_search_paste("no-such-model");
        let text = render_text(&mut state, 120, 36);
        assert!(
            text.replace(' ', "").contains("无匹配模型"),
            "empty search state missing:\n{text}"
        );
        state.active_bot_mut().unwrap().editor.as_mut().unwrap().error =
            Some("模型目录加载失败".to_owned());
        let text = render_text(&mut state, 120, 36);
        assert!(
            text.replace(' ', "").contains("模型目录加载失败"),
            "error state missing:\n{text}"
        );
        state.active_bot_mut().unwrap().editor.as_mut().unwrap().error = None;

        // Clicking a search result applies provider/model from cache.
        state.bot_editor_search_clear();
        state.bot_editor_search_paste("claude");
        let _ = render_text(&mut state, 120, 36);
        let row = state.layout.bot_self_model_search_rows[0].0;
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), row.x + 1, row.y),
        );
        assert!(
            !actions.iter().any(|action| matches!(
                action,
                crate::state::Action::FetchModels { .. } | crate::state::Action::FetchProviders
            )),
            "cached search selection must not refetch catalogs: {actions:?}"
        );
        let editor = state
            .active_bot()
            .unwrap()
            .editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.field, BotEditorField::Model);
        assert_eq!(editor.desired_provider, "opencode");
        assert_eq!(editor.desired_model, "claude-x");
        assert!(editor.search_filter.is_empty());

        // Clicking provider/model rows selects from cache.
        let _ = render_text(&mut state, 120, 36);
        let provider_row = state.layout.bot_self_model_provider_rows[0].0;
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                provider_row.x + 1,
                provider_row.y,
            ),
        );
        let editor = state
            .active_bot()
            .unwrap()
            .editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.desired_provider, "codex");
        assert_eq!(editor.models.len(), 2);

        let _ = render_text(&mut state, 120, 36);
        assert_eq!(state.layout.bot_self_model_model_rows.len(), 2);
        let model_row = state.layout.bot_self_model_model_rows[1].0;
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                model_row.x + 1,
                model_row.y,
            ),
        );
        let editor = state
            .active_bot()
            .unwrap()
            .editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.field, BotEditorField::Model);
        assert_eq!(editor.model_idx, 1);
        assert_eq!(editor.desired_model, "gpt-4o");
    }

    #[test]
    fn composer_context_usage_indicator_thresholds_breakpoints_hover_and_modal() {
        use crate::client::protocol::AgentUsage;
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        // 1. Missing lastUsage: indicator hidden and no click target.
        let mut state = sample_state();
        let text = render_text(&mut state, 120, 30);
        assert!(state.layout.composer_context_usage.is_none());
        assert!(!text.contains("$0.18"));

        // 2. Wide terminal with full lastUsage: shows percentage + cost on Composer footer.
        state.agents[0].last_usage = Some(AgentUsage {
            input_tokens: Some(48_000),
            cached_input_tokens: Some(30_000),
            output_tokens: Some(4_200),
            total_cost_usd: Some(0.18),
            context_window_max_tokens: Some(200_000),
            context_window_used_tokens: Some(84_000),
        });
        let wide = render_text(&mut state, 120, 30);
        let rect = state
            .layout
            .composer_context_usage
            .expect("wide terminal should render context indicator");
        assert!(wide.contains("42% · $0.18"), "wide output:\n{wide}");
        // Must not overlap existing Model/Thinking/Mode controls.
        if let Some(mode_rect) = state.layout.composer_mode {
            assert!(rect.x >= mode_rect.x + mode_rect.width);
        }

        // 3. Threshold colors: Normal=Gray, High (>=70%)=Yellow, Critical (>90%)=Red.
        let check_color = |used: u64, expected: Color| {
            let mut s = sample_state();
            s.agents[0].last_usage = Some(AgentUsage {
                context_window_used_tokens: Some(used),
                context_window_max_tokens: Some(200_000),
                ..Default::default()
            });
            let backend = TestBackend::new(120, 30);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut s)).unwrap();
            let r = s.layout.composer_context_usage.expect("indicator rect");
            let cell = &terminal.backend().buffer()[(r.x + 1, r.y)];
            assert_eq!(cell.fg, expected, "used={used} expected {expected:?}");
        };
        check_color(84_000, Color::Gray);
        check_color(150_000, Color::Yellow);
        check_color(190_000, Color::Red);

        // 4. Medium width drops cost and keeps compact percentage; narrow width hides it.
        // At total width 90 with sidebar (28%), composer inner width is ~63: left controls
        // (~50 cols) leave room for compact ` ⠇ 42% ` (7 cols) but not ` ⠇ 42% · $0.18 ` (15 cols).
        let medium = render_text(&mut state, 90, 26);
        assert!(state.layout.composer_context_usage.is_some());
        assert!(medium.contains("42%"), "medium output:\n{medium}");
        assert!(
            !medium.contains("42% · $0.18"),
            "medium width should drop cost:\n{medium}"
        );

        let narrow = render_text(&mut state, 52, 24);
        assert!(
            state.layout.composer_context_usage.is_none(),
            "narrow width should hide context indicator:\n{narrow}"
        );

        // 5. Hover underlines indicator; click opens ContextUsage modal with full breakdown.
        render(&mut state, 120, 30);
        let rect = state.layout.composer_context_usage.unwrap();
        let _ = input::handle_mouse(&mut state, mouse(MouseEventKind::Moved, rect.x + 1, rect.y));
        assert_eq!(state.hover_target, Some(ClickKind::ComposerContextUsage));
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), rect.x + 1, rect.y),
        );
        assert!(matches!(state.modal, Some(Modal::ContextUsage)));
        let squash = |text: &str| -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        };
        let modal_text = render_text(&mut state, 120, 30);
        let modal_flat = squash(&modal_text);
        assert!(modal_text.contains("Context Window"), "modal:\n{modal_text}");
        assert!(modal_text.contains("42%"), "modal:\n{modal_text}");
        assert!(modal_text.contains("84K / 200K"), "modal:\n{modal_text}");
        assert!(modal_text.contains("$0.18"), "modal:\n{modal_text}");
        assert!(modal_text.contains("Cached:"), "modal:\n{modal_text}");
        assert!(modal_text.contains("63%"), "modal:\n{modal_text}");
        assert!(modal_flat.contains("账号额度"), "modal:\n{modal_text}");

        // 6. Modal with missing lastUsage degrades gracefully.
        state.agents[0].last_usage = None;
        let empty_modal = render_text(&mut state, 120, 30);
        assert!(
            squash(&empty_modal).contains("尚未上报上下文与费用数据"),
            "empty modal:\n{empty_modal}"
        );
    }

    #[test]
    fn renders_composer_autocomplete_overlay_click_and_prompt_suggestion_ghost() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.server_capabilities = vec![
            crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned(),
            crate::command_center::DIRECTORY_SUGGESTIONS_METHOD.to_owned(),
        ];
        // Make current agent idle with a prompt suggestion and empty composer.
        state.composer.take();
        state.agents[0].status = "idle".to_owned();
        state.agents[0].pending_permissions.clear();
        state.agents[0].requires_attention = false;
        state.agents[0].prompt_suggestion = Some("Explain the diff".to_owned());
        state.mode = InputMode::Insert;

        let ghost_frame = render_text(&mut state, 100, 28);
        assert!(
            ghost_frame.contains("Explain the diff") && ghost_frame.contains("[Tab]"),
            "empty idle composer should render prompt suggestion ghost text:\n{ghost_frame}"
        );

        // Type `/` and feed slash command response; render overlay and click 2nd row.
        state.composer.set_text("/");
        let _ = state.sync_composer_autocomplete();
        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            method: crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned(),
            request_id: "req-1".to_owned(),
            result: json!({
                "agentId": "agent-1",
                "commands": [
                    { "name": "compact", "description": "Compact context", "argumentHint": "[note]" },
                    { "name": "review", "description": "Review changes", "argumentHint": "" }
                ],
                "error": null
            }),
        });
        let ac_frame = render_text(&mut state, 100, 28);
        assert!(
            ac_frame.contains("Slash Commands")
                && ac_frame.contains("/compact")
                && ac_frame.contains("/review"),
            "slash command overlay should render above composer:\n{ac_frame}"
        );
        assert_eq!(state.layout.composer_autocomplete_rows.len(), 2);
        let ac_rect = state.layout.composer_autocomplete_rect.expect("overlay rect");
        let (row_y, row_idx) = state.layout.composer_autocomplete_rows[1];
        assert_eq!(row_idx, 1);

        let _ = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: ac_rect.x + 2,
                row: row_y,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert_eq!(state.composer.text(), "/review ");
        assert_eq!(state.mode, InputMode::Insert);
        assert!(!state.composer_autocomplete_visible());
    }

    #[test]
    fn permission_bar_shows_plan_badge_extra_action_count_and_details_hotspot() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            status: "running".to_owned(),
            title: Some("Planner".to_owned()),
            pending_permissions: vec![
                PendingPermission::from_value(&serde_json::json!({
                    "id": "p-plan",
                    "provider": "codex",
                    "name": "CodexPlanApproval",
                    "kind": "plan",
                    "metadata": {"planText": "# Plan"},
                    "actions": [
                        {"id": "dismiss", "label": "Dismiss", "behavior": "deny", "intent": "dismiss"},
                        {"id": "implement", "label": "Implement", "behavior": "allow", "variant": "primary", "intent": "implement"},
                        {"id": "implement_clean", "label": "Clear & implement", "behavior": "allow", "variant": "outline"}
                    ]
                }))
                .unwrap(),
            ],
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());

        let backend = TestBackend::new(110, 26);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buf = terminal.backend().buffer();
        let mut text = String::new();
        for y in 0..26 {
            for x in 0..110 {
                text.push_str(buf[(x, y)].symbol());
            }
            text.push('\n');
        }
        assert!(text.contains("PLAN APPROVAL"), "{text}");
        assert!(text.contains("[y] Implement"), "{text}");
        assert!(text.contains("[d] Dismiss"), "{text}");
        assert!(text.contains("[Enter] Details (+1)"), "{text}");
        assert!(state.layout.permission_allow.is_some());
        assert!(state.layout.permission_deny.is_some());
        assert!(state.layout.permission_details.is_some());
        assert!(state.layout.permission_next.is_some());
    }

    #[test]
    fn bot_tickets_chat_button_list_detail_answer_and_confirm_cancel() {
        use crate::bot::{
            BOT_CORE_CAPABILITIES, BOT_TICKET_ANSWER_METHOD, BOT_TICKET_CAPABILITIES,
            BOT_TICKET_GET_METHOD, BOT_TICKET_LIST_METHOD, BOT_TICKET_UPDATE_METHOD,
            BotExecution, BotStateKind, BotTicket, BotTicketSummary, BotView,
        };
        use crate::client::LOCAL_HOST_ID;
        use crate::state::{BotModal, BotPane, BotTicketInputMode};
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        use serde_json::json;

        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        let mut state = AppState::new("ws://local".to_owned());
        let mut caps: Vec<String> = BOT_CORE_CAPABILITIES
            .iter()
            .map(|m| (*m).to_owned())
            .collect();
        caps.extend(BOT_TICKET_CAPABILITIES.iter().map(|m| (*m).to_owned()));
        caps.push(BOT_TICKET_ANSWER_METHOD.to_owned());
        state.server_capabilities = caps;
        state.workspaces.push(Workspace {
            id: "w1".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            name: "Main".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        let mut modal = BotModal {
            host_id: LOCAL_HOST_ID.to_owned(),
            workspace_id: "w1".to_owned(),
            workspace_title: "Main".to_owned(),
            supported: true,
            loaded: true,
            view: BotPane::Chat,
            bot: Some(BotView {
                workspace_id: "w1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5".to_owned()),
                    ..Default::default()
                },
                state: BotStateKind::Active,
                ..Default::default()
            }),
            ..Default::default()
        };
        modal.tickets.loaded = true;
        modal.tickets.summaries = vec![
            BotTicketSummary::from_value(&json!({
                "id": "t-wait",
                "title": "Need API key decision",
                "status": "waiting",
                "waiting": {
                    "reason": "blocked",
                    "agentId": "w-agent",
                    "since": "2026-12-21T02:00:00Z",
                    "question": "Use env var or config file?"
                },
                "assignments": [{"agentId": "w-agent", "workspaceId": "w1", "assignedAt": "2026-12-21T01:00:00Z"}]
            }))
            .unwrap(),
            BotTicketSummary::from_value(&json!({
                "id": "t-open",
                "title": "Add docs",
                "status": "open"
            }))
            .unwrap(),
        ];
        state.bot_tabs.insert("w1".to_owned(), modal);
        state.selected_agent = Some(crate::state::bot_tab_id("w1"));

        // Bot Chat shows both [任务 1待答·2] and [设置].
        let chat_text = render_text(&mut state, 110, 28);
        let chat_compact = chat_text.replace(' ', "");
        assert!(chat_compact.contains("[任务1待答·2]"), "chat: {chat_text}");
        assert!(chat_compact.contains("[设置]"), "chat: {chat_text}");
        let tickets_btn = state
            .layout
            .bot_tickets_button
            .expect("tickets button rect");

        // Clicking [任务] opens BotPane::Tickets and requests list.
        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                tickets_btn.x + 1,
                tickets_btn.y,
            ),
        );
        assert_eq!(state.active_bot().unwrap().view, BotPane::Tickets);
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Request { method, .. } if method == BOT_TICKET_LIST_METHOD
        )));

        let list_text = render_text(&mut state, 110, 28);
        let list_compact = list_text.replace(' ', "");
        assert!(list_text.contains("Need API key decision"), "list: {list_text}");
        assert!(list_compact.contains("等待回答问题"), "list: {list_text}");
        assert!(list_compact.contains("[显示已关闭任务]"), "list: {list_text}");

        // Enter opens detail and requests bot.ticket.get.request.
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert_eq!(state.active_bot().unwrap().view, BotPane::TicketDetail);
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Request { method, params }
                if method == BOT_TICKET_GET_METHOD && params["ticketId"] == "t-wait"
        )));

        // Populate detail with question, PR, and Markdown report history.
        state.active_bot_mut().unwrap().tickets.detail_loading = false;
        state.active_bot_mut().unwrap().tickets.detail = BotTicket::from_value(&json!({
            "id": "t-wait",
            "title": "Need API key decision",
            "status": "waiting",
            "request": "Wire **auth** config",
            "waiting": {
                "reason": "blocked",
                "agentId": "w-agent",
                "since": "2026-12-21T02:00:00Z",
                "question": "Use env var or config file?"
            },
            "assignments": [{"agentId": "w-agent", "workspaceId": "w1", "assignedAt": "2026-12-21T01:00:00Z"}],
            "pulls": [{
                "number": 99,
                "url": "https://github.com/org/repo/pull/99",
                "title": "feat: auth",
                "boundBy": "agent",
                "boundAt": "2026-12-21T01:30:00Z",
                "state": "open",
                "checks": {"failing": 1, "pending": 0, "total": 2}
            }],
            "reports": [{
                "sequence": 1,
                "at": "2026-12-21T02:00:00Z",
                "source": "agent",
                "kind": "blocked",
                "agentId": "w-agent",
                "text": "Waiting for **owner** decision",
                "status": "waiting"
            }]
        }));
        let detail_text = render_text(&mut state, 110, 32);
        let detail_compact = detail_text.replace(' ', "");
        assert!(detail_compact.contains("等待回答的问题"), "detail: {detail_text}");
        assert!(detail_text.contains("Use env var or config file?"), "detail: {detail_text}");
        assert!(detail_text.contains("#99 feat: auth"), "detail: {detail_text}");
        assert!(detail_compact.contains("1项检查失败"), "detail: {detail_text}");
        assert!(detail_text.contains("Waiting for owner decision"), "detail: {detail_text}");

        // Press 'w', paste answer, press Enter -> bot.ticket.answer.request.
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('w'), KeyModifiers::NONE),
        );
        assert_eq!(
            state.active_bot().unwrap().tickets.input_mode,
            Some(BotTicketInputMode::Answer)
        );
        input::handle_paste(&mut state, "Use env var");
        let answer_render = render_text(&mut state, 110, 32);
        assert!(answer_render.contains("Use env var"), "answer: {answer_render}");
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Request { method, params }
                if method == BOT_TICKET_ANSWER_METHOD
                    && params["agentId"] == "w-agent"
                    && params["answer"] == "Use env var"
        )));

        // Reset pending, press 'x' -> outcome -> Enter -> confirm -> 'y' -> bot.ticket.update.request.
        state.active_bot_mut().unwrap().tickets.action_pending = false;
        state.active_bot_mut().unwrap().tickets.clear_input();
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
        );
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        let confirm_render = render_text(&mut state, 110, 32);
        assert!(
            confirm_render.replace(' ', "").contains("确认取消此任务"),
            "confirm: {confirm_render}"
        );
        let cancel_actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE),
        );
        assert!(cancel_actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Request { method, params }
                if method == BOT_TICKET_UPDATE_METHOD && params["status"] == "cancelled"
        )));
    }

    #[test]
    fn agent_id_header_button_copies_full_id_click_and_ctrl_y() {
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };

        let mut state = sample_state();
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();

        let timeline = state.layout.timeline.expect("agent conversation area");
        let btn_rect = state
            .layout
            .agent_id_button
            .expect("top-right agent id button rect");
        assert_eq!(btn_rect.y, timeline.y);
        assert_eq!(btn_rect.x + btn_rect.width, timeline.x + timeline.width - 1);
        let rendered_btn: String = (btn_rect.x..btn_rect.x + btn_rect.width)
            .map(|x| terminal.backend().buffer()[(x, btn_rect.y)].symbol())
            .collect();
        let rendered_btn_flat: String = rendered_btn
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert_eq!(
            rendered_btn_flat, "[agent-1]",
            "button rect mismatch: {rendered_btn:?}"
        );

        let moved = MouseEvent {
            kind: MouseEventKind::Moved,
            column: btn_rect.x + 1,
            row: btn_rect.y,
            modifiers: KeyModifiers::NONE,
        };
        input::handle_mouse(&mut state, moved);
        assert_eq!(
            state.hover_target,
            Some(ClickKind::AgentIdCopy("agent-1".to_owned()))
        );
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        assert_eq!(
            terminal.backend().buffer()[(btn_rect.x + 1, btn_rect.y)].bg,
            HOVER_BG
        );

        state.mode = InputMode::Insert;
        let actions = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: btn_rect.x + 1,
                row: btn_rect.y,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert_eq!(state.mode, InputMode::Normal);
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::CopyText { text }] if text == "agent-1"
        ));
        assert!(
            state.status_message.contains("复制"),
            "{}",
            state.status_message
        );

        let mut state = sample_state();
        state.focus = Focus::Timeline;
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::CopyText { text }] if text == "agent-1"
        ));
    }

    #[test]
    fn rewind_timeline_button_modal_render_keyboard_mouse_and_pgup_pgdn() {
        use crate::rewind::{AGENT_REWIND_METHOD, RewindCapabilities, RewindMode, RewindStep};
        use crate::state::TimelineView;
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        let mut state = sample_state();
        state.focus = Focus::Timeline;
        state.agents[0].rewind = RewindCapabilities {
            conversation: true,
            files: true,
            both: true,
        };
        state.timelines.get_mut("agent-1").unwrap().entries[0].item["messageId"] =
            json!("msg-user-1");
        let view = TimelineView {
            selected_entry: Some(0),
            follow: false,
            ..Default::default()
        };
        state.timeline_views.insert("agent-1".to_owned(), view);

        // 1) 无 daemon 能力时隐藏 [z 回退] 入口。
        let without_cap = render_text(&mut state, 100, 26);
        assert!(!without_cap.contains("[z "));
        assert!(state.layout.timeline_rewind_button.is_none());

        // 2) 开启能力后显示 [z 回退] 且可点击打开 Rewind 弹窗。
        state.server_capabilities = vec![AGENT_REWIND_METHOD.to_owned()];
        let with_cap = render_text(&mut state, 100, 26);
        assert!(with_cap.contains("[z ") && with_cap.contains("回"));
        let (btn_rect, btn_idx) = state
            .layout
            .timeline_rewind_button
            .expect("rewind button rect");
        assert_eq!(btn_idx, 0);

        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                btn_rect.x + 1,
                btn_rect.y,
            ),
        );
        assert!(matches!(state.modal, Some(Modal::Rewind(_))));

        // 3) 渲染选择模式弹窗，验证 PgDn/PgUp/滚轮与点击选项进入二次确认。
        let select_text = render_text(&mut state, 100, 26);
        assert!(select_text.contains("(Rewind)"));
        assert!(select_text.contains("(conversation)"));
        assert!(select_text.contains("(files)"));
        assert!(select_text.contains("(both)"));

        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if m.selected_idx == 2
        ));
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if m.selected_idx == 0
        ));
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::ScrollDown, 50, 12),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if m.selected_idx == 1
        ));

        // 键盘 Enter 进入二次确认，渲染确认弹窗，Backspace 返回，数字键 3 直达 Both 确认。
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        let confirm_text = render_text(&mut state, 100, 26);
        assert!(confirm_text.contains("(files)"));
        assert!(confirm_text.contains("(Enter/y)"));

        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if m.step == RewindStep::SelectMode
        ));

        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if m.step == RewindStep::Confirm && m.selected_mode() == Some(RewindMode::Both)
        ));

        // 渲染后点击确认按钮触发 Action::RewindAgent 且进入 pending，pending 下点击弹窗外不关闭。
        render(&mut state, 100, 26);
        let confirm_rect = state
            .layout
            .modal
            .as_ref()
            .and_then(|m| m.rewind_confirm)
            .expect("confirm button rect");
        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                confirm_rect.x + 1,
                confirm_rect.y,
            ),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::RewindAgent { agent_id, message_id, mode, .. }]
                if agent_id == "agent-1" && message_id == "msg-user-1" && *mode == RewindMode::Both
        ));
        let pending_text = render_text(&mut state, 100, 26);
        assert!(pending_text.contains("…"));

        // pending 期间点击弹窗外不会关闭弹窗。
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), 0, 0),
        );
        assert!(matches!(state.modal, Some(Modal::Rewind(_))));

        // Normal 键 z 可打开，Esc 可取消。
        state.modal = None;
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE),
        );
        assert!(matches!(state.modal, Some(Modal::Rewind(_))));
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );
        assert!(state.modal.is_none());
    }
    #[test]
    fn timeline_shows_turn_end_time_fork_modal_and_sends_create_flow() {
        use crate::fork::{AGENT_CREATE_METHOD, AGENT_FORK_CONTEXT_METHOD};
        use crate::state::{Action, TimelineView};
        use chrono::TimeZone;
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        let key = |code: KeyCode| KeyEvent::new(code, KeyModifiers::NONE);
        let local_ts = |hour: u32, minute: u32, second: u32| {
            chrono::Local
                .with_ymd_and_hms(2026, 12, 21, hour, minute, second)
                .single()
                .expect("local time")
                .to_rfc3339()
        };
        let squash = |text: &str| text.chars().filter(|ch| !ch.is_whitespace()).collect::<String>();

        let mut state = sample_state();
        state.focus = Focus::Timeline;
        state.agents[0].status = "idle".to_owned();
        state.timelines.insert(
            "agent-1".to_owned(),
            Timeline {
                entries: vec![
                    TimelineEntry {
                        provider: "codex".to_owned(),
                        item: json!({"type":"user_message","text":"修复登录"}),
                        timestamp: local_ts(10, 0, 0),
                        turn_id: Some("turn-1".to_owned()),
                        seq_start: 1,
                        seq_end: 1,
                    },
                    TimelineEntry {
                        provider: "codex".to_owned(),
                        item: json!({"type":"assistant_message","text":"修复完成","messageId":"msg-a1"}),
                        timestamp: local_ts(10, 0, 7),
                        turn_id: Some("turn-1".to_owned()),
                        seq_start: 2,
                        seq_end: 2,
                    },
                ],
                ..Default::default()
            },
        );
        state.timeline_views.insert(
            "agent-1".to_owned(),
            TimelineView {
                selected_entry: Some(1),
                follow: false,
                ..Default::default()
            },
        );

        // Missing capability: the end time still renders, but the fork entry is hidden.
        let text = render_text(&mut state, 120, 36);
        assert!(text.contains("7s · 10:00"), "end time missing:\n{text}");
        assert!(!text.contains("[F "), "fork badge should be hidden:\n{text}");
        assert!(state.layout.timeline_fork_button.is_none());

        // With capability: selected assistant header shows end time + clickable fork badge.
        state.server_capabilities = vec![AGENT_FORK_CONTEXT_METHOD.to_owned()];
        let text = render_text(&mut state, 120, 36);
        assert!(text.contains("7s · 10:00"), "end time missing:\n{text}");
        let (btn_rect, btn_idx) = state
            .layout
            .timeline_fork_button
            .expect("fork badge rect");
        assert_eq!(btn_idx, 1);
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, btn_rect.x + 1, btn_rect.y),
        );
        assert_eq!(state.hover_target, Some(ClickKind::TimelineFork(1)));

        // Clicking the badge opens the Fork confirm modal.
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                btn_rect.x + 1,
                btn_rect.y,
            ),
        );
        assert!(matches!(state.modal, Some(Modal::Fork(_))));
        let modal_text = render_text(&mut state, 120, 36);
        assert!(modal_text.contains("(Fork)"), "{modal_text}");
        assert!(modal_text.contains("Fork ·"), "{modal_text}");
        assert!(squash(&modal_text).contains(&squash("修复完成")), "{modal_text}");

        // Esc cancels before submitting; Normal F opens it again.
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(state.modal.is_none());
        input::handle_key(&mut state, key(KeyCode::Char('F')));
        assert!(matches!(state.modal, Some(Modal::Fork(_))));

        // Clicking confirm sends fork_context, enters pending and locks input/outside click.
        render(&mut state, 120, 36);
        let confirm_rect = state
            .layout
            .modal
            .as_ref()
            .and_then(|modal| modal.fork_confirm)
            .expect("fork confirm rect");
        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                confirm_rect.x + 1,
                confirm_rect.y,
            ),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::RequestTo { method, params, .. }]
                if method == AGENT_FORK_CONTEXT_METHOD
                    && params["agentId"] == "agent-1"
                    && params["boundaryMessageId"] == "msg-a1"
        ));
        let pending_text = render_text(&mut state, 120, 36);
        assert!(
            squash(&pending_text).contains(&squash("正在获取分叉上下文")),
            "{pending_text}"
        );
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(matches!(state.modal, Some(Modal::Fork(_))));
        input::handle_key(&mut state, key(KeyCode::Enter));
        assert!(matches!(state.modal, Some(Modal::Fork(_))));
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), 0, 0),
        );
        assert!(matches!(state.modal, Some(Modal::Fork(_))));

        // Context response triggers agent.create; pending modal shows creating stage.
        let attachment = json!({
            "type": "text",
            "mimeType": "text/plain",
            "contextKind": "chat_history",
            "title": "Chat history",
            "text": "<chat-history-summary>修复完成</chat-history-summary>"
        });
        let actions = state.on_rpc_result(
            AGENT_FORK_CONTEXT_METHOD,
            json!({
                "agentId": "agent-1",
                "attachment": attachment,
                "itemCount": 2,
                "boundaryMessageId": "msg-a1",
                "error": null
            }),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::RequestTo { method, .. }] if method == AGENT_CREATE_METHOD
        ));
        let creating_text = render_text(&mut state, 120, 36);
        assert!(
            squash(&creating_text).contains(&squash("正在创建分叉 Agent")),
            "{creating_text}"
        );

        // Create success selects the new Agent Tab and shows the pending context indicator.
        let actions = state.on_rpc_result(
            AGENT_CREATE_METHOD,
            json!({
                "agentId": "agent-fork",
                "agent": {
                    "id": "agent-fork",
                    "provider": "codex",
                    "cwd": "/tmp/ait",
                    "workspaceId": "wks_1",
                    "status": "idle",
                    "title": "Fork · fix-login-bug"
                },
                "error": null
            }),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.selected_agent.as_deref(), Some("agent-fork"));
        assert!(actions.iter().any(
            |action| matches!(action, Action::FetchTimeline { agent_id, .. } if agent_id == "agent-fork")
        ));
        let after = render_text(&mut state, 120, 36);
        assert!(
            squash(&after).contains(&squash("Fork 上下文: 2 条")),
            "fork context indicator missing:\n{after}"
        );
    }

    #[test]
    fn permission_bar_shows_real_shell_command_and_cwd_instead_of_generic_title() {
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
        let mut state = AppState::new("ws://local".to_owned());
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            provider: "claude".to_owned(),
            status: "running".to_owned(),
            title: Some("Worker".to_owned()),
            pending_permissions: vec![
                PendingPermission::from_value(&json!({
                    "id": "p-bash",
                    "provider": "claude",
                    "name": "Bash",
                    "kind": "tool",
                    "title": "Run Bash command on host",
                    "description": "Review carefully before approving",
                    "detail": {
                        "type": "shell",
                        "command": "git push origin master --force-with-lease && rm -rf /tmp/staging-build-cache",
                        "cwd": "/repo/project"
                    }
                }))
                .unwrap(),
            ],
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());

        let text = frame_text_of(&mut state, 80, 24);
        assert!(
            text.contains("git push origin master --force-with-lease"),
            "permission bar must display actual shell command:\n{text}"
        );
        assert!(
            text.contains("/repo/project"),
            "permission bar must display cwd:\n{text}"
        );
        assert!(
            !text.contains("Run Bash command on host"),
            "generic title must not hide actual shell command:\n{text}"
        );
        // Wrapped 2-line summary still places [y] Allow hotspot accurately.
        let allow_rect = state.layout.permission_allow.expect("allow hotspot");
        let actions = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: allow_rect.x + 1,
                row: allow_rect.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::ResolvePermission {
                request_id,
                behavior,
                ..
            } if request_id == "p-bash" && behavior == "allow"
        )));
    }

    #[test]
    fn wide_short_help_still_scrolls_to_color_legend() {
        let flat = flatten_help(&collect_help_text(120, 10));
        assert!(
            flat.contains(&flatten_help("颜色图例")),
            "wide but short two-column help dropped color legend"
        );
        assert!(flat.contains(&flatten_help("选中 Tab：青底黑字")));
    }

}
