use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::ops::Range;

use chrono::{DateTime, Local};
use serde_json::Value;

use crate::client::protocol::{TimelineEntry, TimelinePage};

/// One agent's merged display timeline.
#[derive(Debug, Clone, Default)]
pub struct Timeline {
    pub epoch: Option<String>,
    pub entries: Vec<TimelineEntry>,
    pub has_older: bool,
    pub has_newer: bool,
    /// Bumped when the visible timeline content changes so render caches know
    /// when entry content (not just length) has changed.
    pub revision: u64,
    /// Content hash per entry, kept in lockstep with `entries` by timeline
    /// mutations so render blocks can be reused without re-hashing history.
    pub entry_versions: Vec<u64>,
    /// `revision` at which `entry_versions` was last synchronized. Direct
    /// entry edits (tests) leave this stale and fall back to hashing.
    pub entry_versions_revision: u64,
}

fn entry_content_version(entry: &TimelineEntry) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    entry.provider.hash(&mut hasher);
    entry.item.hash(&mut hasher);
    entry.timestamp.hash(&mut hasher);
    entry.turn_id.hash(&mut hasher);
    entry.seq_start.hash(&mut hasher);
    entry.seq_end.hash(&mut hasher);
    hasher.finish()
}

fn same_entries(a: &TimelineEntry, b: &TimelineEntry) -> bool {
    a.seq_start == b.seq_start
        && a.seq_end == b.seq_end
        && a.item == b.item
        && a.timestamp == b.timestamp
}

impl Timeline {
    pub fn from_page(page: TimelinePage) -> Self {
        let mut timeline = Self::default();
        timeline.apply_page(page);
        timeline
    }

    fn ensure_entry_versions(&mut self) {
        if self.entry_versions.len() != self.entries.len()
            || self.entry_versions_revision != self.revision
        {
            self.entry_versions = self.entries.iter().map(entry_content_version).collect();
            self.entry_versions_revision = self.revision;
        }
    }

    /// Whether per-entry content versions can be trusted without hashing.
    pub fn versions_are_current(&self) -> bool {
        self.entry_versions.len() == self.entries.len()
            && self.entry_versions_revision == self.revision
    }

    /// Content version of one entry: cached token in normal operation, or a
    /// one-off content hash when entries were mutated directly.
    pub fn entry_version_at(&self, index: usize) -> u64 {
        if self.versions_are_current() {
            self.entry_versions[index]
        } else {
            self.entries
                .get(index)
                .map(entry_content_version)
                .unwrap_or(0)
        }
    }

    fn finish_change(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.entry_versions_revision = self.revision;
    }

    /// Merge a fetched tail/older page. A different epoch or `reset` replaces the generation.
    pub fn apply_page(&mut self, page: TimelinePage) {
        self.ensure_entry_versions();
        let epoch_changed = self
            .epoch
            .as_deref()
            .is_some_and(|current| !page.epoch.is_empty() && current != page.epoch);
        if self.epoch.is_none() || page.reset || epoch_changed {
            self.entries.clear();
            self.entry_versions.clear();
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
        self.finish_change();
    }

    /// Apply one live timeline item identified by its sequence number.
    /// Returns true when the epoch changed (caller may want to reload a fresh page).
    pub fn append_live(&mut self, mut entry: TimelineEntry, epoch: Option<&str>) -> bool {
        self.ensure_entry_versions();
        let mut reset = false;
        let mut changed = false;
        if let Some(epoch) = epoch.filter(|e| !e.is_empty()) {
            match self.epoch.as_deref() {
                Some(current) if current != epoch => {
                    if !self.entries.is_empty() {
                        self.entries.clear();
                        self.entry_versions.clear();
                        changed = true;
                    }
                    self.epoch = Some(epoch.to_owned());
                    reset = true;
                }
                None => {
                    self.epoch = Some(epoch.to_owned());
                }
                _ => {}
            }
        }
        if self.entries.iter().any(|e| covers_entry(e, &entry)) {
            // Already covered by a merged entry from the loaded page.
            if changed {
                self.finish_change();
            }
            return reset;
        }
        if let Some(index) = self
            .entries
            .iter()
            .position(|e| e.seq_start == entry.seq_start)
        {
            if self.entries[index] != entry {
                self.entry_versions[index] = entry_content_version(&entry);
                self.entries[index] = entry;
                self.normalize();
                changed = true;
            }
            if changed {
                self.finish_change();
            }
            return reset;
        }

        // Tool lifecycle updates carry the same callId; replace the latest state in place.
        if entry.item_type() == "tool_call"
            && let Some(call_id) = entry.call_id().map(str::to_owned)
            && let Some(index) = self.entries.iter().rposition(|e| {
                e.item_type() == "tool_call" && e.call_id() == Some(call_id.as_str())
            })
        {
            let existing = &self.entries[index];
            let next = TimelineEntry {
                provider: entry.provider.clone(),
                item: entry.item.clone(),
                timestamp: entry.timestamp.clone(),
                turn_id: entry.turn_id.clone(),
                seq_start: existing.seq_start.min(entry.seq_start),
                seq_end: existing.seq_end.max(entry.seq_end),
            };
            if *existing != next {
                self.entry_versions[index] = entry_content_version(&next);
                self.entries[index] = next;
                self.normalize();
                changed = true;
            }
            if changed {
                self.finish_change();
            }
            return reset;
        }

        // Streaming assistant/reasoning text arrives as adjacent deltas; merge into one bubble.
        if matches!(entry.item_type(), "assistant_message" | "reasoning")
            && self.entries.last().is_some_and(|previous| {
                previous.item_type() == entry.item_type()
                    && previous.turn_id == entry.turn_id
                    && entry.seq_start <= previous.seq_end.saturating_add(1)
                    && entry.seq_start > previous.seq_start
            })
        {
            let index = self.entries.len() - 1;
            let previous = &self.entries[index];
            let incoming = text_of(&entry.item);
            let existing = text_of(&previous.item);
            let merged = if !existing.is_empty() && incoming.starts_with(&existing) {
                incoming
            } else {
                format!("{existing}{incoming}")
            };
            let next_seq_end = entry.seq_end.max(previous.seq_end);
            if merged != existing
                || previous.timestamp != entry.timestamp
                || previous.seq_end != next_seq_end
            {
                set_text(&mut self.entries[index].item, merged);
                self.entries[index].timestamp = entry.timestamp;
                self.entries[index].seq_end = next_seq_end;
                self.entry_versions[index] = entry_content_version(&self.entries[index]);
                changed = true;
            }
            if changed {
                self.finish_change();
            }
            return reset;
        }

        let _ = &mut entry;
        self.entry_versions.push(entry_content_version(&entry));
        self.entries.push(entry);
        self.normalize();
        changed = true;
        if changed {
            self.finish_change();
        }
        reset
    }

    /// Clear entries on a replacement event; an empty epoch records the new generation.
    pub fn replace_epoch(&mut self, epoch: Option<&str>) {
        self.entries.clear();
        self.entry_versions.clear();
        if let Some(epoch) = epoch.filter(|e| !e.is_empty()) {
            self.epoch = Some(epoch.to_owned());
        }
        self.has_older = false;
        self.has_newer = false;
        self.finish_change();
    }

    fn insert_entry(&mut self, entry: TimelineEntry) {
        if self.entry_versions.len() != self.entries.len() {
            self.ensure_entry_versions();
        }
        if let Some(call_id) = entry.call_id().map(str::to_owned)
            && entry.item_type() == "tool_call"
            && let Some(index) = self
                .entries
                .iter()
                .position(|e| e.item_type() == "tool_call" && e.call_id() == Some(call_id.as_str()))
        {
            let existing = &self.entries[index];
            let merged = TimelineEntry {
                seq_start: existing.seq_start.min(entry.seq_start),
                seq_end: existing.seq_end.max(entry.seq_end),
                ..entry
            };
            self.entry_versions[index] = entry_content_version(&merged);
            self.entries[index] = merged;
            return;
        }
        if let Some(index) = self
            .entries
            .iter()
            .position(|e| e.seq_start == entry.seq_start && e.seq_end == entry.seq_end)
        {
            self.entry_versions[index] = entry_content_version(&entry);
            self.entries[index] = entry;
            return;
        }
        if self.entries.iter().any(|e| covers_entry(e, &entry)) {
            // Fully covered duplicate.
            return;
        }
        self.entry_versions.push(entry_content_version(&entry));
        self.entries.push(entry);
    }

    fn normalize(&mut self) {
        if self.entry_versions.len() != self.entries.len() {
            self.entry_versions = self.entries.iter().map(entry_content_version).collect();
        }
        let sorted = self.entries.windows(2).all(|pair| {
            (pair[0].seq_start, pair[0].seq_end) <= (pair[1].seq_start, pair[1].seq_end)
        });
        if !sorted {
            let mut paired: Vec<(TimelineEntry, u64)> = self
                .entries
                .drain(..)
                .zip(self.entry_versions.drain(..))
                .collect();
            paired.sort_by_key(|(entry, _)| (entry.seq_start, entry.seq_end));
            for (entry, version) in paired {
                self.entries.push(entry);
                self.entry_versions.push(version);
            }
        }
        if self
            .entries
            .windows(2)
            .any(|pair| same_entries(&pair[0], &pair[1]))
        {
            let mut deduped_entries = Vec::with_capacity(self.entries.len());
            let mut deduped_versions = Vec::with_capacity(self.entries.len());
            for (entry, version) in self.entries.drain(..).zip(self.entry_versions.drain(..)) {
                if deduped_entries
                    .last()
                    .is_some_and(|previous| same_entries(previous, &entry))
                {
                    continue;
                }
                deduped_entries.push(entry);
                deduped_versions.push(version);
            }
            self.entries = deduped_entries;
            self.entry_versions = deduped_versions;
        }
        // Keep memory bounded for long-lived agents.
        const MAX_ENTRIES: usize = 2000;
        if self.entries.len() > MAX_ENTRIES {
            let drop = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(0..drop);
            self.entry_versions.drain(0..drop);
        }
    }
}

/// End time and optional duration for one completed assistant turn, derived
/// from the timeline entry timestamps with the same turn-boundary semantics as
/// ait's `deriveStreamTurnTiming`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TurnEndMeta {
    /// Local wall-clock completion time (`HH:MM`).
    pub end_time: String,
    /// Human-readable elapsed duration from the turn's user message, when known.
    pub duration: Option<String>,
}

impl TurnEndMeta {
    pub fn full_text(&self) -> String {
        match &self.duration {
            Some(duration) => format!("{duration} · {}", self.end_time),
            None => self.end_time.clone(),
        }
    }
}

fn parse_entry_time(timestamp: &str) -> Option<DateTime<Local>> {
    let timestamp = timestamp.trim();
    if timestamp.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(timestamp)
        .ok()
        .map(|time| time.with_timezone(&Local))
}

/// Format an ISO-8601 timestamp as local wall-clock `HH:MM`; invalid or empty
/// timestamps yield `None`.
pub fn format_local_hhmm(timestamp: &str) -> Option<String> {
    parse_entry_time(timestamp).map(|time| time.format("%H:%M").to_string())
}

/// Mirrors ait `formatDuration`: whole seconds under a minute, then `2m 12s`
/// and `1h 5m`.
pub fn format_turn_duration(duration_ms: i64) -> String {
    let total_seconds = duration_ms.max(0) / 1000;
    if total_seconds < 60 {
        return format!("{total_seconds}s");
    }
    let total_minutes = total_seconds / 60;
    if total_minutes < 60 {
        let seconds = total_seconds % 60;
        return if seconds == 0 {
            format!("{total_minutes}m")
        } else {
            format!("{total_minutes}m {seconds}s")
        };
    }
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;
    if minutes == 0 {
        format!("{hours}h")
    } else {
        format!("{hours}h {minutes}m")
    }
}

fn continues_turn(previous: &TimelineEntry, next: &TimelineEntry) -> bool {
    let previous_kind = previous.item_type();
    let next_kind = next.item_type();
    if previous_kind == "voice" || next_kind == "voice" {
        return false;
    }
    let previous_turn = previous
        .turn_id
        .as_deref()
        .map(str::trim)
        .filter(|turn| !turn.is_empty());
    let next_turn = next
        .turn_id
        .as_deref()
        .map(str::trim)
        .filter(|turn| !turn.is_empty());
    if let (Some(previous_turn), Some(next_turn)) = (previous_turn, next_turn) {
        return previous_turn == next_turn;
    }
    next_kind != "user_message"
}

fn close_turn(
    result: &mut [Option<TurnEndMeta>],
    assistant_idxs: &[usize],
    last_at: Option<&DateTime<Local>>,
    user_at: Option<&DateTime<Local>>,
) {
    let Some(last_at) = last_at else {
        return;
    };
    if assistant_idxs.is_empty() {
        return;
    }
    let end_time = last_at.format("%H:%M").to_string();
    let duration = user_at.and_then(|user_at| {
        let duration_ms = (*last_at - *user_at).num_milliseconds();
        (duration_ms >= 0).then(|| format_turn_duration(duration_ms))
    });
    for &index in assistant_idxs {
        if let Some(slot) = result.get_mut(index) {
            *slot = Some(TurnEndMeta {
                end_time: end_time.clone(),
                duration: duration.clone(),
            });
        }
    }
}

/// Compute completion metadata per assistant message index. The final open
/// turn is left without timing while the Agent is running, matching ait's
/// in-flight turn footer. Missing/invalid timestamps simply hide the label.
pub fn assistant_turn_end_meta(
    entries: &[TimelineEntry],
    running: bool,
) -> Vec<Option<TurnEndMeta>> {
    let mut result = vec![None; entries.len()];
    let mut user_at: Option<DateTime<Local>> = None;
    let mut last_at: Option<DateTime<Local>> = None;
    let mut assistant_idxs: Vec<usize> = Vec::new();
    let mut previous: Option<&TimelineEntry> = None;
    for (index, entry) in entries.iter().enumerate() {
        let starts_new_turn = previous.is_none_or(|previous| !continues_turn(previous, entry));
        if starts_new_turn {
            close_turn(
                &mut result,
                &assistant_idxs,
                last_at.as_ref(),
                user_at.as_ref(),
            );
            user_at = (entry.item_type() == "user_message")
                .then(|| parse_entry_time(&entry.timestamp))
                .flatten();
            last_at = None;
            assistant_idxs.clear();
        }
        if let Some(time) = parse_entry_time(&entry.timestamp) {
            last_at = Some(time);
        }
        if entry.item_type() == "assistant_message" {
            assistant_idxs.push(index);
        }
        previous = Some(entry);
    }
    if !running {
        close_turn(
            &mut result,
            &assistant_idxs,
            last_at.as_ref(),
            user_at.as_ref(),
        );
    }
    result
}

fn text_of(item: &Value) -> String {
    item.get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn message_id_of(item: &Value) -> Option<&str> {
    item.get("messageId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

/// Whether `existing` already covers `incoming` as a duplicate or merged sub-range.
///
/// Lifecycle items such as `tool_call` can span across unrelated messages (for example a
/// background command starting at seq 377 and completing at seq 384 while an
/// `assistant_message` occupies 378..=383), so range containment alone must never drop
/// a different item.
fn covers_entry(existing: &TimelineEntry, incoming: &TimelineEntry) -> bool {
    if existing.seq_start > incoming.seq_start || incoming.seq_end > existing.seq_end {
        return false;
    }
    if existing.item_type() != incoming.item_type() {
        return false;
    }
    if existing.item_type() == "tool_call" {
        return existing.call_id().is_some() && existing.call_id() == incoming.call_id();
    }
    let existing_msg_id = message_id_of(&existing.item);
    let incoming_msg_id = message_id_of(&incoming.item);
    if existing_msg_id.is_some() || incoming_msg_id.is_some() {
        return existing_msg_id == incoming_msg_id;
    }
    existing.turn_id == incoming.turn_id
}

fn set_text(item: &mut Value, text: String) {
    if let Some(object) = item.as_object_mut() {
        object.insert("text".to_owned(), Value::String(text));
    } else {
        *item = serde_json::json!({"type": "unknown", "text": text});
    }
}

/// Timeline display mode. `All` keeps the original full stream; `Conversation`
/// shows only conversation messages and key events, folding process runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimelineMode {
    #[default]
    All,
    Conversation,
}

impl TimelineMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::All => Self::Conversation,
            Self::Conversation => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Conversation => "对话",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemCategory {
    Conversation,
    KeyEvent,
    Process,
}

/// Single source of truth for how a timeline item behaves in conversation view.
pub fn item_category(kind: &str) -> ItemCategory {
    match kind {
        "user_message" | "assistant_message" => ItemCategory::Conversation,
        "error"
        | "notification"
        | "permission_request"
        | "permission_requested"
        | "turn_failed"
        | "turn_canceled"
        | "turn_cancelled" => ItemCategory::KeyEvent,
        _ => ItemCategory::Process,
    }
}

/// Which clickable timeline row a rendered line belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineLineTarget {
    Entry { index: usize, is_tool: bool },
    Collapsed { start: usize, end: usize },
}

/// One projected timeline row. Indices always refer to the original
/// `Timeline.entries` slice; projection never mutates the timeline itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Item(usize),
    Collapsed {
        range: Range<usize>,
        summary: String,
    },
}

/// Stable identity of a folded process segment (anchored on its first entry).
/// Expansion state is stored in `TimelineView.expanded` under this key.
pub fn collapsed_segment_key(entries: &[TimelineEntry], start: usize) -> String {
    match entries.get(start) {
        Some(entry) => format!("process:{}", entry.entry_key()),
        None => format!("process:{start}"),
    }
}

/// Whether an entry's default appearance preference expands it unless the
/// user explicitly toggled it. `expanded` stores the toggled key: for
/// default-collapsed entries membership means expanded; for default-expanded
/// entries membership means manually collapsed.
pub fn entry_is_expanded(
    entry: &TimelineEntry,
    auto_expand_reasoning: bool,
    tool_call_detail_level: crate::settings::ToolCallDetailLevel,
    expanded: &HashSet<String>,
) -> bool {
    let default_expanded = match item_type(&entry.item) {
        "reasoning" => auto_expand_reasoning,
        "tool_call" => tool_call_detail_level == crate::settings::ToolCallDetailLevel::Detailed,
        _ => false,
    };
    let toggled = expanded.contains(&entry.entry_key());
    if default_expanded { !toggled } else { toggled }
}

fn process_categories(kind: &str) -> ProcessKind {
    match kind {
        "tool_call" => ProcessKind::ToolCall,
        "reasoning" => ProcessKind::Reasoning,
        "todo" => ProcessKind::Todo,
        "compaction" => ProcessKind::Compaction,
        "plugin" => ProcessKind::Plugin,
        "voice" => ProcessKind::Voice,
        _ => ProcessKind::Other,
    }
}

enum ProcessKind {
    ToolCall,
    Reasoning,
    Todo,
    Compaction,
    Plugin,
    Voice,
    Other,
}

fn tool_brief_detail(item: &Value) -> String {
    let detail = item.get("detail");
    let kind = detail
        .and_then(|d| d.get("type"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let raw = match kind {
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
            .map(|value| compact_json(value, 48))
            .unwrap_or_default(),
        _ => String::new(),
    };
    let first_line = raw.lines().next().unwrap_or_default();
    truncate_chars(first_line, 60)
}

/// One-line status for the latest process entry while the agent is running.
pub fn latest_process_status(entry: &TimelineEntry) -> String {
    let kind = item_type(&entry.item);
    match kind {
        "tool_call" => {
            let name = tool_name(&entry.item);
            let detail = tool_brief_detail(&entry.item);
            if detail.is_empty() {
                format!("运行中: {name}")
            } else {
                format!("运行中: {name} {detail}")
            }
        }
        "reasoning" => {
            let compact = item_text(&entry.item)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if compact.is_empty() {
                "运行中: 思考中".to_owned()
            } else {
                format!("运行中: 思考 {}", truncate_chars(&compact, 40))
            }
        }
        "todo" => "运行中: 更新待办".to_owned(),
        "compaction" => "运行中: 压缩上下文".to_owned(),
        "plugin" => "运行中: 插件处理".to_owned(),
        "voice" => "运行中: 语音处理".to_owned(),
        _ => "运行中: 处理中".to_owned(),
    }
}

fn process_summary(entries: &[TimelineEntry], range: Range<usize>, running: bool) -> String {
    let (mut tools, mut thinking, mut todos, mut compactions, mut plugins, mut voices, mut other) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    for entry in &entries[range.clone()] {
        match process_categories(item_type(&entry.item)) {
            ProcessKind::ToolCall => tools += 1,
            ProcessKind::Reasoning => thinking += 1,
            ProcessKind::Todo => todos += 1,
            ProcessKind::Compaction => compactions += 1,
            ProcessKind::Plugin => plugins += 1,
            ProcessKind::Voice => voices += 1,
            ProcessKind::Other => other += 1,
        }
    }
    let mut parts = Vec::new();
    if tools > 0 {
        parts.push(format!("{tools} 个工具调用"));
    }
    if thinking > 0 {
        parts.push(format!("{thinking} 段思考"));
    }
    if todos > 0 {
        parts.push(format!("{todos} 个待办"));
    }
    if compactions > 0 {
        parts.push(format!("{compactions} 次上下文压缩"));
    }
    if plugins > 0 {
        parts.push(format!("{plugins} 个插件事件"));
    }
    if voices > 0 {
        parts.push(format!("{voices} 条语音"));
    }
    if other > 0 {
        parts.push(format!("{other} 个过程条目"));
    }
    if parts.is_empty() {
        parts.push("0 个过程条目".to_owned());
    }
    let mut summary = format!("⋯ {}", parts.join(" · "));
    if running
        && range.end == entries.len()
        && let Some(last) = entries.get(range.end.saturating_sub(1))
    {
        summary.push_str(" · ");
        summary.push_str(&latest_process_status(last));
    }
    summary
}

fn project_range(
    entries: &[TimelineEntry],
    start: usize,
    end: usize,
    mode: TimelineMode,
    running: bool,
) -> Vec<Row> {
    let mut rows = Vec::new();
    if mode == TimelineMode::All {
        rows.extend((start..end).map(Row::Item));
        return rows;
    }
    let mut index = start;
    while index < end {
        if item_category(item_type(&entries[index].item)) == ItemCategory::Process {
            let seg_start = index;
            while index < end
                && item_category(item_type(&entries[index].item)) == ItemCategory::Process
            {
                index += 1;
            }
            let range = seg_start..index;
            let summary = process_summary(entries, range.clone(), running);
            rows.push(Row::Collapsed { range, summary });
        } else {
            rows.push(Row::Item(index));
            index += 1;
        }
    }
    rows
}

/// Project original timeline entries into render rows (pure, no mutation).
pub fn project_rows(entries: &[TimelineEntry], mode: TimelineMode, running: bool) -> Vec<Row> {
    project_range(entries, 0, entries.len(), mode, running)
}

/// Incremental projection cache. Prefix rows before the last user message are
/// reused; only the last turn is recomputed on streaming updates.
#[derive(Debug, Clone, Default)]
pub struct ProjectionCache {
    mode: Option<TimelineMode>,
    prefix_len: usize,
    prefix_rows_len: usize,
    first_key: Option<String>,
    rows: Vec<Row>,
}

impl ProjectionCache {
    pub fn rows(&mut self, entries: &[TimelineEntry], mode: TimelineMode, running: bool) -> &[Row] {
        let turn_start = entries
            .iter()
            .rposition(|entry| item_type(&entry.item) == "user_message")
            .unwrap_or(0);
        let first_key = entries.first().map(TimelineEntry::entry_key);
        let valid = self.mode == Some(mode)
            && self.prefix_len <= turn_start
            && self.prefix_len <= entries.len()
            && self.prefix_rows_len <= self.rows.len()
            && self.first_key == first_key;
        if !valid {
            self.mode = Some(mode);
            self.prefix_len = 0;
            self.prefix_rows_len = 0;
            self.first_key = first_key;
            self.rows.clear();
        }
        if self.prefix_len < turn_start {
            self.rows.truncate(self.prefix_rows_len);
            let extra = project_range(entries, self.prefix_len, turn_start, mode, false);
            self.rows.extend(extra);
            self.prefix_rows_len = self.rows.len();
            self.prefix_len = turn_start;
        }
        self.rows.truncate(self.prefix_rows_len);
        self.rows.extend(project_range(
            entries,
            turn_start,
            entries.len(),
            mode,
            running,
        ));
        &self.rows
    }

    #[cfg(test)]
    fn cached_prefix_len(&self) -> usize {
        self.prefix_len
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
    fn spanning_tool_call_does_not_drop_nested_messages_or_parallel_tools() {
        let spanning_tool = TimelineEntry {
            provider: "antigravity".to_owned(),
            item: json!({"type":"tool_call","callId":"call_bg","name":"run_command","status":"completed"}),
            timestamp: "2026-12-20T02:51:08Z".to_owned(),
            turn_id: Some("t1".to_owned()),
            seq_start: 377,
            seq_end: 384,
        };
        let nested_assistant = TimelineEntry {
            provider: "antigravity".to_owned(),
            item: json!({"type":"assistant_message","text":"正在运行测试","messageId":"m1"}),
            timestamp: "2026-12-20T02:50:12Z".to_owned(),
            turn_id: Some("t1".to_owned()),
            seq_start: 378,
            seq_end: 383,
        };
        let parallel_tool = TimelineEntry {
            provider: "antigravity".to_owned(),
            item: json!({"type":"tool_call","callId":"call_other","name":"read_file","status":"completed"}),
            timestamp: "2026-12-20T02:50:15Z".to_owned(),
            turn_id: Some("t1".to_owned()),
            seq_start: 379,
            seq_end: 380,
        };

        // Loading a projected page where tool_call spans 377..=384 must keep 378..=383 and 379..=380.
        let mut timeline = Timeline::from_page(TimelinePage {
            agent_id: "a1".to_owned(),
            epoch: "e1".to_owned(),
            entries: vec![
                spanning_tool.clone(),
                nested_assistant.clone(),
                parallel_tool.clone(),
            ],
            ..Default::default()
        });
        assert_eq!(timeline.entries.len(), 3);
        assert_eq!(item_text(&timeline.entries[1].item), "正在运行测试");
        assert_eq!(timeline.entries[2].call_id(), Some("call_other"));

        // A duplicate sub-range delta for the same assistant message is still ignored.
        timeline.append_live(
            TimelineEntry {
                provider: "antigravity".to_owned(),
                item: json!({"type":"assistant_message","text":"正在运行","messageId":"m1"}),
                timestamp: "2026-12-20T02:50:12Z".to_owned(),
                turn_id: Some("t1".to_owned()),
                seq_start: 380,
                seq_end: 380,
            },
            Some("e1"),
        );
        assert_eq!(timeline.entries.len(), 3);

        // Live append of a distinct assistant message whose seq falls inside a spanning tool_call is kept.
        let mut live_timeline = Timeline::from_page(TimelinePage {
            agent_id: "a1".to_owned(),
            epoch: "e1".to_owned(),
            entries: vec![spanning_tool],
            ..Default::default()
        });
        live_timeline.append_live(nested_assistant, Some("e1"));
        assert_eq!(live_timeline.entries.len(), 2);
        assert_eq!(item_text(&live_timeline.entries[1].item), "正在运行测试");
    }

    #[test]
    fn live_mutations_bump_revision_only_on_real_changes_and_keep_versions_aligned() {
        let mut timeline = Timeline::default();
        timeline.append_live(
            entry(1, json!({"type":"user_message","text":"hi"})),
            Some("e1"),
        );
        let rev = timeline.revision;
        assert!(timeline.versions_are_current());

        // Exact duplicate does not invalidate render caches.
        timeline.append_live(
            entry(1, json!({"type":"user_message","text":"hi"})),
            Some("e1"),
        );
        assert_eq!(timeline.revision, rev);
        assert!(timeline.versions_are_current());

        // Tool lifecycle updates only bump revision when something changed.
        timeline.append_live(
            entry(
                2,
                json!({"type":"tool_call","callId":"c1","name":"sh","status":"running"}),
            ),
            Some("e1"),
        );
        let rev = timeline.revision;
        timeline.append_live(
            entry(
                2,
                json!({"type":"tool_call","callId":"c1","name":"sh","status":"running"}),
            ),
            Some("e1"),
        );
        assert_eq!(timeline.revision, rev);
        timeline.append_live(
            entry(
                3,
                json!({"type":"tool_call","callId":"c1","name":"sh","status":"completed"}),
            ),
            Some("e1"),
        );
        assert!(timeline.revision > rev);

        // Out-of-order delivery still sorts and keeps versions aligned.
        timeline.append_live(
            entry(5, json!({"type":"user_message","text":"late"})),
            Some("e1"),
        );
        timeline.append_live(
            entry(4, json!({"type":"assistant_message","text":"mid"})),
            Some("e1"),
        );
        assert_eq!(
            timeline
                .entries
                .iter()
                .map(|e| e.seq_start)
                .collect::<Vec<_>>(),
            vec![1, 2, 4, 5]
        );
        assert!(timeline.versions_are_current());
        assert_eq!(timeline.entry_versions.len(), timeline.entries.len());

        // 2000-entry truncation drops versions in lockstep.
        let mut long = Timeline::default();
        for seq in 1..=2005 {
            long.append_live(
                entry(seq, json!({"type":"user_message","text":format!("m{seq}")})),
                Some("e1"),
            );
        }
        assert_eq!(long.entries.len(), 2000);
        assert_eq!(long.entries.first().map(|e| e.seq_start), Some(6));
        assert!(long.versions_are_current());
        assert_eq!(long.entry_versions.len(), 2000);

        // Epoch replacement clears entries and versions together.
        long.append_live(
            entry(3000, json!({"type":"user_message","text":"new"})),
            Some("e2"),
        );
        assert_eq!(long.epoch.as_deref(), Some("e2"));
        assert_eq!(long.entries.len(), 1);
        assert!(long.versions_are_current());
        assert_eq!(long.entry_versions.len(), 1);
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

    #[test]
    fn classifies_all_known_item_types() {
        for kind in ["user_message", "assistant_message"] {
            assert_eq!(item_category(kind), ItemCategory::Conversation, "{kind}");
        }
        for kind in [
            "error",
            "notification",
            "permission_request",
            "permission_requested",
            "turn_failed",
            "turn_canceled",
            "turn_cancelled",
        ] {
            assert_eq!(item_category(kind), ItemCategory::KeyEvent, "{kind}");
        }
        for kind in [
            "tool_call",
            "reasoning",
            "todo",
            "compaction",
            "plugin",
            "voice",
            "unknown",
            "mystery_kind",
        ] {
            assert_eq!(item_category(kind), ItemCategory::Process, "{kind}");
        }
    }

    #[test]
    fn projects_mixed_sequence_into_conversation_rows() {
        let entries = vec![
            entry(1, json!({"type":"user_message","text":"hi"})),
            entry(2, json!({"type":"reasoning","text":"check"})),
            entry(
                3,
                json!({"type":"tool_call","callId":"c1","name":"Bash","status":"completed",
                       "detail":{"type":"shell","command":"cargo test"}}),
            ),
            entry(
                4,
                json!({"type":"tool_call","callId":"c2","name":"Read","status":"completed",
                       "detail":{"type":"read","filePath":"src/lib.rs"}}),
            ),
            entry(5, json!({"type":"assistant_message","text":"done"})),
            entry(6, json!({"type":"error","message":"boom"})),
            entry(7, json!({"type":"user_message","text":"again"})),
            entry(8, json!({"type":"todo","items":[]})),
            entry(9, json!({"type":"compaction","status":"completed"})),
            entry(10, json!({"type":"assistant_message","text":"ok"})),
        ];

        let rows = project_rows(&entries, TimelineMode::Conversation, false);
        assert_eq!(
            rows,
            vec![
                Row::Item(0),
                Row::Collapsed {
                    range: 1..4,
                    summary: "⋯ 2 个工具调用 · 1 段思考".to_owned(),
                },
                Row::Item(4),
                Row::Item(5),
                Row::Item(6),
                Row::Collapsed {
                    range: 7..9,
                    summary: "⋯ 1 个待办 · 1 次上下文压缩".to_owned(),
                },
                Row::Item(9),
            ]
        );

        let all_rows = project_rows(&entries, TimelineMode::All, false);
        assert_eq!(
            all_rows,
            (0..entries.len()).map(Row::Item).collect::<Vec<_>>()
        );
    }

    #[test]
    fn projection_shows_running_status_for_trailing_process_segment() {
        let entries = vec![
            entry(1, json!({"type":"user_message","text":"run tests"})),
            entry(2, json!({"type":"assistant_message","text":"starting"})),
            entry(
                3,
                json!({"type":"tool_call","callId":"c1","name":"Bash","status":"running",
                       "detail":{"type":"shell","command":"cargo test"}}),
            ),
        ];
        let rows = project_rows(&entries, TimelineMode::Conversation, true);
        assert_eq!(
            rows.last(),
            Some(&Row::Collapsed {
                range: 2..3,
                summary: "⋯ 1 个工具调用 · 运行中: Bash cargo test".to_owned(),
            })
        );
        let idle_rows = project_rows(&entries, TimelineMode::Conversation, false);
        let Some(Row::Collapsed { summary, .. }) = idle_rows.last() else {
            panic!("expected collapsed row");
        };
        assert!(!summary.contains("运行中"));

        // A process run followed by a key event is not the trailing segment.
        let mut with_error = entries.clone();
        with_error.push(entry(4, json!({"type":"error","message":"cancelled"})));
        let rows = project_rows(&with_error, TimelineMode::Conversation, true);
        let Some(Row::Collapsed { summary, .. }) = rows.get(2) else {
            panic!("expected collapsed row");
        };
        assert!(!summary.contains("运行中"));
    }

    #[test]
    fn collapsed_segment_expansion_key_stays_stable_as_segment_grows() {
        let mut entries = vec![
            entry(1, json!({"type":"user_message","text":"hi"})),
            entry(2, json!({"type":"reasoning","text":"think"})),
            entry(
                3,
                json!({"type":"tool_call","callId":"c1","name":"Bash","status":"running",
                       "detail":{"type":"shell","command":"cargo test"}}),
            ),
        ];
        let rows = project_rows(&entries, TimelineMode::Conversation, false);
        let Row::Collapsed { range, .. } = &rows[1] else {
            panic!("expected collapsed row");
        };
        let key = collapsed_segment_key(&entries, range.start);
        assert_eq!(key, "process:seq:2");
        let mut expanded = std::collections::HashSet::new();
        expanded.insert(key.clone());

        entries.push(entry(
            4,
            json!({"type":"tool_call","callId":"c2","name":"Read","status":"running",
                   "detail":{"type":"read","filePath":"src/lib.rs"}}),
        ));
        let rows = project_rows(&entries, TimelineMode::Conversation, false);
        let Row::Collapsed { range, summary } = &rows[1] else {
            panic!("expected collapsed row");
        };
        assert_eq!(range, &(1..4));
        assert!(summary.contains("2 个工具调用"));
        assert_eq!(collapsed_segment_key(&entries, range.start), key);
        assert!(expanded.contains(&collapsed_segment_key(&entries, range.start)));
        expanded.remove(&key);
        assert!(expanded.is_empty());
    }

    #[test]
    fn projection_cache_reuses_prefix_and_recomputes_last_turn() {
        let mut entries = vec![
            entry(1, json!({"type":"user_message","text":"first"})),
            entry(
                2,
                json!({"type":"tool_call","callId":"c1","name":"Bash","status":"running",
                       "detail":{"type":"shell","command":"ls"}}),
            ),
            entry(3, json!({"type":"assistant_message","text":"done"})),
            entry(4, json!({"type":"user_message","text":"second"})),
            entry(
                5,
                json!({"type":"tool_call","callId":"c2","name":"Bash","status":"running",
                       "detail":{"type":"shell","command":"pwd"}}),
            ),
        ];
        let mut cache = ProjectionCache::default();
        let rows = cache
            .rows(&entries, TimelineMode::Conversation, false)
            .to_vec();
        assert_eq!(cache.cached_prefix_len(), 3);
        assert_eq!(rows.len(), 5);
        assert!(matches!(&rows[4], Row::Collapsed { range, .. } if *range == (4..5)));

        // Streaming append inside the last turn reuses the prefix and updates status.
        entries.push(entry(6, json!({"type":"reasoning","text":"next"})));
        let rows = cache
            .rows(&entries, TimelineMode::Conversation, true)
            .to_vec();
        assert_eq!(cache.cached_prefix_len(), 3);
        assert_eq!(rows.len(), 5);
        let Row::Collapsed { range, summary } = &rows[4] else {
            panic!("expected collapsed row");
        };
        assert_eq!(range, &(4..6));
        assert!(summary.contains("1 个工具调用"));
        assert!(summary.contains("1 段思考"));
        assert!(summary.contains("运行中: 思考 next"));

        // A new user message advances the cached prefix.
        entries.push(entry(7, json!({"type":"user_message","text":"third"})));
        let rows = cache
            .rows(&entries, TimelineMode::Conversation, false)
            .to_vec();
        assert_eq!(cache.cached_prefix_len(), 6);
        assert_eq!(rows.last(), Some(&Row::Item(6)));

        // Switching to 全部 rebuilds all rows as Item.
        let rows = cache.rows(&entries, TimelineMode::All, false).to_vec();
        assert_eq!(cache.cached_prefix_len(), 6);
        assert_eq!(rows, (0..entries.len()).map(Row::Item).collect::<Vec<_>>());
    }
    #[test]
    fn turn_duration_format_matches_ait_compact_style() {
        assert_eq!(format_turn_duration(0), "0s");
        assert_eq!(format_turn_duration(14_900), "14s");
        assert_eq!(format_turn_duration(60_000), "1m");
        assert_eq!(format_turn_duration(132_000), "2m 12s");
        assert_eq!(format_turn_duration(3_600_000), "1h");
        assert_eq!(format_turn_duration(3_900_000), "1h 5m");
    }

    #[test]
    fn assistant_end_meta_uses_turn_boundaries_and_local_time() {
        use chrono::TimeZone;
        let at = |hour: u32, minute: u32, second: u32| -> String {
            Local
                .with_ymd_and_hms(2026, 12, 21, hour, minute, second)
                .single()
                .expect("local time")
                .to_rfc3339()
        };
        let make = |seq: u64, kind: &str, timestamp: String, turn: &str| TimelineEntry {
            provider: "codex".to_owned(),
            item: json!({"type": kind, "text": kind, "messageId": format!("m{seq}")}),
            timestamp,
            turn_id: Some(turn.to_owned()),
            seq_start: seq,
            seq_end: seq,
        };
        let entries = vec![
            make(1, "user_message", at(10, 0, 0), "turn-1"),
            make(2, "assistant_message", at(10, 0, 7), "turn-1"),
            // A trailing tool item belongs to the same turn and moves the end time.
            make(3, "tool_call", at(10, 0, 9), "turn-1"),
            make(4, "user_message", at(10, 1, 0), "turn-2"),
            make(5, "assistant_message", at(10, 1, 5), "turn-2"),
            // Missing/invalid timestamps safely hide the label.
            make(6, "user_message", "not-a-time".to_owned(), "turn-3"),
            make(7, "assistant_message", "not-a-time".to_owned(), "turn-3"),
        ];
        let meta = assistant_turn_end_meta(&entries, false);
        assert!(meta[0].is_none());
        let first = meta[1].as_ref().expect("first assistant meta");
        assert_eq!(first.end_time, "10:00");
        assert_eq!(first.duration.as_deref(), Some("9s"));
        assert_eq!(first.full_text(), "9s · 10:00");
        let second = meta[4].as_ref().expect("second assistant meta");
        assert_eq!(second.end_time, "10:01");
        assert_eq!(second.duration.as_deref(), Some("5s"));
        assert!(meta[6].is_none());

        // A running Agent keeps its final open turn unlabelled (in-flight footer).
        let running_entries = entries[..5].to_vec();
        let running = assistant_turn_end_meta(&running_entries, true);
        assert_eq!(
            running[1].as_ref().map(|meta| meta.end_time.as_str()),
            Some("10:00")
        );
        assert!(running[4].is_none());
    }

    #[test]
    fn assistant_end_meta_without_user_start_still_shows_end_time() {
        use chrono::TimeZone;
        let timestamp = Local
            .with_ymd_and_hms(2026, 12, 21, 8, 30, 0)
            .single()
            .expect("local time")
            .to_rfc3339();
        let entries = vec![TimelineEntry {
            provider: "codex".to_owned(),
            item: json!({"type": "assistant_message", "text": "hello", "messageId": "m1"}),
            timestamp,
            turn_id: None,
            seq_start: 1,
            seq_end: 1,
        }];
        let meta = assistant_turn_end_meta(&entries, false);
        let meta = meta[0].as_ref().expect("meta");
        assert_eq!(meta.end_time, "08:30");
        assert!(meta.duration.is_none());
        assert_eq!(meta.full_text(), "08:30");
    }

}
