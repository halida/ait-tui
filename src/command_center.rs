use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DIRECTORY_SUGGESTIONS_METHOD: &str = "directory.suggestions.request";
pub const FILE_SEARCH_LIMIT: usize = 100;
pub const DEFAULT_CATEGORY_RESULT_LIMIT: usize = 5;
pub const MAX_RECENT_ITEMS: usize = 20;

const TIER_EXACT: u8 = 0;
const TIER_WHOLE_WORD: u8 = 1;
const TIER_PREFIX: u8 = 2;
const TIER_WORD_START: u8 = 3;
const TIER_SUBSTRING: u8 = 4;
const TIER_SUBSEQUENCE: u8 = 5;

const VISIBLE_FIELD_RANK: u8 = 0;
const KEYWORD_FIELD_RANK: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchScore {
    pub tier: u8,
    pub offset: usize,
    pub spread: usize,
}

impl MatchScore {
    pub fn cmp_quality(&self, other: &Self) -> Ordering {
        self.tier
            .cmp(&other.tier)
            .then_with(|| self.offset.cmp(&other.offset))
            .then_with(|| self.spread.cmp(&other.spread))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandCenterScore {
    pub field_rank: u8,
    pub match_score: MatchScore,
}

impl CommandCenterScore {
    pub fn cmp_full(&self, other: &Self) -> Ordering {
        self.field_rank
            .cmp(&other.field_rank)
            .then_with(|| self.match_score.cmp_quality(&other.match_score))
    }

    pub fn cmp_built_in(&self, other: &Self) -> Ordering {
        self.field_rank
            .cmp(&other.field_rank)
            .then_with(|| self.match_score.tier.cmp(&other.match_score.tier))
    }
}

fn is_word_boundary_char(ch: Option<char>) -> bool {
    match ch {
        None => true,
        Some(c) => !c.is_ascii_alphanumeric(),
    }
}

fn score_substring_match(query: &str, text: &str) -> Option<MatchScore> {
    if query.is_empty() {
        return Some(MatchScore {
            tier: TIER_EXACT,
            offset: 0,
            spread: 0,
        });
    }
    let mut best: Option<MatchScore> = None;
    let mut search_from = 0;
    while search_from <= text.len().saturating_sub(query.len()) {
        let Some(rel) = text[search_from..].find(query) else {
            break;
        };
        let found = search_from + rel;
        let before = text[..found].chars().next_back();
        let after = text[found + query.len()..].chars().next();
        let starts_at_boundary = found == 0 || is_word_boundary_char(before);
        let ends_at_boundary = after.is_none() || is_word_boundary_char(after);
        let tier = if starts_at_boundary && ends_at_boundary {
            TIER_WHOLE_WORD
        } else if found == 0 {
            TIER_PREFIX
        } else if starts_at_boundary {
            TIER_WORD_START
        } else {
            TIER_SUBSTRING
        };
        let candidate = MatchScore {
            tier,
            offset: found,
            spread: query.len(),
        };
        if best.is_none_or(|b| candidate.cmp_quality(&b) == Ordering::Less) {
            best = Some(candidate);
        }
        // Advance by one UTF-8 char to avoid slicing inside a multibyte char.
        let step = text[found..].chars().next().map_or(1, char::len_utf8);
        search_from = found + step;
    }
    best
}

fn score_subsequence_match(query: &str, text: &str) -> Option<MatchScore> {
    let q_chars: Vec<char> = query.chars().collect();
    if q_chars.is_empty() {
        return Some(MatchScore {
            tier: TIER_EXACT,
            offset: 0,
            spread: 0,
        });
    }
    let mut q_idx = 0usize;
    let mut first_idx: Option<usize> = None;
    let mut last_idx: usize = 0;

    for (char_idx, ch) in text.chars().enumerate() {
        if ch.is_whitespace() {
            q_idx = 0;
            first_idx = None;
            continue;
        }
        if ch == q_chars[q_idx] {
            if first_idx.is_none() {
                first_idx = Some(char_idx);
            }
            last_idx = char_idx;
            q_idx += 1;
            if q_idx == q_chars.len() {
                break;
            }
        }
    }

    if q_idx != q_chars.len() {
        return None;
    }
    let first = first_idx?;
    Some(MatchScore {
        tier: TIER_SUBSEQUENCE,
        offset: first,
        spread: last_idx - first + 1,
    })
}

pub fn score_match(query: &str, text: &str) -> Option<MatchScore> {
    if query.is_empty() {
        return Some(MatchScore {
            tier: TIER_EXACT,
            offset: 0,
            spread: 0,
        });
    }
    let q = query.to_lowercase();
    let t = text.to_lowercase();
    if t == q {
        return Some(MatchScore {
            tier: TIER_EXACT,
            offset: 0,
            spread: q.len(),
        });
    }
    score_substring_match(&q, &t).or_else(|| score_subsequence_match(&q, &t))
}

pub fn score_text_fields(query: &str, fields: &[&str]) -> Option<MatchScore> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|s| s.to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.is_empty() {
        return Some(MatchScore {
            tier: TIER_EXACT,
            offset: 0,
            spread: 0,
        });
    }
    let mut agg_tier: u8 = 0;
    let mut agg_offset: usize = 0;
    let mut agg_spread: usize = 0;
    for token in &tokens {
        let mut best: Option<MatchScore> = None;
        for field in fields {
            if field.is_empty() {
                continue;
            }
            if let Some(score) = score_match(token, field)
                && best.is_none_or(|b| score.cmp_quality(&b) == Ordering::Less)
            {
                best = Some(score);
            }
        }
        let best = best?;
        agg_tier = agg_tier.saturating_add(best.tier);
        agg_offset = agg_offset.saturating_add(best.offset);
        agg_spread = agg_spread.saturating_add(best.spread);
    }
    Some(MatchScore {
        tier: agg_tier,
        offset: agg_offset,
        spread: agg_spread,
    })
}

pub fn score_search_fields(
    query: &str,
    visible: &[&str],
    hidden: &[&str],
) -> Option<CommandCenterScore> {
    if let Some(match_score) = score_text_fields(query, visible) {
        return Some(CommandCenterScore {
            field_rank: VISIBLE_FIELD_RANK,
            match_score,
        });
    }
    if hidden.is_empty() {
        return None;
    }
    let mut combined: Vec<&str> = Vec::with_capacity(visible.len() + hidden.len());
    combined.extend_from_slice(visible);
    combined.extend_from_slice(hidden);
    score_text_fields(query, &combined).map(|match_score| CommandCenterScore {
        field_rank: KEYWORD_FIELD_RANK,
        match_score,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSearchEntry {
    pub path: String,
    pub name: String,
    pub directory: String,
}

pub fn describe_file_path(path: &str) -> FileSearchEntry {
    let trimmed = path.trim();
    match trimmed.rsplit_once('/') {
        Some((dir, name)) if !name.is_empty() => FileSearchEntry {
            path: trimmed.to_owned(),
            name: name.to_owned(),
            directory: dir.to_owned(),
        },
        _ => FileSearchEntry {
            path: trimmed.to_owned(),
            name: trimmed.to_owned(),
            directory: String::new(),
        },
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DirectorySuggestionsResult {
    pub entries: Vec<FileSearchEntry>,
    pub error: Option<String>,
}

pub fn parse_directory_suggestions(value: &Value) -> DirectorySuggestionsResult {
    let payload = value.get("payload").unwrap_or(value);
    let error = payload
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    if error.is_some() {
        return DirectorySuggestionsResult {
            entries: Vec::new(),
            error,
        };
    }

    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    if let Some(arr) = payload.get("entries").and_then(Value::as_array) {
        for item in arr {
            let Some(path) = item.get("path").and_then(Value::as_str) else {
                continue;
            };
            let kind = item.get("kind").and_then(Value::as_str).unwrap_or("file");
            if kind != "file" {
                continue;
            }
            if seen.insert(path.to_owned()) {
                entries.push(describe_file_path(path));
            }
        }
    }
    DirectorySuggestionsResult {
        entries,
        error: None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandActionKind {
    NewWorkspace,
    NewAgent,
    OpenTaskBoard,
    OpenHistory,
    OpenSchedules,
    OpenGlobalBots,
    OpenCurrentBot,
    OpenUsage,
    OpenGitDiff,
    OpenSideQuestions,
    OpenOnline,
    OpenSettings,
    OpenHelp,
    ToggleSidebar,
    CycleSidebarGrouping,
    ToggleTimelineMode,
    Refresh,
    RenameCurrentAgent,
    RenameCurrentWorkspace,
    ArchiveCurrentWorkspace,
    ShareFile,
    SearchFiles,
}

#[derive(Debug, Clone)]
pub struct ActionSpec {
    pub id: &'static str,
    pub kind: CommandActionKind,
    pub title: &'static str,
    pub subtitle: Option<&'static str>,
    pub shortcut: Option<&'static str>,
    pub keywords: &'static [&'static str],
    pub always_visible: bool,
}

pub const ROOT_ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: "action:new-workspace",
        kind: CommandActionKind::NewWorkspace,
        title: "新建 Workspace",
        subtitle: Some("创建 Directory 或 Worktree 工作区"),
        shortcut: Some("N"),
        keywords: &["new", "workspace", "worktree", "branch", "project", "新建"],
        always_visible: true,
    },
    ActionSpec {
        id: "action:new-agent",
        kind: CommandActionKind::NewAgent,
        title: "新建 Agent",
        subtitle: Some("在当前 Workspace 创建会话"),
        shortcut: Some("n"),
        keywords: &["new", "agent", "chat", "session", "新建"],
        always_visible: true,
    },
    ActionSpec {
        id: "action:tasks",
        kind: CommandActionKind::OpenTaskBoard,
        title: "打开任务看板（Task Board）",
        subtitle: Some("跨主机查看待处理、运行中、待审阅与已完成任务"),
        shortcut: Some("K"),
        keywords: &["task", "tasks", "board", "kanban", "overview", "任务", "看板", "总览"],
        always_visible: true,
    },
    ActionSpec {
        id: "action:history",
        kind: CommandActionKind::OpenHistory,
        title: "打开历史（History）",
        subtitle: Some("跨主机查看全部会话与已归档记录"),
        shortcut: None,
        keywords: &["history", "sessions", "recent", "archive", "历史", "会话"],
        always_visible: true,
    },
    ActionSpec {
        id: "action:side-questions",
        kind: CommandActionKind::OpenSideQuestions,
        title: "侧边追问 (/btw)",
        subtitle: Some("在不打断当前对话的情况下追问当前 Agent"),
        shortcut: None,
        keywords: &["btw", "side", "question", "追问", "侧边"],
        always_visible: false,
    },
    ActionSpec {
        id: "action:schedules",
        kind: CommandActionKind::OpenSchedules,
        title: "打开计划（Schedules）",
        subtitle: Some("查看与管理定时计划"),
        shortcut: Some("S"),
        keywords: &["schedules", "cron", "automation", "recurring", "计划", "定时"],
        always_visible: true,
    },
    ActionSpec {
        id: "action:bots",
        kind: CommandActionKind::OpenGlobalBots,
        title: "打开全局 Bot 列表",
        subtitle: Some("跨主机查看所有 Workspace Bot"),
        shortcut: Some("B"),
        keywords: &["bot", "bots", "directory", "机器人"],
        always_visible: true,
    },
    ActionSpec {
        id: "action:current-bot",
        kind: CommandActionKind::OpenCurrentBot,
        title: "打开当前 Workspace Bot",
        subtitle: Some("打开或切换当前工作区 Bot Tab"),
        shortcut: Some("b"),
        keywords: &["bot", "workspace", "chat", "当前"],
        always_visible: false,
    },
    ActionSpec {
        id: "action:usage",
        kind: CommandActionKind::OpenUsage,
        title: "打开用量（Usage）",
        subtitle: Some("查看额度窗口与 Token 历史"),
        shortcut: Some("u"),
        keywords: &["usage", "quota", "token", "billing", "用量", "额度"],
        always_visible: true,
    },
    ActionSpec {
        id: "action:git-diff",
        kind: CommandActionKind::OpenGitDiff,
        title: "打开 Git Changes / Diff",
        subtitle: Some("查看当前工作区分支状态与文件 Diff（只读）"),
        shortcut: Some("D"),
        keywords: &["git", "diff", "changes", "status", "branch", "改动", "差异"],
        always_visible: true,
    },
    ActionSpec {
        id: "action:online",
        kind: CommandActionKind::OpenOnline,
        title: "在线服务与主机（Online）",
        subtitle: Some("登录账号或查看在线主机"),
        shortcut: Some("o"),
        keywords: &["online", "login", "host", "hub", "cloud", "在线", "登录"],
        always_visible: false,
    },
    ActionSpec {
        id: "action:search-files",
        kind: CommandActionKind::SearchFiles,
        title: "搜索当前工作区文件",
        subtitle: Some("切换到文件搜索模式并打开文件（Ctrl+I 插入 @路径）"),
        shortcut: Some("Tab"),
        keywords: &["file", "files", "search", "open", "path", "文件"],
        always_visible: true,
    },
    ActionSpec {
        id: "action:toggle-sidebar",
        kind: CommandActionKind::ToggleSidebar,
        title: "折叠 / 展开侧边栏",
        subtitle: None,
        shortcut: Some("Ctrl+B"),
        keywords: &["sidebar", "toggle", "panel", "left", "侧边栏"],
        always_visible: false,
    },
    ActionSpec {
        id: "action:cycle-grouping",
        kind: CommandActionKind::CycleSidebarGrouping,
        title: "切换侧栏分组（Status / Project / Host）",
        subtitle: None,
        shortcut: Some("s"),
        keywords: &["group", "grouping", "status", "project", "host", "分组"],
        always_visible: false,
    },
    ActionSpec {
        id: "action:toggle-timeline",
        kind: CommandActionKind::ToggleTimelineMode,
        title: "切换 Timeline 视图（全部 / 对话）",
        subtitle: None,
        shortcut: Some("v"),
        keywords: &["timeline", "view", "chat", "conversation", "视图"],
        always_visible: false,
    },
    ActionSpec {
        id: "action:refresh",
        kind: CommandActionKind::Refresh,
        title: "刷新工作区与对话",
        subtitle: None,
        shortcut: Some("r"),
        keywords: &["refresh", "reload", "sync", "刷新"],
        always_visible: false,
    },
    ActionSpec {
        id: "action:rename-agent",
        kind: CommandActionKind::RenameCurrentAgent,
        title: "重命名当前 Agent Tab",
        subtitle: None,
        shortcut: Some("R"),
        keywords: &["rename", "tab", "title", "重命名"],
        always_visible: false,
    },
    ActionSpec {
        id: "action:rename-workspace",
        kind: CommandActionKind::RenameCurrentWorkspace,
        title: "重命名当前 Workspace",
        subtitle: Some("侧栏焦点时按 R"),
        shortcut: Some("R"),
        keywords: &["rename", "workspace", "title", "重命名", "工作区"],
        always_visible: false,
    },
    ActionSpec {
        id: "action:archive-workspace",
        kind: CommandActionKind::ArchiveCurrentWorkspace,
        title: "归档当前 Workspace",
        subtitle: None,
        shortcut: Some("A"),
        keywords: &["archive", "workspace", "delete", "归档"],
        always_visible: false,
    },
    ActionSpec {
        id: "action:share-file",
        kind: CommandActionKind::ShareFile,
        title: "投递本地文件到当前对话",
        subtitle: None,
        shortcut: Some("f"),
        keywords: &["share", "upload", "attach", "file", "附件", "上传"],
        always_visible: false,
    },
    ActionSpec {
        id: "action:settings",
        kind: CommandActionKind::OpenSettings,
        title: "打开设置（Settings）",
        subtitle: Some("配置本地偏好、编辑器、在线服务与诊断"),
        shortcut: Some(","),
        keywords: &[
            "settings",
            "preferences",
            "config",
            "options",
            "设置",
            "偏好",
            "配置",
        ],
        always_visible: true,
    },
    ActionSpec {
        id: "action:help",
        kind: CommandActionKind::OpenHelp,
        title: "快捷键与帮助",
        subtitle: None,
        shortcut: Some("?"),
        keywords: &["help", "shortcuts", "keys", "hotkeys", "帮助", "快捷键"],
        always_visible: false,
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandCenterItem {
    Action {
        id: String,
        kind: CommandActionKind,
        title: String,
        subtitle: Option<String>,
        shortcut: Option<String>,
    },
    Workspace {
        id: String,
        workspace_id: String,
        host_id: String,
        title: String,
        subtitle: String,
        activity_at: String,
    },
    Agent {
        id: String,
        agent_id: String,
        workspace_id: Option<String>,
        host_id: String,
        title: String,
        subtitle: String,
        status: String,
        is_subagent: bool,
        activity_at: String,
    },
    File {
        id: String,
        workspace_id: String,
        host_id: String,
        cwd: String,
        path: String,
        name: String,
        directory: String,
    },
}

impl CommandCenterItem {
    pub fn id(&self) -> &str {
        match self {
            Self::Action { id, .. }
            | Self::Workspace { id, .. }
            | Self::Agent { id, .. }
            | Self::File { id, .. } => id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCenterSection {
    pub id: &'static str,
    pub title: &'static str,
    pub items: Vec<CommandCenterItem>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentHistory {
    #[serde(default)]
    pub ids: Vec<String>,
}

impl RecentHistory {
    pub fn record(&mut self, id: &str) {
        if id.is_empty() {
            return;
        }
        self.ids.retain(|existing| existing != id);
        self.ids.insert(0, id.to_owned());
        self.ids.truncate(MAX_RECENT_ITEMS);
    }
}

fn recent_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("ait-tui").join("command-center-recent.json"))
}

pub fn load_recent_from(path: &Path) -> RecentHistory {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return RecentHistory::default();
    };
    let mut parsed: RecentHistory = serde_json::from_str(&raw).unwrap_or_default();
    parsed.ids.truncate(MAX_RECENT_ITEMS);
    parsed
}

pub fn save_recent_to(path: &Path, recent: &RecentHistory) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string_pretty(recent) {
        let _ = std::fs::write(path, text);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

pub fn load_recent() -> RecentHistory {
    recent_file_path()
        .map(|path| load_recent_from(&path))
        .unwrap_or_default()
}

pub fn save_recent(recent: &RecentHistory) {
    if let Some(path) = recent_file_path() {
        save_recent_to(&path, recent);
    }
}

pub fn join_subtitle_parts<'a>(parts: impl IntoIterator<Item = Option<&'a str>>) -> String {
    parts
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn score_ranking_prefers_visible_over_hidden_keywords() {
        let visible = score_search_fields("auto", &["Auto mode"], &[]).expect("visible hit");
        let hidden =
            score_search_fields("auto", &["Schedules"], &["automation"]).expect("hidden hit");
        assert_eq!(visible.cmp_full(&hidden), Ordering::Less);
    }

    #[test]
    fn score_multi_token_matches_across_fields_in_any_order() {
        let hit = score_search_fields("mode auto", &["Auto mode", "Switch mode"], &[]);
        assert!(hit.is_some());
        let miss = score_search_fields("mode missing", &["Auto mode"], &[]);
        assert!(miss.is_none());
    }

    #[test]
    fn score_subsequence_stays_within_word() {
        assert!(score_match("psbb", "paseo-babysit").is_some());
        assert!(score_match("labdes", "Label as Design").is_none());
        assert!(score_text_fields("lbl dsgn", &["Label as Design"]).is_some());
    }

    #[test]
    fn describe_file_path_splits_name_and_dir() {
        let nested = describe_file_path("src/ui/command_center.rs");
        assert_eq!(nested.name, "command_center.rs");
        assert_eq!(nested.directory, "src/ui");

        let root = describe_file_path("Cargo.toml");
        assert_eq!(root.name, "Cargo.toml");
        assert_eq!(root.directory, "");
    }

    #[test]
    fn parse_directory_suggestions_filters_files_and_dedupes() {
        let payload = json!({
            "directories": ["src"],
            "entries": [
                { "path": "src/main.rs", "kind": "file" },
                { "path": "src/ui", "kind": "directory" },
                { "path": "src/main.rs", "kind": "file" },
                { "path": "Cargo.toml", "kind": "file" }
            ],
            "error": null,
            "requestId": "req-1"
        });
        let parsed = parse_directory_suggestions(&payload);
        assert!(parsed.error.is_none());
        assert_eq!(parsed.entries.len(), 2);
        assert_eq!(parsed.entries[0].path, "src/main.rs");
        assert_eq!(parsed.entries[1].path, "Cargo.toml");
    }

    #[test]
    fn parse_directory_suggestions_returns_error_when_present() {
        let payload = json!({
            "directories": [],
            "entries": [],
            "error": "directory not found",
            "requestId": "req-2"
        });
        let parsed = parse_directory_suggestions(&payload);
        assert_eq!(parsed.error.as_deref(), Some("directory not found"));
        assert!(parsed.entries.is_empty());
    }

    #[test]
    fn recent_history_roundtrip_and_dedupe() {
        let dir = std::env::temp_dir().join(format!("ait-tui-cc-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("recent.json");
        let mut recent = RecentHistory::default();
        recent.record("action:usage");
        recent.record("workspace:w1");
        recent.record("action:usage");
        assert_eq!(recent.ids, vec!["action:usage", "workspace:w1"]);

        save_recent_to(&path, &recent);
        let loaded = load_recent_from(&path);
        assert_eq!(loaded, recent);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
