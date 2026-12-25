use std::cmp::Ordering;
use std::collections::HashSet;

use serde_json::Value;

use crate::command_center::{MatchScore, describe_file_path, score_text_fields};

pub const AGENT_COMMANDS_LIST_METHOD: &str = "agent.commands.list.request";
pub const AGENT_COMMANDS_LIST_V2_METHOD: &str = "agent.commands.list.v2.request";

pub fn is_agent_commands_list_method(method: &str) -> bool {
    matches!(
        method,
        AGENT_COMMANDS_LIST_METHOD | AGENT_COMMANDS_LIST_V2_METHOD
    )
}
pub const COMPOSER_FILE_SUGGESTIONS_LIMIT: usize = 50;
pub const MAX_PROMPT_SUGGESTION_CHARS: usize = 2000;
pub const MAX_PROMPT_GHOST_CHARS: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutocompleteMode {
    Command,
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlashCommandPosition {
    Start,
    Inline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommandRange {
    pub start: usize,
    pub end: usize,
    pub query: String,
    pub position: SlashCommandPosition,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMentionRange {
    pub start: usize,
    pub end: usize,
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveTrigger {
    Command(SlashCommandRange),
    File(FileMentionRange),
}

impl ActiveTrigger {
    pub fn mode(&self) -> AutocompleteMode {
        match self {
            Self::Command(_) => AutocompleteMode::Command,
            Self::File(_) => AutocompleteMode::File,
        }
    }

    pub fn start(&self) -> usize {
        match self {
            Self::Command(r) => r.start,
            Self::File(r) => r.start,
        }
    }

    pub fn query(&self) -> &str {
        match self {
            Self::Command(r) => &r.query,
            Self::File(r) => &r.query,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSlashCommand {
    pub name: String,
    pub description: String,
    pub argument_hint: String,
    pub kind: Option<String>,
    pub source: Option<String>,
    pub aliases: Vec<String>,
    pub menu_visible: Option<bool>,
    pub menu_aliases: Vec<String>,
}

impl AgentSlashCommand {
    pub fn from_value(value: &Value) -> Option<Self> {
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())?
            .to_owned();
        let description = value
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let argument_hint = value
            .get("argumentHint")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let kind = value
            .get("kind")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let source = value
            .get("source")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let aliases = parse_string_vec(value.get("aliases"));
        let menu_visible = value.get("menuVisible").and_then(Value::as_bool);
        let menu_aliases = parse_string_vec(value.get("menuAliases"));
        Some(Self {
            name,
            description,
            argument_hint,
            kind,
            source,
            aliases,
            menu_visible,
            menu_aliases,
        })
    }

    pub fn is_menu_visible(&self) -> bool {
        self.menu_visible != Some(false)
    }

    pub fn match_aliases(&self) -> &[String] {
        if self.menu_aliases.is_empty() {
            &self.aliases
        } else {
            &self.menu_aliases
        }
    }
}

fn parse_string_vec(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentCommandsResult {
    pub agent_id: String,
    pub commands: Vec<AgentSlashCommand>,
    pub error: Option<String>,
}

pub fn parse_agent_commands_response(value: &Value) -> AgentCommandsResult {
    let payload = value.get("payload").unwrap_or(value);
    let agent_id = payload
        .get("agentId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let error = payload
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    if error.is_some() {
        return AgentCommandsResult {
            agent_id,
            commands: Vec::new(),
            error,
        };
    }

    let mut commands = Vec::new();
    let mut seen = HashSet::new();
    if let Some(arr) = payload.get("commands").and_then(Value::as_array) {
        for item in arr {
            let Some(cmd) = AgentSlashCommand::from_value(item) else {
                continue;
            };
            if seen.insert(cmd.name.clone()) {
                commands.push(cmd);
            }
        }
    }
    AgentCommandsResult {
        agent_id,
        commands,
        error: None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkspaceEntryKind {
    File,
    Directory,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSuggestionEntry {
    pub path: String,
    pub kind: WorkspaceEntryKind,
    pub name: String,
    pub directory: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceSuggestionsResult {
    pub entries: Vec<WorkspaceSuggestionEntry>,
    pub error: Option<String>,
}

/// Parses `directory.suggestions.response` keeping both files and directories
/// (matching `ait`'s `mapDirectorySuggestionsToEntries`).
pub fn parse_workspace_suggestions(value: &Value) -> WorkspaceSuggestionsResult {
    let payload = value.get("payload").unwrap_or(value);
    let error = payload
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    if error.is_some() {
        return WorkspaceSuggestionsResult {
            entries: Vec::new(),
            error,
        };
    }

    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    if let Some(arr) = payload.get("entries").and_then(Value::as_array)
        && !arr.is_empty()
    {
        for item in arr {
            let Some(path) = item
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let kind = match item.get("kind").and_then(Value::as_str) {
                Some("file") => WorkspaceEntryKind::File,
                Some("directory") => WorkspaceEntryKind::Directory,
                _ => continue,
            };
            if seen.insert((kind, path.to_owned())) {
                let desc = describe_file_path(path);
                entries.push(WorkspaceSuggestionEntry {
                    path: desc.path,
                    kind,
                    name: desc.name,
                    directory: desc.directory,
                });
            }
        }
        return WorkspaceSuggestionsResult {
            entries,
            error: None,
        };
    }

    if let Some(dirs) = payload.get("directories").and_then(Value::as_array) {
        for item in dirs {
            let Some(path) = item
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if seen.insert((WorkspaceEntryKind::Directory, path.to_owned())) {
                let desc = describe_file_path(path);
                entries.push(WorkspaceSuggestionEntry {
                    path: desc.path,
                    kind: WorkspaceEntryKind::Directory,
                    name: desc.name,
                    directory: desc.directory,
                });
            }
        }
    }

    WorkspaceSuggestionsResult {
        entries,
        error: None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutocompleteItem {
    Command(AgentSlashCommand),
    WorkspaceEntry(WorkspaceSuggestionEntry),
}

fn clamp_cursor_to_char_boundary(text: &str, cursor: usize) -> usize {
    let mut idx = cursor.min(text.len());
    while idx > 0 && !text.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn is_invalid_slash_query_char(ch: char) -> bool {
    ch == '/' || ch.is_whitespace() || ch == '"' || ch == '\''
}

fn is_invalid_mention_query_char(ch: char) -> bool {
    ch.is_whitespace() || ch == '"' || ch == '\''
}

/// Finds an active `/command` token ending at `cursor` (byte offset).
/// Mirrors `ait`'s `findActiveSlashCommand`: `/` must be at index 0 or
/// preceded by whitespace, and the query after `/` contains no whitespace,
/// quotes, or another `/`.
pub fn find_active_slash_command(text: &str, cursor: usize) -> Option<SlashCommandRange> {
    let clamped = clamp_cursor_to_char_boundary(text, cursor);
    let before = &text[..clamped];

    for (slash_idx, ch) in before.char_indices().rev() {
        if ch != '/' {
            continue;
        }
        if slash_idx > 0 {
            let prev = text[..slash_idx].chars().next_back();
            if prev.is_some_and(|c| !c.is_whitespace()) {
                continue;
            }
        }
        let query = &before[slash_idx + 1..];
        if query.chars().any(is_invalid_slash_query_char) {
            continue;
        }
        return Some(SlashCommandRange {
            start: slash_idx,
            end: clamped,
            query: query.to_owned(),
            position: if slash_idx == 0 {
                SlashCommandPosition::Start
            } else {
                SlashCommandPosition::Inline
            },
        });
    }
    None
}

/// Finds an active `@path` file mention ending at `cursor` (byte offset).
/// Mirrors `ait`'s `findActiveFileMention`.
pub fn find_active_file_mention(text: &str, cursor: usize) -> Option<FileMentionRange> {
    let clamped = clamp_cursor_to_char_boundary(text, cursor);
    let before = &text[..clamped];

    for (at_idx, ch) in before.char_indices().rev() {
        if ch != '@' {
            continue;
        }
        let query = &before[at_idx + 1..];
        if query.chars().any(is_invalid_mention_query_char) {
            continue;
        }
        return Some(FileMentionRange {
            start: at_idx,
            end: clamped,
            query: query.to_owned(),
        });
    }
    None
}

/// Resolves the active composer autocomplete trigger at `cursor`.
/// `@` file mentions take precedence over `/` commands (same as `ait`).
pub fn find_active_trigger(text: &str, cursor: usize) -> Option<ActiveTrigger> {
    if let Some(mention) = find_active_file_mention(text, cursor) {
        return Some(ActiveTrigger::File(mention));
    }
    if let Some(command) = find_active_slash_command(text, cursor) {
        return Some(ActiveTrigger::Command(command));
    }
    None
}

/// Filters and ranks slash commands for the current trigger position & query.
/// Inline `/` only surfaces provider `skill` commands (matching `ait`).
pub fn filter_and_rank_commands(
    commands: &[AgentSlashCommand],
    query: &str,
    position: SlashCommandPosition,
) -> Vec<AgentSlashCommand> {
    let eligible: Vec<&AgentSlashCommand> = commands
        .iter()
        .filter(|cmd| cmd.is_menu_visible())
        .filter(|cmd| {
            position == SlashCommandPosition::Start || cmd.kind.as_deref() == Some("skill")
        })
        .collect();

    let normalized = query.trim();
    if normalized.is_empty() {
        return eligible.into_iter().cloned().collect();
    }

    let mut scored: Vec<(MatchScore, &AgentSlashCommand)> = Vec::new();
    for cmd in eligible {
        let mut fields: Vec<&str> = Vec::with_capacity(1 + cmd.match_aliases().len());
        fields.push(cmd.name.as_str());
        for alias in cmd.match_aliases() {
            fields.push(alias.as_str());
        }
        if let Some(score) = score_text_fields(normalized, &fields) {
            scored.push((score, cmd));
        }
    }

    scored.sort_by(|(sa, ca), (sb, cb)| {
        let cmp = sa.cmp_quality(sb);
        if cmp != Ordering::Equal {
            return cmp;
        }
        ca.name.cmp(&cb.name)
    });

    scored.into_iter().map(|(_, cmd)| cmd.clone()).collect()
}

/// Applies a selected slash command replacement and returns `(next_text, next_cursor)`.
pub fn apply_slash_command_replacement(
    text: &str,
    range: &SlashCommandRange,
    command_name: &str,
) -> (String, usize) {
    let start = clamp_cursor_to_char_boundary(text, range.start);
    let end = clamp_cursor_to_char_boundary(text, range.end).max(start);
    let before = &text[..start];
    let after = &text[end..];
    let add_space = end == text.len();
    let mut out = String::with_capacity(text.len() + command_name.len() + 2);
    out.push_str(before);
    out.push('/');
    out.push_str(command_name);
    if add_space {
        out.push(' ');
    }
    let next_cursor = out.len();
    out.push_str(after);
    (out, next_cursor)
}

/// Formats a relative path as an `@` mention. Paths containing whitespace are
/// quoted so the mention remains a single token.
pub fn format_file_mention(relative_path: &str) -> String {
    if relative_path.chars().any(char::is_whitespace) {
        let escaped = relative_path.replace('"', "\\\"");
        format!("@\"{escaped}\"")
    } else {
        format!("@{relative_path}")
    }
}

/// Applies a selected `@` file/directory mention replacement and returns `(next_text, next_cursor)`.
pub fn apply_file_mention_replacement(
    text: &str,
    range: &FileMentionRange,
    relative_path: &str,
) -> (String, usize) {
    let start = clamp_cursor_to_char_boundary(text, range.start);
    let end = clamp_cursor_to_char_boundary(text, range.end).max(start);
    let before = &text[..start];
    let after = &text[end..];
    let inserted = format_file_mention(relative_path);
    let add_space = after.is_empty() || !after.chars().next().is_some_and(char::is_whitespace);
    let mut out = String::with_capacity(text.len() + inserted.len() + 2);
    out.push_str(before);
    out.push_str(&inserted);
    if add_space {
        out.push(' ');
    }
    let next_cursor = out.len();
    out.push_str(after);
    (out, next_cursor)
}

/// Parses a bounded, non-blank prompt suggestion from a JSON value.
/// Mirrors `ait`'s `readPromptSuggestion`.
pub fn read_prompt_suggestion(value: &Value) -> Option<String> {
    let raw = value.as_str()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_PROMPT_SUGGESTION_CHARS {
        return None;
    }
    Some(trimmed.to_owned())
}

/// Single-line ghost text preview for an empty composer, truncated cleanly.
/// Mirrors `ait`'s `promptSuggestionGhost`.
pub fn prompt_suggestion_ghost(suggestion: &str) -> String {
    let first_line = suggestion.split('\n').next().unwrap_or("").trim_end();
    let is_multiline = first_line.len() < suggestion.len();
    let char_count = first_line.chars().count();
    if char_count > MAX_PROMPT_GHOST_CHARS {
        let shown: String = first_line.chars().take(MAX_PROMPT_GHOST_CHARS).collect();
        format!("{}…", shown.trim_end())
    } else if is_multiline {
        format!("{first_line}…")
    } else {
        first_line.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn find_active_slash_command_handles_start_inline_and_invalid_chars() {
        let start = find_active_slash_command("/comp", 5).expect("start slash");
        assert_eq!(start.start, 0);
        assert_eq!(start.end, 5);
        assert_eq!(start.query, "comp");
        assert_eq!(start.position, SlashCommandPosition::Start);

        // Trailing space closes the command token.
        assert!(find_active_slash_command("/compact ", 9).is_none());

        // Mid-word slash (e.g. URL/path) does not trigger.
        assert!(find_active_slash_command("http://example", 14).is_none());
        assert!(find_active_slash_command("src/main.rs", 11).is_none());

        // Inline slash after whitespace triggers with Inline position.
        let inline = find_active_slash_command("please /rev", 11).expect("inline slash");
        assert_eq!(inline.start, 7);
        assert_eq!(inline.end, 11);
        assert_eq!(inline.query, "rev");
        assert_eq!(inline.position, SlashCommandPosition::Inline);

        // CJK before slash keeps valid byte offsets.
        let text = "请帮我 /sk";
        let cjk = find_active_slash_command(text, text.len()).expect("cjk inline slash");
        assert_eq!(&text[cjk.start..cjk.end], "/sk");
        assert_eq!(cjk.query, "sk");
        assert_eq!(cjk.position, SlashCommandPosition::Inline);
    }

    #[test]
    fn find_active_file_mention_handles_basic_and_cjk() {
        let text = "看下 @src/ui/mod";
        let mention = find_active_file_mention(text, text.len()).expect("mention");
        assert_eq!(&text[mention.start..mention.end], "@src/ui/mod");
        assert_eq!(mention.query, "src/ui/mod");

        // Space or quote ends the mention.
        let with_space = "看下 @src/main.rs ";
        assert!(find_active_file_mention(with_space, with_space.len()).is_none());
        let with_quote = "看下 @\"a b\"";
        assert!(find_active_file_mention(with_quote, with_quote.len()).is_none());
    }

    #[test]
    fn find_active_trigger_prefers_file_over_slash() {
        let text = "/review @src/main";
        let trigger = find_active_trigger(text, text.len()).expect("trigger");
        assert!(matches!(trigger, ActiveTrigger::File(_)));

        let text2 = "/rev";
        let trigger2 = find_active_trigger(text2, text2.len()).expect("trigger2");
        assert!(matches!(trigger2, ActiveTrigger::Command(_)));
    }

    #[test]
    fn parse_agent_commands_response_parses_fields_and_errors() {
        let ok = json!({
            "agentId": "agent-1",
            "commands": [
                {
                    "name": "compact",
                    "description": "Compact conversation",
                    "argumentHint": "[instructions]",
                    "kind": "command",
                    "source": "claude",
                    "aliases": ["c"],
                    "menuVisible": true
                },
                {
                    "name": "hidden",
                    "description": "Hidden command",
                    "argumentHint": "",
                    "menuVisible": false
                },
                {
                    "name": "review",
                    "description": "Run code review",
                    "argumentHint": "",
                    "kind": "skill",
                    "menuAliases": ["rev"]
                }
            ],
            "error": null,
            "requestId": "req-1"
        });
        let parsed = parse_agent_commands_response(&ok);
        assert_eq!(parsed.agent_id, "agent-1");
        assert!(parsed.error.is_none());
        assert_eq!(parsed.commands.len(), 3);
        assert!(!parsed.commands[1].is_menu_visible());
        assert_eq!(parsed.commands[2].match_aliases(), &["rev".to_owned()]);

        let err = json!({
            "payload": {
                "agentId": "agent-1",
                "commands": [],
                "error": "Command catalog is unavailable",
                "requestId": "req-2"
            }
        });
        let parsed_err = parse_agent_commands_response(&err);
        assert_eq!(
            parsed_err.error.as_deref(),
            Some("Command catalog is unavailable")
        );
        assert!(parsed_err.commands.is_empty());
    }

    #[test]
    fn filter_and_rank_commands_respects_visibility_inline_and_aliases() {
        let cmds = vec![
            AgentSlashCommand {
                name: "compact".into(),
                description: "Compact".into(),
                argument_hint: String::new(),
                kind: Some("command".into()),
                source: None,
                aliases: vec!["cmp".into()],
                menu_visible: Some(true),
                menu_aliases: Vec::new(),
            },
            AgentSlashCommand {
                name: "hidden".into(),
                description: "Hidden".into(),
                argument_hint: String::new(),
                kind: Some("command".into()),
                source: None,
                aliases: Vec::new(),
                menu_visible: Some(false),
                menu_aliases: Vec::new(),
            },
            AgentSlashCommand {
                name: "review".into(),
                description: "Review".into(),
                argument_hint: String::new(),
                kind: Some("skill".into()),
                source: Some("skill".into()),
                aliases: Vec::new(),
                menu_visible: None,
                menu_aliases: vec!["rev".into()],
            },
        ];

        // Start position hides menuVisible=false, keeps both command and skill.
        let all = filter_and_rank_commands(&cmds, "", SlashCommandPosition::Start);
        let names: Vec<&str> = all.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["compact", "review"]);

        // Inline position only shows skills.
        let inline = filter_and_rank_commands(&cmds, "", SlashCommandPosition::Inline);
        assert_eq!(inline.len(), 1);
        assert_eq!(inline[0].name, "review");

        // Alias match works.
        let by_alias = filter_and_rank_commands(&cmds, "rev", SlashCommandPosition::Start);
        assert_eq!(by_alias.len(), 1);
        assert_eq!(by_alias[0].name, "review");
    }

    #[test]
    fn parse_workspace_suggestions_keeps_files_and_directories() {
        let payload = json!({
            "directories": ["src"],
            "entries": [
                { "path": "src/main.rs", "kind": "file" },
                { "path": "src/ui", "kind": "directory" },
                { "path": "src/main.rs", "kind": "file" }
            ],
            "error": null
        });
        let parsed = parse_workspace_suggestions(&payload);
        assert!(parsed.error.is_none());
        assert_eq!(parsed.entries.len(), 2);
        assert_eq!(parsed.entries[0].kind, WorkspaceEntryKind::File);
        assert_eq!(parsed.entries[1].kind, WorkspaceEntryKind::Directory);

        // Fallback to directories when entries is empty.
        let fallback = json!({
            "directories": ["docs", "src"],
            "entries": [],
            "error": null
        });
        let parsed_fb = parse_workspace_suggestions(&fallback);
        assert_eq!(parsed_fb.entries.len(), 2);
        assert_eq!(parsed_fb.entries[0].path, "docs");
        assert_eq!(parsed_fb.entries[0].kind, WorkspaceEntryKind::Directory);
    }

    #[test]
    fn apply_replacements_preserve_surrounding_text_and_cursor() {
        let range = find_active_slash_command("/com", 4).unwrap();
        let (next, cursor) = apply_slash_command_replacement("/com", &range, "compact");
        assert_eq!(next, "/compact ");
        assert_eq!(cursor, 9);

        // Mid-string replacement does not append extra trailing space when text follows.
        let text = "/com more text";
        let range_mid = find_active_slash_command(text, 4).unwrap();
        let (next_mid, cursor_mid) = apply_slash_command_replacement(text, &range_mid, "compact");
        assert_eq!(next_mid, "/compact more text");
        assert_eq!(cursor_mid, 8);

        // File mention inserts @relative_path + space.
        let mention_text = "请看 @src/m";
        let mention = find_active_file_mention(mention_text, mention_text.len()).unwrap();
        let (next_f, cursor_f) =
            apply_file_mention_replacement(mention_text, &mention, "src/main.rs");
        assert_eq!(next_f, "请看 @src/main.rs ");
        assert_eq!(cursor_f, next_f.len());

        // Path with spaces is quoted.
        let (next_sp, _) =
            apply_file_mention_replacement("@my", &FileMentionRange { start: 0, end: 3, query: "my".into() }, "my docs/a.md");
        assert_eq!(next_sp, "@\"my docs/a.md\" ");
    }

    #[test]
    fn prompt_suggestion_reading_and_ghost_formatting() {
        assert_eq!(
            read_prompt_suggestion(&json!("  Run cargo test  ")).as_deref(),
            Some("Run cargo test")
        );
        assert!(read_prompt_suggestion(&json!("   ")).is_none());
        let too_long = "a".repeat(MAX_PROMPT_SUGGESTION_CHARS + 1);
        assert!(read_prompt_suggestion(&json!(too_long)).is_none());

        assert_eq!(prompt_suggestion_ghost("First line\nSecond line"), "First line…");
        assert_eq!(prompt_suggestion_ghost("Single line"), "Single line");
        let long_line = "x".repeat(MAX_PROMPT_GHOST_CHARS + 10);
        let ghost = prompt_suggestion_ghost(&long_line);
        assert!(ghost.ends_with('…'));
        assert_eq!(ghost.chars().count(), MAX_PROMPT_GHOST_CHARS + 1);
    }
}
