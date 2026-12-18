use serde_json::Value;

use crate::client::protocol::{TimelineEntry, TimelinePage};

/// One agent's merged display timeline.
#[derive(Debug, Clone, Default)]
pub struct Timeline {
    pub epoch: Option<String>,
    pub entries: Vec<TimelineEntry>,
    pub has_older: bool,
    pub has_newer: bool,
}

impl Timeline {
    pub fn from_page(page: TimelinePage) -> Self {
        let mut timeline = Self::default();
        timeline.apply_page(page);
        timeline
    }

    /// Merge a fetched tail/older page. A different epoch or `reset` replaces the generation.
    pub fn apply_page(&mut self, page: TimelinePage) {
        let epoch_changed = self
            .epoch
            .as_deref()
            .is_some_and(|current| !page.epoch.is_empty() && current != page.epoch);
        if self.epoch.is_none() || page.reset || epoch_changed {
            self.entries.clear();
        }
        if !page.epoch.is_empty() {
            self.epoch = Some(page.epoch);
        }
        self.has_older = page.has_older;
        self.has_newer = page.has_newer;
        for entry in page.entries {
            self.insert_entry(entry);
        }
        self.normalize();
    }

    /// Apply one live timeline item identified by its sequence number.
    /// Returns true when the epoch changed (caller may want to reload a fresh page).
    pub fn append_live(&mut self, mut entry: TimelineEntry, epoch: Option<&str>) -> bool {
        let mut reset = false;
        if let Some(epoch) = epoch.filter(|e| !e.is_empty()) {
            match self.epoch.as_deref() {
                Some(current) if current != epoch => {
                    self.entries.clear();
                    self.epoch = Some(epoch.to_owned());
                    reset = true;
                }
                None => self.epoch = Some(epoch.to_owned()),
                _ => {}
            }
        }
        if self
            .entries
            .iter()
            .any(|e| e.seq_start <= entry.seq_start && entry.seq_start <= e.seq_end)
        {
            // Already covered by a merged entry from the loaded page.
            return reset;
        }
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|e| e.seq_start == entry.seq_start)
        {
            *existing = entry;
            self.normalize();
            return reset;
        }

        // Tool lifecycle updates carry the same callId; replace the latest state in place.
        if entry.item_type() == "tool_call"
            && let Some(call_id) = entry.call_id().map(str::to_owned)
            && let Some(existing) = self
                .entries
                .iter_mut()
                .rev()
                .find(|e| e.item_type() == "tool_call" && e.call_id() == Some(call_id.as_str()))
        {
            existing.item = entry.item;
            existing.timestamp = entry.timestamp;
            existing.provider = entry.provider;
            existing.turn_id = entry.turn_id;
            existing.seq_end = existing.seq_end.max(entry.seq_end);
            existing.seq_start = existing.seq_start.min(entry.seq_start);
            self.normalize();
            return reset;
        }

        // Streaming assistant/reasoning text arrives as adjacent deltas; merge into one bubble.
        if matches!(entry.item_type(), "assistant_message" | "reasoning")
            && let Some(previous) = self.entries.last_mut()
            && previous.item_type() == entry.item_type()
            && previous.turn_id == entry.turn_id
            && entry.seq_start <= previous.seq_end.saturating_add(1)
            && entry.seq_start > previous.seq_start
        {
            let incoming = text_of(&entry.item);
            let existing = text_of(&previous.item);
            let merged = if !existing.is_empty() && incoming.starts_with(&existing) {
                incoming
            } else {
                format!("{existing}{incoming}")
            };
            set_text(&mut previous.item, merged);
            previous.timestamp = entry.timestamp;
            previous.seq_end = entry.seq_end.max(previous.seq_end);
            return reset;
        }

        let _ = &mut entry;
        self.entries.push(entry);
        self.normalize();
        reset
    }

    /// Clear entries on a replacement event; an empty epoch records the new generation.
    pub fn replace_epoch(&mut self, epoch: Option<&str>) {
        self.entries.clear();
        if let Some(epoch) = epoch.filter(|e| !e.is_empty()) {
            self.epoch = Some(epoch.to_owned());
        }
        self.has_older = false;
        self.has_newer = false;
    }

    fn insert_entry(&mut self, entry: TimelineEntry) {
        if let Some(call_id) = entry.call_id().map(str::to_owned)
            && entry.item_type() == "tool_call"
            && let Some(existing) = self
                .entries
                .iter_mut()
                .find(|e| e.item_type() == "tool_call" && e.call_id() == Some(call_id.as_str()))
        {
            *existing = TimelineEntry {
                seq_start: existing.seq_start.min(entry.seq_start),
                seq_end: existing.seq_end.max(entry.seq_end),
                ..entry
            };
            return;
        }
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|e| e.seq_start == entry.seq_start && e.seq_end == entry.seq_end)
        {
            *existing = entry;
            return;
        }
        if self
            .entries
            .iter()
            .any(|e| e.seq_start <= entry.seq_start && entry.seq_end <= e.seq_end)
        {
            // Fully covered duplicate.
            return;
        }
        self.entries.push(entry);
    }

    fn normalize(&mut self) {
        self.entries
            .sort_by_key(|entry| (entry.seq_start, entry.seq_end));
        self.entries.dedup_by(|a, b| {
            a.seq_start == b.seq_start
                && a.seq_end == b.seq_end
                && a.item == b.item
                && a.timestamp == b.timestamp
        });
        // Keep memory bounded for long-lived agents.
        const MAX_ENTRIES: usize = 2000;
        if self.entries.len() > MAX_ENTRIES {
            let drop = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(0..drop);
        }
    }
}

fn text_of(item: &Value) -> String {
    item.get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn set_text(item: &mut Value, text: String) {
    if let Some(object) = item.as_object_mut() {
        object.insert("text".to_owned(), Value::String(text));
    } else {
        *item = serde_json::json!({"type": "unknown", "text": text});
    }
}

/// Human-readable role label for a timeline item.
pub fn item_role_label(item: &Value) -> &'static str {
    match item_type(item) {
        "user_message" => "You",
        "assistant_message" => "Assistant",
        "reasoning" => "Thinking",
        "tool_call" => "Tool",
        "error" => "Error",
        "notification" => "Notice",
        "todo" => "Todo",
        "plugin" => "Plugin",
        "voice" => "Voice",
        "compaction" => "Compaction",
        _ => "Item",
    }
}

pub fn item_type(item: &Value) -> &str {
    item.get("type")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
}

/// Main text content of a timeline item; unknown item kinds degrade gracefully.
pub fn item_text(item: &Value) -> String {
    let kind = item_type(item);
    match kind {
        "user_message" | "assistant_message" | "reasoning" => item
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        "error" => item
            .get("message")
            .or_else(|| item.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("Agent error")
            .to_owned(),
        "notification" => {
            let level = item.get("level").and_then(Value::as_str).unwrap_or("info");
            let message = item
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            format!("[{level}] {message}")
        }
        "todo" => {
            let items = item.get("items").and_then(Value::as_array);
            let mut lines = Vec::new();
            if let Some(items) = items {
                for entry in items {
                    let done = entry
                        .get("completed")
                        .or_else(|| entry.get("done"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let text = entry
                        .get("content")
                        .or_else(|| entry.get("text"))
                        .or_else(|| entry.get("title"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    lines.push(format!("{} {}", if done { "[x]" } else { "[ ]" }, text));
                }
            }
            if lines.is_empty() {
                "[todo]".to_owned()
            } else {
                lines.join("\n")
            }
        }
        "tool_call" => tool_summary(item),
        "plugin" => {
            let kind = item.get("kind").and_then(Value::as_str).unwrap_or("plugin");
            format!("[plugin:{kind}]")
        }
        "voice" => "[voice]".to_owned(),
        "compaction" => "[compaction]".to_owned(),
        "unknown" => format_unknown(item),
        other => {
            if let Some(text) = item.get("text").and_then(Value::as_str) {
                text.to_owned()
            } else {
                format!("[{other}] {}", compact_json(item, 200))
            }
        }
    }
}

fn format_unknown(item: &Value) -> String {
    if let Some(text) = item.get("text").and_then(Value::as_str) {
        return format!("[unknown] {text}");
    }
    format!("[unknown] {}", compact_json(item, 200))
}

pub fn compact_json(value: &Value, max_chars: usize) -> String {
    let text = value.to_string();
    if text.chars().count() <= max_chars {
        return text;
    }
    let cut: String = text.chars().take(max_chars).collect();
    format!("{cut}…")
}

pub fn tool_name(item: &Value) -> String {
    item.get("name")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            item.get("detail")
                .and_then(|detail| detail.get("type"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "tool".to_owned())
}

pub fn tool_summary(item: &Value) -> String {
    let detail = item.get("detail");
    let detail_kind = detail
        .and_then(|d| d.get("type"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let summary = match detail_kind {
        "shell" => detail
            .and_then(|d| d.get("command"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        "read" | "edit" | "write" => detail
            .and_then(|d| d.get("filePath"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        "search" => {
            let query = detail
                .and_then(|d| d.get("query"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let path = detail
                .and_then(|d| d.get("path"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            format!("{query} {path}").trim().to_owned()
        }
        "fetch" => detail
            .and_then(|d| d.get("url"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        "sub_agent" => detail
            .and_then(|d| d.get("prompt"))
            .or_else(|| detail.and_then(|d| d.get("description")))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        "plan" | "plain_text" => detail
            .and_then(|d| d.get("text"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        "unknown" => detail
            .and_then(|d| d.get("input"))
            .map(|v| compact_json(v, 120))
            .unwrap_or_default(),
        _ => String::new(),
    };
    let name = tool_name(item);
    let status = item
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("pending");
    if summary.trim().is_empty() {
        format!("[{name}] ({status})")
    } else {
        let first_line = summary.lines().next().unwrap_or(&summary);
        format!("{name} `{}` ({status})", truncate_chars(first_line, 120))
    }
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let cut: String = text.chars().take(max_chars).collect();
    format!("{cut}…")
}

/// Detailed body lines shown when a tool call entry is expanded.
pub fn tool_detail_lines(item: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    let detail = item.get("detail");
    let kind = detail
        .and_then(|d| d.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("");
    match kind {
        "shell" => {
            if let Some(command) = detail
                .and_then(|d| d.get("command"))
                .and_then(Value::as_str)
            {
                lines.push(format!("$ {command}"));
            }
            if let Some(cwd) = detail.and_then(|d| d.get("cwd")).and_then(Value::as_str) {
                lines.push(format!("cwd: {cwd}"));
            }
            if let Some(output) = detail.and_then(|d| d.get("output")).and_then(Value::as_str) {
                lines.extend(output.lines().map(str::to_owned));
            }
            if let Some(code) = detail
                .and_then(|d| d.get("exitCode"))
                .and_then(Value::as_i64)
            {
                lines.push(format!("exit: {code}"));
            }
        }
        "read" | "edit" | "write" => {
            if let Some(path) = detail
                .and_then(|d| d.get("filePath"))
                .and_then(Value::as_str)
            {
                lines.push(format!("path: {path}"));
            }
            if let Some(content) = detail
                .and_then(|d| d.get("content"))
                .and_then(Value::as_str)
            {
                lines.extend(content.lines().map(str::to_owned));
            }
            if let Some(diff) = detail
                .and_then(|d| d.get("unifiedDiff"))
                .and_then(Value::as_str)
            {
                lines.extend(diff.lines().map(str::to_owned));
            } else {
                if let Some(old) = detail
                    .and_then(|d| d.get("oldString"))
                    .and_then(Value::as_str)
                {
                    lines.push("--- old".to_owned());
                    lines.extend(old.lines().map(|l| format!("- {l}")));
                }
                if let Some(new) = detail
                    .and_then(|d| d.get("newString"))
                    .and_then(Value::as_str)
                {
                    lines.push("+++ new".to_owned());
                    lines.extend(new.lines().map(|l| format!("+ {l}")));
                }
            }
        }
        _ => {
            if let Some(detail) = detail {
                lines.push(compact_json(detail, 2000));
            }
        }
    }
    if let Some(error) = item.get("error").and_then(Value::as_str) {
        lines.push(format!("error: {error}"));
    }
    if lines.is_empty() {
        lines.push(compact_json(item, 1000));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::protocol::TimelineEntry;
    use serde_json::json;

    fn entry(seq: u64, item: Value) -> TimelineEntry {
        TimelineEntry {
            provider: "codex".to_owned(),
            item,
            timestamp: format!("t{seq}"),
            turn_id: Some("turn".to_owned()),
            seq_start: seq,
            seq_end: seq,
        }
    }

    #[test]
    fn page_merges_sorts_dedups_and_epoch_replaces() {
        let page1 = TimelinePage {
            agent_id: "a1".to_owned(),
            epoch: "e1".to_owned(),
            has_older: true,
            entries: vec![
                entry(3, json!({"type":"assistant_message","text":"third"})),
                entry(1, json!({"type":"user_message","text":"first"})),
            ],
            ..Default::default()
        };
        let mut timeline = Timeline::from_page(page1);
        assert_eq!(timeline.entries.len(), 2);
        assert_eq!(timeline.entries[0].seq_start, 1);
        assert_eq!(timeline.entries[1].seq_start, 3);

        let page2 = TimelinePage {
            agent_id: "a1".to_owned(),
            epoch: "e1".to_owned(),
            entries: vec![
                entry(3, json!({"type":"assistant_message","text":"third"})),
                entry(5, json!({"type":"user_message","text":"fifth"})),
            ],
            ..Default::default()
        };
        timeline.apply_page(page2);
        assert_eq!(timeline.entries.len(), 3);
        assert_eq!(timeline.entries[2].seq_start, 5);

        let page3 = TimelinePage {
            agent_id: "a1".to_owned(),
            epoch: "e2".to_owned(),
            reset: true,
            entries: vec![entry(8, json!({"type":"user_message","text":"new epoch"}))],
            ..Default::default()
        };
        timeline.apply_page(page3);
        assert_eq!(timeline.epoch.as_deref(), Some("e2"));
        assert_eq!(timeline.entries.len(), 1);
        assert_eq!(item_text(&timeline.entries[0].item), "new epoch");
    }

    #[test]
    fn live_append_updates_tool_lifecycle_and_merges_streaming_text() {
        let mut timeline = Timeline::default();
        assert!(!timeline.append_live(
            entry(
                1,
                json!({"type":"tool_call","callId":"c1","name":"shell","status":"running",
                       "detail":{"type":"shell","command":"cargo test"}})
            ),
            Some("e1")
        ));
        timeline.append_live(
            entry(
                2,
                json!({"type":"tool_call","callId":"c1","name":"shell","status":"completed",
                       "detail":{"type":"shell","command":"cargo test","output":"ok"}}),
            ),
            Some("e1"),
        );
        assert_eq!(timeline.entries.len(), 1);
        assert_eq!(timeline.entries[0].item["status"], "completed");

        timeline.append_live(
            entry(3, json!({"type":"assistant_message","text":"Hel"})),
            Some("e1"),
        );
        timeline.append_live(
            entry(4, json!({"type":"assistant_message","text":"lo"})),
            Some("e1"),
        );
        assert_eq!(timeline.entries.len(), 2);
        assert_eq!(item_text(&timeline.entries[1].item), "Hello");
        assert_eq!(timeline.entries[1].seq_end, 4);

        let reset = timeline.append_live(
            entry(9, json!({"type":"user_message","text":"fresh"})),
            Some("e2"),
        );
        assert!(reset);
        assert_eq!(timeline.entries.len(), 1);
        assert_eq!(item_text(&timeline.entries[0].item), "fresh");
    }

    #[test]
    fn formats_known_and_unknown_items_without_panicking() {
        assert_eq!(
            item_role_label(&json!({"type":"user_message","text":"hi"})),
            "You"
        );
        let tool = json!({"type":"tool_call","callId":"c","name":"read_file",
            "status":"ok","detail":{"type":"read","filePath":"src/auth.rs"}});
        assert!(tool_summary(&tool).contains("read_file"));
        assert!(tool_summary(&tool).contains("src/auth.rs"));
        let lines = tool_detail_lines(&tool);
        assert!(lines.iter().any(|l| l.contains("src/auth.rs")));

        let unknown = json!({"type":"mystery_kind","foo":"bar"});
        assert_eq!(item_role_label(&unknown), "Item");
        assert!(item_text(&unknown).starts_with("[mystery_kind]"));
        assert!(item_text(&json!({"type":"error","message":"boom"})).contains("boom"));
        assert!(
            item_text(&json!({"type":"notification","level":"warning","message":"careful"}))
                .contains("careful")
        );
    }
}
