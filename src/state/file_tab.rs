//! State management for read-only File Preview Tabs (`file-tab:<ws_id>:<rel_path>`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

use crate::client::LOCAL_HOST_ID;
use crate::client::protocol::AgentSnapshot;
use crate::file_links::{FileLinkTarget, resolve_file_link};
use crate::file_tab::{
    FS_EXPLORER_METHOD, FS_FILE_SUBSCRIBE_METHOD, FS_FILE_UNSUBSCRIBE_METHOD, FileEncoding,
    FileExplorerFile, FileKind, FileVersion, disambiguate_file_titles,
    explorer_file_request_params, file_subscribe_request_params, file_unsubscribe_request_params,
    is_markdown_path, normalize_rel_path, normalize_tab_path, parse_file_explorer_response,
    parse_file_subscribe_response, parse_file_update_event,
};
use crate::ui::composer::Composer;

use super::{Action, AppState, Focus, InputMode, PendingRequest, RequestKind, effective_host_id};

pub const FILE_TAB_ID_PREFIX: &str = "file-tab:";

static NEXT_CACHE_EPOCH: AtomicU64 = AtomicU64::new(1);

pub fn file_tab_id(workspace_id: &str, rel_path: &str) -> String {
    let normalized = normalize_tab_path(rel_path);
    format!("{FILE_TAB_ID_PREFIX}{workspace_id}:{normalized}")
}

/// Map common daemon filesystem errors to a user-facing hint while keeping the
/// original diagnostic in parentheses for troubleshooting.
pub fn friendly_file_error(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "无法读取文件".to_owned();
    }
    let lower = trimmed.to_ascii_lowercase();
    let hint = if lower.contains("access outside of workspace")
        || lower.contains("access to daemon state")
    {
        "路径超出目标 daemon 允许范围"
    } else if lower.contains("forbidden") || lower.contains("permission denied") {
        "目标主机拒绝访问该路径（可能超出共享工作区范围）"
    } else if lower.contains("no such file or directory") || lower.contains("not found") {
        "文件不存在或无法访问"
    } else if lower.contains("requested path is not a file") || lower.contains("is a directory") {
        "目标不是可预览的普通文件（可能是目录）"
    } else if lower.contains("too large") || lower.contains("exceeds maxbytes") {
        "文件过大，超出预览上限"
    } else {
        return trimmed.to_owned();
    };
    format!("{hint}（{trimmed}）")
}

pub fn is_file_tab_id(tab_id: &str) -> bool {
    tab_id.starts_with(FILE_TAB_ID_PREFIX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileViewMode {
    RenderedMarkdown,
    Source,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileLoadState {
    Loading,
    Loaded(FileExplorerFile),
    Error(String),
}

#[derive(Debug, Clone)]
pub struct FileTabState {
    pub id: String,
    pub workspace_id: String,
    pub host_id: String,
    /// Workspace/agent cwd used for workspace-relative links and fallback.
    pub cwd: String,
    /// Logical path for tab identity/display: workspace-relative, `~/...`, or `/...`.
    pub rel_path: String,
    /// Scope `cwd` sent to the target daemon (`fs.explorer.request` / subscribe).
    pub request_cwd: String,
    /// Path relative to `request_cwd` sent to the target daemon.
    pub request_path: String,
    pub load_state: FileLoadState,
    pub subscription_id: Option<String>,
    pub subscribe_supported: bool,
    pub stale: bool,
    pub view_mode: FileViewMode,
    pub wrap: bool,
    pub scroll_y: u16,
    pub scroll_x: u16,
    pub max_scroll_y: u16,
    pub max_scroll_x: u16,
    pub viewport_height: usize,
    pub viewport_width: usize,
    pub total_lines: usize,
    pub source_line_count: usize,
    /// Mapping from 0-based source line index to first visual line index (Source mode).
    pub source_line_to_visual: Vec<usize>,
    pub search_active: bool,
    pub search_input: Composer,
    pub search_query: String,
    pub search_matches: Vec<usize>,
    pub search_current: Option<usize>,
    pub goto_line_active: bool,
    pub goto_line_input: Composer,
    pub jump_highlight_line: Option<usize>,
    /// 1-based source line requested by a conversation file link; applied once
    /// the file layout is available.
    pub pending_jump_line: Option<usize>,
    /// Unique per reopened tab instance; combined with `content_version` so a
    /// closed-and-reopened file never reuses a stale global render cache entry.
    pub cache_epoch: u64,
    /// Incremented only when the loaded file content actually changes (O(1) cache key).
    pub content_version: u64,
    pub revision: u64,
    pub request_inflight: bool,
}

impl FileTabState {
    pub fn new(
        workspace_id: String,
        host_id: String,
        cwd: String,
        rel_path: String,
        subscribe_supported: bool,
    ) -> Self {
        let rel_path = normalize_tab_path(&rel_path);
        let request_cwd = cwd.clone();
        let request_path = normalize_rel_path(&rel_path);
        let id = file_tab_id(&workspace_id, &rel_path);
        let view_mode = if is_markdown_path(&rel_path) {
            FileViewMode::RenderedMarkdown
        } else {
            FileViewMode::Source
        };
        Self {
            id,
            workspace_id,
            host_id,
            cwd,
            rel_path,
            request_cwd,
            request_path,
            load_state: FileLoadState::Loading,
            subscription_id: None,
            subscribe_supported,
            stale: false,
            view_mode,
            wrap: false,
            scroll_y: 0,
            scroll_x: 0,
            max_scroll_y: 0,
            max_scroll_x: 0,
            viewport_height: 20,
            viewport_width: 80,
            total_lines: 0,
            source_line_count: 0,
            source_line_to_visual: Vec::new(),
            search_active: false,
            search_input: Composer::default(),
            search_query: String::new(),
            search_matches: Vec::new(),
            search_current: None,
            goto_line_active: false,
            goto_line_input: Composer::default(),
            jump_highlight_line: None,
            pending_jump_line: None,
            cache_epoch: NEXT_CACHE_EPOCH.fetch_add(1, Ordering::Relaxed),
            content_version: 1,
            revision: 1,
            request_inflight: false,
        }
    }

    /// New file preview tabs inherit the default soft-wrap preference.
    pub fn with_default_wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        if wrap {
            self.scroll_x = 0;
        }
        self
    }

    /// Override the daemon request scope for external file links.
    pub fn with_request_scope(mut self, request_cwd: String, request_path: String) -> Self {
        self.request_cwd = request_cwd.trim().to_owned();
        self.request_path = normalize_rel_path(&request_path);
        self
    }

    pub fn is_markdown(&self) -> bool {
        is_markdown_path(&self.rel_path)
    }

    pub fn loaded_text(&self) -> Option<&str> {
        match &self.load_state {
            FileLoadState::Loaded(file)
                if file.kind == FileKind::Text && file.encoding == FileEncoding::Utf8 =>
            {
                Some(file.content.as_deref().unwrap_or(""))
            }
            _ => None,
        }
    }

    pub fn loaded_file(&self) -> Option<&FileExplorerFile> {
        match &self.load_state {
            FileLoadState::Loaded(file) => Some(file),
            _ => None,
        }
    }

    /// Raw file source content suitable for copying to the clipboard.
    ///
    /// Refuses loading/failed, stale, in-flight refresh, non-text/binary/image,
    /// empty, and visibly truncated payloads so a click never silently copies
    /// empty, outdated, or partial content.
    pub fn copyable_content(&self) -> Result<&str, String> {
        if self.request_inflight || matches!(self.load_state, FileLoadState::Loading) {
            return Err("文件尚未加载完成，暂无可复制内容".to_owned());
        }
        if self.stale {
            return Err("文件内容已在后台更新，请按 r 刷新后再复制".to_owned());
        }
        let FileLoadState::Loaded(file) = &self.load_state else {
            return match &self.load_state {
                FileLoadState::Error(error) => Err(format!("文件加载失败，无法复制：{error}")),
                _ => Err("文件尚未加载完成，暂无可复制内容".to_owned()),
            };
        };
        match file.kind {
            FileKind::Image => return Err("图片文件不支持复制文本内容".to_owned()),
            FileKind::Binary => return Err("二进制文件不支持复制文本内容".to_owned()),
            FileKind::Text => {}
        }
        if file.encoding != FileEncoding::Utf8 {
            return Err("非 UTF-8 文本文件暂不支持复制".to_owned());
        }
        let Some(content) = file.content.as_deref() else {
            return Err("文件内容不可复制".to_owned());
        };
        if content.is_empty() {
            return Err("文件内容为空，暂无可复制内容".to_owned());
        }
        if file.size > content.len() as u64 {
            return Err("文件内容可能被截断，无法复制完整内容".to_owned());
        }
        Ok(content)
    }

    pub fn can_copy_content(&self) -> bool {
        self.copyable_content().is_ok()
    }

    pub fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn scroll_down(&mut self, rows: u16) {
        self.scroll_y = self.scroll_y.saturating_add(rows).min(self.max_scroll_y);
    }

    pub fn scroll_up(&mut self, rows: u16) {
        self.scroll_y = self.scroll_y.saturating_sub(rows);
    }

    pub fn scroll_right(&mut self, cols: u16) {
        if self.wrap {
            self.scroll_x = 0;
            return;
        }
        self.scroll_x = self.scroll_x.saturating_add(cols).min(self.max_scroll_x);
    }

    pub fn scroll_left(&mut self, cols: u16) {
        if self.wrap {
            self.scroll_x = 0;
            return;
        }
        self.scroll_x = self.scroll_x.saturating_sub(cols);
    }

    pub fn page_down(&mut self) {
        let step = (self.viewport_height.saturating_sub(2)).max(1) as u16;
        self.scroll_down(step);
    }

    pub fn page_up(&mut self) {
        let step = (self.viewport_height.saturating_sub(2)).max(1) as u16;
        self.scroll_up(step);
    }

    pub fn half_page_down(&mut self) {
        let step = (self.viewport_height / 2).max(1) as u16;
        self.scroll_down(step);
    }

    pub fn half_page_up(&mut self) {
        let step = (self.viewport_height / 2).max(1) as u16;
        self.scroll_up(step);
    }

    pub fn home(&mut self) {
        self.scroll_y = 0;
    }

    pub fn end(&mut self) {
        self.scroll_y = self.max_scroll_y;
    }

    pub fn toggle_wrap(&mut self) {
        self.wrap = !self.wrap;
        if self.wrap {
            self.scroll_x = 0;
        }
        self.bump_revision();
    }

    pub fn toggle_view_mode(&mut self) -> bool {
        if !self.is_markdown() {
            return false;
        }
        self.view_mode = match self.view_mode {
            FileViewMode::RenderedMarkdown => FileViewMode::Source,
            FileViewMode::Source => FileViewMode::RenderedMarkdown,
        };
        self.scroll_y = 0;
        self.scroll_x = 0;
        self.jump_highlight_line = None;
        self.bump_revision();
        true
    }

    /// Jump to a 1-based line number (clamped to `[1, max_line]`), highlight the
    /// target visual line, and scroll the viewport so it is clearly visible.
    /// Returns the clamped 1-based line number.
    pub fn jump_to_line_number(&mut self, requested_1based: usize) -> usize {
        let (clamped, visual_idx) = if !self.source_line_to_visual.is_empty() {
            let max_line = self.source_line_to_visual.len();
            let clamped = requested_1based.clamp(1, max_line);
            (clamped, self.source_line_to_visual[clamped - 1])
        } else {
            let max_line = self.total_lines.max(1);
            let clamped = requested_1based.clamp(1, max_line);
            (clamped, clamped - 1)
        };
        self.jump_highlight_line = Some(visual_idx);
        let context_above = self.viewport_height / 3;
        let target_scroll = visual_idx
            .saturating_sub(context_above)
            .min(u16::MAX as usize) as u16;
        let max_y = self.max_scroll_y.max(
            self.total_lines
                .saturating_sub(self.viewport_height)
                .min(u16::MAX as usize) as u16,
        );
        self.scroll_y = target_scroll.min(max_y);
        clamped
    }

    /// Map a 0-based visual line (e.g. `scroll_y`) back to a 1-based source line.
    pub fn source_line_at_visual(&self, visual_idx: usize) -> usize {
        if self.source_line_to_visual.is_empty() {
            return visual_idx.saturating_add(1);
        }
        let count = self
            .source_line_to_visual
            .partition_point(|&first_visual| first_visual <= visual_idx);
        count.max(1)
    }

    pub fn update_search_matches(&mut self, matches: Vec<usize>) {
        self.search_matches = matches;
        if self.search_matches.is_empty() {
            self.search_current = None;
        } else if let Some(cur) = self.search_current {
            if cur >= self.search_matches.len() {
                self.search_current = Some(0);
            }
        } else {
            self.search_current = Some(0);
        }
    }

    pub fn jump_to_match(&mut self, index: usize) {
        if let Some(&line_idx) = self.search_matches.get(index) {
            self.search_current = Some(index);
            let target = (line_idx as u16).saturating_sub(2);
            self.scroll_y = target.min(self.max_scroll_y.max(target));
        }
    }

    pub fn jump_next_match(&mut self) -> bool {
        if self.search_matches.is_empty() {
            return false;
        }
        let next = match self.search_current {
            Some(idx) => (idx + 1) % self.search_matches.len(),
            None => 0,
        };
        self.jump_to_match(next);
        true
    }

    pub fn jump_prev_match(&mut self) -> bool {
        if self.search_matches.is_empty() {
            return false;
        }
        let prev = match self.search_current {
            Some(0) | None => self.search_matches.len() - 1,
            Some(idx) => idx - 1,
        };
        self.jump_to_match(prev);
        true
    }

    pub fn full_local_path(&self) -> PathBuf {
        if let Some(rest) = self.rel_path.strip_prefix("~/") {
            let home = std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("~"));
            return home.join(rest);
        }
        let rel = PathBuf::from(&self.rel_path);
        if rel.is_absolute() {
            rel
        } else {
            PathBuf::from(&self.cwd).join(rel)
        }
    }
}

impl AppState {
    pub fn host_supports_method(&self, host_id: &str, method: &str) -> bool {
        self.supports_method_for_host(host_id, method)
    }

    pub fn is_file_tab_active(&self) -> bool {
        self.selected_agent
            .as_deref()
            .is_some_and(|id| is_file_tab_id(id) && self.file_tabs.contains_key(id))
    }

    pub fn active_file_tab(&self) -> Option<&FileTabState> {
        let id = self.selected_agent.as_deref()?;
        if !is_file_tab_id(id) {
            return None;
        }
        self.file_tabs.get(id)
    }

    pub fn active_file_tab_mut(&mut self) -> Option<&mut FileTabState> {
        let id = self.selected_agent.clone()?;
        if !is_file_tab_id(&id) {
            return None;
        }
        self.file_tabs.get_mut(&id)
    }

    pub fn file_tab_snapshots(&self) -> Vec<AgentSnapshot> {
        let mut by_ws: HashMap<&str, Vec<(&str, &str)>> = HashMap::new();
        for tab in self.file_tabs.values() {
            by_ws
                .entry(tab.workspace_id.as_str())
                .or_default()
                .push((tab.id.as_str(), tab.rel_path.as_str()));
        }
        let mut titles: HashMap<String, String> = HashMap::new();
        for pairs in by_ws.values() {
            titles.extend(disambiguate_file_titles(pairs.iter().copied()));
        }

        self.file_tabs
            .values()
            .map(|tab| {
                let status = match &tab.load_state {
                    FileLoadState::Loading => "file_loading",
                    FileLoadState::Error(_) => "file_error",
                    FileLoadState::Loaded(_) if tab.stale => "file_stale",
                    FileLoadState::Loaded(_) => "file",
                };
                let title = titles
                    .get(&tab.id)
                    .cloned()
                    .unwrap_or_else(|| tab.rel_path.clone());
                AgentSnapshot {
                    id: tab.id.clone(),
                    provider: "file".to_owned(),
                    cwd: tab.cwd.clone(),
                    workspace_id: Some(tab.workspace_id.clone()),
                    status: status.to_owned(),
                    title: Some(title),
                    host_id: tab.host_id.clone(),
                    ..Default::default()
                }
            })
            .collect()
    }

    fn routed_request(
        &mut self,
        host_id: &str,
        method: &str,
        params: Value,
        kind: RequestKind,
    ) -> Action {
        self.issue_host_rpc(host_id, method, params, kind)
    }

    /// Open a file preview tab (or focus an existing one for the same workspace + path).
    pub fn open_file_tab(
        &mut self,
        workspace_id: String,
        host_id: String,
        cwd: String,
        rel_path: String,
    ) -> Vec<Action> {
        let request_cwd = cwd.trim().to_owned();
        let request_path = normalize_rel_path(&rel_path);
        self.open_file_tab_scoped(
            workspace_id,
            host_id,
            cwd,
            rel_path,
            request_cwd,
            request_path,
        )
    }

    /// Open/focus a file tab with an explicit target-daemon request scope.
    /// Workspace-local links use the workspace cwd as scope; external links use
    /// `~` or `/` so the target host resolves them without reading locally.
    fn open_file_tab_scoped(
        &mut self,
        workspace_id: String,
        host_id: String,
        cwd: String,
        rel_path: String,
        request_cwd: String,
        request_path: String,
    ) -> Vec<Action> {
        let host_id = effective_host_id(&host_id).to_owned();
        let rel_path = normalize_tab_path(&rel_path);
        let request_cwd = request_cwd.trim().to_owned();
        let request_path = normalize_rel_path(&request_path);
        let tab_id = file_tab_id(&workspace_id, &rel_path);

        let mut actions = Vec::new();
        if let Some(existing) = self.file_tabs.get(&tab_id) {
            let needs_refresh =
                existing.stale || matches!(existing.load_state, FileLoadState::Error(_));
            self.sync_synthetic_agents();
            actions.extend(self.select_agent(tab_id.clone()));
            self.focus = Focus::Timeline;
            if needs_refresh {
                actions.extend(self.refresh_file_tab(&tab_id));
            }
            self.status_message = format!("打开文件: {rel_path}");
            return actions;
        }

        let explorer_supported = self.host_supports_method(&host_id, FS_EXPLORER_METHOD);
        let subscribe_supported = self.host_supports_method(&host_id, FS_FILE_SUBSCRIBE_METHOD);
        let wrap_default = self.settings.editor.file_default_wrap;
        let markdown_default_source = self.settings.editor.markdown_default_view == "source";
        let mut tab = FileTabState::new(
            workspace_id.clone(),
            host_id.clone(),
            cwd.clone(),
            rel_path.clone(),
            subscribe_supported,
        )
        .with_default_wrap(wrap_default)
        .with_request_scope(request_cwd.clone(), request_path.clone());
        if markdown_default_source && tab.is_markdown() {
            tab.view_mode = FileViewMode::Source;
        }
        if !explorer_supported {
            tab.load_state = FileLoadState::Error(
                "当前主机 daemon 不支持文件读取（fs.explorer.request），请升级 daemon".to_owned(),
            );
        } else {
            tab.request_inflight = true;
        }
        self.file_tabs.insert(tab_id.clone(), tab);
        self.sync_synthetic_agents();
        actions.extend(self.select_agent(tab_id.clone()));
        self.focus = Focus::Timeline;

        if explorer_supported {
            let params = explorer_file_request_params(&request_cwd, &request_path);
            let kind = RequestKind::FileExplorer {
                tab_id: tab_id.clone(),
            };
            actions.push(self.routed_request(&host_id, FS_EXPLORER_METHOD, params, kind));
            if subscribe_supported {
                let params = file_subscribe_request_params(&request_cwd, &request_path);
                let kind = RequestKind::FileSubscribe {
                    tab_id: tab_id.clone(),
                };
                actions.push(self.routed_request(&host_id, FS_FILE_SUBSCRIBE_METHOD, params, kind));
            }
        }
        self.status_message = format!("打开文件: {rel_path}");
        actions
    }

    /// Open (or focus) the File Tab for a file link clicked in the conversation.
    pub fn open_file_link(&mut self, target: &FileLinkTarget) -> Vec<Action> {
        let Some(agent) = self.current_agent() else {
            self.status_message = "无法打开文件链接：没有选中的会话".to_owned();
            return Vec::new();
        };
        let host_id = effective_host_id(&agent.host_id).to_owned();
        let workspace_id = agent
            .workspace_id
            .clone()
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| self.agent_workspace_id(agent));
        let mut cwd = agent.cwd.clone();
        if cwd.trim().is_empty() {
            cwd = self
                .workspaces
                .iter()
                .find(|workspace| workspace.id == workspace_id)
                .map(|workspace| workspace.workspace_directory.clone())
                .unwrap_or_default();
        }
        let resolved = match resolve_file_link(target, &cwd) {
            Ok(resolved) => resolved,
            Err(error) => {
                self.status_message = format!("无法打开文件 {}：{error}", target.path);
                return Vec::new();
            }
        };
        let actions = self.open_file_tab_scoped(
            workspace_id.clone(),
            host_id,
            cwd,
            resolved.rel_path.clone(),
            resolved.request_cwd.clone(),
            resolved.request_path.clone(),
        );
        if let Some(line) = resolved.line {
            let tab_id = file_tab_id(&workspace_id, &resolved.rel_path);
            let mut immediate = None;
            if let Some(tab) = self.file_tabs.get_mut(&tab_id) {
                if tab.loaded_text().is_some() && !tab.stale && !tab.request_inflight {
                    immediate = Some(tab.jump_to_line_number(line));
                } else {
                    tab.pending_jump_line = Some(line);
                }
            }
            let shown = immediate.unwrap_or(line);
            self.status_message = format!("打开文件: {}:{}", resolved.rel_path, shown);
        }
        actions
    }

    pub fn refresh_file_tab(&mut self, tab_id: &str) -> Vec<Action> {
        let Some(tab) = self.file_tabs.get_mut(tab_id) else {
            return Vec::new();
        };
        let host_id = tab.host_id.clone();
        let request_cwd = tab.request_cwd.clone();
        let request_path = tab.request_path.clone();
        let has_subscription = tab.subscription_id.is_some();
        let explorer_supported = self.host_supports_method(&host_id, FS_EXPLORER_METHOD);
        let subscribe_supported = self.host_supports_method(&host_id, FS_FILE_SUBSCRIBE_METHOD);
        if !explorer_supported {
            if let Some(tab) = self.file_tabs.get_mut(tab_id) {
                tab.load_state = FileLoadState::Error(
                    "当前主机 daemon 不支持文件读取（fs.explorer.request），请升级 daemon"
                        .to_owned(),
                );
                tab.bump_revision();
            }
            return Vec::new();
        }
        if let Some(tab) = self.file_tabs.get_mut(tab_id) {
            tab.stale = false;
            tab.request_inflight = true;
            tab.subscribe_supported = subscribe_supported;
            if matches!(tab.load_state, FileLoadState::Error(_)) {
                tab.load_state = FileLoadState::Loading;
            }
            tab.bump_revision();
        }
        let params = explorer_file_request_params(&request_cwd, &request_path);
        let kind = RequestKind::FileExplorer {
            tab_id: tab_id.to_owned(),
        };
        let mut actions = vec![self.routed_request(&host_id, FS_EXPLORER_METHOD, params, kind)];
        if subscribe_supported && !has_subscription {
            let params = file_subscribe_request_params(&request_cwd, &request_path);
            let kind = RequestKind::FileSubscribe {
                tab_id: tab_id.to_owned(),
            };
            actions.push(self.routed_request(&host_id, FS_FILE_SUBSCRIBE_METHOD, params, kind));
        }
        actions
    }

    pub fn refresh_active_file_tab(&mut self) -> Vec<Action> {
        let Some(id) = self.selected_agent.clone() else {
            return Vec::new();
        };
        if !is_file_tab_id(&id) {
            return Vec::new();
        }
        self.status_message = "正在刷新文件…".to_owned();
        self.refresh_file_tab(&id)
    }

    pub fn close_file_tab(&mut self, tab_id: &str) -> Vec<Action> {
        let Some(tab) = self.file_tabs.remove(tab_id) else {
            return Vec::new();
        };
        let closed_idx = self
            .tab_agents_in_workspace(&tab.workspace_id)
            .into_iter()
            .position(|agent| agent.id == tab_id);
        let mut actions = Vec::new();
        if let Some(sub_id) = tab.subscription_id.as_deref()
            && self.host_supports_method(&tab.host_id, FS_FILE_UNSUBSCRIBE_METHOD)
        {
            actions.push(self.routed_request(
                &tab.host_id,
                FS_FILE_UNSUBSCRIBE_METHOD,
                file_unsubscribe_request_params(sub_id),
                RequestKind::Generic,
            ));
        }
        if let Some(order) = self.workspace_tab_order.get_mut(&tab.workspace_id) {
            order.retain(|id| id != tab_id);
        }
        self.sync_synthetic_agents();
        if self.selected_agent.as_deref() == Some(tab_id) {
            let workspace_id = tab.workspace_id.clone();
            actions.extend(self.select_neighbor_after_removal(
                Some(&workspace_id),
                closed_idx,
                false,
            ));
            self.focus = Focus::Timeline;
            self.mode = InputMode::Normal;
        }
        self.status_message = format!("已关闭文件 Tab: {}", tab.rel_path);
        actions
    }

    pub fn remove_file_tabs_for_workspace(&mut self, workspace_id: &str) -> Vec<Action> {
        let ids: Vec<String> = self
            .file_tabs
            .values()
            .filter(|tab| tab.workspace_id == workspace_id)
            .map(|tab| tab.id.clone())
            .collect();
        let mut actions = Vec::new();
        for id in ids {
            if let Some(tab) = self.file_tabs.remove(&id)
                && let Some(sub_id) = tab.subscription_id.as_deref()
                && self.host_supports_method(&tab.host_id, FS_FILE_UNSUBSCRIBE_METHOD)
            {
                actions.push(self.routed_request(
                    &tab.host_id,
                    FS_FILE_UNSUBSCRIBE_METHOD,
                    file_unsubscribe_request_params(sub_id),
                    RequestKind::Generic,
                ));
            }
        }
        actions
    }

    pub fn remove_file_tabs_for_host(&mut self, host_id: &str) {
        let host_id = effective_host_id(host_id);
        self.file_tabs
            .retain(|_, tab| effective_host_id(&tab.host_id) != host_id);
    }

    pub fn clear_local_file_subscriptions(&mut self) {
        for tab in self.file_tabs.values_mut() {
            if effective_host_id(&tab.host_id) == LOCAL_HOST_ID {
                tab.subscription_id = None;
                tab.request_inflight = false;
            }
        }
    }

    pub(super) fn handle_file_explorer_result(
        &mut self,
        host_id: &str,
        result: &Value,
        context: Option<&PendingRequest>,
    ) {
        let parsed = parse_file_explorer_response(result);
        let host = effective_host_id(host_id);
        let rel_path = normalize_rel_path(&parsed.path);
        let matched_ids: Vec<String> = match context.map(|ctx| &ctx.kind) {
            Some(RequestKind::FileExplorer { tab_id }) => self
                .file_tabs
                .get(tab_id)
                .filter(|tab| effective_host_id(&tab.host_id) == host)
                .map(|tab| vec![tab.id.clone()])
                .unwrap_or_default(),
            _ => self
                .file_tabs
                .values()
                .filter(|tab| {
                    effective_host_id(&tab.host_id) == host
                        && tab.request_cwd == parsed.cwd
                        && tab.request_path == rel_path
                })
                .map(|tab| tab.id.clone())
                .collect(),
        };
        let mut selected_error = None;
        for id in matched_ids {
            let is_selected = self.selected_agent.as_deref() == Some(id.as_str());
            if let Some(tab) = self.file_tabs.get_mut(&id) {
                tab.request_inflight = false;
                tab.stale = false;
                if let Some(err) = &parsed.error {
                    let mapped = friendly_file_error(err);
                    tab.load_state = FileLoadState::Error(mapped.clone());
                    if is_selected {
                        selected_error = Some((tab.rel_path.clone(), mapped));
                    }
                } else if let Some(file) = &parsed.file {
                    tab.load_state = FileLoadState::Loaded(file.clone());
                } else {
                    tab.load_state = FileLoadState::Error("服务器未返回文件内容".to_owned());
                }
                tab.jump_highlight_line = None;
                tab.content_version = tab.content_version.wrapping_add(1);
                tab.bump_revision();
            }
        }
        if let Some((path, error)) = selected_error {
            self.status_message = format!("无法预览文件 {path}：{error}");
        }
        self.sync_synthetic_agents();
    }

    pub(super) fn handle_file_subscribe_result(
        &mut self,
        host_id: &str,
        result: &Value,
        context: Option<&PendingRequest>,
    ) -> Vec<Action> {
        let Some(parsed) = parse_file_subscribe_response(result) else {
            return Vec::new();
        };
        let host = effective_host_id(host_id);
        let Some(initial) = parsed.initial else {
            return Vec::new();
        };
        let cwd = initial.cwd();
        let rel_path = normalize_rel_path(initial.path());
        if let Some(RequestKind::FileSubscribe { tab_id }) = context.map(|ctx| &ctx.kind) {
            let bindable = self.file_tabs.get(tab_id).is_some_and(|tab| {
                effective_host_id(&tab.host_id) == host
                    && tab.request_cwd == cwd
                    && tab.request_path == rel_path
            });
            if bindable {
                if let Some(tab) = self.file_tabs.get_mut(tab_id) {
                    tab.subscription_id = Some(parsed.subscription_id.clone());
                    tab.subscribe_supported = true;
                }
                return Vec::new();
            }
            // The tab was closed before the subscribe response arrived:
            // release the watcher immediately instead of leaking it.
            if self.host_supports_method(host, FS_FILE_UNSUBSCRIBE_METHOD) {
                return vec![self.routed_request(
                    host,
                    FS_FILE_UNSUBSCRIBE_METHOD,
                    file_unsubscribe_request_params(&parsed.subscription_id),
                    RequestKind::Generic,
                )];
            }
            return Vec::new();
        }
        for tab in self.file_tabs.values_mut() {
            if effective_host_id(&tab.host_id) == host
                && tab.request_cwd == cwd
                && tab.request_path == rel_path
            {
                tab.subscription_id = Some(parsed.subscription_id.clone());
                tab.subscribe_supported = true;
            }
        }
        Vec::new()
    }

    pub(super) fn handle_file_update_event(
        &mut self,
        host_id: &str,
        params: &Value,
    ) -> Vec<Action> {
        let Some(event) = parse_file_update_event(params) else {
            return Vec::new();
        };
        let host = effective_host_id(host_id);
        let matched_id = self
            .file_tabs
            .values()
            .find(|tab| {
                effective_host_id(&tab.host_id) == host
                    && tab.subscription_id.as_deref() == Some(event.subscription_id.as_str())
            })
            .map(|tab| tab.id.clone());
        let Some(tab_id) = matched_id else {
            return Vec::new();
        };

        let is_active = self.selected_agent.as_deref() == Some(tab_id.as_str());
        match event.version {
            FileVersion::Ready {
                modified_at,
                revision,
                size,
                ..
            } => {
                if let Some(tab) = self.file_tabs.get(&tab_id)
                    && let Some(loaded) = tab.loaded_file()
                {
                    let same_rev = revision.is_some() && loaded.revision == revision;
                    let same_meta = revision.is_none()
                        && !modified_at.is_empty()
                        && loaded.modified_at == modified_at
                        && loaded.size == size;
                    if same_rev || same_meta {
                        return Vec::new();
                    }
                }
                if is_active {
                    return self.refresh_file_tab(&tab_id);
                }
                if let Some(tab) = self.file_tabs.get_mut(&tab_id) {
                    tab.stale = true;
                    tab.bump_revision();
                }
                self.sync_synthetic_agents();
                Vec::new()
            }
            FileVersion::Missing { .. } => {
                if let Some(tab) = self.file_tabs.get_mut(&tab_id) {
                    tab.stale = !is_active;
                    tab.load_state = FileLoadState::Error("文件已被删除或移动".to_owned());
                    tab.bump_revision();
                }
                self.sync_synthetic_agents();
                Vec::new()
            }
            FileVersion::Error { error, .. } => {
                if let Some(tab) = self.file_tabs.get_mut(&tab_id) {
                    tab.stale = !is_active;
                    tab.load_state = FileLoadState::Error(error);
                    tab.bump_revision();
                }
                self.sync_synthetic_agents();
                Vec::new()
            }
        }
    }

    /// Copy the active file tab's raw source content (not rendered/guttered
    /// display text) through the shared clipboard action path.
    pub fn copy_active_file_content(&mut self) -> Vec<Action> {
        let Some(tab) = self.active_file_tab() else {
            self.status_message = "当前没有打开的文件 Tab".to_owned();
            return Vec::new();
        };
        let rel_path = tab.rel_path.clone();
        let content = tab.copyable_content().map(str::to_owned);
        match content {
            Ok(text) => {
                self.status_message = format!("文件内容已复制到剪贴板: {rel_path}");
                vec![Action::CopyText { text }]
            }
            Err(reason) => {
                self.status_message = reason;
                Vec::new()
            }
        }
    }

    /// Trigger external editor for the active file tab (Phase 1: local host only).
    pub fn open_active_file_in_external_editor(&mut self) -> Vec<Action> {
        let Some(tab) = self.active_file_tab() else {
            return Vec::new();
        };
        if effective_host_id(&tab.host_id) != LOCAL_HOST_ID {
            self.status_message = "Phase 1 仅支持本地编辑，远端主机文件保持只读".to_owned();
            return Vec::new();
        }
        let path = tab.full_local_path();
        let line = Some(tab.source_line_at_visual(usize::from(tab.scroll_y)));
        let tab_id = tab.id.clone();
        crate::file_tab::set_configured_external_editor(&self.settings.editor.external_editor);
        vec![Action::OpenExternalEditor { tab_id, path, line }]
    }

    /// Open in-file search input for the active file tab.
    pub fn open_file_tab_search(&mut self) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.goto_line_active = false;
            tab.search_active = true;
            tab.search_input = Composer::default();
            if !tab.search_query.is_empty() {
                tab.search_input.insert_str(&tab.search_query);
            }
        }
    }

    pub fn apply_file_tab_search(&mut self) {
        if let Some(tab) = self.active_file_tab_mut() {
            let query = tab.search_input.text().trim().to_owned();
            tab.search_active = false;
            tab.search_query = query;
            tab.search_current = None;
            tab.bump_revision();
        }
    }

    pub fn open_file_tab_goto_line(&mut self) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.search_active = false;
            tab.goto_line_active = true;
            tab.goto_line_input = Composer::default();
        }
    }

    pub fn cancel_file_tab_goto_line(&mut self) -> bool {
        if let Some(tab) = self.active_file_tab_mut()
            && tab.goto_line_active
        {
            tab.goto_line_active = false;
            tab.goto_line_input = Composer::default();
            return true;
        }
        false
    }

    pub fn apply_file_tab_goto_line(&mut self) {
        let Some(raw) = self
            .active_file_tab()
            .map(|tab| tab.goto_line_input.text().trim().to_owned())
        else {
            return;
        };
        if raw.is_empty() {
            self.cancel_file_tab_goto_line();
            return;
        }
        let Ok(line_num) = raw.parse::<usize>() else {
            self.status_message = format!("无效行号: {raw}（请输入正整数）");
            return;
        };
        if let Some(tab) = self.active_file_tab_mut() {
            tab.goto_line_active = false;
            tab.goto_line_input = Composer::default();
            let clamped = tab.jump_to_line_number(line_num);
            self.status_message = format!("已跳转到第 {clamped} 行");
        }
    }

    pub fn clear_or_cancel_file_tab_search(&mut self) -> bool {
        let Some(tab) = self.active_file_tab_mut() else {
            return false;
        };
        if tab.goto_line_active {
            tab.goto_line_active = false;
            tab.goto_line_input = Composer::default();
            return true;
        }
        if tab.search_active {
            tab.search_active = false;
            return true;
        }
        if !tab.search_query.is_empty() {
            tab.search_query.clear();
            tab.search_matches.clear();
            tab.search_current = None;
            tab.bump_revision();
            return true;
        }
        if tab.jump_highlight_line.is_some() {
            tab.jump_highlight_line = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::protocol::Workspace;
    use crate::state::HostInfo;
    use crate::state::RpcRequest;
    use serde_json::json;

    fn setup_state() -> AppState {
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                FS_EXPLORER_METHOD.to_owned(),
                FS_FILE_SUBSCRIBE_METHOD.to_owned(),
                FS_FILE_UNSUBSCRIBE_METHOD.to_owned(),
            ],
        );
        state.workspaces.push(Workspace {
            id: "ws_1".to_owned(),
            name: "demo".to_owned(),
            workspace_directory: "/repo".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "ag_1".to_owned(),
            workspace_id: Some("ws_1".to_owned()),
            cwd: "/repo".to_owned(),
            status: "idle".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("ws_1".to_owned());
        state.selected_agent = Some("ag_1".to_owned());
        state
    }

    #[test]
    fn open_file_link_opens_or_focuses_file_tab_and_jumps_to_line() {
        let mut state = setup_state();
        let target = FileLinkTarget {
            path: "src/auth.rs".to_owned(),
            line: Some(3),
        };
        let actions = state.open_file_link(&target);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == FS_EXPLORER_METHOD && params["path"] == "src/auth.rs"
        )));
        let tab_id = file_tab_id("ws_1", "src/auth.rs");
        assert_eq!(state.selected_agent.as_deref(), Some(tab_id.as_str()));
        let tab = state.file_tabs.get(&tab_id).unwrap();
        assert_eq!(tab.pending_jump_line, Some(3));
        assert!(tab.loaded_text().is_none());

        {
            let tab = state.file_tabs.get_mut(&tab_id).unwrap();
            tab.load_state = FileLoadState::Loaded(FileExplorerFile {
                path: "src/auth.rs".to_owned(),
                kind: FileKind::Text,
                encoding: FileEncoding::Utf8,
                content: Some("a\nb\nc\nd\ne".to_owned()),
                mime_type: None,
                size: 9,
                modified_at: String::new(),
                revision: None,
            });
            tab.source_line_to_visual = vec![0, 1, 2, 3, 4];
            tab.request_inflight = false;
            tab.stale = false;
            tab.pending_jump_line = None;
        }

        let absolute = FileLinkTarget {
            path: "/repo/src/auth.rs".to_owned(),
            line: Some(4),
        };
        let _ = state.open_file_link(&absolute);
        let tab = state.file_tabs.get(&tab_id).unwrap();
        assert_eq!(tab.jump_highlight_line, Some(3));
        assert!(tab.pending_jump_line.is_none());

        let selected = state.selected_agent.clone();
        let outside = FileLinkTarget {
            path: "/outside/x.rs".to_owned(),
            line: Some(2),
        };
        let actions = state.open_file_link(&outside);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == FS_EXPLORER_METHOD
                    && params["cwd"] == "/"
                    && params["path"] == "outside/x.rs"
        )));
        let outside_id = file_tab_id("ws_1", "/outside/x.rs");
        assert_eq!(state.selected_agent.as_deref(), Some(outside_id.as_str()));
        let tab = state.file_tabs.get(&outside_id).unwrap();
        assert_eq!(tab.rel_path, "/outside/x.rs");
        assert_eq!(tab.request_cwd, "/");
        assert_eq!(tab.request_path, "outside/x.rs");
        assert_eq!(tab.pending_jump_line, Some(2));
        assert_ne!(state.selected_agent, selected);

        // Re-clicking the same external file focuses the existing tab and
        // reuses it without issuing duplicate explorer requests.
        let reuse = state.open_file_link(&FileLinkTarget {
            path: "/outside/x.rs".to_owned(),
            line: None,
        });
        assert!(reuse.is_empty());

        let tilde = FileLinkTarget {
            path: "~/Dropbox/projects/my_agents/doc/cloudflare-pages.md".to_owned(),
            line: Some(7),
        };
        let actions = state.open_file_link(&tilde);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == FS_EXPLORER_METHOD
                    && params["cwd"] == "~"
                    && params["path"] == "Dropbox/projects/my_agents/doc/cloudflare-pages.md"
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == FS_FILE_SUBSCRIBE_METHOD
                    && params["cwd"] == "~"
                    && params["path"] == "Dropbox/projects/my_agents/doc/cloudflare-pages.md"
        )));
        let tilde_id = file_tab_id("ws_1", &tilde.path);
        assert_eq!(state.selected_agent.as_deref(), Some(tilde_id.as_str()));
        let tab = state.file_tabs.get(&tilde_id).unwrap();
        assert_eq!(tab.rel_path, tilde.path);
        assert_eq!(tab.request_cwd, "~");
        assert_eq!(
            tab.request_path,
            "Dropbox/projects/my_agents/doc/cloudflare-pages.md"
        );
        assert_eq!(tab.pending_jump_line, Some(7));
        assert_eq!(state.status_message, format!("打开文件: {}:7", tilde.path));
    }

    #[test]
    fn external_file_tab_subscribe_refresh_and_error_mapping() {
        let mut state = setup_state();
        let tilde_path = "~/Dropbox/projects/my_agents/doc/cloudflare-pages.md";
        let target = FileLinkTarget {
            path: tilde_path.to_owned(),
            line: Some(12),
        };
        let actions = state.open_file_link(&target);
        let explorer_id = actions
            .iter()
            .find_map(|action| {
                (action.rpc_method() == Some(FS_EXPLORER_METHOD))
                    .then(|| action.rpc_request_id().expect("explorer id").to_owned())
            })
            .expect("explorer request");
        let subscribe_id = actions
            .iter()
            .find_map(|action| {
                (action.rpc_method() == Some(FS_FILE_SUBSCRIBE_METHOD))
                    .then(|| action.rpc_request_id().expect("subscribe id").to_owned())
            })
            .expect("subscribe request");
        let tab_id = file_tab_id("ws_1", tilde_path);

        state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: FS_FILE_SUBSCRIBE_METHOD.to_owned(),
            request_id: subscribe_id,
            result: json!({
                "subscriptionId": "sub-ext",
                "initial": {
                    "status": "ready", "cwd": "~",
                    "path": "Dropbox/projects/my_agents/doc/cloudflare-pages.md",
                    "size": 10, "modifiedAt": "t", "revision": "r1"
                }
            }),
        });
        assert_eq!(
            state.file_tabs[&tab_id].subscription_id.as_deref(),
            Some("sub-ext")
        );

        state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: FS_EXPLORER_METHOD.to_owned(),
            request_id: explorer_id,
            result: json!({
                "cwd": "~",
                "path": "Dropbox/projects/my_agents/doc/cloudflare-pages.md",
                "mode": "file",
                "file": {
                    "path": "Dropbox/projects/my_agents/doc/cloudflare-pages.md",
                    "kind": "text", "encoding": "utf-8",
                    "content": "line1\nline2\nline3",
                    "size": 17, "modifiedAt": "t", "revision": "r1"
                },
                "error": null
            }),
        });
        assert!(matches!(
            state.file_tabs[&tab_id].load_state,
            FileLoadState::Loaded(_)
        ));

        // Manual/stale refresh keeps the external target-daemon scope.
        state.file_tabs.get_mut(&tab_id).unwrap().stale = true;
        let _ = state.select_agent("ag_1".to_owned());
        let refresh_actions = state.refresh_file_tab(&tab_id);
        assert!(refresh_actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, host_id, .. })
                if method == FS_EXPLORER_METHOD
                    && host_id == LOCAL_HOST_ID
                    && params["cwd"] == "~"
                    && params["path"] == "Dropbox/projects/my_agents/doc/cloudflare-pages.md"
        )));

        // Explorer error result is mapped to a visible message.
        state.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "~",
                "path": "Dropbox/projects/my_agents/doc/cloudflare-pages.md",
                "mode": "file",
                "file": null,
                "error": "No such file or directory (os error 2)"
            }),
        );
        let error = match &state.file_tabs[&tab_id].load_state {
            FileLoadState::Error(error) => error.clone(),
            other => panic!("expected error, got {other:?}"),
        };
        assert!(error.contains("文件不存在"), "{error}");
        assert!(error.contains("No such file or directory"), "{error}");
    }

    #[test]
    fn external_file_link_errors_and_failure_hints() {
        assert!(
            friendly_file_error("Access outside of workspace is not allowed").contains("允许范围")
        );
        assert!(friendly_file_error("Forbidden").contains("拒绝访问"));
        assert!(
            friendly_file_error("No such file or directory (os error 2)").contains("文件不存在")
        );
        assert!(friendly_file_error("Requested path is not a file").contains("目录"));
        assert!(friendly_file_error("File is too large to display").contains("过大"));
        assert_eq!(friendly_file_error("denied"), "denied");

        let mut state = setup_state();
        let target = FileLinkTarget {
            path: "/outside/x.rs".to_owned(),
            line: None,
        };
        let actions = state.open_file_link(&target);
        let explorer_id = actions
            .iter()
            .find_map(|action| {
                (action.rpc_method() == Some(FS_EXPLORER_METHOD))
                    .then(|| action.rpc_request_id().expect("explorer id").to_owned())
            })
            .expect("explorer request");
        let tab_id = file_tab_id("ws_1", "/outside/x.rs");
        let _ = state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: FS_EXPLORER_METHOD.to_owned(),
            request_id: Some(explorer_id),
            code: "forbidden".to_owned(),
            message: "Access outside of workspace is not allowed".to_owned(),
        });
        let error = match &state.file_tabs[&tab_id].load_state {
            FileLoadState::Error(error) => error.clone(),
            other => panic!("expected error, got {other:?}"),
        };
        assert!(error.contains("允许范围"), "{error}");
        // RPC error path marks the tab selected and shows a status hint.
        assert_eq!(state.selected_agent.as_deref(), Some(tab_id.as_str()));
        assert!(
            state.status_message.contains("无法预览文件"),
            "{}",
            state.status_message
        );
    }

    #[test]
    fn external_file_link_routes_to_target_remote_host_scope() {
        let mut state = setup_state();
        state.hosts.push(HostInfo {
            id: "node-2".to_owned(),
            label: "Remote".to_owned(),
            server_id: "srv-2".to_owned(),
            version: None,
        });
        state.host_registry.set_capabilities(
            "node-2",
            vec![
                FS_EXPLORER_METHOD.to_owned(),
                FS_FILE_SUBSCRIBE_METHOD.to_owned(),
            ],
        );
        state.workspaces.push(Workspace {
            id: "ws_remote".to_owned(),
            name: "remote-app".to_owned(),
            workspace_directory: "/srv/app".to_owned(),
            host_id: "node-2".to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "ag_remote".to_owned(),
            workspace_id: Some("ws_remote".to_owned()),
            cwd: "/srv/app".to_owned(),
            status: "idle".to_owned(),
            host_id: "node-2".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("ws_remote".to_owned());
        state.selected_agent = Some("ag_remote".to_owned());

        let actions = state.open_file_link(&FileLinkTarget {
            path: "~/notes/remote.md".to_owned(),
            line: Some(3),
        });
        let explorer = actions
            .iter()
            .find(|action| action.rpc_method() == Some(FS_EXPLORER_METHOD))
            .expect("remote explorer");
        assert!(matches!(
            explorer,
            Action::Rpc(RpcRequest { host_id, params, .. })
                if host_id == "node-2"
                    && params["cwd"] == "~"
                    && params["path"] == "notes/remote.md"
        ));
        let tab_id = file_tab_id("ws_remote", "~/notes/remote.md");
        assert_eq!(state.selected_agent.as_deref(), Some(tab_id.as_str()));
        assert_eq!(state.file_tabs[&tab_id].host_id, "node-2");
        assert_eq!(state.file_tabs[&tab_id].request_cwd, "~");
    }

    #[test]
    fn open_reuse_disambiguate_and_close_file_tabs() {
        let mut state = setup_state();
        let actions = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "src/ui/mod.rs".to_owned(),
        );
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            Action::Rpc(RpcRequest { method, params, .. })
                if method == FS_EXPLORER_METHOD && params["path"] == "src/ui/mod.rs" && params["mode"] == "file"
        ));
        assert!(matches!(
            &actions[1],
            Action::Rpc(RpcRequest { method, params, .. })
                if method == FS_FILE_SUBSCRIBE_METHOD && params["path"] == "src/ui/mod.rs"
        ));

        // Simulate subscribe response binding subscription_id
        state.on_rpc_result(
            FS_FILE_SUBSCRIBE_METHOD,
            json!({
                "subscriptionId": "sub-1",
                "initial": { "status": "ready", "cwd": "/repo", "path": "src/ui/mod.rs", "size": 10, "modifiedAt": "2026-12-21T00:00:00Z" }
            }),
        );

        // Opening another file with same basename disambiguates both titles
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "src/state/mod.rs".to_owned(),
        );
        let tabs = state.tab_agents_in_workspace("ws_1");
        let ui_tab = tabs
            .iter()
            .find(|t| t.id == file_tab_id("ws_1", "src/ui/mod.rs"))
            .expect("ui tab");
        let state_tab = tabs
            .iter()
            .find(|t| t.id == file_tab_id("ws_1", "src/state/mod.rs"))
            .expect("state tab");
        assert_eq!(ui_tab.title.as_deref(), Some("ui/mod.rs"));
        assert_eq!(state_tab.title.as_deref(), Some("state/mod.rs"));

        // Re-opening existing file reuses tab without duplicating
        let reuse_actions = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "src/ui/mod.rs".to_owned(),
        );
        assert_eq!(state.file_tabs.len(), 2);
        assert_eq!(
            state.selected_agent.as_deref(),
            Some(file_tab_id("ws_1", "src/ui/mod.rs").as_str())
        );
        assert!(reuse_actions.is_empty());

        // Closing sends fs.file.unsubscribe.request and removes tab
        let close_actions = state.close_agent_tab(file_tab_id("ws_1", "src/ui/mod.rs"));
        assert!(close_actions.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == FS_FILE_UNSUBSCRIBE_METHOD && params["subscriptionId"] == "sub-1"
        )));
        assert_eq!(state.file_tabs.len(), 1);
    }

    #[test]
    fn file_update_refreshes_foreground_and_marks_background_stale() {
        let mut state = setup_state();
        let tab_id = file_tab_id("ws_1", "README.md");
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "README.md".to_owned(),
        );
        state.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "/repo",
                "path": "README.md",
                "mode": "file",
                "file": {
                    "path": "README.md",
                    "kind": "text",
                    "encoding": "utf-8",
                    "content": "# Hello\n",
                    "size": 8,
                    "modifiedAt": "2026-12-21T00:00:00Z",
                    "revision": "rev-1"
                },
                "error": null
            }),
        );
        state.on_rpc_result(
            FS_FILE_SUBSCRIBE_METHOD,
            json!({
                "subscriptionId": "sub-readme",
                "initial": { "status": "ready", "cwd": "/repo", "path": "README.md", "size": 8, "modifiedAt": "2026-12-21T00:00:00Z", "revision": "rev-1" }
            }),
        );

        // Foreground update triggers immediate refresh
        let actions = state.on_event(
            crate::file_tab::FS_FILE_UPDATE_EVENT,
            &json!({
                "subscriptionId": "sub-readme",
                "version": { "status": "ready", "cwd": "/repo", "path": "README.md", "size": 12, "modifiedAt": "2026-12-21T00:01:00Z", "revision": "rev-2" }
            }),
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { method, .. }) if method == FS_EXPLORER_METHOD
        )));

        // Switch away to ag_1; background update marks tab stale without immediate request
        let _ = state.select_agent("ag_1".to_owned());
        let bg_actions = state.on_event(
            crate::file_tab::FS_FILE_UPDATE_EVENT,
            &json!({
                "subscriptionId": "sub-readme",
                "version": { "status": "ready", "cwd": "/repo", "path": "README.md", "size": 20, "modifiedAt": "2026-12-21T00:02:00Z", "revision": "rev-3" }
            }),
        );
        assert!(bg_actions.is_empty());
        assert!(state.file_tabs.get(&tab_id).unwrap().stale);

        // Selecting stale tab triggers automatic refresh and clears stale flag
        let focus_actions = state.select_agent(tab_id.clone());
        assert!(focus_actions.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { method, .. }) if method == FS_EXPLORER_METHOD
        )));
        assert!(!state.file_tabs.get(&tab_id).unwrap().stale);
    }

    #[test]
    fn remote_host_routes_requests_and_blocks_external_editor() {
        let mut state = setup_state();
        state.hosts.push(HostInfo {
            id: "node-2".to_owned(),
            label: "Remote".to_owned(),
            server_id: "srv-2".to_owned(),
            version: None,
        });
        state
            .host_registry
            .set_capabilities("node-2", vec![FS_EXPLORER_METHOD.to_owned()]);
        state.workspaces.push(Workspace {
            id: "ws_remote".to_owned(),
            name: "remote-app".to_owned(),
            workspace_directory: "/srv/app".to_owned(),
            host_id: "node-2".to_owned(),
            ..Default::default()
        });

        // Remote without subscribe capability only sends fs.explorer.request via RequestTo
        let actions = state.open_file_tab(
            "ws_remote".to_owned(),
            "node-2".to_owned(),
            "/srv/app".to_owned(),
            "lib.rs".to_owned(),
        );
        assert_eq!(actions.len(), 1);
        assert!(matches!(
            &actions[0],
            Action::Rpc(RpcRequest { host_id, method, .. })
                if host_id == "node-2" && method == FS_EXPLORER_METHOD
        ));
        assert!(!state.active_file_tab().unwrap().subscribe_supported);

        // External editor on remote host is rejected with Chinese hint
        let edit_actions = state.open_active_file_in_external_editor();
        assert!(edit_actions.is_empty());
        assert!(state.status_message.contains("仅支持本地编辑"));
    }

    #[test]
    fn markdown_view_toggle_scroll_and_search_navigation() {
        let mut state = setup_state();
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "doc/guide.md".to_owned(),
        );
        let tab = state.active_file_tab_mut().unwrap();
        assert_eq!(tab.view_mode, FileViewMode::RenderedMarkdown);
        assert!(tab.toggle_view_mode());
        assert_eq!(tab.view_mode, FileViewMode::Source);

        tab.max_scroll_y = 50;
        tab.max_scroll_x = 40;
        tab.viewport_height = 20;
        tab.scroll_down(5);
        assert_eq!(tab.scroll_y, 5);
        tab.half_page_down();
        assert_eq!(tab.scroll_y, 15);
        tab.scroll_right(8);
        assert_eq!(tab.scroll_x, 8);
        tab.toggle_wrap();
        assert!(tab.wrap);
        assert_eq!(tab.scroll_x, 0);

        tab.update_search_matches(vec![3, 18, 42]);
        assert!(tab.jump_next_match());
        assert_eq!(tab.search_current, Some(1));
        assert!(tab.jump_prev_match());
        assert_eq!(tab.search_current, Some(0));

        // Goto-line respects wrapped source->visual mapping and clamps bounds
        tab.source_line_to_visual = vec![0, 2, 5, 6];
        tab.total_lines = 10;
        tab.max_scroll_y = 8;
        tab.viewport_height = 6;
        tab.scroll_y = 5;
        assert_eq!(tab.source_line_at_visual(5), 3);
        assert_eq!(tab.jump_to_line_number(0), 1);
        assert_eq!(tab.jump_highlight_line, Some(0));
        assert_eq!(tab.jump_to_line_number(3), 3);
        assert_eq!(tab.jump_highlight_line, Some(5));
        assert_eq!(tab.jump_to_line_number(999), 4);
        assert_eq!(tab.jump_highlight_line, Some(6));
    }

    #[test]
    fn explorer_response_and_errors_are_scoped_to_request_tab() {
        let mut state = setup_state();
        state.workspaces.push(crate::client::protocol::Workspace {
            id: "ws_2".to_owned(),
            name: "other".to_owned(),
            workspace_directory: "/other".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        let a1 = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "README.md".to_owned(),
        );
        let a2 = state.open_file_tab(
            "ws_2".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/other".to_owned(),
            "README.md".to_owned(),
        );
        let tab1 = file_tab_id("ws_1", "README.md");
        let tab2 = file_tab_id("ws_2", "README.md");
        let r1 = a1[0]
            .rpc_request_id()
            .expect("explorer request id")
            .to_owned();
        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: FS_EXPLORER_METHOD.to_owned(),
            request_id: r1,
            result: json!({
                "cwd": "/repo", "path": "README.md", "mode": "file",
                "file": {"path": "README.md", "kind": "text", "encoding": "utf-8", "content": "one", "size": 3, "modifiedAt": "t", "revision": "1"},
                "error": null
            }),
        });
        assert!(matches!(
            state.file_tabs[&tab1].load_state,
            FileLoadState::Loaded(_)
        ));
        assert!(matches!(
            state.file_tabs[&tab2].load_state,
            FileLoadState::Loading
        ));

        let r2 = a2[0]
            .rpc_request_id()
            .expect("explorer request id")
            .to_owned();
        let _ = state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: FS_EXPLORER_METHOD.to_owned(),
            request_id: Some(r2),
            code: "io".to_owned(),
            message: "denied".to_owned(),
        });
        assert!(matches!(
            state.file_tabs[&tab2].load_state,
            FileLoadState::Error(_)
        ));
        assert!(matches!(
            state.file_tabs[&tab1].load_state,
            FileLoadState::Loaded(_)
        ));
    }

    #[test]
    fn closing_tab_before_subscribe_response_releases_watcher() {
        let mut state = setup_state();
        let actions = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "late.rs".to_owned(),
        );
        let subscribe_id = actions
            .iter()
            .find_map(|action| {
                (action.rpc_method() == Some(FS_FILE_SUBSCRIBE_METHOD))
                    .then(|| action.rpc_request_id().expect("subscribe id").to_owned())
            })
            .expect("subscribe request");
        let _ = state.close_agent_tab(file_tab_id("ws_1", "late.rs"));
        let actions = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: FS_FILE_SUBSCRIBE_METHOD.to_owned(),
            request_id: subscribe_id,
            result: json!({
                "subscriptionId": "sub-9",
                "initial": {"status": "ready", "cwd": "/repo", "path": "late.rs", "size": 1, "modifiedAt": "t"}
            }),
        });
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, params, .. })
                    if method == FS_FILE_UNSUBSCRIBE_METHOD && params["subscriptionId"] == "sub-9"
            )),
            "expected unsubscribe action, got {actions:?}"
        );
    }

    #[test]
    fn reconnect_refreshes_local_file_tabs_stuck_loading() {
        let mut state = setup_state();
        state
            .host_registry
            .ensure(LOCAL_HOST_ID)
            .capabilities
            .push("workspace.list.request".to_owned());
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "a.rs".to_owned(),
        );
        state.on_client_event(crate::client::ClientEvent::Disconnected {
            host_id: LOCAL_HOST_ID.to_owned(),
            reason: "down".to_owned(),
        });
        let actions = state.on_client_event(crate::client::ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://local".to_owned(),
            server_info: json!({"version": "1", "implemented_capabilities": ["workspace.list.request", FS_EXPLORER_METHOD, FS_FILE_SUBSCRIBE_METHOD]}),
            connection_id: "c1".to_owned(),
            negotiated_capabilities: vec![],
        });
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == FS_EXPLORER_METHOD
        )));
        assert!(state.file_tabs.values().all(|tab| tab.request_inflight));
    }

    #[test]
    fn external_editor_uses_source_line_for_wrapped_visual_scroll() {
        let mut state = setup_state();
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "src/lib.rs".to_owned(),
        );
        {
            let tab = state.active_file_tab_mut().unwrap();
            tab.source_line_to_visual = vec![0, 4, 9, 12];
            tab.scroll_y = 9;
        }
        let actions = state.open_active_file_in_external_editor();
        assert!(matches!(
            actions.as_slice(),
            [Action::OpenExternalEditor { line: Some(3), .. }]
        ));
    }

    #[test]
    fn viewer_preferences_apply_to_new_file_tabs_and_editor_action() {
        let mut state = setup_state();
        state.settings.editor.file_default_wrap = true;
        state.settings.editor.external_editor = "nvim -u NONE".to_owned();
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "src/lib.rs".to_owned(),
        );
        let tab = state.active_file_tab().expect("file tab");
        assert!(tab.wrap, "new file tab inherits file_default_wrap");
        assert_eq!(tab.scroll_x, 0);
        let tab_id = tab.id.clone();
        let actions = state.open_active_file_in_external_editor();
        assert!(matches!(
            actions.as_slice(),
            [Action::OpenExternalEditor { tab_id: action_tab_id, line: Some(1), .. }]
                if action_tab_id == &tab_id
        ));
        // Existing tabs keep their own wrap state; newly opened tabs use the new default.
        state.settings.editor.file_default_wrap = false;
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "src/other.rs".to_owned(),
        );
        assert!(!state.active_file_tab().unwrap().wrap);
    }

    fn loaded_file(
        path: &str,
        kind: FileKind,
        encoding: FileEncoding,
        content: Option<&str>,
        size: u64,
    ) -> FileExplorerFile {
        FileExplorerFile {
            path: path.to_owned(),
            kind,
            encoding,
            content: content.map(str::to_owned),
            mime_type: None,
            size,
            modified_at: "2026-12-25T00:00:00Z".to_owned(),
            revision: Some("rev-1".to_owned()),
        }
    }

    fn open_text_file(state: &mut AppState, path: &str, content: &str) -> String {
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            path.to_owned(),
        );
        state.on_rpc_result(
            FS_EXPLORER_METHOD,
            json!({
                "cwd": "/repo",
                "path": path,
                "mode": "file",
                "file": {
                    "path": path,
                    "kind": "text",
                    "encoding": "utf-8",
                    "content": content,
                    "size": content.len(),
                    "modifiedAt": "2026-12-25T00:00:00Z",
                    "revision": "rev-1"
                },
                "error": null
            }),
        );
        state.selected_agent.clone().expect("selected file tab")
    }

    #[test]
    fn file_tab_copy_copies_raw_source_in_any_view_mode() {
        let mut state = setup_state();
        assert!(state.copy_active_file_content().is_empty());
        assert!(state.status_message.contains("没有打开的文件"));

        let raw = "# Title\n\n**bold** and `code`\n";
        let tab_id = open_text_file(&mut state, "doc/guide.md", raw);
        assert_eq!(state.selected_agent.as_deref(), Some(tab_id.as_str()));
        let actions = state.copy_active_file_content();
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == raw
        ));
        assert!(state.status_message.contains("已复制到剪贴板"));
        assert!(state.status_message.contains("doc/guide.md"));

        // Source mode (with line-number gutter on screen) still copies raw source.
        state.active_file_tab_mut().unwrap().toggle_view_mode();
        let actions = state.copy_active_file_content();
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == raw
        ));
    }

    #[test]
    fn file_tab_copy_rejects_unloaded_error_binary_empty_stale_and_truncated() {
        let mut state = setup_state();
        let _ = state.open_file_tab(
            "ws_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/repo".to_owned(),
            "state.txt".to_owned(),
        );
        let tab_id = state.selected_agent.clone().expect("file tab selected");

        // Initial loading request is still in flight.
        assert!(state.copy_active_file_content().is_empty());
        assert!(
            state.status_message.contains("尚未加载"),
            "{}",
            state.status_message
        );

        let cases: Vec<(FileExplorerFile, bool, bool, &str)> = vec![
            (
                loaded_file("state.txt", FileKind::Text, FileEncoding::Utf8, None, 0),
                false,
                false,
                "不可复制",
            ),
            (
                loaded_file("state.txt", FileKind::Text, FileEncoding::Utf8, Some(""), 0),
                false,
                false,
                "为空",
            ),
            (
                loaded_file("state.txt", FileKind::Binary, FileEncoding::None, None, 12),
                false,
                false,
                "二进制",
            ),
            (
                loaded_file(
                    "state.txt",
                    FileKind::Image,
                    FileEncoding::Base64,
                    Some("aGk="),
                    2,
                ),
                false,
                false,
                "图片",
            ),
            (
                loaded_file(
                    "state.txt",
                    FileKind::Text,
                    FileEncoding::Base64,
                    Some("aGk="),
                    2,
                ),
                false,
                false,
                "非 UTF-8",
            ),
            (
                loaded_file(
                    "state.txt",
                    FileKind::Text,
                    FileEncoding::Utf8,
                    Some("short"),
                    64,
                ),
                false,
                false,
                "截断",
            ),
            (
                loaded_file(
                    "state.txt",
                    FileKind::Text,
                    FileEncoding::Utf8,
                    Some("fresh"),
                    5,
                ),
                true,
                false,
                "后台更新",
            ),
            (
                loaded_file(
                    "state.txt",
                    FileKind::Text,
                    FileEncoding::Utf8,
                    Some("fresh"),
                    5,
                ),
                false,
                true,
                "尚未加载完成",
            ),
        ];
        for (file, stale, inflight, expected) in cases {
            {
                let tab = state.file_tabs.get_mut(&tab_id).unwrap();
                tab.load_state = FileLoadState::Loaded(file);
                tab.stale = stale;
                tab.request_inflight = inflight;
            }
            let actions = state.copy_active_file_content();
            assert!(actions.is_empty(), "expected no copy for {expected}");
            assert!(
                state.status_message.contains(expected),
                "expected status containing {expected:?}, got {:?}",
                state.status_message
            );
        }

        // Error state reports the failure instead of copying stale content.
        {
            let tab = state.file_tabs.get_mut(&tab_id).unwrap();
            tab.load_state = FileLoadState::Error("文件不存在或无法访问".to_owned());
            tab.stale = false;
            tab.request_inflight = false;
        }
        let actions = state.copy_active_file_content();
        assert!(actions.is_empty());
        assert!(
            state.status_message.contains("加载失败"),
            "{}",
            state.status_message
        );
        assert!(
            state.status_message.contains("文件不存在"),
            "{}",
            state.status_message
        );

        // Oversized files arrive as an explorer error; never copy partial/empty text.
        {
            let tab = state.file_tabs.get_mut(&tab_id).unwrap();
            tab.load_state =
                FileLoadState::Error(friendly_file_error("File exceeds maxBytes limit (524288)"));
        }
        let actions = state.copy_active_file_content();
        assert!(
            actions.is_empty(),
            "oversized file must not copy: {actions:?}"
        );
        assert!(
            state.status_message.contains("过大"),
            "{}",
            state.status_message
        );
        assert!(!state.status_message.contains("已复制到剪贴板"));
    }
}
