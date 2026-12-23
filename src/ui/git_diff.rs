//! Read-only Git Changes / Diff viewer modal renderer.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect, Size};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState};
use tui_scrollview::{ScrollView, ScrollViewState, ScrollbarVisibility};
use unicode_width::UnicodeWidthChar;

use crate::git_diff::{DiffFileStatus, DiffLineKind, ParsedDiffFile};
use crate::state::{AppState, ClickKind, GitDiffFocus, GitDiffModal, Modal, ModalLayout};
use crate::ui::apply_line_hover_bg;
use crate::ui::composer::display_width;
use crate::ui::sidebar::fit_text;
use crate::ui::theme;

const MAX_DIFF_SCROLLVIEW_WIDTH: usize = 1_024;

fn diff_modal_rect(area: Rect) -> Rect {
    let margin_x = if area.width >= 50 { 2 } else { 0 };
    let margin_y = if area.height >= 16 { 1 } else { 0 };
    Rect {
        x: area.x + margin_x,
        y: area.y + margin_y,
        width: area.width.saturating_sub(margin_x * 2).max(1),
        height: area.height.saturating_sub(margin_y * 2).max(1),
    }
}

pub fn render_git_diff(frame: &mut Frame, area: Rect, state: &mut AppState) -> ModalLayout {
    let rect = diff_modal_rect(area);
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };

    let hover = state.hover_target.clone();
    let Some(Modal::GitDiff(modal)) = state.modal.as_mut() else {
        return layout;
    };

    frame.render_widget(Clear, rect);
    let title = format!(
        " Git Changes · {} ",
        fit_text(
            &modal.workspace_title,
            rect.width.saturating_sub(24) as usize
        )
    );
    let outer = Block::bordered()
        .title(Span::styled(
            title,
            Style::default()
                .fg(theme::active().accent)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(theme::active().accent));
    let inner = outer.inner(rect);
    frame.render_widget(outer, rect);

    if inner.width < 10 || inner.height < 5 {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "终端尺寸过小，无法显示 Diff",
                Style::default().fg(theme::active().warning),
            ))),
            inner,
        );
        return layout;
    }

    let show_turn_row = !modal.turn_changed_files.is_empty() && inner.height >= 10;
    let header_height = if show_turn_row { 2 } else { 1 };
    let [header_area, body_area, footer_area] = Layout::vertical([
        Constraint::Length(header_height),
        Constraint::Min(3),
        Constraint::Length(1),
    ])
    .areas(inner);

    render_summary_header(frame, header_area, modal, hover.as_ref(), &mut layout);

    if !modal.status_supported && !modal.diff_supported {
        let msg = vec![
            Line::from(""),
            Line::from(Span::styled(
                "当前主机 daemon 不支持 Git Changes / Diff 查看",
                Style::default()
                    .fg(theme::active().warning)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                "需要 daemon 支持 checkout.status.get.request / checkout.diff.get.request，请升级 daemon 后重试。",
                Style::default().fg(theme::active().muted),
            )),
        ];
        frame.render_widget(Paragraph::new(msg), body_area);
    } else {
        let (files_area, content_area) = if body_area.width >= 76 {
            let [left, right] =
                Layout::horizontal([Constraint::Percentage(32), Constraint::Percentage(68)])
                    .areas(body_area);
            (left, right)
        } else {
            let files_h = (body_area.height / 3)
                .clamp(4, 7)
                .min(body_area.height.saturating_sub(3).max(1));
            let [top, bottom] = Layout::vertical([Constraint::Length(files_h), Constraint::Min(3)])
                .areas(body_area);
            (top, bottom)
        };

        layout.git_diff_files_area = Some(files_area);
        layout.git_diff_content_area = Some(content_area);

        render_files_pane(frame, files_area, modal, hover.as_ref(), &mut layout);
        render_diff_pane(frame, content_area, modal);
    }

    render_footer(frame, footer_area, modal);
    layout
}

fn render_summary_header(
    frame: &mut Frame,
    area: Rect,
    modal: &GitDiffModal,
    hover: Option<&ClickKind>,
    layout: &mut ModalLayout,
) {
    let row0 = Rect::new(area.x, area.y, area.width, 1);
    let mut left_spans: Vec<Span<'static>> = Vec::new();

    if modal.status_loading {
        left_spans.push(Span::styled(
            "◌ 读取 Git 状态…",
            Style::default().fg(theme::active().warning),
        ));
    } else if let Some(err) = &modal.status_error {
        left_spans.push(Span::styled(
            format!("✕ {err}"),
            Style::default().fg(theme::active().danger),
        ));
    } else if let Some(st) = &modal.status {
        if !st.is_git {
            left_spans.push(Span::styled(
                "非 Git 仓库",
                Style::default().fg(theme::active().warning),
            ));
        } else {
            let branch = st.current_branch.as_deref().unwrap_or("DETACHED");
            left_spans.push(Span::styled(
                format!("⎇ {branch}"),
                Style::default()
                    .fg(theme::active().accent)
                    .add_modifier(Modifier::BOLD),
            ));
            if st.is_dirty {
                left_spans.push(Span::styled(
                    " ● dirty",
                    Style::default().fg(theme::active().warning),
                ));
            } else {
                left_spans.push(Span::styled(
                    " ✓ clean",
                    Style::default().fg(theme::active().success),
                ));
            }
            if let Some(ab) = st.ahead_behind
                && (ab.ahead > 0 || ab.behind > 0)
            {
                let base_label = st.base_ref.as_deref().unwrap_or("base");
                left_spans.push(Span::styled(
                    format!(" ({base_label}: ↑{} ↓{})", ab.ahead, ab.behind),
                    Style::default().fg(theme::active().muted),
                ));
            }
            if let (Some(a), Some(b)) = (st.ahead_of_origin, st.behind_of_origin)
                && (a > 0 || b > 0)
            {
                left_spans.push(Span::styled(
                    format!(" [remote ↑{a} ↓{b}]"),
                    Style::default().fg(theme::active().dim),
                ));
            }
            if st.has_conflicts {
                left_spans.push(Span::styled(
                    " ! CONFLICT",
                    Style::default()
                        .fg(theme::active().danger)
                        .add_modifier(Modifier::BOLD),
                ));
            }
        }
    } else if !modal.status_supported {
        left_spans.push(Span::styled(
            "Git 状态不可用",
            Style::default().fg(theme::active().dim),
        ));
    }

    let (file_count, total_add, total_del) = modal.totals();
    if !modal.diff_loading && modal.diff_error.is_none() && modal.diff_supported {
        left_spans.push(Span::styled("  ", Style::default()));
        left_spans.push(Span::styled(
            format!("{file_count} 文件"),
            Style::default().fg(theme::active().fg),
        ));
        if total_add > 0 || total_del > 0 {
            left_spans.push(Span::styled(
                format!(" +{total_add}"),
                Style::default().fg(theme::active().success),
            ));
            left_spans.push(Span::styled(
                format!(" -{total_del}"),
                Style::default().fg(theme::active().danger),
            ));
        }
    }

    // Action chips on the right side of header row 0: [m: Mode] [r: 刷新]
    let mode_text = format!("[m: {}]", modal.compare_mode.label());
    let refresh_text = "[r: 刷新]";
    let mode_w = display_width(&mode_text) as u16;
    let refresh_w = display_width(refresh_text) as u16;
    let chips_w = mode_w + 1 + refresh_w;

    let left_avail = row0.width.saturating_sub(chips_w + 1);
    if left_avail > 0 {
        let left_rect = Rect::new(row0.x, row0.y, left_avail, 1);
        frame.render_widget(Paragraph::new(Line::from(left_spans)), left_rect);
    }

    if row0.width > chips_w {
        let mode_rect = Rect::new(row0.x + row0.width - chips_w, row0.y, mode_w, 1);
        let refresh_rect = Rect::new(row0.x + row0.width - refresh_w, row0.y, refresh_w, 1);
        let mut mode_style = Style::default()
            .fg(theme::active().accent)
            .add_modifier(Modifier::BOLD);
        if hover == Some(&ClickKind::GitDiffMode) {
            mode_style = mode_style
                .bg(theme::active().hover_bg)
                .fg(theme::active().fg);
        }
        let mut refresh_style = Style::default().fg(theme::active().muted);
        if hover == Some(&ClickKind::GitDiffRefresh) {
            refresh_style = refresh_style
                .bg(theme::active().hover_bg)
                .fg(theme::active().fg);
        }
        frame.render_widget(
            Paragraph::new(Span::styled(mode_text, mode_style)),
            mode_rect,
        );
        frame.render_widget(
            Paragraph::new(Span::styled(refresh_text, refresh_style)),
            refresh_rect,
        );
        layout.git_diff_mode_btn = Some(mode_rect);
        layout.git_diff_refresh_btn = Some(refresh_rect);
    }

    if area.height >= 2 && !modal.turn_changed_files.is_empty() {
        let row1 = Rect::new(area.x, area.y + 1, area.width, 1);
        let prefix = format!("本轮改动 ({}): ", modal.turn_changed_files.len());
        let joined = modal.turn_changed_files.join(", ");
        let max_files_w = (row1.width as usize).saturating_sub(display_width(&prefix));
        let line = Line::from(vec![
            Span::styled(
                prefix,
                Style::default()
                    .fg(theme::active().attention)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                fit_text(&joined, max_files_w),
                Style::default().fg(theme::active().muted),
            ),
        ]);
        frame.render_widget(Paragraph::new(line), row1);
    }
}

fn render_files_pane(
    frame: &mut Frame,
    area: Rect,
    modal: &mut GitDiffModal,
    hover: Option<&ClickKind>,
    layout: &mut ModalLayout,
) {
    let focused = modal.focus == GitDiffFocus::Files;
    let title = format!(" 文件 ({}) ", modal.diff_files.len());
    let block = Block::bordered()
        .border_type(crate::ui::focus::focus_border_type(focused))
        .title(Span::styled(
            title,
            crate::ui::focus::focus_title_style(focused),
        ))
        .border_style(crate::ui::focus::focus_border_style(focused));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width == 0 || inner.height == 0 {
        return;
    }

    if !modal.diff_supported {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "Daemon 不支持 Diff",
                Style::default().fg(theme::active().dim),
            ))),
            inner,
        );
        return;
    }

    if modal.diff_loading && modal.diff_files.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "◌ 加载改动文件中…",
                Style::default().fg(theme::active().warning),
            ))),
            inner,
        );
        return;
    }

    if let Some(err) = &modal.diff_error {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                fit_text(err, inner.width as usize),
                Style::default().fg(theme::active().danger),
            ))),
            inner,
        );
        return;
    }

    if modal.diff_files.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "无改动文件",
                Style::default().fg(theme::active().dim),
            ))),
            inner,
        );
        return;
    }

    let visible_h = inner.height as usize;
    if modal.selected_file < modal.file_scroll {
        modal.file_scroll = modal.selected_file;
    } else if modal.selected_file >= modal.file_scroll + visible_h {
        modal.file_scroll = modal.selected_file + 1 - visible_h;
    }

    let width = inner.width as usize;
    let start = modal.file_scroll;
    let end = (start + visible_h).min(modal.diff_files.len());
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(end - start);

    for (offset, idx) in (start..end).enumerate() {
        let file = &modal.diff_files[idx];
        let is_selected = idx == modal.selected_file;
        let is_hovered = hover == Some(&ClickKind::GitDiffFileRow(idx));
        let badge = file.badge();
        let badge_color = match badge {
            "A" => theme::active().success,
            "D" => theme::active().danger,
            "R" => theme::active().attention,
            _ => theme::active().warning,
        };
        let stat_add = if file.additions > 0 {
            format!(" +{}", file.additions)
        } else {
            String::new()
        };
        let stat_del = if file.deletions > 0 {
            format!(" -{}", file.deletions)
        } else {
            String::new()
        };
        let stats_w = display_width(&stat_add) + display_width(&stat_del);
        let prefix = if is_selected { "▸ " } else { "  " };
        let path_avail = width.saturating_sub(4 + stats_w);
        let path_text = fit_text(&file.path, path_avail);

        let base_bg = if is_selected {
            Some(theme::active().dim)
        } else {
            None
        };
        let path_style = if is_selected {
            Style::default()
                .fg(theme::active().fg)
                .bg(theme::active().dim)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme::active().fg)
        };
        let mut badge_style = Style::default()
            .fg(badge_color)
            .add_modifier(Modifier::BOLD);
        let mut add_style = Style::default().fg(theme::active().success);
        let mut del_style = Style::default().fg(theme::active().danger);
        if let Some(bg) = base_bg {
            badge_style = badge_style.bg(bg);
            add_style = add_style.bg(bg);
            del_style = del_style.bg(bg);
        }

        let mut spans = vec![
            Span::styled(prefix.to_owned(), path_style),
            Span::styled(format!("{badge} "), badge_style),
            Span::styled(path_text, path_style),
        ];
        if !stat_add.is_empty() {
            spans.push(Span::styled(stat_add, add_style));
        }
        if !stat_del.is_empty() {
            spans.push(Span::styled(stat_del, del_style));
        }
        let mut line = Line::from(spans);
        if is_hovered {
            apply_line_hover_bg(&mut line, width, false);
        } else if is_selected {
            let used: usize = line.spans.iter().map(|s| display_width(&s.content)).sum();
            if used < width {
                line.spans.push(Span::styled(
                    " ".repeat(width - used),
                    Style::default().bg(theme::active().dim),
                ));
            }
        }
        lines.push(line);
        layout
            .git_diff_file_rows
            .push((inner.y + offset as u16, idx));
    }

    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_diff_pane(frame: &mut Frame, area: Rect, modal: &mut GitDiffModal) {
    let focused = modal.focus == GitDiffFocus::Diff;

    let mut flags = Vec::new();
    if modal.ignore_whitespace {
        flags.push("忽略空白");
    }
    if modal.wrap {
        flags.push("换行");
    }
    let flag_suffix = if flags.is_empty() {
        String::new()
    } else {
        format!(" [{}]", flags.join("·"))
    };

    let raw_title = if let Some(file) = modal.selected_diff_file() {
        format!(
            " {} (+{} -{}){} ",
            file.display_path(),
            file.additions,
            file.deletions,
            flag_suffix
        )
    } else {
        format!(" Unified Diff{} ", flag_suffix)
    };
    let title = fit_text(&raw_title, area.width.saturating_sub(2) as usize);

    let block = Block::bordered()
        .border_type(crate::ui::focus::focus_border_type(focused))
        .title(Span::styled(
            title,
            crate::ui::focus::focus_title_style(focused),
        ))
        .border_style(crate::ui::focus::focus_border_style(focused));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width == 0 || inner.height == 0 {
        return;
    }

    modal.diff_viewport_height = inner.height as usize;
    modal.diff_viewport_width = inner.width as usize;

    if !modal.diff_supported {
        modal.diff_max_scroll_y = 0;
        modal.diff_max_scroll_x = 0;
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "当前主机不支持 checkout.diff.get.request",
                Style::default().fg(theme::active().warning),
            ))),
            inner,
        );
        return;
    }

    if modal.diff_loading && modal.diff_files.is_empty() {
        modal.diff_max_scroll_y = 0;
        modal.diff_max_scroll_x = 0;
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "◌ 正在加载 Diff…",
                Style::default().fg(theme::active().warning),
            ))),
            inner,
        );
        return;
    }

    if let Some(err) = &modal.diff_error {
        modal.diff_max_scroll_y = 0;
        modal.diff_max_scroll_x = 0;
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled(
                    "加载 Diff 失败：",
                    Style::default()
                        .fg(theme::active().danger)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    err.clone(),
                    Style::default().fg(theme::active().danger),
                )),
            ]),
            inner,
        );
        return;
    }

    let Some(file) = modal.selected_diff_file().cloned() else {
        modal.diff_max_scroll_y = 0;
        modal.diff_max_scroll_x = 0;
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!(
                    "当前比较模式（{}）下无改动，按 m 切换比较模式或 r 刷新。",
                    modal.compare_mode.label()
                ),
                Style::default().fg(theme::active().dim),
            ))),
            inner,
        );
        return;
    };

    let content_width = inner.width.saturating_sub(1).max(1) as usize;
    let lines = build_unified_diff_lines(&file, modal.diff_too_large, modal.wrap, content_width);
    let total_lines = lines.len();
    let max_line_width = lines.iter().map(line_display_width).max().unwrap_or(0);

    let viewport_h = inner.height as usize;
    let max_scroll_y = total_lines
        .saturating_sub(viewport_h)
        .min(u16::MAX as usize) as u16;
    modal.diff_max_scroll_y = max_scroll_y;
    modal.diff_scroll_y = modal.diff_scroll_y.min(max_scroll_y);

    let has_vbar = total_lines > viewport_h;
    let text_area = if has_vbar && inner.width > 1 {
        Rect::new(inner.x, inner.y, inner.width - 1, inner.height)
    } else {
        inner
    };

    let max_scroll_x = if modal.wrap {
        0
    } else {
        max_line_width
            .min(MAX_DIFF_SCROLLVIEW_WIDTH)
            .saturating_sub(text_area.width as usize)
            .min(u16::MAX as usize) as u16
    };
    modal.diff_max_scroll_x = max_scroll_x;
    modal.diff_scroll_x = modal.diff_scroll_x.min(max_scroll_x);

    let start_y = modal.diff_scroll_y as usize;
    let end_y = (start_y + viewport_h).min(total_lines);
    let visible_lines: Vec<Line<'static>> = lines[start_y..end_y].to_vec();

    if modal.wrap || max_scroll_x == 0 {
        frame.render_widget(Paragraph::new(visible_lines), text_area);
    } else {
        let sv_width = (text_area.width as usize + max_scroll_x as usize)
            .min(MAX_DIFF_SCROLLVIEW_WIDTH)
            .max(text_area.width as usize) as u16;
        let sv_height = text_area.height.max(1);
        let mut scroll_view = ScrollView::new(Size::new(sv_width, sv_height))
            .vertical_scrollbar_visibility(ScrollbarVisibility::Never)
            .horizontal_scrollbar_visibility(ScrollbarVisibility::Never);
        scroll_view.render_widget(
            Paragraph::new(visible_lines),
            Rect::new(0, 0, sv_width, sv_height),
        );
        let mut sv_state = ScrollViewState::new();
        sv_state.set_offset(Position::new(modal.diff_scroll_x, 0));
        frame.render_stateful_widget(scroll_view, text_area, &mut sv_state);
    }

    if has_vbar && inner.width > 1 {
        let vbar_area = Rect::new(inner.x + inner.width - 1, inner.y, 1, inner.height);
        let mut sb_state = ScrollbarState::new(max_scroll_y as usize + 1)
            .position(modal.diff_scroll_y as usize)
            .viewport_content_length(viewport_h);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight),
            vbar_area,
            &mut sb_state,
        );
    }
}

pub fn build_unified_diff_lines(
    file: &ParsedDiffFile,
    diff_too_large: bool,
    wrap: bool,
    wrap_width: usize,
) -> Vec<Line<'static>> {
    let mut out: Vec<Line<'static>> = Vec::new();
    if diff_too_large {
        out.push(Line::from(Span::styled(
            "⚠ 工作区完整 Diff 过大，部分内容可能已被截断",
            Style::default().fg(theme::active().warning),
        )));
    }

    match file.status {
        DiffFileStatus::Binary => {
            out.push(Line::from(Span::styled(
                format!("二进制文件：{}（不展示文本 diff）", file.display_path()),
                Style::default().fg(theme::active().warning),
            )));
            return out;
        }
        DiffFileStatus::TooLarge => {
            out.push(Line::from(Span::styled(
                format!(
                    "文件 diff 过大：{}（已由 daemon 省略）",
                    file.display_path()
                ),
                Style::default().fg(theme::active().warning),
            )));
            return out;
        }
        DiffFileStatus::Ok => {}
    }

    if file.hunks.is_empty() {
        let note = if file.is_new {
            "新文件（空内容或无文本变更）"
        } else if file.is_deleted {
            "已删除文件（无文本变更）"
        } else if file.old_path.is_some() {
            "文件重命名（内容无变化）"
        } else {
            "无文本 hunk 变更"
        };
        out.push(Line::from(Span::styled(
            note.to_owned(),
            Style::default().fg(theme::active().dim),
        )));
        return out;
    }

    for hunk in &file.hunks {
        let mut old_ln = hunk.old_start;
        let mut new_ln = hunk.new_start;
        let has_explicit_header = hunk
            .lines
            .first()
            .is_some_and(|l| l.kind == DiffLineKind::Header);
        if !has_explicit_header {
            let header = format!(
                "@@ -{},{} +{},{} @@",
                hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
            );
            push_diff_line(
                &mut out,
                Line::from(Span::styled(
                    header,
                    Style::default()
                        .fg(theme::active().accent)
                        .bg(theme::active().diff_hunk_bg)
                        .add_modifier(Modifier::BOLD),
                )),
                wrap,
                wrap_width,
            );
        }

        for dl in &hunk.lines {
            let line = match dl.kind {
                DiffLineKind::Header => Line::from(Span::styled(
                    dl.content.clone(),
                    Style::default()
                        .fg(theme::active().accent)
                        .bg(theme::active().diff_hunk_bg)
                        .add_modifier(Modifier::BOLD),
                )),
                DiffLineKind::Add => {
                    let gutter = format!("     {:>4} │ ", new_ln);
                    new_ln = new_ln.saturating_add(1);
                    Line::from(vec![
                        Span::styled(
                            gutter,
                            Style::default()
                                .fg(theme::active().dim)
                                .bg(theme::active().diff_add_bg),
                        ),
                        Span::styled(
                            "+",
                            Style::default()
                                .fg(theme::active().success)
                                .bg(theme::active().diff_add_bg)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            dl.content.clone(),
                            Style::default()
                                .fg(theme::active().success)
                                .bg(theme::active().diff_add_bg),
                        ),
                    ])
                }
                DiffLineKind::Remove => {
                    let gutter = format!("{:>4}      │ ", old_ln);
                    old_ln = old_ln.saturating_add(1);
                    Line::from(vec![
                        Span::styled(
                            gutter,
                            Style::default()
                                .fg(theme::active().dim)
                                .bg(theme::active().diff_remove_bg),
                        ),
                        Span::styled(
                            "-",
                            Style::default()
                                .fg(theme::active().danger)
                                .bg(theme::active().diff_remove_bg)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            dl.content.clone(),
                            Style::default()
                                .fg(theme::active().danger)
                                .bg(theme::active().diff_remove_bg),
                        ),
                    ])
                }
                DiffLineKind::Context => {
                    let gutter = format!("{:>4} {:>4} │ ", old_ln, new_ln);
                    old_ln = old_ln.saturating_add(1);
                    new_ln = new_ln.saturating_add(1);
                    Line::from(vec![
                        Span::styled(gutter, Style::default().fg(theme::active().dim)),
                        Span::styled(" ", Style::default().fg(theme::active().dim)),
                        Span::styled(
                            dl.content.clone(),
                            Style::default().fg(theme::active().muted),
                        ),
                    ])
                }
            };
            push_diff_line(&mut out, line, wrap, wrap_width);
        }
    }

    out
}

fn push_diff_line(
    out: &mut Vec<Line<'static>>,
    line: Line<'static>,
    wrap: bool,
    wrap_width: usize,
) {
    if !wrap || line_display_width(&line) <= wrap_width.max(1) {
        out.push(line);
        return;
    }
    let width = wrap_width.max(1);
    let mut current: Vec<Span<'static>> = Vec::new();
    let mut col = 0usize;
    for span in line.spans {
        let style = span.style;
        let mut buf = String::new();
        for ch in span.content.chars() {
            let w = UnicodeWidthChar::width(ch).unwrap_or(0);
            if col > 0 && col + w > width {
                if !buf.is_empty() {
                    current.push(Span::styled(std::mem::take(&mut buf), style));
                }
                out.push(Line::from(std::mem::take(&mut current)));
                col = 0;
            }
            buf.push(ch);
            col += w;
        }
        if !buf.is_empty() {
            current.push(Span::styled(buf, style));
        }
    }
    if !current.is_empty() {
        out.push(Line::from(current));
    }
}

fn line_display_width(line: &Line<'_>) -> usize {
    line.spans.iter().map(|s| display_width(&s.content)).sum()
}

fn render_footer(frame: &mut Frame, area: Rect, modal: &GitDiffModal) {
    let focus_hint = match modal.focus {
        GitDiffFocus::Files => "焦点:文件",
        GitDiffFocus::Diff => "焦点:Diff",
    };
    let text = format!(
        "{focus_hint} │ Tab 切栏 · j/k 移动 · PgUp/PgDn 翻页 · [/] 切文件 · m 比较模式 · w 忽略空白 · W 换行 · r 刷新 · Esc 关闭"
    );
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            fit_text(&text, area.width as usize),
            Style::default().fg(theme::active().dim),
        ))),
        area,
    );
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::git_diff::{AheadBehind, CheckoutStatus, DiffHunk, DiffLine};

    fn render_buffer_text(width: u16, height: u16, state: &mut AppState) -> (String, ModalLayout) {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut layout = ModalLayout::default();
        terminal
            .draw(|frame| {
                layout = render_git_diff(frame, frame.area(), state);
            })
            .unwrap();
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..height {
            let mut x = 0;
            while x < width {
                let sym = buf[(x, y)].symbol();
                out.push_str(sym);
                let w = display_width(sym).max(1) as u16;
                x = x.saturating_add(w);
            }
            out.push('\n');
        }
        (out, layout)
    }

    fn sample_modal() -> GitDiffModal {
        let mut modal = GitDiffModal::new(
            "ws-1".to_owned(),
            "ait-tui".to_owned(),
            "local".to_owned(),
            "/repo".to_owned(),
            true,
            true,
            vec!["src/main.rs".to_owned()],
        );
        modal.status_loading = false;
        modal.diff_loading = false;
        modal.status = Some(CheckoutStatus {
            cwd: "/repo".to_owned(),
            is_git: true,
            current_branch: Some("feat/t5-git-diff".to_owned()),
            is_dirty: true,
            base_ref: Some("master".to_owned()),
            ahead_behind: Some(AheadBehind {
                ahead: 2,
                behind: 1,
            }),
            ..Default::default()
        });
        modal.diff_files = vec![
            ParsedDiffFile {
                path: "src/main.rs".to_owned(),
                old_path: None,
                is_new: false,
                is_deleted: false,
                additions: 2,
                deletions: 1,
                status: DiffFileStatus::Ok,
                hunks: vec![DiffHunk {
                    old_start: 1,
                    old_count: 2,
                    new_start: 1,
                    new_count: 3,
                    lines: vec![
                        DiffLine {
                            kind: DiffLineKind::Header,
                            content: "@@ -1,2 +1,3 @@ fn main()".to_owned(),
                        },
                        DiffLine {
                            kind: DiffLineKind::Context,
                            content: "fn main() {".to_owned(),
                        },
                        DiffLine {
                            kind: DiffLineKind::Remove,
                            content: "    old();".to_owned(),
                        },
                        DiffLine {
                            kind: DiffLineKind::Add,
                            content: "    new_a();".to_owned(),
                        },
                        DiffLine {
                            kind: DiffLineKind::Add,
                            content: "    new_b();".to_owned(),
                        },
                    ],
                }],
            },
            ParsedDiffFile {
                path: "assets/icon.png".to_owned(),
                old_path: None,
                is_new: true,
                is_deleted: false,
                additions: 0,
                deletions: 0,
                status: DiffFileStatus::Binary,
                hunks: vec![],
            },
        ];
        modal
    }

    #[test]
    fn render_wide_and_narrow_git_diff_modal() {
        let mut state = AppState::new("ws://local".to_owned());
        state.modal = Some(Modal::GitDiff(Box::new(sample_modal())));

        let (wide, layout) = render_buffer_text(120, 32, &mut state);
        assert!(wide.contains("feat/t5-git-diff"), "wide:\n{wide}");
        assert!(wide.contains("dirty"), "wide:\n{wide}");
        assert!(wide.contains("↑2 ↓1"), "wide:\n{wide}");
        assert!(wide.contains("src/main.rs"), "wide:\n{wide}");
        assert!(wide.contains("new_a();"), "wide:\n{wide}");
        assert!(wide.contains("本轮改动 (1)"), "wide:\n{wide}");
        assert!(layout.git_diff_files_area.is_some());
        assert!(layout.git_diff_content_area.is_some());
        assert_eq!(layout.git_diff_file_rows.len(), 2);
        assert!(layout.git_diff_mode_btn.is_some());
        assert!(layout.git_diff_refresh_btn.is_some());

        // Narrow terminal stacks panes vertically without panicking.
        let (narrow, narrow_layout) = render_buffer_text(60, 20, &mut state);
        assert!(narrow.contains("Git Changes"), "narrow:\n{narrow}");
        assert!(narrow.contains("src/main.rs"), "narrow:\n{narrow}");
        let files_rect = narrow_layout.git_diff_files_area.unwrap();
        let diff_rect = narrow_layout.git_diff_content_area.unwrap();
        assert!(
            files_rect.y < diff_rect.y,
            "expected stacked layout on narrow terminal"
        );
    }

    #[test]
    fn render_unsupported_empty_and_binary_states() {
        let mut state = AppState::new("ws://local".to_owned());
        state.modal = Some(Modal::GitDiff(Box::new(GitDiffModal::new(
            "ws-1".to_owned(),
            "ait-tui".to_owned(),
            "local".to_owned(),
            "/repo".to_owned(),
            false,
            false,
            vec![],
        ))));
        let (unsupported, _) = render_buffer_text(90, 20, &mut state);
        assert!(
            unsupported.contains("不支持 Git Changes / Diff"),
            "unsupported:\n{unsupported}"
        );

        let mut modal = sample_modal();
        modal.diff_files.clear();
        state.modal = Some(Modal::GitDiff(Box::new(modal)));
        let (empty, _) = render_buffer_text(90, 20, &mut state);
        assert!(empty.contains("无改动"), "empty:\n{empty}");

        let mut binary_modal = sample_modal();
        binary_modal.selected_file = 1;
        state.modal = Some(Modal::GitDiff(Box::new(binary_modal)));
        let (binary, _) = render_buffer_text(90, 20, &mut state);
        assert!(binary.contains("二进制文件"), "binary:\n{binary}");
    }
}
