//! Provider quota usage and usage ledger models, formatting, and RPC shapes.
//!
//! Mirrors `ait-app`'s usage presentation: quota windows come from
//! `provider.usage.list.request`; token history comes from
//! `provider.usage.ledger.request`.

use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const USAGE_LIST_METHOD: &str = "provider.usage.list.request";
pub const USAGE_LEDGER_METHOD: &str = "provider.usage.ledger.request";
pub const LEDGER_GROUP_BY: [&str; 3] = ["provider", "model", "day"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageTone {
    Default,
    Ok,
    Warning,
    Danger,
}

impl UsageTone {
    fn parse(value: Option<&Value>) -> Option<Self> {
        match value.and_then(Value::as_str)? {
            "ok" => Some(Self::Ok),
            "warning" => Some(Self::Warning),
            "danger" => Some(Self::Danger),
            "default" => Some(Self::Default),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageDisplayAs {
    #[default]
    Used,
    Remaining,
}

impl UsageDisplayAs {
    pub fn toggled(self) -> Self {
        match self {
            Self::Used => Self::Remaining,
            Self::Remaining => Self::Used,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageRange {
    Hours24,
    #[default]
    Days7,
    Days30,
}

impl UsageRange {
    pub fn label(self) -> &'static str {
        match self {
            Self::Hours24 => "24h",
            Self::Days7 => "7d",
            Self::Days30 => "30d",
        }
    }

    pub fn duration_ms(self) -> i64 {
        const DAY_MS: i64 = 24 * 60 * 60 * 1000;
        match self {
            Self::Hours24 => DAY_MS,
            Self::Days7 => 7 * DAY_MS,
            Self::Days30 => 30 * DAY_MS,
        }
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            0 => Self::Hours24,
            1 => Self::Days7,
            _ => Self::Days30,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Hours24 => 0,
            Self::Days7 => 1,
            Self::Days30 => 2,
        }
    }

    pub fn next(self) -> Self {
        Self::from_index((self.index() + 1) % 3)
    }

    pub fn previous(self) -> Self {
        Self::from_index((self.index() + 2) % 3)
    }
}

pub fn ledger_params(range: UsageRange, now_ms: i64) -> Value {
    json!({
        "from": now_ms - range.duration_ms(),
        "to": now_ms,
        "groupBy": LEDGER_GROUP_BY,
    })
}

#[derive(Debug, Clone, Default)]
pub struct UsageWindow {
    pub id: String,
    pub label: String,
    pub short_label: Option<String>,
    pub used_pct: Option<f64>,
    pub remaining_pct: Option<f64>,
    pub resets_at: Option<String>,
    pub runs_out_at: Option<String>,
    pub shortfall_pct: Option<f64>,
    pub tone: Option<UsageTone>,
    pub summary: bool,
}

impl UsageWindow {
    fn from_value(value: &Value) -> Option<Self> {
        let id = value.get("id").and_then(Value::as_str)?.to_owned();
        let label = value
            .get("label")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(&id)
            .to_owned();
        Some(Self {
            id,
            label,
            short_label: str_at(value, "shortLabel"),
            used_pct: f64_at(value, "usedPct"),
            remaining_pct: f64_at(value, "remainingPct"),
            resets_at: str_at(value, "resetsAt"),
            runs_out_at: str_at(value, "runsOutAt"),
            shortfall_pct: f64_at(value, "shortfallPct"),
            tone: UsageTone::parse(value.get("tone")),
            summary: value
                .get("summary")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    pub fn used_percent(&self) -> Option<f64> {
        self.used_pct
            .or_else(|| self.remaining_pct.map(|remaining| 100.0 - remaining))
    }

    pub fn display_percent(&self, display_as: UsageDisplayAs) -> Option<f64> {
        match display_as {
            UsageDisplayAs::Used => self.used_percent(),
            UsageDisplayAs::Remaining => self
                .remaining_pct
                .or_else(|| self.used_pct.map(|used| 100.0 - used)),
        }
    }

    pub fn tone(&self) -> UsageTone {
        if let Some(tone) = self.tone {
            return tone;
        }
        match self.used_percent() {
            Some(used) if used > 90.0 => UsageTone::Danger,
            Some(used) if used >= 70.0 => UsageTone::Warning,
            _ => UsageTone::Default,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct UsageBalance {
    pub label: String,
    pub used: Option<f64>,
    pub remaining: Option<f64>,
    pub limit: Option<f64>,
    pub unit: String,
    pub resets_at: Option<String>,
    pub tone: Option<UsageTone>,
}

impl UsageBalance {
    fn from_value(value: &Value) -> Option<Self> {
        let id = value.get("id").and_then(Value::as_str)?.to_owned();
        Some(Self {
            label: value
                .get("label")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(&id)
                .to_owned(),
            used: f64_at(value, "used"),
            remaining: f64_at(value, "remaining"),
            limit: f64_at(value, "limit"),
            unit: str_at(value, "unit").unwrap_or_default(),
            resets_at: str_at(value, "resetsAt"),
            tone: UsageTone::parse(value.get("tone")),
        })
    }

    /// Amount text and optional used percentage for the balance bar.
    pub fn resolve(&self) -> (String, Option<f64>, UsageTone) {
        let tone = self.tone.unwrap_or(UsageTone::Default);
        if let Some(limit) = self.limit.filter(|limit| *limit > 0.0) {
            let used_amount = self
                .used
                .or_else(|| self.remaining.map(|remaining| limit - remaining));
            let used_pct = used_amount.map(|used| used / limit * 100.0);
            let used_text = used_amount
                .map(|value| format_amount(value, &self.unit))
                .unwrap_or_else(|| "—".to_owned());
            return (
                format!("{used_text} / {}", format_amount(limit, &self.unit)),
                used_pct,
                tone,
            );
        }
        if let Some(remaining) = self.remaining {
            return (
                format!(
                    "{} left",
                    format_amount(remaining, &self.unit)
                ),
                None,
                tone,
            );
        }
        if let Some(used) = self.used {
            return (format_amount(used, &self.unit), None, tone);
        }
        ("—".to_owned(), None, tone)
    }
}

#[derive(Debug, Clone, Default)]
pub struct UsageDetail {
    pub label: String,
    pub value: String,
    pub tone: Option<UsageTone>,
}

impl UsageDetail {
    fn from_value(value: &Value) -> Option<Self> {
        let label = value.get("label").and_then(Value::as_str)?.to_owned();
        Some(Self {
            value: str_at(value, "value").unwrap_or_default(),
            label,
            tone: UsageTone::parse(value.get("tone")),
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct UsageProblem {
    pub kind: String,
    pub expires_at: Option<String>,
    pub refreshed_by: Option<String>,
    pub status: Option<u64>,
    pub detail: Option<String>,
}

impl UsageProblem {
    fn from_value(value: &Value) -> Option<Self> {
        let kind = value.get("kind").and_then(Value::as_str)?.to_owned();
        Some(Self {
            kind,
            expires_at: str_at(value, "expiresAt"),
            refreshed_by: str_at(value, "refreshedBy"),
            status: value.get("status").and_then(Value::as_u64),
            detail: str_at(value, "detail"),
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct UsageContent {
    pub plan_label: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub balances: Vec<UsageBalance>,
    pub details: Vec<UsageDetail>,
}

impl UsageContent {
    fn from_value(value: &Value) -> Self {
        Self {
            plan_label: str_at(value, "planLabel").filter(|s| !s.is_empty()),
            windows: array_values(value.get("windows"))
                .into_iter()
                .filter_map(UsageWindow::from_value)
                .collect(),
            balances: array_values(value.get("balances"))
                .into_iter()
                .filter_map(UsageBalance::from_value)
                .collect(),
            details: array_values(value.get("details"))
                .into_iter()
                .filter_map(UsageDetail::from_value)
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct UsageLastSuccessful {
    pub fetched_at: String,
    pub content: UsageContent,
}

impl UsageLastSuccessful {
    fn from_value(value: &Value) -> Option<Self> {
        let report = value.get("report")?;
        if report.get("status").and_then(Value::as_str) != Some("available") {
            return None;
        }
        Some(Self {
            fetched_at: str_at(value, "fetchedAt").unwrap_or_default(),
            content: UsageContent::from_value(report),
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct UsageReport {
    pub provider_id: String,
    pub display_name: String,
    pub status: String,
    pub plan_label: Option<String>,
    pub source_label: Option<String>,
    pub account_label: Option<String>,
    pub fetched_at: Option<String>,
    pub successful_at: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub balances: Vec<UsageBalance>,
    pub details: Vec<UsageDetail>,
    pub error: Option<String>,
    pub problem: Option<UsageProblem>,
    pub last_successful: Option<UsageLastSuccessful>,
}

impl UsageReport {
    fn from_value(value: &Value) -> Option<Self> {
        let provider_id = value.get("providerId").and_then(Value::as_str)?.to_owned();
        let display_name = value
            .get("displayName")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(&provider_id)
            .to_owned();
        let status = value
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("unavailable")
            .to_owned();
        Some(Self {
            provider_id,
            display_name,
            status,
            plan_label: str_at(value, "planLabel").filter(|s| !s.is_empty()),
            source_label: str_at(value, "sourceLabel").filter(|s| !s.is_empty()),
            account_label: str_at(value, "accountLabel").filter(|s| !s.is_empty()),
            fetched_at: str_at(value, "fetchedAt"),
            successful_at: str_at(value, "successfulAt"),
            windows: array_values(value.get("windows"))
                .into_iter()
                .filter_map(UsageWindow::from_value)
                .collect(),
            balances: array_values(value.get("balances"))
                .into_iter()
                .filter_map(UsageBalance::from_value)
                .collect(),
            details: array_values(value.get("details"))
                .into_iter()
                .filter_map(UsageDetail::from_value)
                .collect(),
            error: str_at(value, "error").filter(|s| !s.trim().is_empty()),
            problem: value.get("problem").and_then(UsageProblem::from_value),
            last_successful: value
                .get("lastSuccessful")
                .and_then(UsageLastSuccessful::from_value),
        })
    }

    pub fn available(&self) -> bool {
        self.status == "available"
    }

    pub fn content(&self) -> UsageContent {
        if self.available() {
            UsageContent {
                plan_label: self.plan_label.clone(),
                windows: self.windows.clone(),
                balances: self.balances.clone(),
                details: self.details.clone(),
            }
        } else {
            self.last_successful
                .as_ref()
                .map(|snapshot| snapshot.content.clone())
                .unwrap_or_default()
        }
    }

    pub fn retained(&self) -> bool {
        !self.available() && self.last_successful.is_some()
    }

    pub fn resolved_successful_at<'a>(&'a self, list_fetched_at: &'a str) -> Option<&'a str> {
        if self.available() {
            Some(
                self.successful_at
                    .as_deref()
                    .or(self.fetched_at.as_deref())
                    .unwrap_or(list_fetched_at),
            )
        } else {
            self.last_successful
                .as_ref()
                .map(|snapshot| snapshot.fetched_at.as_str())
                .filter(|value| !value.is_empty())
        }
    }

    pub fn messages(&self, now: DateTime<Utc>) -> Vec<String> {
        if self.available() {
            return Vec::new();
        }
        if let Some(error) = self
            .error
            .as_deref()
            .map(str::trim)
            .filter(|error| !error.is_empty())
        {
            return vec![error.to_owned()];
        }
        match &self.problem {
            Some(problem) => vec![problem_text(problem, now)],
            None => vec!["Usage unavailable".to_owned()],
        }
    }
}

fn problem_text(problem: &UsageProblem, now: DateTime<Utc>) -> String {
    let remedy = match problem.refreshed_by.as_deref() {
        Some(command) => format!("Run `{command}` to refresh login."),
        None => "Sign in again.".to_owned(),
    };
    match problem.kind.as_str() {
        "no_quota" => problem
            .detail
            .as_deref()
            .map(str::trim)
            .filter(|detail| !detail.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| "This login does not provide plan usage.".to_owned()),
        "rejected" => {
            let status = problem
                .status
                .map(|status| format!(" (HTTP {status})"))
                .unwrap_or_default();
            format!("Login rejected{status}. {remedy}")
        }
        "expired" => {
            let time = problem
                .expires_at
                .as_deref()
                .and_then(|iso| parse_time(iso).map(|at| format_time_ago(at, now)))
                .unwrap_or_else(|| "recently".to_owned());
            format!("Login expired ({time}). {remedy}")
        }
        _ => "Usage unavailable".to_owned(),
    }
}

#[derive(Debug, Clone, Default)]
pub struct UsageListResult {
    pub fetched_at: String,
    pub reports: Vec<UsageReport>,
}

impl UsageListResult {
    pub fn from_value(value: &Value) -> Self {
        let fetched_at = str_at(value, "fetchedAt").unwrap_or_default();
        let reports = array_values(value.get("providers"))
            .into_iter()
            .filter_map(UsageReport::from_value)
            // Upstream hides unavailable sources, including responses from older daemons.
            .filter(|report| report.status != "unavailable")
            .collect();
        Self {
            fetched_at,
            reports,
        }
    }
}

/// Stable identity of one quota window, used by usage-page pin toggles.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UsagePin {
    pub provider_id: String,
    pub window_id: String,
}

/// One quota window shown in the compact bottom-right status indicator.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageBadge {
    /// Unique short account tag (e.g. `CO`, `DH`) so pinned quotas are distinguishable.
    pub account: String,
    pub percent: f64,
    pub tone: UsageTone,
    pub period: Option<String>,
}

/// Single-cell progress glyph for a percentage. Unicode braille has eight dots
/// in one cell, giving nine monotonic states (0..=8/8) with width 1.
pub fn percent_glyph(percent: f64) -> char {
    const LEVELS: [char; 9] = ['·', '⠁', '⠃', '⠇', '⠏', '⠟', '⠿', '⡿', '⣿'];
    let index = ((clamp_pct(percent) / 100.0) * 8.0).round() as usize;
    LEVELS[index.min(LEVELS.len() - 1)]
}

fn account_label(report: &UsageReport) -> &str {
    let display = report.display_name.trim();
    if !display.is_empty() {
        display
    } else if !report.provider_id.trim().is_empty() {
        report.provider_id.trim()
    } else {
        report.account_label.as_deref().unwrap_or("?").trim()
    }
}

fn compact_acronym(label: &str) -> String {
    let words: Vec<&str> = label
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    if words.len() >= 2 {
        words
            .iter()
            .filter_map(|word| word.chars().next())
            .take(3)
            .collect::<String>()
            .to_uppercase()
    } else {
        let word = words.first().copied().unwrap_or("?");
        word.chars().take(2).collect::<String>().to_uppercase()
    }
}

fn unique_account_tags(reports: &[UsageReport]) -> Vec<String> {
    let mut used: Vec<String> = Vec::new();
    let mut tags = Vec::with_capacity(reports.len());
    for report in reports {
        let name = account_label(report);
        let base = compact_acronym(name);
        let mut tag = if !used.contains(&base) && !base.is_empty() {
            base.clone()
        } else if let Some(account) = report.account_label.as_deref() {
            let alias = compact_acronym(account);
            if !alias.is_empty() && !used.contains(&alias) {
                alias
            } else {
                let compact = name
                    .chars()
                    .filter(|ch| ch.is_alphanumeric())
                    .take(3)
                    .collect::<String>()
                    .to_uppercase();
                if !compact.is_empty() && !used.contains(&compact) {
                    compact
                } else {
                    String::new()
                }
            }
        } else {
            let compact = name
                .chars()
                .filter(|ch| ch.is_alphanumeric())
                .take(3)
                .collect::<String>()
                .to_uppercase();
            if !compact.is_empty() && !used.contains(&compact) {
                compact
            } else {
                String::new()
            }
        };
        if tag.is_empty() {
            let stem = if base.is_empty() { "?" } else { base.as_str() };
            let mut suffix = 2;
            loop {
                let candidate = format!("{stem}{suffix}");
                if !used.contains(&candidate) {
                    tag = candidate;
                    break;
                }
                suffix += 1;
            }
        }
        used.push(tag.clone());
        tags.push(tag);
    }
    tags
}

/// All selectable usage windows in display order (provider order, then window order).
pub fn usage_items(list: &UsageListResult) -> Vec<UsagePin> {
    list.reports
        .iter()
        .flat_map(|report| {
            report.windows.iter().map(|window| UsagePin {
                provider_id: report.provider_id.clone(),
                window_id: window.id.clone(),
            })
        })
        .collect()
}

/// Mirrors ait's default pins: per available report, windows marked `summary`
/// when any exist, otherwise its first window with a displayable percentage.
pub fn default_usage_pins(
    list: &UsageListResult,
    display_as: UsageDisplayAs,
) -> Vec<UsagePin> {
    let mut pins = Vec::new();
    for report in list.reports.iter().filter(|report| report.available()) {
        let windows: Vec<&UsageWindow> = report
            .windows
            .iter()
            .filter(|window| window.display_percent(display_as).is_some())
            .collect();
        let marked: Vec<UsagePin> = windows
            .iter()
            .filter(|window| window.summary)
            .map(|window| UsagePin {
                provider_id: report.provider_id.clone(),
                window_id: window.id.clone(),
            })
            .collect();
        let chosen = if marked.is_empty() {
            windows
                .first()
                .map(|window| UsagePin {
                    provider_id: report.provider_id.clone(),
                    window_id: window.id.clone(),
                })
                .into_iter()
                .collect()
        } else {
            marked
        };
        for pin in chosen {
            if !pins.contains(&pin) {
                pins.push(pin);
            }
        }
    }
    pins
}

/// `None` follows source defaults (ait compatibility); `Some` is the user's
/// explicit pin selection, including an empty list that hides the indicator.
pub fn effective_usage_pins(
    list: &UsageListResult,
    pins: Option<&[UsagePin]>,
    display_as: UsageDisplayAs,
) -> Vec<UsagePin> {
    match pins {
        Some(pins) => pins.to_vec(),
        None => default_usage_pins(list, display_as),
    }
}

/// Resolve pinned windows to indicators in pin order, skipping unavailable,
/// missing, or percentage-less windows so error/retained data stays hidden.
pub fn resolve_usage_badges(
    list: &UsageListResult,
    display_as: UsageDisplayAs,
    pins: Option<&[UsagePin]>,
) -> Vec<UsageBadge> {
    let tags = unique_account_tags(&list.reports);
    let mut badges = Vec::new();
    let mut seen = Vec::new();
    for pin in effective_usage_pins(list, pins, display_as) {
        if seen.contains(&pin) {
            continue;
        }
        let Some((report_index, report)) = list.reports.iter().enumerate().find(|(_, report)| {
            report.provider_id == pin.provider_id && report.available()
        }) else {
            continue;
        };
        let Some(window) = report
            .windows
            .iter()
            .find(|window| window.id == pin.window_id)
        else {
            continue;
        };
        let Some(percent) = window.display_percent(display_as) else {
            continue;
        };
        let percent = clamp_pct(percent);
        let period = window
            .short_label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(str::to_owned);
        seen.push(pin);
        badges.push(UsageBadge {
            account: tags.get(report_index).cloned().unwrap_or_default(),
            percent,
            tone: window.tone(),
            period,
        });
    }
    badges
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageLedgerRow {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub source: Option<String>,
    pub outcome: Option<String>,
    pub day: Option<String>,
    pub calls: u64,
    pub failed_calls: u64,
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub reported_cost_usd: f64,
    pub cost_reported_requests: u64,
    pub lower_bound_calls: u64,
    pub missing_calls: u64,
}

impl UsageLedgerRow {
    fn from_value(value: &Value) -> Option<Self> {
        let key = value.get("key")?;
        Some(Self {
            provider: str_at(key, "provider"),
            model: str_at(key, "model"),
            source: str_at(key, "source"),
            outcome: str_at(key, "outcome"),
            day: str_at(key, "day"),
            calls: u64_at(value, "calls"),
            failed_calls: u64_at(value, "failedCalls"),
            requests: u64_at(value, "requests"),
            input_tokens: u64_at(value, "inputTokens"),
            output_tokens: u64_at(value, "outputTokens"),
            cache_read_tokens: u64_at(value, "cacheReadTokens"),
            cache_write_tokens: u64_at(value, "cacheWriteTokens"),
            reported_cost_usd: f64_at(value, "reportedCostUsd").unwrap_or(0.0),
            cost_reported_requests: u64_at(value, "costReportedRequests"),
            lower_bound_calls: u64_at(value, "lowerBoundCalls"),
            missing_calls: u64_at(value, "missingCalls"),
        })
    }

    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.cache_write_tokens)
    }

    pub fn cache_hit_rate(&self) -> Option<f64> {
        let denominator = self.input_tokens.saturating_add(self.cache_read_tokens);
        if denominator == 0 {
            None
        } else {
            Some(self.cache_read_tokens as f64 / denominator as f64)
        }
    }

    pub fn reported_cost(&self) -> Option<String> {
        if self.cost_reported_requests == 0 {
            return None;
        }
        Some(format_usd_cost(self.reported_cost_usd))
    }

    fn add_from(&mut self, other: &Self) {
        self.calls = self.calls.saturating_add(other.calls);
        self.failed_calls = self.failed_calls.saturating_add(other.failed_calls);
        self.requests = self.requests.saturating_add(other.requests);
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cache_read_tokens = self
            .cache_read_tokens
            .saturating_add(other.cache_read_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(other.cache_write_tokens);
        self.reported_cost_usd += other.reported_cost_usd;
        self.cost_reported_requests = self
            .cost_reported_requests
            .saturating_add(other.cost_reported_requests);
        self.lower_bound_calls = self
            .lower_bound_calls
            .saturating_add(other.lower_bound_calls);
        self.missing_calls = self.missing_calls.saturating_add(other.missing_calls);
    }
}

#[derive(Debug, Clone, Default)]
pub struct UsageLedgerSummary {
    pub rows: Vec<UsageLedgerRow>,
    pub since: i64,
    pub from: i64,
}

impl UsageLedgerSummary {
    pub fn from_value(value: &Value, from: i64) -> Self {
        let rows = array_values(value.get("rows"))
            .into_iter()
            .filter_map(UsageLedgerRow::from_value)
            .collect();
        Self {
            rows,
            since: value.get("since").and_then(Value::as_i64).unwrap_or(0),
            from,
        }
    }

    pub fn history(&self) -> UsageHistory {
        let token_rows: Vec<&UsageLedgerRow> = self
            .rows
            .iter()
            .filter(|row| row.total_tokens() > 0)
            .collect();
        let mut totals = UsageLedgerRow::default();
        for row in &token_rows {
            totals.add_from(row);
        }
        let mut by_model = group_rows(token_rows.iter().copied(), |row| UsageLedgerRow {
            provider: row.provider.clone(),
            model: row.model.clone(),
            ..Default::default()
        });
        sort_by_usage(&mut by_model);
        let mut by_provider = group_rows(token_rows.iter().copied(), |row| UsageLedgerRow {
            provider: row.provider.clone(),
            ..Default::default()
        });
        sort_by_usage(&mut by_provider);
        let mut by_day = group_rows(token_rows.iter().copied(), |row| UsageLedgerRow {
            day: row.day.clone(),
            ..Default::default()
        });
        by_day.sort_by(|a, b| b.day.cmp(&a.day));
        UsageHistory {
            totals,
            by_provider,
            by_model,
            by_day,
            recorded_since: (self.since > self.from && self.since > 0).then_some(self.since),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct UsageHistory {
    pub totals: UsageLedgerRow,
    pub by_provider: Vec<UsageLedgerRow>,
    pub by_model: Vec<UsageLedgerRow>,
    pub by_day: Vec<UsageLedgerRow>,
    pub recorded_since: Option<i64>,
}

impl UsageHistory {
    pub fn is_empty(&self) -> bool {
        self.by_model.is_empty() && self.by_day.is_empty()
    }
}

fn sort_by_usage(rows: &mut [UsageLedgerRow]) {
    rows.sort_by(|a, b| {
        b.total_tokens()
            .cmp(&a.total_tokens())
            .then_with(|| b.calls.cmp(&a.calls))
    });
}

// Keep grouping explicit: rows are keyed by the fields the caller wants to retain.
fn group_rows<'a>(
    rows: impl Iterator<Item = &'a UsageLedgerRow>,
    rekey: impl Fn(&UsageLedgerRow) -> UsageLedgerRow,
) -> Vec<UsageLedgerRow> {
    let mut sums: Vec<UsageLedgerRow> = Vec::new();
    for row in rows {
        let mut key = rekey(row);
        if let Some(existing) = sums.iter_mut().find(|existing| same_key(existing, &key)) {
            existing.add_from(row);
        } else {
            key.add_from(row);
            sums.push(key);
        }
    }
    sums
}

fn same_key(a: &UsageLedgerRow, b: &UsageLedgerRow) -> bool {
    a.provider == b.provider && a.model == b.model && a.day == b.day
}

// -- formatting -------------------------------------------------------------

pub fn clamp_pct(value: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 100.0)
    }
}

pub fn format_pct(value: f64) -> String {
    format!("{}%", clamp_pct(value).round() as i64)
}

pub fn format_display_pct(value: f64, display_as: UsageDisplayAs) -> String {
    match display_as {
        UsageDisplayAs::Used => format!("{} used", format_pct(value)),
        UsageDisplayAs::Remaining => format!("{} left", format_pct(value)),
    }
}

fn parse_time(iso: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(iso)
        .ok()
        .map(|time| time.with_timezone(&Utc))
}

fn is_hourly_label(short_label: Option<&str>) -> bool {
    let Some(label) = short_label else {
        return false;
    };
    let (digits, unit) = if let Some(digits) = label.strip_suffix('h') {
        (digits, "h")
    } else if let Some(digits) = label.strip_suffix('m') {
        (digits, "m")
    } else {
        return false;
    };
    matches!(unit, "h" | "m")
        && !digits.is_empty()
        && digits.chars().all(|ch| ch.is_ascii_digit())
}

fn relative_duration(diff: chrono::TimeDelta) -> Option<String> {
    let seconds = diff.num_seconds();
    if seconds <= 0 {
        return Some(String::new());
    }
    let days = seconds / 86_400;
    if days > 0 {
        return Some(format!("{days}d"));
    }
    let hours = seconds / 3_600;
    if hours > 0 {
        return Some(format!("{hours}h"));
    }
    Some(format!("{}m", seconds / 60))
}

pub fn format_reset_label(
    iso: Option<&str>,
    retained: bool,
    short_label: Option<&str>,
    now: DateTime<Utc>,
) -> Option<String> {
    let iso = iso?;
    let resets_at = parse_time(iso)?;
    let diff = resets_at - now;
    if diff <= chrono::TimeDelta::zero() {
        return Some(if retained {
            "reset time passed".to_owned()
        } else {
            "resetting now".to_owned()
        });
    }
    let hourly = is_hourly_label(short_label);
    let mut time = relative_duration(diff)?;
    let remaining_secs = diff.num_seconds();
    let clock_window = if hourly { 3_600 } else { 86_400 };
    if remaining_secs < clock_window {
        let clock = resets_at.with_timezone(&Local).format("%H:%M");
        return Some(format!("resets in {time} · {clock}"));
    }
    if !hourly && remaining_secs < 2 * 86_400 {
        let extra_hours = (remaining_secs - 86_400) / 3_600;
        if extra_hours > 0 {
            time.push_str(&format!(" {extra_hours}h"));
        }
    }
    Some(format!("resets in {time}"))
}

pub fn format_run_out_label(
    iso: Option<&str>,
    now: DateTime<Utc>,
) -> Option<String> {
    let resets_at = parse_time(iso?)?;
    let diff = resets_at - now;
    if diff <= chrono::TimeDelta::zero() {
        return Some("runs out now".to_owned());
    }
    relative_duration(diff).map(|time| format!("runs out in {time}"))
}

pub fn format_time_ago(time: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let seconds = (now - time).num_seconds().max(0);
    if seconds < 60 {
        return "just now".to_owned();
    }
    if seconds < 3_600 {
        return format!("{}m ago", seconds / 60);
    }
    if seconds < 86_400 {
        return format!("{}h ago", seconds / 3_600);
    }
    format!("{}d ago", seconds / 86_400)
}

pub fn format_freshness(
    successful_at: Option<&str>,
    fetched_at: Option<&str>,
    retained: bool,
    now: DateTime<Utc>,
) -> String {
    let Some(time) = successful_at.or(fetched_at).and_then(parse_time) else {
        return "no successful update".to_owned();
    };
    let ago = format_time_ago(time, now);
    if retained {
        format!("last updated {ago}")
    } else {
        format!("updated {ago}")
    }
}

pub fn format_ledger_day(day: &str) -> String {
    NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .map(|date| date.format("%b %d").to_string())
        .unwrap_or_else(|_| day.to_owned())
}

pub fn format_ledger_date(timestamp_ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(timestamp_ms)
        .map(|time| time.with_timezone(&Local).format("%b %d, %Y").to_string())
        .unwrap_or_else(|| timestamp_ms.to_string())
}

fn format_with_decimals(value: f64, decimals: usize) -> String {
    let rounded = if decimals == 0 {
        format!("{value:.0}")
    } else {
        format!("{value:.decimals$}")
    };
    let (sign, digits) = rounded
        .strip_prefix('-')
        .map(|digits| ("-", digits))
        .unwrap_or(("", rounded.as_str()));
    let (whole, fraction) = digits
        .split_once('.')
        .map(|(whole, fraction)| (whole, Some(fraction)))
        .unwrap_or((digits, None));
    let mut grouped = String::new();
    for (index, ch) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    match fraction {
        Some(fraction) => format!("{sign}{grouped}.{fraction}"),
        None => format!("{sign}{grouped}"),
    }
}

pub fn format_count(value: u64) -> String {
    const UNITS: [(f64, &str); 3] = [
        (1_000_000_000.0, "B"),
        (1_000_000.0, "M"),
        (1_000.0, "K"),
    ];
    if value < 1_000 {
        return format_with_decimals(value as f64, 0);
    }
    let mut chosen = UNITS[2];
    for (index, unit) in UNITS.iter().enumerate() {
        if value as f64 >= unit.0 {
            chosen = if index > 0
                && (value as f64 / unit.0 * 10.0).round() / 10.0 >= 1_000.0
            {
                UNITS[index - 1]
            } else {
                *unit
            };
            break;
        }
    }
    let scaled = (value as f64 / chosen.0 * 10.0).round() / 10.0;
    let text = format!("{scaled:.1}");
    let text = text.trim_end_matches(".0");
    format!("{text}{}", chosen.1)
}

pub fn format_cost_hit_rate(rate: f64) -> String {
    format_pct(rate * 100.0)
}

pub fn format_usd_cost(value: f64) -> String {
    if value > 0.0 && value < 0.01 {
        format!("${value:.4}")
    } else {
        format!("${}", format_with_decimals(value, 2))
    }
}

pub fn format_amount(value: f64, unit: &str) -> String {
    match unit {
        "usd" => format!("${}", format_with_decimals(value, 2)),
        "cny" => format!("¥{}", format_with_decimals(value, 2)),
        "tokens" => format_count(value.max(0.0).round() as u64),
        _ => format_with_decimals(value, 2),
    }
}

// -- parsing helpers --------------------------------------------------------

fn array_values(value: Option<&Value>) -> Vec<&Value> {
    value
        .and_then(Value::as_array)
        .map(|items| items.iter().collect())
        .unwrap_or_default()
}

fn str_at(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn f64_at(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(Value::as_f64)
}

fn u64_at(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn now() -> DateTime<Utc> {
        parse_time("2026-12-19T12:00:00Z").unwrap()
    }

    #[test]
    fn usage_list_parses_windows_and_hides_unavailable_sources() {
        let value = json!({
            "fetchedAt": "2026-12-19T11:34:42Z",
            "providers": [{
                "providerId": "deepseek-harness",
                "displayName": "DeepSeek Harness",
                "status": "available",
                "planLabel": "Go",
                "accountLabel": "me@example.test",
                "sourceLabel": "DSH balance",
                "windows": [{
                    "id": "five_hour", "label": "5 hours", "shortLabel": "5h",
                    "usedPct": 27.7, "resetsAt": "2026-12-19T12:06:36Z",
                    "tone": "ok"
                }, {
                    "id": "weekly", "label": "Weekly", "shortLabel": "wk",
                    "remainingPct": 2.0
                }],
                "balances": [{"id":"total","label":"Balance","remaining":9.15,"unit":"cny"}],
                "details": [{"id":"api","label":"API","value":"Balance available"}]
            }, {
                "providerId": "hidden", "displayName": "Hidden", "status": "unavailable"
            }],
            "unknownField": true
        });
        let parsed = UsageListResult::from_value(&value);
        assert_eq!(parsed.fetched_at, "2026-12-19T11:34:42Z");
        assert_eq!(parsed.reports.len(), 1);
        let report = &parsed.reports[0];
        assert_eq!(report.display_name, "DeepSeek Harness");
        assert_eq!(report.plan_label.as_deref(), Some("Go"));
        assert_eq!(report.account_label.as_deref(), Some("me@example.test"));
        assert_eq!(report.windows.len(), 2);
        assert_eq!(report.windows[0].display_percent(UsageDisplayAs::Used), Some(27.7));
        assert_eq!(report.windows[0].display_percent(UsageDisplayAs::Remaining), Some(72.3));
        // Weekly only sends remainingPct; used derives as 98%.
        assert_eq!(report.windows[1].used_percent(), Some(98.0));
        assert_eq!(report.windows[1].tone(), UsageTone::Danger);
        assert_eq!(report.content().balances.len(), 1);
        assert_eq!(report.content().details.len(), 1);
        assert_eq!(
            report.content().balances[0].resolve().0,
            "¥9.15 left"
        );
    }

    #[test]
    fn failed_report_keeps_last_successful_content() {
        let value = json!({
            "providers": [{
                "providerId": "codex", "displayName": "codex", "status": "error",
                "error": "Unable to read native account usage",
                "windows": [],
                "lastSuccessful": {
                    "fetchedAt": "2026-12-19T10:00:00Z",
                    "report": {
                        "status": "available",
                        "windows": [{"id": "5h", "label": "5 hours", "usedPct": 42.0}]
                    }
                }
            }]
        });
        let parsed = UsageListResult::from_value(&value);
        let report = &parsed.reports[0];
        assert!(report.retained());
        assert_eq!(report.content().windows.len(), 1);
        assert_eq!(
            report.resolved_successful_at(&parsed.fetched_at),
            Some("2026-12-19T10:00:00Z")
        );
        assert_eq!(
            report.messages(now()),
            vec!["Unable to read native account usage"]
        );
    }

    #[test]
    fn ledger_groups_rows_by_provider_model_and_day() {
        let value = json!({
            "since": 1_700_000_000_000i64,
            "rows": [
                {"key":{"provider":"codex","model":"gpt-5","day":"2026-12-18"},
                 "calls":2,"failedCalls":1,"requests":2,"inputTokens":100,"outputTokens":20,
                 "cacheReadTokens":30,"cacheWriteTokens":40,"reportedCostUsd":0.25,
                 "costReportedRequests":2},
                {"key":{"provider":"codex","model":"gpt-5","day":"2026-12-19"},
                 "calls":1,"requests":1,"inputTokens":50,"outputTokens":10,
                 "reportedCostUsd":0.5,"costReportedRequests":1},
                {"key":{"provider":"claude","model":"sonnet","day":"2026-12-19"},
                 "calls":1,"requests":0,"inputTokens":0,"outputTokens":0},
                {"key":{"provider":"codex","model":"gpt-5-mini","day":"2026-12-19"},
                 "calls":1,"requests":1,"inputTokens":5,"outputTokens":5}
            ]
        });
        let from = 1_699_000_000_000i64;
        let summary = UsageLedgerSummary::from_value(&value, from);
        let history = summary.history();
        // Rows without token usage are not part of history.
        assert_eq!(history.totals.calls, 4);
        assert_eq!(history.totals.total_tokens(), 260);
        assert_eq!(history.by_provider.len(), 1);
        assert_eq!(history.by_provider[0].provider.as_deref(), Some("codex"));
        assert_eq!(history.by_model.len(), 2);
        assert_eq!(history.by_model[0].model.as_deref(), Some("gpt-5"));
        assert_eq!(history.by_model[0].total_tokens(), 250);
        assert_eq!(history.by_day.len(), 2);
        assert_eq!(history.by_day[0].day.as_deref(), Some("2026-12-19"));
        assert_eq!(history.by_day[0].total_tokens(), 70);
        assert_eq!(history.recorded_since, Some(1_700_000_000_000i64));
        assert_eq!(
            history.totals.reported_cost().as_deref(),
            Some("$0.75")
        );
    }

    #[test]
    fn usage_badges_follow_pins_and_skip_unavailable_reports() {
        let value = json!({
            "fetchedAt": "2026-12-19T11:34:42Z",
            "providers": [{
                "providerId": "broken", "displayName": "Broken", "status": "error",
                "error": "unavailable", "windows": [{"id": "5h", "label": "5h", "usedPct": 80}],
                "lastSuccessful": {
                    "fetchedAt": "2026-12-19T10:00:00Z",
                    "report": {
                        "status": "available",
                        "windows": [{"id": "5h", "label": "5h", "usedPct": 80}]
                    }
                }
            }, {
                "providerId": "codex", "displayName": "Codex", "status": "available",
                "windows": [
                    {"id": "5h", "label": "5-hour", "shortLabel": "5h", "usedPct": 27.7},
                    {"id": "weekly", "label": "Weekly", "shortLabel": "wk",
                     "usedPct": 43.0, "summary": true}
                ]
            }]
        });
        let list = UsageListResult::from_value(&value);
        assert_eq!(list.reports[1].provider_id, "codex");
        assert_eq!(list.reports[1].windows[0].id, "5h");
        assert_eq!(
            usage_items(&list),
            vec![
                UsagePin {
                    provider_id: "broken".to_owned(),
                    window_id: "5h".to_owned(),
                },
                UsagePin {
                    provider_id: "codex".to_owned(),
                    window_id: "5h".to_owned(),
                },
                UsagePin {
                    provider_id: "codex".to_owned(),
                    window_id: "weekly".to_owned(),
                },
            ]
        );

        // Default pins mirror ait: summary window when marked, otherwise first window.
        let default_pins = default_usage_pins(&list, UsageDisplayAs::Used);
        assert_eq!(
            default_pins,
            vec![UsagePin {
                provider_id: "codex".to_owned(),
                window_id: "weekly".to_owned(),
            }]
        );
        let badges = resolve_usage_badges(&list, UsageDisplayAs::Used, None);
        assert_eq!(badges.len(), 1);
        assert_eq!(badges[0].percent, 43.0);
        assert_eq!(badges[0].period.as_deref(), Some("wk"));
        assert_eq!(badges[0].tone, UsageTone::Default);

        assert_eq!(badges[0].account, "CO");
        let remaining = resolve_usage_badges(&list, UsageDisplayAs::Remaining, None);
        assert_eq!(remaining[0].percent, 57.0);

        // Explicit pins can select multiple windows (and kept order); empty hides all.
        let pins = vec![
            UsagePin {
                provider_id: "codex".to_owned(),
                window_id: "5h".to_owned(),
            },
            UsagePin {
                provider_id: "codex".to_owned(),
                window_id: "weekly".to_owned(),
            },
            UsagePin {
                provider_id: "broken".to_owned(),
                window_id: "5h".to_owned(),
            },
        ];
        let explicit = resolve_usage_badges(&list, UsageDisplayAs::Used, Some(&pins));
        assert_eq!(explicit.len(), 2);
        assert_eq!(explicit[0].percent, 27.7);
        assert_eq!(explicit[0].period.as_deref(), Some("5h"));
        assert_eq!(explicit[1].percent, 43.0);
        assert!(resolve_usage_badges(&list, UsageDisplayAs::Used, Some(&[])).is_empty());

        let empty = UsageListResult::from_value(&json!({"providers": []}));
        assert!(resolve_usage_badges(&empty, UsageDisplayAs::Used, None).is_empty());
    }

    #[test]
    fn percent_glyph_is_single_cell_and_monotonic() {
        let glyphs: Vec<char> = [0.0, 12.5, 25.0, 37.5, 50.0, 62.5, 75.0, 87.5, 100.0]
            .into_iter()
            .map(percent_glyph)
            .collect();
        assert_eq!(glyphs, vec!['·', '⠁', '⠃', '⠇', '⠏', '⠟', '⠿', '⡿', '⣿']);
        assert_eq!(percent_glyph(27.7), '⠃');
        assert_eq!(percent_glyph(72.3), '⠿');
        assert_eq!(percent_glyph(-5.0), '·');
        assert_eq!(percent_glyph(250.0), '⣿');
        assert!(glyphs.iter().all(|glyph| glyph.to_string().chars().count() == 1));
    }

    #[test]
    fn account_tags_are_short_and_unique_across_reports() {
        let value = json!({
            "providers": [
                {"providerId": "p1", "displayName": "DeepSeek Harness", "status": "available",
                 "windows": [{"id": "5h", "label": "5h", "usedPct": 10}]},
                {"providerId": "p2", "displayName": "Codex", "accountLabel": "work",
                 "status": "available",
                 "windows": [{"id": "5h", "label": "5h", "usedPct": 20}]},
                {"providerId": "p3", "displayName": "Codex", "accountLabel": "personal",
                 "status": "available",
                 "windows": [{"id": "5h", "label": "5h", "usedPct": 30}]},
                {"providerId": "p4", "displayName": "Codex", "accountLabel": "team",
                 "status": "available",
                 "windows": [{"id": "5h", "label": "5h", "usedPct": 40}]}
            ]
        });
        let list = UsageListResult::from_value(&value);
        let pins: Vec<UsagePin> = usage_items(&list);
        let badges = resolve_usage_badges(&list, UsageDisplayAs::Used, Some(&pins));
        let tags: Vec<&str> = badges.iter().map(|badge| badge.account.as_str()).collect();
        assert_eq!(tags, vec!["DH", "CO", "PE", "TE"]);
        let unique: std::collections::HashSet<&str> = tags.iter().copied().collect();
        assert_eq!(unique.len(), tags.len());
    }

    #[test]
    fn formatting_matches_usage_copy() {
        assert_eq!(format_pct(27.757), "28%");
        assert_eq!(format_display_pct(72.2, UsageDisplayAs::Remaining), "72% left");
        assert_eq!(
            format_reset_label(Some("2026-12-19T12:32:00Z"), false, Some("5h"), now()).as_deref(),
            Some("resets in 32m · 20:32")
        );
        assert_eq!(
            format_reset_label(Some("2026-12-20T15:00:00Z"), false, Some("wk"), now()).as_deref(),
            Some("resets in 1d 3h")
        );
        assert_eq!(
            format_reset_label(Some("2026-12-19T11:00:00Z"), true, None, now()).as_deref(),
            Some("reset time passed")
        );
        assert_eq!(
            format_freshness(Some("2026-12-19T10:00:00Z"), None, false, now()),
            "updated 2h ago"
        );
        assert_eq!(
            format_freshness(Some("2026-12-19T10:00:00Z"), None, true, now()),
            "last updated 2h ago"
        );
        assert_eq!(format_count(980), "980");
        assert_eq!(format_count(12_345), "12.3K");
        assert_eq!(format_count(1_300_000), "1.3M");
        assert_eq!(format_amount(9.15, "cny"), "¥9.15");
        assert_eq!(format_usd_cost(0.0025), "$0.0025");
        assert_eq!(format_usd_cost(12.5), "$12.50");
        assert_eq!(format_ledger_day("2026-12-18"), "Dec 18");
    }
}
