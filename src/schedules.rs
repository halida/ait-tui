//! Schedule protocol DTOs, derived state, formatting, and form request builders.
//!
//! Mirrors the Schedules page in the ait desktop/mobile clients: schedules are
//! listed via `schedule.list.request`, inspected with `schedule.inspect.request`,
//! and mutated through the existing `schedule.*` RPC methods.

use chrono::{DateTime, Local, NaiveDateTime, SecondsFormat, TimeZone, Utc};
use serde_json::{Value, json};

pub const SCHEDULE_LIST_METHOD: &str = "schedule.list.request";
pub const SCHEDULE_INSPECT_METHOD: &str = "schedule.inspect.request";
pub const SCHEDULE_LOGS_METHOD: &str = "schedule.logs.request";
pub const SCHEDULE_PAUSE_METHOD: &str = "schedule.pause.request";
pub const SCHEDULE_RESUME_METHOD: &str = "schedule.resume.request";
pub const SCHEDULE_RUN_ONCE_METHOD: &str = "schedule.run_once.request";
pub const SCHEDULE_DELETE_METHOD: &str = "schedule.delete.request";
pub const SCHEDULE_CREATE_METHOD: &str = "schedule.create.request";
pub const SCHEDULE_UPDATE_METHOD: &str = "schedule.update.request";

pub const SCHEDULE_METHODS: [&str; 9] = [
    SCHEDULE_LIST_METHOD,
    SCHEDULE_INSPECT_METHOD,
    SCHEDULE_LOGS_METHOD,
    SCHEDULE_PAUSE_METHOD,
    SCHEDULE_RESUME_METHOD,
    SCHEDULE_RUN_ONCE_METHOD,
    SCHEDULE_DELETE_METHOD,
    SCHEDULE_CREATE_METHOD,
    SCHEDULE_UPDATE_METHOD,
];

pub const AGENT_UNAVAILABLE_LABEL: &str = "Agent 不可用";
pub const UNTITLED_AGENT_LABEL: &str = "未命名 Agent";
pub const UNTITLED_SCHEDULE_LABEL: &str = "未命名计划";

fn str_at(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

fn array_values(value: Option<&Value>) -> Vec<&Value> {
    value
        .and_then(Value::as_array)
        .map(|items| items.iter().collect())
        .unwrap_or_default()
}

// -- protocol DTOs ----------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleCadence {
    Once {
        at: String,
    },
    Every {
        every_ms: i64,
    },
    Cron {
        expression: String,
        timezone: Option<String>,
    },
}

impl ScheduleCadence {
    pub fn from_value(value: &Value) -> Option<Self> {
        match value.get("type").and_then(Value::as_str)? {
            "once" => Some(Self::Once {
                at: str_at(value, "at")?,
            }),
            "every" => Some(Self::Every {
                every_ms: value.get("everyMs").and_then(Value::as_i64)?,
            }),
            "cron" => Some(Self::Cron {
                expression: str_at(value, "expression")?,
                timezone: non_empty(str_at(value, "timezone")),
            }),
            _ => None,
        }
    }

    pub fn to_value(&self) -> Value {
        match self {
            Self::Once { at } => json!({ "type": "once", "at": at }),
            Self::Every { every_ms } => json!({ "type": "every", "everyMs": every_ms }),
            Self::Cron {
                expression,
                timezone,
            } => {
                let mut value = json!({ "type": "cron", "expression": expression });
                if let Some(timezone) = timezone.as_deref().map(str::trim)
                    && !timezone.is_empty()
                {
                    value["timezone"] = json!(timezone);
                }
                value
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewAgentConfig {
    pub provider: String,
    pub model: Option<String>,
    pub cwd: Option<String>,
    pub mode_id: Option<String>,
    pub thinking_option_id: Option<String>,
    pub isolation: Option<String>,
    pub archive_on_finish: Option<bool>,
    pub title: Option<String>,
}

impl NewAgentConfig {
    pub fn from_value(value: &Value) -> Option<Self> {
        let provider = str_at(value, "provider")?;
        Some(Self {
            provider,
            model: non_empty(str_at(value, "model")),
            cwd: non_empty(str_at(value, "cwd")),
            mode_id: non_empty(str_at(value, "modeId")),
            thinking_option_id: non_empty(str_at(value, "thinkingOptionId")),
            isolation: non_empty(str_at(value, "isolation")),
            archive_on_finish: value.get("archiveOnFinish").and_then(Value::as_bool),
            title: non_empty(str_at(value, "title")),
        })
    }

    pub fn to_value(&self) -> Value {
        let mut value = json!({ "provider": self.provider });
        if let Some(model) = self.model.as_deref().filter(|s| !s.trim().is_empty()) {
            value["model"] = json!(model);
        }
        if let Some(cwd) = self.cwd.as_deref().filter(|s| !s.trim().is_empty()) {
            value["cwd"] = json!(cwd);
        }
        if let Some(mode_id) = self.mode_id.as_deref().filter(|s| !s.trim().is_empty()) {
            value["modeId"] = json!(mode_id);
        }
        if let Some(thinking) = self
            .thinking_option_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            value["thinkingOptionId"] = json!(thinking);
        }
        if let Some(isolation) = self.isolation.as_deref().filter(|s| !s.trim().is_empty()) {
            value["isolation"] = json!(isolation);
        }
        if let Some(archive_on_finish) = self.archive_on_finish {
            value["archiveOnFinish"] = json!(archive_on_finish);
        }
        if let Some(title) = self.title.as_deref().filter(|s| !s.trim().is_empty()) {
            value["title"] = json!(title);
        }
        value
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleTarget {
    Agent { agent_id: String },
    NewAgent { config: NewAgentConfig },
}

impl ScheduleTarget {
    pub fn from_value(value: &Value) -> Option<Self> {
        match value.get("type").and_then(Value::as_str)? {
            "agent" | "self" => Some(Self::Agent {
                agent_id: str_at(value, "agentId")?,
            }),
            "new-agent" => Some(Self::NewAgent {
                config: value.get("config").and_then(NewAgentConfig::from_value)?,
            }),
            _ => None,
        }
    }

    pub fn to_value(&self) -> Value {
        match self {
            Self::Agent { agent_id } => json!({ "type": "agent", "agentId": agent_id }),
            Self::NewAgent { config } => {
                json!({ "type": "new-agent", "config": config.to_value() })
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScheduleRun {
    pub id: String,
    pub scheduled_for: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub status: String,
    pub agent_id: Option<String>,
    pub workspace_id: Option<String>,
    pub output: Option<String>,
    pub error: Option<String>,
}

impl ScheduleRun {
    fn from_value(value: &Value) -> Option<Self> {
        let id = str_at(value, "id")?;
        Some(Self {
            id,
            scheduled_for: str_at(value, "scheduledFor").unwrap_or_default(),
            started_at: str_at(value, "startedAt").unwrap_or_default(),
            ended_at: non_empty(str_at(value, "endedAt")),
            status: str_at(value, "status").unwrap_or_else(|| "failed".to_owned()),
            agent_id: non_empty(str_at(value, "agentId")),
            workspace_id: non_empty(str_at(value, "workspaceId")),
            output: non_empty(str_at(value, "output")),
            error: non_empty(str_at(value, "error")),
        })
    }

    pub fn duration_ms(&self) -> Option<i64> {
        let started = parse_iso_ms(&self.started_at)?;
        let ended = self.ended_at.as_deref().and_then(parse_iso_ms)?;
        Some((ended - started).max(0))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScheduleSummary {
    pub id: String,
    pub workspace_id: Option<String>,
    pub name: Option<String>,
    pub prompt: String,
    pub cadence: ScheduleCadence,
    pub start_at: Option<String>,
    pub target: ScheduleTarget,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    pub next_run_at: Option<String>,
    pub last_run_at: Option<String>,
    pub paused_at: Option<String>,
    pub expires_at: Option<String>,
    pub max_runs: Option<u64>,
    pub quota_failure_id: Option<String>,
    pub runs: Vec<ScheduleRun>,
    /// Host this schedule came from (`local` or a Hub node id); empty until tagged.
    pub host_id: String,
}

impl Default for ScheduleCadence {
    fn default() -> Self {
        Self::Cron {
            expression: "0 9 * * *".to_owned(),
            timezone: None,
        }
    }
}

impl Default for ScheduleTarget {
    fn default() -> Self {
        Self::NewAgent {
            config: NewAgentConfig::default(),
        }
    }
}

impl ScheduleSummary {
    pub fn from_value(value: &Value) -> Option<Self> {
        let id = str_at(value, "id")?;
        let prompt = str_at(value, "prompt").unwrap_or_default();
        let cadence = value
            .get("cadence")
            .and_then(ScheduleCadence::from_value)
            .unwrap_or_default();
        let target = value
            .get("target")
            .and_then(ScheduleTarget::from_value)
            .unwrap_or_default();
        let status = str_at(value, "status").unwrap_or_else(|| "active".to_owned());
        let runs = array_values(value.get("runs"))
            .into_iter()
            .filter_map(ScheduleRun::from_value)
            .collect();
        Some(Self {
            id,
            workspace_id: non_empty(str_at(value, "workspaceId")),
            name: non_empty(str_at(value, "name")),
            prompt,
            cadence,
            start_at: non_empty(str_at(value, "startAt")),
            target,
            status,
            created_at: str_at(value, "createdAt").unwrap_or_default(),
            updated_at: str_at(value, "updatedAt").unwrap_or_default(),
            next_run_at: non_empty(str_at(value, "nextRunAt")),
            last_run_at: non_empty(str_at(value, "lastRunAt")),
            paused_at: non_empty(str_at(value, "pausedAt")),
            expires_at: non_empty(str_at(value, "expiresAt")),
            max_runs: value.get("maxRuns").and_then(Value::as_u64),
            quota_failure_id: non_empty(str_at(value, "quotaFailureId")),
            runs,
            host_id: String::new(),
        })
    }

    pub fn without_runs(&self) -> Self {
        let mut copy = self.clone();
        copy.runs.clear();
        copy
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScheduleListPayload {
    pub schedules: Vec<ScheduleSummary>,
    pub error: Option<String>,
}

impl ScheduleListPayload {
    pub fn from_value(value: &Value) -> Self {
        Self {
            schedules: array_values(value.get("schedules"))
                .into_iter()
                .filter_map(ScheduleSummary::from_value)
                .collect(),
            error: non_empty(str_at(value, "error")),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScheduleEnvelope {
    pub schedule: Option<ScheduleSummary>,
    pub error: Option<String>,
}

impl ScheduleEnvelope {
    pub fn from_value(value: &Value) -> Self {
        Self {
            schedule: value
                .get("schedule")
                .filter(|schedule| schedule.is_object())
                .and_then(ScheduleSummary::from_value),
            error: non_empty(str_at(value, "error")),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScheduleLogsPayload {
    pub runs: Vec<ScheduleRun>,
    pub error: Option<String>,
}

impl ScheduleLogsPayload {
    pub fn from_value(value: &Value) -> Self {
        Self {
            runs: array_values(value.get("runs"))
                .into_iter()
                .filter_map(ScheduleRun::from_value)
                .collect(),
            error: non_empty(str_at(value, "error")),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScheduleDeletePayload {
    pub schedule_id: Option<String>,
    pub error: Option<String>,
}

impl ScheduleDeletePayload {
    pub fn from_value(value: &Value) -> Self {
        Self {
            schedule_id: non_empty(str_at(value, "scheduleId")),
            error: non_empty(str_at(value, "error")),
        }
    }
}

// -- timestamps -------------------------------------------------------------

pub fn parse_iso_ms(value: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(value.trim())
        .ok()
        .map(|time| time.timestamp_millis())
}

fn format_iso_local(iso: &str, pattern: &str) -> String {
    parse_iso_ms(iso)
        .and_then(DateTime::<Utc>::from_timestamp_millis)
        .map(|time| time.with_timezone(&Local).format(pattern).to_string())
        .unwrap_or_else(|| iso.to_owned())
}

pub fn format_run_time(iso: &str) -> String {
    format_iso_local(iso, "%m-%d %H:%M")
}

pub fn format_duration_ms(ms: i64) -> String {
    let seconds = (ms / 1000).max(0);
    if seconds < 60 {
        return format!("{seconds}s");
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{minutes}m");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{hours}h{}m", minutes % 60);
    }
    format!("{}d{}h", hours / 24, hours % 24)
}

pub fn format_local_datetime(iso: Option<&str>) -> String {
    iso.filter(|value| !value.trim().is_empty())
        .map(|value| format_iso_local(value, "%Y-%m-%d %H:%M"))
        .unwrap_or_default()
}

/// Parse a local `YYYY-MM-DD HH:MM` value (or with `T`) into an RFC 3339
/// timestamp with the local UTC offset. Rejects invalid calendar dates and
/// nonexistent local times (DST gaps).
pub fn parse_local_datetime(input: &str) -> Result<String, String> {
    let trimmed = input.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 16
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !matches!(bytes[10], b' ' | b'T')
        || bytes[13] != b':'
        || !bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7 | 10 | 13) || byte.is_ascii_digit())
    {
        return Err("请按 YYYY-MM-DD HH:mm 输入有效的本地时间".to_owned());
    }
    let normalized = format!("{} {}", &trimmed[..10], &trimmed[11..]);
    let naive = NaiveDateTime::parse_from_str(&normalized, "%Y-%m-%d %H:%M")
        .map_err(|_| "请按 YYYY-MM-DD HH:mm 输入有效的本地时间".to_owned())?;
    let local = Local
        .from_local_datetime(&naive)
        .earliest()
        .ok_or_else(|| "请按 YYYY-MM-DD HH:mm 输入有效的本地时间".to_owned())?;
    Ok(local.to_rfc3339_opts(SecondsFormat::Secs, false))
}

pub fn format_local_input_for_edit(iso: Option<&str>) -> String {
    format_local_datetime(iso)
}

pub fn is_valid_max_runs(input: &str) -> bool {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return true;
    }
    trimmed.bytes().all(|byte| byte.is_ascii_digit())
        && !trimmed.starts_with('0')
        && trimmed.parse::<u64>().is_ok()
}

pub fn parse_max_runs(input: &str) -> Result<Option<u64>, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if !is_valid_max_runs(trimmed) {
        return Err("请输入正整数，或留空表示不限".to_owned());
    }
    trimmed
        .parse::<u64>()
        .map(Some)
        .map_err(|_| "请输入正整数，或留空表示不限".to_owned())
}

// -- cadence parsing and formatting -----------------------------------------

const MS_PER_SECOND: i64 = 1_000;
const MS_PER_MINUTE: i64 = 60 * MS_PER_SECOND;
const MS_PER_HOUR: i64 = 60 * MS_PER_MINUTE;
const MS_PER_DAY: i64 = 24 * MS_PER_HOUR;

/// Parse an interval string such as `30m`, `2h`, `1d`, `45s`, `500ms`.
pub fn parse_every_duration(input: &str) -> Result<i64, String> {
    let trimmed = input.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return Err("请输入正整数间隔，例如 30m / 2h / 1d".to_owned());
    }
    let (digits, unit_ms) = if let Some(digits) = trimmed.strip_suffix("ms") {
        (digits, 1)
    } else if let Some(digits) = trimmed.strip_suffix('s') {
        (digits, MS_PER_SECOND)
    } else if let Some(digits) = trimmed.strip_suffix('m') {
        (digits, MS_PER_MINUTE)
    } else if let Some(digits) = trimmed.strip_suffix('h') {
        (digits, MS_PER_HOUR)
    } else if let Some(digits) = trimmed.strip_suffix('d') {
        (digits, MS_PER_DAY)
    } else {
        return Err("请输入正整数间隔，例如 30m / 2h / 1d".to_owned());
    };
    if digits.is_empty()
        || digits.starts_with('0')
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err("请输入正整数间隔，例如 30m / 2h / 1d".to_owned());
    }
    let value = digits
        .parse::<i64>()
        .map_err(|_| "间隔数值过大".to_owned())?;
    value
        .checked_mul(unit_ms)
        .ok_or_else(|| "间隔数值过大".to_owned())
}

pub fn format_every_duration(every_ms: i64) -> String {
    if every_ms <= 0 {
        return "1h".to_owned();
    }
    if every_ms % MS_PER_DAY == 0 {
        return format!("{}d", every_ms / MS_PER_DAY);
    }
    if every_ms % MS_PER_HOUR == 0 {
        return format!("{}h", every_ms / MS_PER_HOUR);
    }
    if every_ms % MS_PER_MINUTE == 0 {
        return format!("{}m", every_ms / MS_PER_MINUTE);
    }
    if every_ms % MS_PER_SECOND == 0 {
        return format!("{}s", every_ms / MS_PER_SECOND);
    }
    format!("{every_ms}ms")
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CronBuilder {
    Minutes {
        every: u32,
    },
    Hourly {
        every: u32,
        minute: u32,
    },
    Daily {
        hour: u32,
        minute: u32,
    },
    Weekly {
        days: Vec<u32>,
        hour: u32,
        minute: u32,
    },
    Monthly {
        day: u32,
        hour: u32,
        minute: u32,
    },
}

fn parse_canonical_u32(source: &str) -> Option<u32> {
    if source.is_empty() || !source.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = source.parse::<u32>().ok()?;
    (value.to_string() == source).then_some(value)
}

fn validate_cron_field(source: &str, min: u32, max: u32, name: &str) -> Result<(), String> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err(format!("Cron {name}字段无效"));
    }
    for raw_part in trimmed.split(',') {
        let part = raw_part.trim();
        if part.is_empty() {
            return Err(format!("Cron {name}字段无效"));
        }
        let mut step_parts = part.split('/');
        let base = step_parts.next().unwrap_or_default();
        let step_source = step_parts.next();
        if step_parts.next().is_some() {
            return Err(format!("Cron {name}步长无效"));
        }
        if let Some(step_source) = step_source {
            let step = parse_canonical_u32(step_source.trim())
                .ok_or_else(|| format!("Cron {name}步长无效"))?;
            if step == 0 {
                return Err(format!("Cron {name}步长无效"));
            }
        }
        if base == "*" {
            continue;
        }
        if let Some((start_source, end_source)) = base.split_once('-') {
            let start =
                parse_canonical_u32(start_source).ok_or_else(|| format!("Cron {name}范围无效"))?;
            let end =
                parse_canonical_u32(end_source).ok_or_else(|| format!("Cron {name}范围无效"))?;
            if start > end || start < min || end > max {
                return Err(format!("Cron {name}范围无效"));
            }
            continue;
        }
        let value = parse_canonical_u32(base).ok_or_else(|| format!("Cron {name}取值无效"))?;
        if value < min || value > max {
            return Err(format!("Cron {name}取值无效"));
        }
    }
    Ok(())
}

/// Validate a 5-field cron expression (minute hour day-of-month month day-of-week).
/// Validate an optional IANA timezone name (`UTC`, `Asia/Shanghai`, ...).
/// An empty timezone is valid and means the daemon default (UTC).
pub fn validate_timezone(timezone: &str) -> Result<(), String> {
    let trimmed = timezone.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    trimmed
        .parse::<chrono_tz::Tz>()
        .map(|_| ())
        .map_err(|_| format!("无效的 IANA 时区: {trimmed}（例如 Asia/Shanghai）"))
}

pub fn validate_cron(expression: &str) -> Result<(), String> {
    let trimmed = expression.trim();
    if trimmed.is_empty() {
        return Err("请输入 Cron 表达式".to_owned());
    }
    let fields: Vec<&str> = trimmed.split_whitespace().collect();
    if fields.len() != 5 {
        return Err("Cron 表达式必须包含 5 个字段（分 时 日 月 星期）".to_owned());
    }
    const BOUNDS: [(u32, u32, &str); 5] = [
        (0, 59, "分钟"),
        (0, 23, "小时"),
        (1, 31, "日"),
        (1, 12, "月"),
        (0, 6, "星期"),
    ];
    for (field, (min, max, name)) in fields.iter().zip(BOUNDS) {
        validate_cron_field(field, min, max, name)?;
    }
    Ok(())
}

fn every_step(field: &str, max: u32) -> Option<u32> {
    if field == "*" {
        return Some(1);
    }
    let digits = field.strip_prefix("*/")?;
    let step = parse_canonical_u32(digits)?;
    (step >= 1 && step <= max).then_some(step)
}

fn literal_u32(field: &str, min: u32, max: u32) -> Option<u32> {
    let value = parse_canonical_u32(field)?;
    (value >= min && value <= max).then_some(value)
}

fn parse_weekdays(field: &str) -> Option<Vec<u32>> {
    let mut days = Vec::new();
    for part in field.split(',') {
        if let Some((start_source, end_source)) = part.split_once('-') {
            let start = parse_canonical_u32(start_source)?;
            let end = parse_canonical_u32(end_source)?;
            if start > end || end > 6 {
                return None;
            }
            for day in start..=end {
                if !days.contains(&day) {
                    days.push(day);
                }
            }
            continue;
        }
        let day = literal_u32(part, 0, 6)?;
        if !days.contains(&day) {
            days.push(day);
        }
    }
    days.sort_unstable();
    Some(days)
}

fn parse_cron_builder(expression: &str) -> Option<CronBuilder> {
    if validate_cron(expression).is_err() {
        return None;
    }
    let trimmed = expression.trim();
    let fields: Vec<&str> = trimmed.split_whitespace().collect();
    let [minute_field, hour_field, dom_field, month_field, dow_field] = fields.as_slice() else {
        return None;
    };
    if *month_field != "*" {
        return None;
    }
    if let Some(every) = every_step(minute_field, 59) {
        return (*hour_field == "*" && *dom_field == "*" && *dow_field == "*")
            .then_some(CronBuilder::Minutes { every });
    }
    let minute = literal_u32(minute_field, 0, 59)?;
    if let Some(every) = every_step(hour_field, 23) {
        return (*dom_field == "*" && *dow_field == "*")
            .then_some(CronBuilder::Hourly { every, minute });
    }
    let hour = literal_u32(hour_field, 0, 23)?;
    if *dom_field == "*" {
        if *dow_field == "*" {
            return Some(CronBuilder::Daily { hour, minute });
        }
        return parse_weekdays(dow_field).map(|days| CronBuilder::Weekly { days, hour, minute });
    }
    let day = literal_u32(dom_field, 1, 31)?;
    (*dow_field == "*").then_some(CronBuilder::Monthly { day, hour, minute })
}

fn weekday_name(day: u32) -> &'static str {
    match day {
        0 => "周日",
        1 => "周一",
        2 => "周二",
        3 => "周三",
        4 => "周四",
        5 => "周五",
        _ => "周六",
    }
}

fn describe_cron(cadence: &ScheduleCadence) -> Option<String> {
    let ScheduleCadence::Cron {
        expression,
        timezone,
    } = cadence
    else {
        return None;
    };
    let builder = parse_cron_builder(expression)?;
    match builder {
        CronBuilder::Minutes { every } => Some(if every == 1 {
            "每分钟".to_owned()
        } else {
            format!("每 {every} 分钟")
        }),
        CronBuilder::Hourly { every, minute } => Some(if every > 1 {
            format!("每 {every} 小时的第 {minute:02} 分钟")
        } else if minute == 0 {
            "每小时".to_owned()
        } else {
            format!("每小时的第 {minute:02} 分钟")
        }),
        CronBuilder::Daily { hour, minute }
        | CronBuilder::Monthly {
            day: _,
            hour,
            minute,
        } => {
            let day_label = match builder {
                CronBuilder::Daily { .. } => "每天".to_owned(),
                CronBuilder::Monthly { day, .. } => format!("每月 {day} 日"),
                _ => unreachable!(),
            };
            let time = format!("{hour:02}:{minute:02}");
            Some(with_timezone(&day_label, &time, timezone.as_deref()))
        }
        CronBuilder::Weekly { days, hour, minute } => {
            let day_label = if days == [0, 1, 2, 3, 4, 5, 6] {
                "每天".to_owned()
            } else if days == [1, 2, 3, 4, 5] {
                "工作日".to_owned()
            } else if days == [0, 6] {
                "周末".to_owned()
            } else if days.len() == 1 {
                format!("每{}", weekday_name(days[0]))
            } else {
                let ordered = [1, 2, 3, 4, 5, 6, 0];
                let names: Vec<&str> = ordered
                    .iter()
                    .filter(|day| days.contains(day))
                    .map(|day| weekday_name(*day))
                    .collect();
                format!("每{}", names.join("、"))
            };
            let time = format!("{hour:02}:{minute:02}");
            Some(with_timezone(&day_label, &time, timezone.as_deref()))
        }
    }
}

fn with_timezone(day: &str, time: &str, timezone: Option<&str>) -> String {
    match timezone.map(str::trim).filter(|zone| !zone.is_empty()) {
        Some(zone) => format!("{day} {time}（{zone}）"),
        None => format!("{day} {time}"),
    }
}

pub fn format_cadence(cadence: &ScheduleCadence) -> String {
    match cadence {
        ScheduleCadence::Once { at } => {
            format!("{} 执行一次", format_iso_local(at, "%Y-%m-%d %H:%M"))
        }
        ScheduleCadence::Every { every_ms } => {
            let ms = (*every_ms).max(1);
            if ms % MS_PER_DAY == 0 {
                format!("每 {} 天", ms / MS_PER_DAY)
            } else if ms % MS_PER_HOUR == 0 {
                format!("每 {} 小时", ms / MS_PER_HOUR)
            } else if ms % MS_PER_MINUTE == 0 {
                format!("每 {} 分钟", ms / MS_PER_MINUTE)
            } else if ms % MS_PER_SECOND == 0 {
                format!("每 {} 秒", ms / MS_PER_SECOND)
            } else {
                format!("每 {ms} 毫秒")
            }
        }
        ScheduleCadence::Cron { expression, .. } => {
            describe_cron(cadence).unwrap_or_else(|| expression.clone())
        }
    }
}

// -- relative time formatting ----------------------------------------------

pub fn format_next_run(iso: Option<&str>, now_ms: i64) -> String {
    let Some(target) = iso.and_then(parse_iso_ms) else {
        return String::new();
    };
    let diff = target - now_ms;
    if diff <= 0 || diff < MS_PER_MINUTE {
        return "即将运行".to_owned();
    }
    let minutes = ((diff as f64) / MS_PER_MINUTE as f64).round() as i64;
    if minutes < 60 {
        return format!("{minutes} 分钟后");
    }
    let hours = ((diff as f64) / MS_PER_HOUR as f64).round() as i64;
    if hours < 24 {
        return format!("{hours} 小时后");
    }
    let days = ((diff as f64) / MS_PER_DAY as f64).round() as i64;
    format!("{days} 天后")
}

pub fn format_time_ago(iso: &str, now_ms: i64) -> String {
    let Some(time) = parse_iso_ms(iso) else {
        return iso.to_owned();
    };
    let diff = now_ms - time;
    if diff < 10_000 {
        return "刚刚".to_owned();
    }
    if diff < MS_PER_MINUTE {
        return format!("{} 秒前", diff / 1000);
    }
    if diff < MS_PER_HOUR {
        return format!("{} 分钟前", diff / MS_PER_MINUTE);
    }
    if diff < MS_PER_DAY {
        return format!("{} 小时前", diff / MS_PER_HOUR);
    }
    if diff < 7 * MS_PER_DAY {
        return format!("{} 天前", diff / MS_PER_DAY);
    }
    DateTime::<Utc>::from_timestamp_millis(time)
        .map(|time| time.with_timezone(&Local).format("%-m月%-d日").to_string())
        .unwrap_or_else(|| iso.to_owned())
}

// -- derived state, buckets, sorting ----------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScheduleDerivedState {
    Active,
    Paused,
    Expired,
    Finished,
    TargetGone,
}

impl ScheduleDerivedState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Expired => "expired",
            Self::Finished => "finished",
            Self::TargetGone => "targetGone",
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Active => "●",
            Self::Paused => "‖",
            Self::Expired => "◌",
            Self::Finished => "✓",
            Self::TargetGone => "✕",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleBucket {
    Runnable,
    Ended,
}

pub fn schedule_bucket(state: ScheduleDerivedState) -> ScheduleBucket {
    match state {
        ScheduleDerivedState::Active | ScheduleDerivedState::Paused => ScheduleBucket::Runnable,
        _ => ScheduleBucket::Ended,
    }
}

fn is_expired(schedule: &ScheduleSummary, now_ms: i64) -> bool {
    schedule
        .expires_at
        .as_deref()
        .and_then(parse_iso_ms)
        .is_some_and(|expires_at| expires_at <= now_ms)
}

pub fn derive_state(
    schedule: &ScheduleSummary,
    now_ms: i64,
    agents_loaded: bool,
    agent_exists: impl Fn(&str) -> bool,
) -> ScheduleDerivedState {
    if is_expired(schedule, now_ms) {
        return ScheduleDerivedState::Expired;
    }
    if let ScheduleTarget::Agent { agent_id } = &schedule.target
        && agents_loaded
        && !agent_exists(agent_id)
    {
        return ScheduleDerivedState::TargetGone;
    }
    if schedule.status == "completed" {
        return ScheduleDerivedState::Finished;
    }
    if schedule.status == "paused" {
        return ScheduleDerivedState::Paused;
    }
    ScheduleDerivedState::Active
}

/// `lastRunAt` records when a run finishes, not when it starts. Ended sorts
/// expire/target-gone timestamps ahead of the raw update time.
pub fn schedule_end_time(schedule: &ScheduleSummary, state: ScheduleDerivedState) -> i64 {
    let updated_at = parse_iso_ms(&schedule.updated_at).unwrap_or(0);
    let last_run_at = schedule.last_run_at.as_deref().and_then(parse_iso_ms);
    if state == ScheduleDerivedState::Expired
        && let Some(expires_at) = schedule.expires_at.as_deref().and_then(parse_iso_ms)
        && (schedule.status != "completed" || updated_at >= expires_at)
    {
        return expires_at.max(last_run_at.unwrap_or(expires_at));
    }
    if state == ScheduleDerivedState::TargetGone && schedule.status != "completed" {
        return updated_at;
    }
    last_run_at.unwrap_or(updated_at)
}

pub fn resolve_title(schedule: &ScheduleSummary) -> String {
    if let Some(name) = schedule
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return name.to_owned();
    }
    if let ScheduleTarget::NewAgent { config } = &schedule.target
        && let Some(title) = config
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        return title.to_owned();
    }
    schedule
        .prompt
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| UNTITLED_SCHEDULE_LABEL.to_owned())
}

pub fn shorten_cwd(cwd: &str) -> String {
    let trimmed = cwd.trim();
    if trimmed.is_empty() {
        return "未指定目录".to_owned();
    }
    for prefix in ["/home/", "/Users/"] {
        if let Some(rest) = trimmed.strip_prefix(prefix)
            && let Some((_, after)) = rest.split_once('/')
        {
            return format!("~/{after}");
        }
        if rest_is_user_only(trimmed, prefix) {
            return "~".to_owned();
        }
    }
    trimmed.to_owned()
}

fn rest_is_user_only(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|rest| !rest.is_empty() && !rest.contains('/'))
}

pub struct TargetResolution {
    pub label: String,
    pub provider: Option<String>,
}

pub fn resolve_target(
    schedule: &ScheduleSummary,
    agent: Option<(&str, &str)>,
    workspace_name: Option<&str>,
    project_name: Option<&str>,
) -> TargetResolution {
    let (label, provider) = match &schedule.target {
        ScheduleTarget::Agent { .. } => match agent {
            Some((title, provider)) => {
                let label = title.trim();
                (
                    if label.is_empty() {
                        UNTITLED_AGENT_LABEL.to_owned()
                    } else {
                        label.to_owned()
                    },
                    non_empty(Some(provider.to_owned())),
                )
            }
            None => (AGENT_UNAVAILABLE_LABEL.to_owned(), None),
        },
        ScheduleTarget::NewAgent { config } => {
            let label = match config.cwd.as_deref() {
                Some(cwd) if !cwd.trim().is_empty() => project_name
                    .filter(|name| !name.trim().is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| shorten_cwd(cwd)),
                _ => "未指定目录".to_owned(),
            };
            (label, non_empty(Some(config.provider.clone())))
        }
    };
    let label = match workspace_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        Some(workspace) => format!("{workspace} · {label}"),
        None => label,
    };
    TargetResolution { label, provider }
}

pub fn format_meta(
    schedule: &ScheduleSummary,
    state: ScheduleDerivedState,
    now_ms: i64,
    host_label: Option<&str>,
) -> String {
    let mut parts = Vec::new();
    if let Some(host) = host_label.filter(|label| !label.trim().is_empty()) {
        parts.push(host.to_owned());
    }
    parts.push(format_cadence(&schedule.cadence));
    parts.push(format!(
        "创建于{}",
        format_time_ago(&schedule.created_at, now_ms)
    ));
    match schedule.last_run_at.as_deref() {
        Some(last) => parts.push(format!("上次运行：{}", format_time_ago(last, now_ms))),
        None => parts.push("尚未运行".to_owned()),
    }
    if state == ScheduleDerivedState::Active {
        let next = format_next_run(schedule.next_run_at.as_deref(), now_ms);
        if !next.is_empty() {
            parts.push(format!("下次运行：{next}"));
        }
    }
    parts.join(" · ")
}

// -- form payload builders --------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleDraft {
    pub workspace_id: String,
    pub name: Option<String>,
    pub prompt: String,
    pub cadence: ScheduleCadence,
    pub target: ScheduleTarget,
    pub max_runs: Option<u64>,
    pub expires_at: Option<String>,
    pub run_on_create: bool,
}

pub fn create_params(draft: &ScheduleDraft) -> Value {
    let mut params = json!({
        "workspaceId": draft.workspace_id,
        "prompt": draft.prompt,
        "cadence": draft.cadence.to_value(),
        "target": draft.target.to_value(),
        "runOnCreate": draft.run_on_create,
    });
    if let Some(name) = draft
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        params["name"] = json!(name);
    }
    if let Some(max_runs) = draft.max_runs {
        params["maxRuns"] = json!(max_runs);
    }
    if let Some(expires_at) = draft.expires_at.as_deref().filter(|s| !s.trim().is_empty()) {
        params["expiresAt"] = json!(expires_at);
    }
    params
}

/// Build a `schedule.update.request` containing only changed fields.
pub fn update_params(original: &ScheduleSummary, draft: &ScheduleDraft) -> Result<Value, String> {
    let mut params = json!({ "scheduleId": original.id });
    let mut changed = false;

    let original_name = original
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let draft_name = draft
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if original_name != draft_name {
        params["name"] = draft_name.map_or(Value::Null, |name| json!(name));
        changed = true;
    }

    let original_prompt = original.prompt.trim();
    let draft_prompt = draft.prompt.trim();
    if original_prompt != draft_prompt {
        params["prompt"] = json!(draft_prompt);
        changed = true;
    }

    if original.cadence != draft.cadence {
        params["cadence"] = draft.cadence.to_value();
        changed = true;
    }

    if original.max_runs != draft.max_runs {
        params["maxRuns"] = draft.max_runs.map_or(Value::Null, |value| json!(value));
        changed = true;
    }

    let original_expires = original
        .expires_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let draft_expires = draft
        .expires_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if original_expires != draft_expires {
        params["expiresAt"] = draft_expires.map_or(Value::Null, |value| json!(value));
        changed = true;
    }

    if original.workspace_id.is_none() && !draft.workspace_id.trim().is_empty() {
        params["workspaceId"] = json!(draft.workspace_id);
        changed = true;
    }

    match (&original.target, &draft.target) {
        (ScheduleTarget::Agent { agent_id: old }, ScheduleTarget::Agent { agent_id: new }) => {
            if old != new {
                params["target"] = draft.target.to_value();
                changed = true;
            }
        }
        (ScheduleTarget::NewAgent { config: old }, ScheduleTarget::NewAgent { config: new }) => {
            let mut config = serde_json::Map::new();
            if old.provider != new.provider {
                config.insert("provider".to_owned(), json!(new.provider));
            }
            let old_model = old.model.as_deref().filter(|s| !s.trim().is_empty());
            let new_model = new.model.as_deref().filter(|s| !s.trim().is_empty());
            if old_model != new_model {
                config.insert(
                    "model".to_owned(),
                    new_model.map_or(Value::Null, |value| json!(value)),
                );
            }
            let old_cwd = old.cwd.as_deref().filter(|s| !s.trim().is_empty());
            let new_cwd = new.cwd.as_deref().filter(|s| !s.trim().is_empty());
            if old_cwd != new_cwd && new_cwd.is_none() {
                // The update wire schema cannot null `cwd`; replace the whole
                // target so an explicitly cleared cwd is really removed.
                params["target"] = draft.target.to_value();
                changed = true;
            } else {
                if old_cwd != new_cwd
                    && let Some(new_cwd) = new_cwd
                {
                    config.insert("cwd".to_owned(), json!(new_cwd));
                }
                let old_archive = old.archive_on_finish;
                if old_archive != new.archive_on_finish
                    && let Some(value) = new.archive_on_finish
                {
                    config.insert("archiveOnFinish".to_owned(), json!(value));
                }
                if !config.is_empty() {
                    params["newAgentConfig"] = Value::Object(config);
                    changed = true;
                }
            }
        }
        _ => {
            params["target"] = draft.target.to_value();
            changed = true;
        }
    }

    if !changed {
        return Err("没有需要保存的更改".to_owned());
    }
    Ok(params)
}

pub fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

// -- run summary helpers ----------------------------------------------------

pub fn summarize_text(text: &str, max_chars: usize) -> String {
    let flattened: String = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if flattened.chars().count() <= max_chars {
        return flattened;
    }
    let mut result: String = flattened
        .chars()
        .take(max_chars.saturating_sub(1))
        .collect();
    result.push('…');
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now_ms() -> i64 {
        parse_iso_ms("2026-12-19T12:00:00Z").unwrap()
    }

    fn sample_schedule(overrides: Value) -> ScheduleSummary {
        let mut value = json!({
            "id": "sched-1",
            "workspaceId": "wks-1",
            "name": "每日报告",
            "prompt": "总结今天的进展\n第二行",
            "cadence": {"type": "cron", "expression": "0 9 * * *", "timezone": "Asia/Shanghai"},
            "target": {"type": "new-agent", "config": {
                "provider": "claude", "cwd": "/home/alice/projects/ait-tui", "model": "sonnet"
            }},
            "status": "active",
            "createdAt": "2026-12-16T12:00:00Z",
            "updatedAt": "2026-12-16T12:00:00Z",
            "nextRunAt": "2026-12-20T01:00:00Z",
            "lastRunAt": null,
            "pausedAt": null,
            "expiresAt": null,
            "maxRuns": null
        });
        if let (Some(dst), Some(src)) = (value.as_object_mut(), overrides.as_object()) {
            for (key, item) in src {
                dst.insert(key.clone(), item.clone());
            }
        }
        let mut schedule = ScheduleSummary::from_value(&value).unwrap();
        schedule.host_id = "local".to_owned();
        schedule
    }

    #[test]
    fn derive_state_covers_five_states_and_precedence() {
        let now = now_ms();
        let active = sample_schedule(json!({}));
        assert_eq!(
            derive_state(&active, now, true, |_| true),
            ScheduleDerivedState::Active
        );

        let paused = sample_schedule(json!({"status": "paused"}));
        assert_eq!(
            derive_state(&paused, now, true, |_| true),
            ScheduleDerivedState::Paused
        );

        let completed = sample_schedule(json!({"status": "completed"}));
        assert_eq!(
            derive_state(&completed, now, true, |_| true),
            ScheduleDerivedState::Finished
        );

        // Expiry beats completed/paused status.
        let expired = sample_schedule(json!({
            "status": "completed",
            "expiresAt": "2026-12-19T11:59:00Z"
        }));
        assert_eq!(
            derive_state(&expired, now, true, |_| true),
            ScheduleDerivedState::Expired
        );

        // Agent target missing only once the agent directory loaded.
        let agent_target = sample_schedule(json!({
            "target": {"type": "agent", "agentId": "missing-agent"},
            "status": "paused"
        }));
        assert_eq!(
            derive_state(&agent_target, now, true, |_| false),
            ScheduleDerivedState::TargetGone
        );
        assert_eq!(
            derive_state(&agent_target, now, false, |_| false),
            ScheduleDerivedState::Paused
        );
    }

    #[test]
    fn buckets_and_end_time_sorting_follow_upstream() {
        let now = now_ms();
        let active = sample_schedule(json!({}));
        let paused = sample_schedule(json!({"status": "paused"}));
        let finished = sample_schedule(json!({"status": "completed"}));
        assert_eq!(
            schedule_bucket(derive_state(&active, now, true, |_| true)),
            ScheduleBucket::Runnable
        );
        assert_eq!(
            schedule_bucket(derive_state(&paused, now, true, |_| true)),
            ScheduleBucket::Runnable
        );
        assert_eq!(
            schedule_bucket(derive_state(&finished, now, true, |_| true)),
            ScheduleBucket::Ended
        );

        let expired_completed = sample_schedule(json!({
            "status": "completed",
            "expiresAt": "2026-12-10T00:00:00Z",
            "updatedAt": "2026-12-12T00:00:00Z",
            "lastRunAt": "2026-12-09T00:00:00Z"
        }));
        let state = ScheduleDerivedState::Expired;
        let end = schedule_end_time(&expired_completed, state);
        assert_eq!(end, parse_iso_ms("2026-12-10T00:00:00Z").unwrap());

        let expired_active = sample_schedule(json!({
            "status": "active",
            "expiresAt": "2026-12-10T00:00:00Z",
            "updatedAt": "2026-12-09T00:00:00Z",
            "lastRunAt": "2026-12-11T00:00:00Z"
        }));
        assert_eq!(
            schedule_end_time(&expired_active, state),
            parse_iso_ms("2026-12-11T00:00:00Z").unwrap()
        );

        let gone = sample_schedule(json!({"status": "paused"}));
        assert_eq!(
            schedule_end_time(&gone, ScheduleDerivedState::TargetGone),
            parse_iso_ms(&gone.updated_at).unwrap()
        );
    }

    #[test]
    fn cadence_copy_and_duration_parsing() {
        let once_at = parse_local_datetime("2026-12-20 09:00").unwrap();
        assert_eq!(
            format_cadence(&ScheduleCadence::Once { at: once_at }),
            "2026-12-20 09:00 执行一次"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Every {
                every_ms: 2 * 3_600_000
            }),
            "每 2 小时"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Cron {
                expression: "0 9 * * *".to_owned(),
                timezone: Some("Asia/Shanghai".to_owned())
            }),
            "每天 09:00（Asia/Shanghai）"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Cron {
                expression: "*/15 * * * *".to_owned(),
                timezone: None
            }),
            "每 15 分钟"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Cron {
                expression: "30 8 * * 1-5".to_owned(),
                timezone: None
            }),
            "工作日 08:30"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Cron {
                expression: "5 4 1 * *".to_owned(),
                timezone: None
            }),
            "每月 1 日 04:05"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Cron {
                expression: "not a cron".to_owned(),
                timezone: None
            }),
            "not a cron"
        );

        assert_eq!(parse_every_duration("30m").unwrap(), 1_800_000);
        assert_eq!(parse_every_duration("2h").unwrap(), 7_200_000);
        assert_eq!(parse_every_duration("1d").unwrap(), 86_400_000);
        assert_eq!(parse_every_duration("45s").unwrap(), 45_000);
        assert_eq!(parse_every_duration("500ms").unwrap(), 500);
        assert!(parse_every_duration("").is_err());
        assert!(parse_every_duration("0m").is_err());
        assert!(parse_every_duration("2w").is_err());
        assert!(parse_every_duration("-1h").is_err());
        assert_eq!(format_every_duration(7_200_000), "2h");
        assert_eq!(format_every_duration(86_400_000), "1d");
    }

    #[test]
    fn local_datetime_parsing_roundtrips_and_rejects_invalid_values() {
        let iso = parse_local_datetime("2026-12-20 09:30").unwrap();
        let parsed = DateTime::parse_from_rfc3339(&iso).unwrap();
        assert_eq!(
            parsed
                .with_timezone(&Local)
                .format("%Y-%m-%d %H:%M")
                .to_string(),
            "2026-12-20 09:30"
        );
        assert_eq!(format_local_datetime(Some(&iso)), "2026-12-20 09:30");
        assert_eq!(parse_local_datetime("2026-12-20T09:30").unwrap(), iso);
        assert!(parse_local_datetime("2026-02-30 09:00").is_err());
        assert!(parse_local_datetime("2026-12-20 24:00").is_err());
        assert!(parse_local_datetime("tomorrow").is_err());
    }

    #[test]
    fn cron_validation_accepts_canonical_shapes() {
        assert!(validate_cron("0 9 * * *").is_ok());
        assert!(validate_cron("*/15 8-18 1-5 * 1,5").is_ok());
        assert!(validate_cron("").is_err());
        assert!(validate_cron("* * * *").is_err());
        assert!(validate_cron("60 * * * *").is_err());
        assert!(validate_cron("*/0 * * * *").is_err());
        assert!(validate_cron("* * * * 7").is_err());
    }

    #[test]
    fn relative_time_formatting_matches_zh_copy() {
        let now = now_ms();
        assert_eq!(
            format_next_run(Some("2026-12-19T12:00:30Z"), now),
            "即将运行"
        );
        assert_eq!(
            format_next_run(Some("2026-12-19T14:00:00Z"), now),
            "2 小时后"
        );
        assert_eq!(format_next_run(Some("2026-12-20T15:00:00Z"), now), "1 天后");
        assert_eq!(format_next_run(None, now), "");
        assert_eq!(format_time_ago("2026-12-19T11:59:55Z", now), "刚刚");
        assert_eq!(format_time_ago("2026-12-19T11:30:00Z", now), "30 分钟前");
        assert_eq!(format_time_ago("2026-12-16T12:00:00Z", now), "3 天前");
    }

    #[test]
    fn title_target_and_meta_formatting() {
        let now = now_ms();
        let schedule = sample_schedule(json!({}));
        assert_eq!(resolve_title(&schedule), "每日报告");
        let target = resolve_target(&schedule, None, Some("ait-tui"), Some("ait-tui"));
        assert_eq!(target.label, "ait-tui · ait-tui");
        assert_eq!(target.provider.as_deref(), Some("claude"));

        let untitled = sample_schedule(json!({
            "name": null,
            "prompt": "\n  第一行  \n第二行"
        }));
        assert_eq!(resolve_title(&untitled), "第一行");
        let meta = format_meta(&schedule, ScheduleDerivedState::Active, now, Some("Local"));
        assert_eq!(
            meta,
            "Local · 每天 09:00（Asia/Shanghai） · 创建于3 天前 · 尚未运行 · 下次运行：13 小时后"
        );

        let gone = sample_schedule(json!({
            "target": {"type": "agent", "agentId": "a1"}
        }));
        let target = resolve_target(&gone, None, Some("ws"), None);
        assert_eq!(target.label, "ws · Agent 不可用");
        assert_eq!(target.provider, None);
    }

    #[test]
    fn form_payloads_match_protocol_and_updates_only_changes() {
        let draft = ScheduleDraft {
            workspace_id: "wks-1".to_owned(),
            name: Some("每日总结".to_owned()),
            prompt: "总结今天的进展".to_owned(),
            cadence: ScheduleCadence::Cron {
                expression: "0 9 * * *".to_owned(),
                timezone: Some("Asia/Shanghai".to_owned()),
            },
            target: ScheduleTarget::NewAgent {
                config: NewAgentConfig {
                    provider: "claude".to_owned(),
                    model: Some("sonnet".to_owned()),
                    cwd: Some("/tmp/ait".to_owned()),
                    ..Default::default()
                },
            },
            max_runs: Some(5),
            expires_at: Some("2026-12-31T00:00:00+08:00".to_owned()),
            run_on_create: true,
        };
        let created = create_params(&draft);
        assert_eq!(created["workspaceId"], "wks-1");
        assert_eq!(created["name"], "每日总结");
        assert_eq!(created["cadence"]["type"], "cron");
        assert_eq!(created["cadence"]["timezone"], "Asia/Shanghai");
        assert_eq!(created["target"]["type"], "new-agent");
        assert_eq!(created["target"]["config"]["provider"], "claude");
        assert_eq!(created["maxRuns"], 5);
        assert_eq!(created["runOnCreate"], true);

        let original = sample_schedule(json!({}));
        let mut edited = draft;
        edited.name = None;
        edited.prompt = "新的提示词".to_owned();
        edited.cadence = ScheduleCadence::Every {
            every_ms: 3_600_000,
        };
        edited.target = ScheduleTarget::NewAgent {
            config: NewAgentConfig {
                provider: "claude".to_owned(),
                model: Some("opus".to_owned()),
                cwd: Some("/home/alice/projects/ait-tui".to_owned()),
                ..Default::default()
            },
        };
        edited.max_runs = None;
        edited.expires_at = None;
        let update = update_params(&original, &edited).unwrap();
        assert_eq!(update["scheduleId"], "sched-1");
        assert_eq!(update["name"], Value::Null);
        assert_eq!(update["prompt"], "新的提示词");
        assert_eq!(update["cadence"]["type"], "every");
        assert_eq!(update["maxRuns"], Value::Null);
        assert_eq!(update["expiresAt"], Value::Null);
        assert_eq!(update["newAgentConfig"]["model"], "opus");
        assert!(update.get("workspaceId").is_none());
        assert!(update["newAgentConfig"].get("provider").is_none());

        let unchanged = ScheduleDraft {
            workspace_id: "wks-1".to_owned(),
            name: original.name.clone(),
            prompt: original.prompt.clone(),
            cadence: original.cadence.clone(),
            target: original.target.clone(),
            max_runs: original.max_runs,
            expires_at: original.expires_at.clone(),
            run_on_create: false,
        };
        assert!(update_params(&original, &unchanged).is_err());
    }

    #[test]
    fn validates_iana_timezone_and_clears_new_agent_cwd_with_target_replacement() {
        assert!(validate_timezone("").is_ok());
        assert!(validate_timezone("UTC").is_ok());
        assert!(validate_timezone("Asia/Shanghai").is_ok());
        assert!(validate_timezone("Mars/Olympus").is_err());

        let original = sample_schedule(json!({
            "target": {"type": "new-agent", "config": {
                "provider": "claude", "cwd": "/tmp/work", "model": "sonnet"
            }}
        }));
        let draft = ScheduleDraft {
            workspace_id: "wks-1".to_owned(),
            name: original.name.clone(),
            prompt: original.prompt.clone(),
            cadence: original.cadence.clone(),
            target: ScheduleTarget::NewAgent {
                config: NewAgentConfig {
                    provider: "claude".to_owned(),
                    cwd: None,
                    model: Some("sonnet".to_owned()),
                    ..Default::default()
                },
            },
            max_runs: original.max_runs,
            expires_at: original.expires_at.clone(),
            run_on_create: false,
        };
        let update = update_params(&original, &draft).unwrap();
        assert!(update.get("newAgentConfig").is_none());
        assert_eq!(update["target"]["type"], "new-agent");
        assert!(update["target"]["config"].get("cwd").is_none());
    }

    #[test]
    fn response_parsing_handles_error_fields_and_runs() {
        let list = ScheduleListPayload::from_value(&json!({
            "schedules": [],
            "error": "boom"
        }));
        assert_eq!(list.error.as_deref(), Some("boom"));
        assert!(list.schedules.is_empty());

        let envelope = ScheduleEnvelope::from_value(&json!({
            "schedule": {
                "id": "s1",
                "name": "task",
                "prompt": "do it",
                "cadence": {"type": "every", "everyMs": 60000},
                "target": {"type": "agent", "agentId": "a1"},
                "status": "paused",
                "createdAt": "2026-12-19T10:00:00Z",
                "updatedAt": "2026-12-19T10:00:00Z",
                "runs": [{
                    "id": "r1", "scheduledFor": "2026-12-19T10:00:00Z",
                    "startedAt": "2026-12-19T10:00:00Z",
                    "endedAt": "2026-12-19T10:00:05Z",
                    "status": "succeeded", "agentId": "a1", "output": "ok", "error": null
                }]
            },
            "error": null,
            "unknown": true
        }));
        let schedule = envelope.schedule.unwrap();
        assert_eq!(schedule.cadence, ScheduleCadence::Every { every_ms: 60000 });
        assert_eq!(schedule.runs.len(), 1);
        assert_eq!(schedule.runs[0].duration_ms(), Some(5000));
        assert_eq!(envelope.error, None);

        let failed = ScheduleEnvelope::from_value(&json!({
            "schedule": null,
            "error": "schedule_running"
        }));
        assert!(failed.schedule.is_none());
        assert_eq!(failed.error.as_deref(), Some("schedule_running"));

        let logs = ScheduleLogsPayload::from_value(&json!({
            "runs": [{"id": "r2", "status": "failed", "error": "no"}],
            "error": "partial"
        }));
        assert_eq!(logs.runs.len(), 1);
        assert_eq!(logs.error.as_deref(), Some("partial"));

        let deleted = ScheduleDeletePayload::from_value(&json!({
            "scheduleId": "s1",
            "error": ""
        }));
        assert_eq!(deleted.schedule_id.as_deref(), Some("s1"));
        assert_eq!(deleted.error, None);
    }
}
