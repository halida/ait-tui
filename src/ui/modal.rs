use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::state::{AppState, Modal, ModalFocus, ModalLayout, NewAgentModal, PickerModal};
use crate::ui::composer::display_width;
use crate::ui::sidebar::{AGENT_STATUS_LEGEND, fit_text};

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

enum HelpRow {
    /// 界面区域分组标题，按布局位置命名。
    Section(&'static str),
    /// 按键与其作用。
    Entry(&'static str, &'static str),
}

const HELP_KEY_WIDTH: usize = 15;

/// 左栏：界面主体从上到下（顶部 Tab 栏 → 左侧 Sidebar → 主区 Timeline → 权限审批条）。
fn help_left_rows() -> Vec<HelpRow> {
    vec![
        HelpRow::Section("顶部 Tab 栏"),
        HelpRow::Entry("H / L", "左右切换 Agent Tab"),
        HelpRow::Entry("1-9", "直达第 N 个 Tab"),
        HelpRow::Entry("n / Ctrl+W", "新建 / 关闭 Tab"),
        HelpRow::Section("左侧 Sidebar"),
        HelpRow::Entry("j / k", "移动选中（↑/↓）"),
        HelpRow::Entry("Enter", "聚焦 Timeline"),
        HelpRow::Entry("s / Ctrl+B", "切换分组 / 显隐侧栏"),
        HelpRow::Section("主区 Timeline"),
        HelpRow::Entry("j / k", "上下滚动（↑/↓）"),
        HelpRow::Entry("PgUp / PgDn g/G", "翻页 / 顶部底部"),
        HelpRow::Entry("[ / ]", "选择上/下一条"),
        HelpRow::Entry("Enter / Space", "折叠/展开工具调用"),
        HelpRow::Entry("r / x", "刷新 / 取消运行中"),
        HelpRow::Section("权限审批条（Timeline 下方）"),
        HelpRow::Entry("y / d", "允许 / 拒绝"),
        HelpRow::Entry("p", "跳到下一个待审批"),
    ]
}

/// 右栏：底部 Composer、全局键与弹窗（对应界面底部/覆盖层）。
fn help_right_rows() -> Vec<HelpRow> {
    vec![
        HelpRow::Section("底部 Composer（输入区）"),
        HelpRow::Entry("i / a", "进入输入"),
        HelpRow::Entry("m / t / M", "模型 / 思考 / 模式"),
        HelpRow::Entry("Enter / Shift+Enter", "发送 / 换行"),
        HelpRow::Entry("Esc", "回到导航"),
        HelpRow::Entry("Ctrl+A/E/U", "行首 / 行尾 / 清空"),
        HelpRow::Section("全局（任意位置）"),
        HelpRow::Entry("o", "打开在线服务（登录/账号）"),
        HelpRow::Entry("Ctrl+Q / Ctrl+C", "退出 / 取消运行"),
        HelpRow::Entry("?", "打开/关闭帮助"),
        HelpRow::Entry("Tab / Shift+Tab", "焦点 侧栏/主区"),
        HelpRow::Section("弹窗：Picker（m/t/M，打字过滤）"),
        HelpRow::Entry("↑/↓ Enter Esc", "选择 / 确认 / 关闭"),
        HelpRow::Entry("Backspace", "删除过滤字符"),
        HelpRow::Section("弹窗：新建 Agent（n）"),
        HelpRow::Entry("↑/↓ Tab", "选择 / 切焦点"),
        HelpRow::Entry("Enter / Esc", "下一步 / 取消"),
        HelpRow::Entry("Ctrl+S", "创建（Ctrl+Enter）"),
    ]
}

fn render_help_rows(rows: &[HelpRow]) -> Vec<Line<'static>> {
    rows.iter()
        .map(|row| match row {
            HelpRow::Section(title) => Line::from(Span::styled(
                format!("▍{title}"),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )),
            HelpRow::Entry(key, desc) => {
                let pad = HELP_KEY_WIDTH.saturating_sub(display_width(key)) + 1;
                Line::from(vec![
                    Span::styled(
                        format!(" {key}{}", " ".repeat(pad)),
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled((*desc).to_owned(), Style::default().fg(Color::White)),
                ])
            }
        })
        .collect()
}

fn help_status_line(items: &[(&str, &str, &str, Color)]) -> Line<'static> {
    let mut spans = Vec::new();
    for (index, (name, symbol, description, color)) in items.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("  "));
        }
        spans.push(Span::styled(
            format!("{symbol} {name} {description}"),
            Style::default().fg(*color),
        ));
    }
    Line::from(spans)
}

fn help_color_legend() -> Vec<Line<'static>> {
    vec![
        Line::from(Span::styled(
            "▍颜色图例（Tab / Sidebar Agent 状态）",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
        help_status_line(&AGENT_STATUS_LEGEND[0..3]),
        help_status_line(&AGENT_STATUS_LEGEND[3..6]),
        Line::from(vec![
            Span::styled(
                " 选中 Tab：青底黑字 ",
                Style::default()
                    .bg(Color::Cyan)
                    .fg(Color::Black)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(
                " 未选中 Tab：深色底 + 状态色 ",
                Style::default().bg(Color::Rgb(36, 40, 59)).fg(Color::White),
            ),
        ]),
    ]
}

fn render_help(frame: &mut Frame, area: Rect) -> ModalLayout {
    let left_rows = help_left_rows();
    let right_rows = help_right_rows();
    let legend_rows = help_color_legend();
    let content_rows = left_rows.len().max(right_rows.len()) + legend_rows.len();
    let rect = help_rect(area, content_rows);
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " Help — 快捷键与颜色图例（按界面位置分组） ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .title_bottom(
            Line::from(Span::styled(
                " Esc / ? / q / Enter 关闭 ",
                Style::default().fg(Color::DarkGray),
            ))
            .right_aligned(),
        )
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return ModalLayout {
            rect,
            ..Default::default()
        };
    }

    let rendered_left = render_help_rows(&left_rows);
    let rendered_right = render_help_rows(&right_rows);
    if inner.width < 44 {
        // 窄终端退化为单栏，优先展示界面主体。
        frame.render_widget(Paragraph::new(rendered_left), inner);
        return ModalLayout {
            rect,
            ..Default::default()
        };
    }

    let legend_height = legend_rows.len() as u16;
    let shortcuts_height = inner.height.saturating_sub(legend_height);
    let col_width = (inner.width as usize).saturating_sub(3) / 2;
    let left_area = Rect {
        x: inner.x,
        y: inner.y,
        width: col_width as u16,
        height: shortcuts_height,
    };
    let right_area = Rect {
        x: inner.x + col_width as u16 + 3,
        y: inner.y,
        width: inner.width.saturating_sub(col_width as u16 + 3),
        height: shortcuts_height,
    };
    frame.render_widget(Paragraph::new(rendered_left), left_area);
    frame.render_widget(Paragraph::new(rendered_right), right_area);

    // 颜色图例独立分区，占满底部宽度，不与快捷键分组混排。
    let legend_area = Rect {
        x: inner.x,
        y: inner.y + shortcuts_height,
        width: inner.width,
        height: inner.height.saturating_sub(shortcuts_height),
    };
    frame.render_widget(Paragraph::new(legend_rows), legend_area);
    ModalLayout {
        rect,
        ..Default::default()
    }
}

fn help_rect(area: Rect, content_rows: usize) -> Rect {
    let width = area
        .width
        .saturating_sub(2)
        .min(80)
        .max(10.min(area.width))
        .min(area.width);
    let want_height = (content_rows as u16).saturating_add(2);
    let height = want_height
        .min(area.height)
        .max(6.min(area.height))
        .min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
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
        if let Some(provider) = modal.desired_provider.as_deref() {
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
        if let Some(model) = modal.desired_model.as_deref() {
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
