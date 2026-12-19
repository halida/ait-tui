use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::state::{AppState, Modal, ModalFocus, ModalLayout, NewAgentModal, PickerModal};
use crate::ui::composer::display_width;
use crate::ui::sidebar::fit_text;

fn centered_rect(area: Rect, max_width: u16, max_height: u16) -> Rect {
    let width = area
        .width
        .saturating_sub(4)
        .min(max_width)
        .max(10.min(area.width));
    let height = area
        .height
        .saturating_sub(4)
        .min(max_height)
        .max(6.min(area.height));
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width: width.min(area.width),
        height: height.min(area.height),
    }
}

pub fn render_modal(frame: &mut Frame, area: Rect, state: &AppState) -> Option<ModalLayout> {
    let modal = state.modal.as_ref()?;
    match modal {
        Modal::Help => Some(render_help(frame, area)),
        Modal::NewAgent(modal) => Some(render_new_agent(frame, area, modal, state)),
        Modal::Picker(modal) => Some(render_picker(frame, area, modal)),
    }
}

fn render_picker(frame: &mut Frame, area: Rect, modal: &PickerModal) -> ModalLayout {
    let rect = centered_rect(area, 72, 20);
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            format!(" {} ", modal.title),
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
    let mut lines: Vec<Line<'static>> = Vec::new();
    let filter_line = if modal.filter.is_empty() {
        "Filter: (type to filter…)"
    } else {
        modal.filter.as_str()
    };
    lines.push(Line::from(vec![
        Span::styled(
            if modal.filter.is_empty() {
                fit_text(filter_line, width)
            } else {
                fit_text(&format!("Filter: {}█", modal.filter), width)
            },
            if modal.filter.is_empty() {
                Style::default().fg(Color::DarkGray)
            } else {
                Style::default().fg(Color::Yellow)
            },
        ),
    ]));

    if modal.loading {
        lines.push(Line::from(Span::styled(
            "  Loading options…",
            Style::default().fg(Color::Yellow),
        )));
    } else if let Some(error) = &modal.error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("  Error: {error}"), width),
            Style::default().fg(Color::Red),
        )));
    } else {
        let filtered = modal.filtered_indices();
        if filtered.is_empty() {
            lines.push(Line::from(Span::styled(
                "  (no matching options)",
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            let window = (inner.height as usize).saturating_sub(2).max(1);
            let selected = modal.selected_idx.min(filtered.len() - 1);
            let start = selected
                .saturating_sub(window.saturating_sub(1))
                .min(filtered.len().saturating_sub(window));
            for (filtered_pos, &orig_idx) in filtered.iter().enumerate().skip(start).take(window) {
                let opt = &modal.options[orig_idx];
                let is_selected = filtered_pos == selected;
                let is_current = modal.current_id.as_deref() == Some(opt.id.as_str());
                let mark = if is_selected { "❯" } else { " " };
                let check = if is_current { " ✓" } else { "" };
                let text = format!("{mark} {}{check}", opt.display());
                let style = if is_selected {
                    Style::default()
                        .bg(Color::DarkGray)
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else if is_current {
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                let row_y = inner.y + lines.len() as u16;
                if row_y < inner.y + inner.height {
                    layout.picker_rows.push((row_y, filtered_pos));
                }
                lines.push(Line::from(Span::styled(fit_text(&text, width), style)));
            }
        }
    }

    let max_lines = inner.height as usize;
    if lines.len() >= max_lines {
        lines.truncate(max_lines.saturating_sub(1));
    }
    lines.push(Line::from(Span::styled(
        fit_text("↑/↓ 选择  点击或 Enter 确认  输入文字过滤  Esc 取消", width),
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(Paragraph::new(lines), inner);
    layout
}

fn render_help(frame: &mut Frame, area: Rect) -> ModalLayout {
    let rect = centered_rect(area, 78, 24);
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " Help — 快捷键 ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let lines = vec![
        "全局",
        "  Ctrl+Q / q        退出",
        "  Ctrl+C            取消运行中的 Agent（无运行中 Agent 时退出）",
        "  Ctrl+B            折叠/展开侧边栏",
        "  Ctrl+W            关闭当前 Agent Tab（归档）",
        "  ?                 打开/关闭帮助",
        "Normal 模式（导航）",
        "  Tab / Shift+Tab   在 Sidebar 与 Timeline 间切焦点",
        "  j/k ↑/↓           侧边栏切换 Workspace / Timeline 滚动",
        "  H / L 或 1-9      在当前 Workspace 的 Agent Tabs 间切换",
        "  PgUp/PgDn g/G     Timeline 翻页 / 顶 / 底（自动跟随）",
        "  [ / ]             选择 Timeline 条目",
        "  Enter / Space     折叠/展开选中的工具调用",
        "  i / a             进入 Composer 输入模式",
        "  n                 新建 Agent（选择 provider/model/prompt）",
        "  x                 取消当前运行中的 Agent",
        "  y / d             允许 / 拒绝当前 Agent 的待审批权限",
        "  p                 跳到下一个待审批的 Agent",
        "  r                 刷新列表与当前 Timeline",
        "  s                 切换侧边栏分组（Status / Project）",
        "  m / t / M         切换当前 Agent 的 Model / Thinking / Mode",
        "  q                 退出",
        "Insert 模式（Composer）",
        "  Enter             发送消息（空消息不发送）",
        "  Shift+Enter       换行",
        "  Esc               返回 Normal 模式",
        "  ←/→ Home/End      移动光标，Backspace 删除宽字符",
        "",
        "按 Esc / ? / q 关闭此面板",
    ];
    let rendered: Vec<Line> = lines
        .into_iter()
        .map(|line| {
            let style = if line.starts_with("Global")
                || line.starts_with("Normal")
                || line.starts_with("Insert")
            {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };
            Line::from(Span::styled(fit_text(line, inner.width as usize), style))
        })
        .collect();
    frame.render_widget(Paragraph::new(rendered), inner);
    ModalLayout {
        rect,
        ..Default::default()
    }
}

fn render_new_agent(
    frame: &mut Frame,
    area: Rect,
    modal: &NewAgentModal,
    state: &AppState,
) -> ModalLayout {
    let rect = centered_rect(area, 76, 23);
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " New Agent ",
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

    // Provider section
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
            } else {
                ""
            }
        ),
        provider_label_style,
    )));
    if modal.providers.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (no providers loaded)",
            Style::default().fg(Color::DarkGray),
        )));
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
                Style::default()
                    .bg(if modal.focus == ModalFocus::Provider {
                        Color::DarkGray
                    } else {
                        Color::Black
                    })
                    .fg(if provider.available {
                        Color::Green
                    } else {
                        Color::Red
                    })
                    .add_modifier(Modifier::BOLD)
            } else if provider.available {
                Style::default().fg(Color::White)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            let row_y = inner.y + lines.len() as u16;
            if row_y < inner.y + inner.height {
                layout.provider_rows.push((row_y, index));
            }
            lines.push(Line::from(Span::styled(fit_text(&text, width), style)));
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
        "Model loading…"
    } else {
        "Model"
    };
    lines.push(Line::from(Span::styled(
        model_label.to_owned(),
        model_label_style,
    )));
    if let Some(error) = &modal.models_error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("  error: {error}"), width),
            Style::default().fg(Color::Red),
        )));
    } else if modal.models.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (no models)",
            Style::default().fg(Color::DarkGray),
        )));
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
                Style::default()
                    .bg(if modal.focus == ModalFocus::Model {
                        Color::DarkGray
                    } else {
                        Color::Black
                    })
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };
            let row_y = inner.y + lines.len() as u16;
            if row_y < inner.y + inner.height {
                layout.model_rows.push((row_y, index));
            }
            lines.push(Line::from(Span::styled(fit_text(&text, width), style)));
        }
    }

    // Prompt section
    let prompt_start_y = inner.y + lines.len() as u16;
    let prompt_label_style = if modal.focus == ModalFocus::Prompt {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    };
    lines.push(Line::from(Span::styled(
        "Initial Prompt",
        prompt_label_style,
    )));
    let prompt_text = modal.prompt.text();
    let lines_of_prompt: Vec<&str> = prompt_text.split('\n').collect();
    let available_prompt_lines = (inner.height as usize)
        .saturating_sub(lines.len() + 2)
        .clamp(1, 3);
    let start_prompt = lines_of_prompt.len().saturating_sub(available_prompt_lines);
    if prompt_text.is_empty() {
        lines.push(Line::from(Span::styled(
            if modal.focus == ModalFocus::Prompt {
                "  › █"
            } else {
                "  › (optional prompt)"
            },
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for (offset, line) in lines_of_prompt.iter().skip(start_prompt).enumerate() {
            let prefix = if start_prompt + offset == 0 {
                "  › "
            } else {
                "    "
            };
            let budget = width.saturating_sub(display_width(prefix)).max(1);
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
            lines.push(Line::from(Span::styled(
                format!("{prefix}{chosen}"),
                Style::default().fg(Color::White),
            )));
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

    if let Some(error) = &modal.error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    let hint = match modal.focus {
        ModalFocus::Provider | ModalFocus::Model => {
            "Tab 切换  ↑/↓ j/k 选择  Enter 下一步  Ctrl+S 创建  Esc 取消"
        }
        ModalFocus::Prompt => "输入 Prompt（Enter 换行）  Tab 切换  Ctrl+S 创建  Esc 取消",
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
