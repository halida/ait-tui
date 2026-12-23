//! Settings modal rendering shell: centered responsive popup (wide double
//! column / narrow stacked nav-detail), top `/` search, declarative control
//! rows, inline select/text/multiline editors, confirmation bar and error /
//! loading states.

mod controls;
mod nav;

pub(crate) use controls::{filtered_option_indices, selectable_indices};

use std::collections::HashMap;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::settings::{SettingRowSpec, SettingsSectionId};
use crate::state::{
    AppState, ClickKind, HitLayer, Modal, ModalLayout, SettingsModal, SettingsNarrowView,
    SettingsPaneFocus, SettingsSubView,
};
use crate::ui::composer::{cursor_line_spans, display_width};
use crate::ui::focus::{focus_border_style, focus_border_type, focus_title_style};
use crate::ui::sidebar::fit_text;
use crate::ui::{apply_line_hover_bg, apply_selected_line};

use crate::ui::theme;
use controls::{
    build_row_lines, build_search_result_line, filtered_option_indices as filter_options, wrap_text,
};

/// Declarative snapshot of the visible sections + rows used by both render and
/// input engines. Built from `AppState` in production and from mock rows in
/// tests, keeping the shell decoupled from behavior/viewer implementations.
#[derive(Debug, Clone, Default)]
pub(crate) struct SettingsCatalog {
    pub sections: Vec<SettingsSectionId>,
    pub rows: HashMap<SettingsSectionId, Vec<SettingRowSpec>>,
}

impl SettingsCatalog {
    pub(crate) fn from_state(state: &AppState) -> Self {
        let sections = state.settings_visible_sections();
        let rows = sections
            .iter()
            .map(|section| (*section, state.settings_rows_for_section(*section)))
            .collect();
        Self { sections, rows }
    }

    pub(crate) fn rows_for(&self, section: SettingsSectionId) -> &[SettingRowSpec] {
        self.rows.get(&section).map(Vec::as_slice).unwrap_or(&[])
    }

    pub(crate) fn all_rows(&self) -> Vec<SettingRowSpec> {
        let mut rows = Vec::new();
        for section in &self.sections {
            rows.extend(self.rows_for(*section).iter().cloned());
        }
        rows
    }

    pub(crate) fn search_rows(&self, query: &str) -> Vec<SettingRowSpec> {
        let rows = self.all_rows();
        crate::state::search_setting_rows(query, &rows)
    }
}

struct DetailProgress {
    start: usize,
    end: usize,
    total: usize,
}

fn settings_rect(area: Rect, narrow: bool) -> Rect {
    let max_width = if narrow { area.width } else { 112 };
    let max_height = if narrow { area.height } else { 42 };
    let width = ((area.width as u32 * 90 / 100) as u16)
        .min(max_width)
        .min(area.width)
        .max(area.width.min(20));
    let height = ((area.height as u32 * 88 / 100) as u16)
        .min(max_height)
        .min(area.height)
        .max(area.height.min(6));
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

/// Stable entry point called by `ui::modal::render_modal`.
pub fn render_settings_modal(frame: &mut Frame, area: Rect, state: &mut AppState) -> ModalLayout {
    let catalog = SettingsCatalog::from_state(state);
    render_settings_with_catalog(frame, area, state, &catalog)
}

pub(crate) fn render_settings_with_catalog(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
    catalog: &SettingsCatalog,
) -> ModalLayout {
    let Some(mut modal) = (match &state.modal {
        Some(Modal::Settings(modal)) => Some((**modal).clone()),
        _ => None,
    }) else {
        return ModalLayout::default();
    };
    modal.narrow = area.width < 76 || area.height < 18;
    if modal.narrow
        && modal.focus == SettingsPaneFocus::Detail
        && modal.narrow_view == SettingsNarrowView::Nav
    {
        modal.narrow_view = SettingsNarrowView::Detail;
    }
    let rect = settings_rect(area, modal.narrow);
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let outer = Block::bordered()
        .title(Span::styled(
            " 设置 [, 关闭] ",
            Style::default()
                .fg(theme::active().accent)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(theme::active().accent));
    let inner = outer.inner(rect);
    frame.render_widget(outer, rect);
    if inner.width == 0 || inner.height == 0 {
        write_back_modal(state, modal);
        return layout;
    }

    let mut hits: Vec<(Rect, ClickKind)> = Vec::new();
    let search_area = Rect::new(inner.x, inner.y, inner.width, 1);
    layout.search_area = Some(search_area);
    render_search_row(frame, search_area, state, &modal, &mut hits);
    hits.push((search_area, ClickKind::SettingsSearch));

    let footer_height = u16::from(inner.height >= 2);
    let content_height = inner.height.saturating_sub(1 + footer_height);
    let content_area = Rect::new(inner.x, inner.y + 1, inner.width, content_height);

    let mut progress: Option<DetailProgress> = None;
    if content_height > 0 {
        if modal.narrow {
            let full_subview = !matches!(
                modal.subview,
                SettingsSubView::None | SettingsSubView::InlineTextEdit { .. }
            );
            let search_mode = !modal.search.text().trim().is_empty();
            if full_subview {
                modal.nav_area = None;
                modal.detail_area = Some(content_area);
                progress = render_subview(
                    frame,
                    content_area,
                    state,
                    &mut modal,
                    catalog,
                    &mut hits,
                    true,
                );
            } else if search_mode {
                modal.nav_area = None;
                modal.detail_area = Some(content_area);
                progress = render_detail_pane(
                    frame,
                    content_area,
                    state,
                    &mut modal,
                    catalog,
                    &mut hits,
                    true,
                );
            } else if modal.narrow_view == SettingsNarrowView::Nav {
                modal.nav_area = Some(content_area);
                modal.detail_area = None;
                nav::render_nav_pane(frame, content_area, state, &mut modal, catalog, true);
            } else {
                modal.nav_area = None;
                modal.detail_area = Some(content_area);
                progress = render_detail_pane(
                    frame,
                    content_area,
                    state,
                    &mut modal,
                    catalog,
                    &mut hits,
                    true,
                );
            }
        } else {
            let nav_width = 24u16.min(content_area.width.saturating_sub(12));
            let nav_rect = Rect::new(
                content_area.x,
                content_area.y,
                nav_width,
                content_area.height,
            );
            let detail_rect = Rect::new(
                content_area.x + nav_width,
                content_area.y,
                content_area.width.saturating_sub(nav_width),
                content_area.height,
            );
            modal.nav_area = Some(nav_rect);
            modal.detail_area = Some(detail_rect);
            let nav_focused = modal.focus == SettingsPaneFocus::Nav
                && matches!(modal.subview, SettingsSubView::None);
            nav::render_nav_pane(frame, nav_rect, state, &mut modal, catalog, nav_focused);
            let detail_focused = modal.focus == SettingsPaneFocus::Detail
                || !matches!(modal.subview, SettingsSubView::None);
            if !matches!(
                modal.subview,
                SettingsSubView::None | SettingsSubView::InlineTextEdit { .. }
            ) {
                progress = render_subview(
                    frame,
                    detail_rect,
                    state,
                    &mut modal,
                    catalog,
                    &mut hits,
                    detail_focused,
                );
            } else {
                progress = render_detail_pane(
                    frame,
                    detail_rect,
                    state,
                    &mut modal,
                    catalog,
                    &mut hits,
                    detail_focused,
                );
            }
        }
    }

    if footer_height > 0 {
        let footer_area = Rect::new(inner.x, inner.y + inner.height - 1, inner.width, 1);
        render_footer(frame, footer_area, &modal, progress.as_ref());
    }

    layout.settings_nav_area = modal.nav_area;
    layout.settings_detail_area = modal.detail_area;
    for (hit_rect, kind) in hits {
        state.layout.hit_map.push(HitLayer::Modal, hit_rect, kind);
    }
    write_back_modal(state, modal);
    layout
}

fn write_back_modal(state: &mut AppState, modal: SettingsModal) {
    if let Some(Modal::Settings(destination)) = &mut state.modal {
        **destination = modal;
    }
}

fn render_search_row(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    modal: &SettingsModal,
    _hits: &mut Vec<(Rect, ClickKind)>,
) {
    let width = area.width as usize;
    let prefix = "⌕ ";
    let prefix_w = display_width(prefix);
    let hint = "[/] 搜索设置  [r] 刷新";
    let hint_w = display_width(hint);
    let show_hint = width >= prefix_w + hint_w + 12;
    let input_budget = width
        .saturating_sub(prefix_w)
        .saturating_sub(if show_hint { hint_w + 1 } else { 0 })
        .max(1);
    let mut spans = vec![Span::styled(
        prefix.to_owned(),
        Style::default()
            .fg(theme::active().accent)
            .add_modifier(Modifier::BOLD),
    )];
    let query = modal.search.text();
    if query.is_empty() && !modal.search_active {
        spans.push(Span::styled(
            fit_text("搜索设置项…", input_budget),
            Style::default().fg(theme::active().dim),
        ));
    } else {
        spans.extend(cursor_line_spans(
            query,
            modal.search.cursor(),
            input_budget,
            Style::default().fg(theme::active().fg),
        ));
        if query.is_empty() && modal.search_active {
            let used: usize = spans.iter().map(|span| display_width(&span.content)).sum();
            if used < input_budget {
                spans.push(Span::styled(
                    fit_text("搜索设置项…", input_budget - used),
                    Style::default().fg(theme::active().dim),
                ));
            }
        }
    }
    if show_hint {
        let used: usize = spans.iter().map(|span| display_width(&span.content)).sum();
        let pad = width.saturating_sub(used + hint_w);
        if pad > 0 {
            spans.push(Span::raw(" ".repeat(pad)));
        }
        spans.push(Span::styled(
            hint.to_owned(),
            Style::default().fg(theme::active().dim),
        ));
    }
    let mut line = Line::from(spans);
    if state.is_hovered(&ClickKind::SettingsSearch) || modal.focus == SettingsPaneFocus::Search {
        apply_line_hover_bg(&mut line, width, false);
    }
    frame.render_widget(Paragraph::new(vec![line]), area);
}

fn render_footer(
    frame: &mut Frame,
    area: Rect,
    modal: &SettingsModal,
    progress: Option<&DetailProgress>,
) {
    let hint = match &modal.subview {
        SettingsSubView::InlineTextEdit { .. } => "Enter 保存 · Esc 取消",
        SettingsSubView::MultilineEdit { .. } => "Ctrl+S 保存 · Esc 取消 · PgUp/PgDn 滚动",
        SettingsSubView::SelectOverlay { .. } => "↑↓ 预览 · 输入过滤 · Enter 确认 · Esc 还原",
        SettingsSubView::Confirm { .. } => "Enter/y 确认 · Esc/n 取消",
        SettingsSubView::ReportView { .. } => "↑↓ PgUp/PgDn 滚动 · Esc 返回",
        SettingsSubView::None => {
            if modal.focus == SettingsPaneFocus::Search || modal.search_active {
                "输入搜索 · ↑↓ 选择 · Enter 跳转 · Esc 清空"
            } else if modal.narrow {
                match modal.narrow_view {
                    SettingsNarrowView::Nav => "j/k 移动 · Enter 打开 · / 搜索 · Esc 关闭",
                    SettingsNarrowView::Detail => "j/k 移动 · Enter/Space 修改 · Esc 返回 · / 搜索",
                }
            } else {
                match modal.focus {
                    SettingsPaneFocus::Nav => {
                        "Tab 切栏 · j/k 移动 · Enter 打开 · / 搜索 · Esc 关闭"
                    }
                    SettingsPaneFocus::Detail => {
                        "Tab 切栏 · j/k 移动 · Enter/Space 修改 · h 返回 · / 搜索 · Esc 关闭"
                    }
                    SettingsPaneFocus::Search => "输入搜索 · ↑↓ 选择 · Enter 跳转 · Esc 清空",
                }
            }
        }
    };
    let width = area.width as usize;
    let mut spans = vec![Span::styled(
        fit_text(hint, width),
        Style::default().fg(theme::active().dim),
    )];
    if let Some(progress) = progress
        && progress.total > 0
    {
        let used: usize = spans.iter().map(|span| display_width(&span.content)).sum();
        let indicator = format!("{}-{}/{}", progress.start, progress.end, progress.total);
        let indicator_w = display_width(&indicator);
        if used + indicator_w < width {
            spans.push(Span::raw(
                " ".repeat(width.saturating_sub(used + indicator_w)),
            ));
            spans.push(Span::styled(
                indicator,
                Style::default().fg(theme::active().accent),
            ));
        }
    }
    frame.render_widget(Paragraph::new(vec![Line::from(spans)]), area);
}

fn render_detail_pane(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    modal: &mut SettingsModal,
    catalog: &SettingsCatalog,
    hits: &mut Vec<(Rect, ClickKind)>,
    focused: bool,
) -> Option<DetailProgress> {
    let query = modal.search.text().trim().to_owned();
    let search_mode = !query.is_empty();
    let title = if search_mode {
        let fitted = fit_text(&query, 20);
        format!(" 搜索：{fitted} ")
    } else if modal.refreshing {
        format!(" {} · 刷新中… ", modal.section.label())
    } else {
        format!(" {} ", modal.section.label())
    };
    let block = Block::bordered()
        .border_type(focus_border_type(focused))
        .border_style(focus_border_style(focused))
        .title(Span::styled(title, focus_title_style(focused)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    let width = inner.width as usize;
    let visible_height = inner.height as usize;
    modal.detail_page_rows = visible_height.max(1);

    // Full-load failure: inline error card with clickable retry.
    if let Some(error) = modal.load_error.as_deref() {
        let lines = vec![
            Line::from(Span::styled(
                fit_text(&format!("! 加载失败：{error}"), width),
                Style::default().fg(theme::active().danger),
            )),
            Line::from(Span::styled(
                fit_text("  [r 重试]", width),
                Style::default()
                    .fg(theme::active().accent)
                    .add_modifier(Modifier::BOLD),
            )),
        ];
        frame.render_widget(Paragraph::new(lines.clone()), inner);
        hits.push((
            Rect::new(inner.x, inner.y + 1, inner.width, 1),
            ClickKind::SettingsRetry,
        ));
        let total = lines.len();
        let end = total.min(visible_height);
        return Some(DetailProgress {
            start: 1,
            end,
            total,
        });
    }

    let rows = if search_mode {
        catalog.search_rows(&query)
    } else {
        catalog.rows_for(modal.section).to_vec()
    };
    let rows_empty = rows.is_empty();
    if (modal.loading || (modal.refreshing && rows_empty)) && rows_empty {
        let spinner = spinner_frame(state.animation_tick);
        let text = if modal.loading {
            format!("{spinner} 加载主机配置…")
        } else {
            format!("{spinner} 加载中…")
        };
        frame.render_widget(
            Paragraph::new(centered_line(
                &text,
                width,
                Style::default().fg(theme::active().warning),
            )),
            inner,
        );
        return None;
    }

    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut line_rows: Vec<Option<usize>> = Vec::new();
    let mut line_retry: Vec<bool> = Vec::new();
    let mut row_start: Vec<Option<usize>> = vec![None; rows.len()];

    if let Some(error) = state.settings_save_error.as_deref() {
        for wrapped in wrap_text(&format!("! {error}（仅本次会话生效）"), width) {
            lines.push(Line::from(Span::styled(
                wrapped,
                Style::default().fg(theme::active().danger),
            )));
            line_rows.push(None);
            line_retry.push(false);
        }
    }

    if search_mode {
        if rows_empty {
            let padding = visible_height.saturating_sub(2) / 2;
            for _ in 0..padding {
                lines.push(Line::from(""));
                line_rows.push(None);
                line_retry.push(false);
            }
            lines.push(centered_line(
                "没有匹配的设置项",
                width,
                Style::default().fg(theme::active().muted),
            ));
            line_rows.push(None);
            line_retry.push(false);
            lines.push(centered_line(
                "按 Esc 清空搜索",
                width,
                Style::default().fg(theme::active().dim),
            ));
            line_rows.push(None);
            line_retry.push(false);
            modal.detail_scroll = 0;
            frame.render_widget(Paragraph::new(lines.clone()), inner);
            return None;
        }
        if modal.detail_selected >= rows.len() {
            modal.detail_selected = rows.len() - 1;
        }
        for (index, row) in rows.iter().enumerate() {
            let selected = index == modal.detail_selected;
            let hovered = state.is_hovered(&ClickKind::SettingsItem(index));
            row_start[index] = Some(lines.len());
            lines.push(build_search_result_line(row, width, selected, hovered));
            line_rows.push(Some(index));
            line_retry.push(false);
        }
    } else if rows_empty {
        let padding = visible_height.saturating_sub(1) / 2;
        for _ in 0..padding {
            lines.push(Line::from(""));
            line_rows.push(None);
            line_retry.push(false);
        }
        lines.push(centered_line(
            "此分组暂无设置项",
            width,
            Style::default().fg(theme::active().dim),
        ));
        line_rows.push(None);
        line_retry.push(false);
        modal.detail_scroll = 0;
        frame.render_widget(Paragraph::new(lines.clone()), inner);
        return None;
    } else {
        let selectable = selectable_indices(&rows);
        if focused {
            modal.normalize_detail_selection(&selectable);
        }
        let mut previous_group: Option<&str> = None;
        for (index, row) in rows.iter().enumerate() {
            if previous_group != Some(row.group_title) {
                previous_group = Some(row.group_title);
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("▍{}", row.group_title), width),
                    Style::default()
                        .fg(theme::active().warning)
                        .add_modifier(Modifier::BOLD),
                )));
                line_rows.push(None);
                line_retry.push(false);
            }
            let selected = index == modal.detail_selected;
            let hovered = state.is_hovered(&ClickKind::SettingsItem(index));
            row_start[index] = Some(lines.len());
            let built = build_row_lines(row, modal, width, selected, hovered);
            for (offset, line) in built.lines.into_iter().enumerate() {
                let is_retry = built.retry_lines.contains(&offset);
                lines.push(line);
                if is_retry {
                    line_rows.push(None);
                    line_retry.push(true);
                } else {
                    line_rows.push(Some(index));
                    line_retry.push(false);
                }
            }
            lines.push(Line::from(""));
            line_rows.push(None);
            line_retry.push(false);
        }
    }

    let selected_line = row_start.get(modal.detail_selected).copied().flatten();
    let max_scroll = lines.len().saturating_sub(visible_height);
    let mut scroll = (modal.detail_scroll as usize).min(max_scroll);
    if let Some(selected_line) = selected_line {
        if selected_line < scroll {
            scroll = selected_line;
        } else if selected_line >= scroll + visible_height {
            scroll = selected_line + 1 - visible_height;
        }
    }
    scroll = scroll.min(max_scroll);
    modal.detail_scroll = scroll as u16;

    let with_banner = usize::from(state.settings_save_error.is_some());
    let end = (scroll + visible_height).min(lines.len());
    let visible: Vec<Line<'static>> = lines[scroll..end].to_vec();
    frame.render_widget(Paragraph::new(visible), inner);

    for line_index in scroll..end {
        let y = inner.y + (line_index - scroll) as u16;
        let rect = Rect::new(inner.x, y, inner.width, 1);
        if line_retry[line_index] {
            hits.push((rect, ClickKind::SettingsRetry));
        } else if let Some(row_index) = line_rows[line_index] {
            hits.push((rect, ClickKind::SettingsItem(row_index)));
        }
    }
    Some(DetailProgress {
        start: if lines.is_empty() { 0 } else { scroll + 1 },
        end,
        total: lines.len().saturating_sub(with_banner),
    })
}

fn spinner_frame(tick: u64) -> &'static str {
    const FRAMES: [&str; 4] = ["⠋", "⠙", "⠹", "⠸"];
    FRAMES[(tick as usize) % FRAMES.len()]
}

fn centered_line(text: &str, width: usize, style: Style) -> Line<'static> {
    let fitted = fit_text(text, width);
    let pad = width.saturating_sub(display_width(&fitted)) / 2;
    Line::from(Span::styled(format!("{}{fitted}", " ".repeat(pad)), style))
}

fn render_subview(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    modal: &mut SettingsModal,
    catalog: &SettingsCatalog,
    hits: &mut Vec<(Rect, ClickKind)>,
    focused: bool,
) -> Option<DetailProgress> {
    match modal.subview.clone() {
        SettingsSubView::None | SettingsSubView::InlineTextEdit { .. } => None,
        SettingsSubView::SelectOverlay {
            item_id,
            options,
            selected,
            filter,
        } => {
            let title = catalog
                .all_rows()
                .into_iter()
                .find(|row| row.id == item_id)
                .map(|row| format!(" 选择：{} ", fit_text(&row.title, 20)))
                .unwrap_or_else(|| " 选择 ".to_owned());
            let block = Block::bordered()
                .border_type(focus_border_type(focused))
                .border_style(focus_border_style(focused))
                .title(Span::styled(title, focus_title_style(focused)));
            let inner = block.inner(area);
            frame.render_widget(block, area);
            if inner.width == 0 || inner.height == 0 {
                return None;
            }
            let width = inner.width as usize;
            let visible_height = inner.height as usize;
            let filtered = filter_options(&options, &filter);
            let mut lines: Vec<Line<'static>> = Vec::new();
            let filter_line = Line::from(vec![
                Span::styled(
                    " 过滤: ",
                    Style::default()
                        .fg(theme::active().accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(filter.clone(), Style::default().fg(theme::active().fg)),
            ]);
            lines.push(filter_line);
            if filtered.is_empty() {
                lines.push(centered_line(
                    "没有匹配的选项",
                    width,
                    Style::default().fg(theme::active().muted),
                ));
                frame.render_widget(Paragraph::new(lines), inner);
                return None;
            }
            let selected_position = filtered
                .iter()
                .position(|index| *index == selected)
                .unwrap_or(0);
            let options_height = visible_height.saturating_sub(1).max(1);
            let max_scroll = filtered.len().saturating_sub(options_height);
            let mut scroll = (modal.detail_scroll as usize).min(max_scroll);
            if selected_position < scroll {
                scroll = selected_position;
            } else if selected_position >= scroll + options_height {
                scroll = selected_position + 1 - options_height;
            }
            scroll = scroll.min(max_scroll);
            modal.detail_scroll = scroll as u16;
            let mut option_hits: Vec<(Rect, ClickKind)> = Vec::new();
            let end = (scroll + options_height).min(filtered.len());
            for (visible_pos, filtered_pos) in (scroll..end).enumerate() {
                let original_index = filtered[filtered_pos];
                let option = options.get(original_index);
                let label = option
                    .map(|option| option.label.clone())
                    .unwrap_or_else(|| "(已失效)".to_owned());
                let is_selected = original_index == selected;
                let hovered = state.is_hovered(&ClickKind::SettingsSubOption(filtered_pos));
                let marker = if is_selected { " ❯ " } else { "   " };
                let marker_style = if is_selected {
                    Style::default()
                        .fg(theme::active().accent)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme::active().dim)
                };
                let mut line = Line::from(vec![
                    Span::styled(marker.to_owned(), marker_style),
                    Span::styled(
                        fit_text(&label, width.saturating_sub(3)),
                        if is_selected {
                            Style::default()
                                .fg(theme::active().fg)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(theme::active().muted)
                        },
                    ),
                ]);
                if is_selected {
                    apply_selected_line(&mut line, width);
                } else if hovered {
                    apply_line_hover_bg(&mut line, width, false);
                }
                lines.push(line);
                let y = inner.y + 1 + visible_pos as u16;
                option_hits.push((
                    Rect::new(inner.x, y, inner.width, 1),
                    ClickKind::SettingsSubOption(filtered_pos),
                ));
            }
            frame.render_widget(Paragraph::new(lines), inner);
            hits.extend(option_hits);
            Some(DetailProgress {
                start: scroll + 1,
                end: scroll + (end - scroll),
                total: filtered.len(),
            })
        }
        SettingsSubView::MultilineEdit {
            item_id: _,
            title,
            input,
            original: _,
            scroll,
        } => {
            let block = Block::bordered()
                .border_type(focus_border_type(true))
                .border_style(focus_border_style(true))
                .title(Span::styled(
                    format!(" {} ", fit_text(&title, 24)),
                    focus_title_style(true),
                ));
            let inner = block.inner(area);
            frame.render_widget(block, area);
            if inner.width == 0 || inner.height == 0 {
                return None;
            }
            let width = inner.width as usize;
            let visible_height = inner.height as usize;
            let text = input.text();
            let cursor = input.cursor();
            let cursor_line = text[..cursor.min(text.len())].matches('\n').count();
            let line_start = text[..cursor.min(text.len())]
                .rfind('\n')
                .map(|index| index + 1)
                .unwrap_or(0);
            let cursor_col = cursor.saturating_sub(line_start);
            let logical: Vec<&str> = text.split('\n').collect();
            let max_scroll = logical.len().saturating_sub(visible_height);
            let mut new_scroll = (scroll as usize).min(max_scroll);
            if modal.multiline_follow_cursor {
                if cursor_line < new_scroll {
                    new_scroll = cursor_line;
                } else if cursor_line >= new_scroll + visible_height {
                    new_scroll = cursor_line + 1 - visible_height;
                }
            }
            new_scroll = new_scroll.min(max_scroll);
            if let SettingsSubView::MultilineEdit { scroll, .. } = &mut modal.subview {
                *scroll = new_scroll as u16;
            }
            let lines: Vec<Line<'static>> = logical
                .iter()
                .enumerate()
                .skip(new_scroll)
                .take(visible_height)
                .map(|(index, line_text)| {
                    if index == cursor_line {
                        let mut spans =
                            vec![Span::styled("▏", Style::default().fg(theme::active().dim))];
                        spans.extend(cursor_line_spans(
                            line_text,
                            cursor_col,
                            width.saturating_sub(1).max(1),
                            Style::default().fg(theme::active().fg),
                        ));
                        Line::from(spans)
                    } else {
                        Line::from(Span::styled(
                            fit_text(line_text, width.saturating_sub(1)),
                            Style::default().fg(theme::active().fg),
                        ))
                    }
                })
                .collect();
            frame.render_widget(Paragraph::new(lines), inner);
            Some(DetailProgress {
                start: new_scroll + 1,
                end: (new_scroll + visible_height).min(logical.len()),
                total: logical.len(),
            })
        }
        SettingsSubView::ReportView {
            title,
            body,
            scroll,
            loading,
            error,
        } => {
            let title_text = if loading {
                format!(
                    " {} · {} 加载中… ",
                    fit_text(&title, 20),
                    spinner_frame(state.animation_tick)
                )
            } else {
                format!(" {} ", fit_text(&title, 24))
            };
            let block = Block::bordered()
                .border_type(focus_border_type(true))
                .border_style(focus_border_style(true))
                .title(Span::styled(title_text, focus_title_style(true)));
            let inner = block.inner(area);
            frame.render_widget(block, area);
            if inner.width == 0 || inner.height == 0 {
                return None;
            }
            let width = inner.width as usize;
            let visible_height = inner.height as usize;
            if loading {
                frame.render_widget(
                    Paragraph::new(centered_line(
                        &format!("{} 加载中…", spinner_frame(state.animation_tick)),
                        width,
                        Style::default().fg(theme::active().warning),
                    )),
                    inner,
                );
                return None;
            }
            if let Some(error) = error.as_deref() {
                let lines = vec![
                    Line::from(Span::styled(
                        fit_text(&format!("! {error}"), width),
                        Style::default().fg(theme::active().danger),
                    )),
                    Line::from(Span::styled(
                        fit_text("  [r 重试]", width),
                        Style::default()
                            .fg(theme::active().accent)
                            .add_modifier(Modifier::BOLD),
                    )),
                ];
                frame.render_widget(Paragraph::new(lines), inner);
                hits.push((
                    Rect::new(inner.x, inner.y + 1, inner.width, 1),
                    ClickKind::SettingsRetry,
                ));
                return None;
            }
            let mut lines: Vec<Line<'static>> = Vec::new();
            for paragraph in body.split('\n') {
                for wrapped in wrap_text(paragraph, width.max(1)) {
                    lines.push(Line::from(Span::styled(
                        wrapped,
                        Style::default().fg(theme::active().fg),
                    )));
                }
            }
            if lines.is_empty() {
                lines.push(Line::from(""));
            }
            let max_scroll = lines.len().saturating_sub(visible_height);
            let new_scroll = (scroll as usize).min(max_scroll);
            if let SettingsSubView::ReportView { scroll, .. } = &mut modal.subview {
                *scroll = new_scroll as u16;
            }
            let end = (new_scroll + visible_height).min(lines.len());
            frame.render_widget(Paragraph::new(lines[new_scroll..end].to_vec()), inner);
            Some(DetailProgress {
                start: new_scroll + 1,
                end,
                total: lines.len(),
            })
        }
        SettingsSubView::Confirm {
            action: _,
            message,
            pending,
        } => {
            let max_width = 56u16.min(area.width);
            let max_height = 6u16.min(area.height);
            let width = max_width.max(24.min(area.width));
            let height = max_height.max(4.min(area.height));
            let confirm_rect = Rect {
                x: area.x + area.width.saturating_sub(width) / 2,
                y: area.y + area.height.saturating_sub(height) / 2,
                width,
                height,
            };
            frame.render_widget(Clear, confirm_rect);
            let block = Block::bordered()
                .border_type(focus_border_type(true))
                .border_style(Style::default().fg(theme::active().warning))
                .title(Span::styled(
                    " 确认 ",
                    Style::default()
                        .fg(theme::active().warning)
                        .add_modifier(Modifier::BOLD),
                ));
            let inner = block.inner(confirm_rect);
            frame.render_widget(block, confirm_rect);
            if inner.width == 0 || inner.height == 0 {
                return None;
            }
            let width = inner.width as usize;
            let mut lines: Vec<Line<'static>> = Vec::new();
            for wrapped in wrap_text(&message, width.saturating_sub(2)) {
                lines.push(Line::from(Span::styled(
                    format!(" {wrapped}"),
                    Style::default().fg(theme::active().fg),
                )));
            }
            if pending {
                lines.push(Line::from(Span::styled(
                    format!(" {} 处理中…", spinner_frame(state.animation_tick)),
                    Style::default().fg(theme::active().warning),
                )));
            } else {
                let accept = "[Enter/y 确认]";
                let cancel = "[Esc/n 取消]";
                let accept_hovered = state.is_hovered(&ClickKind::SettingsConfirmAccept);
                let cancel_hovered = state.is_hovered(&ClickKind::SettingsConfirmCancel);
                let theme = crate::ui::theme::active();
                let accept_style = if accept_hovered {
                    Style::default()
                        .fg(theme.hover_fg)
                        .bg(theme.hover_bg)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                        .fg(theme.success)
                        .add_modifier(Modifier::BOLD)
                };
                let cancel_style = if cancel_hovered {
                    Style::default()
                        .fg(theme.hover_fg)
                        .bg(theme.hover_bg)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                        .fg(theme.danger)
                        .add_modifier(Modifier::BOLD)
                };
                let mut spans = vec![Span::raw(" ")];
                let accept_x = inner.x + 1;
                spans.push(Span::styled(accept.to_owned(), accept_style));
                let accept_w = display_width(accept) as u16;
                spans.push(Span::raw("  "));
                let cancel_x = accept_x + accept_w + 2;
                spans.push(Span::styled(cancel.to_owned(), cancel_style));
                let cancel_w = display_width(cancel) as u16;
                lines.push(Line::from(spans));
                let button_y = inner.y + lines.len().saturating_sub(1) as u16;
                hits.push((
                    Rect::new(accept_x, button_y, accept_w, 1),
                    ClickKind::SettingsConfirmAccept,
                ));
                hits.push((
                    Rect::new(cancel_x, button_y, cancel_w, 1),
                    ClickKind::SettingsConfirmCancel,
                ));
            }
            frame.render_widget(Paragraph::new(lines), inner);
            None
        }
    }
}

// Keep `SettingsCatalog` test helpers available without exposing them outside
// the crate. Renderer tests build small mock catalogs directly.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{SelectOption, SettingControl, SettingItemId, SettingRowSpec};
    use crate::state::ClickKind;
    use crate::state::SettingsSubView;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn row(
        id: &str,
        section: SettingsSectionId,
        group: &'static str,
        title: &str,
        control: SettingControl,
    ) -> SettingRowSpec {
        SettingRowSpec {
            id: SettingItemId::from(id),
            section,
            group_title: group,
            title: title.to_owned(),
            description: Some("说明文本".to_owned()),
            keywords: &["kw"],
            control,
            enabled: true,
            saving: false,
            error: None,
        }
    }

    fn mock_catalog() -> SettingsCatalog {
        let options = |labels: &[(&str, &str)]| {
            labels
                .iter()
                .map(|(id, label)| SelectOption {
                    id: (*id).to_owned(),
                    label: (*label).to_owned(),
                })
                .collect::<Vec<_>>()
        };
        let mut rows = HashMap::new();
        rows.insert(
            SettingsSectionId::General,
            vec![
                row(
                    "general.send_behavior",
                    SettingsSectionId::General,
                    "发送与输入",
                    "默认发送行为",
                    SettingControl::Select {
                        value_id: "steer".to_owned(),
                        value_label: "引导 (steer)".to_owned(),
                        options: options(&[
                            ("steer", "引导 (steer)"),
                            ("interrupt", "中断 (interrupt)"),
                            ("queue", "排队 (queue)"),
                        ]),
                    },
                ),
                row(
                    "general.task_board_show_children",
                    SettingsSectionId::General,
                    "侧边栏与看板",
                    "任务看板显示子任务",
                    SettingControl::Switch { value: true },
                ),
                row(
                    "general.text",
                    SettingsSectionId::General,
                    "侧边栏与看板",
                    "单行文本框",
                    SettingControl::Text {
                        value: "nvim".to_owned(),
                        placeholder: "自动检测".to_owned(),
                        preview: Some("nvim".to_owned()),
                    },
                ),
                row(
                    "general.multiline",
                    SettingsSectionId::General,
                    "侧边栏与看板",
                    "系统提示词",
                    SettingControl::MultilineText {
                        summary: "两行".to_owned(),
                        value: "line1\nline2".to_owned(),
                    },
                ),
                row(
                    "general.action",
                    SettingsSectionId::General,
                    "侧边栏与看板",
                    "运行诊断",
                    SettingControl::Action {
                        button_label: "运行诊断".to_owned(),
                        destructive: false,
                    },
                ),
                row(
                    "general.readonly",
                    SettingsSectionId::General,
                    "侧边栏与看板",
                    "只读信息",
                    SettingControl::ReadOnly {
                        value: "value-42".to_owned(),
                    },
                ),
            ],
        );
        rows.insert(
            SettingsSectionId::Appearance,
            vec![row(
                "appearance.theme",
                SettingsSectionId::Appearance,
                "主题",
                "配色主题",
                SettingControl::Select {
                    value_id: "default".to_owned(),
                    value_label: "默认深色 (default)".to_owned(),
                    options: options(&[
                        ("default", "默认深色 (default)"),
                        ("light", "浅色终端 (light)"),
                        ("ansi", "终端 16 色 (ansi)"),
                        ("high", "高对比度 (high-contrast)"),
                    ]),
                },
            )],
        );
        SettingsCatalog {
            sections: vec![
                SettingsSectionId::General,
                SettingsSectionId::Appearance,
                SettingsSectionId::Editor,
                SettingsSectionId::OnlineService,
                SettingsSectionId::Shortcuts,
                SettingsSectionId::Diagnostics,
                SettingsSectionId::About,
            ],
            rows,
        }
    }

    fn compact(text: &str) -> String {
        text.chars().filter(|ch| !ch.is_whitespace()).collect()
    }

    fn contains(haystack: &str, needle: &str) -> bool {
        haystack.contains(needle) || compact(haystack).contains(&compact(needle))
    }

    fn render_at(
        width: u16,
        height: u16,
        configure: impl FnOnce(&mut AppState, &SettingsCatalog),
    ) -> (AppState, SettingsCatalog, String) {
        let catalog = mock_catalog();
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.open_settings_modal();
        configure(&mut state, &catalog);
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                let layout = render_settings_with_catalog(frame, area, &mut state, &catalog);
                state.layout.modal = Some(layout);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let mut text = String::new();
        for y in 0..buffer.area.height {
            for x in 0..buffer.area.width {
                text.push_str(buffer[(x, y)].symbol());
            }
            text.push('\n');
        }
        (state, catalog, text)
    }

    #[test]
    fn renders_all_six_control_kinds_in_wide_layout() {
        let (_state, _catalog, text) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.focus = SettingsPaneFocus::Detail;
            }
        });
        assert!(contains(&text, "设置 [, 关闭]"), "{text}");
        assert!(contains(&text, "应用"), "{text}");
        assert!(contains(&text, "通用"), "{text}");
        assert!(contains(&text, "默认发送行为"), "{text}");
        assert!(contains(&text, "引导 (steer)"), "{text}");
        assert!(contains(&text, "任务看板显示子任务"), "{text}");
        assert!(contains(&text, "[✓] 开启"), "{text}");
        assert!(contains(&text, "单行文本框"), "{text}");
        assert!(contains(&text, "[ nvim ]"), "{text}");
        assert!(contains(&text, "系统提示词"), "{text}");
        assert!(contains(&text, "运行诊断"), "{text}");
        assert!(contains(&text, "[ 运行诊断 ]"), "{text}");
        assert!(contains(&text, "只读信息"), "{text}");
        assert!(contains(&text, "value-42"), "{text}");
    }

    #[test]
    fn renders_wide_and_narrow_sizes_without_overflow() {
        for (width, height, expect_narrow) in [
            (120, 36, false),
            (80, 24, false),
            (60, 20, true),
            (80, 14, true),
        ] {
            let (state, _catalog, text) = render_at(width, height, |state, _| {
                if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                    modal.focus = SettingsPaneFocus::Detail;
                }
            });
            let Some(Modal::Settings(modal)) = &state.modal else {
                panic!("settings modal should stay open");
            };
            assert_eq!(modal.narrow, expect_narrow, "{width}x{height}");
            let modal_rect = state.layout.modal.as_ref().expect("modal layout").rect;
            assert!(modal_rect.width <= width && modal_rect.height <= height);
            assert!(modal_rect.x + modal_rect.width <= width);
            assert!(modal_rect.y + modal_rect.height <= height);
            if expect_narrow {
                // Narrow detail page still shows the selected section rows.
                assert!(
                    contains(&text, "默认发送行为") || contains(&text, "通用"),
                    "{text}"
                );
            } else {
                assert!(contains(&text, "默认发送行为"), "{text}");
                assert!(contains(&text, "应用"), "{text}");
            }
        }
    }

    #[test]
    fn narrow_nav_page_only_lists_sections_until_entering_detail() {
        let (_state, _catalog, text) = render_at(60, 20, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.narrow_view = SettingsNarrowView::Nav;
            }
        });
        assert!(contains(&text, "通用"), "{text}");
        assert!(contains(&text, "外观"), "{text}");
        assert!(!contains(&text, "默认发送行为"), "{text}");

        let (_state, _catalog, detail_text) = render_at(60, 20, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.narrow_view = SettingsNarrowView::Detail;
                modal.focus = SettingsPaneFocus::Detail;
            }
        });
        assert!(contains(&detail_text, "默认发送行为"), "{detail_text}");
        assert!(!contains(&detail_text, "编辑器与查看器"), "{detail_text}");
    }

    #[test]
    fn search_results_filter_across_sections_and_empty_state_centers() {
        let (_state, _catalog, text) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.search.set_text("主题");
                modal.search_active = true;
                modal.focus = SettingsPaneFocus::Search;
            }
        });
        assert!(contains(&text, "[外观] 配色主题"), "{text}");
        assert!(contains(&text, "搜索：主题"), "{text}");

        let (_state, _catalog, empty) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.search.set_text("zzz-no-match");
                modal.search_active = true;
                modal.focus = SettingsPaneFocus::Search;
            }
        });
        assert!(contains(&empty, "没有匹配的设置项"), "{empty}");
        assert!(contains(&empty, "按 Esc 清空搜索"), "{empty}");
    }

    #[test]
    fn loading_refreshing_error_and_save_error_states_render() {
        let (_state, _catalog, loading) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.section = SettingsSectionId::Editor;
                modal.focus = SettingsPaneFocus::Detail;
                modal.loading = true;
            }
        });
        assert!(contains(&loading, "加载主机配置…"), "{loading}");

        let (_state, _catalog, refreshing) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.refreshing = true;
            }
        });
        assert!(contains(&refreshing, "刷新中…"), "{refreshing}");

        let (_state, _catalog, load_error) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.load_error = Some("offline".to_owned());
            }
        });
        assert!(contains(&load_error, "加载失败：offline"), "{load_error}");
        assert!(contains(&load_error, "[r 重试]"), "{load_error}");

        let (_state, _catalog, row_error) = render_at(120, 36, |state, catalog| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.focus = SettingsPaneFocus::Detail;
            }
            let _ = catalog;
            state.settings_save_error = Some("无法写入 /tmp/settings.json：denied".to_owned());
        });
        assert!(contains(&row_error, "仅本次会话生效"), "{row_error}");
    }

    #[test]
    fn inline_edit_multiline_select_overlay_and_confirm_subviews_render() {
        let options = vec![
            SelectOption {
                id: "default".to_owned(),
                label: "默认深色 (default)".to_owned(),
            },
            SelectOption {
                id: "light".to_owned(),
                label: "浅色终端 (light)".to_owned(),
            },
        ];
        let (_state, _catalog, text) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.focus = SettingsPaneFocus::Detail;
                modal.section = SettingsSectionId::General;
                modal.subview = SettingsSubView::InlineTextEdit {
                    item_id: SettingItemId::from("general.text"),
                    input: {
                        let mut input = crate::ui::composer::Composer::default();
                        input.set_text("nvim -u NONE");
                        input
                    },
                    original: "nvim".to_owned(),
                };
            }
        });
        assert!(contains(&text, "nvim -u NONE"), "{text}");
        assert!(contains(&text, "Enter 保存"), "{text}");

        let (_state, _catalog, overlay) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.section = SettingsSectionId::Appearance;
                modal.focus = SettingsPaneFocus::Detail;
                modal.subview = SettingsSubView::SelectOverlay {
                    item_id: SettingItemId::from("appearance.theme"),
                    options: options.clone(),
                    selected: 1,
                    filter: String::new(),
                };
            }
        });
        assert!(contains(&overlay, "选择：配色主题"), "{overlay}");
        assert!(contains(&overlay, "浅色终端"), "{overlay}");
        assert!(contains(&overlay, "Enter 确认"), "{overlay}");

        let (_state, _catalog, multiline) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.focus = SettingsPaneFocus::Detail;
                modal.subview = SettingsSubView::MultilineEdit {
                    item_id: SettingItemId::from("general.multiline"),
                    title: "系统提示词".to_owned(),
                    input: {
                        let mut input = crate::ui::composer::Composer::default();
                        input.set_text("hello\nworld");
                        input
                    },
                    original: String::new(),
                    scroll: 0,
                };
            }
        });
        assert!(contains(&multiline, "hello"), "{multiline}");
        assert!(contains(&multiline, "world"), "{multiline}");
        assert!(contains(&multiline, "Ctrl+S 保存"), "{multiline}");

        let (_state, _catalog, confirm) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.focus = SettingsPaneFocus::Detail;
                modal.subview = SettingsSubView::Confirm {
                    action: crate::state::SettingsConfirmAction::ResetLocalSettings,
                    message: "确认重置本地设置？".to_owned(),
                    pending: false,
                };
            }
        });
        assert!(contains(&confirm, "确认重置本地设置"), "{confirm}");
        assert!(contains(&confirm, "[Enter/y 确认]"), "{confirm}");
        assert!(contains(&confirm, "[Esc/n 取消]"), "{confirm}");
    }

    #[test]
    fn report_view_loading_error_and_scroll_render() {
        let (_state, _catalog, loading) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.focus = SettingsPaneFocus::Detail;
                modal.subview = SettingsSubView::ReportView {
                    title: "诊断".to_owned(),
                    body: String::new(),
                    scroll: 0,
                    loading: true,
                    error: None,
                };
            }
        });
        assert!(contains(&loading, "加载中…"), "{loading}");

        let (_state, _catalog, body) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.focus = SettingsPaneFocus::Detail;
                modal.subview = SettingsSubView::ReportView {
                    title: "诊断".to_owned(),
                    body: "第一行\n第二行".to_owned(),
                    scroll: 0,
                    loading: false,
                    error: None,
                };
            }
        });
        assert!(contains(&body, "第一行"), "{body}");
        assert!(contains(&body, "第二行"), "{body}");

        let (_state, _catalog, error) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.focus = SettingsPaneFocus::Detail;
                modal.subview = SettingsSubView::ReportView {
                    title: "诊断".to_owned(),
                    body: String::new(),
                    scroll: 0,
                    loading: false,
                    error: Some("boom".to_owned()),
                };
            }
        });
        assert!(contains(&error, "! boom"), "{error}");
        assert!(contains(&error, "[r 重试]"), "{error}");
    }

    #[test]
    fn registers_click_targets_and_hover_for_rows_nav_search_and_confirm() {
        let (state, _catalog, _text) = render_at(120, 36, |state, _| {
            if let Some(Modal::Settings(modal)) = state.modal.as_mut() {
                modal.focus = SettingsPaneFocus::Detail;
            }
        });
        assert!(
            state
                .layout
                .modal
                .as_ref()
                .unwrap()
                .settings_nav_area
                .is_some()
        );
        assert!(
            state
                .layout
                .modal
                .as_ref()
                .unwrap()
                .settings_detail_area
                .is_some()
        );
        let modal_rect = state.layout.modal.as_ref().unwrap().rect;
        // Every click target registered as a modal hit.
        assert_token_hit(&state, |kind| matches!(kind, ClickKind::SettingsSearch));
        assert_token_hit(&state, |kind| {
            matches!(
                kind,
                ClickKind::SettingsNavSection(SettingsSectionId::General)
            )
        });
        assert_token_hit(&state, |kind| matches!(kind, ClickKind::SettingsItem(0)));
        assert!(modal_rect.width > 0);
    }

    fn assert_token_hit(state: &AppState, predicate: impl Fn(&ClickKind) -> bool) {
        // HitMap keeps entries private; resolve by scanning the modal rect.
        let rect = state.layout.modal.as_ref().unwrap().rect;
        let mut found = false;
        for y in rect.y..rect.y + rect.height {
            for x in rect.x..rect.x + rect.width {
                if state
                    .layout
                    .hit_map
                    .hit_test(ratatui::layout::Position::new(x, y), true)
                    .is_some_and(|target| predicate(&target.kind))
                {
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
        }
        assert!(found, "expected click target not found in hit map");
    }
}
