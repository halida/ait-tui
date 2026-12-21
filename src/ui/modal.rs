use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::online::Phase as OnlinePhase;
use crate::state::{
    AppState, ArchiveWorkspaceModal, ClickKind, Modal, ModalFocus, ModalLayout, NewAgentModal,
    NewWorkspaceModal, ONLINE_ENTRY_LABELS, PickerModal, RenameAgentModal,
    ShareFileModal, WorkspaceField, WorkspaceKind, WorktreeAction, format_file_size,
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
        return Some(render_help(frame, area, &mut state.help_scroll));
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
        Modal::Question(_) => None,
        Modal::PermissionDetail(_) => None,
        Modal::Rewind(modal) => Some(render_rewind(frame, area, modal, state.hover_target.as_ref())),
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
    let rect = centered_rect(area, 60, 8);
    let layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " Rename Tab ",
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
    let text = modal.name.text();
    let style = Style::default().fg(Color::White);
    let prefix = "  › ";
    let budget = width.saturating_sub(display_width(prefix)).max(1);
    let mut spans = vec![Span::styled(prefix, style)];
    spans.extend(cursor_line_spans(text, modal.name.cursor(), budget, style));
    lines.push(Line::from(spans));
    if let Some(error) = &modal.error {
        lines.push(Line::from(Span::styled(
            fit_text(&format!("! {error}"), width),
            Style::default().fg(Color::Red),
        )));
    }
    let hint = if modal.pending {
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

enum HelpRow {
    /// 界面区域分组标题，按布局位置命名。
    Section(&'static str),
    /// 按键与其作用。
    Entry(&'static str, &'static str),
}

const HELP_KEY_WIDTH: usize = 15;

/// 左栏：全局键放左上角，随后界面主体从上到下（顶部 Tab 栏 → 左侧 Sidebar → 权限审批条）。
fn help_left_rows() -> Vec<HelpRow> {
    vec![
        HelpRow::Section("全局（任意位置）"),
        HelpRow::Entry("Ctrl+K / /", "全局搜索 / 命令面板"),
        HelpRow::Entry("o/u/D/f/S/b/B", "在线·用量·Diff·分享·计划·Bot"),
        HelpRow::Entry("N", "新建 Workspace"),
        HelpRow::Entry("A", "归档当前 Workspace"),
        HelpRow::Entry("Ctrl+Q / Ctrl+C", "退出 / 取消运行 / ? 帮助"),
        HelpRow::Entry("Tab / Shift+Tab", "焦点 侧栏/主区"),
        HelpRow::Section("顶部 Tab 栏"),
        HelpRow::Entry("h / l · Alt+h / l", "切换 / 移动 Tab"),
        HelpRow::Entry("1-9", "直达第 N 个 Tab"),
        HelpRow::Entry("n / Ctrl+W", "新建 / 关闭（Bot 仅关 Tab）"),
        HelpRow::Entry("↳ / c", "子Agent Tab / 列表"),
        HelpRow::Entry("R", "重命名当前 Tab"),
        HelpRow::Section("左侧 Sidebar"),
        HelpRow::Entry("j/k · PgUp/PgDn", "移动选中（↑/↓）"),
        HelpRow::Entry("Enter", "聚焦 Timeline"),
        HelpRow::Entry("点击菜单", "搜索/历史/计划/Bot(左栏)"),
        HelpRow::Entry("s / Ctrl+B", "分组·Bot设置(a/E/x)·t任务 / 侧栏"),
        HelpRow::Section("权限审批条（Timeline 下方）"),
        HelpRow::Entry("y / d / p", "同意·答题 / 拒绝 / 下一个审批"),
        HelpRow::Entry("P / Enter", "权限详情·Plan·多动作选择"),
        HelpRow::Section("文件预览 Tab（只读 + 本地编辑）"),
        HelpRow::Entry("j/k ←/→ w", "上下/横向滚动 · 切换折行"),
        HelpRow::Entry("/ : n/N v r", "搜索·跳行·匹配·MD/源码·刷新"),
        HelpRow::Entry("e / Ctrl+W", "本地外部编辑器 / 关闭 Tab"),
    ]
}

/// 右栏：主区 Timeline、底部 Composer 与弹窗（对应界面主区/底部/覆盖层）。
fn help_right_rows() -> Vec<HelpRow> {
    vec![
        HelpRow::Section("主区 Timeline"),
        HelpRow::Entry("j / k", "上下滚动（↑/↓）"),
        HelpRow::Entry("PgUp / PgDn g/G", "翻页 / 顶部底部"),
        HelpRow::Entry("[ / ] · z", "选上/下一条 · 回退消息"),
        HelpRow::Entry("Enter / Space", "展开/收起工具或过程段"),
        HelpRow::Entry("v / r / x", "全部·对话 / 刷新 / 取消"),
        HelpRow::Section("底部 Composer（输入区）"),
        HelpRow::Entry("i/a · y/d", "输入 / 同意继续·拒绝"),
        HelpRow::Entry("m/t/M/c/C", "模型/思考/模式/子代理/上下文"),
        HelpRow::Entry("Enter / Shift+Enter", "发送/换行 · /@补全 Tab建议"),
        HelpRow::Entry("Ctrl+J", "暂存消息到下一轮"),
        HelpRow::Entry("Esc / Ctrl+A/E/U", "返回 / 行首行尾 / 清空"),
        HelpRow::Section("弹窗：Picker（m/t/M/c，打字过滤）"),
        HelpRow::Entry("↑/↓ Enter Esc", "选择 / 确认 / 关闭（PgUp/PgDn 翻页）"),
        HelpRow::Entry("Backspace", "删除过滤字符"),
        HelpRow::Section("弹窗：新建 Agent（n）"),
        HelpRow::Entry("↑/↓ PgUp/PgDn Tab", "选择翻页 / 切焦点"),
        HelpRow::Entry("Enter / Esc", "下一步 / 取消"),
        HelpRow::Entry("Ctrl+S / 搜索", "创建 / 打字全局搜模型"),
        HelpRow::Section("弹窗：搜索 / 命令面板（Ctrl+K 或 /）"),
        HelpRow::Entry("↑/↓ Alt+j/k", "选择结果（Tab 切文件搜索）"),
        HelpRow::Entry("PgUp/PgDn", "结果翻页"),
        HelpRow::Entry("Enter / Ctrl+I", "执行或打开文件 / 插入 @路径"),
        HelpRow::Section("弹窗：Usage（u，账号额度）"),
        HelpRow::Entry("↑/↓ j/k  Space", "选额度窗口 / toggle pin"),
        HelpRow::Entry("r / t / PgUp PgDn", "刷新 / 已用剩余 / 翻页"),
        HelpRow::Entry("点击底栏用度角标", "打开 Usage 详情"),
        HelpRow::Section("弹窗：Git Changes / Diff（D）"),
        HelpRow::Entry("Tab / [/]", "文件·Diff 切栏 / 上下文件"),
        HelpRow::Entry("j/k PgUp/PgDn", "选文件 / 滚动（←/→ 横滚）"),
        HelpRow::Entry("m / w / W / r", "比较模式·忽略空白·换行·刷新"),
        HelpRow::Section("弹窗：帮助 / 问答 / 权限 / 在线"),
        HelpRow::Entry("↑/↓ 1-9 Space", "权限选动作 / 提交 / 折叠Plan"),
        HelpRow::Entry("PgUp / PgDn", "帮助·问答·权限·在线内容翻页"),
        HelpRow::Entry("Esc", "关闭弹窗 / 返回"),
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

fn help_status_spans(items: &[(&str, &str, &str, Color)]) -> Vec<Span<'static>> {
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
    spans
}

fn help_color_legend() -> Vec<Line<'static>> {
    let mut first = vec![Span::styled(
        "▍颜色图例  ",
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )];
    first.extend(help_status_spans(&AGENT_STATUS_LEGEND[0..3]));
    vec![
        Line::from(first),
        Line::from(help_status_spans(&AGENT_STATUS_LEGEND[3..6])),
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

fn render_help(frame: &mut Frame, area: Rect, scroll: &mut u16) -> ModalLayout {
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
                " PgUp/PgDn 翻页 · Esc / ? / q / Enter 关闭 ",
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
        let height = inner.height as usize;
        let max_scroll = rendered_left.len().saturating_sub(height);
        let offset = (*scroll as usize).min(max_scroll);
        *scroll = offset as u16;
        let visible: Vec<Line<'static>> = rendered_left
            .into_iter()
            .skip(offset)
            .take(height)
            .collect();
        frame.render_widget(Paragraph::new(visible), inner);
        return ModalLayout {
            rect,
            ..Default::default()
        };
    }

    let legend_height = legend_rows.len() as u16;
    let shortcuts_height = inner.height.saturating_sub(legend_height);
    let shortcuts_rows = shortcuts_height as usize;
    let max_scroll = rendered_left
        .len()
        .max(rendered_right.len())
        .saturating_sub(shortcuts_rows);
    let offset = (*scroll as usize).min(max_scroll);
    *scroll = offset as u16;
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
    let left_visible: Vec<Line<'static>> = rendered_left
        .into_iter()
        .skip(offset)
        .take(shortcuts_rows)
        .collect();
    let right_visible: Vec<Line<'static>> = rendered_right
        .into_iter()
        .skip(offset)
        .take(shortcuts_rows)
        .collect();
    frame.render_widget(Paragraph::new(left_visible), left_area);
    frame.render_widget(Paragraph::new(right_visible), right_area);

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
                    layout.rewind_confirm = Some(Rect::new(x, btn_y, confirm_w as u16, 1));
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
