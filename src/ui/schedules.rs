use chrono::Utc;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::schedules::{self, ScheduleDerivedState, ScheduleRun, ScheduleSummary, ScheduleTarget};
use crate::state::{
    AppState, ClickKind, ScheduleDetailState, ScheduleField, ScheduleFormState, SchedulesModal,
    SchedulesView,
};
use crate::ui::apply_line_hover_bg;
use crate::ui::composer::display_width;
use crate::ui::sidebar::{SidebarRenderResult, fit_text, render_top_menu};

fn state_color(state: ScheduleDerivedState) -> Color {
    match state {
        ScheduleDerivedState::Active => Color::Green,
        ScheduleDerivedState::Paused
        | ScheduleDerivedState::Expired
        | ScheduleDerivedState::Finished => Color::Gray,
        ScheduleDerivedState::TargetGone => Color::Red,
    }
}

fn modal_title(modal: &SchedulesModal) -> String {
    match modal.view {
        SchedulesView::Form => {
            if modal
                .form
                .as_ref()
                .is_some_and(|form| form.editing.is_some())
            {
                " 计划 · 编辑 ".to_owned()
            } else {
                " 计划 · 新建 ".to_owned()
            }
        }
        SchedulesView::Detail => format!(" 计划 · 详情 ({}) ", modal_detail_host_label(modal)),
        _ if modal.hosts.len() > 1 => format!(" 计划 · {} ", modal_host_filter_label(modal)),
        _ => " 计划 ".to_owned(),
    }
}

fn modal_host_filter_label(modal: &SchedulesModal) -> String {
    if modal.host_filter == 0 {
        "全部".to_owned()
    } else {
        modal
            .hosts
            .get(modal.host_filter - 1)
            .map(|host| host.label.clone())
            .unwrap_or_else(|| "全部".to_owned())
    }
}

fn modal_detail_host_label(modal: &SchedulesModal) -> String {
    modal
        .detail
        .as_ref()
        .map(|detail| modal.host_label(&detail.host_id))
        .unwrap_or_else(|| modal_host_filter_label(modal))
}

fn hints_for(view: SchedulesView, modal: &SchedulesModal, compact: bool) -> Vec<&'static str> {
    match view {
        SchedulesView::List | SchedulesView::ConfirmDelete => {
            if compact {
                vec!["Enter详情 Space停/启 n新建 Esc返回"]
            } else {
                vec![
                    "Enter详情 Space停/启 R运行 d删 PgUp/Dn翻页",
                    "n新建 e编辑 Tab主机 r刷新 Esc返回",
                ]
            }
        }
        SchedulesView::Detail => {
            if compact {
                vec!["Enter打开 Space停/启 e编 Esc返回"]
            } else {
                vec![
                    "↑/↓选记录 Enter打开 PgUp/Dn滚动",
                    "Space停/启 R运行 e编 d删 r刷 Esc返回",
                ]
            }
        }
        SchedulesView::Form => {
            if modal.form.as_ref().is_some_and(|form| form.pending) {
                vec!["正在提交，请稍候…"]
            } else if compact {
                vec!["Tab切字段 ^S提交 Esc取消"]
            } else {
                vec![
                    "Tab切字段 ←/→选择 ^S提交 Esc取消",
                    "Prompt按Enter换行 其他Enter下项 PgUp/Dn滚动",
                ]
            }
        }
    }
}

fn wrap_text_lines(text: &str, width: usize) -> Vec<String> {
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
            let w = UnicodeWidthChar::width(ch).unwrap_or(0);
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

fn push_row(
    lines: &mut Vec<Line<'static>>,
    row: &crate::state::ResolvedScheduleRow,
    selected: bool,
    width: usize,
    hovered: bool,
) -> usize {
    let start = lines.len();
    let selected_bg = selected.then_some(Color::DarkGray);
    let mut cursor_style = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let mut pending_style = Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD);
    let mut symbol_style = Style::default().fg(state_color(row.state));
    let mut title_style = if selected {
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };
    let mut badge_style = Style::default()
        .fg(state_color(row.state))
        .add_modifier(Modifier::BOLD);
    if let Some(bg) = selected_bg {
        cursor_style.bg = Some(bg);
        pending_style.bg = Some(bg);
        symbol_style.bg = Some(bg);
        title_style.bg = Some(bg);
        badge_style.bg = Some(bg);
    }

    let prefix = if selected { "▶ " } else { "  " };
    let pending_text = if row.pending.is_some() { "… " } else { "" };
    let symbol_text = format!("{} ", row.state.symbol());
    let badge_text = format!(" [{}]", row.state.label());
    let fixed_w =
        display_width(prefix) + display_width(pending_text) + display_width(&symbol_text);
    let badge_w = display_width(&badge_text);

    let mut title_spans = vec![Span::styled(prefix, cursor_style)];
    if !pending_text.is_empty() {
        title_spans.push(Span::styled(pending_text, pending_style));
    }
    title_spans.push(Span::styled(symbol_text, symbol_style));
    let title_budget = width.saturating_sub(fixed_w + badge_w);
    if title_budget > 0 {
        title_spans.push(Span::styled(fit_text(&row.title, title_budget), title_style));
        title_spans.push(Span::styled(badge_text, badge_style));
    } else {
        let rest_budget = width.saturating_sub(fixed_w);
        title_spans.push(Span::styled(
            fit_text(&format!("{}{badge_text}", row.title), rest_budget),
            title_style,
        ));
    }
    let mut first = Line::from(title_spans);

    let mut target = row.target_label.clone();
    if let Some(provider) = row.provider.as_deref().filter(|p| !p.trim().is_empty()) {
        target.push_str(" · ");
        target.push_str(provider);
    }
    let mut target_style = Style::default().fg(if selected {
        Color::White
    } else {
        Color::Gray
    });
    let mut meta_style = Style::default().fg(if selected {
        Color::Gray
    } else {
        Color::DarkGray
    });
    if let Some(bg) = selected_bg {
        target_style.bg = Some(bg);
        meta_style.bg = Some(bg);
    }
    let mut second = Line::from(Span::styled(
        fit_text(&format!("  {target}"), width),
        target_style,
    ));
    let mut third = Line::from(Span::styled(
        fit_text(&format!("  {}", row.meta), width),
        meta_style,
    ));

    if hovered {
        apply_line_hover_bg(&mut first, width, false);
        apply_line_hover_bg(&mut second, width, false);
        apply_line_hover_bg(&mut third, width, false);
    } else if selected {
        pad_selected_line(&mut first, width);
        pad_selected_line(&mut second, width);
        pad_selected_line(&mut third, width);
    }

    lines.push(first);
    lines.push(second);
    lines.push(third);
    start
}

fn build_list_lines(
    state: &AppState,
    now_ms: i64,
    width: usize,
) -> (Vec<Line<'static>>, Option<usize>, Vec<(usize, usize)>) {
    let mut lines = Vec::new();
    let mut row_positions = Vec::new();
    let Some(modal) = state.schedules_panel.as_deref() else {
        return (lines, None, row_positions);
    };
    for host in &modal.hosts {
        let host_state = modal.host_states.get(&host.id).cloned().unwrap_or_default();
        if host.id == crate::client::LOCAL_HOST_ID && !state.connection.is_connected() {
            lines.push(Line::from(Span::styled(
                fit_text(
                    &format!(" ! {}: 未连接到主机，无法加载计划", host.label),
                    width,
                ),
                Style::default().fg(Color::Yellow),
            )));
            continue;
        }
        if !host_state.supported && !host_state.loaded {
            lines.push(Line::from(Span::styled(
                fit_text(
                    &format!(" ! {}: 此主机不支持计划（需更新主机）", host.label),
                    width,
                ),
                Style::default().fg(Color::DarkGray),
            )));
            continue;
        }
        if host_state.loading && !host_state.loaded {
            lines.push(Line::from(Span::styled(
                fit_text(&format!(" {}: 加载中…", host.label), width),
                Style::default().fg(Color::DarkGray),
            )));
        }
        if let Some(error) = host_state.error.as_deref() {
            lines.push(Line::from(Span::styled(
                fit_text(&format!(" ! {}: 无法加载计划：{error}", host.label), width),
                Style::default().fg(Color::Red),
            )));
        }
    }

    let (runnable, ended) = state.schedule_sections(now_ms);
    let selected = modal.selected;
    let limit = modal.ended_limit;
    let shown_ended: Vec<_> = ended.iter().take(limit).collect();
    let total_rows = runnable.len() + shown_ended.len();
    if total_rows == 0
        && modal
            .host_states
            .values()
            .all(|host| host.loaded && host.error.is_none())
    {
        lines.push(Line::from(Span::styled(
            fit_text("  暂无计划，按 n 新建计划", width),
            Style::default().fg(Color::Gray),
        )));
        lines.push(Line::from(""));
    }

    let mut selected_line = None;
    lines.push(Line::from(Span::styled(
        fit_text(&format!("▍进行中 ({})", runnable.len()), width),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
    if runnable.is_empty() {
        lines.push(Line::from(Span::styled(
            fit_text("  暂无未结束的计划", width),
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for (index, row) in runnable.iter().enumerate() {
            let hovered = state.is_hovered(&ClickKind::ScheduleRow(index));
            let line = push_row(&mut lines, row, index == selected, width, hovered);
            for offset in 0..3 {
                row_positions.push((line + offset, index));
            }
            if index == selected {
                selected_line = Some(line);
            }
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        fit_text(&format!("▍已结束 ({})", ended.len()), width),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
    if ended.is_empty() {
        lines.push(Line::from(Span::styled(
            fit_text("  暂无已结束的计划", width),
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for (offset, row) in shown_ended.iter().enumerate() {
            let index = runnable.len() + offset;
            let hovered = state.is_hovered(&ClickKind::ScheduleRow(index));
            let line = push_row(&mut lines, row, index == selected, width, hovered);
            for line_offset in 0..3 {
                row_positions.push((line + line_offset, index));
            }
            if index == selected {
                selected_line = Some(line);
            }
        }
        if ended.len() > shown_ended.len() {
            lines.push(Line::from(Span::styled(
                fit_text(
                    &format!("  … 再显示 {} 条 (+)", ended.len() - shown_ended.len()),
                    width,
                ),
                Style::default().fg(Color::DarkGray),
            )));
        }
    }
    (lines, selected_line, row_positions)
}

fn describe_target_detail(schedule: &ScheduleSummary) -> Vec<String> {
    match &schedule.target {
        ScheduleTarget::Agent { agent_id } => vec![format!("Agent ID: {agent_id}")],
        ScheduleTarget::NewAgent { config } => {
            let mut lines = vec![format!(
                "provider={} · model={} · cwd={}",
                config.provider,
                config.model.as_deref().unwrap_or("默认"),
                config.cwd.as_deref().unwrap_or("默认")
            )];
            let mut extras = Vec::new();
            if let Some(mode) = config.mode_id.as_deref() {
                extras.push(format!("mode={mode}"));
            }
            if let Some(thinking) = config.thinking_option_id.as_deref() {
                extras.push(format!("thinking={thinking}"));
            }
            if let Some(isolation) = config.isolation.as_deref() {
                extras.push(format!("isolation={isolation}"));
            }
            if let Some(archive) = config.archive_on_finish {
                extras.push(format!("archiveOnFinish={archive}"));
            }
            if !extras.is_empty() {
                lines.push(extras.join(" · "));
            }
            lines
        }
    }
}

fn push_wrapped_styled(
    lines: &mut Vec<Line<'static>>,
    prefix: &str,
    text: &str,
    width: usize,
    style: Style,
) {
    let prefix_w = display_width(prefix);
    let cont_prefix = " ".repeat(prefix_w);
    let content_w = width.saturating_sub(prefix_w).max(1);
    for (idx, chunk) in wrap_text_lines(text, content_w).into_iter().enumerate() {
        let p = if idx == 0 { prefix } else { &cont_prefix };
        lines.push(Line::from(Span::styled(format!("{p}{chunk}"), style)));
    }
}

fn build_detail_lines(
    state: &AppState,
    detail: &ScheduleDetailState,
    now_ms: i64,
    width: usize,
) -> (Vec<Line<'static>>, Vec<usize>, Vec<(usize, usize)>) {
    let mut lines = Vec::new();
    let mut run_lines = Vec::new();
    let mut run_row_positions = Vec::new();
    if detail.loading && detail.stored.is_none() {
        lines.push(Line::from(Span::styled(
            fit_text(" 加载计划详情…", width),
            Style::default().fg(Color::DarkGray),
        )));
    }
    if let Some(error) = detail.error.as_deref() {
        push_wrapped_styled(
            &mut lines,
            " ! ",
            error,
            width,
            Style::default().fg(Color::Red),
        );
    }
    let Some(schedule) = detail.stored.as_ref() else {
        if detail.loading {
            lines.push(Line::from(Span::styled(
                fit_text(" 加载中…", width),
                Style::default().fg(Color::DarkGray),
            )));
        }
        return (lines, run_lines, run_row_positions);
    };
    let row = state.schedule_row_for_key(&detail.host_id, &detail.schedule_id, now_ms);
    let (title, derived, target_label, provider, meta) = match &row {
        Some(row) => (
            row.title.clone(),
            row.state,
            row.target_label.clone(),
            row.provider.clone(),
            row.meta.clone(),
        ),
        None => (
            schedules::resolve_title(schedule),
            schedules::derive_state(schedule, now_ms, false, |_| true),
            schedules::resolve_target(schedule, None, None, None).label,
            None,
            String::new(),
        ),
    };
    let badge = format!(" [{}]", derived.label());
    let title_budget = width.saturating_sub(1 + display_width(&badge)).max(1);
    lines.push(Line::from(vec![
        Span::raw(" "),
        Span::styled(
            fit_text(&title, title_budget),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            badge,
            Style::default()
                .fg(state_color(derived))
                .add_modifier(Modifier::BOLD),
        ),
    ]));
    if !meta.is_empty() {
        push_wrapped_styled(
            &mut lines,
            " ",
            &meta,
            width,
            Style::default().fg(Color::DarkGray),
        );
    }
    lines.push(Line::from(""));

    let host_label = state.host_label(&detail.host_id);
    push_wrapped_styled(
        &mut lines,
        " ",
        &format!("主机: {host_label}"),
        width,
        Style::default().fg(Color::Gray),
    );
    if let Some(workspace_id) = schedule.workspace_id.as_deref() {
        let workspace_name = state
            .workspaces
            .iter()
            .find(|workspace| {
                workspace.id == workspace_id
                    && crate::state::effective_host_id(&workspace.host_id) == detail.host_id
            })
            .map(|workspace| workspace.display_name().to_owned());
        push_wrapped_styled(
            &mut lines,
            " ",
            &format!(
                "工作区: {}",
                workspace_name.unwrap_or_else(|| workspace_id.to_owned())
            ),
            width,
            Style::default().fg(Color::Gray),
        );
    }
    let mut target_line = format!("目标: {target_label}");
    if let Some(provider) = provider.as_deref() {
        target_line.push_str(" · ");
        target_line.push_str(provider);
    }
    push_wrapped_styled(
        &mut lines,
        " ",
        &target_line,
        width,
        Style::default().fg(Color::Gray),
    );
    for line in describe_target_detail(schedule) {
        push_wrapped_styled(
            &mut lines,
            "   ",
            &line,
            width,
            Style::default().fg(Color::DarkGray),
        );
    }
    push_wrapped_styled(
        &mut lines,
        " ",
        &format!("触发: {}", schedules::format_cadence(&schedule.cadence)),
        width,
        Style::default().fg(Color::Gray),
    );
    let start_at = schedules::format_local_datetime(schedule.start_at.as_deref());
    if !start_at.is_empty() {
        push_wrapped_styled(
            &mut lines,
            " ",
            &format!("首次触发: {start_at}"),
            width,
            Style::default().fg(Color::Gray),
        );
    }
    let max_runs = schedule
        .max_runs
        .map(|value| format!("{value} 次"))
        .unwrap_or_else(|| "不限".to_owned());
    let expires = schedules::format_local_datetime(schedule.expires_at.as_deref());
    let expires = if expires.is_empty() { "无" } else { &expires };
    push_wrapped_styled(
        &mut lines,
        " ",
        &format!("最多运行: {max_runs} · 截止时间: {expires}"),
        width,
        Style::default().fg(Color::Gray),
    );
    if let Some(next) = schedule.next_run_at.as_deref() {
        let next_text = schedules::format_local_datetime(Some(next));
        let relative = schedules::format_next_run(Some(next), now_ms);
        push_wrapped_styled(
            &mut lines,
            " ",
            &format!("下次运行: {next_text}（{relative}）"),
            width,
            Style::default().fg(Color::Green),
        );
    }
    push_wrapped_styled(
        &mut lines,
        " ",
        &format!(
            "创建于{} · 更新于{}",
            schedules::format_time_ago(&schedule.created_at, now_ms),
            schedules::format_time_ago(&schedule.updated_at, now_ms)
        ),
        width,
        Style::default().fg(Color::DarkGray),
    );
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " Prompt",
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
    let prompt_width = width.saturating_sub(2).max(1);
    for line in wrap_text_lines(&schedule.prompt, prompt_width) {
        lines.push(Line::from(Span::styled(
            format!("  {line}"),
            Style::default().fg(Color::White),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        fit_text(&format!(" 运行记录 ({})", schedule.runs.len()), width),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
    if schedule.runs.is_empty() {
        lines.push(Line::from(Span::styled(
            fit_text("  此计划尚未运行", width),
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for (index, run) in schedule.runs.iter().enumerate() {
            let selected = index == detail.selected_run;
            let hovered = state.is_hovered(&ClickKind::ScheduleRunRow(index));
            let start = lines.len();
            run_lines.push(start);
            push_run_lines(&mut lines, run, selected, hovered, width);
            for line_idx in start..lines.len() {
                run_row_positions.push((line_idx, index));
            }
        }
    }
    (lines, run_lines, run_row_positions)
}

fn push_run_lines(
    lines: &mut Vec<Line<'static>>,
    run: &ScheduleRun,
    selected: bool,
    hovered: bool,
    width: usize,
) {
    let selected_bg = selected.then_some(Color::DarkGray);
    let mut style = if selected {
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    };
    let status_color = match run.status.as_str() {
        "running" => Color::Yellow,
        "succeeded" => Color::Green,
        "failed" => Color::Red,
        _ => Color::Gray,
    };
    let mut cursor_style = Style::default().fg(Color::Cyan);
    let mut status_style = Style::default()
        .fg(status_color)
        .add_modifier(Modifier::BOLD);
    let mut meta_style = Style::default().fg(if selected {
        Color::Gray
    } else {
        Color::DarkGray
    });
    if let Some(bg) = selected_bg {
        style.bg = Some(bg);
        cursor_style.bg = Some(bg);
        status_style.bg = Some(bg);
        meta_style.bg = Some(bg);
    }

    let prefix = if selected { " ❯ " } else { "   " };
    let status_badge = format!(" [{}]", run.status);
    let time_budget = width
        .saturating_sub(display_width(prefix) + display_width(&status_badge))
        .max(1);
    let mut first = Line::from(vec![
        Span::styled(prefix, cursor_style),
        Span::styled(
            fit_text(&schedules::format_run_time(&run.scheduled_for), time_budget),
            style,
        ),
        Span::styled(status_badge, status_style),
    ]);
    if hovered {
        apply_line_hover_bg(&mut first, width, false);
    } else if selected {
        pad_selected_line(&mut first, width);
    }
    lines.push(first);

    let mut rest = Vec::new();
    if let Some(duration) = run.duration_ms() {
        rest.push(schedules::format_duration_ms(duration));
    }
    if let Some(agent_id) = run.agent_id.as_deref() {
        rest.push(format!("agent {}", schedules::short_id(agent_id)));
    }
    if !rest.is_empty() {
        let mut second = Line::from(Span::styled(
            fit_text(&format!("   {}", rest.join(" · ")), width),
            meta_style,
        ));
        if hovered {
            apply_line_hover_bg(&mut second, width, false);
        } else if selected {
            pad_selected_line(&mut second, width);
        }
        lines.push(second);
    }
    if let Some(error) = run.error.as_deref() {
        push_wrapped_styled(
            lines,
            "   err: ",
            &schedules::summarize_text(error, 160),
            width,
            Style::default().fg(Color::Red),
        );
    } else if let Some(output) = run.output.as_deref() {
        push_wrapped_styled(
            lines,
            "   out: ",
            &schedules::summarize_text(output, 160),
            width,
            Style::default().fg(Color::DarkGray),
        );
    } else if run.status == "running" {
        lines.push(Line::from(Span::styled(
            fit_text("   运行中…", width),
            Style::default().fg(Color::Yellow),
        )));
    }
}

fn composer_lines(form: &ScheduleFormState, field: ScheduleField) -> Vec<String> {
    let Some(composer) = form.composer_for(field) else {
        return vec![String::new()];
    };
    let text = composer.text();
    let cursor = composer.cursor().min(text.len());
    let cursor_line = text[..cursor].matches('\n').count();
    let line_start = text[..cursor]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let cursor_column = cursor - line_start;
    let focused = form.field == field;
    text.split('\n')
        .enumerate()
        .map(|(index, line)| {
            if focused && index == cursor_line {
                let offset = cursor_column.min(line.len());
                let mut value = String::new();
                value.push_str(&line[..offset]);
                value.push('█');
                value.push_str(&line[offset..]);
                value
            } else {
                line.to_owned()
            }
        })
        .collect()
}

fn push_field_error(
    lines: &mut Vec<Line<'static>>,
    form: &ScheduleFormState,
    field: ScheduleField,
    width: usize,
) {
    if let Some(error) = form.errors.get(&field) {
        push_wrapped_styled(lines, "  ! ", error, width, Style::default().fg(Color::Red));
    }
}

fn push_selector_field(
    lines: &mut Vec<Line<'static>>,
    form: &ScheduleFormState,
    field: ScheduleField,
    value: String,
    width: usize,
) {
    let focused = form.field == field;
    let label_style = if focused {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    };
    let value_style = if focused {
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };
    let prefix = format!("{} {}  ", if focused { "❯" } else { " " }, field.label());
    let single_line_needed = display_width(&prefix) + display_width(&value) + 4;
    if single_line_needed <= width {
        lines.push(Line::from(vec![
            Span::styled(prefix, label_style),
            Span::styled(format!("◀ {value} ▶"), value_style),
        ]));
    } else {
        lines.push(Line::from(Span::styled(
            fit_text(
                &format!("{} {}", if focused { "❯" } else { " " }, field.label()),
                width,
            ),
            label_style,
        )));
        let value_budget = width.saturating_sub(6).max(1);
        let fitted = fit_text(&value, value_budget);
        lines.push(Line::from(Span::styled(
            format!("  ◀ {fitted} ▶"),
            value_style,
        )));
    }
}

fn push_text_field(
    lines: &mut Vec<Line<'static>>,
    form: &ScheduleFormState,
    field: ScheduleField,
    placeholder: &str,
    width: usize,
) {
    let focused = form.field == field;
    let label_style = if focused {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    };
    lines.push(Line::from(Span::styled(
        fit_text(
            &format!("{} {}", if focused { "❯" } else { " " }, field.label()),
            width,
        ),
        label_style,
    )));
    let values = composer_lines(form, field);
    let empty = form
        .composer_for(field)
        .is_some_and(|composer| composer.is_empty());
    if empty && !focused {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("  › {placeholder}"), width),
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for (index, value) in values.iter().enumerate() {
            let prefix = if index == 0 { "  › " } else { "    " };
            let budget = width.saturating_sub(display_width(prefix)).max(1);
            let text = if value.is_empty() {
                String::new()
            } else {
                // Keep the cursor visible on long lines by showing the tail.
                let value_width = display_width(value);
                if value_width > budget {
                    let mut tail = String::new();
                    let mut used = 0usize;
                    for ch in value.chars().rev() {
                        let w = UnicodeWidthChar::width(ch).unwrap_or(0);
                        if used + w > budget {
                            break;
                        }
                        tail.insert(0, ch);
                        used += w;
                    }
                    tail
                } else {
                    value.clone()
                }
            };
            lines.push(Line::from(Span::styled(
                format!("{prefix}{text}"),
                Style::default().fg(Color::White),
            )));
        }
    }
    push_field_error(lines, form, field, width);
}

fn build_form_lines(
    state: &AppState,
    form: &ScheduleFormState,
    width: usize,
) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
    let mut lines = Vec::new();
    let mut focus_range = None;
    let workspaces = state.schedule_form_workspaces(form);
    let agents = state.schedule_form_agent_options(form);
    for field in form.fields() {
        let start = lines.len();
        match field {
            ScheduleField::Host => {
                push_selector_field(&mut lines, form, field, form.selected_host_label(), width);
            }
            ScheduleField::Workspace => {
                let value = workspaces
                    .get(form.workspace_idx.min(workspaces.len().saturating_sub(1)))
                    .map(|workspace| {
                        format!(
                            "{} ({})",
                            workspace.display_name(),
                            workspace.workspace_directory
                        )
                    })
                    .unwrap_or_else(|| "(无可用工作区)".to_owned());
                push_selector_field(&mut lines, form, field, value, width);
            }
            ScheduleField::Name => {
                push_text_field(&mut lines, form, field, "(可选)", width);
            }
            ScheduleField::Prompt => {
                push_text_field(
                    &mut lines,
                    form,
                    field,
                    "每次运行时，Agent 需要做什么？",
                    width,
                );
            }
            ScheduleField::CadenceType => {
                push_selector_field(
                    &mut lines,
                    form,
                    field,
                    form.cadence_kind.label().to_owned(),
                    width,
                );
            }
            ScheduleField::OnceAt => {
                push_text_field(&mut lines, form, field, "YYYY-MM-DD HH:MM", width);
            }
            ScheduleField::EveryValue => {
                push_text_field(&mut lines, form, field, "30m / 2h / 1d", width);
            }
            ScheduleField::CronExpression => {
                push_text_field(&mut lines, form, field, "* * * * *", width);
            }
            ScheduleField::CronTimezone => {
                push_text_field(&mut lines, form, field, "Asia/Shanghai", width);
            }
            ScheduleField::TargetKind => {
                push_selector_field(
                    &mut lines,
                    form,
                    field,
                    form.target_kind.label().to_owned(),
                    width,
                );
            }
            ScheduleField::Agent => {
                let value = state
                    .schedule_form_selected_agent(form)
                    .and_then(|id| {
                        agents
                            .iter()
                            .find(|(agent_id, _)| agent_id == &id)
                            .map(|(_, title)| title.clone())
                    })
                    .unwrap_or_else(|| {
                        if form
                            .desired_agent
                            .as_deref()
                            .is_some_and(|id| !id.trim().is_empty())
                        {
                            "(原目标 Agent 已不存在)".to_owned()
                        } else if agents.is_empty() {
                            "(无可选 Agent)".to_owned()
                        } else {
                            agents[form.agent_idx.min(agents.len() - 1)].1.clone()
                        }
                    });
                push_selector_field(&mut lines, form, field, value, width);
            }
            ScheduleField::Provider => {
                let mut value = state
                    .schedule_form_selected_provider(form)
                    .unwrap_or_else(|| "(选择 Provider)".to_owned());
                if form.providers_loading {
                    value.push_str(" · 加载中…");
                }
                push_selector_field(&mut lines, form, field, value, width);
            }
            ScheduleField::Model => {
                let mut value = state
                    .schedule_form_selected_model(form)
                    .map(|id| {
                        form.models
                            .iter()
                            .find(|model| model.id == id)
                            .map(|model| model.display())
                            .unwrap_or(id)
                    })
                    .unwrap_or_else(|| "(默认模型)".to_owned());
                if form.models_loading {
                    value.push_str(" · 加载中…");
                }
                push_selector_field(&mut lines, form, field, value, width);
                if let Some(error) = form.models_error.as_deref() {
                    push_wrapped_styled(
                        &mut lines,
                        "  ! ",
                        &format!("模型列表加载失败：{error}"),
                        width,
                        Style::default().fg(Color::Red),
                    );
                }
            }
            ScheduleField::Cwd => {
                push_text_field(&mut lines, form, field, "(默认工作区目录)", width);
            }
            ScheduleField::MaxRuns => {
                push_text_field(&mut lines, form, field, "留空表示不限", width);
            }
            ScheduleField::ExpiresAt => {
                push_text_field(&mut lines, form, field, "YYYY-MM-DD HH:MM（可选）", width);
            }
            ScheduleField::RunOnCreate => {
                let focused = form.field == field;
                let checked = if form.run_on_create { "[x]" } else { "[ ]" };
                let label_style = if focused {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::Gray)
                };
                lines.push(Line::from(Span::styled(
                    fit_text(
                        &format!(
                            "{} {checked} {}",
                            if focused { "❯" } else { " " },
                            field.label()
                        ),
                        width,
                    ),
                    label_style,
                )));
            }
        }
        if form.field == field {
            focus_range = Some((start, lines.len()));
        }
        if field != ScheduleField::Name
            && field != ScheduleField::Prompt
            && field != ScheduleField::OnceAt
            && field != ScheduleField::EveryValue
            && field != ScheduleField::CronExpression
            && field != ScheduleField::CronTimezone
            && field != ScheduleField::Cwd
            && field != ScheduleField::MaxRuns
            && field != ScheduleField::ExpiresAt
            && field != ScheduleField::Model
        {
            push_field_error(&mut lines, form, field, width);
        }
        lines.push(Line::from(""));
    }
    if let Some(error) = form.error.as_deref() {
        push_wrapped_styled(&mut lines, " ! ", error, width, Style::default().fg(Color::Red));
    }
    (lines, focus_range)
}

fn render_delete_confirm(frame: &mut Frame, area: Rect, modal: &SchedulesModal) {
    let Some(confirm) = &modal.confirm else {
        return;
    };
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
            fit_text(" 删除计划 ", width.saturating_sub(2) as usize),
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
    for line in wrap_text_lines(
        &format!("删除计划“{}”？此操作无法撤销。", confirm.title),
        w,
    ) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )));
    }
    lines.push(Line::from(""));
    let pending = modal
        .pending_for(&confirm.host_id, &confirm.schedule_id)
        .is_some();
    if let Some(error) = modal.error.as_deref() {
        push_wrapped_styled(&mut lines, "! ", error, w, Style::default().fg(Color::Red));
    }
    let hint = if pending {
        "正在删除…"
    } else {
        "y/Enter 确认删除  Esc/n 取消"
    };
    for line in wrap_text_lines(hint, w) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines.truncate(inner.height as usize);
    frame.render_widget(Paragraph::new(lines), inner);
}

pub fn render_schedules_sidebar(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
    focused: bool,
) -> SidebarRenderResult {
    let header = Rect::new(area.x, area.y, area.width, 1.min(area.height));
    let Some(modal) = state.schedules_panel.as_deref() else {
        return SidebarRenderResult {
            header,
            ..Default::default()
        };
    };
    let border_style = if focused {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let title = fit_text(&modal_title(modal), area.width.saturating_sub(2) as usize);
    let view = modal.view;
    let block = Block::bordered()
        .title(Span::styled(
            title,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(border_style);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return SidebarRenderResult {
            header,
            ..Default::default()
        };
    }

    let (tasks_button, search_button, history_button, schedules_button, bot_button) =
        render_top_menu(frame, inner, state);
    let mut result = SidebarRenderResult {
        header,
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
    let compact_hints = body_area.height < 8;
    let hints = match state.schedules_panel.as_deref() {
        Some(modal) => hints_for(view, modal, compact_hints),
        None => return result,
    };
    let width = body_area.width as usize;
    let hint_height = (hints.len() as u16).min(body_area.height.saturating_sub(1));
    let content_height = body_area.height.saturating_sub(hint_height);
    let content_area = Rect {
        height: content_height,
        ..body_area
    };
    let hint_area = Rect {
        y: body_area.y + content_height,
        height: hint_height,
        ..body_area
    };
    let now_ms = Utc::now().timestamp_millis();

    match view {
        SchedulesView::List | SchedulesView::ConfirmDelete => {
            let (mut lines, selected_line, row_positions) = build_list_lines(state, now_ms, width);
            let total = lines.len();
            let height = content_area.height as usize;
            let max_scroll = total.saturating_sub(height);
            let scroll = match state.schedules_panel.as_mut() {
                Some(modal) => {
                    let mut scroll = (modal.scroll as usize).min(max_scroll);
                    if let Some(line) = selected_line {
                        if line < scroll {
                            scroll = line;
                        } else if line + 3 > scroll + height {
                            scroll = (line + 3).saturating_sub(height).min(max_scroll);
                        }
                    }
                    modal.scroll = scroll as u16;
                    scroll
                }
                None => 0,
            };
            let visible: Vec<Line<'static>> = lines.drain(scroll..).take(height).collect();
            frame.render_widget(Paragraph::new(visible), content_area);
            if height > 0 && view == SchedulesView::List {
                for (line_index, row_index) in row_positions {
                    if line_index >= scroll && line_index < scroll + height {
                        let y = content_area.y + (line_index - scroll) as u16;
                        if y < content_area.y + content_area.height {
                            result.schedule_rows.push((y, row_index));
                        }
                    }
                }
            }
        }
        SchedulesView::Detail => {
            let detail = state
                .schedules_panel
                .as_ref()
                .and_then(|modal| modal.detail.clone());
            let Some(detail) = detail else {
                return result;
            };
            let (mut lines, run_lines, run_row_positions) =
                build_detail_lines(state, &detail, now_ms, width);
            let total = lines.len();
            let height = content_area.height as usize;
            let max_scroll = total.saturating_sub(height);
            let scroll = match state.schedules_panel.as_mut() {
                Some(modal) => {
                    let Some(detail) = modal.detail.as_mut() else {
                        return result;
                    };
                    let mut scroll = (detail.scroll as usize).min(max_scroll);
                    if let Some(&line) = run_lines.get(detail.selected_run) {
                        let run_end = run_lines
                            .get(detail.selected_run + 1)
                            .copied()
                            .unwrap_or(total)
                            .min(line + 2);
                        if line < scroll {
                            scroll = line;
                        } else if run_end > scroll + height {
                            scroll = run_end.saturating_sub(height).min(max_scroll);
                        }
                    }
                    detail.scroll = scroll as u16;
                    scroll
                }
                None => 0,
            };
            let visible: Vec<Line<'static>> = lines.drain(scroll..).take(height).collect();
            frame.render_widget(Paragraph::new(visible), content_area);
            if height > 0 {
                for (line_index, run_index) in run_row_positions {
                    if line_index >= scroll && line_index < scroll + height {
                        let y = content_area.y + (line_index - scroll) as u16;
                        if y < content_area.y + content_area.height {
                            result.schedule_run_rows.push((y, run_index));
                        }
                    }
                }
            }
        }
        SchedulesView::Form => {
            let form = state
                .schedules_panel
                .as_ref()
                .and_then(|modal| modal.form.clone());
            let Some(form) = form else {
                return result;
            };
            let (mut lines, focus_range) = build_form_lines(state, &form, width);
            let total = lines.len();
            let height = content_area.height as usize;
            let max_scroll = total.saturating_sub(height);
            let scroll = match state.schedules_panel.as_mut() {
                Some(modal) => {
                    let Some(form) = modal.form.as_mut() else {
                        return result;
                    };
                    let mut scroll = (form.scroll as usize).min(max_scroll);
                    if !form.manual_scroll
                        && let Some((start, end)) = focus_range
                    {
                        if start < scroll {
                            scroll = start;
                        } else if end > scroll + height {
                            scroll = end.saturating_sub(height).min(max_scroll);
                        }
                    }
                    form.scroll = scroll as u16;
                    scroll
                }
                None => 0,
            };
            let visible: Vec<Line<'static>> = lines.drain(scroll..).take(height).collect();
            frame.render_widget(Paragraph::new(visible), content_area);
        }
    }

    let hint_lines: Vec<Line<'static>> = hints
        .iter()
        .map(|hint| {
            Line::from(Span::styled(
                fit_text(hint, width),
                Style::default().fg(Color::DarkGray),
            ))
        })
        .collect();
    frame.render_widget(Paragraph::new(hint_lines), hint_area);

    if view == SchedulesView::ConfirmDelete
        && let Some(modal) = state.schedules_panel.as_deref()
    {
        render_delete_confirm(frame, body_area, modal);
        result.schedule_rows.clear();
        result.schedule_run_rows.clear();
    }
    result
}
