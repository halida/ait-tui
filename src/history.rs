//! History protocol DTOs, query builders, date buckets and time formatting.
//!
//! Mirrors the "History" screen in the ait desktop/mobile clients: sessions are
//! read through `agent.history.get.request` across hosts, sorted by recent
//! activity, searchable on the daemon (including archived sessions), and
//! paginated with one cursor per host.

use chrono::{DateTime, Datelike, Local, Utc};
use serde_json::{Value, json};

use crate::client::protocol::AgentSnapshot;

pub const AGENT_HISTORY_METHOD: &str = "agent.history.get.request";
pub const AGENT_REFRESH_METHOD: &str = "agent.refresh.request";
pub const HISTORY_PAGE_LIMIT: usize = 200;

fn str_at(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryPlacement {
    pub project_key: String,
    pub project_name: String,
    pub workspace_name: Option<String>,
    pub branch: Option<String>,
    pub cwd: Option<String>,
}

impl HistoryPlacement {
    pub fn from_value(value: Option<&Value>) -> Self {
        let Some(value) = value.filter(|value| value.is_object()) else {
            return Self::default();
        };
        let checkout = value.get("checkout").filter(|value| value.is_object());
        Self {
            project_key: str_at(value, "projectKey").unwrap_or_default(),
            project_name: str_at(value, "projectName").unwrap_or_default(),
            workspace_name: non_empty(str_at(value, "workspaceName")),
            branch: checkout
                .and_then(|checkout| str_at(checkout, "currentBranch"))
                .filter(|branch| !branch.trim().is_empty()),
            cwd: checkout
                .and_then(|checkout| str_at(checkout, "cwd"))
                .filter(|cwd| !cwd.trim().is_empty()),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct HistoryEntry {
    pub host_id: String,
    pub agent: AgentSnapshot,
    pub placement: HistoryPlacement,
}

impl HistoryEntry {
    pub fn from_value(host_id: &str, value: &Value) -> Option<Self> {
        let mut agent = value
            .get("agent")
            .and_then(AgentSnapshot::from_value)
            .or_else(|| AgentSnapshot::from_value(value))?;
        agent.host_id = host_id.to_owned();
        Some(Self {
            host_id: host_id.to_owned(),
            agent,
            placement: HistoryPlacement::from_value(value.get("project")),
        })
    }

    pub fn title(&self) -> String {
        self.agent.display_title()
    }

    pub fn is_archived(&self) -> bool {
        self.agent.is_archived()
    }

    pub fn workspace_label(&self) -> String {
        if let Some(name) = self
            .placement
            .workspace_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
        {
            return name.to_owned();
        }
        let project = self.project_label();
        if project != "未命名项目" {
            return project;
        }
        path_basename(self.placement.cwd.as_deref().unwrap_or(&self.agent.cwd))
            .unwrap_or_else(|| "未命名工作区".to_owned())
    }

    pub fn project_label(&self) -> String {
        if let Some(name) = non_empty(Some(self.placement.project_name.clone())) {
            return name;
        }
        if let Some(key) = non_empty(Some(self.placement.project_key.clone())) {
            return key;
        }
        if let Some(name) = path_basename(self.placement.cwd.as_deref().unwrap_or(&self.agent.cwd))
        {
            return name;
        }
        "未命名项目".to_owned()
    }

    pub fn branch_label(&self) -> Option<&str> {
        self.placement
            .branch
            .as_deref()
            .filter(|branch| !branch.trim().is_empty())
    }

    pub fn sort_timestamp(&self) -> Option<DateTime<Utc>> {
        self.agent.updated_at.as_deref().and_then(parse_timestamp)
    }

    pub fn updated_at_display(&self, now: DateTime<Local>) -> String {
        format_relative_time(self.agent.updated_at.as_deref(), now)
    }
}

fn path_basename(path: &str) -> Option<String> {
    let trimmed = path.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return None;
    }
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.trim().is_empty())
        .map(str::to_owned)
}

#[derive(Debug, Clone, Default)]
pub struct HistoryPage {
    pub entries: Vec<HistoryEntry>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
    pub search_truncated: bool,
    pub error: Option<String>,
}

impl HistoryPage {
    pub fn from_value(host_id: &str, value: &Value) -> Self {
        let entries = value
            .get("entries")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|entry| HistoryEntry::from_value(host_id, entry))
                    .collect()
            })
            .unwrap_or_default();
        let page_info = value.get("pageInfo");
        Self {
            entries,
            next_cursor: page_info
                .and_then(|page| page.get("nextCursor"))
                .and_then(Value::as_str)
                .filter(|cursor| !cursor.is_empty())
                .map(str::to_owned),
            has_more: page_info
                .and_then(|page| page.get("hasMore"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            search_truncated: value
                .get("searchTruncated")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            error: value
                .get("error")
                .and_then(Value::as_str)
                .filter(|error| !error.trim().is_empty())
                .map(str::to_owned),
        }
    }
}

pub fn history_params(cursor: Option<&str>, search: &str, include_observed: bool) -> Value {
    let mut page = json!({ "limit": HISTORY_PAGE_LIMIT });
    if let Some(cursor) = cursor.map(str::trim).filter(|cursor| !cursor.is_empty()) {
        page["cursor"] = json!(cursor);
    }
    let mut params = json!({
        "sort": [{ "key": "updated_at", "direction": "desc" }],
        "page": page,
    });
    let search = search.trim();
    if !search.is_empty() {
        params["search"] = json!(search);
    }
    if include_observed {
        params["includeObserved"] = json!(true);
    }
    params
}

pub fn sort_history_entries(entries: &mut [HistoryEntry]) {
    entries.sort_by(|left, right| {
        right
            .sort_timestamp()
            .cmp(&left.sort_timestamp())
            .then_with(|| left.host_id.cmp(&right.host_id))
            .then_with(|| left.agent.id.cmp(&right.agent.id))
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HistoryDateBucket {
    Today,
    Yesterday,
    ThisWeek,
    ThisMonth,
    Older,
}

impl HistoryDateBucket {
    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "今天",
            Self::Yesterday => "昨天",
            Self::ThisWeek => "本周",
            Self::ThisMonth => "本月",
            Self::Older => "更早",
        }
    }

    pub fn from_timestamp(timestamp: Option<&str>, now: DateTime<Local>) -> Self {
        let Some(local) = timestamp
            .and_then(parse_timestamp)
            .map(|instant| instant.with_timezone(&Local))
        else {
            return Self::Older;
        };
        let days = (now.date_naive() - local.date_naive()).num_days();
        if days <= 0 {
            Self::Today
        } else if days == 1 {
            Self::Yesterday
        } else if days <= 7 {
            Self::ThisWeek
        } else if days <= 30 {
            Self::ThisMonth
        } else {
            Self::Older
        }
    }
}

pub fn format_relative_time(timestamp: Option<&str>, now: DateTime<Local>) -> String {
    let Some(instant) = timestamp.and_then(parse_timestamp) else {
        return "未知".to_owned();
    };
    let now_utc = now.with_timezone(&Utc);
    let elapsed = now_utc.signed_duration_since(instant);
    let seconds = elapsed.num_seconds().max(0);
    if seconds < 60 {
        return "刚刚".to_owned();
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{minutes} 分钟前");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{hours} 小时前");
    }
    let days = hours / 24;
    if days < 7 {
        return format!("{days} 天前");
    }
    let local = instant.with_timezone(&Local);
    if local.year() == now.year() {
        local.format("%m-%d").to_string()
    } else {
        local.format("%Y-%m-%d").to_string()
    }
}

fn parse_timestamp(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|instant| instant.with_timezone(&Utc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn parses_history_page_with_placement_and_archived_state() {
        let page = HistoryPage::from_value(
            "host-a",
            &json!({
                "entries": [{
                    "agent": {
                        "id": "agt_1",
                        "provider": "codex",
                        "status": "idle",
                        "title": "Fix login",
                        "updatedAt": "2026-12-20T08:00:00Z",
                        "archivedAt": "2026-12-20T09:00:00Z"
                    },
                    "project": {
                        "projectKey": "/repo/ait",
                        "projectName": "Ait",
                        "workspaceName": "fix-login",
                        "checkout": {
                            "cwd": "/repo/ait",
                            "currentBranch": "feat/login"
                        }
                    }
                }],
                "pageInfo": {"nextCursor": "cursor-2", "hasMore": true},
                "searchTruncated": true
            }),
        );
        assert_eq!(page.entries.len(), 1);
        let entry = &page.entries[0];
        assert_eq!(entry.host_id, "host-a");
        assert_eq!(entry.agent.host_id, "host-a");
        assert!(entry.is_archived());
        assert_eq!(entry.workspace_label(), "fix-login");
        assert_eq!(entry.project_label(), "Ait");
        assert_eq!(entry.branch_label(), Some("feat/login"));
        assert_eq!(page.next_cursor.as_deref(), Some("cursor-2"));
        assert!(page.has_more);
        assert!(page.search_truncated);
    }

    #[test]
    fn history_params_match_daemon_protocol() {
        assert_eq!(
            history_params(None, "  stripe  ", false),
            json!({
                "sort": [{"key": "updated_at", "direction": "desc"}],
                "page": {"limit": 200},
                "search": "stripe"
            })
        );
        assert_eq!(
            history_params(Some("cur-2"), "", true),
            json!({
                "sort": [{"key": "updated_at", "direction": "desc"}],
                "page": {"limit": 200, "cursor": "cur-2"},
                "includeObserved": true
            })
        );
    }

    #[test]
    fn buckets_and_relative_times_follow_local_dates() {
        let now = Local::now();
        let at = |days: i64| (now - Duration::days(days)).to_rfc3339();
        assert_eq!(
            HistoryDateBucket::from_timestamp(Some(&at(0)), now),
            HistoryDateBucket::Today
        );
        assert_eq!(
            HistoryDateBucket::from_timestamp(Some(&at(1)), now),
            HistoryDateBucket::Yesterday
        );
        assert_eq!(
            HistoryDateBucket::from_timestamp(Some(&at(4)), now),
            HistoryDateBucket::ThisWeek
        );
        assert_eq!(
            HistoryDateBucket::from_timestamp(Some(&at(12)), now),
            HistoryDateBucket::ThisMonth
        );
        assert_eq!(
            HistoryDateBucket::from_timestamp(Some(&at(45)), now),
            HistoryDateBucket::Older
        );
        assert_eq!(
            HistoryDateBucket::from_timestamp(None, now),
            HistoryDateBucket::Older
        );
        let minutes_ago = (now - Duration::minutes(5)).to_rfc3339();
        assert_eq!(format_relative_time(Some(&minutes_ago), now), "5 分钟前");
        let hours_ago = (now - Duration::hours(3)).to_rfc3339();
        assert_eq!(format_relative_time(Some(&hours_ago), now), "3 小时前");
        let days_ago = (now - Duration::days(2)).to_rfc3339();
        assert_eq!(format_relative_time(Some(&days_ago), now), "2 天前");
    }

    #[test]
    fn sorts_entries_by_recent_activity_then_identity() {
        let entry = |host: &str, id: &str, updated: &str| HistoryEntry {
            host_id: host.to_owned(),
            agent: AgentSnapshot {
                id: id.to_owned(),
                host_id: host.to_owned(),
                updated_at: Some(updated.to_owned()),
                ..Default::default()
            },
            placement: HistoryPlacement::default(),
        };
        let mut entries = vec![
            entry("a", "old", "2026-12-19T08:00:00Z"),
            entry("b", "new", "2026-12-20T08:00:00Z"),
            entry("a", "tie", "2026-12-20T08:00:00Z"),
        ];
        sort_history_entries(&mut entries);
        let ids: Vec<&str> = entries
            .iter()
            .map(|entry| entry.agent.id.as_str())
            .collect();
        assert_eq!(ids, ["tie", "new", "old"]);
        assert_eq!(entries[0].host_id, "a");
        assert_eq!(entries[0].agent.id, "tie");
        assert_eq!(entries[1].agent.id, "new");
        assert_eq!(entries[2].agent.id, "old");
    }
}
