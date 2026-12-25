use super::*;

pub(super) fn render_new_agent(
    frame: &mut Frame,
    area: Rect,
    modal: &NewAgentModal,
    state: &AppState,
) -> ModalLayout {
    let desired_height = if modal.fork.is_some() { 26 } else { 23 };
    let rect = centered_rect(area, 76, desired_height);
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let title = if modal.fork.is_some() {
        " New Agent · Fork "
    } else {
        " New Agent "
    };
    let block = Block::bordered()
        .title(Span::styled(
            title,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }
    let width = inner.width as usize;
    let workspace_hint = state
        .current_workspace()
        .map(|w| format!("{} ({})", w.display_name(), w.id))
        .unwrap_or_else(|| "(no workspace)".to_owned());
    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(Span::styled(
        fit_text(&format!("Workspace: {workspace_hint}"), width),
        Style::default().fg(Color::Gray),
    )));
    if let Some(fork) = &modal.fork {
        lines.push(Line::from(Span::styled(
            fit_text(
                &format!(
                    "分叉来源: {} · 截至消息 “{}”",
                    fork.source_title, fork.boundary_preview
                ),
                width,
            ),
            Style::default().fg(Color::White),
        )));
        lines.push(Line::from(Span::styled(
            fit_text(&format!("新 Tab 标题: {}", fork.new_title), width),
            Style::default().fg(Color::Cyan),
        )));
    }

    // Provider / target Agent section
    if modal.fork.is_some() {
        let provider_label_style = if modal.focus == ModalFocus::Provider {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        lines.push(Line::from(Span::styled(
            "目标 Agent [Tab]",
            provider_label_style,
        )));
        if modal.fork_agents.is_empty() {
            lines.push(Line::from(Span::styled(
                "  (无可选 Agent)",
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            let window = 4usize;
            let start = modal
                .fork_agent_idx
                .saturating_sub(window.saturating_sub(1))
                .min(modal.fork_agents.len().saturating_sub(window));
            for (index, agent) in modal
                .fork_agents
                .iter()
                .enumerate()
                .skip(start)
                .take(window)
            {
                let selected = index == modal.fork_agent_idx;
                let text = format!(
                    "{} {}",
                    if selected { "❯" } else { " " },
                    agent.row_label()
                );
                let style = if selected {
                    let mut style = Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD);
                    if modal.focus != ModalFocus::Provider {
                        style = style.bg(Color::Black);
                    }
                    style
                } else {
                    Style::default().fg(Color::White)
                };
                let row_y = inner.y + lines.len() as u16;
                if row_y < inner.y + inner.height {
                    layout.provider_rows.push((row_y, index));
                }
                let mut line = Line::from(Span::styled(fit_text(&text, width), style));
                if state.is_hovered(&ClickKind::NewAgentProviderRow(index)) {
                    apply_line_hover_bg(&mut line, width, false);
                } else if selected && modal.focus == ModalFocus::Provider {
                    apply_selected_line(&mut line, width);
                }
                lines.push(line);
            }
        }
    } else {
        let provider_label_style = if modal.focus == ModalFocus::Provider {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        lines.push(Line::from(Span::styled(
            format!(
                "Provider [Tab]{}",
                if modal.providers_loading {
                    " loading…"
                } else if modal.providers_refreshing {
                    " refreshing…"
                } else {
                    ""
                }
            ),
            provider_label_style,
        )));
        if modal.providers.is_empty() {
            if !modal.desired_provider.is_empty() {
                let provider = &modal.desired_provider;
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("  ❯ {provider} (默认，加载中…)"), width),
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    "  (no providers loaded)",
                    Style::default().fg(Color::DarkGray),
                )));
            }
        } else {
            let window = 4usize;
            let start = modal
                .provider_idx
                .saturating_sub(window.saturating_sub(1))
                .min(modal.providers.len().saturating_sub(window));
            for (index, provider) in modal.providers.iter().enumerate().skip(start).take(window) {
                let selected = index == modal.provider_idx;
                let mark = if selected { "❯" } else { " " };
                let status = if provider.available {
                    "available".to_owned()
                } else {
                    format!(
                        "unavailable{}",
                        provider
                            .error
                            .as_deref()
                            .map(|e| format!(": {e}"))
                            .unwrap_or_default()
                    )
                };
                let text = format!("{mark} {} [{}]", provider.provider, status);
                let style = if selected {
                    let mut style = Style::default()
                        .fg(if provider.available {
                            Color::Green
                        } else {
                            Color::Red
                        })
                        .add_modifier(Modifier::BOLD);
                    if modal.focus != ModalFocus::Provider {
                        style = style.bg(Color::Black);
                    }
                    style
                } else if provider.available {
                    Style::default().fg(Color::White)
                } else {
                    Style::default().fg(Color::DarkGray)
                };
                let row_y = inner.y + lines.len() as u16;
                if row_y < inner.y + inner.height {
                    layout.provider_rows.push((row_y, index));
                }
                let mut line = Line::from(Span::styled(fit_text(&text, width), style));
                if state.is_hovered(&ClickKind::NewAgentProviderRow(index)) {
                    apply_line_hover_bg(&mut line, width, false);
                } else if selected && modal.focus == ModalFocus::Provider {
                    apply_selected_line(&mut line, width);
                }
                lines.push(line);
            }
        }
    }

    // Model section
    let model_label_style = if modal.focus == ModalFocus::Model {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    };
    let model_label = if modal.models_loading {
        "Model loading…".to_owned()
    } else if modal.fork.is_some() {
        format!("Model ({})", modal.desired_provider)
    } else if modal.models_refreshing {
        "Model refreshing…".to_owned()
    } else {
        "Model".to_owned()
    };
    lines.push(Line::from(Span::styled(model_label, model_label_style)));
    // Global model search input (matches across every available provider).
    let search_row_y = inner.y + lines.len() as u16;
    if search_row_y < inner.y + inner.height {
        layout.search_area = Some(Rect {
            x: inner.x,
            y: search_row_y,
            width: inner.width,
            height: 1,
        });
    }
    let mut search_style = if modal.focus == ModalFocus::Search {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    if state.is_hovered(&ClickKind::NewAgentSearchArea) {
        search_style = search_style.add_modifier(Modifier::UNDERLINED);
    }
    let search_text = if modal.focus == ModalFocus::Search {
        format!("  ⌕ {}█", modal.search_filter)
    } else if modal.search_filter.is_empty() {
        if modal.fork.is_some() {
            format!("  ⌕ Search models for {} [Tab]", modal.desired_provider)
        } else {
            "  ⌕ Search models across all providers [Tab]".to_owned()
        }
    } else {
        format!("  ⌕ {}", modal.search_filter)
    };
    lines.push(Line::from(Span::styled(
        fit_text(&search_text, width),
        search_style,
    )));
    if modal.focus == ModalFocus::Search {
        let matches = modal.global_matches(&state.provider_models_cache);
        if matches.is_empty() {
            lines.push(Line::from(Span::styled(
                fit_text("  (no matching models)", width),
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            let window = 4usize;
            let selected = modal.search_idx.min(matches.len() - 1);
            let start = selected
                .saturating_sub(window.saturating_sub(1))
                .min(matches.len().saturating_sub(window));
            for (index, (provider, model)) in matches.iter().enumerate().skip(start).take(window) {
                let is_selected = index == selected;
                let text = format!(
                    "{} [{}] {}",
                    if is_selected { "❯" } else { " " },
                    provider,
                    model.display()
                );
                let style = if is_selected {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                let row_y = inner.y + lines.len() as u16;
                if row_y < inner.y + inner.height {
                    layout.search_rows.push((row_y, index));
                }
                let mut line = Line::from(Span::styled(fit_text(&text, width), style));
                if state.is_hovered(&ClickKind::NewAgentSearchRow(index)) {
                    apply_line_hover_bg(&mut line, width, false);
                } else if is_selected {
                    apply_selected_line(&mut line, width);
                }
                lines.push(line);
            }
        }
    } else if let Some(error) = &modal.models_error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("  error: {error}"), width),
            Style::default().fg(Color::Red),
        )));
    } else if modal.models.is_empty() {
        if !modal.desired_model.is_empty() {
            let model = &modal.desired_model;
            lines.push(Line::from(Span::styled(
                fit_text(&format!("  ❯ {model} (默认)"), width),
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                "  (no models)",
                Style::default().fg(Color::DarkGray),
            )));
        }
    } else {
        let window = 4usize;
        let start = modal
            .model_idx
            .saturating_sub(window.saturating_sub(1))
            .min(modal.models.len().saturating_sub(window));
        for (index, model) in modal.models.iter().enumerate().skip(start).take(window) {
            let selected = index == modal.model_idx;
            let text = format!("{} {}", if selected { "❯" } else { " " }, model.display());
            let style = if selected {
                let mut style = Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD);
                if modal.focus != ModalFocus::Model {
                    style = style.bg(Color::Black);
                }
                style
            } else {
                Style::default().fg(Color::White)
            };
            let row_y = inner.y + lines.len() as u16;
            if row_y < inner.y + inner.height {
                layout.model_rows.push((row_y, index));
            }
            let mut line = Line::from(Span::styled(fit_text(&text, width), style));
            if state.is_hovered(&ClickKind::NewAgentModelRow(index)) {
                apply_line_hover_bg(&mut line, width, false);
            } else if selected && modal.focus == ModalFocus::Model {
                apply_selected_line(&mut line, width);
            }
            lines.push(line);
        }
    }

    if modal.fork.is_some() {
        lines.push(Line::from(Span::styled(
            fit_text("分叉上下文将在新 Tab 的下一条消息附带；Ctrl+S 开始获取上下文并创建 Agent。", width),
            Style::default().fg(Color::Gray),
        )));
    } else {
        // Prompt section
        let prompt_start_y = inner.y + lines.len() as u16;
        let prompt_hovered = state.is_hovered(&ClickKind::NewAgentPrompt);
        let mut prompt_label_style = if modal.focus == ModalFocus::Prompt {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        if prompt_hovered {
            prompt_label_style = prompt_label_style.add_modifier(Modifier::UNDERLINED);
        }
        lines.push(Line::from(Span::styled(
            "Initial Prompt",
            prompt_label_style,
        )));
        let prompt_text = modal.prompt.text();
        let prompt_cursor = modal.prompt.cursor().min(prompt_text.len());
        let cursor_line = prompt_text[..prompt_cursor].matches('\n').count();
        let lines_of_prompt: Vec<&str> = prompt_text.split('\n').collect();
        let available_prompt_lines = (inner.height as usize)
            .saturating_sub(lines.len() + 2)
            .clamp(1, 3);
        let start_prompt = if lines_of_prompt.len() > available_prompt_lines {
            cursor_line
                .saturating_sub(available_prompt_lines - 1)
                .min(lines_of_prompt.len() - available_prompt_lines)
        } else {
            0
        };
        let mut prompt_style = Style::default().fg(Color::DarkGray);
        if prompt_hovered {
            prompt_style = prompt_style.add_modifier(Modifier::UNDERLINED);
        }
        if prompt_text.is_empty() {
            if modal.focus == ModalFocus::Prompt {
                let base = Style::default().fg(Color::White).add_modifier(if prompt_hovered {
                    Modifier::UNDERLINED
                } else {
                    Modifier::empty()
                });
                let prefix = "  › ";
                let budget = width.saturating_sub(display_width(prefix)).max(1);
                let mut spans = vec![Span::styled(prefix, base)];
                spans.extend(cursor_line_spans("", 0, budget, base));
                lines.push(Line::from(spans));
            } else {
                lines.push(Line::from(Span::styled(
                    "  › (optional prompt)",
                    prompt_style,
                )));
            }
        } else {
            let mut line_start = 0usize;
            for (index, line) in lines_of_prompt.iter().enumerate() {
                if index >= start_prompt && index < start_prompt + available_prompt_lines {
                    let prefix = if index == 0 { "  › " } else { "    " };
                    let budget = width.saturating_sub(display_width(prefix)).max(1);
                    let mut style = Style::default().fg(Color::White);
                    if prompt_hovered {
                        style = style.add_modifier(Modifier::UNDERLINED);
                    }
                    if modal.focus == ModalFocus::Prompt && index == cursor_line {
                        let mut spans = vec![Span::styled(prefix, style)];
                        spans.extend(cursor_line_spans(
                            line,
                            prompt_cursor.saturating_sub(line_start),
                            budget,
                            style,
                        ));
                        lines.push(Line::from(spans));
                    } else {
                        let mut chosen = String::new();
                        let mut used = 0usize;
                        for ch in line.chars() {
                            let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                            if used + w > budget {
                                break;
                            }
                            chosen.push(ch);
                            used += w;
                        }
                        lines.push(Line::from(Span::styled(format!("{prefix}{chosen}"), style)));
                    }
                }
                line_start += line.len() + 1;
            }
        }

        let prompt_end_y = (inner.y + lines.len() as u16).min(inner.y + inner.height);
        if prompt_end_y > prompt_start_y {
            layout.prompt_area = Some(Rect {
                x: inner.x,
                y: prompt_start_y,
                width: inner.width,
                height: prompt_end_y - prompt_start_y,
            });
        }
    }

    if let Some(error) = &modal.error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    let hint = if modal.fork.is_some() {
        match modal.focus {
            ModalFocus::Provider | ModalFocus::Model => {
                "Tab 切换  ↑/↓ j/k PgUp/PgDn 选择目标 Agent/Model  Enter 下一步  Ctrl+S 分叉  Esc 取消"
            }
            ModalFocus::Search => {
                "输入模型名搜索 ↑/↓ PgUp/PgDn 选择  Enter 确认  Ctrl+S 分叉  Esc 取消"
            }
            ModalFocus::Prompt => "Tab 切换  Ctrl+S 分叉  Esc 取消",
        }
    } else {
        match modal.focus {
            ModalFocus::Provider | ModalFocus::Model => {
                "Tab 切换  ↑/↓ j/k PgUp/PgDn 选择  Enter 下一步  Ctrl+S 创建  Esc 取消"
            }
            ModalFocus::Search => {
                "输入模型名全局搜索 ↑/↓ PgUp/PgDn 选择  Enter 确认  Ctrl+S 创建  Esc 取消"
            }
            ModalFocus::Prompt => "输入 Prompt（Enter 换行）  Tab 切换  Ctrl+S 创建  Esc 取消",
        }
    };
    let max_lines = inner.height as usize;
    if lines.len() > max_lines {
        lines.truncate(max_lines);
    }
    if lines.len() < max_lines {
        lines.push(Line::from(Span::styled(
            fit_text(hint, width),
            Style::default().fg(Color::DarkGray),
        )));
    }
    frame.render_widget(Paragraph::new(lines), inner);
    layout
}

pub(super) fn format_grouped_u64(value: u64) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub(super) fn context_progress_bar(percent: f64, width: usize) -> String {
    let clamped = percent.clamp(0.0, 100.0);
    let filled = ((clamped / 100.0) * width as f64).round() as usize;
    let filled = filled.min(width);
    let mut bar = String::with_capacity(width * 3);
    for index in 0..width {
        bar.push(if index < filled { '█' } else { '░' });
    }
    bar
}

fn format_ms_seconds(ms: u64) -> String {
    format!("{:.2} s", ms as f64 / 1000.0)
}

fn prompt_breakdown_bar(
    fresh: u64,
    cache_read: u64,
    cache_write: u64,
    width: usize,
) -> Vec<Span<'static>> {
    let total = fresh.saturating_add(cache_read).saturating_add(cache_write);
    if total == 0 || width == 0 {
        return Vec::new();
    }
    let scale = |val: u64| ((val as f64 / total as f64) * width as f64).round() as usize;
    let mut read_w = scale(cache_read).min(width);
    let mut write_w = scale(cache_write).min(width.saturating_sub(read_w));
    let mut fresh_w = width.saturating_sub(read_w + write_w);
    if fresh > 0 && fresh_w == 0 {
        fresh_w = 1;
        if read_w > write_w && read_w > 0 {
            read_w -= 1;
        } else {
            write_w = write_w.saturating_sub(1);
        }
    }
    let mut spans = Vec::new();
    if fresh_w > 0 {
        spans.push(Span::styled("█".repeat(fresh_w), Style::default().fg(Color::Yellow)));
    }
    if read_w > 0 {
        spans.push(Span::styled("█".repeat(read_w), Style::default().fg(Color::Green)));
    }
    if write_w > 0 {
        spans.push(Span::styled("█".repeat(write_w), Style::default().fg(Color::Cyan)));
    }
    spans
}

fn push_last_usage_details(
    lines: &mut Vec<Line<'static>>,
    usage: &crate::client::protocol::AgentUsage,
    width: usize,
) {
    let mut detail_lines: Vec<Line<'static>> = Vec::new();
    if let Some(cost) = usage.positive_cost_usd() {
        detail_lines.push(Line::from(vec![
            Span::styled("会话费用:   ", Style::default().fg(Color::Gray)),
            Span::styled(
                crate::usage::format_usd_cost(cost),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
    }
    if let Some(input) = usage.input_tokens {
        detail_lines.push(Line::from(Span::styled(
            fit_text(
                &format!(
                    "Input:      {} ({})",
                    crate::usage::format_count(input),
                    format_grouped_u64(input),
                ),
                width,
            ),
            Style::default().fg(Color::White),
        )));
    }
    if let Some(cached) = usage.cached_input_tokens {
        let cache_rate = usage
            .input_tokens
            .filter(|&input| input > 0)
            .map(|input| {
                let ratio = (cached as f64 / input as f64).clamp(0.0, 1.0);
                format!(" · 缓存 {}", crate::usage::format_cost_hit_rate(ratio))
            })
            .unwrap_or_default();
        detail_lines.push(Line::from(Span::styled(
            fit_text(
                &format!(
                    "Cached:     {} ({}){cache_rate}",
                    crate::usage::format_count(cached),
                    format_grouped_u64(cached),
                ),
                width,
            ),
            Style::default().fg(Color::Cyan),
        )));
    }
    if let Some(output) = usage.output_tokens {
        detail_lines.push(Line::from(Span::styled(
            fit_text(
                &format!(
                    "Output:     {} ({})",
                    crate::usage::format_count(output),
                    format_grouped_u64(output),
                ),
                width,
            ),
            Style::default().fg(Color::White),
        )));
    }
    if !detail_lines.is_empty() {
        lines.push(Line::from(""));
        lines.extend(detail_lines);
    }
}

pub(super) fn render_context_usage(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
) -> ModalLayout {
    use crate::client::protocol::ContextWindowLevel;

    let (supported, loading, stats, error, scroll) = match &state.modal {
        Some(Modal::ContextUsage(modal)) => (
            modal.supported,
            modal.loading,
            modal.data.clone(),
            modal.error.clone(),
            modal.scroll,
        ),
        _ => (false, false, None, None, 0),
    };
    let desired_height = if supported { 24 } else { 17 };
    let rect = centered_rect(area, 64, desired_height);
    let layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let bottom_hint = if supported {
        " Esc / C / q 关闭 · r 刷新 · ↑↓ 滚动 · u 账号额度 "
    } else {
        " Esc / C / q 关闭 · u 查看账号额度 Usage "
    };
    let block = Block::bordered()
        .title(Span::styled(
            " Context Window · 当前 Agent 上下文与费用 ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .title_bottom(
            Line::from(Span::styled(
                bottom_hint,
                Style::default().fg(Color::DarkGray),
            ))
            .right_aligned(),
        )
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }

    let width = inner.width as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let Some(agent) = state.current_agent() else {
        lines.push(Line::from(Span::styled(
            fit_text("未选中 Agent", width),
            Style::default().fg(Color::DarkGray),
        )));
        frame.render_widget(Paragraph::new(lines), inner);
        return layout;
    };

    let model_text = match agent.model.as_deref() {
        Some(model) => format!("{} · {}", agent.provider, model),
        None => agent.provider.clone(),
    };
    lines.push(Line::from(vec![
        Span::styled(
            fit_text(&agent.display_title(), width / 2),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", Style::default()),
        Span::styled(
            fit_text(&model_text, width.saturating_sub(width / 2 + 2)),
            Style::default().fg(Color::Cyan),
        ),
    ]));
    lines.push(Line::from(""));

    let usage = agent.last_usage.as_ref().filter(|u| u.has_any_detail());
    match usage {
        Some(usage) => {
            if let (Some(pct), Some(used), Some(max)) = (
                usage.context_window_percentage(),
                usage.context_window_used_tokens,
                usage.context_window_max_tokens,
            ) {
                let level = usage
                    .context_window_level()
                    .unwrap_or(ContextWindowLevel::Normal);
                let color = match level {
                    ContextWindowLevel::Critical => Color::Red,
                    ContextWindowLevel::High => Color::Yellow,
                    ContextWindowLevel::Normal => Color::Green,
                };
                let bar_width = width.saturating_sub(20).clamp(8, 28);
                let bar = context_progress_bar(pct, bar_width);
                let pct_text = crate::usage::format_pct(pct);
                lines.push(Line::from(vec![
                    Span::styled("上下文占用: ", Style::default().fg(Color::Gray)),
                    Span::styled(bar, Style::default().fg(color)),
                    Span::styled(
                        format!(" {pct_text}"),
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                ]));
                lines.push(Line::from(Span::styled(
                    fit_text(
                        &format!(
                            "Tokens:     {} / {} ({} / {})",
                            crate::usage::format_count(used),
                            crate::usage::format_count(max),
                            format_grouped_u64(used),
                            format_grouped_u64(max),
                        ),
                        width,
                    ),
                    Style::default().fg(Color::White),
                )));
                let remaining = max.saturating_sub(used);
                lines.push(Line::from(Span::styled(
                    fit_text(
                        &format!(
                            "剩余窗口:   {} ({})",
                            crate::usage::format_count(remaining),
                            format_grouped_u64(remaining),
                        ),
                        width,
                    ),
                    Style::default().fg(Color::Gray),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    fit_text("上下文窗口: 暂无数据（未上报窗口大小）", width),
                    Style::default().fg(Color::DarkGray),
                )));
            }
            if !supported {
                push_last_usage_details(&mut lines, usage, width);
            }
        }
        None if !supported => {
            lines.push(Line::from(Span::styled(
                fit_text("当前 Agent 尚未上报上下文与费用数据。", width),
                Style::default().fg(Color::Gray),
            )));
            lines.push(Line::from(Span::styled(
                fit_text("旧版 daemon 或尚未完成首个回合时该信息为空。", width),
                Style::default().fg(Color::DarkGray),
            )));
        }
        None => {}
    }

    if supported {
        if usage.is_some() {
            lines.push(Line::from(""));
        }
        if loading && stats.is_none() {
            lines.push(Line::from(Span::styled(
                fit_text("加载会话统计中…", width),
                Style::default().fg(Color::Gray),
            )));
        } else if let Some(err) = error.as_deref()
            && stats.is_none()
        {
            lines.push(Line::from(Span::styled(
                fit_text(&format!("会话统计加载失败: {err}（按 r 重试）"), width),
                Style::default().fg(Color::Red),
            )));
            if let Some(usage) = usage {
                push_last_usage_details(&mut lines, usage, width);
            }
        } else if let Some(stats) = &stats {
            if stats.calls == 0 {
                lines.push(Line::from(Span::styled(
                    fit_text("当前会话暂无调用统计", width),
                    Style::default().fg(Color::DarkGray),
                )));
            } else {
                let prefix = if stats.partial { "≥ " } else { "" };
                let header = if loading {
                    "会话用量 (刷新中…)"
                } else {
                    "会话用量"
                };
                lines.push(Line::from(Span::styled(
                    header,
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                )));
                if stats.partial && !stats.running {
                    lines.push(Line::from(Span::styled(
                        fit_text("统计不完整（部分调用缺少完整记录）", width),
                        Style::default().fg(Color::Yellow),
                    )));
                }
                let req_part = stats
                    .requests
                    .map(|r| format!(" · 请求 {prefix}{}", format_grouped_u64(r)))
                    .unwrap_or_default();
                lines.push(Line::from(Span::styled(
                    fit_text(
                        &format!("调用:       {}{req_part}", format_grouped_u64(stats.calls)),
                        width,
                    ),
                    Style::default().fg(Color::White),
                )));

                if let Some(total) = stats.total_prompt_tokens() {
                    lines.push(Line::from(Span::styled(
                        fit_text(
                            &format!(
                                "总输入:     {prefix}{} ({})",
                                crate::usage::format_count(total),
                                format_grouped_u64(total),
                            ),
                            width,
                        ),
                        Style::default().fg(Color::White),
                    )));
                    if !stats.partial
                        && total > 0
                        && let (Some(fresh), Some(read), Some(write)) = (
                            stats.input_tokens,
                            stats.cache_read_tokens,
                            stats.cache_write_tokens,
                        )
                    {
                        let bar_width = width.saturating_sub(14).clamp(10, 34);
                        let mut bar_line = vec![Span::styled("            ", Style::default())];
                        bar_line.extend(prompt_breakdown_bar(fresh, read, write, bar_width));
                        lines.push(Line::from(bar_line));
                    }
                }
                if let Some(input) = stats.input_tokens {
                    lines.push(Line::from(Span::styled(
                        fit_text(
                            &format!(
                                "Fresh Input: {prefix}{} ({})",
                                crate::usage::format_count(input),
                                format_grouped_u64(input),
                            ),
                            width,
                        ),
                        Style::default().fg(Color::Yellow),
                    )));
                }
                if let Some(read) = stats.cache_read_tokens {
                    let hit = stats
                        .cache_hit_rate()
                        .map(|rate| format!(" · 命中 {:.1}%", rate * 100.0))
                        .unwrap_or_default();
                    lines.push(Line::from(Span::styled(
                        fit_text(
                            &format!(
                                "Cache Read:  {prefix}{} ({}){hit}",
                                crate::usage::format_count(read),
                                format_grouped_u64(read),
                            ),
                            width,
                        ),
                        Style::default().fg(Color::Green),
                    )));
                }
                if let Some(write) = stats.cache_write_tokens {
                    let h1 = stats
                        .cache_write_1h_tokens
                        .filter(|&v| v > 0)
                        .map(|v| format!(" (1h: {})", crate::usage::format_count(v)))
                        .unwrap_or_default();
                    lines.push(Line::from(Span::styled(
                        fit_text(
                            &format!(
                                "Cache Write: {prefix}{} ({}){h1}",
                                crate::usage::format_count(write),
                                format_grouped_u64(write),
                            ),
                            width,
                        ),
                        Style::default().fg(Color::Cyan),
                    )));
                }
                if let Some(output) = stats.output_tokens {
                    lines.push(Line::from(Span::styled(
                        fit_text(
                            &format!(
                                "Output:      {prefix}{} ({})",
                                crate::usage::format_count(output),
                                format_grouped_u64(output),
                            ),
                            width,
                        ),
                        Style::default().fg(Color::White),
                    )));
                }
                if let Some(reasoning) = stats.reasoning_tokens {
                    lines.push(Line::from(Span::styled(
                        fit_text(
                            &format!(
                                "Reasoning:   {prefix}{} ({})",
                                crate::usage::format_count(reasoning),
                                format_grouped_u64(reasoning),
                            ),
                            width,
                        ),
                        Style::default().fg(Color::Gray),
                    )));
                }
                if let Some(cost) = stats.reported_cost_usd {
                    lines.push(Line::from(vec![
                        Span::styled("会话费用:    ", Style::default().fg(Color::Gray)),
                        Span::styled(
                            format!("{prefix}${cost:.4}"),
                            Style::default()
                                .fg(Color::Yellow)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]));
                }
                if let Some(child) = stats.child_tokens {
                    let child_prefix = if stats.running || stats.child_partial || stats.partial {
                        "≥ "
                    } else {
                        ""
                    };
                    lines.push(Line::from(Span::styled(
                        fit_text(
                            &format!(
                                "子 Agent:    {child_prefix}{} ({})",
                                crate::usage::format_count(child),
                                format_grouped_u64(child),
                            ),
                            width,
                        ),
                        Style::default().fg(Color::Magenta),
                    )));
                }

                // Turn speed & latency section
                let mut turn_lines: Vec<Line<'static>> = Vec::new();
                if let (Some(sample), Some(tps)) =
                    (stats.generation.as_ref(), stats.generation_tok_per_sec())
                {
                    let label = if sample.content_only {
                        "正文速度"
                    } else {
                        "生成速度"
                    };
                    let partial_reqs = stats
                        .turn_requests
                        .filter(|&total_reqs| sample.requests < total_reqs)
                        .map(|total_reqs| format!(" ({}/{total_reqs})", sample.requests))
                        .unwrap_or_default();
                    turn_lines.push(Line::from(Span::styled(
                        fit_text(&format!("{label}:   ≈ {tps:.1} tok/s{partial_reqs}"), width),
                        Style::default()
                            .fg(Color::Green)
                            .add_modifier(Modifier::BOLD),
                    )));
                } else if let Some(tps) = stats.request_tok_per_sec() {
                    turn_lines.push(Line::from(Span::styled(
                        fit_text(&format!("请求吞吐:   {tps:.1} tok/s"), width),
                        Style::default()
                            .fg(Color::Green)
                            .add_modifier(Modifier::BOLD),
                    )));
                }
                if let Some(ms) = stats.first_token_ms {
                    turn_lines.push(Line::from(Span::styled(
                        fit_text(&format!("首 Token:   {}", format_ms_seconds(ms)), width),
                        Style::default().fg(Color::White),
                    )));
                }
                if let Some(ms) = stats.first_text_ms {
                    turn_lines.push(Line::from(Span::styled(
                        fit_text(&format!("首文本:     {}", format_ms_seconds(ms)), width),
                        Style::default().fg(Color::White),
                    )));
                }
                if let Some(ms) = stats.duration_ms {
                    turn_lines.push(Line::from(Span::styled(
                        fit_text(&format!("总耗时:     {}", format_ms_seconds(ms)), width),
                        Style::default().fg(Color::White),
                    )));
                }
                if !turn_lines.is_empty() {
                    lines.push(Line::from(""));
                    lines.push(Line::from(Span::styled(
                        if stats.running { "当前回合" } else { "最近回合" },
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    )));
                    lines.extend(turn_lines);
                }
            }
        }
    }

    let max_lines = inner.height as usize;
    let footer = Line::from(Span::styled(
        fit_text("说明: 此处为当前 Agent 上下文与费用；按 u 查看账号额度 Usage", width),
        Style::default().fg(Color::DarkGray),
    ));
    if !supported {
        if lines.len() + 2 <= max_lines {
            lines.push(Line::from(""));
            lines.push(footer);
        } else if lines.len() < max_lines {
            lines.push(footer);
        } else {
            lines.truncate(max_lines);
        }
        frame.render_widget(Paragraph::new(lines), inner);
        return layout;
    }

    lines.push(Line::from(""));
    lines.push(footer);
    let max_scroll = lines.len().saturating_sub(max_lines) as u16;
    let clamped_scroll = scroll.min(max_scroll);
    if let Some(Modal::ContextUsage(modal)) = &mut state.modal {
        modal.scroll = clamped_scroll;
    }
    frame.render_widget(Paragraph::new(lines).scroll((clamped_scroll, 0)), inner);
    layout
}

