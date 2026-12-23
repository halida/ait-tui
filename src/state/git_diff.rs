//! State management for the read-only Git Changes / Diff viewer modal (`Modal::GitDiff`).

use serde_json::Value;

use crate::git_diff::{
    CHECKOUT_DIFF_GET_METHOD, CHECKOUT_STATUS_GET_METHOD, CheckoutStatus, DiffCompareMode,
    ParsedDiffFile, checkout_diff_request_params, checkout_status_request_params,
    diff_files_totals, extract_latest_turn_changed_files, parse_checkout_diff_response,
    parse_checkout_status_response,
};

use super::{
    Action, AppState, Modal, OTHER_WORKSPACE_ID, PAGE_SCROLL_LINES, PendingRequest, RequestKind,
    effective_host_id,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorkspaceDiffStats {
    pub file_count: usize,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GitDiffFocus {
    #[default]
    Files,
    Diff,
}

#[derive(Debug, Clone)]
pub struct GitDiffModal {
    pub workspace_id: String,
    pub workspace_title: String,
    pub host_id: String,
    pub cwd: String,
    pub status_supported: bool,
    pub diff_supported: bool,
    pub status_loading: bool,
    pub diff_loading: bool,
    pub status: Option<CheckoutStatus>,
    pub status_error: Option<String>,
    pub diff_files: Vec<ParsedDiffFile>,
    pub diff_error: Option<String>,
    pub diff_too_large: bool,
    pub compare_mode: DiffCompareMode,
    pub ignore_whitespace: bool,
    pub wrap: bool,
    pub focus: GitDiffFocus,
    pub selected_file: usize,
    pub file_scroll: usize,
    pub diff_scroll_y: u16,
    pub diff_scroll_x: u16,
    pub diff_max_scroll_y: u16,
    pub diff_max_scroll_x: u16,
    pub diff_viewport_height: usize,
    pub diff_viewport_width: usize,
    /// Files modified by tool calls in the active agent's latest turn (best-effort summary).
    pub turn_changed_files: Vec<String>,
    pub revision: u64,
    /// Sequence of the currently accepted diff request (stale responses are dropped).
    pub diff_request_seq: u64,
}

impl GitDiffModal {
    pub fn new(
        workspace_id: String,
        workspace_title: String,
        host_id: String,
        cwd: String,
        status_supported: bool,
        diff_supported: bool,
        turn_changed_files: Vec<String>,
    ) -> Self {
        Self {
            workspace_id,
            workspace_title,
            host_id,
            cwd,
            status_supported,
            diff_supported,
            status_loading: status_supported,
            diff_loading: diff_supported,
            status: None,
            status_error: None,
            diff_files: Vec::new(),
            diff_error: None,
            diff_too_large: false,
            compare_mode: DiffCompareMode::Uncommitted,
            ignore_whitespace: false,
            wrap: false,
            focus: GitDiffFocus::Files,
            selected_file: 0,
            file_scroll: 0,
            diff_scroll_y: 0,
            diff_scroll_x: 0,
            diff_max_scroll_y: 0,
            diff_max_scroll_x: 0,
            diff_viewport_height: 20,
            diff_viewport_width: 60,
            turn_changed_files,
            revision: 1,
            diff_request_seq: 0,
        }
    }

    pub fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn selected_diff_file(&self) -> Option<&ParsedDiffFile> {
        self.diff_files.get(self.selected_file)
    }

    pub fn totals(&self) -> (usize, u64, u64) {
        diff_files_totals(&self.diff_files)
    }

    pub fn select_file(&mut self, index: usize) {
        if self.diff_files.is_empty() {
            self.selected_file = 0;
            self.file_scroll = 0;
            self.reset_diff_scroll();
            return;
        }
        let clamped = index.min(self.diff_files.len() - 1);
        if clamped != self.selected_file {
            self.selected_file = clamped;
            self.reset_diff_scroll();
            self.bump_revision();
        }
    }

    pub fn move_file(&mut self, delta: isize) {
        if self.diff_files.is_empty() {
            return;
        }
        let len = self.diff_files.len();
        let next = if delta < 0 {
            self.selected_file.saturating_sub(delta.unsigned_abs())
        } else {
            self.selected_file
                .saturating_add(delta as usize)
                .min(len - 1)
        };
        self.select_file(next);
    }

    pub fn file_home(&mut self) {
        self.select_file(0);
    }

    pub fn file_end(&mut self) {
        if !self.diff_files.is_empty() {
            self.select_file(self.diff_files.len() - 1);
        }
    }

    pub fn reset_diff_scroll(&mut self) {
        self.diff_scroll_y = 0;
        self.diff_scroll_x = 0;
    }

    pub fn scroll_diff_down(&mut self, rows: u16) {
        self.diff_scroll_y = self
            .diff_scroll_y
            .saturating_add(rows)
            .min(self.diff_max_scroll_y);
    }

    pub fn scroll_diff_up(&mut self, rows: u16) {
        self.diff_scroll_y = self.diff_scroll_y.saturating_sub(rows);
    }

    pub fn scroll_diff_right(&mut self, cols: u16) {
        if self.wrap {
            self.diff_scroll_x = 0;
            return;
        }
        self.diff_scroll_x = self
            .diff_scroll_x
            .saturating_add(cols)
            .min(self.diff_max_scroll_x);
    }

    pub fn scroll_diff_left(&mut self, cols: u16) {
        if self.wrap {
            self.diff_scroll_x = 0;
            return;
        }
        self.diff_scroll_x = self.diff_scroll_x.saturating_sub(cols);
    }

    pub fn page_down_diff(&mut self) {
        let step = self
            .diff_viewport_height
            .saturating_sub(2)
            .max(PAGE_SCROLL_LINES) as u16;
        self.scroll_diff_down(step);
    }

    pub fn page_up_diff(&mut self) {
        let step = self
            .diff_viewport_height
            .saturating_sub(2)
            .max(PAGE_SCROLL_LINES) as u16;
        self.scroll_diff_up(step);
    }

    pub fn half_page_down_diff(&mut self) {
        let step = (self.diff_viewport_height / 2).max(1) as u16;
        self.scroll_diff_down(step);
    }

    pub fn half_page_up_diff(&mut self) {
        let step = (self.diff_viewport_height / 2).max(1) as u16;
        self.scroll_diff_up(step);
    }

    pub fn diff_home(&mut self) {
        self.diff_scroll_y = 0;
    }

    pub fn diff_end(&mut self) {
        self.diff_scroll_y = self.diff_max_scroll_y;
    }

    pub fn toggle_wrap(&mut self) {
        self.wrap = !self.wrap;
        if self.wrap {
            self.diff_scroll_x = 0;
        }
        self.bump_revision();
    }

    pub fn toggle_focus(&mut self) {
        self.focus = match self.focus {
            GitDiffFocus::Files => GitDiffFocus::Diff,
            GitDiffFocus::Diff => GitDiffFocus::Files,
        };
    }
}

impl AppState {
    fn git_diff_request_action(&mut self, host_id: &str, method: &str, params: Value) -> Action {
        let kind = if method == CHECKOUT_DIFF_GET_METHOD {
            self.git_diff_request_seq = self.git_diff_request_seq.wrapping_add(1);
            let seq = self.git_diff_request_seq;
            if let Some(Modal::GitDiff(modal)) = &mut self.modal
                && effective_host_id(&modal.host_id) == effective_host_id(host_id)
            {
                modal.diff_request_seq = seq;
            }
            RequestKind::GitDiff { seq }
        } else if method == CHECKOUT_STATUS_GET_METHOD {
            RequestKind::GitDiffStatus
        } else {
            RequestKind::Generic
        };
        self.issue_host_rpc(host_id, method, params, kind)
    }

    /// Open the read-only Git Changes / Diff modal for the currently selected workspace.
    pub fn open_git_diff_modal(&mut self) -> Vec<Action> {
        let Some(ws_id) = self.selected_workspace.clone() else {
            self.status_message = "未选中工作区，无法查看 Git Changes".to_owned();
            return Vec::new();
        };
        if ws_id == OTHER_WORKSPACE_ID {
            self.status_message = "未归属工作区无本地目录，无法查看 Git Changes".to_owned();
            return Vec::new();
        }
        let Some(ws) = self.workspaces.iter().find(|w| w.id == ws_id).cloned() else {
            self.status_message = "未找到当前工作区".to_owned();
            return Vec::new();
        };
        let cwd = ws.workspace_directory.trim().to_owned();
        if cwd.is_empty() {
            self.status_message = "当前工作区无目录路径，无法查看 Git Changes".to_owned();
            return Vec::new();
        }

        let host_id = effective_host_id(&ws.host_id).to_owned();
        let status_supported = self.host_supports_method(&host_id, CHECKOUT_STATUS_GET_METHOD);
        let diff_supported = self.host_supports_method(&host_id, CHECKOUT_DIFF_GET_METHOD);
        let turn_changed_files = self
            .selected_agent
            .as_deref()
            .and_then(|agent_id| self.timelines.get(agent_id))
            .map(|tl| extract_latest_turn_changed_files(&tl.entries, &cwd))
            .unwrap_or_default();

        let ws_title = ws.display_name().to_owned();
        let mut modal = GitDiffModal::new(
            ws.id,
            ws_title,
            host_id.clone(),
            cwd.clone(),
            status_supported,
            diff_supported,
            turn_changed_files,
        );
        modal.compare_mode = match self.settings.editor.diff_compare_mode.as_str() {
            "base" => DiffCompareMode::Base,
            "all" => DiffCompareMode::All,
            _ => DiffCompareMode::Uncommitted,
        };
        modal.ignore_whitespace = self.settings.editor.diff_ignore_whitespace;
        modal.wrap = self.settings.editor.diff_default_wrap;
        let compare_mode = modal.compare_mode;
        let ignore_whitespace = modal.ignore_whitespace;
        self.modal = Some(Modal::GitDiff(Box::new(modal)));

        let mut actions = Vec::new();
        if status_supported {
            actions.push(self.git_diff_request_action(
                &host_id,
                CHECKOUT_STATUS_GET_METHOD,
                checkout_status_request_params(&cwd),
            ));
        }
        if diff_supported {
            actions.push(self.git_diff_request_action(
                &host_id,
                CHECKOUT_DIFF_GET_METHOD,
                checkout_diff_request_params(&cwd, compare_mode, None, ignore_whitespace),
            ));
        }
        if !status_supported && !diff_supported {
            self.status_message =
                "当前主机 daemon 不支持 Git Changes/Diff（请升级 daemon）".to_owned();
        }
        actions
    }

    pub fn refresh_git_diff_modal(&mut self) -> Vec<Action> {
        let Some(Modal::GitDiff(modal)) = self.modal.as_mut() else {
            return Vec::new();
        };
        let host_id = modal.host_id.clone();
        let cwd = modal.cwd.clone();
        let compare_mode = modal.compare_mode;
        let base_ref = modal.status.as_ref().and_then(|s| s.base_ref.clone());
        let ignore_whitespace = modal.ignore_whitespace;
        let status_supported = modal.status_supported;
        let diff_supported = modal.diff_supported;
        if status_supported {
            modal.status_loading = true;
            modal.status_error = None;
        }
        if diff_supported {
            modal.diff_loading = true;
            modal.diff_error = None;
        }
        let mut actions = Vec::new();
        if status_supported {
            actions.push(self.git_diff_request_action(
                &host_id,
                CHECKOUT_STATUS_GET_METHOD,
                checkout_status_request_params(&cwd),
            ));
        }
        if diff_supported {
            actions.push(self.git_diff_request_action(
                &host_id,
                CHECKOUT_DIFF_GET_METHOD,
                checkout_diff_request_params(
                    &cwd,
                    compare_mode,
                    base_ref.as_deref(),
                    ignore_whitespace,
                ),
            ));
        }
        if !actions.is_empty() {
            self.status_message = "正在刷新 Git Changes…".to_owned();
        }
        actions
    }

    pub fn cycle_git_diff_compare_mode(&mut self) -> Vec<Action> {
        let Some(Modal::GitDiff(modal)) = self.modal.as_mut() else {
            return Vec::new();
        };
        if !modal.diff_supported {
            self.status_message = "当前主机 daemon 不支持 Diff 查询".to_owned();
            return Vec::new();
        }
        modal.compare_mode = modal.compare_mode.next();
        modal.diff_loading = true;
        modal.diff_error = None;
        modal.reset_diff_scroll();
        modal.bump_revision();
        let host_id = modal.host_id.clone();
        let cwd = modal.cwd.clone();
        let compare_mode = modal.compare_mode;
        let base_ref = modal.status.as_ref().and_then(|s| s.base_ref.clone());
        let ignore_whitespace = modal.ignore_whitespace;
        self.status_message = format!("Diff 比较模式: {}", compare_mode.label());
        vec![self.git_diff_request_action(
            &host_id,
            CHECKOUT_DIFF_GET_METHOD,
            checkout_diff_request_params(
                &cwd,
                compare_mode,
                base_ref.as_deref(),
                ignore_whitespace,
            ),
        )]
    }

    pub fn toggle_git_diff_ignore_whitespace(&mut self) -> Vec<Action> {
        let Some(Modal::GitDiff(modal)) = self.modal.as_mut() else {
            return Vec::new();
        };
        if !modal.diff_supported {
            self.status_message = "当前主机 daemon 不支持 Diff 查询".to_owned();
            return Vec::new();
        }
        modal.ignore_whitespace = !modal.ignore_whitespace;
        modal.diff_loading = true;
        modal.diff_error = None;
        modal.reset_diff_scroll();
        modal.bump_revision();
        let host_id = modal.host_id.clone();
        let cwd = modal.cwd.clone();
        let compare_mode = modal.compare_mode;
        let base_ref = modal.status.as_ref().and_then(|s| s.base_ref.clone());
        let ignore_whitespace = modal.ignore_whitespace;
        let label = if ignore_whitespace {
            "开启"
        } else {
            "关闭"
        };
        self.status_message = format!("忽略空白变更已{label}");
        vec![self.git_diff_request_action(
            &host_id,
            CHECKOUT_DIFF_GET_METHOD,
            checkout_diff_request_params(
                &cwd,
                compare_mode,
                base_ref.as_deref(),
                ignore_whitespace,
            ),
        )]
    }

    pub(super) fn handle_checkout_status_result(&mut self, host_id: &str, result: &Value) {
        let parsed = parse_checkout_status_response(result);
        let host = effective_host_id(host_id);
        let Some(Modal::GitDiff(modal)) = self.modal.as_mut() else {
            return;
        };
        if effective_host_id(&modal.host_id) != host {
            return;
        }
        if !parsed.cwd.is_empty() && parsed.cwd != modal.cwd {
            return;
        }
        modal.status_loading = false;
        if let Some(err) = &parsed.error {
            modal.status_error = Some(format!("{}: {}", err.code, err.message));
        } else {
            modal.status_error = None;
        }
        modal.status = Some(parsed);
        modal.bump_revision();
    }

    pub(super) fn handle_checkout_diff_result(
        &mut self,
        host_id: &str,
        result: &Value,
        context: Option<&PendingRequest>,
    ) {
        let parsed = parse_checkout_diff_response(result);
        let host = effective_host_id(host_id);
        if let Some(RequestKind::GitDiff { seq }) = context.map(|ctx| &ctx.kind) {
            let Some(Modal::GitDiff(modal)) = &self.modal else {
                return;
            };
            if effective_host_id(&modal.host_id) != host
                || *seq != modal.diff_request_seq
                || (!parsed.cwd.is_empty() && parsed.cwd != modal.cwd)
            {
                return;
            }
        }

        // Update cached sidebar +/- stats if this matches a known workspace on the same host.
        if parsed.error.is_none() {
            let ws_id = if !parsed.cwd.is_empty() {
                self.workspaces
                    .iter()
                    .find(|w| {
                        effective_host_id(&w.host_id) == host && w.workspace_directory == parsed.cwd
                    })
                    .map(|w| w.id.clone())
            } else {
                None
            }
            .or_else(|| match self.modal.as_ref() {
                Some(Modal::GitDiff(m)) if effective_host_id(&m.host_id) == host => {
                    Some(m.workspace_id.clone())
                }
                _ => None,
            });
            if let Some(ws_id) = ws_id {
                let (file_count, additions, deletions) = parsed.totals();
                self.workspace_diff_stats.insert(
                    ws_id,
                    WorkspaceDiffStats {
                        file_count,
                        additions,
                        deletions,
                    },
                );
            }
        }

        let Some(Modal::GitDiff(modal)) = self.modal.as_mut() else {
            return;
        };
        if effective_host_id(&modal.host_id) != host {
            return;
        }
        if !parsed.cwd.is_empty() && parsed.cwd != modal.cwd {
            return;
        }

        let prev_path = modal.selected_diff_file().map(|f| f.path.clone());
        modal.diff_loading = false;
        modal.diff_too_large = parsed.diff_too_large;
        if let Some(err) = parsed.error {
            modal.diff_error = Some(format!("{}: {}", err.code, err.message));
            modal.diff_files.clear();
            modal.selected_file = 0;
            modal.file_scroll = 0;
            modal.reset_diff_scroll();
        } else {
            modal.diff_error = None;
            modal.diff_files = parsed.files;
            if let Some(prev) = prev_path
                && let Some(idx) = modal.diff_files.iter().position(|f| f.path == prev)
            {
                modal.selected_file = idx;
            } else if modal.selected_file >= modal.diff_files.len() {
                modal.selected_file = 0;
                modal.file_scroll = 0;
                modal.reset_diff_scroll();
            }
        }
        modal.bump_revision();
    }
}

#[cfg(test)]
mod tests {
    use crate::state::RpcRequest;
    use serde_json::json;

    use super::*;
    use crate::client::LOCAL_HOST_ID;
    use crate::client::protocol::{TimelineEntry, Workspace};
    use crate::state::timeline::Timeline;

    fn state_with_workspace(host_id: &str, caps: Vec<&str>) -> AppState {
        let mut state = AppState::new("ws://local".to_owned());
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            name: "ait-tui".to_owned(),
            workspace_directory: "/repo/ait-tui".to_owned(),
            host_id: host_id.to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("ws-1".to_owned());
        let cap_vec: Vec<String> = caps.into_iter().map(str::to_owned).collect();
        if host_id.is_empty() || host_id == LOCAL_HOST_ID {
            state.host_registry.set_capabilities(LOCAL_HOST_ID, cap_vec);
        } else {
            state.host_registry.set_capabilities(host_id, cap_vec);
        }
        state
    }

    #[test]
    fn open_git_diff_modal_sends_status_and_diff_for_local_and_remote() {
        let mut local = state_with_workspace(
            "",
            vec![CHECKOUT_STATUS_GET_METHOD, CHECKOUT_DIFF_GET_METHOD],
        );
        let actions = local.open_git_diff_modal();
        assert!(matches!(local.modal, Some(Modal::GitDiff(_))));
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            Action::Rpc(RpcRequest { method, params, .. })
                if method == CHECKOUT_STATUS_GET_METHOD && params["cwd"] == "/repo/ait-tui"
        ));
        assert!(matches!(
            &actions[1],
            Action::Rpc(RpcRequest { method, params, .. })
                if method == CHECKOUT_DIFF_GET_METHOD
                    && params["cwd"] == "/repo/ait-tui"
                    && params["compare"]["mode"] == "uncommitted"
        ));

        let mut remote = state_with_workspace(
            "node-remote",
            vec![CHECKOUT_STATUS_GET_METHOD, CHECKOUT_DIFF_GET_METHOD],
        );
        let remote_actions = remote.open_git_diff_modal();
        assert_eq!(remote_actions.len(), 2);
        assert!(matches!(
            &remote_actions[0],
            Action::Rpc(RpcRequest { host_id, method, .. })
                if host_id == "node-remote" && method == CHECKOUT_STATUS_GET_METHOD
        ));
        assert!(matches!(
            &remote_actions[1],
            Action::Rpc(RpcRequest { host_id, method, .. })
                if host_id == "node-remote" && method == CHECKOUT_DIFF_GET_METHOD
        ));
    }

    #[test]
    fn open_git_diff_modal_handles_missing_daemon_capabilities() {
        let mut state = state_with_workspace("", vec!["workspace.list.request"]);
        let actions = state.open_git_diff_modal();
        assert!(actions.is_empty());
        let Some(Modal::GitDiff(modal)) = &state.modal else {
            panic!("expected git diff modal");
        };
        assert!(!modal.status_supported);
        assert!(!modal.diff_supported);
        assert!(!modal.status_loading);
        assert!(!modal.diff_loading);
        assert!(state.status_message.contains("不支持"));
    }

    #[test]
    fn checkout_responses_update_modal_sidebar_stats_and_preserve_selection() {
        let mut state = state_with_workspace(
            "",
            vec![CHECKOUT_STATUS_GET_METHOD, CHECKOUT_DIFF_GET_METHOD],
        );
        state.selected_agent = Some("ag-1".to_owned());
        state.timelines.insert(
            "ag-1".to_owned(),
            Timeline {
                entries: vec![
                    TimelineEntry {
                        seq_start: 1,
                        seq_end: 1,
                        timestamp: String::new(),
                        provider: String::new(),
                        turn_id: None,
                        item: json!({ "type": "user_message", "text": "update diff" }),
                    },
                    TimelineEntry {
                        seq_start: 2,
                        seq_end: 2,
                        timestamp: String::new(),
                        provider: String::new(),
                        turn_id: None,
                        item: json!({
                            "type": "tool_call",
                            "name": "edit_file",
                            "detail": { "path": "/repo/ait-tui/src/b.rs" }
                        }),
                    },
                ],
                ..Default::default()
            },
        );
        let _ = state.open_git_diff_modal();

        state.handle_checkout_status_result(
            LOCAL_HOST_ID,
            &json!({
                "cwd": "/repo/ait-tui",
                "isGit": true,
                "currentBranch": "feat/t5-git-diff",
                "isDirty": true,
                "baseRef": "master",
                "aheadBehind": { "ahead": 1, "behind": 0 },
                "error": null
            }),
        );
        state.handle_checkout_diff_result(
            LOCAL_HOST_ID,
            &json!({
                "cwd": "/repo/ait-tui",
                "error": null,
                "files": [
                    {
                        "path": "src/a.rs",
                        "isNew": false,
                        "isDeleted": false,
                        "additions": 3,
                        "deletions": 1,
                        "hunks": []
                    },
                    {
                        "path": "src/b.rs",
                        "isNew": true,
                        "isDeleted": false,
                        "additions": 5,
                        "deletions": 0,
                        "hunks": []
                    }
                ]
            }),
            None,
        );

        assert_eq!(
            state.workspace_diff_stats.get("ws-1"),
            Some(&WorkspaceDiffStats {
                file_count: 2,
                additions: 8,
                deletions: 1,
            })
        );
        if let Some(Modal::GitDiff(modal)) = state.modal.as_mut() {
            assert_eq!(modal.turn_changed_files, vec!["src/b.rs".to_owned()]);
            modal.select_file(1);
        }

        // Cycling compare mode sends baseRef from status.
        let mode_actions = state.cycle_git_diff_compare_mode();
        assert!(matches!(
            &mode_actions[0],
            Action::Rpc(RpcRequest { method, params, .. })
                if method == CHECKOUT_DIFF_GET_METHOD
                    && params["compare"]["mode"] == "base"
                    && params["compare"]["baseRef"] == "master"
        ));

        // Toggling ignore whitespace sends ignoreWhitespace=true.
        let ws_actions = state.toggle_git_diff_ignore_whitespace();
        assert!(matches!(
            &ws_actions[0],
            Action::Rpc(RpcRequest { method, params, .. })
                if method == CHECKOUT_DIFF_GET_METHOD
                    && params["compare"]["ignoreWhitespace"] == true
        ));

        // Re-delivering diff with src/b.rs still present preserves selection on src/b.rs.
        state.handle_checkout_diff_result(
            LOCAL_HOST_ID,
            &json!({
                "cwd": "/repo/ait-tui",
                "error": null,
                "files": [
                    { "path": "src/c.rs", "isNew": false, "isDeleted": false, "additions": 1, "deletions": 0, "hunks": [] },
                    { "path": "src/b.rs", "isNew": true, "isDeleted": false, "additions": 5, "deletions": 0, "hunks": [] }
                ]
            }),
            None,
        );
        let Some(Modal::GitDiff(modal)) = &state.modal else {
            panic!("expected modal");
        };
        assert_eq!(modal.selected_file, 1);
        assert_eq!(
            modal.selected_diff_file().map(|f| f.path.as_str()),
            Some("src/b.rs")
        );
    }

    #[test]
    fn stale_diff_response_after_compare_mode_switch_is_ignored() {
        let mut state = state_with_workspace(
            "",
            vec![CHECKOUT_STATUS_GET_METHOD, CHECKOUT_DIFF_GET_METHOD],
        );
        let actions = state.open_git_diff_modal();
        let d1 = actions
            .iter()
            .find(|action| action.rpc_method() == Some(CHECKOUT_DIFF_GET_METHOD))
            .and_then(|action| action.rpc_request_id())
            .expect("initial diff request")
            .to_owned();
        let mode_actions = state.cycle_git_diff_compare_mode();
        let d2 = mode_actions[0]
            .rpc_request_id()
            .expect("new diff request id")
            .to_owned();
        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: CHECKOUT_DIFF_GET_METHOD.to_owned(),
            request_id: d1,
            result: json!({"cwd": "/repo/ait-tui", "error": null, "files": [
                {"path": "old.rs", "isNew": false, "isDeleted": false, "additions": 1, "deletions": 0, "hunks": []}
            ]}),
        });
        let Some(Modal::GitDiff(modal)) = &state.modal else {
            panic!("expected modal");
        };
        assert!(modal.diff_files.is_empty());
        assert!(modal.diff_loading);
        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: CHECKOUT_DIFF_GET_METHOD.to_owned(),
            request_id: d2,
            result: json!({"cwd": "/repo/ait-tui", "error": null, "files": [
                {"path": "new.rs", "isNew": false, "isDeleted": false, "additions": 1, "deletions": 0, "hunks": []}
            ]}),
        });
        let Some(Modal::GitDiff(modal)) = &state.modal else {
            panic!("expected modal");
        };
        assert!(!modal.diff_loading);
        assert_eq!(modal.diff_files[0].path, "new.rs");
    }
    #[test]
    fn open_git_diff_modal_inherits_editor_defaults() {
        for (config, expected) in [
            ("uncommitted", DiffCompareMode::Uncommitted),
            ("base", DiffCompareMode::Base),
            ("all", DiffCompareMode::All),
        ] {
            let mut state = state_with_workspace(
                "",
                vec![CHECKOUT_STATUS_GET_METHOD, CHECKOUT_DIFF_GET_METHOD],
            );
            state.settings.editor.diff_compare_mode = config.to_owned();
            state.settings.editor.diff_ignore_whitespace = true;
            state.settings.editor.diff_default_wrap = true;
            let actions = state.open_git_diff_modal();
            assert_eq!(actions.len(), 2);
            let mode = match expected {
                DiffCompareMode::Uncommitted => "uncommitted",
                DiffCompareMode::Base => "base",
                DiffCompareMode::All => "all",
            };
            assert!(
                matches!(
                    &actions[1],
                    Action::Rpc(RpcRequest { method, params, .. })
                        if method == CHECKOUT_DIFF_GET_METHOD
                            && params["compare"]["mode"] == mode
                            && params["compare"]["ignoreWhitespace"] == true
                ),
                "unexpected diff request for {config}"
            );
            let Some(Modal::GitDiff(modal)) = &state.modal else {
                panic!("expected git diff modal");
            };
            assert_eq!(modal.compare_mode, expected);
            assert!(modal.ignore_whitespace);
            assert!(modal.wrap);
        }
    }
}
