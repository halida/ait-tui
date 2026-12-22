use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use serde_json::Value;

use crate::online::Phase as OnlinePhase;
use crate::state::{
    AppState, ArchiveWorkspaceModal, ClickKind, Modal, ModalFocus, ModalLayout, NewAgentModal,
    NewWorkspaceModal, ONLINE_ENTRY_LABELS, PAGE_SCROLL_LINES, PickerModal, RenameAgentModal,
    RenameWorkspaceModal, ShareFileModal, WorkspaceField, WorkspaceKind, WorktreeAction,
    format_file_size,
};
use crate::ui::composer::{cursor_line_spans, display_width};
use crate::ui::sidebar::{AGENT_STATUS_LEGEND, fit_text};
use crate::ui::{HOVER_BG, apply_line_hover_bg};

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

pub fn render_modal(frame: &mut Frame, area: Rect, state: &mut AppState) -> Option<ModalLayout> {
    if matches!(state.modal, Some(Modal::Usage(_))) {
        return Some(crate::ui::usage::render_usage(frame, area, state));
    }
    if matches!(state.modal, Some(Modal::ContextUsage)) {
        return Some(render_context_usage(frame, area, state));
    }
    if matches!(state.modal, Some(Modal::Question(_))) {
        return Some(crate::ui::question::render_question(frame, area, state));
    }
    if matches!(state.modal, Some(Modal::PermissionDetail(_))) {
        return Some(crate::ui::permission::render_permission_detail(
            frame, area, state,
        ));
    }
    if matches!(state.modal, Some(Modal::CommandCenter(_))) {
        return Some(crate::ui::command_center::render_command_center(
            frame, area, state,
        ));
    }
    if matches!(state.modal, Some(Modal::GitDiff(_))) {
        return Some(crate::ui::git_diff::render_git_diff(frame, area, state));
    }
    if matches!(state.modal, Some(Modal::Help)) {
        return Some(render_help(
            frame,
            area,
            &mut state.help_scroll,
            &mut state.help_page_rows,
        ));
    }
    if matches!(state.modal, Some(Modal::Online(_))) {
        return Some(render_online(frame, area, state));
    }
    let modal = state.modal.as_ref()?;
    match modal {
        Modal::Help => None,
        Modal::NewAgent(modal) => Some(render_new_agent(frame, area, modal, state)),
        Modal::NewWorkspace(modal) => Some(render_new_workspace(frame, area, modal)),
        Modal::ArchiveWorkspace(modal) => Some(render_archive_workspace(frame, area, modal)),
        Modal::ShareFile(modal) => {
            Some(render_share_file(frame, area, modal, state.hover_target.as_ref()))
        }
        Modal::Picker(modal) => {
            Some(render_picker(frame, area, modal, state.hover_target.as_ref()))
        }
        Modal::Online(_) => None,
        Modal::Usage(_) => None,
        Modal::ContextUsage => None,
        Modal::CommandCenter(_) => None,
        Modal::RenameAgent(modal) => Some(render_rename(frame, area, modal)),
        Modal::RenameWorkspace(modal) => Some(render_rename_workspace(frame, area, modal)),
        Modal::Question(_) => None,
        Modal::PermissionDetail(_) => None,
        Modal::Rewind(modal) => Some(render_rewind(frame, area, modal, state.hover_target.as_ref())),
        Modal::Fork(modal) => Some(render_fork(frame, area, modal, state.hover_target.as_ref())),
        Modal::GitDiff(_) => None,
    }
}

fn render_archive_workspace(
    frame: &mut Frame,
    area: Rect,
    modal: &ArchiveWorkspaceModal,
) -> ModalLayout {
    let rect = centered_rect(area, 64, 11);
    let layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " Archive Workspace ",
            Style::default()
                .fg(Color::Red)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Red));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }
    let width = inner.width as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(Span::styled(
        fit_text(&format!("Archive “{}”?", modal.title), width),
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        fit_text("Agents and terminals will stop.", width),
        Style::default().fg(Color::Gray),
    )));
    lines.push(Line::from(Span::styled(
        fit_text(
            "Ait may remove the owned worktree and uncommitted changes.",
            width,
        ),
        Style::default().fg(Color::Gray),
    )));
    lines.push(Line::from(Span::styled(
        fit_text(
            &format!("{} agent(s) in this workspace will stop.", modal.agent_count),
            width,
        ),
        Style::default().fg(Color::Yellow),
    )));
    if let Some(error) = &modal.error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    let hint = if modal.pending {
        "Archiving workspace…"
    } else {
        "Enter / y 确认归档  Esc 取消"
    };
    lines.push(Line::from(Span::styled(
        fit_text(hint, width),
        Style::default().fg(Color::DarkGray),
    )));
    let max_lines = inner.height as usize;
    if lines.len() > max_lines {
        lines.truncate(max_lines);
    }
    frame.render_widget(Paragraph::new(lines), inner);
    layout
}

fn wrap_command(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![text.to_owned()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if !current.is_empty() && display_width(&current) + display_width(&ch.to_string()) > width {
            lines.push(std::mem::take(&mut current));
        }
        current.push(ch);
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines
}

fn render_share_file(
    frame: &mut Frame,
    area: Rect,
    modal: &ShareFileModal,
    hover_target: Option<&ClickKind>,
) -> ModalLayout {
    // Full-page width so the (long) transfer commands stay on one line;
    // height stays centered and capped.
    let height = area.height.min(14);
    let rect = Rect {
        x: area.x,
        y: area.y + area
            .height
            .saturating_sub(height) / 2,
        width: area.width,
        height,
    };
    let layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " Share File ",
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
    lines.push(Line::from(Span::styled(
        fit_text("在本地终端执行命令，把文件传到本机后附加到当前对话", width),
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        fit_text("命令已复制到剪贴板，在本地终端粘贴执行（未生效时手动复制）：", width),
        Style::default().fg(Color::Gray),
    )));
    for line in wrap_command(&modal.command, width) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default().fg(Color::Yellow),
        )));
    }
    lines.push(Line::from(Span::styled(
        fit_text("或通用版（把路径换成你要传的文件）：", width),
        Style::default().fg(Color::Gray),
    )));
    for line in wrap_command(&modal.generic_command, width) {
        lines.push(Line::from(Span::styled(
            line,
            Style::default().fg(Color::Yellow),
        )));
    }
    lines.push(Line::from(Span::styled(
        fit_text(&format!("投递目录：{}", modal.drop_dir.display()), width),
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(""));
    match &modal.received {
        Some(received) => {
            lines.push(Line::from(Span::styled(
                fit_text(
                    &format!(
                        "已收到：{}（{}），按 Enter 确认附加到当前对话",
                        received.file_name,
                        format_file_size(received.size)
                    ),
                    width,
                ),
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            )));
        }
        None => {
            lines.push(Line::from(Span::styled(
                fit_text("等待文件到达…（在本地终端执行命令后回到这里）", width),
                Style::default().fg(Color::Gray),
            )));
        }
    }
    if let Some(error) = &modal.error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    let mut hint_style = Style::default().fg(Color::DarkGray);
    if hover_target == Some(&ClickKind::ShareFileConfirm) {
        hint_style = hint_style.add_modifier(Modifier::UNDERLINED);
    }
    lines.push(Line::from(Span::styled(
        fit_text("Enter / 点击窗口 确认附加   Esc 关闭", width),
        hint_style,
    )));
    let max_lines = inner.height as usize;
    if lines.len() > max_lines {
        lines.truncate(max_lines);
    }
    frame.render_widget(Paragraph::new(lines), inner);
    layout
}

fn render_rename(frame: &mut Frame, area: Rect, modal: &RenameAgentModal) -> ModalLayout {
    render_rename_modal(
        frame,
        area,
        " Rename Tab ",
        &modal.name,
        modal.error.as_deref(),
        modal.pending,
    )
}

fn render_rename_workspace(
    frame: &mut Frame,
    area: Rect,
    modal: &RenameWorkspaceModal,
) -> ModalLayout {
    render_rename_modal(
        frame,
        area,
        " Rename Workspace ",
        &modal.name,
        modal.error.as_deref(),
        modal.pending,
    )
}

fn render_rename_modal(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    name: &crate::ui::composer::Composer,
    error: Option<&str>,
    pending: bool,
) -> ModalLayout {
    let rect = centered_rect(area, 60, 8);
    let layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            title.to_owned(),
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
    let text = name.text();
    let style = Style::default().fg(Color::White);
    let prefix = "  › ";
    let budget = width.saturating_sub(display_width(prefix)).max(1);
    let mut spans = vec![Span::styled(prefix, style)];
    spans.extend(cursor_line_spans(text, name.cursor(), budget, style));
    lines.push(Line::from(spans));
    if let Some(error) = error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    let hint = if pending {
        "Renaming…"
    } else {
        "Enter 确认  Esc 取消  Ctrl+A/E/U 编辑"
    };
    lines.push(Line::from(Span::styled(
        fit_text(hint, width),
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(Paragraph::new(lines), inner);
    layout
}

fn composer_field_line(
    label: String,
    label_style: Style,
    composer: &crate::ui::composer::Composer,
    focused: bool,
    placeholder: &str,
    value_style: Style,
    width: usize,
) -> Line<'static> {
    let label_width = display_width(&label);
    let mut spans = vec![Span::styled(label, label_style)];
    let budget = width.saturating_sub(label_width);
    let text = composer.text().replace('\n', " ");
    if focused {
        let prefix = "› ";
        let value_width = budget.saturating_sub(display_width(prefix)).max(1);
        spans.push(Span::styled(prefix, value_style));
        spans.extend(cursor_line_spans(
            &text,
            composer.cursor(),
            value_width,
            value_style,
        ));
    } else if text.is_empty() {
        spans.push(Span::styled(
            fit_text(&format!("› {placeholder}"), budget),
            Style::default().fg(Color::DarkGray),
        ));
    } else {
        spans.push(Span::styled(
            fit_text(&format!("› {text}"), budget),
            value_style,
        ));
    }
    Line::from(spans)
}

fn render_new_workspace(
    frame: &mut Frame,
    area: Rect,
    modal: &NewWorkspaceModal,
) -> ModalLayout {
    let rect = centered_rect(area, 78, 14);
    let layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " New Workspace ",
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
    let label_style = |focused: bool| {
        if focused {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        }
    };
    let value_style = |focused: bool| {
        if focused {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        }
    };
    let mut lines: Vec<Line<'static>> = Vec::new();
    let field_marker = |field: WorkspaceField| {
        if modal.field == field {
            "❯"
        } else {
            " "
        }
    };
    lines.push(Line::from(vec![
        Span::styled(
            format!("{} Host      ", field_marker(WorkspaceField::Host)),
            label_style(modal.field == WorkspaceField::Host),
        ),
        Span::styled(
            format!("◀ {} ▶", modal.selected_host_label()),
            value_style(modal.field == WorkspaceField::Host),
        ),
    ]));
    lines.push(Line::from(vec![
        Span::styled(
            format!("{} Kind      ", field_marker(WorkspaceField::Kind)),
            label_style(modal.field == WorkspaceField::Kind),
        ),
        Span::styled(
            format!("◀ {} ▶", modal.kind.label()),
            value_style(modal.field == WorkspaceField::Kind),
        ),
    ]));

    let path_label = match modal.kind {
        WorkspaceKind::Directory => "Directory",
        WorkspaceKind::Worktree => "Repository",
    };
    let path_placeholder = match modal.kind {
        WorkspaceKind::Directory => "(existing folder)",
        WorkspaceKind::Worktree => "(existing repository)",
    };
    let path_focused = modal.field == WorkspaceField::Path;
    lines.push(composer_field_line(
        format!(
            "{} {path_label:<9} ",
            field_marker(WorkspaceField::Path)
        ),
        label_style(path_focused),
        &modal.path,
        path_focused,
        path_placeholder,
        value_style(path_focused),
        width,
    ));

    if modal.kind == WorkspaceKind::Worktree {
        lines.push(Line::from(vec![
            Span::styled(
                format!("{} Action    ", field_marker(WorkspaceField::Action)),
                label_style(modal.field == WorkspaceField::Action),
            ),
            Span::styled(
                format!("◀ {} ▶", modal.action.label()),
                value_style(modal.field == WorkspaceField::Action),
            ),
        ]));
        let branch_label = match modal.action {
            WorktreeAction::BranchOff => "New branch",
            WorktreeAction::Checkout => "Branch    ",
        };
        let branch_placeholder = match modal.action {
            WorktreeAction::BranchOff => "(generated if empty)",
            WorktreeAction::Checkout => "(existing branch name)",
        };
        let branch_focused = modal.field == WorkspaceField::Branch;
        lines.push(composer_field_line(
            format!(
                "{} {branch_label} ",
                field_marker(WorkspaceField::Branch)
            ),
            label_style(branch_focused),
            &modal.branch,
            branch_focused,
            branch_placeholder,
            value_style(branch_focused),
            width,
        ));
        if modal.action == WorktreeAction::BranchOff {
            let base_focused = modal.field == WorkspaceField::BaseBranch;
            lines.push(composer_field_line(
                format!(
                    "{} Base      ",
                    field_marker(WorkspaceField::BaseBranch)
                ),
                label_style(base_focused),
                &modal.base_branch,
                base_focused,
                "(default branch if empty)",
                value_style(base_focused),
                width,
            ));
        }
    }

    let title_focused = modal.field == WorkspaceField::Title;
    lines.push(composer_field_line(
        format!("{} Title     ", field_marker(WorkspaceField::Title)),
        label_style(title_focused),
        &modal.title,
        title_focused,
        "(optional)",
        value_style(title_focused),
        width,
    ));

    if let Some(error) = &modal.error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    let hint = if modal.pending {
        "Creating workspace…"
    } else {
        "Tab/↑↓ 切字段  ←/→ 切换  Enter 下一步/提交  Ctrl+S 创建  Esc 取消"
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

fn wrap_modal_url(url: &str, width: usize) -> Vec<String> {
    let width = width.max(8);
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for ch in url.chars() {
        let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w > width && !current.is_empty() {
            lines.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(ch);
        used += w;
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn render_online(frame: &mut Frame, area: Rect, state: &mut AppState) -> ModalLayout {
    let Some(modal) = (match &state.modal {
        Some(Modal::Online(modal)) => Some(modal.clone()),
        _ => None,
    }) else {
        return ModalLayout::default();
    };
    let showing_url = state.online_active
        && matches!(state.online.phase, OnlinePhase::SigningIn)
        && state.online.browser_url.is_some();
    let rect = if showing_url {
        area
    } else {
        centered_rect(area, 78, 24)
    };
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " Online Service ",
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
    let max_lines = inner.height as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let hint = |text: &str| {
        Line::from(Span::styled(
            fit_text(text, width),
            Style::default().fg(Color::DarkGray),
        ))
    };

    if !state.online_active {
        if modal.editing_custom {
            lines.push(Line::from(Span::styled(
                fit_text("Sign in to a custom Ait service.", width),
                Style::default().fg(Color::White),
            )));
            lines.push(Line::from(Span::styled(
                fit_text(
                    "Use the HTTPS API base of a service you trust. Your browser will open that service.",
                    width,
                ),
                Style::default().fg(Color::Gray),
            )));
            lines.push(Line::from(Span::styled(
                fit_text("Service URL", width),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )));
            let style = Style::default().fg(Color::White);
            let prefix = "  › ";
            let budget = width.saturating_sub(display_width(prefix)).max(1);
            let mut spans = vec![Span::styled(prefix, style)];
            spans.extend(cursor_line_spans(
                modal.custom_url.text(),
                modal.custom_url.cursor(),
                budget,
                style,
            ));
            lines.push(Line::from(spans));
            if let Some(error) = &modal.error {
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("! {error}"), width),
                    Style::default().fg(Color::Red),
                )));
            }
            if lines.len() < max_lines {
                lines.push(hint("Enter 登录   Esc 返回   Ctrl+U 清空"));
            }
        } else {
            lines.push(Line::from(Span::styled(
                fit_text(
                    "Sign in with your browser to see online hosts and manage remote access.",
                    width,
                ),
                Style::default().fg(Color::White),
            )));
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                fit_text(
                    if modal.manual {
                        "Login mode: Remote / SSH (paste redirected URL)"
                    } else {
                        "Login mode: Local browser callback (127.0.0.1)"
                    },
                    width,
                ),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )));
            lines.push(Line::from(""));
            for (index, label) in ONLINE_ENTRY_LABELS.iter().enumerate() {
                let selected = index == modal.choice;
                let marker = if selected { "❯" } else { " " };
                let text = format!(" {marker} {label}");
                let style = if selected {
                    Style::default()
                        .bg(Color::DarkGray)
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                let row_y = inner.y + lines.len() as u16;
                if row_y < inner.y + inner.height {
                    layout.provider_rows.push((row_y, index));
                }
                let mut line = Line::from(Span::styled(fit_text(&text, width), style));
                if state.is_hovered(&ClickKind::OnlineChoice(index)) {
                    apply_line_hover_bg(&mut line, width, false);
                }
                lines.push(line);
            }
            if modal.choice == 3 && !modal.custom_url.text().trim().is_empty() {
                lines.push(Line::from(Span::styled(
                    fit_text(
                        &format!("  current: {}  (e 修改)", modal.custom_url.text().trim()),
                        width,
                    ),
                    Style::default().fg(Color::Gray),
                )));
            }
            if let Some(error) = &modal.error {
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("! {error}"), width),
                    Style::default().fg(Color::Red),
                )));
            }
            if lines.len() < max_lines {
                lines.push(hint(
                    "↑/↓ j/k 选择   Tab 本地/远程   e 改地址   Enter 登录   Esc 关闭",
                ));
            }
        }
    } else {
        let snapshot = &state.online;
        let name = if snapshot.name.trim().is_empty() {
            "Ait account".to_owned()
        } else {
            snapshot.name.clone()
        };
        lines.push(Line::from(Span::styled(
            fit_text(&format!("登录名: {name}"), width),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )));
        // Mirror the ait-app online service page: entry choice, resolved
        // center address, and account expiry (never-expires when unset).
        let entry_label = match state.online_saved.mode.as_str() {
            "cn" => ONLINE_ENTRY_LABELS[1],
            "global" => ONLINE_ENTRY_LABELS[2],
            "custom" => ONLINE_ENTRY_LABELS[3],
            _ => ONLINE_ENTRY_LABELS[0],
        };
        lines.push(Line::from(Span::styled(
            fit_text(&format!("服务入口: {entry_label}"), width),
            Style::default().fg(Color::Gray),
        )));
        let center = if snapshot.center.trim().is_empty() {
            "auto"
        } else {
            snapshot.center.as_str()
        };
        lines.push(Line::from(Span::styled(
            fit_text(&format!("当前连接地址: {center}"), width),
            Style::default().fg(Color::Gray),
        )));
        let signed_in = matches!(
            snapshot.phase,
            OnlinePhase::Connecting | OnlinePhase::Online | OnlinePhase::Retrying(_)
        );
        if signed_in {
            let expires = snapshot.account_expires_at.as_deref().unwrap_or("永不过期");
            lines.push(Line::from(Span::styled(
                fit_text(&format!("账号到期时间: {expires}"), width),
                Style::default().fg(Color::Gray),
            )));
        }
        let (status, color) = match &snapshot.phase {
            OnlinePhase::SigningIn => {
                ("Finish signing in in your browser.".to_owned(), Color::Blue)
            }
            OnlinePhase::Connecting => ("正在连接在线服务…".to_owned(), Color::Blue),
            OnlinePhase::Online => ("已登录在线服务".to_owned(), Color::Green),
            OnlinePhase::Retrying(error) => {
                (format!("{error}，正在恢复连接…"), Color::Yellow)
            }
            OnlinePhase::Failed(error) => (error.clone(), Color::Red),
            OnlinePhase::SignedOut => ("Signed out".to_owned(), Color::Gray),
        };
        lines.push(Line::from(Span::styled(
            fit_text(&format!("状态: {status}"), width),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )));
        if matches!(snapshot.phase, OnlinePhase::SigningIn)
            && let Some(url) = snapshot.browser_url.as_deref()
        {
            lines.push(Line::from(""));
            if snapshot.awaiting_callback {
                lines.push(Line::from(Span::styled(
                    "Open this URL in a browser on any machine (auto-copied; Ctrl+Y copies again):",
                    Style::default().fg(Color::Gray),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    "Login URL ready (Ctrl+Y copies again). If the browser did not open:",
                    Style::default().fg(Color::Gray),
                )));
            }
            for chunk in wrap_modal_url(url, width.saturating_sub(2)) {
                lines.push(Line::from(Span::styled(
                    format!("  {chunk}"),
                    Style::default().fg(Color::Yellow),
                )));
            }
            // The OSC 52 clipboard path can truncate long URLs (tmux/SSH/
            // terminal limits); the file copy below is always intact.
            lines.push(Line::from(Span::styled(
                fit_text("完整 URL 已保存到: ~/.config/ait-tui/login-url.txt", width),
                Style::default().fg(Color::Gray),
            )));
            lines.push(Line::from(Span::styled(
                fit_text(
                    "复制被截断时，在本地终端执行 (<host> 换成本机名):",
                    width,
                ),
                Style::default().fg(Color::Gray),
            )));
            lines.push(Line::from(Span::styled(
                fit_text(
                    "  ssh <host> 'cat ~/.config/ait-tui/login-url.txt' | pbcopy",
                    width,
                ),
                Style::default().fg(Color::Yellow),
            )));
            lines.push(Line::from(Span::styled(
                fit_text(
                    "  Linux 把 pbcopy 换成 wl-copy 或 xclip -selection clipboard",
                    width,
                ),
                Style::default().fg(Color::Gray),
            )));
        }
        if matches!(snapshot.phase, OnlinePhase::SigningIn) && snapshot.awaiting_callback {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                fit_text(
                    "After signing in, copy the full redirected URL from the browser address bar and paste it here:",
                    width,
                ),
                Style::default().fg(Color::Cyan),
            )));
            let style = Style::default().fg(Color::White);
            let prefix = "  › ";
            let budget = width.saturating_sub(display_width(prefix)).max(1);
            let mut spans = vec![Span::styled(prefix, style)];
            spans.extend(cursor_line_spans(
                modal.callback_url.text(),
                modal.callback_url.cursor(),
                budget,
                style,
            ));
            lines.push(Line::from(spans));
            if let Some(error) = snapshot
                .callback_error
                .as_deref()
                .or(modal.error.as_deref())
            {
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("! {error}"), width),
                    Style::default().fg(Color::Red),
                )));
            }
            if lines.len() < max_lines {
                lines.push(hint(
                    "粘贴/输入回调 URL 后 Enter 提交   Ctrl+Y 复制登录 URL   Esc 关闭",
                ));
            }
        } else if lines.len() < max_lines && matches!(snapshot.phase, OnlinePhase::SigningIn) {
            lines.push(hint("Ctrl+Y 复制登录 URL   Esc 关闭   x 取消登录"));
        }
        if !snapshot.hosts.is_empty() {
            lines.push(Line::from(""));
            let online_count = snapshot.hosts.iter().filter(|host| host.online()).count();
            lines.push(Line::from(Span::styled(
                format!(
                    "在线主机（{} 台在线 · 共 {} 台）",
                    online_count,
                    snapshot.hosts.len()
                ),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )));
            for host in &snapshot.hosts {
                let online = host.online();
                let dot = if online { "●" } else { "○" };
                let dot_style = if online {
                    Style::default().fg(Color::Green)
                } else {
                    Style::default().fg(Color::DarkGray)
                };
                let mut spans = vec![
                    Span::styled(format!(" {dot} "), dot_style),
                    Span::styled(
                        host.label(),
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                ];
                let subtitle = [host.platform.as_deref(), host.app_version.as_deref()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                if !subtitle.is_empty() {
                    spans.push(Span::styled(
                        format!("  {subtitle}"),
                        Style::default().fg(Color::Gray),
                    ));
                }
                if !online {
                    spans.push(Span::styled(
                        format!("  {}", host.state),
                        Style::default().fg(Color::DarkGray),
                    ));
                }
                lines.push(Line::from(spans));
            }
        } else if matches!(snapshot.phase, OnlinePhase::Online) {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                fit_text(
                    "No hosts registered. Sign in on a computer and authorize its daemon.",
                    width,
                ),
                Style::default().fg(Color::Gray),
            )));
        }
        if lines.len() < max_lines && !matches!(snapshot.phase, OnlinePhase::SigningIn) {
            lines.push(hint(
                "Esc 关闭   Ctrl+Y 复制登录 URL (登录时)   x 取消/退出登录",
            ));
        }
    }

    let max_scroll = lines.len().saturating_sub(max_lines);
    let scroll = (modal.scroll as usize).min(max_scroll);
    if let Some(Modal::Online(modal)) = &mut state.modal {
        modal.scroll = scroll as u16;
    }
    let visible: Vec<Line<'static>> = lines.into_iter().skip(scroll).take(max_lines).collect();
    frame.render_widget(Paragraph::new(visible), inner);
    layout
}

fn render_picker(
    frame: &mut Frame,
    area: Rect,
    modal: &PickerModal,
    hover_target: Option<&ClickKind>,
) -> ModalLayout {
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
    lines.push(Line::from(vec![Span::styled(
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
    )]));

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
                let mut line = Line::from(Span::styled(fit_text(&text, width), style));
                if hover_target == Some(&ClickKind::PickerChoice(filtered_pos)) {
                    apply_line_hover_bg(&mut line, width, false);
                }
                lines.push(line);
            }
        }
    }

    let max_lines = inner.height as usize;
    if lines.len() >= max_lines {
        lines.truncate(max_lines.saturating_sub(1));
    }
    lines.push(Line::from(Span::styled(
        fit_text(
            "↑/↓ PgUp/PgDn 选择  点击或 Enter 确认  输入文字过滤  Esc 取消",
            width,
        ),
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(Paragraph::new(lines), inner);
    layout
}

struct HelpSection {
    title: &'static str,
    entries: &'static [(&'static str, &'static str)],
}

const HELP_KEY_WIDTH: usize = 15;

fn help_left_sections() -> &'static [HelpSection] {
    static SECTIONS: &[HelpSection] = &[
        HelpSection {
            title: "全局（任意位置）",
            entries: &[
                ("Ctrl+Q / Ctrl+C", "退出 / 取消当前运行（无运行时退出）"),
                (
                    "Ctrl+K / /",
                    "全局搜索 / 命令面板（Normal·Modal；Insert Composer 中 Ctrl+K 删至行尾）",
                ),
                ("Ctrl+H", "历史面板（Normal；Insert Composer 中 Backspace）"),
                ("Ctrl+B", "折叠 / 展开侧边栏（Insert Composer 中光标左移）"),
                (
                    "Ctrl+W",
                    "关闭当前 Tab（Bot·子Agent 仅关视图；根 Agent 归档）",
                ),
                ("Tab / Shift+Tab", "焦点 侧栏 / 主区"),
                ("?", "打开 / 关闭帮助"),
            ],
        },
        HelpSection {
            title: "Normal 功能键",
            entries: &[
                ("q", "退出（Normal 模式）"),
                ("o/u/D/f", "在线服务 / 用量 / Git Diff / 分享文件"),
                ("S/B/b/K", "计划面板 / 全局 Bot 目录 / 当前 Bot Tab / 任务看板"),
                ("N / A", "新建 Workspace / 归档当前 Workspace"),
                (
                    "n / R",
                    "新建 Agent / 重命名当前 Tab（侧栏焦点时重命名 Workspace）",
                ),
                ("i / a", "进入 Composer 输入模式"),
                ("x / r", "取消运行 / 刷新列表与 Timeline"),
                ("s / v", "侧栏分组 Status·Project·Host / Timeline 全部·对话"),
                ("m / t / M", "Model / Thinking / Mode 选择器"),
                ("c / C", "子 Agent 列表 / 上下文与费用详情"),
                ("Ctrl+Y / 右上角 ID", "复制当前 Agent 完整 ID 到剪贴板"),
                (
                    "y / d / p / P",
                    "同意·答题 / 拒绝 / 下一个审批 / 权限详情",
                ),
                ("z", "回退选中用户消息（Rewind）"),
                ("[ / ]", "选择上一条 / 下一条 Timeline 条目"),
                ("h / l · 1-9", "切换 Tab / 直达第 N 个 Tab"),
                ("Alt+h / l", "左 / 右移动当前 Agent Tab"),
            ],
        },
        HelpSection {
            title: "顶部 Tab 栏",
            entries: &[
                (
                    "h / l（H/L）",
                    "切换当前 Workspace 的可见 Tab（含 Bot / 文件 Tab）",
                ),
                ("Alt+h / l · Alt+←/→", "左 / 右移动当前 Agent Tab"),
                ("1-9", "直达第 N 个可见 Tab"),
                ("n / Ctrl+W", "新建 Agent / 关闭 Tab（Bot 仅关视图）"),
                ("↳ / c", "子 Agent Tab / 打开子 Agent 列表"),
                ("R", "重命名当前 Tab（Bot Tab 为重置确认）"),
                ("Space（Bot）", "暂停 / 恢复 Bot"),
                (
                    "中键 / ×",
                    "关闭 Tab（根 Agent 归档；Bot·子Agent 仅关视图）",
                ),
                ("滚轮 / 点击", "切换 Tab / 选中；点击 + 新建 Agent"),
            ],
        },
        HelpSection {
            title: "左侧 Sidebar",
            entries: &[
                (
                    "j/k · ↑/↓ · PgUp/PgDn",
                    "移动选中（10 项/页，首尾 clamp）",
                ),
                ("Enter", "聚焦 Timeline（各左栏面板有各自行为）"),
                ("R", "重命名当前 Workspace（选中工作区）"),
                ("s", "切换分组 Status / Project / Host"),
                (
                    "顶部菜单 任务/搜索/历史/计划/Bot",
                    "点击打开任务看板·Command Center / 左栏切换面板",
                ),
                (
                    "B",
                    "全局 Bot 目录（j/k · PgUp/PgDn · g/G · Enter · r · B/Esc）",
                ),
            ],
        },
        HelpSection {
            title: "左侧栏面板：History（历史）",
            entries: &[
                ("j/k · ↑/↓ · PgUp/PgDn", "移动选择 / 翻页"),
                ("g/G · Home/End", "跳到首 / 尾"),
                ("Enter", "在右侧打开会话并聚焦 Timeline"),
                ("/ · Enter · x", "聚焦搜索 / 应用搜索 / 清除搜索"),
                (
                    "a / u / r",
                    "归档（运行中确认）/ 取消归档并打开 / 刷新",
                ),
                ("Tab / Shift+Tab", "循环主机过滤"),
                ("+ / =", "按主机 cursor 加载更多"),
                ("Esc / q", "关闭面板恢复 Workspace 列表"),
                (
                    "点击 / 滚轮",
                    "点击搜索框·行打开 / 左栏滚轮移动选择",
                ),
            ],
        },
        HelpSection {
            title: "左侧栏面板：Schedules（计划）",
            entries: &[
                (
                    "j/k · ↑/↓ · PgUp/PgDn",
                    "列表/详情选择或滚动（g/G · Home/End 首尾）",
                ),
                ("Enter", "进入详情；运行记录上跳到关联 Agent"),
                ("n / e / d", "新建 / 编辑 / 删除（左栏内确认）"),
                ("Space / R / r", "暂停·恢复 / 立即运行 / 刷新"),
                (
                    "Tab / Shift+Tab · + / =",
                    "主机过滤 / 已结束再加载 10 条",
                ),
                (
                    "Esc / q / S",
                    "关闭面板 / 返回列表 / 取消表单·删除确认",
                ),
                (
                    "表单 Tab / Shift+Tab",
                    "切换字段；←/→·↑/↓·Space·Enter 切选项；文本走编辑键",
                ),
                (
                    "表单 Ctrl+S / Ctrl+Enter / Alt+Enter",
                    "校验并提交",
                ),
                (
                    "表单 PgUp / PgDn",
                    "滚动表单内容（10 行，首尾 clamp）",
                ),
                (
                    "点击 / 滚轮",
                    "打开详情·运行记录 / 左栏滚轮滚动计划·详情·表单",
                ),
            ],
        },
        HelpSection {
            title: "左侧栏面板：任务看板（Task Board）",
            entries: &[
                ("K", "打开 / 切换任务看板（左栏；K/Esc 返回）"),
                ("j/k · ↑/↓ · PgUp/PgDn", "选择任务 / 翻页（g/G 首尾）"),
                ("Enter / o / 点击行", "直接跳转对应 Agent Tab（无详情页）"),
                ("x / Space / a", "停止 / 清除 attention / 归档确认"),
                ("Enter/y · Esc/n", "归档确认 / 取消"),
                ("/ · Tab · p · c · s · r", "搜索·主机·项目·子任务·排序·刷新"),
                ("点击 / 滚轮", "点击任务行跳 Tab / 左栏滚轮移动选中"),
            ],
        },
        HelpSection {
            title: "权限审批条（Timeline 下方）",
            entries: &[
                ("y / d / p", "同意·答题 / 拒绝 / 下一个待审批"),
                (
                    "y / d（等待确认）",
                    "快速回复 yes, continue / no, deny（不改草稿）",
                ),
                (
                    "P / Enter / 点击",
                    "打开权限详情 · Plan 卡片 · 多动作选择",
                ),
                (
                    "Question（! QUESTION）",
                    "y 打开答题表单；d 不直接拒绝，请在弹窗内作答/忽略",
                ),
            ],
        },
        HelpSection {
            title: "文件预览 Tab（只读 + 本地编辑）",
            entries: &[
                ("j/k · ↑/↓ · 滚轮", "垂直滚动"),
                ("PgUp/PgDn · Ctrl+U/D", "整页 / 半页滚动"),
                ("g/G · Home/End", "跳到文件顶部 / 底部"),
                ("← / → · w", "横向滚动（非折行）/ 切换软换行"),
                ("/ · : · n / N", "页内搜索 / 跳转指定行 / 上·下匹配"),
                (
                    "v / r / e",
                    "Markdown 渲染·源码 / 刷新 / 本地外部编辑器",
                ),
                ("Ctrl+W / ×", "关闭文件 Tab 并取消订阅"),
            ],
        },
        HelpSection {
            title: "弹窗：Picker（m/t/M/c，打字过滤）",
            entries: &[
                ("↑/↓ · j/k · PgUp/PgDn", "选择 / 翻页（10 项）"),
                ("输入文字 · Backspace", "过滤候选 / 删除过滤字符"),
                ("Enter / 点击行", "确认当前项"),
                ("Esc", "关闭"),
            ],
        },
        HelpSection {
            title: "弹窗：新建 Agent（n）",
            entries: &[
                (
                    "Tab / Shift+Tab",
                    "焦点 Provider → Model → Search → Prompt",
                ),
                (
                    "↑/↓ · j/k · PgUp/PgDn",
                    "选择 Provider / Model / 搜索结果",
                ),
                (
                    "Search 打字 / 点击结果",
                    "按模型名跨 Provider 全局搜索 / 选中并进 Prompt",
                ),
                (
                    "Ctrl+S / Ctrl+Enter / Alt+Enter",
                    "提交创建（立即关闭）",
                ),
                ("Enter / Esc", "进下一焦点 / Prompt 换行 / 关闭"),
            ],
        },
        HelpSection {
            title: "弹窗：重命名 Tab（R）",
            entries: &[
                ("Enter / Esc", "提交新标题 / 取消"),
                ("Esc / Ctrl+A/E/U", "行首行尾 / 清空（编辑键走 Composer）"),
            ],
        },
        HelpSection {
            title: "弹窗：重命名 Workspace（侧栏焦点 R）",
            entries: &[
                ("Enter / Esc", "提交新标题 / 取消（预填当前 Workspace 标题）"),
                ("Esc / Ctrl+A/E/U", "行首行尾 / 清空（编辑键走 Composer）"),
            ],
        },
        HelpSection {
            title: "弹窗：新建 Workspace（N）",
            entries: &[
                (
                    "Tab / Shift+Tab · ↑/↓",
                    "切换字段 Host/Kind/Path/Action/Branch/Base/Title",
                ),
                (
                    "←/→ · Space · Enter",
                    "切换主机·类型·Action；文本字段 Enter 下一字段",
                ),
                (
                    "Ctrl+S / Ctrl+Enter / Alt+Enter",
                    "提交创建（Directory / Worktree）",
                ),
                ("Esc / Enter(末字段)", "取消 / 创建"),
            ],
        },
        HelpSection {
            title: "弹窗：归档 Workspace（A）",
            entries: &[
                ("Enter / y", "确认归档（显示影响与 Agent 数）"),
                ("Esc", "取消并关闭"),
            ],
        },
        HelpSection {
            title: "弹窗：分享文件（f）",
            entries: &[
                (
                    "Enter / 点击窗口",
                    "文件到达后确认附加到当前草稿",
                ),
                ("Esc / 点击窗外", "关闭并清理投递目录"),
                (
                    "粘贴本地命令",
                    "自动复制传输命令；发送时图片内联其余上传",
                ),
            ],
        },
    ];
    SECTIONS
}

fn help_right_sections() -> &'static [HelpSection] {
    static SECTIONS: &[HelpSection] = &[
        HelpSection {
            title: "主区 Timeline",
            entries: &[
                ("j/k · ↑/↓", "上下滚动（Bot Chat 同）"),
                ("PgUp/PgDn", "翻页（按可见高度）"),
                ("g/G · Home/End", "跳到顶部 / 底部"),
                ("[ / ]", "选择上一条 / 下一条条目"),
                (
                    "Enter / Space",
                    "展开·收起工具或过程段；无选中且有审批时 Enter 打开详情",
                ),
                ("v / r / x", "全部·对话视图 / 刷新 / 取消运行"),
                ("z / [z 回退]", "回退选中 user_message（Rewind，两步确认）"),
                ("F / [F 分叉]", "分叉选中 assistant 消息到新 Tab（Fork 确认）"),
                (
                    "右上角 [Agent ID]",
                    "点击复制完整 Agent ID（窄终端截断显示，悬停 [Ctrl+Y]）",
                ),
                ("标题行右侧", "回合耗时 · 结束时间 HH:MM（窄屏降级隐藏）"),
            ],
        },
        HelpSection {
            title: "底部 Composer（输入区）",
            entries: &[
                ("i / a", "进入 Insert 输入模式"),
                (
                    "Enter / Shift+Enter · Alt+Enter",
                    "发送（补全时应用）/ 换行",
                ),
                (
                    "Tab",
                    "应用 /@ 补全或提示建议；草稿为空填入建议",
                ),
                (
                    "/ · @",
                    "斜杠命令补全（行首/空白后）/ 文件与目录引用补全",
                ),
                (
                    "↑/↓ · 滚轮 · Esc",
                    "补全候选移动 / 关闭补全；无补全 Esc 回 Normal",
                ),
                (
                    "m / t / M / c / C",
                    "Model / Thinking / Mode / 子Agent / 上下文费用（可点击底栏）",
                ),
                ("Ctrl+J", "运行中暂存消息到下一轮（空闲时发送）"),
                (
                    "Esc / Ctrl+A/E/U",
                    "返回 Normal / 行首·行尾·清空（连同附件）",
                ),
                (
                    "Ctrl+B/F · Ctrl+D/H",
                    "光标左/右移一字符 · 删光标处/前一个字符",
                ),
                (
                    "Ctrl+K",
                    "删除光标到行尾（行尾处删换行；文末无操作）",
                ),
                ("Alt+Backspace", "移除最后一个附件"),
                ("←→↑↓", "光标移动（宽字符按列；Home/End 行首尾）"),
                (
                    "Ctrl+←/→ · Alt+B/F",
                    "光标按词移动（Ctrl+Home/End 全文首尾）",
                ),
                ("粘贴", "Insert 多行粘贴保留换行；Normal 提示按 i"),
            ],
        },
        HelpSection {
            title: "Bot Tab（Chat / 设置 / 任务 / Setup）",
            entries: &[
                ("b / B", "打开当前 Workspace Bot Tab / 左栏全局 Bot 目录"),
                (
                    "Chat i/a · Enter · Shift+Enter · Esc",
                    "输入 / 发送（Ctrl+Enter 发送）/ 换行 / 退出",
                ),
                (
                    "Chat y/d · x · Space · c",
                    "快速回复 yes/no · 取消回合 · 暂停·恢复 · 子 Agent 列表",
                ),
                (
                    "Chat t/T · s · R · r",
                    "Bot 任务 / 设置 · 重置确认 · 刷新",
                ),
                (
                    "Chat Composer m/t/M/c/C",
                    "Model 编辑 / Thinking·Mode 设置 / 子Agent / 上下文（同底栏）",
                ),
                (
                    "Bot Tab Ctrl+W / ×",
                    "仅关闭 Bot Tab 视图并回到 Agent Tab",
                ),
                ("设置 Esc / q", "返回 Bot Chat"),
                (
                    "设置 j/k · PgUp/PgDn · g/G",
                    "滚动设置内容 / 翻页 / 首尾",
                ),
                (
                    "设置 e / m / a",
                    "编辑模型 / 编辑记忆 / 添加可启动 Agent",
                ),
                (
                    "设置 [ ] · Enter/E · x/Delete · X",
                    "切换 Agent 配置 / 编辑 / 移除 / 清空旧授权",
                ),
                (
                    "设置 Space · R · d · r · c · s · t",
                    "暂停·恢复 / 重置 / 移除 / 刷新 / 回对话 / 重载 / 任务",
                ),
                (
                    "Setup·编辑模型 Tab/Shift+Tab · ↑/↓ · PgUp/PgDn",
                    "切 Provider/Model/Search / 选择 / 翻页",
                ),
                (
                    "Setup·编辑模型 / · 打字 · 粘贴 · Ctrl+U",
                    "聚焦跨 Provider 模型搜索 / 多词过滤 / 清空（粘贴自动进搜索）",
                ),
                (
                    "Setup·编辑模型 Backspace · Enter · Ctrl+S/Enter/Alt+Enter · Esc",
                    "删字符 / 应用搜索·进入 Model·提交 / 提交 / 返回·关闭",
                ),
                (
                    "Tickets j/k·PgUp/PgDn·g/G · Enter · c · r · Esc/q",
                    "选择任务 / 打开详情 / 显示已关闭 / 刷新 / 返回",
                ),
                (
                    "TicketDetail j/k·PgUp/PgDn·g/G · w · r · Esc/q",
                    "滚动详情 / 回答阻塞问题 / 刷新 / 返回列表",
                ),
                (
                    "TicketDetail d / x / f / o",
                    "完成 / 取消（确认）/ 失败（确认）/ 重开；点击分配 Agent 跳转",
                ),
                (
                    "可启动 Agent Tab / Shift+Tab · ↑/↓·←/→·Space",
                    "切字段（含搜索）/ 切换选项或功能开关",
                ),
                (
                    "可启动 Agent / · 打字 · Ctrl+U",
                    "聚焦跨 Provider 模型搜索 / 多词过滤 / 清空（粘贴自动进搜索）",
                ),
                (
                    "可启动 Agent Enter · Ctrl+S/Enter/Alt+Enter · r · Esc",
                    "搜索确认·推进·保存 / 提交 / 重试功能加载 / 取消",
                ),
                (
                    "记忆编辑 Ctrl+S/Ctrl+Enter · Enter · Esc · 粘贴",
                    "保存 / 换行 / 返回 / 多行粘贴（最长 32 KiB）",
                ),
                ("确认弹窗 Enter/y · Esc/n", "确认移除或重置 / 返回设置"),
            ],
        },
        HelpSection {
            title: "弹窗：搜索 / 命令面板（Ctrl+K 或 /）",
            entries: &[
                (
                    "↑/↓ · Ctrl+P/N · Alt+j/k",
                    "选择结果（循环）",
                ),
                ("PgUp / PgDn", "结果翻页（10 项，首尾 clamp）"),
                ("Tab / Shift+Tab", "切换 [全部] / [文件] 范围"),
                (
                    "Enter / 点击行",
                    "执行 / 切换 Workspace·Agent·动作 / 打开文件 Tab",
                ),
                ("Ctrl+I", "选中文件向 Composer 插入 @路径 并进入 Insert"),
                (
                    "Backspace / Ctrl+U",
                    "删除过滤字符（空文件范围返回全部）/ 清空",
                ),
                ("Esc / Ctrl+K", "关闭弹窗回到原模式"),
                ("字符 / 粘贴", "输入搜索（多词匹配，最近使用本地持久化）"),
            ],
        },
        HelpSection {
            title: "弹窗：Usage（u，账号额度）",
            entries: &[
                (
                    "↑/↓ · j/k · Space",
                    "选择额度窗口 / 切换 pin 到底栏角标",
                ),
                (
                    "PgUp/PgDn · g/G · Home/End · 滚轮",
                    "翻页 / 首尾 / 滚动 3 行",
                ),
                ("r / t", "强制刷新 / 切换已用·剩余"),
                (
                    "1/2/3 · Tab ] · Shift+Tab [",
                    "历史周期 24h / 7d / 30d",
                ),
                ("Esc / q", "关闭弹窗"),
                ("点击底栏用度角标", "打开 Usage 详情（hover 高亮）"),
            ],
        },
        HelpSection {
            title: "弹窗：Context Usage（C，上下文与费用）",
            entries: &[
                ("C / 点击底栏右侧指示", "打开当前 Agent 上下文窗口与费用详情"),
                ("Esc / C / q / Enter", "关闭弹窗"),
                ("u", "关闭并切换到账号级 Usage 额度弹窗"),
            ],
        },
        HelpSection {
            title: "弹窗：Git Changes / Diff（D）",
            entries: &[
                ("Tab / Shift+Tab", "文件列表 ↔ Unified Diff"),
                (
                    "j/k · ↑/↓ · PgUp/PgDn · Ctrl+U/D",
                    "选文件 / 滚动 / 整页·半页",
                ),
                ("g/G · Home/End", "首尾文件 / Diff 顶底"),
                (
                    "Enter / l / → · h / ←",
                    "进入 Diff·右滚 / 左滚·最左回文件",
                ),
                ("[ / ]", "任意焦点切换上 / 下一个文件"),
                (
                    "m / w / W / r",
                    "比较模式 / 忽略空白 / 软换行 / 刷新",
                ),
                (
                    "Esc / q / 点击窗外",
                    "关闭；点击文件行·按钮·Diff 区，滚轮按区域滚动",
                ),
            ],
        },
        HelpSection {
            title: "弹窗：帮助（?）",
            entries: &[
                (
                    "j/k · ↑/↓ · PgUp/PgDn",
                    "滚动帮助内容 / 翻页（两栏同步）",
                ),
                ("g/G · Home/End", "跳到帮助顶部 / 底部"),
                ("滚轮 / 点击", "滚轮滚动 3 行 / 任意点击关闭"),
                ("Esc / ? / q / Enter", "关闭帮助"),
            ],
        },
        HelpSection {
            title: "弹窗：Question（Agent 提问表单，y）",
            entries: &[
                (
                    "↑/↓ · j/k · Space · 1-9 · Enter",
                    "选项移动 / 切换 / 快速选择 / 进 Other·跳题·提交",
                ),
                ("Tab / Shift+Tab", "多题切换；单题有 Other 时切入文本"),
                (
                    "文本：字符·粘贴·编辑键 · Enter · Ctrl+Enter/Ctrl+S",
                    "编辑 / multiline 换行或提交 / 提交",
                ),
                ("d / Ctrl+D", "Dismiss / Skip"),
                ("PgUp/PgDn · 滚轮", "滚动问题内容"),
                (
                    "Esc / 点击窗外",
                    "保存草稿并关闭（有选项时 Esc 退回选项）",
                ),
                (
                    "超时不确定态 r / Enter / d / Esc",
                    "刷新状态 / 重试 / Dismiss / 保存关闭",
                ),
            ],
        },
        HelpSection {
            title: "弹窗：Permission Details（P，Plan 与多动作）",
            entries: &[
                (
                    "↑/↓ · ←/→ · Tab / Shift+Tab",
                    "在全部动作按钮间循环选中",
                ),
                ("Enter / 1-9", "提交高亮动作 / 直接提交第 N 个动作"),
                ("y / d", "主 allow / 次主 deny"),
                (
                    "j/k · PgUp/PgDn · g/G · 滚轮",
                    "滚动详情正文（Plan / diff / 命令 / JSON）",
                ),
                ("Space", "折叠 / 展开 Plan 卡片"),
                ("p/] · P/[", "下一个 / 上一个待审批队列（跨 Agent）"),
                ("r", "检查状态（uncertain 时刷新）"),
                (
                    "Esc / q / 点击窗外",
                    "关闭；点击动作·Plan 标题·[r] 检查状态",
                ),
            ],
        },
        HelpSection {
            title: "弹窗：Rewind（z，消息级回退）",
            entries: &[
                (
                    "↑/↓ · j/k · PgUp/PgDn · g/G · 滚轮",
                    "选择回退模式（conversation / files / both）",
                ),
                ("1-3 / Enter / 点击选项", "选择模式并进入二次确认"),
                (
                    "确认：Enter / y / 点击确认",
                    "提交 agent.rewind.request（pending 锁定）",
                ),
                ("确认：Backspace / n / 点击返回", "返回模式选择"),
                ("Esc / 点击取消或窗外", "关闭弹窗（非 pending）"),
            ],
        },
        HelpSection {
            title: "弹窗：Fork（F，分叉消息到新 Tab）",
            entries: &[
                (
                    "Enter / y / 点击确认",
                    "先取上下文再创建分叉 Agent（幂等，pending 锁定）",
                ),
                ("Esc / 点击取消或窗外", "取消并关闭弹窗（非 pending）"),
                (
                    "F / 点击 [F 分叉]",
                    "打开 Fork 确认弹窗（需 agent.fork_context.request）",
                ),
            ],
        },
        HelpSection {
            title: "弹窗：Online Service（o）",
            entries: &[
                (
                    "↑/↓ · j/k",
                    "切换入口（自动 / 中国大陆 / 海外 / 自定义）",
                ),
                (
                    "Tab / Shift+Tab",
                    "切换本地浏览器回调 / 远程粘贴回调模式",
                ),
                (
                    "e / Enter / 点击",
                    "编辑自定义地址 / 登录当前入口 / 选择入口",
                ),
                ("自定义地址 Enter / Esc", "提交地址 / 返回入口选择"),
                ("Ctrl+Y", "复制登录 URL 到剪贴板（生成时自动复制）"),
                (
                    "远程回调 粘贴 URL + Enter",
                    "提交重定向 URL（带 code/state）",
                ),
                ("x / Ctrl+X", "取消登录 / 退出登录（已登录）"),
                ("PgUp / PgDn", "滚动在线主机列表 / 长 URL"),
                ("Esc", "关闭弹窗 / 返回"),
            ],
        },
    ];
    SECTIONS
}

fn char_width(ch: char) -> usize {
    unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0)
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let chars: Vec<char> = paragraph.chars().collect();
        if chars.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut start = 0usize;
        while start < chars.len() {
            while start < chars.len() && chars[start] == ' ' {
                start += 1;
            }
            if start >= chars.len() {
                break;
            }
            let mut used = 0usize;
            let mut cursor = start;
            let mut last_space = None;
            while cursor < chars.len() {
                let w = char_width(chars[cursor]);
                if used + w > width && cursor > start {
                    break;
                }
                if chars[cursor] == ' ' {
                    last_space = Some(cursor);
                }
                used += w;
                cursor += 1;
                if used >= width {
                    break;
                }
            }
            let mut end = cursor;
            if cursor < chars.len()
                && let Some(space) = last_space
                && space > start
            {
                end = space;
            }
            if end <= start {
                end = (start + 1).min(chars.len());
            }
            let line: String = chars[start..end].iter().collect();
            lines.push(line.trim_end().to_owned());
            start = end;
            while start < chars.len() && chars[start] == ' ' {
                start += 1;
            }
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn line_from_styled_cells(cells: &[(char, Style)]) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut current = String::new();
    let mut current_style: Option<Style> = None;
    for (ch, style) in cells {
        if current_style == Some(*style) {
            current.push(*ch);
        } else {
            if let Some(style) = current_style.take() {
                spans.push(Span::styled(std::mem::take(&mut current), style));
            }
            current_style = Some(*style);
            current.push(*ch);
        }
    }
    if let Some(style) = current_style {
        spans.push(Span::styled(current, style));
    }
    Line::from(spans)
}

fn wrap_styled_spans(runs: &[(String, Style)], width: usize) -> Vec<Line<'static>> {
    if width == 0 {
        return Vec::new();
    }
    let cells: Vec<(char, Style)> = runs
        .iter()
        .flat_map(|(text, style)| text.chars().map(move |ch| (ch, *style)))
        .collect();
    if cells.is_empty() {
        return vec![Line::from("")];
    }
    let mut lines = Vec::new();
    let mut index = 0usize;
    while index < cells.len() {
        while index < cells.len() && cells[index].0 == ' ' {
            index += 1;
        }
        if index >= cells.len() {
            break;
        }
        let start = index;
        let mut used = 0usize;
        let mut last_space = None;
        let mut cursor = start;
        while cursor < cells.len() {
            let w = char_width(cells[cursor].0);
            if used + w > width && cursor > start {
                break;
            }
            if cells[cursor].0 == ' ' {
                last_space = Some(cursor);
            }
            used += w;
            cursor += 1;
            if used >= width {
                break;
            }
        }
        let mut end = cursor;
        if cursor < cells.len()
            && let Some(space) = last_space
            && space > start
        {
            end = space;
        }
        if end <= start {
            end = (start + 1).min(cells.len());
        }
        lines.push(line_from_styled_cells(&cells[start..end]));
        index = end;
        while index < cells.len() && cells[index].0 == ' ' {
            index += 1;
        }
    }
    if lines.is_empty() {
        lines.push(Line::from(""));
    }
    lines
}

fn render_help_section(title: &str, width: usize) -> Vec<Line<'static>> {
    let style = Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD);
    wrap_text(&format!("▍{title}"), width)
        .into_iter()
        .map(|chunk| Line::from(Span::styled(chunk, style)))
        .collect()
}

fn render_help_entry(key: &str, desc: &str, width: usize) -> Vec<Line<'static>> {
    let key_style = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let desc_style = Style::default().fg(Color::White);
    if width == 0 {
        return Vec::new();
    }
    let key_text = format!(" {key}");
    let key_w = display_width(&key_text);
    if width >= 28 && key_w + 8 <= width {
        let desired_indent = (HELP_KEY_WIDTH + 2).max(key_w + 1);
        let indent = desired_indent.min(width.saturating_sub(8));
        let indent = indent.max(key_w + 1).min(width.saturating_sub(1));
        let desc_width = width.saturating_sub(indent).max(1);
        let chunks = wrap_text(desc, desc_width);
        let mut lines = Vec::new();
        let pad = indent.saturating_sub(key_w);
        let prefix = format!("{key_text}{}", " ".repeat(pad));
        for (index, chunk) in chunks.into_iter().enumerate() {
            if index == 0 {
                lines.push(Line::from(vec![
                    Span::styled(prefix.clone(), key_style),
                    Span::styled(chunk, desc_style),
                ]));
            } else {
                lines.push(Line::from(vec![
                    Span::raw(" ".repeat(indent)),
                    Span::styled(chunk, desc_style),
                ]));
            }
        }
        lines
    } else {
        let mut lines = Vec::new();
        for chunk in wrap_text(&key_text, width) {
            lines.push(Line::from(Span::styled(chunk, key_style)));
        }
        let desc_width = width.saturating_sub(2).max(1);
        for chunk in wrap_text(desc, desc_width) {
            let mut spans = Vec::new();
            if width > 2 {
                spans.push(Span::raw("  "));
            }
            spans.push(Span::styled(chunk, desc_style));
            lines.push(Line::from(spans));
        }
        lines
    }
}

fn render_help_sections(sections: &[HelpSection], width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for section in sections {
        lines.extend(render_help_section(section.title, width));
        for (key, desc) in section.entries {
            lines.extend(render_help_entry(key, desc, width));
        }
    }
    lines
}

fn help_status_spans(items: &[(&str, &str, &str, Color)]) -> Vec<(String, Style)> {
    let mut runs = Vec::new();
    for (index, (name, symbol, description, color)) in items.iter().enumerate() {
        if index > 0 {
            runs.push(("  ".to_owned(), Style::default()));
        }
        runs.push((
            format!("{symbol} {name} {description}"),
            Style::default().fg(*color),
        ));
    }
    runs
}

fn help_color_legend(width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut first = vec![(
        "▍颜色图例  ".to_owned(),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )];
    first.extend(help_status_spans(&AGENT_STATUS_LEGEND[0..3]));
    lines.extend(wrap_styled_spans(&first, width));
    let second = help_status_spans(&AGENT_STATUS_LEGEND[3..6]);
    lines.extend(wrap_styled_spans(&second, width));
    let third = vec![
        (
            " 选中 Tab：青底黑字 ".to_owned(),
            Style::default()
                .bg(Color::Cyan)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        ),
        ("  ".to_owned(), Style::default()),
        (
            " 未选中 Tab：深色底 + 状态色 ".to_owned(),
            Style::default().bg(Color::Rgb(36, 40, 59)).fg(Color::White),
        ),
    ];
    lines.extend(wrap_styled_spans(&third, width));
    lines
}

fn render_help(
    frame: &mut Frame,
    area: Rect,
    scroll: &mut u16,
    page_rows: &mut u16,
) -> ModalLayout {
    let left_sections = help_left_sections();
    let right_sections = help_right_sections();
    let raw_content_rows = left_sections
        .iter()
        .map(|section| 1 + section.entries.len())
        .sum::<usize>()
        .max(
            right_sections
                .iter()
                .map(|section| 1 + section.entries.len())
                .sum::<usize>(),
        )
        + 3;
    let rect = help_rect(area, raw_content_rows);
    frame.render_widget(Clear, rect);
    let mut block = Block::bordered()
        .title(Span::styled(
            " Help — 快捷键与颜色图例（按界面位置分组） ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(rect);
    if inner.width == 0 || inner.height == 0 {
        frame.render_widget(block, rect);
        return ModalLayout {
            rect,
            ..Default::default()
        };
    }
    let inner_width = inner.width as usize;
    let inner_height = inner.height as usize;
    let legend_rows = help_color_legend(inner_width);
    let pin_legend = inner_height >= legend_rows.len() + 4;
    let body_height = if pin_legend {
        inner_height.saturating_sub(legend_rows.len())
    } else {
        inner_height
    };
    *page_rows = body_height.clamp(1, PAGE_SCROLL_LINES) as u16;
    let two_columns = inner_width >= 96;
    let rendered_left;
    let rendered_right;
    let combined;
    let (left_lines, right_lines, flow_lines, max_content_rows) = if two_columns {
        let col_width = inner_width.saturating_sub(3) / 2;
        let right_width = inner_width.saturating_sub(col_width + 3).max(1);
        rendered_left = render_help_sections(left_sections, col_width.max(1));
        let mut right = render_help_sections(right_sections, right_width);
        if !pin_legend {
            right.extend(legend_rows.iter().cloned());
        }
        rendered_right = right;
        let max_rows = rendered_left.len().max(rendered_right.len());
        (
            Some(rendered_left.as_slice()),
            Some(rendered_right.as_slice()),
            None,
            max_rows,
        )
    } else {
        let mut all = render_help_sections(left_sections, inner_width);
        all.extend(render_help_sections(right_sections, inner_width));
        if !pin_legend {
            all.extend(legend_rows.iter().cloned());
        }
        combined = all;
        (None, None, Some(combined.as_slice()), combined.len())
    };
    let max_scroll = max_content_rows.saturating_sub(body_height);
    let offset = (*scroll as usize).min(max_scroll);
    *scroll = offset as u16;

    let visible_count = body_height.min(max_content_rows.saturating_sub(offset));
    let page_label = if max_content_rows == 0 {
        "0/0".to_owned()
    } else if max_scroll == 0 {
        format!("{max_content_rows}/{max_content_rows}")
    } else {
        format!("{}-{}/{}", offset + 1, offset + visible_count, max_content_rows)
    };
    let full_footer = format!(
        " {page_label} · j/k ↑↓ PgUp/PgDn g/G 滚动 · Esc / ? / q / Enter 关闭 "
    );
    let compact_footer = format!(" {page_label} · PgUp/PgDn · Esc 关闭 ");
    let tiny_footer = format!(" {page_label} ");
    let footer = if display_width(&full_footer) <= rect.width as usize {
        full_footer
    } else if display_width(&compact_footer) <= rect.width as usize {
        compact_footer
    } else {
        tiny_footer
    };
    block = block.title_bottom(
        Line::from(Span::styled(footer, Style::default().fg(Color::DarkGray))).right_aligned(),
    );
    frame.render_widget(block, rect);

    if two_columns {
        let col_width = inner_width.saturating_sub(3) / 2;
        let left_area = Rect {
            x: inner.x,
            y: inner.y,
            width: col_width as u16,
            height: body_height as u16,
        };
        let right_area = Rect {
            x: inner.x + col_width as u16 + 3,
            y: inner.y,
            width: inner_width.saturating_sub(col_width + 3) as u16,
            height: body_height as u16,
        };
        let left_visible: Vec<Line<'static>> = left_lines
            .unwrap_or(&[])
            .iter()
            .skip(offset)
            .take(body_height)
            .cloned()
            .collect();
        let right_visible: Vec<Line<'static>> = right_lines
            .unwrap_or(&[])
            .iter()
            .skip(offset)
            .take(body_height)
            .cloned()
            .collect();
        frame.render_widget(Paragraph::new(left_visible), left_area);
        frame.render_widget(Paragraph::new(right_visible), right_area);
    } else {
        let visible: Vec<Line<'static>> = flow_lines
            .unwrap_or(&[])
            .iter()
            .skip(offset)
            .take(body_height)
            .cloned()
            .collect();
        frame.render_widget(Paragraph::new(visible), inner);
    }
    if pin_legend {
        let legend_area = Rect {
            x: inner.x,
            y: inner.y + body_height as u16,
            width: inner.width,
            height: legend_rows.len() as u16,
        };
        frame.render_widget(Paragraph::new(legend_rows), legend_area);
    }
    ModalLayout {
        rect,
        ..Default::default()
    }
}

fn help_rect(area: Rect, content_rows: usize) -> Rect {
    let width = area
        .width
        .saturating_sub(2)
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
            let mut line = Line::from(Span::styled(fit_text(&text, width), style));
            if state.is_hovered(&ClickKind::NewAgentProviderRow(index)) {
                apply_line_hover_bg(&mut line, width, false);
            }
            lines.push(line);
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
        "  ⌕ Search models across all providers [Tab]".to_owned()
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
                        .bg(Color::DarkGray)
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
            let mut line = Line::from(Span::styled(fit_text(&text, width), style));
            if state.is_hovered(&ClickKind::NewAgentModelRow(index)) {
                apply_line_hover_bg(&mut line, width, false);
            }
            lines.push(line);
        }
    }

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

    if let Some(error) = &modal.error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    let hint = match modal.focus {
        ModalFocus::Provider | ModalFocus::Model => {
            "Tab 切换  ↑/↓ j/k PgUp/PgDn 选择  Enter 下一步  Ctrl+S 创建  Esc 取消"
        }
        ModalFocus::Search => {
            "输入模型名全局搜索 ↑/↓ PgUp/PgDn 选择  Enter 确认  Ctrl+S 创建  Esc 取消"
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

fn format_grouped_u64(value: u64) -> String {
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

fn context_progress_bar(percent: f64, width: usize) -> String {
    let clamped = percent.clamp(0.0, 100.0);
    let filled = ((clamped / 100.0) * width as f64).round() as usize;
    let filled = filled.min(width);
    let mut bar = String::with_capacity(width * 3);
    for index in 0..width {
        bar.push(if index < filled { '█' } else { '░' });
    }
    bar
}

fn render_context_usage(frame: &mut Frame, area: Rect, state: &AppState) -> ModalLayout {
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

fn render_fork(
    frame: &mut Frame,
    area: Rect,
    modal: &crate::fork::ForkModal,
    hover_target: Option<&ClickKind>,
) -> ModalLayout {
    let rect = centered_rect(area, 76, 18);
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let pending = modal.pending;
    let border_color = if pending { Color::Yellow } else { Color::Cyan };
    let block = Block::bordered()
        .title(Span::styled(
            " 分叉消息 (Fork) ",
            Style::default()
                .fg(border_color)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(border_color));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }
    let width = inner.width as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(Span::styled(
        fit_text(&format!("源 Agent: {}", modal.source_title), width),
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        fit_text(&format!("新 Tab 标题: {}", modal.new_title), width),
        Style::default().fg(Color::Cyan),
    )));
    let config = match (&modal.model, &modal.mode_id) {
        (Some(model), Some(mode)) => format!(
            "沿用配置: {} · {} · {} · {}",
            modal.provider, model, mode, modal.cwd
        ),
        (Some(model), None) => {
            format!("沿用配置: {} · {} · {}", modal.provider, model, modal.cwd)
        }
        (None, Some(mode)) => format!(
            "沿用配置: {} · {} · {}",
            modal.provider, mode, modal.cwd
        ),
        (None, None) => format!("沿用配置: {} · {}", modal.provider, modal.cwd),
    };
    lines.push(Line::from(Span::styled(
        fit_text(&config, width),
        Style::default().fg(Color::Gray),
    )));
    lines.push(Line::from(""));
    let preview = if modal.boundary_preview.is_empty() {
        "(空消息)"
    } else {
        modal.boundary_preview.as_str()
    };
    lines.push(Line::from(Span::styled(
        fit_text(&format!("分叉位置: 截至该 Assistant 消息 “{preview}”"), width),
        Style::default().fg(Color::White),
    )));
    lines.push(Line::from(Span::styled(
        fit_text(
            "将在当前 Workspace 新建 Agent Tab，并携带截至该消息的对话上下文；",
            width,
        ),
        Style::default().fg(Color::Gray),
    )));
    lines.push(Line::from(Span::styled(
        fit_text("新 Tab 的下一条消息会附带 chat_history 上下文。", width),
        Style::default().fg(Color::Gray),
    )));
    if let Some(attachment) = modal.attachment.as_ref() {
        let text_len = attachment
            .get("text")
            .and_then(Value::as_str)
            .map(|text| text.chars().count())
            .unwrap_or(0);
        lines.push(Line::from(Span::styled(
            fit_text(
                &format!("已获取上下文: {} 条消息 · {} 字符", modal.item_count, text_len),
                width,
            ),
            Style::default().fg(Color::Green),
        )));
    }
    if let Some(error) = &modal.error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    lines.push(Line::from(""));
    if pending {
        lines.push(Line::from(Span::styled(
            fit_text(modal.stage.label(), width),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )));
    } else {
        let btn_y = inner.y + lines.len() as u16;
        let confirm_label = modal.submit_label();
        let cancel_label = "[取消 (Esc)]";
        let confirm_w = display_width(confirm_label);
        let cancel_w = display_width(cancel_label);
        let mut confirm_style = Style::default()
            .bg(Color::Cyan)
            .fg(Color::Black)
            .add_modifier(Modifier::BOLD);
        if hover_target == Some(&ClickKind::ForkConfirm) {
            confirm_style = confirm_style.add_modifier(Modifier::UNDERLINED);
        }
        let mut cancel_style = Style::default().fg(Color::Gray);
        if hover_target == Some(&ClickKind::ForkCancel) {
            cancel_style = cancel_style.bg(HOVER_BG).add_modifier(Modifier::UNDERLINED);
        }
        if btn_y < inner.y + inner.height {
            let mut x = inner.x;
            let remaining = (inner.x + inner.width).saturating_sub(x);
            if remaining > 0 {
                layout.fork_confirm = Some(Rect::new(
                    x,
                    btn_y,
                    (confirm_w as u16).min(remaining),
                    1,
                ));
            }
            x = x.saturating_add(confirm_w as u16 + 2);
            if x < inner.x + inner.width {
                layout.fork_cancel = Some(Rect::new(
                    x,
                    btn_y,
                    (cancel_w as u16).min(inner.x + inner.width - x),
                    1,
                ));
            }
        }
        lines.push(Line::from(vec![
            Span::styled(confirm_label, confirm_style),
            Span::raw("  "),
            Span::styled(cancel_label, cancel_style),
        ]));
        lines.push(Line::from(Span::styled(
            fit_text("Enter / y 确认 · Esc 取消 · 新建 Tab 后切换过去", width),
            Style::default().fg(Color::DarkGray),
        )));
    }
    let max_lines = inner.height as usize;
    if lines.len() > max_lines {
        lines.truncate(max_lines);
    }
    frame.render_widget(Paragraph::new(lines), inner);
    layout
}

fn render_rewind(
    frame: &mut Frame,
    area: Rect,
    modal: &crate::rewind::RewindModal,
    hover_target: Option<&ClickKind>,
) -> ModalLayout {
    use crate::rewind::RewindStep;

    let rect = centered_rect(area, 70, 17);
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let border_color = match modal.step {
        RewindStep::SelectMode => Color::Yellow,
        RewindStep::Confirm => Color::Red,
    };
    let block = Block::bordered()
        .title(Span::styled(
            " 回退到此消息 (Rewind) ",
            Style::default()
                .fg(border_color)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(border_color));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }

    let width = inner.width as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();

    let preview = if modal.message_preview.is_empty() {
        "(空消息)"
    } else {
        modal.message_preview.as_str()
    };
    lines.push(Line::from(Span::styled(
        fit_text(&format!("目标消息: “{preview}”"), width),
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        fit_text("警告：此操作无法撤销。", width),
        Style::default()
            .fg(Color::Red)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(""));

    match modal.step {
        RewindStep::SelectMode => {
            lines.push(Line::from(Span::styled(
                "选择回退范围：",
                Style::default().fg(Color::Cyan),
            )));
            for (idx, mode) in modal.options.iter().enumerate() {
                let selected = idx == modal.selected_idx;
                let hovered = hover_target == Some(&ClickKind::RewindOption(idx));
                let mark = if selected { "❯" } else { " " };
                let label = format!("{mark} [{}] {} ({})", idx + 1, mode.label(), mode.as_str());
                let style = if selected {
                    Style::default()
                        .bg(Color::DarkGray)
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                let row_y = inner.y + lines.len() as u16;
                if row_y < inner.y + inner.height {
                    layout.rewind_rows.push((row_y, idx));
                }
                let mut line = Line::from(Span::styled(fit_text(&label, width), style));
                if hovered {
                    apply_line_hover_bg(&mut line, width, false);
                }
                lines.push(line);
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("      {}", mode.impact_summary()), width),
                    Style::default().fg(Color::Gray),
                )));
            }
            if let Some(error) = &modal.error {
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("! {error}"), width),
                    Style::default().fg(Color::Red),
                )));
            }
            let footer_y = inner.y + lines.len() as u16;
            if footer_y < inner.y + inner.height {
                let cancel_label = "[取消 (Esc)]";
                let cancel_w = display_width(cancel_label);
                let mut cancel_style = Style::default().fg(Color::Gray);
                if hover_target == Some(&ClickKind::RewindCancel) {
                    cancel_style = cancel_style.bg(HOVER_BG).add_modifier(Modifier::UNDERLINED);
                }
                layout.rewind_cancel = Some(Rect::new(inner.x, footer_y, cancel_w as u16, 1));
                lines.push(Line::from(vec![
                    Span::styled(cancel_label, cancel_style),
                    Span::styled(
                        fit_text(
                            "  ↑/↓ j/k PgUp/PgDn 1-3 选择 · Enter 下一步",
                            width.saturating_sub(cancel_w),
                        ),
                        Style::default().fg(Color::DarkGray),
                    ),
                ]));
            }
        }
        RewindStep::Confirm => {
            if let Some(mode) = modal.selected_mode() {
                lines.push(Line::from(Span::styled(
                    fit_text(
                        &format!("确认执行：{} ({})", mode.label(), mode.as_str()),
                        width,
                    ),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )));
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("影响：{}", mode.impact_summary()), width),
                    Style::default().fg(Color::Gray),
                )));
                lines.push(Line::from(""));
            }
            if let Some(error) = &modal.error {
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("! {error}"), width),
                    Style::default().fg(Color::Red),
                )));
            }
            if modal.pending {
                lines.push(Line::from(Span::styled(
                    "正在回退…",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )));
            } else {
                let btn_y = inner.y + lines.len() as u16;
                let confirm_label = "[确认回退 (Enter/y)]";
                let back_label = "[返回 (Backspace/n)]";
                let cancel_label = "[取消 (Esc)]";
                let confirm_w = display_width(confirm_label);
                let back_w = display_width(back_label);
                let cancel_w = display_width(cancel_label);
                let mut confirm_style = Style::default()
                    .bg(Color::Red)
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD);
                if hover_target == Some(&ClickKind::RewindConfirm) {
                    confirm_style = confirm_style.add_modifier(Modifier::UNDERLINED);
                }
                let mut back_style = Style::default().fg(Color::Cyan);
                if hover_target == Some(&ClickKind::RewindBack) {
                    back_style = back_style.bg(HOVER_BG).add_modifier(Modifier::UNDERLINED);
                }
                let mut cancel_style = Style::default().fg(Color::Gray);
                if hover_target == Some(&ClickKind::RewindCancel) {
                    cancel_style = cancel_style.bg(HOVER_BG).add_modifier(Modifier::UNDERLINED);
                }
                if btn_y < inner.y + inner.height {
                    let mut x = inner.x;
                    let remaining = (inner.x + inner.width).saturating_sub(x);
                    if remaining > 0 {
                        layout.rewind_confirm = Some(Rect::new(
                            x,
                            btn_y,
                            (confirm_w as u16).min(remaining),
                            1,
                        ));
                    }
                    x = x.saturating_add(confirm_w as u16 + 2);
                    if x < inner.x + inner.width {
                        layout.rewind_back = Some(Rect::new(
                            x,
                            btn_y,
                            (back_w as u16).min(inner.x + inner.width - x),
                            1,
                        ));
                    }
                    x = x.saturating_add(back_w as u16 + 2);
                    if x < inner.x + inner.width {
                        layout.rewind_cancel = Some(Rect::new(
                            x,
                            btn_y,
                            (cancel_w as u16).min(inner.x + inner.width - x),
                            1,
                        ));
                    }
                }
                lines.push(Line::from(vec![
                    Span::styled(confirm_label, confirm_style),
                    Span::raw("  "),
                    Span::styled(back_label, back_style),
                    Span::raw("  "),
                    Span::styled(cancel_label, cancel_style),
                ]));
            }
        }
    }

    let max_lines = inner.height as usize;
    if lines.len() > max_lines {
        lines.truncate(max_lines);
    }
    frame.render_widget(Paragraph::new(lines), inner);
    layout
}
