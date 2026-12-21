//! Protocol helpers and domain models for read-only Git Changes / Diff viewer.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::client::protocol::TimelineEntry;

pub const CHECKOUT_STATUS_GET_METHOD: &str = "checkout.status.get.request";
pub const CHECKOUT_DIFF_GET_METHOD: &str = "checkout.diff.get.request";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffCompareMode {
    #[default]
    Uncommitted,
    Base,
    All,
}

impl DiffCompareMode {
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::Uncommitted => "uncommitted",
            Self::Base => "base",
            Self::All => "all",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Uncommitted => "Uncommitted",
            Self::Base => "Base",
            Self::All => "All",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Uncommitted => Self::Base,
            Self::Base => Self::All,
            Self::All => Self::Uncommitted,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AheadBehind {
    pub ahead: u64,
    pub behind: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CheckoutStatus {
    pub cwd: String,
    pub is_git: bool,
    pub repo_root: Option<String>,
    pub current_branch: Option<String>,
    pub is_dirty: bool,
    pub base_ref: Option<String>,
    pub ahead_behind: Option<AheadBehind>,
    pub ahead_of_origin: Option<u64>,
    pub behind_of_origin: Option<u64>,
    pub upstream_ref: Option<String>,
    pub has_conflicts: bool,
    pub error: Option<CheckoutError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Add,
    Remove,
    Context,
    Header,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHunk {
    pub old_start: u64,
    pub old_count: u64,
    pub new_start: u64,
    pub new_count: u64,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffFileStatus {
    #[default]
    Ok,
    TooLarge,
    Binary,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedDiffFile {
    pub path: String,
    pub old_path: Option<String>,
    pub is_new: bool,
    pub is_deleted: bool,
    pub additions: u64,
    pub deletions: u64,
    pub hunks: Vec<DiffHunk>,
    pub status: DiffFileStatus,
}

impl ParsedDiffFile {
    pub fn badge(&self) -> &'static str {
        if self.is_new {
            "A"
        } else if self.is_deleted {
            "D"
        } else if self.old_path.as_deref().is_some_and(|old| old != self.path) {
            "R"
        } else {
            "M"
        }
    }

    pub fn display_path(&self) -> String {
        if let Some(old) = self.old_path.as_deref()
            && old != self.path
        {
            format!("{old} → {}", self.path)
        } else {
            self.path.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CheckoutDiffResult {
    pub cwd: String,
    pub files: Vec<ParsedDiffFile>,
    pub error: Option<CheckoutError>,
    pub diff_too_large: bool,
}

impl CheckoutDiffResult {
    pub fn totals(&self) -> (usize, u64, u64) {
        diff_files_totals(&self.files)
    }
}

pub fn diff_files_totals(files: &[ParsedDiffFile]) -> (usize, u64, u64) {
    let mut additions = 0u64;
    let mut deletions = 0u64;
    for f in files {
        additions = additions.saturating_add(f.additions);
        deletions = deletions.saturating_add(f.deletions);
    }
    (files.len(), additions, deletions)
}

pub fn checkout_status_request_params(cwd: &str) -> Value {
    json!({
        "cwd": cwd,
    })
}

pub fn checkout_diff_request_params(
    cwd: &str,
    mode: DiffCompareMode,
    base_ref: Option<&str>,
    ignore_whitespace: bool,
) -> Value {
    let mut compare = serde_json::Map::new();
    compare.insert("mode".to_owned(), Value::String(mode.as_wire().to_owned()));
    if mode != DiffCompareMode::Uncommitted
        && let Some(base) = base_ref.map(str::trim).filter(|s| !s.is_empty())
    {
        compare.insert("baseRef".to_owned(), Value::String(base.to_owned()));
    }
    if ignore_whitespace {
        compare.insert("ignoreWhitespace".to_owned(), Value::Bool(true));
    }
    json!({
        "cwd": cwd,
        "compare": Value::Object(compare),
    })
}

fn str_field(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn non_empty_str_field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn parse_checkout_error(value: &Value) -> Option<CheckoutError> {
    let err = value.get("error")?.as_object()?;
    let code = err
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("UNKNOWN")
        .to_owned();
    let message = err
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    Some(CheckoutError {
        code: code.clone(),
        message: if message.is_empty() { code } else { message },
    })
}

fn parse_ahead_behind(value: Option<&Value>) -> Option<AheadBehind> {
    let obj = value?.as_object()?;
    let ahead = obj.get("ahead").and_then(Value::as_u64).unwrap_or(0);
    let behind = obj.get("behind").and_then(Value::as_u64).unwrap_or(0);
    Some(AheadBehind { ahead, behind })
}

pub fn parse_checkout_status_response(value: &Value) -> CheckoutStatus {
    let payload = value.get("payload").unwrap_or(value);
    let is_git = payload
        .get("isGit")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let has_conflicts = payload
        .get("branchStatus")
        .and_then(|bs| bs.get("hasConflicts"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    CheckoutStatus {
        cwd: str_field(payload, "cwd").unwrap_or_default(),
        is_git,
        repo_root: non_empty_str_field(payload, "repoRoot"),
        current_branch: non_empty_str_field(payload, "currentBranch"),
        is_dirty: payload
            .get("isDirty")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        base_ref: non_empty_str_field(payload, "baseRef"),
        ahead_behind: parse_ahead_behind(payload.get("aheadBehind")),
        ahead_of_origin: payload.get("aheadOfOrigin").and_then(Value::as_u64),
        behind_of_origin: payload.get("behindOfOrigin").and_then(Value::as_u64),
        upstream_ref: non_empty_str_field(payload, "upstreamRef"),
        has_conflicts,
        error: parse_checkout_error(payload),
    }
}

fn parse_diff_line(value: &Value) -> Option<DiffLine> {
    let kind = match value.get("type").and_then(Value::as_str)? {
        "add" => DiffLineKind::Add,
        "remove" => DiffLineKind::Remove,
        "context" => DiffLineKind::Context,
        "header" => DiffLineKind::Header,
        _ => return None,
    };
    let content = value
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    Some(DiffLine { kind, content })
}

fn parse_diff_hunk(value: &Value) -> Option<DiffHunk> {
    let obj = value.as_object()?;
    let old_start = obj.get("oldStart").and_then(Value::as_u64).unwrap_or(0);
    let old_count = obj.get("oldCount").and_then(Value::as_u64).unwrap_or(0);
    let new_start = obj.get("newStart").and_then(Value::as_u64).unwrap_or(0);
    let new_count = obj.get("newCount").and_then(Value::as_u64).unwrap_or(0);
    let lines = obj
        .get("lines")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(parse_diff_line).collect())
        .unwrap_or_default();
    Some(DiffHunk {
        old_start,
        old_count,
        new_start,
        new_count,
        lines,
    })
}

fn parse_diff_file(value: &Value) -> Option<ParsedDiffFile> {
    let path = non_empty_str_field(value, "path")?;
    let old_path = non_empty_str_field(value, "oldPath");
    let is_new = value.get("isNew").and_then(Value::as_bool).unwrap_or(false);
    let is_deleted = value
        .get("isDeleted")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let additions = value.get("additions").and_then(Value::as_u64).unwrap_or(0);
    let deletions = value.get("deletions").and_then(Value::as_u64).unwrap_or(0);
    let status = match value.get("status").and_then(Value::as_str) {
        Some("too_large") => DiffFileStatus::TooLarge,
        Some("binary") => DiffFileStatus::Binary,
        _ => DiffFileStatus::Ok,
    };
    let hunks = value
        .get("hunks")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(parse_diff_hunk).collect())
        .unwrap_or_default();
    Some(ParsedDiffFile {
        path,
        old_path,
        is_new,
        is_deleted,
        additions,
        deletions,
        hunks,
        status,
    })
}

pub fn parse_checkout_diff_response(value: &Value) -> CheckoutDiffResult {
    let payload = value.get("payload").unwrap_or(value);
    let files = payload
        .get("files")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(parse_diff_file).collect())
        .unwrap_or_default();
    let diff_too_large = payload
        .get("diffTooLarge")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    CheckoutDiffResult {
        cwd: str_field(payload, "cwd").unwrap_or_default(),
        files,
        error: parse_checkout_error(payload),
        diff_too_large,
    }
}

/// Extract a deduplicated list of file paths modified by tool calls in the latest
/// turn (after the most recent `user_message`) for a lightweight turn-changes summary.
pub fn extract_latest_turn_changed_files(entries: &[TimelineEntry], cwd: &str) -> Vec<String> {
    let start_idx = entries
        .iter()
        .rposition(|entry| entry.item_type() == "user_message")
        .map_or(0, |idx| idx + 1);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let cwd_prefix = cwd.trim_end_matches('/');

    for entry in &entries[start_idx..] {
        if entry.item_type() != "tool_call" {
            continue;
        }
        let name = entry
            .item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_file_edit_tool = matches!(
            name.as_str(),
            "edit"
                | "write"
                | "multiedit"
                | "notebookedit"
                | "edit_file"
                | "write_file"
                | "write_to_file"
                | "replace_file_content"
                | "multi_replace_file_content"
                | "apply_patch"
                | "create_file"
                | "str_replace_editor"
        );
        if !is_file_edit_tool {
            continue;
        }
        let detail = entry
            .item
            .get("detail")
            .or_else(|| entry.item.get("input"))
            .or_else(|| entry.item.get("arguments"));
        let Some(detail) = detail else {
            continue;
        };
        let candidate = detail
            .get("file_path")
            .or_else(|| detail.get("filePath"))
            .or_else(|| detail.get("path"))
            .or_else(|| detail.get("TargetFile"))
            .or_else(|| detail.get("Path"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(raw_path) = candidate {
            let rel = if !cwd_prefix.is_empty()
                && let Some(stripped) = raw_path
                    .strip_prefix(cwd_prefix)
                    .and_then(|rest| rest.strip_prefix('/'))
            {
                stripped.to_owned()
            } else {
                raw_path.to_owned()
            };
            if seen.insert(rel.clone()) {
                out.push(rel);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkout_diff_request_params_omit_base_ref_for_uncommitted() {
        let params = checkout_diff_request_params(
            "/repo",
            DiffCompareMode::Uncommitted,
            Some("main"),
            false,
        );
        assert_eq!(params["cwd"], "/repo");
        assert_eq!(params["compare"]["mode"], "uncommitted");
        assert!(params["compare"].get("baseRef").is_none());
        assert!(params["compare"].get("ignoreWhitespace").is_none());

        let base_params =
            checkout_diff_request_params("/repo", DiffCompareMode::Base, Some(" main "), true);
        assert_eq!(base_params["compare"]["mode"], "base");
        assert_eq!(base_params["compare"]["baseRef"], "main");
        assert_eq!(base_params["compare"]["ignoreWhitespace"], true);
    }

    #[test]
    fn parse_checkout_status_handles_git_and_non_git_payloads() {
        let git_status = parse_checkout_status_response(&json!({
            "cwd": "/repo",
            "isGit": true,
            "repoRoot": "/repo",
            "currentBranch": "feat/t5-git-diff",
            "isDirty": true,
            "baseRef": "master",
            "aheadBehind": { "ahead": 3, "behind": 1 },
            "aheadOfOrigin": 2,
            "behindOfOrigin": 0,
            "upstreamRef": "refs/remotes/origin/feat/t5-git-diff",
            "branchStatus": { "hasConflicts": false },
            "error": null
        }));
        assert!(git_status.is_git);
        assert_eq!(git_status.current_branch.as_deref(), Some("feat/t5-git-diff"));
        assert!(git_status.is_dirty);
        assert_eq!(git_status.base_ref.as_deref(), Some("master"));
        assert_eq!(
            git_status.ahead_behind,
            Some(AheadBehind { ahead: 3, behind: 1 })
        );
        assert_eq!(git_status.ahead_of_origin, Some(2));
        assert!(!git_status.has_conflicts);
        assert!(git_status.error.is_none());

        let non_git = parse_checkout_status_response(&json!({
            "payload": {
                "cwd": "/tmp/plain",
                "isGit": false,
                "error": { "code": "NOT_GIT_REPO", "message": "Not a git repository" }
            }
        }));
        assert!(!non_git.is_git);
        assert_eq!(
            non_git.error.as_ref().map(|e| e.code.as_str()),
            Some("NOT_GIT_REPO")
        );
    }

    #[test]
    fn parse_checkout_diff_parses_files_hunks_and_statuses() {
        let result = parse_checkout_diff_response(&json!({
            "cwd": "/repo",
            "diffTooLarge": false,
            "error": null,
            "files": [
                {
                    "path": "src/main.rs",
                    "oldPath": "src/old.rs",
                    "isNew": false,
                    "isDeleted": false,
                    "additions": 2,
                    "deletions": 1,
                    "status": "ok",
                    "hunks": [
                        {
                            "oldStart": 10,
                            "oldCount": 2,
                            "newStart": 10,
                            "newCount": 3,
                            "lines": [
                                { "type": "header", "content": "@@ -10,2 +10,3 @@ fn main()" },
                                { "type": "context", "content": "    let a = 1;" },
                                { "type": "remove", "content": "    let b = 2;" },
                                { "type": "add", "content": "    let b = 3;" },
                                { "type": "add", "content": "    let c = 4;" }
                            ]
                        }
                    ]
                },
                {
                    "path": "assets/logo.png",
                    "isNew": true,
                    "isDeleted": false,
                    "additions": 0,
                    "deletions": 0,
                    "status": "binary",
                    "hunks": []
                }
            ]
        }));
        assert_eq!(result.files.len(), 2);
        assert_eq!(result.totals(), (2, 2, 1));
        assert_eq!(result.files[0].badge(), "R");
        assert_eq!(result.files[0].display_path(), "src/old.rs → src/main.rs");
        assert_eq!(result.files[0].hunks[0].lines.len(), 5);
        assert_eq!(result.files[1].badge(), "A");
        assert_eq!(result.files[1].status, DiffFileStatus::Binary);
    }

    #[test]
    fn extract_latest_turn_changed_files_dedupes_and_strips_cwd() {
        let entries = vec![
            TimelineEntry {
                seq_start: 1,
                seq_end: 1,
                timestamp: String::new(),
                provider: String::new(),
                turn_id: None,
                item: json!({ "type": "tool_call", "name": "edit_file", "detail": { "path": "/repo/old.rs" } }),
            },
            TimelineEntry {
                seq_start: 2,
                seq_end: 2,
                timestamp: String::new(),
                provider: String::new(),
                turn_id: None,
                item: json!({ "type": "user_message", "text": "fix it" }),
            },
            TimelineEntry {
                seq_start: 3,
                seq_end: 3,
                timestamp: String::new(),
                provider: String::new(),
                turn_id: None,
                item: json!({ "type": "tool_call", "name": "Edit", "detail": { "file_path": "/repo/src/a.rs" } }),
            },
            TimelineEntry {
                seq_start: 4,
                seq_end: 4,
                timestamp: String::new(),
                provider: String::new(),
                turn_id: None,
                item: json!({ "type": "tool_call", "name": "Edit", "detail": { "file_path": "/repo/src/a.rs" } }),
            },
            TimelineEntry {
                seq_start: 5,
                seq_end: 5,
                timestamp: String::new(),
                provider: String::new(),
                turn_id: None,
                item: json!({ "type": "tool_call", "name": "write_file", "detail": { "path": "src/b.rs" } }),
            },
        ];
        let files = extract_latest_turn_changed_files(&entries, "/repo");
        assert_eq!(files, vec!["src/a.rs".to_owned(), "src/b.rs".to_owned()]);
    }
}
