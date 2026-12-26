//! Protocol helpers and domain models for read-only File Preview Tabs.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{Value, json};

pub const FS_EXPLORER_METHOD: &str = "fs.explorer.request";
pub const FS_FILE_SUBSCRIBE_METHOD: &str = "fs.file.subscribe.request";
pub const FS_FILE_UNSUBSCRIBE_METHOD: &str = "fs.file.unsubscribe.request";
pub const FS_FILE_UPDATE_EVENT: &str = "fs.file.update";

/// Maximum file bytes requested from daemon for inline preview (512 KiB).
pub const DEFAULT_MAX_FILE_BYTES: u64 = 512 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Text,
    Image,
    Binary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileEncoding {
    Utf8,
    Base64,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileExplorerFile {
    pub path: String,
    pub kind: FileKind,
    pub encoding: FileEncoding,
    pub content: Option<String>,
    pub mime_type: Option<String>,
    pub size: u64,
    pub modified_at: String,
    pub revision: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileExplorerResult {
    pub cwd: String,
    pub path: String,
    pub file: Option<FileExplorerFile>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileVersion {
    Ready {
        cwd: String,
        path: String,
        size: u64,
        modified_at: String,
        revision: Option<String>,
    },
    Missing {
        cwd: String,
        path: String,
    },
    Error {
        cwd: String,
        path: String,
        error: String,
    },
}

impl FileVersion {
    pub fn cwd(&self) -> &str {
        match self {
            Self::Ready { cwd, .. } | Self::Missing { cwd, .. } | Self::Error { cwd, .. } => cwd,
        }
    }

    pub fn path(&self) -> &str {
        match self {
            Self::Ready { path, .. } | Self::Missing { path, .. } | Self::Error { path, .. } => {
                path
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSubscribeResult {
    pub subscription_id: String,
    pub initial: Option<FileVersion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileUpdateEvent {
    pub subscription_id: String,
    pub version: FileVersion,
}

pub fn explorer_file_request_params(cwd: &str, path: &str) -> Value {
    json!({
        "cwd": cwd,
        "path": path,
        "mode": "file",
        "maxBytes": DEFAULT_MAX_FILE_BYTES,
    })
}

pub fn file_subscribe_request_params(cwd: &str, path: &str) -> Value {
    json!({
        "cwd": cwd,
        "path": path,
    })
}

pub fn file_unsubscribe_request_params(subscription_id: &str) -> Value {
    json!({
        "subscriptionId": subscription_id,
    })
}

fn str_field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn non_empty_str_field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub fn parse_file_explorer_response(value: &Value) -> FileExplorerResult {
    let payload = value.get("payload").unwrap_or(value);
    let cwd = str_field(payload, "cwd").unwrap_or_default();
    let path = str_field(payload, "path").unwrap_or_default();
    let error = non_empty_str_field(payload, "error");
    let file = payload
        .get("file")
        .filter(|f| f.is_object())
        .map(|f| {
            let kind = match f.get("kind").and_then(Value::as_str).unwrap_or("binary") {
                "text" => FileKind::Text,
                "image" => FileKind::Image,
                _ => FileKind::Binary,
            };
            let encoding = match f.get("encoding").and_then(Value::as_str).unwrap_or("none") {
                "utf-8" => FileEncoding::Utf8,
                "base64" => FileEncoding::Base64,
                _ => FileEncoding::None,
            };
            FileExplorerFile {
                path: str_field(f, "path").unwrap_or_else(|| path.clone()),
                kind,
                encoding,
                content: str_field(f, "content"),
                mime_type: non_empty_str_field(f, "mimeType"),
                size: f.get("size").and_then(Value::as_u64).unwrap_or(0),
                modified_at: str_field(f, "modifiedAt").unwrap_or_default(),
                revision: non_empty_str_field(f, "revision"),
            }
        });
    FileExplorerResult {
        cwd,
        path,
        file,
        error,
    }
}

pub fn parse_file_version(value: &Value) -> Option<FileVersion> {
    let status = value.get("status").and_then(Value::as_str)?;
    let cwd = str_field(value, "cwd").unwrap_or_default();
    let path = str_field(value, "path").unwrap_or_default();
    match status {
        "ready" => Some(FileVersion::Ready {
            cwd,
            path,
            size: value.get("size").and_then(Value::as_u64).unwrap_or(0),
            modified_at: str_field(value, "modifiedAt").unwrap_or_default(),
            revision: non_empty_str_field(value, "revision"),
        }),
        "missing" => Some(FileVersion::Missing { cwd, path }),
        "error" => Some(FileVersion::Error {
            cwd,
            path,
            error: non_empty_str_field(value, "error")
                .unwrap_or_else(|| "文件读取出错".to_owned()),
        }),
        _ => None,
    }
}

pub fn parse_file_subscribe_response(value: &Value) -> Option<FileSubscribeResult> {
    let payload = value.get("payload").unwrap_or(value);
    let subscription_id = non_empty_str_field(payload, "subscriptionId")?;
    let initial = payload.get("initial").and_then(parse_file_version);
    Some(FileSubscribeResult {
        subscription_id,
        initial,
    })
}

pub fn parse_file_update_event(value: &Value) -> Option<FileUpdateEvent> {
    let payload = value.get("payload").unwrap_or(value);
    let subscription_id = non_empty_str_field(payload, "subscriptionId")?;
    let version = payload.get("version").and_then(parse_file_version)?;
    Some(FileUpdateEvent {
        subscription_id,
        version,
    })
}

/// Whether the given relative path should default to rendered Markdown view.
pub fn is_markdown_path(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    matches!(ext.as_deref(), Some("md" | "markdown" | "mdx"))
}

/// Normalize a relative file path: trim whitespace, unify separators, drop
/// leading `/` and `.` segments, and resolve `.`/`..` without escaping the root.
pub fn normalize_rel_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let replaced = trimmed.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for part in replaced.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else {
                    parts.push("..");
                }
            }
            component => parts.push(component),
        }
    }
    parts.join("/")
}

/// Normalize an absolute path lexically: collapse duplicate separators and
/// `.`, resolve `..` without climbing above `/`. Preserves the leading `/`.
pub fn normalize_absolute_path(path: &str) -> String {
    let replaced = path.trim().replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for part in replaced.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            segment => parts.push(segment),
        }
    }
    format!("/{}", parts.join("/"))
}

/// Normalize a `~/...` path lexically without escaping the user home. Returns
/// the normalized logical `~/...` path, or an error when it escapes `~` or has
/// no remaining file component.
pub fn normalize_home_path(path: &str) -> Result<String, String> {
    let replaced = path.trim().replace('\\', "/");
    let Some(rest) = replaced.strip_prefix("~/") else {
        return Err("不是 ~ 相对路径".to_owned());
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err("文件路径超出用户主目录".to_owned());
                }
            }
            segment => parts.push(segment),
        }
    }
    if parts.is_empty() {
        return Err("目标不是文件".to_owned());
    }
    Ok(format!("~/{}", parts.join("/")))
}

/// Normalize a logical file-tab path: workspace-relative paths keep the
/// legacy `normalize_rel_path` form, while `~/...` and absolute `/...` paths
/// keep their root so external paths remain distinct and display naturally.
pub fn normalize_tab_path(path: &str) -> String {
    let trimmed = path.trim().replace('\\', "/");
    if let Some(rest) = trimmed.strip_prefix("~/") {
        match normalize_home_path(&trimmed) {
            Ok(normalized) => normalized,
            Err(_) => {
                let mut parts: Vec<&str> = Vec::new();
                for part in rest.split('/') {
                    match part {
                        "" | "." => {}
                        ".." => {
                            parts.pop();
                        }
                        segment => parts.push(segment),
                    }
                }
                format!("~/{}", parts.join("/"))
            }
        }
    } else if trimmed.starts_with('/') {
        normalize_absolute_path(&trimmed)
    } else {
        normalize_rel_path(&trimmed)
    }
}

/// Human-readable file size string.
pub fn format_file_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / KIB)
    } else {
        format!("{:.2} MiB", bytes as f64 / MIB)
    }
}

/// Compute disambiguated tab titles for a set of `(tab_id, rel_path)` pairs
/// within the same workspace. Unique basenames keep just the filename;
/// colliding basenames prepend parent directory segments until distinct.
pub fn disambiguate_file_titles<'a>(
    items: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> HashMap<String, String> {
    let entries: Vec<(&str, Vec<&str>)> = items
        .into_iter()
        .map(|(id, path)| {
            let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
            (id, parts)
        })
        .collect();

    let mut depths: Vec<usize> = vec![1; entries.len()];
    loop {
        let mut counts: HashMap<String, usize> = HashMap::new();
        let labels: Vec<String> = entries
            .iter()
            .zip(&depths)
            .map(|((_, parts), &depth)| suffix_label(parts, depth))
            .collect();
        for label in &labels {
            *counts.entry(label.clone()).or_insert(0) += 1;
        }
        let mut changed = false;
        for (idx, label) in labels.iter().enumerate() {
            if counts.get(label).copied().unwrap_or(0) > 1 && depths[idx] < entries[idx].1.len() {
                depths[idx] += 1;
                changed = true;
            }
        }
        if !changed {
            return entries
                .into_iter()
                .zip(labels)
                .map(|((id, _), label)| (id.to_owned(), label))
                .collect();
        }
    }
}

fn suffix_label(parts: &[&str], depth: usize) -> String {
    if parts.is_empty() {
        return String::new();
    }
    let take = depth.min(parts.len());
    parts[parts.len() - take..].join("/")
}

static CONFIGURED_EXTERNAL_EDITOR: std::sync::RwLock<String> =
    std::sync::RwLock::new(String::new());

/// Update the process-wide external editor override read by the editor launcher.
pub fn set_configured_external_editor(value: &str) {
    let mut guard = CONFIGURED_EXTERNAL_EDITOR
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.as_str() != value {
        *guard = value.to_owned();
    }
}

fn configured_external_editor() -> String {
    CONFIGURED_EXTERNAL_EDITOR
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// Parse a configured editor command line into `(program, args)`.
pub fn parse_external_editor_command(raw: &str) -> Option<(String, Vec<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parts = split_command_words(trimmed);
    if parts.is_empty() {
        return None;
    }
    let program = parts.remove(0);
    Some((program, parts))
}

/// Resolve an external editor: an explicit configured command wins, otherwise
/// fall back to `$VISUAL` -> `$EDITOR` -> `nvim` -> `vim` -> `vi`.
pub fn resolve_external_editor<F, P>(
    configured: &str,
    env_var: F,
    binary_exists: P,
) -> Option<(String, Vec<String>)>
where
    F: Fn(&str) -> Option<String>,
    P: Fn(&str) -> bool,
{
    if !configured.trim().is_empty()
        && let Some(parsed) = parse_external_editor_command(configured)
    {
        return Some(parsed);
    }
    for key in ["VISUAL", "EDITOR"] {
        if let Some(raw) = env_var(key)
            && let Some(parsed) = parse_external_editor_command(&raw)
        {
            return Some(parsed);
        }
    }
    for candidate in ["nvim", "vim", "vi"] {
        if binary_exists(candidate) {
            return Some((candidate.to_owned(), Vec::new()));
        }
    }
    None
}

/// Resolve the external editor command using the settings override plus
/// environment variables and fallbacks: `settings` -> `$VISUAL` -> `$EDITOR`
/// -> `nvim` -> `vim` -> `vi`.
pub fn resolve_editor_command<F, P>(env_var: F, binary_exists: P) -> Option<(String, Vec<String>)>
where
    F: Fn(&str) -> Option<String>,
    P: Fn(&str) -> bool,
{
    resolve_external_editor(&configured_external_editor(), env_var, binary_exists)
}

/// Human-readable command preview for the Settings external-editor row.
pub fn external_editor_preview(configured: &str) -> String {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        return match parse_external_editor_command(trimmed) {
            Some((program, args)) => {
                format!("当前生效: {}（来自设置）", format_editor_command(&program, &args))
            }
            None => "当前生效: 无法解析设置中的编辑器命令".to_owned(),
        };
    }
    match resolve_external_editor(
        "",
        |key| std::env::var(key).ok(),
        binary_exists_on_path,
    ) {
        Some((program, args)) => format!(
            "当前生效: {}（自动检测）",
            format_editor_command(&program, &args)
        ),
        None => "当前生效: 未找到可用编辑器（请安装 nvim/vim/vi 或设置 $VISUAL/$EDITOR）"
            .to_owned(),
    }
}

fn format_editor_command(program: &str, args: &[String]) -> String {
    if args.is_empty() {
        return program.to_owned();
    }
    let mut out = program.to_owned();
    for arg in args {
        out.push(' ');
        out.push_str(arg);
    }
    out
}

/// Build arguments for launching an external editor on `file_path`, optionally
/// passing `+<line>` for editors known to support it.
pub fn build_editor_args(
    program: &str,
    base_args: &[String],
    file_path: &Path,
    line: Option<usize>,
) -> Vec<String> {
    let mut args = base_args.to_vec();
    if let Some(line_num) = line.filter(|&n| n > 1)
        && editor_supports_plus_line(program)
    {
        args.push(format!("+{line_num}"));
    }
    let file_arg = file_path.to_string_lossy().into_owned();
    // Guard against option injection when opening relative filenames beginning with `-`.
    if file_arg.starts_with('-') && editor_supports_option_terminator(program) {
        args.push("--".to_owned());
    }
    args.push(file_arg);
    args
}

fn editor_supports_option_terminator(program: &str) -> bool {
    let bin = Path::new(program)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(program);
    matches!(
        bin,
        "vi" | "vim"
            | "nvim"
            | "nano"
            | "emacs"
            | "emacsclient"
            | "hx"
            | "helix"
            | "kak"
            | "less"
            | "code"
            | "codium"
            | "subl"
            | "zed"
    )
}

fn editor_supports_plus_line(program: &str) -> bool {
    let bin = Path::new(program)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(program);
    matches!(
        bin,
        "vi" | "vim" | "nvim" | "nano" | "emacs" | "emacsclient" | "hx" | "helix" | "kak" | "less"
    )
}

fn split_command_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else if ch == '\\' && q == '"' {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            } else {
                current.push(ch);
            }
        } else {
            match ch {
                '\'' | '"' => quote = Some(ch),
                c if c.is_whitespace() => {
                    if !current.is_empty() {
                        words.push(std::mem::take(&mut current));
                    }
                }
                '\\' => {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                _ => current.push(ch),
            }
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// Check if an executable exists on PATH (or is an absolute/relative path to an existing file).
pub fn binary_exists_on_path(program: &str) -> bool {
    let path = Path::new(program);
    if path.components().count() > 1 {
        return path.is_file();
    }
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| dir.join(program).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_text_binary_and_error_responses() {
        let text_resp = json!({
            "cwd": "/repo",
            "path": "src/main.rs",
            "mode": "file",
            "directory": null,
            "file": {
                "path": "src/main.rs",
                "kind": "text",
                "encoding": "utf-8",
                "content": "fn main() {}\n",
                "mimeType": "text/rust",
                "size": 13,
                "modifiedAt": "2026-12-21T00:00:00Z",
                "revision": "rev-1"
            },
            "error": null
        });
        let parsed = parse_file_explorer_response(&text_resp);
        assert!(parsed.error.is_none());
        let file = parsed.file.expect("file");
        assert_eq!(file.kind, FileKind::Text);
        assert_eq!(file.encoding, FileEncoding::Utf8);
        assert_eq!(file.content.as_deref(), Some("fn main() {}\n"));
        assert_eq!(file.revision.as_deref(), Some("rev-1"));

        let binary_resp = json!({
            "payload": {
                "cwd": "/repo",
                "path": "assets/logo.bin",
                "mode": "file",
                "directory": null,
                "file": {
                    "path": "assets/logo.bin",
                    "kind": "binary",
                    "encoding": "none",
                    "mimeType": "application/octet-stream",
                    "size": 4096,
                    "modifiedAt": "2026-12-21T00:00:00Z"
                },
                "error": null
            }
        });
        let parsed = parse_file_explorer_response(&binary_resp);
        let file = parsed.file.expect("binary file");
        assert_eq!(file.kind, FileKind::Binary);
        assert_eq!(file.encoding, FileEncoding::None);
        assert_eq!(file.mime_type.as_deref(), Some("application/octet-stream"));
        assert_eq!(file.size, 4096);

        let err_resp = json!({
            "cwd": "/repo",
            "path": "big.log",
            "mode": "file",
            "directory": null,
            "file": null,
            "error": "File exceeds maxBytes limit (524288)"
        });
        let parsed = parse_file_explorer_response(&err_resp);
        assert!(parsed.file.is_none());
        assert_eq!(
            parsed.error.as_deref(),
            Some("File exceeds maxBytes limit (524288)")
        );
    }

    #[test]
    fn disambiguate_file_titles_adds_parent_segments_only_on_collision() {
        let map = disambiguate_file_titles([
            ("t1", "src/ui/mod.rs"),
            ("t2", "src/state/mod.rs"),
            ("t3", "Cargo.toml"),
        ]);
        assert_eq!(map.get("t1").map(String::as_str), Some("ui/mod.rs"));
        assert_eq!(map.get("t2").map(String::as_str), Some("state/mod.rs"));
        assert_eq!(map.get("t3").map(String::as_str), Some("Cargo.toml"));
    }

    #[test]
    fn resolve_editor_prefers_visual_then_editor_then_fallbacks() {
        let env = |k: &str| match k {
            "VISUAL" => Some("nvim -u NONE".to_owned()),
            "EDITOR" => Some("vim".to_owned()),
            _ => None,
        };
        let (prog, args) = resolve_external_editor("", env, |_| false).unwrap();
        assert_eq!(prog, "nvim");
        assert_eq!(args, vec!["-u", "NONE"]);

        let env_only_editor = |k: &str| match k {
            "EDITOR" => Some("code --wait".to_owned()),
            _ => None,
        };
        let (prog, args) = resolve_external_editor("", env_only_editor, |_| false).unwrap();
        assert_eq!(prog, "code");
        assert_eq!(args, vec!["--wait"]);

        let (prog, args) =
            resolve_external_editor("", |_| None, |bin| bin == "vim" || bin == "vi").unwrap();
        assert_eq!(prog, "vim");
        assert!(args.is_empty());
    }

    #[test]
    fn configured_external_editor_wins_and_splits_arguments() {
        let env = |k: &str| match k {
            "VISUAL" => Some("code --wait".to_owned()),
            "EDITOR" => Some("vim".to_owned()),
            _ => None,
        };
        let (prog, args) = resolve_external_editor("nvim -u NONE --cmd 'set nu'", env, |_| true)
            .expect("configured editor");
        assert_eq!(prog, "nvim");
        assert_eq!(args, vec!["-u", "NONE", "--cmd", "set nu"]);

        // Blank configured value falls back to VISUAL -> EDITOR -> binaries.
        let (prog, args) = resolve_external_editor("   ", env, |_| false).unwrap();
        assert_eq!(prog, "code");
        assert_eq!(args, vec!["--wait"]);
        assert_eq!(
            resolve_external_editor("  ", |_| None, |_| false),
            None
        );
        assert_eq!(
            parse_external_editor_command("  "),
            None
        );
    }

    #[test]
    fn external_editor_preview_reports_configured_and_auto_detected_commands() {
        assert_eq!(
            external_editor_preview("nvim -u NONE"),
            "当前生效: nvim -u NONE（来自设置）"
        );
        let auto = external_editor_preview("");
        assert!(auto.starts_with("当前生效:"), "{auto}");
    }

    #[test]
    fn build_editor_args_adds_plus_line_for_supported_editors() {
        let args = build_editor_args("nvim", &[], Path::new("/repo/a.rs"), Some(42));
        assert_eq!(args, vec!["+42", "/repo/a.rs"]);

        let args = build_editor_args("code", &["--wait".to_owned()], Path::new("/repo/a.rs"), Some(42));
        assert_eq!(args, vec!["--wait", "/repo/a.rs"]);

        let args = build_editor_args("nvim", &[], Path::new("-dangerous.rs"), Some(3));
        assert_eq!(args, vec!["+3", "--", "-dangerous.rs"]);

        let args = build_editor_args("code", &["--wait".to_owned()], Path::new("--flag.rs"), None);
        assert_eq!(args, vec!["--wait", "--", "--flag.rs"]);
    }

    #[test]
    fn normalize_rel_path_handles_boundaries_and_traversal() {
        assert_eq!(normalize_rel_path(""), "");
        assert_eq!(normalize_rel_path("."), "");
        assert_eq!(normalize_rel_path("././"), "");
        assert_eq!(normalize_rel_path(" /src//ui/./mod.rs/ "), "src/ui/mod.rs");
        assert_eq!(normalize_rel_path("src\\state\\mod.rs"), "src/state/mod.rs");
        assert_eq!(normalize_rel_path("a/../b.rs"), "b.rs");
        assert_eq!(normalize_rel_path("a/../../b.rs"), "../b.rs");
    }

    #[test]
    fn logical_path_normalization_preserves_external_roots() {
        assert_eq!(normalize_absolute_path("/a//b/./c/../d.rs"), "/a/b/d.rs");
        assert_eq!(normalize_absolute_path("/../a.rs"), "/a.rs");
        assert_eq!(normalize_absolute_path("/"), "/");
        assert_eq!(
            normalize_home_path("~/Dropbox/./my_agents/../doc/a.md").unwrap(),
            "~/Dropbox/doc/a.md"
        );
        assert!(normalize_home_path("~/../outside.md").is_err());
        assert!(normalize_home_path("~/").is_err());
        assert_eq!(normalize_tab_path("src/../src/lib.rs"), "src/lib.rs");
        assert_eq!(
            normalize_tab_path("~/Dropbox/../Dropbox/a.md"),
            "~/Dropbox/a.md"
        );
        assert_eq!(
            normalize_tab_path("/home/user/../user/a.md"),
            "/home/user/a.md"
        );
    }
}
