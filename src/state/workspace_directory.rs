use std::collections::HashSet;

use serde_json::{Value, json};

use crate::client::LOCAL_HOST_ID;
use crate::command_center::DIRECTORY_SUGGESTIONS_METHOD;

use super::*;

/// Directory suggestions returned per Directory Path picker request.
pub const WORKSPACE_DIRECTORY_SUGGESTIONS_LIMIT: usize = 50;
/// Number of suggestion rows kept visible before scrolling.
pub const WORKSPACE_DIRECTORY_VISIBLE_ROWS: usize = 8;
const WORKSPACE_DIRECTORY_DEBOUNCE_TICKS: u8 = 1;
const WORKSPACE_DIRECTORY_PAGE_STEP: isize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceDirectoryPathParts {
    pub parent: String,
    pub query: String,
}

/// Key used to route/cancel directory suggestion requests for one host/path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceDirectoryQueryKey {
    pub host_id: String,
    pub parent: String,
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceDirectoryInFlight {
    pub key: WorkspaceDirectoryQueryKey,
    pub generation: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceDirectorySuggestion {
    /// Full selectable path with a trailing `/`.
    pub path: String,
    /// Basename without trailing `/`.
    pub name: String,
    /// Raw path returned by the daemon (relative to the requested parent).
    pub relative: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceDirectoryParseResult {
    pub entries: Vec<WorkspaceDirectorySuggestion>,
    pub error: Option<String>,
}

/// Split the typed path into the directory to list (`parent`) and the partial
/// child name to match (`query`). Empty paths return `None`.
pub fn split_workspace_directory_path(text: &str) -> Option<WorkspaceDirectoryPathParts> {
    if text.trim().is_empty() {
        return None;
    }
    if text == "~" {
        return Some(WorkspaceDirectoryPathParts {
            parent: "~/".to_owned(),
            query: String::new(),
        });
    }
    match text.rsplit_once('/') {
        Some((parent, name)) => Some(WorkspaceDirectoryPathParts {
            parent: format!("{parent}/"),
            query: name.to_owned(),
        }),
        None => Some(WorkspaceDirectoryPathParts {
            parent: "~/".to_owned(),
            query: text.to_owned(),
        }),
    }
}

fn workspace_directory_parts(
    text: &str,
    prefilled_path: Option<&str>,
) -> Option<WorkspaceDirectoryPathParts> {
    if prefilled_path == Some(text) {
        if text.trim().is_empty() {
            return None;
        }
        return Some(WorkspaceDirectoryPathParts {
            parent: ensure_trailing_slash(text),
            query: String::new(),
        });
    }
    split_workspace_directory_path(text)
}

fn ensure_trailing_slash(path: &str) -> String {
    if path.ends_with('/') {
        path.to_owned()
    } else {
        format!("{path}/")
    }
}

fn join_directory_path(parent: &str, relative: &str) -> Option<String> {
    let rel = relative.trim();
    if rel.is_empty()
        || rel == "."
        || rel.chars().any(char::is_control)
        || rel.split('/').any(|part| part == "..")
    {
        return None;
    }
    if rel.starts_with('/') || rel.starts_with("~/") {
        return Some(ensure_trailing_slash(rel));
    }
    let rel = rel.strip_prefix("./").unwrap_or(rel);
    if rel.is_empty() || rel == "." {
        return None;
    }
    let base = parent.trim_end_matches('/');
    let joined = if base.is_empty() {
        format!("/{}", rel.trim_start_matches('/'))
    } else if base == "~" {
        format!("~/{}", rel.trim_start_matches('/'))
    } else {
        format!("{base}/{}", rel.trim_start_matches('/'))
    };
    Some(ensure_trailing_slash(&joined))
}

fn directory_display_name(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_owned();
    }
    trimmed
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(trimmed)
        .to_owned()
}

/// Parse a `directory.suggestions.response` payload, keeping directories only,
/// preserving daemon ranking order, deduping and applying `limit`.
pub fn parse_workspace_directory_suggestions(
    value: &Value,
    parent: &str,
    limit: usize,
) -> WorkspaceDirectoryParseResult {
    let payload = value.get("payload").unwrap_or(value);
    let error = payload
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    if error.is_some() {
        return WorkspaceDirectoryParseResult {
            entries: Vec::new(),
            error,
        };
    }
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    if let Some(arr) = payload.get("entries").and_then(Value::as_array) {
        for item in arr {
            if entries.len() >= limit {
                break;
            }
            let kind = item.get("kind").and_then(Value::as_str).unwrap_or_default();
            if kind != "directory" {
                continue;
            }
            let Some(path) = item.get("path").and_then(Value::as_str) else {
                continue;
            };
            push_directory_entry(parent, path, limit, &mut seen, &mut entries);
        }
    }
    if entries.len() < limit
        && let Some(arr) = payload.get("directories").and_then(Value::as_array)
    {
        for item in arr {
            if entries.len() >= limit {
                break;
            }
            let Some(path) = item.as_str() else {
                continue;
            };
            push_directory_entry(parent, path, limit, &mut seen, &mut entries);
        }
    }
    WorkspaceDirectoryParseResult {
        entries,
        error: None,
    }
}

fn push_directory_entry(
    parent: &str,
    raw: &str,
    limit: usize,
    seen: &mut HashSet<String>,
    entries: &mut Vec<WorkspaceDirectorySuggestion>,
) {
    if entries.len() >= limit {
        return;
    }
    let Some(path) = join_directory_path(parent, raw) else {
        return;
    };
    if !seen.insert(path.clone()) {
        return;
    }
    let name = directory_display_name(&path);
    entries.push(WorkspaceDirectorySuggestion {
        path,
        name,
        relative: raw.trim().to_owned(),
    });
}

impl NewWorkspaceModal {
    pub fn reset_directory_suggestions(&mut self) {
        self.dir_entries.clear();
        self.dir_selected = 0;
        self.dir_scroll = 0;
        self.dir_loading = false;
        self.dir_error = None;
        self.dir_notice = None;
        self.dir_query_key = None;
        self.dir_last_requested = None;
        self.dir_inflight = None;
        self.dir_debounce_ticks = None;
    }

    pub fn effective_directory_visible_rows(&self) -> usize {
        if self.dir_visible_rows == 0 {
            WORKSPACE_DIRECTORY_VISIBLE_ROWS
        } else {
            self.dir_visible_rows
        }
    }

    pub fn ensure_directory_selection_visible(&mut self, visible_rows: usize) {
        let visible = visible_rows.max(1);
        self.dir_visible_rows = visible;
        let len = self.dir_entries.len();
        if len == 0 {
            self.dir_selected = 0;
            self.dir_scroll = 0;
            return;
        }
        self.dir_selected = self.dir_selected.min(len - 1);
        let max_scroll = len.saturating_sub(visible);
        if self.dir_selected < self.dir_scroll {
            self.dir_scroll = self.dir_selected;
        } else if self.dir_selected >= self.dir_scroll.saturating_add(visible) {
            self.dir_scroll = self.dir_selected + 1 - visible;
        }
        self.dir_scroll = self.dir_scroll.min(max_scroll);
    }

    pub fn move_directory_suggestion_selection(&mut self, delta: isize) -> bool {
        let len = self.dir_entries.len();
        if len == 0 {
            self.dir_selected = 0;
            self.dir_scroll = 0;
            return false;
        }
        let next = page_selection(self.dir_selected, delta, len);
        let changed = next != self.dir_selected;
        self.dir_selected = next;
        let visible = self.effective_directory_visible_rows();
        self.ensure_directory_selection_visible(visible);
        changed
    }
}

impl AppState {
    fn workspace_directory_host_online(&self, host_id: &str) -> bool {
        if effective_host_id(host_id) == LOCAL_HOST_ID {
            self.connection.is_connected()
        } else {
            self.hosts
                .iter()
                .any(|host| effective_host_id(&host.id) == effective_host_id(host_id))
        }
    }

    /// Reconcile directory suggestion state with the current modal host/path/
    /// field/kind and schedule a debounced lookup when inputs changed.
    pub fn sync_new_workspace_directory_suggestions(&mut self) -> Vec<Action> {
        let Some(modal) = self.modal.as_ref().and_then(|modal| match modal {
            Modal::NewWorkspace(modal) => Some(modal),
            _ => None,
        }) else {
            return Vec::new();
        };
        let kind = modal.kind;
        let field = modal.field;
        let pending = modal.pending;
        let text = modal.path.text().to_owned();
        let host_id = modal.selected_host_id();
        let host_label = modal.selected_host_label();
        let prefilled_literal = modal.dir_prefilled_path.as_deref() == Some(text.as_str());

        if kind != WorkspaceKind::Directory {
            if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
                modal.reset_directory_suggestions();
            }
            return Vec::new();
        }
        if pending || field != WorkspaceField::Path {
            if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
                modal.dir_debounce_ticks = None;
                if modal.dir_inflight.is_none() {
                    modal.dir_loading = false;
                }
            }
            return Vec::new();
        }
        let parts = workspace_directory_parts(&text, modal.dir_prefilled_path.as_deref());
        if !prefilled_literal
            && let Some(Modal::NewWorkspace(modal)) = &mut self.modal
            && modal.dir_prefilled_path.is_some()
        {
            modal.dir_prefilled_path = None;
        }
        let Some(parts) = parts else {
            if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
                modal.dir_debounce_ticks = None;
                modal.dir_query_key = None;
                modal.dir_last_requested = None;
                modal.dir_inflight = None;
                modal.dir_loading = false;
                modal.dir_error = None;
                modal.dir_notice = None;
                modal.dir_entries.clear();
                modal.dir_selected = 0;
                modal.dir_scroll = 0;
            }
            return Vec::new();
        };
        let key = WorkspaceDirectoryQueryKey {
            host_id: host_id.clone(),
            parent: parts.parent,
            query: parts.query,
        };
        let online = self.workspace_directory_host_online(&host_id);
        let supported = self.host_supports_directory_suggestions(&host_id);
        let Some(Modal::NewWorkspace(modal)) = &mut self.modal else {
            return Vec::new();
        };
        if !online {
            modal.reset_directory_suggestions();
            modal.dir_query_key = Some(key);
            modal.dir_notice = Some(format!(
                "主机 {host_label} 离线，无法获取目录建议，可直接输入路径"
            ));
            return Vec::new();
        }
        if !supported {
            modal.reset_directory_suggestions();
            modal.dir_query_key = Some(key);
            modal.dir_notice =
                Some("当前主机不支持目录建议（请升级 daemon），可直接输入路径".to_owned());
            return Vec::new();
        }
        if modal.dir_query_key.as_ref() == Some(&key) {
            if modal.dir_debounce_ticks.is_some()
                || modal.dir_inflight.is_some()
                || modal.dir_last_requested.as_ref() == Some(&key)
            {
                return Vec::new();
            }
        } else {
            modal.dir_query_key = Some(key);
            modal.dir_entries.clear();
            modal.dir_selected = 0;
            modal.dir_scroll = 0;
            modal.dir_inflight = None;
            modal.dir_last_requested = None;
        }
        modal.dir_loading = true;
        modal.dir_error = None;
        modal.dir_notice = None;
        modal.dir_debounce_ticks = Some(WORKSPACE_DIRECTORY_DEBOUNCE_TICKS);
        Vec::new()
    }

    pub fn poll_new_workspace_directory_suggestions(&mut self) -> Vec<Action> {
        let Some(ticks) = self.modal.as_ref().and_then(|modal| match modal {
            Modal::NewWorkspace(modal) => modal.dir_debounce_ticks,
            _ => None,
        }) else {
            return Vec::new();
        };
        if ticks > 0 {
            if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
                modal.dir_debounce_ticks = Some(ticks - 1);
            }
            return Vec::new();
        }
        if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
            modal.dir_debounce_ticks = None;
        }
        self.dispatch_new_workspace_directory_suggestions()
    }

    pub fn dispatch_new_workspace_directory_suggestions(&mut self) -> Vec<Action> {
        let Some(modal) = self.modal.as_ref().and_then(|modal| match modal {
            Modal::NewWorkspace(modal) => Some(modal),
            _ => None,
        }) else {
            return Vec::new();
        };
        if modal.kind != WorkspaceKind::Directory
            || modal.field != WorkspaceField::Path
            || modal.pending
        {
            if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
                modal.dir_loading = false;
            }
            return Vec::new();
        }
        let host_id = modal.selected_host_id();
        let text = modal.path.text().to_owned();
        let Some(parts) = workspace_directory_parts(&text, modal.dir_prefilled_path.as_deref())
        else {
            return Vec::new();
        };
        let key = WorkspaceDirectoryQueryKey {
            host_id: host_id.clone(),
            parent: parts.parent,
            query: parts.query,
        };
        if !self.workspace_directory_host_online(&host_id)
            || !self.host_supports_directory_suggestions(&host_id)
        {
            return self.sync_new_workspace_directory_suggestions();
        }
        if modal.dir_query_key.as_ref() != Some(&key) {
            return self.sync_new_workspace_directory_suggestions();
        }
        let generation = self.workspace_directory_seq.wrapping_add(1);
        self.workspace_directory_seq = generation;
        if let Some(Modal::NewWorkspace(modal)) = &mut self.modal {
            modal.dir_generation = generation;
            modal.dir_inflight = Some(WorkspaceDirectoryInFlight {
                key: key.clone(),
                generation,
            });
            modal.dir_last_requested = Some(key.clone());
            modal.dir_loading = true;
            modal.dir_error = None;
            modal.dir_notice = None;
        }
        let params = json!({
            "cwd": key.parent.clone(),
            "query": key.query.clone(),
            "includeFiles": false,
            "includeDirectories": true,
            "limit": WORKSPACE_DIRECTORY_SUGGESTIONS_LIMIT,
        });
        let kind = RequestKind::NewWorkspaceDirectorySuggestions {
            cwd: key.parent,
            query: key.query,
            generation,
        };
        vec![self.issue_host_rpc(&host_id, DIRECTORY_SUGGESTIONS_METHOD, params, kind)]
    }

    pub fn move_new_workspace_directory_selection(&mut self, delta: isize) -> bool {
        let Some(Modal::NewWorkspace(modal)) = &mut self.modal else {
            return false;
        };
        if modal.pending
            || modal.kind != WorkspaceKind::Directory
            || modal.field != WorkspaceField::Path
        {
            return false;
        }
        modal.move_directory_suggestion_selection(delta)
    }

    pub fn move_new_workspace_directory_page(&mut self, forward: bool) -> bool {
        let delta = if forward {
            WORKSPACE_DIRECTORY_PAGE_STEP
        } else {
            -WORKSPACE_DIRECTORY_PAGE_STEP
        };
        self.move_new_workspace_directory_selection(delta)
    }

    pub fn apply_new_workspace_directory_suggestion(&mut self, index: usize) -> Vec<Action> {
        let Some(Modal::NewWorkspace(modal)) = &mut self.modal else {
            return Vec::new();
        };
        if modal.pending
            || modal.kind != WorkspaceKind::Directory
            || modal.field != WorkspaceField::Path
        {
            return Vec::new();
        }
        let Some(entry) = modal.dir_entries.get(index).cloned() else {
            return Vec::new();
        };
        modal.path.set_text(entry.path);
        modal.error = None;
        modal.reset_directory_suggestions();
        self.sync_new_workspace_directory_suggestions()
    }

    pub(crate) fn on_new_workspace_directory_suggestions_result(
        &mut self,
        host_id: &str,
        result: Value,
        context: Option<&PendingRequest>,
    ) {
        let Some(pending) = context else {
            return;
        };
        let RequestKind::NewWorkspaceDirectorySuggestions {
            cwd,
            query,
            generation,
        } = &pending.kind
        else {
            return;
        };
        let host = effective_host_id(host_id);
        if effective_host_id(&pending.host_id) != host {
            return;
        }
        let Some(Modal::NewWorkspace(modal)) = &mut self.modal else {
            return;
        };
        if modal.kind != WorkspaceKind::Directory
            || modal.dir_generation != *generation
            || effective_host_id(&modal.selected_host_id()) != host
        {
            return;
        }
        let path_matches =
            workspace_directory_parts(modal.path.text(), modal.dir_prefilled_path.as_deref())
                .is_some_and(|parts| parts.parent == *cwd && parts.query == *query);
        if !path_matches {
            return;
        }
        let Some(inflight) = &modal.dir_inflight else {
            return;
        };
        if inflight.generation != *generation
            || inflight.key.parent != *cwd
            || inflight.key.query != *query
            || effective_host_id(&inflight.key.host_id) != host
        {
            return;
        }
        modal.dir_inflight = None;
        let parsed = parse_workspace_directory_suggestions(
            &result,
            cwd,
            WORKSPACE_DIRECTORY_SUGGESTIONS_LIMIT,
        );
        modal.dir_loading = false;
        modal.dir_error = parsed.error;
        modal.dir_entries = parsed.entries;
        modal.dir_selected = 0;
        modal.dir_scroll = 0;
        modal.dir_notice = if modal.dir_error.is_none() && modal.dir_entries.is_empty() {
            Some("No matching directories".to_owned())
        } else {
            None
        };
        let visible = modal.effective_directory_visible_rows();
        modal.ensure_directory_selection_visible(visible);
    }

    pub(crate) fn on_new_workspace_directory_suggestions_error(
        &mut self,
        host_id: &str,
        message: &str,
        context: Option<&PendingRequest>,
    ) {
        let Some(pending) = context else {
            return;
        };
        let RequestKind::NewWorkspaceDirectorySuggestions {
            cwd,
            query,
            generation,
        } = &pending.kind
        else {
            return;
        };
        let host = effective_host_id(host_id);
        if effective_host_id(&pending.host_id) != host {
            return;
        }
        let Some(Modal::NewWorkspace(modal)) = &mut self.modal else {
            return;
        };
        if modal.kind != WorkspaceKind::Directory
            || modal.dir_generation != *generation
            || effective_host_id(&modal.selected_host_id()) != host
        {
            return;
        }
        let Some(inflight) = &modal.dir_inflight else {
            return;
        };
        if inflight.generation != *generation
            || inflight.key.parent != *cwd
            || inflight.key.query != *query
            || effective_host_id(&inflight.key.host_id) != host
        {
            return;
        }
        modal.dir_inflight = None;
        modal.dir_loading = false;
        modal.dir_entries.clear();
        modal.dir_selected = 0;
        modal.dir_scroll = 0;
        modal.dir_notice = None;
        modal.dir_error = Some(format!("Directory suggestions unavailable: {message}"));
    }

    pub(crate) fn on_workspace_directory_host_disconnected(&mut self, host_id: &str) {
        let Some(Modal::NewWorkspace(modal)) = &mut self.modal else {
            return;
        };
        if modal.kind != WorkspaceKind::Directory
            || effective_host_id(&modal.selected_host_id()) != effective_host_id(host_id)
        {
            return;
        }
        let label = modal.selected_host_label();
        modal.reset_directory_suggestions();
        modal.dir_notice = Some(format!(
            "主机 {label} 离线，无法获取目录建议，可直接输入路径"
        ));
    }
}

#[cfg(test)]
mod tests;
