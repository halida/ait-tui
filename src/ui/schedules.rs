use chrono::Utc;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::schedules::{self, ScheduleDerivedState, ScheduleRun, ScheduleSummary, ScheduleTarget};
use crate::state::{
    AppState, Modal, ModalLayout, ScheduleDetailState, ScheduleField, ScheduleFormState,
    SchedulesModal, SchedulesView,
};
use crate::ui::composer::display_width;
use crate::ui::sidebar::fit_text;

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
                " Schedules · 编辑计划 ".to_owned()
            } else {
                " Schedules · 新建计划 ".to_owned()
            }
        }
        SchedulesView::Detail => format!(
            " Schedules · 详情 · 主机: {} ",
            modal_detail_host_label(modal)
        ),
        _ => format!(" Schedules · 主机: {} ", modal_host_filter_label(modal)),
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

fn hints_for(view: SchedulesView, modal: &SchedulesModal) -> Vec<&'static str> {
    match view {
        SchedulesView::List | SchedulesView::ConfirmDelete => vec![
            "j/k 选择  Enter 详情  Space 暂停/恢复  R 立即运行  d 删除",
            "n 新建  e 编辑  Tab 主机  r 刷新  Esc 关闭  + 加载更多",
        ],
        SchedulesView::Detail => vec![
            "↑/↓ 选择运行记录  Enter 打开关联 Agent  PgUp/PgDn 滚动",
            "Space 暂停/恢复  R 立即运行  e 编辑  d 删除  r 刷新  Esc 返回列表",
        ],
        SchedulesView::Form => {
            if modal.form.as_ref().is_some_and(|form| form.pending) {
                vec!["正在提交，请稍候…"]
            } else {
                vec![
                    "Tab/Shift+Tab 切字段  ←/→ ↑/↓ 选择/移动  Ctrl+S 提交  Esc 取消",
                    "提示词：Enter 换行；其他输入框 Enter 下一字段；支持粘贴",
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

fn push_row(
    lines: &mut Vec<Line<'static>>,
    row: &crate::state::ResolvedScheduleRow,
    selected: bool,
) -> usize {
    let start = lines.len();
    let cursor_style = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let title_style = if selected {
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };
    let mut title_spans = vec![Span::styled(
        if selected { "▶ " } else { "  " },
        cursor_style,
    )];
    if row.pending.is_some() {
        title_spans.push(Span::styled(
            "… ",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ));
    }
    title_spans.push(Span::styled(
        format!("{} ", row.state.symbol()),
        Style::default().fg(state_color(row.state)),
    ));
    title_spans.push(Span::styled(row.title.clone(), title_style));
    title_spans.push(Span::raw(" "));
    title_spans.push(Span::styled(
        format!("[{}]", row.state.label()),
        Style::default()
            .fg(state_color(row.state))
            .add_modifier(Modifier::BOLD),
    ));
    lines.push(Line::from(title_spans));

    let mut target = row.target_label.clone();
    if let Some(provider) = row.provider.as_deref().filter(|p| !p.trim().is_empty()) {
        target.push_str(" · ");
        target.push_str(provider);
    }
    lines.push(Line::from(Span::styled(
        format!("    {target}"),
        Style::default().fg(Color::Gray),
    )));
    lines.push(Line::from(Span::styled(
        format!("    {}", row.meta),
        Style::default().fg(Color::DarkGray),
    )));
    start
}

fn build_list_lines(
    state: &AppState,
    now_ms: i64,
    width: usize,
) -> (Vec<Line<'static>>, Option<usize>) {
    let mut lines = Vec::new();
    let Some(Modal::Schedules(modal)) = &state.modal else {
        return (lines, None);
    };
    for host in &modal.hosts {
        let host_state = modal.host_states.get(&host.id).cloned().unwrap_or_default();
        if host.id == crate::client::LOCAL_HOST_ID && !state.connection.is_connected() {
            lines.push(Line::from(Span::styled(
                fit_text(
                    &format!("  ! {}: 未连接到主机，无法加载计划", host.label),
                    width,
                ),
                Style::default().fg(Color::Yellow),
            )));
            continue;
        }
        if !host_state.supported && !host_state.loaded {
            lines.push(Line::from(Span::styled(
                fit_text(
                    &format!("  ! {}: 此主机不支持计划（需更新主机）", host.label),
                    width,
                ),
                Style::default().fg(Color::DarkGray),
            )));
            continue;
        }
        if host_state.loading && !host_state.loaded {
            lines.push(Line::from(Span::styled(
                fit_text(&format!("  {}: 加载中…", host.label), width),
                Style::default().fg(Color::DarkGray),
            )));
        }
        if let Some(error) = host_state.error.as_deref() {
            lines.push(Line::from(Span::styled(
                fit_text(&format!("  ! {}: 无法加载计划：{error}", host.label), width),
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
            "  暂无计划，按 n 新建计划".to_owned(),
            Style::default().fg(Color::Gray),
        )));
        lines.push(Line::from(""));
    }

    let mut selected_line = None;
    lines.push(Line::from(Span::styled(
        format!("  进行中 ({})", runnable.len()),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
    if runnable.is_empty() {
        lines.push(Line::from(Span::styled(
            "    暂无未结束的计划".to_owned(),
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for (index, row) in runnable.iter().enumerate() {
            let line = push_row(&mut lines, row, index == selected);
            if index == selected {
                selected_line = Some(line);
            }
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!("  已结束 ({})", ended.len()),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
    if ended.is_empty() {
        lines.push(Line::from(Span::styled(
            "    暂无已结束的计划".to_owned(),
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for (offset, row) in shown_ended.iter().enumerate() {
            let index = runnable.len() + offset;
            let line = push_row(&mut lines, row, index == selected);
            if index == selected {
                selected_line = Some(line);
            }
        }
        if ended.len() > shown_ended.len() {
            lines.push(Line::from(Span::styled(
                format!("    … 再显示 {} 条 (+)", ended.len() - shown_ended.len()),
                Style::default().fg(Color::DarkGray),
            )));
        }
    }
    (lines, selected_line)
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

fn build_detail_lines(
    state: &AppState,
    detail: &ScheduleDetailState,
    now_ms: i64,
    width: usize,
) -> (Vec<Line<'static>>, Vec<usize>) {
    let mut lines = Vec::new();
    let mut run_lines = Vec::new();
    if detail.loading && detail.stored.is_none() {
        lines.push(Line::from(Span::styled(
            "  加载计划详情…".to_owned(),
            Style::default().fg(Color::DarkGray),
        )));
    }
    if let Some(error) = detail.error.as_deref() {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("  ! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    let Some(schedule) = detail.stored.as_ref() else {
        if detail.loading {
            lines.push(Line::from(Span::styled(
                "  加载中…".to_owned(),
                Style::default().fg(Color::DarkGray),
            )));
        }
        return (lines, run_lines);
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
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(
            title,
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            format!("[{}]", derived.label()),
            Style::default()
                .fg(state_color(derived))
                .add_modifier(Modifier::BOLD),
        ),
    ]));
    if !meta.is_empty() {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("  {meta}"), width),
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines.push(Line::from(""));

    let host_label = state.host_label(&detail.host_id);
    lines.push(Line::from(Span::styled(
        fit_text(&format!("  主机: {host_label}"), width),
        Style::default().fg(Color::Gray),
    )));
    if let Some(workspace_id) = schedule.workspace_id.as_deref() {
        let workspace_name = state
            .workspaces
            .iter()
            .find(|workspace| {
                workspace.id == workspace_id
                    && crate::state::effective_host_id(&workspace.host_id) == detail.host_id
            })
            .map(|workspace| workspace.display_name().to_owned());
        lines.push(Line::from(Span::styled(
            fit_text(
                &format!(
                    "  工作区: {}",
                    workspace_name.unwrap_or_else(|| workspace_id.to_owned())
                ),
                width,
            ),
            Style::default().fg(Color::Gray),
        )));
    }
    let mut target_line = format!("  目标: {target_label}");
    if let Some(provider) = provider.as_deref() {
        target_line.push_str(" · ");
        target_line.push_str(provider);
    }
    lines.push(Line::from(Span::styled(
        fit_text(&target_line, width),
        Style::default().fg(Color::Gray),
    )));
    for line in describe_target_detail(schedule) {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("    {line}"), width),
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines.push(Line::from(Span::styled(
        fit_text(
            &format!("  触发: {}", schedules::format_cadence(&schedule.cadence)),
            width,
        ),
        Style::default().fg(Color::Gray),
    )));
    let start_at = schedules::format_local_datetime(schedule.start_at.as_deref());
    if !start_at.is_empty() {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("  首次触发: {start_at}"), width),
            Style::default().fg(Color::Gray),
        )));
    }
    let max_runs = schedule
        .max_runs
        .map(|value| format!("{value} 次"))
        .unwrap_or_else(|| "不限".to_owned());
    let expires = schedules::format_local_datetime(schedule.expires_at.as_deref());
    let expires = if expires.is_empty() { "无" } else { &expires };
    lines.push(Line::from(Span::styled(
        fit_text(
            &format!("  最多运行: {max_runs} · 截止时间: {expires}"),
            width,
        ),
        Style::default().fg(Color::Gray),
    )));
    if let Some(next) = schedule.next_run_at.as_deref() {
        let next_text = schedules::format_local_datetime(Some(next));
        let relative = schedules::format_next_run(Some(next), now_ms);
        lines.push(Line::from(Span::styled(
            fit_text(&format!("  下次运行: {next_text}（{relative}）"), width),
            Style::default().fg(Color::Green),
        )));
    }
    lines.push(Line::from(Span::styled(
        fit_text(
            &format!(
                "  创建于{} · 更新于{}",
                schedules::format_time_ago(&schedule.created_at, now_ms),
                schedules::format_time_ago(&schedule.updated_at, now_ms)
            ),
            width,
        ),
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  Prompt",
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
    let prompt_width = width.saturating_sub(4).max(1);
    for line in wrap_text_lines(&schedule.prompt, prompt_width) {
        lines.push(Line::from(Span::styled(
            format!("    {line}"),
            Style::default().fg(Color::White),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!("  运行记录 ({})", schedule.runs.len()),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
    if schedule.runs.is_empty() {
        lines.push(Line::from(Span::styled(
            "    此计划尚未运行".to_owned(),
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for (index, run) in schedule.runs.iter().enumerate() {
            let selected = index == detail.selected_run;
            run_lines.push(lines.len());
            push_run_lines(&mut lines, run, selected, width);
        }
    }
    (lines, run_lines)
}

fn push_run_lines(lines: &mut Vec<Line<'static>>, run: &ScheduleRun, selected: bool, width: usize) {
    let style = if selected {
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
    let mut first = vec![
        Span::raw("    "),
        Span::styled(
            if selected { "❯ " } else { "  " },
            Style::default().fg(Color::Cyan),
        ),
        Span::styled(schedules::format_run_time(&run.scheduled_for), style),
        Span::raw(" "),
        Span::styled(
            format!("[{}]", run.status),
            Style::default()
                .fg(status_color)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    let mut rest = Vec::new();
    if let Some(duration) = run.duration_ms() {
        rest.push(schedules::format_duration_ms(duration));
    }
    if let Some(agent_id) = run.agent_id.as_deref() {
        rest.push(format!("agent {}", schedules::short_id(agent_id)));
    }
    if !rest.is_empty() {
        first.push(Span::styled(
            format!(" · {}", rest.join(" · ")),
            Style::default().fg(Color::DarkGray),
        ));
    }
    lines.push(Line::from(first));
    if let Some(error) = run.error.as_deref() {
        lines.push(Line::from(Span::styled(
            fit_text(
                &format!("      error: {}", schedules::summarize_text(error, 160)),
                width,
            ),
            Style::default().fg(Color::Red),
        )));
    } else if let Some(output) = run.output.as_deref() {
        lines.push(Line::from(Span::styled(
            fit_text(
                &format!("      output: {}", schedules::summarize_text(output, 160)),
                width,
            ),
            Style::default().fg(Color::DarkGray),
        )));
    } else if run.status == "running" {
        lines.push(Line::from(Span::styled(
            "      运行中…".to_owned(),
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
        lines.push(Line::from(Span::styled(
            fit_text(&format!("    ! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
}

fn selector_line(
    form: &ScheduleFormState,
    field: ScheduleField,
    value: String,
    width: usize,
) -> Line<'static> {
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
    let budget = width.saturating_sub(display_width(&prefix) + 4);
    let fitted = fit_text(&value, budget.max(1));
    Line::from(vec![
        Span::styled(prefix, label_style),
        Span::styled(format!("◀ {fitted} ▶"), value_style),
    ])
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
        format!("{} {}", if focused { "❯" } else { " " }, field.label()),
        label_style,
    )));
    let values = composer_lines(form, field);
    let empty = form
        .composer_for(field)
        .is_some_and(|composer| composer.is_empty());
    if empty && !focused {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("    › {placeholder}"), width),
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for (index, value) in values.iter().enumerate() {
            let prefix = if index == 0 { "    › " } else { "      " };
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
                lines.push(selector_line(
                    form,
                    field,
                    form.selected_host_label(),
                    width,
                ));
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
                lines.push(selector_line(form, field, value, width));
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
                lines.push(selector_line(
                    form,
                    field,
                    form.cadence_kind.label().to_owned(),
                    width,
                ));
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
                lines.push(selector_line(
                    form,
                    field,
                    form.target_kind.label().to_owned(),
                    width,
                ));
            }
            ScheduleField::Agent => {
                let value = if agents.is_empty() {
                    "(无可选 Agent)".to_owned()
                } else {
                    let index = form.agent_idx.min(agents.len() - 1);
                    agents[index].1.clone()
                };
                lines.push(selector_line(form, field, value, width));
            }
            ScheduleField::Provider => {
                let mut value = state
                    .schedule_form_selected_provider(form)
                    .unwrap_or_else(|| "(选择 Provider)".to_owned());
                if form.providers_loading {
                    value.push_str(" · 加载中…");
                }
                lines.push(selector_line(form, field, value, width));
            }
            ScheduleField::Model => {
                let mut value = form
                    .desired_model
                    .as_deref()
                    .map(|id| {
                        form.models
                            .iter()
                            .find(|model| model.id == id)
                            .map(|model| model.display())
                            .unwrap_or_else(|| id.to_owned())
                    })
                    .or_else(|| form.models.get(form.model_idx).map(|model| model.display()))
                    .unwrap_or_else(|| "(默认模型)".to_owned());
                if form.models_loading {
                    value.push_str(" · 加载中…");
                }
                lines.push(selector_line(form, field, value, width));
                if let Some(error) = form.models_error.as_deref() {
                    lines.push(Line::from(Span::styled(
                        fit_text(&format!("    ! 模型列表加载失败：{error}"), width),
                        Style::default().fg(Color::Red),
                    )));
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
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("{} {}  ", if focused { "❯" } else { " " }, field.label()),
                        label_style,
                    ),
                    Span::styled(
                        format!("{checked} 创建后立即运行"),
                        Style::default().fg(Color::White),
                    ),
                ]));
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
        lines.push(Line::from(Span::styled(
            fit_text(&format!("  ! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    (lines, focus_range)
}

fn render_delete_confirm(frame: &mut Frame, area: Rect, modal: &SchedulesModal) {
    let Some(confirm) = &modal.confirm else {
        return;
    };
    let width = area
        .width
        .saturating_sub(4)
        .min(64)
        .max(10.min(area.width))
        .min(area.width);
    let height = area
        .height
        .saturating_sub(4)
        .min(9)
        .max(6.min(area.height))
        .min(area.height);
    let rect = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " 删除计划 ",
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Red));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let width = inner.width as usize;
    let mut lines = vec![
        Line::from(Span::styled(
            fit_text(
                &format!("删除计划“{}”？此操作无法撤销。", confirm.title),
                width,
            ),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
    ];
    let pending = modal
        .pending_for(&confirm.host_id, &confirm.schedule_id)
        .is_some();
    if let Some(error) = modal.error.as_deref() {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    let hint = if pending {
        "正在删除…"
    } else {
        "y / Enter 确认删除   Esc / n 取消"
    };
    lines.push(Line::from(Span::styled(
        fit_text(hint, width),
        Style::default().fg(Color::DarkGray),
    )));
    lines.truncate(inner.height as usize);
    frame.render_widget(Paragraph::new(lines), inner);
}

pub fn render_schedules(frame: &mut Frame, area: Rect, state: &mut AppState) -> ModalLayout {
    let layout = ModalLayout {
        rect: area,
        ..Default::default()
    };
    let Some(Modal::Schedules(modal)) = state.modal.as_ref() else {
        return layout;
    };
    let title = modal_title(modal);
    let view = modal.view;
    let hints = hints_for(view, modal);
    frame.render_widget(Clear, area);
    let block = Block::bordered()
        .title(Span::styled(
            title,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }
    let width = inner.width as usize;
    let hint_height = (hints.len() as u16).min(inner.height.saturating_sub(1));
    let content_height = inner.height.saturating_sub(hint_height);
    let content_area = Rect {
        height: content_height,
        ..inner
    };
    let hint_area = Rect {
        y: inner.y + content_height,
        height: hint_height,
        ..inner
    };
    let now_ms = Utc::now().timestamp_millis();

    match view {
        SchedulesView::List | SchedulesView::ConfirmDelete => {
            let (mut lines, selected_line) = build_list_lines(state, now_ms, width);
            let total = lines.len();
            let height = content_area.height as usize;
            let max_scroll = total.saturating_sub(height);
            let scroll = match &mut state.modal {
                Some(Modal::Schedules(modal)) => {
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
                _ => 0,
            };
            let visible: Vec<Line<'static>> = lines.drain(scroll..).take(height).collect();
            frame.render_widget(Paragraph::new(visible), content_area);
        }
        SchedulesView::Detail => {
            let detail = match &state.modal {
                Some(Modal::Schedules(modal)) => modal.detail.clone(),
                _ => None,
            };
            let Some(detail) = detail else {
                return layout;
            };
            let (mut lines, run_lines) = build_detail_lines(state, &detail, now_ms, width);
            let total = lines.len();
            let height = content_area.height as usize;
            let max_scroll = total.saturating_sub(height);
            let scroll = match &mut state.modal {
                Some(Modal::Schedules(modal)) => {
                    let detail = modal.detail.as_mut();
                    let Some(detail) = detail else {
                        return layout;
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
                _ => 0,
            };
            let visible: Vec<Line<'static>> = lines.drain(scroll..).take(height).collect();
            frame.render_widget(Paragraph::new(visible), content_area);
        }
        SchedulesView::Form => {
            let form = match &state.modal {
                Some(Modal::Schedules(modal)) => modal.form.clone(),
                _ => None,
            };
            let Some(form) = form else {
                return layout;
            };
            let (mut lines, focus_range) = build_form_lines(state, &form, width);
            let total = lines.len();
            let height = content_area.height as usize;
            let max_scroll = total.saturating_sub(height);
            let scroll = match &mut state.modal {
                Some(Modal::Schedules(modal)) => {
                    let Some(form) = &mut modal.form else {
                        return layout;
                    };
                    let mut scroll = (form.scroll as usize).min(max_scroll);
                    if let Some((start, end)) = focus_range {
                        if start < scroll {
                            scroll = start;
                        } else if end > scroll + height {
                            scroll = end.saturating_sub(height).min(max_scroll);
                        }
                    }
                    form.scroll = scroll as u16;
                    scroll
                }
                _ => 0,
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
        && let Some(Modal::Schedules(modal)) = &state.modal
    {
        render_delete_confirm(frame, area, modal);
    }
    layout
}
