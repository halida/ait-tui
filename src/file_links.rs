//! Detection and resolution of file links shown in conversation text.
//!
//! Timeline and Bot Chat render Markdown through `tui-markdown`, which turns
//! links into plain styled text (`label (destination)`) and keeps inline-code
//! paths as text. This module scans rendered line text for plausible local
//! file paths (relative, absolute, `file://` URLs, with optional `:line`,
//! `:line:column`, `:line-end` or `#Lline` suffixes) so the UI can make them
//! clickable and open a File Tab.

use unicode_width::UnicodeWidthChar;
use url::Url;

use crate::file_tab::{normalize_absolute_path, normalize_home_path};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLinkTarget {
    pub path: String,
    pub line: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedFileLink {
    /// Display column (0-based) where the link token starts in the line.
    pub start_col: usize,
    /// Display width of the link token.
    pub width: usize,
    pub target: FileLinkTarget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedFileLink {
    /// Logical path used as the File Tab identity and display text:
    /// workspace-relative, `~/...`, or absolute `/...`.
    pub rel_path: String,
    /// Scope `cwd` passed to the target daemon (`fs.explorer.request` /
    /// `fs.file.subscribe.request`).
    pub request_cwd: String,
    /// Path relative to `request_cwd` passed to the target daemon.
    pub request_path: String,
    pub line: Option<usize>,
}

const ALLOWED_EXTENSIONS: &[&str] = &[
    "astro", "bash", "c", "cc", "cfg", "cjs", "clj", "conf", "cpp", "cs", "css", "csv", "cts",
    "cxx", "dart", "desktop", "env", "erl", "ex", "exs", "fish", "go", "gql", "gradle",
    "graphql", "h", "hpp", "hs", "htm", "html", "ini", "java", "jpeg", "jpg", "js", "json",
    "jsonc", "jsx", "kt", "kts", "less", "lock", "log", "lua", "md", "mdx", "mjs", "ml", "mts",
    "nix", "pdf", "php", "png", "proto", "py", "r", "rb", "rs", "sass", "scala", "scss", "service",
    "sh", "sql", "svg", "svelte", "swift", "toml", "ts", "tsv", "tsx", "txt", "v", "vue", "webp",
    "xml", "yaml", "yml", "zig", "zsh", "gif",
];

const KNOWN_FILENAMES: &[&str] = &[
    "makefile",
    "dockerfile",
    "containerfile",
    "justfile",
    "license",
    "readme",
    "changelog",
    "gemfile",
    "rakefile",
    "jenkinsfile",
];

fn char_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(0)
}

fn is_token_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
        || matches!(
            ch,
            '/' | '.' | '_' | '-' | '~' | ':' | '@' | '#' | '+' | '%' | '\\'
        )
}

fn is_domain_like_segment(segment: &str) -> bool {
    let mut parts = segment.split('.');
    let first = parts.next().unwrap_or_default();
    if first.is_empty() || parts.clone().next().is_none() {
        return false;
    }
    segment
        .split('.')
        .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

fn is_plausible_file_name(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if KNOWN_FILENAMES.contains(&lower.as_str()) {
        return true;
    }
    if name.starts_with('.') && name.len() > 1 {
        return true;
    }
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    if ext.is_empty() {
        return false;
    }
    let ext_lower = ext.to_ascii_lowercase();
    ALLOWED_EXTENSIONS.contains(&ext_lower.as_str())
}

fn is_plausible_path(path: &str) -> bool {
    if path.is_empty() || path.ends_with('/') {
        return false;
    }
    if path.starts_with("//") || path == "/" {
        return false;
    }
    if path.starts_with('/') {
        return path.len() > 1;
    }
    if path.starts_with("~/") {
        return path.len() > 2 && is_plausible_file_name(path.rsplit('/').next().unwrap_or(""));
    }
    if path.starts_with("./") || path.starts_with("../") {
        let last = path.rsplit('/').next().unwrap_or("");
        return !last.is_empty() && last != "." && last != "..";
    }
    let segments: Vec<&str> = path.split('/').filter(|segment| !segment.is_empty()).collect();
    let Some(last) = segments.last() else {
        return false;
    };
    if segments.len() == 1 {
        return is_plausible_file_name(last);
    }
    let first = segments[0];
    !is_domain_like_segment(first) && is_plausible_file_name(last)
}

/// Parses the first line number from a `#L12`, `#L12-L20` or `#L12-20`
/// fragment.
fn parse_fragment_line(fragment: &str) -> Option<usize> {
    let fragment = fragment.trim();
    let rest = fragment
        .strip_prefix('L')
        .or_else(|| fragment.strip_prefix('l'))?;
    let first = rest.split('-').next()?;
    if first.is_empty() || !first.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    first.parse::<usize>().ok().filter(|line| *line > 0)
}

fn parse_range_first(value: &str) -> Option<usize> {
    let first = value.split('-').next()?;
    if first.is_empty() || !first.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    first.parse::<usize>().ok().filter(|line| *line > 0)
}

fn is_digit_range(value: &str) -> bool {
    let mut parts = value.split('-');
    let first = parts.next().unwrap_or_default();
    if first.is_empty() || !first.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(second) => {
            !second.is_empty()
                && second.chars().all(|c| c.is_ascii_digit())
                && parts.next().is_none()
        }
    }
}

/// Splits a trailing VSCode-style line marker (`:12`, `:12:5`, `:12-20`,
/// `:12:5-20`) from a local path. Returns `(path, line)`.
fn split_line_suffix(value: &str) -> (&str, Option<usize>) {
    let Some(idx) = value.rfind(':') else {
        return (value, None);
    };
    let suffix = &value[idx + 1..];
    if !is_digit_range(suffix) {
        return (value, None);
    }
    let base = &value[..idx];
    let first_in_suffix = parse_range_first(suffix);
    // `path:line:column` or `path:line:colRange`: the base ends with the line.
    if let Some(prev_colon) = base.rfind(':') {
        let prev = &base[prev_colon + 1..];
        if !prev.is_empty() && prev.chars().all(|c| c.is_ascii_digit()) {
            let line = prev.parse::<usize>().ok().filter(|line| *line > 0);
            if let Some(line) = line {
                return (&base[..prev_colon], Some(line));
            }
        }
    }
    (base, first_in_suffix)
}

fn parse_file_url(value: &str) -> Option<FileLinkTarget> {
    let url = Url::parse(value).ok()?;
    if url.scheme() != "file" {
        return None;
    }
    let mut line = url.fragment().and_then(parse_fragment_line);
    let path = url.to_file_path().ok()?;
    let mut path_string = path.to_str()?.replace('\\', "/");
    if line.is_none() {
        let (base, suffix_line) = split_line_suffix(&path_string);
        if suffix_line.is_some() {
            path_string = base.to_owned();
            line = suffix_line;
        }
    }
    let target = FileLinkTarget {
        path: path_string,
        line,
    };
    if target.path.is_empty() || !target.path.starts_with('/') {
        return None;
    }
    Some(target)
}

fn parse_word(token: &str) -> Option<FileLinkTarget> {
    let token = token.trim_start_matches(':');
    if token.is_empty() {
        return None;
    }
    if token.to_ascii_lowercase().starts_with("file://") {
        return parse_file_url(token);
    }
    if token.contains("://") {
        return None;
    }
    let trimmed = token.trim_end_matches(['.', ',', ';', ':', '!', '?']);
    if trimmed.is_empty() {
        return None;
    }
    // Strip `#fragment` (Markdown anchors or `#L12` line fragments).
    let (before_hash, line_from_hash) = match trimmed.find('#') {
        Some(idx) => (
            &trimmed[..idx],
            parse_fragment_line(&trimmed[idx + 1..]),
        ),
        None => (trimmed, None),
    };
    let (path_part, line_from_colon) = split_line_suffix(before_hash);
    if path_part.is_empty() || path_part.contains(':') {
        return None;
    }
    let path = path_part.replace('\\', "/");
    if !is_plausible_path(&path) {
        return None;
    }
    Some(FileLinkTarget {
        path,
        line: line_from_hash.or(line_from_colon),
    })
}

fn candidate_after_colon(token: &str) -> Option<(usize, &str)> {
    let mut best: Option<(usize, &str)> = None;
    for (idx, _) in token.match_indices(':') {
        let prefix = &token[..idx];
        if prefix.len() == 1 && prefix.chars().all(|c| c.is_ascii_alphabetic()) {
            // Windows drive prefix (`C:/...`).
            continue;
        }
        let suffix = &token[idx + 1..];
        if suffix.is_empty() || suffix.contains("://") {
            continue;
        }
        let is_candidate = suffix.starts_with('/')
            || suffix.starts_with("./")
            || suffix.starts_with("../")
            || suffix.starts_with("~/")
            || suffix.contains('/')
            || suffix.contains('.');
        if is_candidate {
            best = Some((prefix.chars().map(char_width).sum(), suffix));
        }
    }
    best
}

fn col_to_byte(text: &str, target_col: usize) -> Option<usize> {
    let mut col = 0usize;
    for (idx, ch) in text.char_indices() {
        if col == target_col {
            return Some(idx);
        }
        let width = char_width(ch);
        if col + width > target_col {
            return None;
        }
        col += width;
    }
    (col == target_col).then_some(text.len())
}

fn same_path_label(label: &str, destination: &str) -> bool {
    if label == destination {
        return true;
    }
    destination
        .strip_prefix('/')
        .is_some_and(|_| destination.ends_with(&format!("/{label}")))
        || label
            .strip_prefix('/')
            .is_some_and(|_| label.ends_with(&format!("/{destination}")))
}

/// Scans one rendered line of text for clickable local file links.
pub fn scan_file_links(text: &str) -> Vec<ScannedFileLink> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut col = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        let width = char_width(ch);
        if !is_token_char(ch) {
            col += width;
            i += 1;
            continue;
        }
        let start_i = i;
        let start_col = col;
        while i < chars.len() && is_token_char(chars[i]) {
            col += char_width(chars[i]);
            i += 1;
        }
        let raw: String = chars[start_i..i].iter().collect();
        if let Some(target) = parse_word(&raw) {
            out.push(ScannedFileLink {
                start_col,
                width: col.saturating_sub(start_col),
                target,
            });
            continue;
        }
        if raw.contains("://") {
            continue;
        }
        if let Some((offset, suffix)) = candidate_after_colon(&raw)
            && let Some(target) = parse_word(suffix)
        {
            let suffix_width: usize = suffix.chars().map(char_width).sum();
            out.push(ScannedFileLink {
                start_col: start_col + offset,
                width: suffix_width,
                target,
            });
        }
    }
    // `tui-markdown` renders `[label](destination)` as `label (destination)`.
    // When the label itself names the same local path, let it inherit the
    // destination's line marker so clicking either half jumps to the same line.
    // A bare basename label also adopts an external destination path so
    // `[cloudflare-pages.md](~/Dropbox/.../cloudflare-pages.md:12)` is clickable
    // on both halves.
    for idx in 0..out.len().saturating_sub(1) {
        let left_end = out[idx].start_col + out[idx].width;
        let right_start = out[idx + 1].start_col;
        let right_end = out[idx + 1].start_col + out[idx + 1].width;
        let (Some(open), Some(close), Some(after)) = (
            col_to_byte(text, left_end),
            col_to_byte(text, right_start),
            col_to_byte(text, right_end),
        ) else {
            continue;
        };
        if &text[open..close] != " (" || !text[after..].starts_with(')') {
            continue;
        }
        let left_path = out[idx].target.path.clone();
        let right_path = out[idx + 1].target.path.clone();
        let same_path = same_path_label(&left_path, &right_path);
        let basename_label = !left_path.contains('/')
            && right_path
                .rsplit('/')
                .next()
                .is_some_and(|name| name == left_path);
        if same_path || basename_label {
            if out[idx].target.line.is_none() {
                out[idx].target.line = out[idx + 1].target.line;
            }
            if basename_label
                && right_path != left_path
                && (right_path.starts_with("~/") || right_path.starts_with('/'))
            {
                out[idx].target.path = right_path;
            }
        }
    }
    out
}

fn normalize_cwd(cwd: &str) -> String {
    let replaced = cwd.trim().replace('\\', "/");
    let mut out = String::new();
    for (idx, part) in replaced.split('/').enumerate() {
        if part.is_empty() {
            if idx == 0 {
                out.push('/');
            }
            continue;
        }
        if !out.is_empty() && !out.ends_with('/') {
            out.push('/');
        }
        out.push_str(part);
    }
    if out.len() > 1 {
        while out.ends_with('/') {
            out.pop();
        }
    }
    out
}

fn normalize_workspace_relative(path: &str) -> Result<String, String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err("文件路径超出当前工作区".to_owned());
                }
            }
            segment => parts.push(segment),
        }
    }
    if parts.is_empty() {
        return Err("目标不是文件".to_owned());
    }
    Ok(parts.join("/"))
}

/// Resolves a scanned file link against the active workspace `cwd` into the
/// logical File Tab path plus the daemon request scope. Workspace-local paths
/// keep the workspace cwd as scope; `~/...` uses the target daemon's `~`
/// expansion; external absolute paths (and `../` paths escaping the workspace)
/// use `/` as the daemon scope so the target host resolves them explicitly.
pub fn resolve_file_link(target: &FileLinkTarget, cwd: &str) -> Result<ResolvedFileLink, String> {
    let path = target.path.trim().replace('\\', "/");
    if path.is_empty() {
        return Err("文件路径为空".to_owned());
    }
    let line = target.line;
    if path.starts_with("~/") {
        let logical = normalize_home_path(&path)?;
        let request_path = logical.strip_prefix("~/").unwrap_or_default().to_owned();
        return Ok(ResolvedFileLink {
            rel_path: logical,
            request_cwd: "~".to_owned(),
            request_path,
            line,
        });
    }
    let cwd_norm = normalize_cwd(cwd);
    if path.starts_with('/') {
        let absolute = normalize_absolute_path(&path);
        if absolute == "/" {
            return Err("目标不是文件".to_owned());
        }
        if !cwd_norm.is_empty() {
            if absolute == cwd_norm {
                return Err("目标不是文件".to_owned());
            }
            let prefix = if cwd_norm == "/" {
                "/".to_owned()
            } else {
                format!("{cwd_norm}/")
            };
            if let Some(rel) = absolute.strip_prefix(&prefix) {
                let rel_path = normalize_workspace_relative(rel)?;
                return Ok(ResolvedFileLink {
                    rel_path: rel_path.clone(),
                    request_cwd: cwd_norm,
                    request_path: rel_path,
                    line,
                });
            }
        }
        let request_path = absolute.trim_start_matches('/').to_owned();
        if request_path.is_empty() {
            return Err("目标不是文件".to_owned());
        }
        return Ok(ResolvedFileLink {
            rel_path: absolute,
            request_cwd: "/".to_owned(),
            request_path,
            line,
        });
    }
    if cwd_norm.is_empty() {
        let rel_path = normalize_workspace_relative(&path)?;
        return Ok(ResolvedFileLink {
            rel_path: rel_path.clone(),
            request_cwd: cwd_norm,
            request_path: rel_path,
            line,
        });
    }
    let combined = normalize_absolute_path(&format!("{}/{}", cwd_norm.trim_end_matches('/'), path));
    if combined == cwd_norm {
        return Err("目标不是文件".to_owned());
    }
    let prefix = if cwd_norm == "/" {
        "/".to_owned()
    } else {
        format!("{cwd_norm}/")
    };
    if let Some(rel) = combined.strip_prefix(&prefix) {
        let rel_path = normalize_workspace_relative(rel)?;
        return Ok(ResolvedFileLink {
            rel_path: rel_path.clone(),
            request_cwd: cwd_norm,
            request_path: rel_path,
            line,
        });
    }
    let request_path = combined.trim_start_matches('/').to_owned();
    if request_path.is_empty() {
        return Err("目标不是文件".to_owned());
    }
    Ok(ResolvedFileLink {
        rel_path: combined,
        request_cwd: "/".to_owned(),
        request_path,
        line,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(text: &str) -> Vec<FileLinkTarget> {
        scan_file_links(text)
            .into_iter()
            .map(|link| link.target)
            .collect()
    }

    #[test]
    fn scans_relative_absolute_and_line_suffixes() {
        assert_eq!(
            targets("查看 src/ui/mod.rs:42 和 /repo/README.md"),
            vec![
                FileLinkTarget {
                    path: "src/ui/mod.rs".to_owned(),
                    line: Some(42),
                },
                FileLinkTarget {
                    path: "/repo/README.md".to_owned(),
                    line: None,
                },
            ]
        );
        assert_eq!(
            targets("src/a.rs:12:5-20、./b.toml#L7，以及 ../c.py"),
            vec![
                FileLinkTarget {
                    path: "src/a.rs".to_owned(),
                    line: Some(12),
                },
                FileLinkTarget {
                    path: "./b.toml".to_owned(),
                    line: Some(7),
                },
                FileLinkTarget {
                    path: "../c.py".to_owned(),
                    line: None,
                },
            ]
        );
    }

    #[test]
    fn scans_markdown_link_render_form() {
        let links = scan_file_links("详情 (src/main.rs)");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].start_col, 6);
        assert_eq!(links[0].width, "src/main.rs".chars().count());
        assert_eq!(links[0].target.path, "src/main.rs");
    }

    #[test]
    fn markdown_link_label_inherits_destination_line() {
        let links = scan_file_links("src/auth.rs (/repo/src/auth.rs:12)");
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].target.path, "src/auth.rs");
        assert_eq!(links[0].target.line, Some(12));
        assert_eq!(links[1].target.path, "/repo/src/auth.rs");
        assert_eq!(links[1].target.line, Some(12));
    }

    #[test]
    fn scans_file_urls_with_line_fragments() {
        assert_eq!(
            targets("见 file:///repo/src/lib.rs#L12"),
            vec![FileLinkTarget {
                path: "/repo/src/lib.rs".to_owned(),
                line: Some(12),
            }]
        );
    }

    #[test]
    fn ignores_urls_and_plain_words() {
        assert!(targets("https://example.com/a/b.rs 和 src/main.rs ok").eq(&vec![
            FileLinkTarget {
                path: "src/main.rs".to_owned(),
                line: None,
            }
        ]));
        assert!(targets("wait or done see 12:30").is_empty());
    }

    #[test]
    fn trims_sentence_punctuation_and_handles_prefix_words() {
        assert_eq!(
            targets("see:src/app.ts."),
            vec![FileLinkTarget {
                path: "src/app.ts".to_owned(),
                line: None,
            }]
        );
        assert_eq!(
            targets("path：src/app.ts，完成"),
            vec![FileLinkTarget {
                path: "src/app.ts".to_owned(),
                line: None,
            }]
        );
    }

    #[test]
    fn scans_external_paths_markdown_links_and_line_suffixes() {
        assert_eq!(
            targets("已将内容保存到：`~/Dropbox/projects/my_agents/doc/cloudflare-pages.md`"),
            vec![FileLinkTarget {
                path: "~/Dropbox/projects/my_agents/doc/cloudflare-pages.md".to_owned(),
                line: None,
            }]
        );
        assert_eq!(
            targets("见 /home/halida/Dropbox/a.md:12-20 与 ~/notes/x.rs#L7-L20"),
            vec![
                FileLinkTarget {
                    path: "/home/halida/Dropbox/a.md".to_owned(),
                    line: Some(12),
                },
                FileLinkTarget {
                    path: "~/notes/x.rs".to_owned(),
                    line: Some(7),
                },
            ]
        );
        // tui-markdown renders `[label](destination)` as `label (destination)`.
        let links = scan_file_links(
            "cloudflare-pages.md (~/Dropbox/projects/my_agents/doc/cloudflare-pages.md:12)",
        );
        assert_eq!(links.len(), 2);
        assert_eq!(
            links[0].target.path,
            "~/Dropbox/projects/my_agents/doc/cloudflare-pages.md"
        );
        assert_eq!(links[0].target.line, Some(12));
        assert_eq!(links[1].target.path, links[0].target.path);
        assert_eq!(links[1].target.line, Some(12));

        let external_md = scan_file_links("notes.md (/tmp/external/notes.md#L9)");
        assert_eq!(external_md.len(), 2);
        assert_eq!(external_md[0].target.path, "/tmp/external/notes.md");
        assert_eq!(external_md[0].target.line, Some(9));
    }

    #[test]
    fn ignores_non_file_urls_and_markdown_web_links() {
        assert!(targets(
            "https://example.com/a/b.rs http://example.com/readme.md ftp://host/x.rs mailto:me@example.com ssh://host/a.py"
        )
        .is_empty());
        assert!(
            targets("see [site](https://example.com/a/b.rs) or [mail](mailto:me@example.com)")
                .is_empty()
        );
    }

    #[test]
    fn resolves_links_against_workspace_cwd() {
        let target = FileLinkTarget {
            path: "src/main.rs".to_owned(),
            line: Some(9),
        };
        let resolved = resolve_file_link(&target, "/repo").unwrap();
        assert_eq!(resolved.rel_path, "src/main.rs");
        assert_eq!(resolved.request_cwd, "/repo");
        assert_eq!(resolved.request_path, "src/main.rs");
        assert_eq!(resolved.line, Some(9));

        let absolute = FileLinkTarget {
            path: "/repo/docs/../README.md".to_owned(),
            line: None,
        };
        let resolved = resolve_file_link(&absolute, "/repo").unwrap();
        assert_eq!(resolved.rel_path, "README.md");
        assert_eq!(resolved.request_cwd, "/repo");
        assert_eq!(resolved.request_path, "README.md");

        let outside = FileLinkTarget {
            path: "/other/file.rs".to_owned(),
            line: Some(3),
        };
        let resolved = resolve_file_link(&outside, "/repo").unwrap();
        assert_eq!(resolved.rel_path, "/other/file.rs");
        assert_eq!(resolved.request_cwd, "/");
        assert_eq!(resolved.request_path, "other/file.rs");
        assert_eq!(resolved.line, Some(3));

        let tilde = FileLinkTarget {
            path: "~/Dropbox/projects/my_agents/doc/cloudflare-pages.md".to_owned(),
            line: Some(42),
        };
        let resolved = resolve_file_link(&tilde, "/repo").unwrap();
        assert_eq!(
            resolved.rel_path,
            "~/Dropbox/projects/my_agents/doc/cloudflare-pages.md"
        );
        assert_eq!(resolved.request_cwd, "~");
        assert_eq!(
            resolved.request_path,
            "Dropbox/projects/my_agents/doc/cloudflare-pages.md"
        );
        assert_eq!(resolved.line, Some(42));

        let escaping = FileLinkTarget {
            path: "../shared/file.rs".to_owned(),
            line: None,
        };
        let resolved = resolve_file_link(&escaping, "/repo/sub").unwrap();
        assert_eq!(resolved.rel_path, "/repo/shared/file.rs");
        assert_eq!(resolved.request_cwd, "/");
        assert_eq!(resolved.request_path, "repo/shared/file.rs");

        let escaping_home = FileLinkTarget {
            path: "~/../etc/passwd".to_owned(),
            line: None,
        };
        assert!(resolve_file_link(&escaping_home, "/repo").is_err());

        let workspace_target = FileLinkTarget {
            path: "/repo".to_owned(),
            line: None,
        };
        assert!(resolve_file_link(&workspace_target, "/repo").is_err());
    }
}
