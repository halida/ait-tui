use super::*;

pub(super) fn render_archive_workspace(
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

pub(super) fn render_rename(frame: &mut Frame, area: Rect, modal: &RenameAgentModal) -> ModalLayout {
    render_rename_modal(
        frame,
        area,
        " Rename Tab ",
        &modal.name,
        modal.error.as_deref(),
        modal.pending,
    )
}

pub(super) fn render_rename_workspace(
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

pub(super) fn render_rename_modal(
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

pub(super) fn composer_field_line(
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

pub(super) fn render_new_workspace(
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

