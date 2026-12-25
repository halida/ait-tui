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

pub(super) fn render_context_usage(frame: &mut Frame, area: Rect, state: &AppState) -> ModalLayout {
    use crate::client::protocol::ContextWindowLevel;

    let rect = centered_rect(area, 64, 17);
    let layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " Context Window · 当前 Agent 上下文与费用 ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .title_bottom(
            Line::from(Span::styled(
                " Esc / C / q 关闭 · u 查看账号额度 Usage ",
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
        None => {
            lines.push(Line::from(Span::styled(
                fit_text("当前 Agent 尚未上报上下文与费用数据。", width),
                Style::default().fg(Color::Gray),
            )));
            lines.push(Line::from(Span::styled(
                fit_text("旧版 daemon 或尚未完成首个回合时该信息为空。", width),
                Style::default().fg(Color::DarkGray),
            )));
        }
    }

    let max_lines = inner.height as usize;
    let footer = Line::from(Span::styled(
        fit_text("说明: 此处为当前 Agent 上下文与费用；按 u 查看账号额度 Usage", width),
        Style::default().fg(Color::DarkGray),
    ));
    if lines.len() + 2 <= max_lines {
        lines.push(Line::from(""));
        lines.push(footer);
    } else if lines.len() < max_lines {
        lines.push(footer);
    } else {
        lines.truncate(max_lines);
    }
    frame.render_widget(Paragraph::new(lines), inner);
    layout
}

