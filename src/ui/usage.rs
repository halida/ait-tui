use chrono::{DateTime, Utc};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::state::{AppState, Modal, ModalLayout, UsageModal};
use crate::ui::apply_selected_line;
use crate::ui::composer::display_width;
use crate::ui::sidebar::fit_text;
use crate::usage::{
    self, UsageContent, UsageDisplayAs, UsageHistory, UsageLedgerRow, UsageRange, UsageReport,
    UsageTone,
};

fn usage_rect(area: Rect) -> Rect {
    let width = area
        .width
        .saturating_sub(4)
        .min(100)
        .max(10.min(area.width))
        .min(area.width);
    let height = area
        .height
        .saturating_sub(2)
        .min(46)
        .max(6.min(area.height))
        .min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

pub(crate) fn tone_color(tone: UsageTone) -> Color {
    match tone {
        UsageTone::Default => Color::Gray,
        UsageTone::Ok => Color::Green,
        UsageTone::Warning => Color::Yellow,
        UsageTone::Danger => Color::Red,
    }
}

fn progress_bar(percent: f64, width: usize) -> String {
    let filled = ((usage::clamp_pct(percent) / 100.0) * width as f64).round() as usize;
    let mut bar = String::new();
    for index in 0..width {
        bar.push(if index < filled { '█' } else { '░' });
    }
    bar
}

/// Compact bottom-right status indicators: each pinned window as a unique
/// account tag, one-cell braille percentage glyph, and (when space allows)
/// the window's short label, e.g. `CO ⠇ wk`.
pub fn status_badge_spans(
    state: &AppState,
    show_period: bool,
) -> Option<(Vec<Span<'static>>, usize)> {
    if !state.settings.usage.show_status_badge {
        return None;
    }
    if !state.connection.is_connected() || !state.supports_usage_list() {
        return None;
    }
    let list = state.usage.list.as_ref()?;
    let badges = usage::resolve_usage_badges(
        list,
        state.usage.display_as,
        state.usage.pins.as_deref(),
    );
    if badges.is_empty() {
        return None;
    }
    let mut spans = Vec::new();
    for (index, badge) in badges.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("  "));
        }
        let color = tone_color(badge.tone);
        spans.push(Span::styled(
            format!("{} ", badge.account),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(
            usage::percent_glyph(badge.percent).to_string(),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ));
        if show_period
            && let Some(period) = badge.period.as_deref()
        {
            let period = fit_text(period, 4);
            if !period.is_empty() {
                spans.push(Span::raw(" "));
                spans.push(Span::styled(period, Style::default().fg(Color::DarkGray)));
            }
        }
    }
    let width = spans
        .iter()
        .map(|span| display_width(&span.content))
        .sum::<usize>();
    Some((spans, width))
}

fn section_line(title: &str) -> Line<'static> {
    Line::from(Span::styled(
        format!("▍{title}"),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    ))
}

fn dim_line(text: String) -> Line<'static> {
    Line::from(Span::styled(text, Style::default().fg(Color::DarkGray)))
}

fn error_line(text: String) -> Line<'static> {
    Line::from(Span::styled(text, Style::default().fg(Color::Red)))
}

fn two_column(
    left: String,
    right: String,
    width: usize,
    left_style: Style,
    right_style: Style,
) -> Line<'static> {
    let width = width.max(8);
    let right = fit_text(&right, width / 2);
    let right_width = display_width(&right);
    let left_max = width.saturating_sub(right_width.saturating_add(1)).max(1);
    let left = fit_text(&left, left_max);
    let left_width = display_width(&left);
    let gap = width
        .saturating_sub(left_width.saturating_add(right_width))
        .max(1);
    Line::from(vec![
        Span::styled(left, left_style),
        Span::raw(" ".repeat(gap)),
        Span::styled(right, right_style),
    ])
}

fn highlight_selected_line(line: &mut Line<'static>, width: usize) {
    apply_selected_line(line, width);
}

fn wrap_parts(prefix: &str, parts: &[String], width: usize) -> Vec<String> {
    let prefix_width = display_width(prefix);
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = prefix_width;
    for part in parts {
        let separator = if current.is_empty() { 0 } else { 3 };
        let available = width.saturating_sub(prefix_width + used + separator).max(1);
        let fitted = fit_text(part, available);
        let part_width = display_width(&fitted);
        if !current.is_empty() && prefix_width + used + separator + part_width > width {
            lines.push(format!("{prefix}{current}"));
            current = String::new();
            used = prefix_width;
        }
        if !current.is_empty() {
            current.push_str(" · ");
            used += 3;
        }
        current.push_str(&fitted);
        used += display_width(&fitted);
    }
    if !current.is_empty() {
        lines.push(format!("{prefix}{current}"));
    }
    lines
}

struct UsageContentCtx<'a> {
    list_fetched_at: &'a str,
    display_as: UsageDisplayAs,
    pins: &'a [usage::UsagePin],
    selected: Option<&'a usage::UsagePin>,
    width: usize,
    now: DateTime<Utc>,
}

fn push_report(
    lines: &mut Vec<Line<'static>>,
    report: &UsageReport,
    ctx: &UsageContentCtx<'_>,
    selected_line: &mut Option<usize>,
) {
    let content = report.content();
    let retained = report.retained();
    let mut header = vec![Span::styled(
        format!("  {}", report.display_name),
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    )];
    if let Some(plan) = content.plan_label.as_deref() {
        header.push(Span::styled(
            format!("  [{plan}]"),
            Style::default().fg(Color::Yellow),
        ));
    }
    if let Some(account) = report.account_label.as_deref() {
        header.push(Span::styled(
            format!("  {account}"),
            Style::default().fg(Color::Gray),
        ));
    }
    if !report.available() {
        let status = if report.status == "error" {
            "error"
        } else {
            "unavailable"
        };
        header.push(Span::styled(
            format!("  ● {status}"),
            Style::default().fg(Color::Red),
        ));
    }
    lines.push(Line::from(header));

    let mut meta = Vec::new();
    if let Some(source) = report.source_label.as_deref() {
        meta.push(source.to_owned());
    }
    let freshness = usage::format_freshness(
        report.resolved_successful_at(ctx.list_fetched_at),
        report
            .fetched_at
            .as_deref()
            .or(Some(ctx.list_fetched_at)),
        retained,
        ctx.now,
    );
    meta.push(freshness);
    lines.push(dim_line(fit_text(
        &format!("    {}", meta.join(" · ")),
        ctx.width,
    )));

    for message in report.messages(ctx.now) {
        lines.push(error_line(fit_text(
            &format!("    ! {message}"),
            ctx.width,
        )));
    }

    push_content(
        lines,
        &report.provider_id,
        &content,
        retained,
        ctx,
        selected_line,
    );
}

fn push_content(
    lines: &mut Vec<Line<'static>>,
    provider_id: &str,
    content: &UsageContent,
    retained: bool,
    ctx: &UsageContentCtx<'_>,
    selected_line: &mut Option<usize>,
) {
    let width = ctx.width;
    let now = ctx.now;
    for window in &content.windows {
        let pin = usage::UsagePin {
            provider_id: provider_id.to_owned(),
            window_id: window.id.clone(),
        };
        let is_selected = ctx.selected == Some(&pin);
        let is_pinned = ctx.pins.contains(&pin);
        if is_selected && selected_line.is_none() {
            *selected_line = Some(lines.len());
        }
        let tone = window.tone();
        let color = tone_color(tone);
        let value = window
            .display_percent(ctx.display_as)
            .map(|value| usage::format_display_pct(value, ctx.display_as))
            .unwrap_or_else(|| "—".to_owned());
        let reset = usage::format_reset_label(
            window.resets_at.as_deref(),
            retained,
            window.short_label.as_deref(),
            now,
        );
        let trailing = if window.runs_out_at.is_some() && window.shortfall_pct.is_some() {
            usage::format_run_out_label(window.runs_out_at.as_deref(), now).or(reset)
        } else {
            reset
        };
        let cursor = if is_selected { '❯' } else { ' ' };
        let star = if is_pinned { '★' } else { ' ' };
        let label_style = if is_selected {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        let mut label_line = two_column(
            format!("  {cursor}{star} {}", window.label),
            value,
            width,
            label_style,
            Style::default()
                .fg(color)
                .add_modifier(Modifier::BOLD),
        );
        if is_selected {
            highlight_selected_line(&mut label_line, width);
        }
        lines.push(label_line);
        let bar = progress_bar(window.used_percent().unwrap_or(0.0), 14);
        let mut spans = vec![
            Span::raw("    "),
            Span::styled(bar, Style::default().fg(color)),
        ];
        if let Some(trailing) = trailing {
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                trailing,
                Style::default().fg(Color::DarkGray),
            ));
        }
        let mut bar_line = Line::from(spans);
        if is_selected {
            highlight_selected_line(&mut bar_line, width);
        }
        lines.push(bar_line);
    }

    for balance in &content.balances {
        let (amount, used_pct, tone) = balance.resolve();
        let color = tone_color(tone);
        let reset = usage::format_reset_label(balance.resets_at.as_deref(), retained, None, now);
        let value = match reset {
            Some(reset) => format!("{amount} · {reset}"),
            None => amount,
        };
        lines.push(two_column(
            format!("    {}", balance.label),
            value,
            width,
            Style::default().fg(Color::Gray),
            Style::default().fg(color),
        ));
        if let Some(percent) = used_pct {
            lines.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(progress_bar(percent, 14), Style::default().fg(color)),
            ]));
        }
    }

    for detail in &content.details {
        let color = detail.tone.map(tone_color).unwrap_or(Color::White);
        lines.push(two_column(
            format!("    {}", detail.label),
            detail.value.clone(),
            width,
            Style::default().fg(Color::Gray),
            Style::default().fg(color),
        ));
    }
    if content.windows.is_empty() && content.balances.is_empty() && content.details.is_empty() {
        lines.push(dim_line("    (no usage details)".to_owned()));
    }
}

fn push_ledger_table(
    lines: &mut Vec<Line<'static>>,
    title: &str,
    rows: &[UsageLedgerRow],
    total_tokens: Option<u64>,
    label: impl Fn(&UsageLedgerRow) -> String,
    width: usize,
) {
    if rows.is_empty() {
        return;
    }
    lines.push(Line::from(Span::styled(
        format!("  {title}"),
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    for row in rows {
        let tokens = row.total_tokens();
        let share = total_tokens
            .filter(|total| *total > 0)
            .map(|total| tokens as f64 / total as f64 * 100.0);
        let right = match share {
            Some(share) => format!(
                "{} tokens  ({})",
                usage::format_count(tokens),
                usage::format_pct(share)
            ),
            None => format!("{} tokens", usage::format_count(tokens)),
        };
        lines.push(two_column(
            format!("    {}", label(row)),
            right,
            width,
            Style::default().fg(Color::White),
            Style::default().fg(Color::White),
        ));
        let mut parts = vec![format!("{} calls", usage::format_count(row.calls))];
        if row.failed_calls > 0 {
            parts.push(format!(
                "{} failed",
                usage::format_count(row.failed_calls)
            ));
        }
        parts.push(format!("{} requests", usage::format_count(row.requests)));
        parts.push(format!("in {}", usage::format_count(row.input_tokens)));
        parts.push(format!("out {}", usage::format_count(row.output_tokens)));
        parts.push(format!(
            "cache read {}",
            usage::format_count(row.cache_read_tokens)
        ));
        parts.push(format!(
            "cache write {}",
            usage::format_count(row.cache_write_tokens)
        ));
        if let Some(rate) = row.cache_hit_rate() {
            parts.push(format!("cache hit {}", usage::format_cost_hit_rate(rate)));
        }
        if let Some(cost) = row.reported_cost() {
            parts.push(format!("reported cost {cost}"));
        }
        for line in wrap_parts("      ", &parts, width) {
            lines.push(dim_line(line));
        }
    }
}

fn push_history(lines: &mut Vec<Line<'static>>, modal: &UsageModal, width: usize) {
    let mut header = vec![
        Span::styled(
            "▍Usage History  ",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    for range in [UsageRange::Hours24, UsageRange::Days7, UsageRange::Days30] {
        let selected = range == modal.range;
        let style = if selected {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        header.push(Span::styled(format!(" {} ", range.label()), style));
        header.push(Span::raw(" "));
    }
    header.push(Span::styled(
        " (1/2/3 / Tab)",
        Style::default().fg(Color::DarkGray),
    ));
    lines.push(Line::from(header));

    if let Some(error) = modal.ledger_error.as_deref() {
        if error.contains("unsupported_capability") {
            lines.push(dim_line(
                "  This host does not record usage history.".to_owned(),
            ));
        } else {
            lines.push(error_line(fit_text(
                &format!("  ! Cannot load usage history: {error}"),
                width,
            )));
        }
    }
    let Some(summary) = modal.ledger.as_ref() else {
        if modal.ledger_loading {
            lines.push(dim_line("  Loading usage history…".to_owned()));
        }
        return;
    };
    let history: UsageHistory = summary.history();
    if history.is_empty() {
        lines.push(dim_line(
            "  No token usage in this period.".to_owned(),
        ));
        return;
    }
    let totals = &history.totals;
    let mut total_parts = vec![
        format!("Tokens {}", usage::format_count(totals.total_tokens())),
        format!("Calls {}", usage::format_count(totals.calls)),
    ];
    if totals.failed_calls > 0 {
        total_parts.push(format!(
            "{} failed",
            usage::format_count(totals.failed_calls)
        ));
    }
    total_parts.push(format!(
        "Requests {}",
        usage::format_count(totals.requests)
    ));
    if let Some(rate) = totals.cache_hit_rate() {
        total_parts.push(format!("Cache hit {}", usage::format_cost_hit_rate(rate)));
    }
    if let Some(cost) = totals.reported_cost() {
        total_parts.push(format!("Reported cost {cost}"));
    }
    for line in wrap_parts("  ", &total_parts, width) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )));
    }
    if let Some(since) = history.recorded_since {
        lines.push(dim_line(format!(
            "  Usage history starts {}; nothing earlier is recorded.",
            usage::format_ledger_date(since)
        )));
    }
    let total_tokens = totals.total_tokens();
    push_ledger_table(
        lines,
        "By Provider",
        &history.by_provider,
        Some(total_tokens),
        |row| row.provider.clone().unwrap_or_else(|| "unknown".to_owned()),
        width,
    );
    push_ledger_table(
        lines,
        "By Model",
        &history.by_model,
        Some(total_tokens),
        |row| {
            let provider = row.provider.as_deref().unwrap_or("unknown");
            let model = row.model.as_deref().unwrap_or("unknown model");
            format!("{provider} · {model}")
        },
        width,
    );
    push_ledger_table(
        lines,
        "By Day",
        &history.by_day,
        None,
        |row| {
            row.day
                .as_deref()
                .map(usage::format_ledger_day)
                .unwrap_or_else(|| "unknown day".to_owned())
        },
        width,
    );
}

fn build_lines(
    state: &AppState,
    width: usize,
    now: DateTime<Utc>,
) -> (Vec<Line<'static>>, Option<usize>) {
    let mut lines = Vec::new();
    let mut selected_line = None;
    let Some(Modal::Usage(modal)) = state.modal.as_ref() else {
        return (lines, selected_line);
    };
    lines.push(section_line("Plan Usage"));

    if !state.connection.is_connected() {
        lines.push(dim_line("  Connect to the host to view usage.".to_owned()));
        return (lines, selected_line);
    }
    if !modal.supports_list {
        lines.push(dim_line("  Update the host to view usage.".to_owned()));
        return (lines, selected_line);
    }

    let usage_state = &state.usage;
    if let Some(error) = usage_state.list_error.as_deref() {
        lines.push(error_line(fit_text(
            &format!("  ! Cannot load usage: {error}"),
            width,
        )));
    }
    match usage_state.list.as_ref() {
        Some(list) if !list.reports.is_empty() => {
            let pins = usage::effective_usage_pins(
                list,
                usage_state.pins.as_deref(),
                usage_state.display_as,
            );
            let ctx = UsageContentCtx {
                list_fetched_at: &list.fetched_at,
                display_as: usage_state.display_as,
                pins: &pins,
                selected: usage_state.selected_window.as_ref(),
                width,
                now,
            };
            for (index, report) in list.reports.iter().enumerate() {
                if index > 0 {
                    lines.push(Line::from(""));
                }
                push_report(&mut lines, report, &ctx, &mut selected_line);
            }
        }
        Some(_) => {
            if !usage_state.list_loading && !usage_state.list_refreshing {
                lines.push(dim_line("  No usage data.".to_owned()));
            }
        }
        None if usage_state.list_loading || usage_state.list_refreshing => {
            lines.push(dim_line("  Loading usage…".to_owned()));
        }
        None if usage_state.list_error.is_none() => {
            lines.push(dim_line("  No usage data.".to_owned()));
        }
        None => {}
    }

    if modal.supports_ledger {
        lines.push(Line::from(""));
        push_history(&mut lines, modal, width);
    }
    (lines, selected_line)
}

pub fn render_usage(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
) -> ModalLayout {
    let rect = usage_rect(area);
    let layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let busy = matches!(
        state.modal.as_ref(),
        Some(Modal::Usage(modal))
            if state.usage.list_refreshing || modal.ledger_loading
    );
    let mut title = String::from(" Usage ");
    if busy {
        title.push_str("· loading… ");
    }
    let base = Block::bordered()
        .title(Span::styled(
            title,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = base.inner(rect);
    if inner.width == 0 || inner.height == 0 {
        frame.render_widget(base, rect);
        return layout;
    }
    let width = inner.width as usize;
    let (mut lines, selected_line) = build_lines(state, width, Utc::now());
    let total_lines = lines.len();
    let height = inner.height as usize;
    let max_scroll = total_lines.saturating_sub(height);
    let scroll = match &mut state.modal {
        Some(Modal::Usage(modal)) => {
            let mut clamped = (modal.scroll as usize).min(max_scroll);
            if modal.follow_selection
                && let Some(line) = selected_line
            {
                if line < clamped {
                    clamped = line;
                } else if line >= clamped + height {
                    clamped = (line + 1).saturating_sub(height).min(max_scroll);
                }
                modal.follow_selection = false;
            }
            modal.scroll = clamped as u16;
            clamped
        }
        _ => 0,
    };
    let hint = if max_scroll > 0 {
        format!(
            " {}-{} / {} · Esc 关闭 · ↑↓/j/k 选择 · Space pin · PgUp/PgDn 翻页 · r 刷新 · t 已用/剩余 · 1/2/3 周期 ",
            scroll + 1,
            (scroll + height).min(total_lines),
            total_lines
        )
    } else {
        " Esc 关闭 · ↑↓/j/k 选择 · Space pin · r 刷新 · t 已用/剩余 · 1/2/3 周期 ".to_owned()
    };
    let block = base.title_bottom(
        Line::from(Span::styled(
            fit_text(&hint, width),
            Style::default().fg(Color::DarkGray),
        ))
        .right_aligned(),
    );
    frame.render_widget(block, rect);
    let visible: Vec<Line<'static>> = lines.drain(scroll..).take(height).collect();
    frame.render_widget(Paragraph::new(visible), inner);
    layout
}
