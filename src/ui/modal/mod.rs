use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::online::Phase as OnlinePhase;
use crate::state::{
    AppState, ArchiveWorkspaceModal, ClickKind, HitLayer, HitMap, Modal, ModalFocus, ModalLayout,
    NewAgentModal, NewWorkspaceModal, ONLINE_ENTRY_LABELS, PAGE_SCROLL_LINES, PickerKind,
    PickerModal, RenameAgentModal, RenameWorkspaceModal, ShareFileModal, WorkspaceField,
    WorkspaceKind, WorktreeAction, format_file_size,
};
use crate::ui::composer::{cursor_line_spans, display_width};
use crate::ui::sidebar::{AGENT_STATUS_LEGEND, fit_text};
use crate::ui::{apply_line_hover_bg, apply_selected_line};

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
    let layout = render_modal_inner(frame, area, state);
    let online_active = state.online_active;
    if let (Some(modal), Some(modal_layout)) = (&state.modal, &layout) {
        register_modal_hits(&mut state.layout.hit_map, modal, modal_layout, online_active);
    }
    layout
}

fn modal_row_rect(modal: &ModalLayout, y: u16) -> Rect {
    Rect::new(
        modal.rect.x.saturating_add(1),
        y,
        modal.rect.width.saturating_sub(2),
        1,
    )
}

fn inner_row_rect(container: Rect, y: u16) -> Rect {
    Rect::new(
        container.x.saturating_add(1),
        y,
        container.width.saturating_sub(2),
        1,
    )
}

fn register_modal_hits(
    hit_map: &mut HitMap,
    modal: &Modal,
    layout: &ModalLayout,
    online_active: bool,
) {
    let push = |hit_map: &mut HitMap, kind: ClickKind, rect: Option<Rect>| {
        hit_map.push_opt(HitLayer::Modal, rect, kind);
    };
    match modal {
        Modal::Online(_) if !online_active => {
            for (y, index) in &layout.provider_rows {
                push(
                    hit_map,
                    ClickKind::OnlineChoice(*index),
                    Some(modal_row_rect(layout, *y)),
                );
            }
        }
        Modal::Picker(_) => {
            for (y, filtered_pos) in &layout.picker_rows {
                push(
                    hit_map,
                    ClickKind::PickerChoice(*filtered_pos),
                    Some(modal_row_rect(layout, *y)),
                );
            }
        }
        Modal::NewWorkspace(_) => {
            for (y, index) in &layout.new_workspace_dir_rows {
                push(
                    hit_map,
                    ClickKind::NewWorkspaceDirectorySuggestion(*index),
                    Some(modal_row_rect(layout, *y)),
                );
            }
        }
        Modal::NewAgent(_) => {
            push(hit_map, ClickKind::NewAgentSearchArea, layout.search_area);
            for (y, index) in &layout.search_rows {
                push(
                    hit_map,
                    ClickKind::NewAgentSearchRow(*index),
                    Some(modal_row_rect(layout, *y)),
                );
            }
            for (y, index) in &layout.provider_rows {
                push(
                    hit_map,
                    ClickKind::NewAgentProviderRow(*index),
                    Some(modal_row_rect(layout, *y)),
                );
            }
            for (y, index) in &layout.model_rows {
                push(
                    hit_map,
                    ClickKind::NewAgentModelRow(*index),
                    Some(modal_row_rect(layout, *y)),
                );
            }
            push(hit_map, ClickKind::NewAgentPrompt, layout.prompt_area);
        }
        Modal::ShareFile(_) => {
            push(hit_map, ClickKind::ShareFileConfirm, Some(layout.rect));
        }
        Modal::Question(_) => {
            for (rect, index) in &layout.question_tabs {
                push(hit_map, ClickKind::QuestionTab(*index), Some(*rect));
            }
            for (rect, index) in &layout.question_options {
                push(hit_map, ClickKind::QuestionOption(*index), Some(*rect));
            }
            push(
                hit_map,
                ClickKind::QuestionOtherInput,
                layout.question_other_input,
            );
            push(hit_map, ClickKind::QuestionDismiss, layout.question_dismiss);
            push(hit_map, ClickKind::QuestionPrimary, layout.question_primary);
        }
        Modal::PermissionDetail(_) => {
            push(
                hit_map,
                ClickKind::PermissionModalPrev,
                layout.permission_prev,
            );
            push(
                hit_map,
                ClickKind::PermissionModalNext,
                layout.permission_next,
            );
            push(
                hit_map,
                ClickKind::PermissionModalPlanToggle,
                layout.permission_plan_toggle,
            );
            push(
                hit_map,
                ClickKind::PermissionModalCheckStatus,
                layout.permission_check_status,
            );
            for (rect, index) in &layout.permission_actions {
                push(
                    hit_map,
                    ClickKind::PermissionModalAction(*index),
                    Some(*rect),
                );
            }
        }
        Modal::CommandCenter(_) => {
            push(
                hit_map,
                ClickKind::CommandCenterScope,
                layout.command_center_scope,
            );
            push(hit_map, ClickKind::CommandCenterSearch, layout.search_area);
            for (y, index) in &layout.command_center_rows {
                push(
                    hit_map,
                    ClickKind::CommandCenterRow(*index),
                    Some(modal_row_rect(layout, *y)),
                );
            }
        }
        Modal::Rewind(_) => {
            for (y, index) in &layout.rewind_rows {
                push(
                    hit_map,
                    ClickKind::RewindOption(*index),
                    Some(modal_row_rect(layout, *y)),
                );
            }
            push(hit_map, ClickKind::RewindConfirm, layout.rewind_confirm);
            push(hit_map, ClickKind::RewindBack, layout.rewind_back);
            push(hit_map, ClickKind::RewindCancel, layout.rewind_cancel);
        }
        Modal::GitDiff(_) => {
            push(hit_map, ClickKind::GitDiffMode, layout.git_diff_mode_btn);
            push(
                hit_map,
                ClickKind::GitDiffRefresh,
                layout.git_diff_refresh_btn,
            );
            if let Some(files_area) = layout.git_diff_files_area {
                for (y, index) in &layout.git_diff_file_rows {
                    push(
                        hit_map,
                        ClickKind::GitDiffFileRow(*index),
                        Some(inner_row_rect(files_area, *y)),
                    );
                }
            }
            push(
                hit_map,
                ClickKind::GitDiffContent,
                layout.git_diff_content_area,
            );
        }
        _ => {}
    }
}

fn render_modal_inner(
    frame: &mut Frame,
    area: Rect,
    state: &mut AppState,
) -> Option<ModalLayout> {
    if matches!(state.modal, Some(Modal::Usage(_))) {
        return Some(crate::ui::usage::render_usage(frame, area, state));
    }
    if matches!(state.modal, Some(Modal::ContextUsage(_))) {
        return Some(render_context_usage(frame, area, state));
    }
    if matches!(state.modal, Some(Modal::QueuedMessages(_))) {
        return Some(render_queued_messages(frame, area, state));
    }
    if matches!(state.modal, Some(Modal::SideQuestions(_))) {
        return Some(render_side_questions(frame, area, state));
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
    if matches!(state.modal, Some(Modal::Settings(_))) {
        return Some(crate::ui::settings::render_settings_modal(
            frame, area, state,
        ));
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
    if matches!(state.modal, Some(Modal::NewWorkspace(_))) {
        let hover = state.hover_target.clone();
        if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
            return Some(render_new_workspace(frame, area, modal, hover.as_ref()));
        }
    }
    let modal = state.modal.as_ref()?;
    match modal {
        Modal::Help => None,
        Modal::Settings(_) => None,
        Modal::NewAgent(modal) => Some(render_new_agent(frame, area, modal, state)),
        Modal::NewWorkspace(_) => None,
        Modal::ArchiveWorkspace(modal) => Some(render_archive_workspace(frame, area, modal)),
        Modal::ShareFile(modal) => {
            Some(render_share_file(frame, area, modal, state.hover_target.as_ref()))
        }
        Modal::Picker(modal) => {
            Some(render_picker(frame, area, modal, state.hover_target.as_ref()))
        }
        Modal::Online(_) => None,
        Modal::Usage(_) => None,
        Modal::ContextUsage(_) => None,
        Modal::QueuedMessages(_) => None,
        Modal::SideQuestions(_) => None,
        Modal::CommandCenter(_) => None,
        Modal::RenameAgent(modal) => Some(render_rename(frame, area, modal)),
        Modal::RenameWorkspace(modal) => Some(render_rename_workspace(frame, area, modal)),
        Modal::Question(_) => None,
        Modal::PermissionDetail(_) => None,
        Modal::Rewind(modal) => Some(render_rewind(frame, area, modal, state.hover_target.as_ref())),
        Modal::GitDiff(_) => None,
    }
}


pub(crate) mod help;
mod help_render;
mod new_agent;
mod online;
mod picker_share;
mod queued_messages;
mod rewind_fork;
mod side_questions;
mod workspace;

use help_render::*;
use new_agent::*;
use online::*;
use picker_share::*;
use queued_messages::*;
use rewind_fork::*;
use side_questions::*;
use workspace::*;
