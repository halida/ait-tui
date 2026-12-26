//! Persistent local user settings (`settings.json`, schema v1) and the
//! declarative contracts shared by the Settings modal state and UI.
//!
//! The file lives at `~/.config/ait-tui/settings.json` and intentionally
//! stores no credentials (login tokens/sessions stay in their own files).
//!
//! Wave 0 exposes the full declarative contract surface consumed by later
//! parallel workers, so some variants/helpers are intentionally unused yet.
#![allow(dead_code)]

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

pub use crate::client::protocol::SelectOption;

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

/// Default behavior for `Enter` while an Agent turn is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendBehavior {
    #[default]
    Steer,
    Interrupt,
    Queue,
}

impl SendBehavior {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Steer => "steer",
            Self::Interrupt => "interrupt",
            Self::Queue => "queue",
        }
    }
}

/// Default level of detail for tool-call entries in the Timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCallDetailLevel {
    #[default]
    Overview,
    Detailed,
}

impl ToolCallDetailLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Detailed => "detailed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralSettings {
    pub send_behavior: SendBehavior,
    pub default_timeline_mode: String,
    pub sidebar_group_mode: String,
    pub task_board_sort: String,
    pub task_board_show_children: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            send_behavior: SendBehavior::Steer,
            default_timeline_mode: "all".to_owned(),
            sidebar_group_mode: "status".to_owned(),
            task_board_sort: "recent".to_owned(),
            task_board_show_children: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub auto_expand_reasoning: bool,
    pub tool_call_detail_level: ToolCallDetailLevel,
    /// P1 theme system (kept in v1 so downgrading does not drop the value).
    pub theme: String,
    /// P1 `two-face` syntax theme for the file preview tab.
    pub syntax_theme: String,
    /// P1 mouse hover shortcut hint toggle.
    pub show_hover_hints: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            auto_expand_reasoning: false,
            tool_call_detail_level: ToolCallDetailLevel::Overview,
            theme: "default".to_owned(),
            syntax_theme: "Base16OceanDark".to_owned(),
            show_hover_hints: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorSettings {
    pub external_editor: String,
    pub file_default_wrap: bool,
    pub markdown_default_view: String,
    pub diff_compare_mode: String,
    pub diff_ignore_whitespace: bool,
    pub diff_default_wrap: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            external_editor: String::new(),
            file_default_wrap: false,
            markdown_default_view: "rendered".to_owned(),
            diff_compare_mode: "uncommitted".to_owned(),
            diff_ignore_whitespace: false,
            diff_default_wrap: false,
        }
    }
}

/// P1 terminal notification preferences; disabled by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationSettings {
    pub enabled: bool,
    pub method: String,
    pub on_permission: bool,
    pub on_error: bool,
    pub on_turn_complete: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            method: "bell".to_owned(),
            on_permission: true,
            on_error: true,
            on_turn_complete: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageUserSettings {
    pub show_status_badge: bool,
    pub display_as: String,
    /// `None` means "follow Ait defaults" rather than an explicit empty pin list.
    pub pins: Option<Vec<crate::usage::UsagePin>>,
}

impl Default for UsageUserSettings {
    fn default() -> Self {
        Self {
            show_status_badge: true,
            display_as: "used".to_owned(),
            pins: None,
        }
    }
}

/// Versioned local user settings.
///
/// Unknown top-level keys from newer versions are retained in [`Self::extra`]
/// so a downgrade does not silently discard them on the next save.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UserSettings {
    pub version: u32,
    pub general: GeneralSettings,
    pub appearance: AppearanceSettings,
    pub editor: EditorSettings,
    pub notifications: NotificationSettings,
    pub usage: UsageUserSettings,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_SCHEMA_VERSION,
            general: GeneralSettings::default(),
            appearance: AppearanceSettings::default(),
            editor: EditorSettings::default(),
            notifications: NotificationSettings::default(),
            usage: UsageUserSettings::default(),
            extra: Map::new(),
        }
    }
}

impl<'de> Deserialize<'de> for UserSettings {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = Value::deserialize(deserializer)?;
        let (settings, _) = parse_user_settings_tolerant(&raw);
        Ok(settings)
    }
}

const KNOWN_TOP_LEVEL_KEYS: [&str; 6] = [
    "version",
    "general",
    "appearance",
    "editor",
    "notifications",
    "usage",
];

fn is_known_top_level(key: &str) -> bool {
    KNOWN_TOP_LEVEL_KEYS.contains(&key)
}

fn tolerant_field<T: DeserializeOwned>(
    obj: &Map<String, Value>,
    key: &str,
    path: &str,
    warnings: &mut Vec<String>,
) -> Option<T> {
    let value = obj.get(key)?;
    if value.is_null() {
        return None;
    }
    match serde_json::from_value::<T>(value.clone()) {
        Ok(parsed) => Some(parsed),
        Err(_) => {
            warnings.push(path.to_owned());
            None
        }
    }
}

fn tolerant_string(
    obj: &Map<String, Value>,
    key: &str,
    path: &str,
    warnings: &mut Vec<String>,
) -> Option<String> {
    let value = obj.get(key)?;
    if value.is_null() {
        return None;
    }
    match value.as_str() {
        Some(text) => Some(text.to_owned()),
        None => {
            warnings.push(path.to_owned());
            None
        }
    }
}

fn tolerant_choice(
    obj: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
    path: &str,
    warnings: &mut Vec<String>,
) -> Option<String> {
    let value = obj.get(key)?;
    if value.is_null() {
        return None;
    }
    match value.as_str() {
        Some(text) if allowed.contains(&text) => Some(text.to_owned()),
        _ => {
            warnings.push(path.to_owned());
            None
        }
    }
}

fn parse_general_section(obj: &Map<String, Value>, warnings: &mut Vec<String>) -> GeneralSettings {
    let mut section = GeneralSettings::default();
    if let Some(value) = tolerant_field::<SendBehavior>(
        obj,
        "send_behavior",
        "general.send_behavior",
        warnings,
    ) {
        section.send_behavior = value;
    }
    if let Some(value) = tolerant_choice(
        obj,
        "default_timeline_mode",
        &["all", "conversation"],
        "general.default_timeline_mode",
        warnings,
    ) {
        section.default_timeline_mode = value;
    }
    if let Some(value) = tolerant_choice(
        obj,
        "sidebar_group_mode",
        &["status", "project", "host"],
        "general.sidebar_group_mode",
        warnings,
    ) {
        section.sidebar_group_mode = value;
    }
    if let Some(value) = tolerant_choice(
        obj,
        "task_board_sort",
        &["recent", "oldest"],
        "general.task_board_sort",
        warnings,
    ) {
        section.task_board_sort = value;
    }
    if let Some(value) =
        tolerant_field::<bool>(obj, "task_board_show_children", "general.task_board_show_children", warnings)
    {
        section.task_board_show_children = value;
    }
    section
}

fn parse_appearance_section(
    obj: &Map<String, Value>,
    warnings: &mut Vec<String>,
) -> AppearanceSettings {
    let mut section = AppearanceSettings::default();
    if let Some(value) = tolerant_field::<bool>(
        obj,
        "auto_expand_reasoning",
        "appearance.auto_expand_reasoning",
        warnings,
    ) {
        section.auto_expand_reasoning = value;
    }
    if let Some(value) = tolerant_field::<ToolCallDetailLevel>(
        obj,
        "tool_call_detail_level",
        "appearance.tool_call_detail_level",
        warnings,
    ) {
        section.tool_call_detail_level = value;
    }
    if let Some(value) = tolerant_choice(
        obj,
        "theme",
        &["default", "light", "ansi", "high-contrast"],
        "appearance.theme",
        warnings,
    ) {
        section.theme = value;
    }
    if let Some(value) = tolerant_string(obj, "syntax_theme", "appearance.syntax_theme", warnings) {
        section.syntax_theme = value;
    }
    if let Some(value) = tolerant_field::<bool>(
        obj,
        "show_hover_hints",
        "appearance.show_hover_hints",
        warnings,
    ) {
        section.show_hover_hints = value;
    }
    section
}

fn parse_editor_section(obj: &Map<String, Value>, warnings: &mut Vec<String>) -> EditorSettings {
    let mut section = EditorSettings::default();
    if let Some(value) = tolerant_string(obj, "external_editor", "editor.external_editor", warnings) {
        section.external_editor = value;
    }
    if let Some(value) =
        tolerant_field::<bool>(obj, "file_default_wrap", "editor.file_default_wrap", warnings)
    {
        section.file_default_wrap = value;
    }
    if let Some(value) = tolerant_choice(
        obj,
        "markdown_default_view",
        &["rendered", "source"],
        "editor.markdown_default_view",
        warnings,
    ) {
        section.markdown_default_view = value;
    }
    if let Some(value) = tolerant_choice(
        obj,
        "diff_compare_mode",
        &["uncommitted", "base", "all"],
        "editor.diff_compare_mode",
        warnings,
    ) {
        section.diff_compare_mode = value;
    }
    if let Some(value) = tolerant_field::<bool>(
        obj,
        "diff_ignore_whitespace",
        "editor.diff_ignore_whitespace",
        warnings,
    ) {
        section.diff_ignore_whitespace = value;
    }
    if let Some(value) = tolerant_field::<bool>(
        obj,
        "diff_default_wrap",
        "editor.diff_default_wrap",
        warnings,
    ) {
        section.diff_default_wrap = value;
    }
    section
}

fn parse_notifications_section(
    obj: &Map<String, Value>,
    warnings: &mut Vec<String>,
) -> NotificationSettings {
    let mut section = NotificationSettings::default();
    if let Some(value) =
        tolerant_field::<bool>(obj, "enabled", "notifications.enabled", warnings)
    {
        section.enabled = value;
    }
    if let Some(value) = tolerant_choice(
        obj,
        "method",
        &["bell", "osc9", "osc777", "both"],
        "notifications.method",
        warnings,
    ) {
        section.method = value;
    }
    if let Some(value) = tolerant_field::<bool>(
        obj,
        "on_permission",
        "notifications.on_permission",
        warnings,
    ) {
        section.on_permission = value;
    }
    if let Some(value) =
        tolerant_field::<bool>(obj, "on_error", "notifications.on_error", warnings)
    {
        section.on_error = value;
    }
    if let Some(value) = tolerant_field::<bool>(
        obj,
        "on_turn_complete",
        "notifications.on_turn_complete",
        warnings,
    ) {
        section.on_turn_complete = value;
    }
    section
}

fn parse_usage_section(obj: &Map<String, Value>, warnings: &mut Vec<String>) -> UsageUserSettings {
    let mut section = UsageUserSettings::default();
    if let Some(value) = tolerant_field::<bool>(
        obj,
        "show_status_badge",
        "usage.show_status_badge",
        warnings,
    ) {
        section.show_status_badge = value;
    }
    if let Some(value) = tolerant_choice(
        obj,
        "display_as",
        &["used", "remaining"],
        "usage.display_as",
        warnings,
    ) {
        section.display_as = value;
    }
    if let Some(value) = tolerant_field::<Vec<crate::usage::UsagePin>>(
        obj,
        "pins",
        "usage.pins",
        warnings,
    ) {
        section.pins = Some(value);
    }
    section
}

fn parse_section<T: Default>(
    map: &Map<String, Value>,
    key: &str,
    warnings: &mut Vec<String>,
    parse: impl FnOnce(&Map<String, Value>, &mut Vec<String>) -> T,
) -> T {
    match map.get(key) {
        None | Some(Value::Null) => T::default(),
        Some(Value::Object(obj)) => parse(obj, warnings),
        Some(_) => {
            warnings.push(key.to_owned());
            T::default()
        }
    }
}

fn parse_user_settings_tolerant(raw: &Value) -> (UserSettings, Vec<String>) {
    let mut warnings = Vec::new();
    let Some(map) = raw.as_object() else {
        warnings.push("settings".to_owned());
        return (UserSettings::default(), warnings);
    };

    let mut settings = UserSettings::default();
    if let Some(version) = map.get("version")
        && !version.is_null()
    {
        match version.as_u64() {
            Some(value) if value > 0 && value <= u32::MAX as u64 => {
                settings.version = value as u32;
            }
            _ => warnings.push("version".to_owned()),
        }
    }
    settings.general = parse_section(map, "general", &mut warnings, parse_general_section);
    settings.appearance =
        parse_section(map, "appearance", &mut warnings, parse_appearance_section);
    settings.editor = parse_section(map, "editor", &mut warnings, parse_editor_section);
    settings.notifications = parse_section(
        map,
        "notifications",
        &mut warnings,
        parse_notifications_section,
    );
    settings.usage = parse_section(map, "usage", &mut warnings, parse_usage_section);

    for (key, value) in map {
        if !is_known_top_level(key) {
            settings.extra.insert(key.clone(), value.clone());
        }
    }
    (settings, warnings)
}

fn migrate_value(mut raw: Value) -> (Value, bool) {
    let mut migrated = false;
    let version = raw.get("version").and_then(Value::as_u64);
    if matches!(version, Some(0))
        && let Some(object) = raw.as_object_mut()
    {
        object.insert("version".to_owned(), Value::from(SETTINGS_SCHEMA_VERSION));
        migrated = true;
    }
    // Future schema migrations chain here in ascending version order.
    (raw, migrated)
}

/// Run schema migrations on a parsed JSON value and then deserialize it
/// tolerantly. Returns `(settings, migrated)`.
pub fn migrate_settings(raw: Value) -> (UserSettings, bool) {
    let (value, migrated) = migrate_value(raw);
    let (settings, _) = parse_user_settings_tolerant(&value);
    (settings, migrated)
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadSettingsResult {
    pub settings: UserSettings,
    pub warning: Option<String>,
}

/// Parse a settings JSON string with per-field fallback and a warning message
/// describing any ignored/corrupt fields.
pub fn parse_settings_str(raw: &str) -> LoadSettingsResult {
    let value = match serde_json::from_str::<Value>(raw) {
        Ok(value) => value,
        Err(error) => {
            return LoadSettingsResult {
                settings: UserSettings::default(),
                warning: Some(format!("settings.json 格式损坏，已使用默认设置：{error}")),
            };
        }
    };
    let (value, _) = migrate_value(value);
    let (settings, warnings) = parse_user_settings_tolerant(&value);
    let warning = if warnings.is_empty() {
        None
    } else {
        Some(format!(
            "部分设置项无效，已回退默认值：{}",
            warnings.join(", ")
        ))
    };
    LoadSettingsResult { settings, warning }
}

/// Load `settings.json`. A missing file returns defaults without a warning;
/// corrupt JSON or invalid single fields fall back to defaults (never crash)
/// and report a warning for the UI.
pub fn load_settings(path: &Path) -> LoadSettingsResult {
    match fs::read_to_string(path) {
        Ok(raw) => parse_settings_str(&raw),
        Err(error) if error.kind() == io::ErrorKind::NotFound => LoadSettingsResult {
            settings: UserSettings::default(),
            warning: None,
        },
        Err(error) => LoadSettingsResult {
            settings: UserSettings::default(),
            warning: Some(format!(
                "无法读取 {}，已使用默认设置：{error}",
                path.display()
            )),
        },
    }
}

/// Default per-user config path: `~/.config/ait-tui/settings.json` (or the
/// platform equivalent reported by `dirs::config_dir()`).
pub fn default_settings_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("ait-tui").join("settings.json"))
}

/// Write `settings` via `tmp + rename` in the same directory so an interrupted
/// save cannot truncate the existing file.
pub fn save_settings_atomic(path: &Path, settings: &UserSettings) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("settings.json");
    let tmp_path = path.with_file_name(format!(
        "{file_name}.tmp.{}.{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    let text = serde_json::to_string_pretty(settings)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let write_result = (|| -> io::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp_path)?;
        file.write_all(text.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_result
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsSectionId {
    // P0 app sections
    General,
    Appearance,
    Editor,
    OnlineService,
    Shortcuts,
    Diagnostics,
    About,
    // P1 reserved sections (hidden from the P0 navigation)
    Notifications,
    HostOverview,
    HostAgents,
    HostMetadata,
    HostWorkspaces,
    HostProviders,
    HostUsage,
}

impl SettingsSectionId {
    pub fn is_host(self) -> bool {
        matches!(
            self,
            Self::HostOverview
                | Self::HostAgents
                | Self::HostMetadata
                | Self::HostWorkspaces
                | Self::HostProviders
                | Self::HostUsage
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "通用",
            Self::Appearance => "外观",
            Self::Editor => "编辑器与查看器",
            Self::OnlineService => "在线服务",
            Self::Shortcuts => "快捷键",
            Self::Diagnostics => "诊断",
            Self::About => "关于",
            Self::Notifications => "通知",
            Self::HostOverview => "概览",
            Self::HostAgents => "智能体",
            Self::HostMetadata => "元数据",
            Self::HostWorkspaces => "工作区",
            Self::HostProviders => "提供方",
            Self::HostUsage => "使用情况",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SettingItemId(pub String);

impl SettingItemId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for SettingItemId {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl From<String> for SettingItemId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl std::fmt::Display for SettingItemId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingControl {
    Switch {
        value: bool,
    },
    /// `options.len() <= 3` supports direct left/right cycling; more options
    /// open the inline selection sub-view on Enter.
    Select {
        value_id: String,
        value_label: String,
        options: Vec<SelectOption>,
    },
    Text {
        value: String,
        placeholder: String,
        preview: Option<String>,
    },
    MultilineText {
        summary: String,
        value: String,
    },
    Action {
        button_label: String,
        destructive: bool,
    },
    ReadOnly {
        value: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingRowSpec {
    pub id: SettingItemId,
    pub section: SettingsSectionId,
    pub group_title: &'static str,
    pub title: String,
    pub description: Option<String>,
    pub keywords: &'static [&'static str],
    pub control: SettingControl,
    pub enabled: bool,
    pub saving: bool,
    pub error: Option<String>,
}

/// Value payload carried by a settings-row change event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingValue {
    Bool(bool),
    Select(String),
    Text(String),
    Action,
}

/// A user-originated change to one declarative settings row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingChange {
    pub item_id: SettingItemId,
    pub section: SettingsSectionId,
    pub value: SettingValue,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_dir() -> PathBuf {
        std::env::temp_dir().join(format!("ait-tui-settings-test-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn defaults_match_confirmed_decisions() {
        let settings = UserSettings::default();
        assert_eq!(settings.version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(settings.general.send_behavior, SendBehavior::Steer);
        assert_eq!(settings.general.default_timeline_mode, "all");
        assert_eq!(settings.general.sidebar_group_mode, "status");
        assert_eq!(settings.general.task_board_sort, "recent");
        assert!(settings.general.task_board_show_children);
        assert!(!settings.appearance.auto_expand_reasoning);
        assert_eq!(
            settings.appearance.tool_call_detail_level,
            ToolCallDetailLevel::Overview
        );
        assert_eq!(settings.appearance.theme, "default");
        assert_eq!(settings.appearance.syntax_theme, "Base16OceanDark");
        assert!(settings.appearance.show_hover_hints);
        assert_eq!(settings.editor.external_editor, "");
        assert!(!settings.editor.file_default_wrap);
        assert_eq!(settings.editor.markdown_default_view, "rendered");
        assert_eq!(settings.editor.diff_compare_mode, "uncommitted");
        assert!(!settings.editor.diff_ignore_whitespace);
        assert!(!settings.editor.diff_default_wrap);
        assert!(!settings.notifications.enabled);
        assert_eq!(settings.notifications.method, "bell");
        assert!(settings.notifications.on_permission);
        assert!(settings.notifications.on_error);
        assert!(!settings.notifications.on_turn_complete);
        assert!(settings.usage.show_status_badge);
        assert_eq!(settings.usage.display_as, "used");
        assert_eq!(settings.usage.pins, None);
        assert!(settings.extra.is_empty());
    }

    #[test]
    fn serialization_uses_snake_case_and_roundtrips() {
        let mut settings = UserSettings::default();
        settings.general.send_behavior = SendBehavior::Interrupt;
        settings.appearance.tool_call_detail_level = ToolCallDetailLevel::Detailed;
        settings.usage.pins = Some(vec![crate::usage::UsagePin {
            provider_id: "claude".to_owned(),
            window_id: "5h".to_owned(),
        }]);
        let value = serde_json::to_value(&settings).unwrap();
        assert_eq!(value["version"], 1);
        assert_eq!(value["general"]["send_behavior"], "interrupt");
        assert_eq!(value["appearance"]["tool_call_detail_level"], "detailed");
        assert_eq!(value["usage"]["pins"][0]["provider_id"], "claude");
        assert_eq!(value["usage"]["pins"][0]["window_id"], "5h");
        assert!(!value.to_string().contains("token"));
        let restored: UserSettings = serde_json::from_value(value).unwrap();
        assert_eq!(restored, settings);
        assert_eq!(SendBehavior::Steer.as_str(), "steer");
        assert_eq!(ToolCallDetailLevel::Overview.as_str(), "overview");
    }

    #[test]
    fn missing_file_returns_defaults_without_warning() {
        let path = temp_dir().join("missing.json");
        let loaded = load_settings(&path);
        assert_eq!(loaded.settings, UserSettings::default());
        assert!(loaded.warning.is_none());
        assert!(!path.exists());
    }

    #[test]
    fn corrupt_json_falls_back_to_defaults_with_warning() {
        let loaded = parse_settings_str("{ not json");
        assert_eq!(loaded.settings, UserSettings::default());
        assert!(loaded.warning.as_deref().is_some_and(|w| w.contains("格式损坏")));
    }

    #[test]
    fn invalid_single_field_falls_back_without_dropping_valid_fields() {
        let raw = json!({
            "version": 1,
            "general": {
                "send_behavior": "queue",
                "task_board_show_children": "not-a-bool",
                "default_timeline_mode": "unknown-mode"
            },
            "appearance": {
                "auto_expand_reasoning": true,
                "theme": "not-a-theme",
                "syntax_theme": 42
            },
            "editor": {
                "external_editor": "nvim -u NONE",
                "file_default_wrap": true
            },
            "usage": {
                "display_as": "remaining",
                "show_status_badge": false,
                "pins": []
            }
        });
        let loaded = parse_settings_str(&raw.to_string());
        assert!(loaded.warning.as_deref().is_some_and(|w| w.contains("general.task_board_show_children")));
        assert_eq!(loaded.settings.general.send_behavior, SendBehavior::Queue);
        assert!(loaded.settings.general.task_board_show_children);
        assert_eq!(loaded.settings.general.default_timeline_mode, "all");
        assert!(loaded.settings.appearance.auto_expand_reasoning);
        assert_eq!(loaded.settings.appearance.theme, "default");
        assert_eq!(loaded.settings.appearance.syntax_theme, "Base16OceanDark");
        assert_eq!(loaded.settings.editor.external_editor, "nvim -u NONE");
        assert!(loaded.settings.editor.file_default_wrap);
        assert_eq!(loaded.settings.usage.display_as, "remaining");
        assert!(!loaded.settings.usage.show_status_badge);
        assert_eq!(loaded.settings.usage.pins, Some(Vec::new()));
    }

    #[test]
    fn unknown_extra_fields_survive_roundtrip() {
        let raw = json!({
            "version": 1,
            "future_feature": { "enabled": true, "nested": [1, 2, 3] },
            "general": { "send_behavior": "steer" }
        });
        let loaded = parse_settings_str(&raw.to_string());
        assert!(loaded.warning.is_none());
        assert_eq!(
            loaded.settings.extra.get("future_feature"),
            Some(&json!({ "enabled": true, "nested": [1, 2, 3] }))
        );

        let dir = temp_dir();
        let path = dir.join("settings.json");
        save_settings_atomic(&path, &loaded.settings).unwrap();
        let saved: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["future_feature"]["nested"], json!([1, 2, 3]));
        let reloaded = load_settings(&path);
        assert_eq!(reloaded.settings, loaded.settings);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_creates_parent_roundtrips_and_leaves_no_tmp_files() {
        let dir = temp_dir();
        let path = dir.join("nested").join("settings.json");
        let mut settings = UserSettings::default();
        settings.general.send_behavior = SendBehavior::Queue;
        settings.editor.external_editor = "vim".to_owned();

        save_settings_atomic(&path, &settings).unwrap();
        assert_eq!(load_settings(&path).settings, settings);

        // Overwrite through a fresh tmp file and ensure no temp residue remains.
        settings.general.send_behavior = SendBehavior::Interrupt;
        save_settings_atomic(&path, &settings).unwrap();
        assert_eq!(load_settings(&path).settings, settings);
        let names: Vec<String> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["settings.json".to_owned()]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "settings.json should be 0600");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migration_hook_handles_version_zero_and_preserves_forward_version() {
        let (settings, migrated) = migrate_settings(json!({ "version": 0, "general": { "send_behavior": "queue" } }));
        assert!(migrated);
        assert_eq!(settings.version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(settings.general.send_behavior, SendBehavior::Queue);

        let (settings, migrated) = migrate_settings(json!({ "version": 1 }));
        assert!(!migrated);
        assert_eq!(settings.version, 1);

        let (settings, migrated) = migrate_settings(json!({ "version": 9, "future": true }));
        assert!(!migrated);
        assert_eq!(settings.version, 9);
        assert_eq!(settings.extra.get("future"), Some(&Value::Bool(true)));
    }

    #[test]
    fn default_path_points_to_ait_tui_settings_json() {
        if let Some(path) = default_settings_path() {
            assert!(path.ends_with("ait-tui/settings.json"));
        }
    }

    #[test]
    fn declarative_contract_types_are_constructible() {
        let row = SettingRowSpec {
            id: SettingItemId::from("general.send_behavior"),
            section: SettingsSectionId::General,
            group_title: "发送与输入",
            title: "默认发送行为".to_owned(),
            description: Some("Agent 运行时按 Enter 的行为".to_owned()),
            keywords: &["send", "behavior", "发送"],
            control: SettingControl::Select {
                value_id: "steer".to_owned(),
                value_label: "引导 (steer)".to_owned(),
                options: vec![SelectOption {
                    id: "steer".to_owned(),
                    label: "引导 (steer)".to_owned(),
                }],
            },
            enabled: true,
            saving: false,
            error: None,
        };
        assert_eq!(row.id.as_str(), "general.send_behavior");
        assert!(!SettingsSectionId::General.is_host());
        assert!(SettingsSectionId::HostOverview.is_host());
        let change = SettingChange {
            item_id: row.id.clone(),
            section: row.section,
            value: SettingValue::Bool(true),
        };
        assert_eq!(change.value, SettingValue::Bool(true));
    }
}
