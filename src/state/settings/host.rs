//! P1 host-level settings: per-host daemon configuration, status, reload,
//! diagnostics, restart and realtime `status.daemon_config_changed` sync.
//!
//! All RPCs are routed to the selected host (`selected_host_id`) and gated by
//! its negotiated capabilities. Mutations are minimal patches with optimistic
//! updates, per-row saving state and rollback on failure. Realtime events only
//! update the cached persisted baseline; in-progress editor drafts live in the
//! modal sub-view and are never overwritten.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::client::LOCAL_HOST_ID;
use crate::settings::{
    SettingChange, SettingControl, SettingItemId, SettingRowSpec, SettingValue, SettingsSectionId,
};
use crate::state::{
    Action, AppState, HostInfo, Modal, PendingRequest, RequestKind, SettingsModal, SettingsSubView,
    effective_host_id,
};

pub const DAEMON_CONFIG_GET: &str = "daemon.config.get.request";
pub const DAEMON_CONFIG_SET: &str = "daemon.config.set.request";
pub const DAEMON_CONFIG_RELOAD: &str = "daemon.config.reload.request";
pub const DAEMON_GET_STATUS: &str = "daemon.get_status.request";
pub const DIAGNOSTICS_REQUEST: &str = "diagnostics.request";
pub const SERVER_RESTART: &str = "server.restart.request";
pub const SESSION_EVENTS_SUBSCRIBE: &str = "session.events.set_subscription.request";
pub const SERVER_STATUS_SUBSCRIBE: &str = "server.status.subscribe";
pub const DAEMON_CONFIG_CHANGED_EVENT: &str = "status.daemon_config_changed";

pub const ID_OVERVIEW_OFFLINE: &str = "host.overview.offline";
pub const ID_OVERVIEW_IDENTITY: &str = "host.overview.identity";
pub const ID_OVERVIEW_STATUS: &str = "host.overview.status";
pub const ID_OVERVIEW_STATUS_LOADING: &str = "host.overview.status_loading";
pub const ID_OVERVIEW_STATUS_ERROR: &str = "host.overview.status_error";
pub const ID_OVERVIEW_RELOAD: &str = "host.overview.reload";
pub const ID_OVERVIEW_RESTART: &str = "host.overview.restart";
pub const ID_OVERVIEW_RELOAD_APPLIED: &str = "host.overview.reload.applied";
pub const ID_OVERVIEW_RELOAD_RESTART: &str = "host.overview.reload.restart";
pub const ID_OVERVIEW_RELOAD_OVERRIDE: &str = "host.overview.reload.override";
pub const ID_OVERVIEW_CONFIG_LOADING: &str = "host.overview.config_loading";
pub const ID_AGENTS_INJECT_TOOLS: &str = "host.agents.inject_tools";
pub const ID_AGENTS_ACCEPT_PEERS: &str = "host.agents.accept_peers";
pub const ID_AGENTS_BACKGROUND_NOTIFICATIONS: &str = "host.agents.background_notifications";
pub const ID_AGENTS_PROMPT_SUGGESTIONS: &str = "host.agents.prompt_suggestions";
pub const ID_AGENTS_SYSTEM_PROMPT: &str = "host.agents.system_prompt";
pub const ID_WORKSPACES_AUTO_ARCHIVE: &str = "host.workspaces.auto_archive";
pub const ID_WORKSPACES_WORKTREE_SUBCOMMAND: &str = "host.workspaces.worktree_subcommand";
pub const ID_DIAGNOSTICS_TARGET: &str = "diagnostics.host.target";
pub const ID_DIAGNOSTICS_RUN: &str = "diagnostics.host_run";
pub const ID_DIAGNOSTICS_COPY: &str = "diagnostics.host_copy";
pub const ID_DIAGNOSTICS_EXPORT: &str = "diagnostics.host_export";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProviderAvailability {
    pub provider: String,
    pub available: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DaemonStatus {
    pub server_id: Option<String>,
    pub version: Option<String>,
    pub pid: Option<u64>,
    pub node_path: Option<String>,
    pub started_at: Option<String>,
    pub listen: Option<String>,
    pub providers: Vec<ProviderAvailability>,
}

impl DaemonStatus {
    fn from_value(value: &Value) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        let providers = value
            .get("providers")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let provider = item.get("provider").and_then(Value::as_str)?;
                        Some(ProviderAvailability {
                            provider: provider.to_owned(),
                            available: item
                                .get("available")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                            error: item
                                .get("error")
                                .and_then(Value::as_str)
                                .filter(|value| !value.trim().is_empty())
                                .map(str::to_owned),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            server_id: value
                .get("serverId")
                .or_else(|| value.get("server_id"))
                .and_then(Value::as_str)
                .map(str::to_owned),
            version: value
                .get("version")
                .and_then(Value::as_str)
                .map(str::to_owned),
            pid: value.get("pid").and_then(Value::as_u64),
            node_path: value
                .get("nodePath")
                .or_else(|| value.get("node_path"))
                .and_then(Value::as_str)
                .map(str::to_owned),
            started_at: value
                .get("startedAt")
                .or_else(|| value.get("started_at"))
                .and_then(Value::as_str)
                .map(str::to_owned),
            listen: value
                .get("listen")
                .and_then(Value::as_str)
                .map(str::to_owned),
            providers,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReloadResult {
    pub applied_paths: Vec<String>,
    pub restart_required_paths: Vec<String>,
    pub override_controlled_paths: Vec<String>,
}

impl ReloadResult {
    fn from_value(value: &Value) -> Self {
        Self {
            applied_paths: string_array(value.get("appliedPaths")),
            restart_required_paths: string_array(value.get("restartRequiredPaths")),
            override_controlled_paths: string_array(value.get("overrideControlledPaths")),
        }
    }
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Parsed snapshot of the daemon `config.json` fields the TUI currently models.
/// `raw` is retained verbatim for forward-compatible fields and diagnostics.
#[derive(Debug, Clone, PartialEq)]
pub struct DaemonConfigSnapshot {
    pub raw: Value,
    pub mcp_inject_into_agents: Option<bool>,
    pub mcp_accept_peers: Option<bool>,
    pub background_agent_notifications: Option<bool>,
    pub prompt_suggestions: Option<bool>,
    pub append_system_prompt: Option<String>,
    pub auto_archive_after_merge: Option<bool>,
    pub git_worktree_subcommand: Option<String>,
}

impl Default for DaemonConfigSnapshot {
    fn default() -> Self {
        Self::from_raw(json!({}))
    }
}

impl DaemonConfigSnapshot {
    pub fn from_raw(raw: Value) -> Self {
        let mcp = raw.get("mcp");
        Self {
            mcp_inject_into_agents: mcp
                .and_then(|mcp| mcp.get("injectIntoAgents"))
                .and_then(Value::as_bool),
            mcp_accept_peers: mcp
                .and_then(|mcp| mcp.get("acceptPeers"))
                .and_then(Value::as_bool),
            background_agent_notifications: raw
                .get("backgroundAgentNotifications")
                .and_then(Value::as_bool),
            prompt_suggestions: raw.get("promptSuggestions").and_then(Value::as_bool),
            append_system_prompt: raw
                .get("appendSystemPrompt")
                .and_then(Value::as_str)
                .map(str::to_owned),
            auto_archive_after_merge: raw.get("autoArchiveAfterMerge").and_then(Value::as_bool),
            git_worktree_subcommand: raw
                .get("gitWorktreeSubcommand")
                .and_then(Value::as_str)
                .map(str::to_owned),
            raw,
        }
    }

    pub fn raw(&self) -> &Value {
        &self.raw
    }
}

#[derive(Debug, Clone, Default)]
pub struct HostConfigCache {
    pub connected: bool,
    pub subscribed: bool,
    pub config: Option<DaemonConfigSnapshot>,
    pub loading: bool,
    pub refreshing: bool,
    pub load_error: Option<String>,
    pub refresh_error: Option<String>,
    pub status: Option<DaemonStatus>,
    pub status_loading: bool,
    pub status_error: Option<String>,
    pub reload_result: Option<ReloadResult>,
    pub reload_inflight: bool,
    pub reload_error: Option<String>,
    pub restart_inflight: bool,
    pub restart_error: Option<String>,
    pub diagnostics: Option<String>,
    pub diagnostics_loading: bool,
    pub diagnostics_error: Option<String>,
    pub saving: HashSet<String>,
    pub row_errors: HashMap<String, String>,
    pub failed_changes: HashMap<String, SettingValue>,
}

#[derive(Debug, Clone)]
struct PendingHostPatch {
    host_id: String,
    item_id: String,
    patch: Value,
    previous_raw: Value,
    desired: SettingValue,
    section: SettingsSectionId,
}

#[derive(Debug, Clone, Default)]
pub struct HostSettingsState {
    pub selected_host_id: Option<String>,
    pub hosts: HashMap<String, HostConfigCache>,
    pending_patches: HashMap<u64, PendingHostPatch>,
    next_patch_seq: u64,
}

impl HostSettingsState {
    pub fn cache(&self, host_id: &str) -> Option<&HostConfigCache> {
        self.hosts.get(effective_host_id(host_id))
    }

    pub fn cache_mut(&mut self, host_id: &str) -> &mut HostConfigCache {
        self.hosts
            .entry(effective_host_id(host_id).to_owned())
            .or_default()
    }
}

pub fn is_host_config_method(method: &str) -> bool {
    matches!(
        method,
        DAEMON_CONFIG_GET
            | DAEMON_CONFIG_SET
            | DAEMON_CONFIG_RELOAD
            | DAEMON_GET_STATUS
            | DIAGNOSTICS_REQUEST
            | SERVER_RESTART
            | SESSION_EVENTS_SUBSCRIBE
    )
}

fn host_infos(state: &AppState) -> Vec<HostInfo> {
    let mut hosts = state.hosts.clone();
    if hosts.is_empty() {
        hosts.push(HostInfo {
            id: LOCAL_HOST_ID.to_owned(),
            label: "Local".to_owned(),
            server_id: state.local_server_id.clone(),
            version: None,
        });
    }
    hosts
}

/// Selected host for Settings: explicit picker selection, else the host of the
/// current Workspace, else the local daemon.
pub fn selected_host_id(state: &AppState) -> String {
    let hosts = host_infos(state);
    if let Some(selected) = state.host_settings.selected_host_id.as_deref()
        && hosts.iter().any(|host| host.id == selected)
    {
        return selected.to_owned();
    }
    if let Some(workspace_id) = state.selected_workspace.as_deref() {
        let workspace_host = state.host_for_workspace(workspace_id);
        if hosts.iter().any(|host| host.id == workspace_host) {
            return workspace_host;
        }
    }
    hosts
        .first()
        .map(|host| host.id.clone())
        .unwrap_or_else(|| LOCAL_HOST_ID.to_owned())
}

fn host_info(state: &AppState, host_id: &str) -> Option<HostInfo> {
    let id = effective_host_id(host_id);
    host_infos(state).into_iter().find(|host| host.id == id)
}

pub(crate) fn host_label(state: &AppState, host_id: &str) -> String {
    host_info(state, host_id)
        .map(|host| host.label)
        .unwrap_or_else(|| effective_host_id(host_id).to_owned())
}

fn host_version(state: &AppState, host: &HostInfo) -> Option<String> {
    if let Some(version) = host
        .version
        .as_deref()
        .map(str::trim)
        .filter(|version| !version.is_empty())
    {
        return Some(version.to_owned());
    }
    if host.id == LOCAL_HOST_ID
        && let crate::state::ConnectionStatus::Connected { version } = &state.connection
        && !version.trim().is_empty()
    {
        return Some(version.clone());
    }
    None
}

pub(crate) fn connection_kind_label(host_id: &str) -> &'static str {
    if effective_host_id(host_id) == LOCAL_HOST_ID {
        "本机直连"
    } else {
        "Hub 中继"
    }
}

pub(crate) fn host_connected(state: &AppState, host_id: &str) -> bool {
    let id = effective_host_id(host_id);
    if id == LOCAL_HOST_ID {
        return state.connection.is_connected();
    }
    if state.is_local_duplicate_host(id) {
        return false;
    }
    let known = state.hosts.iter().any(|host| host.id == id);
    let cache_connected = state
        .host_settings
        .hosts
        .get(id)
        .is_some_and(|cache| cache.connected);
    known && (cache_connected || state.host_registry.get(id).is_some())
}

pub(crate) fn connection_status_label(state: &AppState, host_id: &str) -> &'static str {
    let id = effective_host_id(host_id);
    if id == LOCAL_HOST_ID {
        return match state.connection {
            crate::state::ConnectionStatus::Connected { .. } => "已连接",
            crate::state::ConnectionStatus::Connecting => "连接中",
            crate::state::ConnectionStatus::Disconnected { .. } => "已断开",
        };
    }
    if host_connected(state, id) {
        "已连接"
    } else {
        "离线"
    }
}

/// Label rendered on the HostPicker line in the Settings navigation.
pub fn host_picker_label(state: &AppState) -> String {
    let host_id = selected_host_id(state);
    let hosts = host_infos(state);
    let Some(host) = hosts.iter().find(|host| host.id == host_id) else {
        return "Local".to_owned();
    };
    let version = host_version(state, host).or_else(|| {
        state
            .host_settings
            .hosts
            .get(&host_id)
            .and_then(|cache| cache.status.as_ref())
            .and_then(|status| status.version.clone())
    });
    match version {
        Some(version) if !version.trim().is_empty() => {
            format!("{} (v{})", host.label, version.trim())
        }
        _ => host.label.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_row(
    id: &str,
    section: SettingsSectionId,
    group_title: &'static str,
    title: impl Into<String>,
    description: Option<String>,
    keywords: &'static [&'static str],
    control: SettingControl,
    enabled: bool,
    saving: bool,
    error: Option<String>,
) -> SettingRowSpec {
    SettingRowSpec {
        id: SettingItemId::new(id),
        section,
        group_title,
        title: title.into(),
        description,
        keywords,
        control,
        enabled,
        saving,
        error,
    }
}

pub(crate) fn with_cap_note(description: Option<String>, can_set: bool) -> Option<String> {
    if can_set {
        return description;
    }
    let note = "当前主机 daemon 不支持修改配置，请升级 aitd";
    Some(match description {
        Some(text) if !text.trim().is_empty() => format!("{text}（{note}）"),
        _ => note.to_owned(),
    })
}

pub(crate) fn unsupported_row(
    id: &str,
    section: SettingsSectionId,
    capability: &str,
    group_title: &'static str,
) -> SettingRowSpec {
    make_row(
        id,
        section,
        group_title,
        "主机配置不可用",
        Some(format!(
            "当前主机 daemon 不支持此能力（{capability}），请升级 aitd"
        )),
        &["host", "升级", "daemon", "unsupported"],
        SettingControl::ReadOnly {
            value: format!("当前主机 daemon 不支持此能力，请升级 aitd（{capability}）"),
        },
        false,
        false,
        None,
    )
}

pub(crate) fn offline_row(
    id: &str,
    section: SettingsSectionId,
    host_label: &str,
    group_title: &'static str,
) -> SettingRowSpec {
    make_row(
        id,
        section,
        group_title,
        "主机离线",
        Some("连接恢复后可管理该主机设置。".to_owned()),
        &["host", "offline", "主机", "离线"],
        SettingControl::ReadOnly {
            value: format!("主机 {host_label} 当前离线，连接恢复后可管理该主机设置"),
        },
        false,
        false,
        None,
    )
}

pub(crate) fn load_error_row(
    id: &str,
    section: SettingsSectionId,
    group_title: &'static str,
    error: String,
) -> SettingRowSpec {
    make_row(
        id,
        section,
        group_title,
        "加载主机配置失败",
        Some("按 r 重试。".to_owned()),
        &["host", "error", "加载", "失败", "重试"],
        SettingControl::ReadOnly {
            value: error.clone(),
        },
        false,
        false,
        Some(error),
    )
}

pub(crate) fn refresh_error_row(
    section: SettingsSectionId,
    group_title: &'static str,
    error: String,
) -> SettingRowSpec {
    make_row(
        &format!("{}.refresh_error", section_id_prefix(section)),
        section,
        group_title,
        "刷新主机配置失败",
        Some("已保留上次配置缓存，按 r 重试刷新。".to_owned()),
        &["host", "error", "refresh", "刷新", "失败", "重试"],
        SettingControl::ReadOnly {
            value: error.clone(),
        },
        false,
        false,
        Some(error),
    )
}

fn ensure_placeholder_cache_mut<'a>(
    state: &'a mut AppState,
    host_id: &str,
) -> &'a mut HostConfigCache {
    state.host_settings.cache_mut(host_id)
}

pub(crate) fn request_config_get_action(state: &mut AppState, host_id: &str) -> Option<Action> {
    let host_id = effective_host_id(host_id).to_owned();
    if !host_connected(state, &host_id)
        || !state.supports_method_for_host(&host_id, DAEMON_CONFIG_GET)
    {
        return None;
    }
    {
        let cache = ensure_placeholder_cache_mut(state, &host_id);
        if cache.config.is_some() {
            if cache.refreshing {
                return None;
            }
            cache.refreshing = true;
            cache.load_error = None;
            cache.refresh_error = None;
        } else {
            if cache.loading {
                return None;
            }
            cache.loading = true;
            cache.load_error = None;
        }
    }
    Some(state.issue_host_rpc(
        &host_id,
        DAEMON_CONFIG_GET,
        json!({}),
        RequestKind::HostConfigGet,
    ))
}

fn request_status_get_action(state: &mut AppState, host_id: &str) -> Option<Action> {
    let host_id = effective_host_id(host_id).to_owned();
    if !host_connected(state, &host_id)
        || !state.supports_method_for_host(&host_id, DAEMON_GET_STATUS)
    {
        return None;
    }
    {
        let cache = ensure_placeholder_cache_mut(state, &host_id);
        if cache.status_loading {
            return None;
        }
        cache.status_loading = true;
        cache.status_error = None;
    }
    Some(state.issue_host_rpc(
        &host_id,
        DAEMON_GET_STATUS,
        json!({}),
        RequestKind::HostStatusGet,
    ))
}

fn request_reload_action(state: &mut AppState, host_id: &str) -> Option<Action> {
    let host_id = effective_host_id(host_id).to_owned();
    if !host_connected(state, &host_id)
        || !state.supports_method_for_host(&host_id, DAEMON_CONFIG_RELOAD)
    {
        return None;
    }
    {
        let cache = ensure_placeholder_cache_mut(state, &host_id);
        if cache.reload_inflight {
            return None;
        }
        cache.reload_inflight = true;
        cache.reload_error = None;
    }
    Some(state.issue_host_rpc(
        &host_id,
        DAEMON_CONFIG_RELOAD,
        json!({}),
        RequestKind::HostConfigReload,
    ))
}

fn request_diagnostics_action(state: &mut AppState, host_id: &str) -> Option<Action> {
    let host_id = effective_host_id(host_id).to_owned();
    if !host_connected(state, &host_id)
        || !state.supports_method_for_host(&host_id, DIAGNOSTICS_REQUEST)
    {
        return None;
    }
    {
        let cache = ensure_placeholder_cache_mut(state, &host_id);
        if cache.diagnostics_loading {
            return None;
        }
        cache.diagnostics_loading = true;
        cache.diagnostics_error = None;
    }
    Some(state.issue_host_rpc(
        &host_id,
        DIAGNOSTICS_REQUEST,
        json!({}),
        RequestKind::HostDiagnostics,
    ))
}

fn extract_config(value: &Value) -> Option<Value> {
    if let Some(config) = value.get("config") {
        return config.is_object().then(|| config.clone());
    }
    value.is_object().then(|| value.clone())
}

fn merge_patch_object(current: Option<&Value>, patch: &Value) -> Value {
    let mut next = current.cloned().unwrap_or_else(|| json!({}));
    if !next.is_object() {
        next = json!({});
    }
    if let (Some(target), Some(patch_object)) = (next.as_object_mut(), patch.as_object()) {
        for (key, value) in patch_object {
            if let (Some(nested), Some(entry_object)) = (
                value.as_object(),
                target.get_mut(key).and_then(Value::as_object_mut),
            ) {
                for (nested_key, nested_value) in nested {
                    entry_object.insert(nested_key.clone(), nested_value.clone());
                }
            } else {
                target.insert(key.clone(), value.clone());
            }
        }
    }
    next
}

fn rollback_patch(current: &Value, previous: &Value, patch: &Value) -> Value {
    let mut next = current.clone();
    if !next.is_object() {
        next = json!({});
    }
    let (Some(target), Some(previous_object), Some(patch_object)) = (
        next.as_object_mut(),
        previous.as_object(),
        patch.as_object(),
    ) else {
        return next;
    };
    for (key, patch_value) in patch_object {
        if let (Some(previous_field), Some(nested)) =
            (previous_object.get(key), patch_value.as_object())
        {
            if let Some(current_object) = target.get_mut(key).and_then(Value::as_object_mut) {
                for nested_key in nested.keys() {
                    match previous_field.get(nested_key) {
                        Some(value) => {
                            current_object.insert(nested_key.clone(), value.clone());
                        }
                        None => {
                            current_object.remove(nested_key);
                        }
                    }
                }
            } else {
                target.insert(key.clone(), previous_field.clone());
            }
        } else {
            match previous_object.get(key) {
                Some(value) => {
                    target.insert(key.clone(), value.clone());
                }
                None => {
                    target.remove(key);
                }
            }
        }
    }
    next
}

fn pending_patches_for_host<'a>(state: &'a AppState, host_id: &str) -> Vec<&'a PendingHostPatch> {
    state
        .host_settings
        .pending_patches
        .values()
        .filter(|pending| pending.host_id == host_id)
        .collect()
}

fn apply_pending_overlay(state: &AppState, host_id: &str, base: Value) -> Value {
    let mut raw = base;
    let mut patches: Vec<&PendingHostPatch> = pending_patches_for_host(state, host_id);
    // HashMap order is arbitrary; patches against distinct fields commute. Tie
    // order by the request sequence via the key would be nicer, so sort by
    // the pending patch identity to keep repeated builds deterministic.
    patches.sort_by(|left, right| left.item_id.cmp(&right.item_id));
    for pending in patches {
        raw = merge_patch_object(Some(&raw), &pending.patch);
    }
    raw
}

fn env_value(key: &str) -> String {
    match std::env::var(key) {
        Ok(value) if !value.is_empty() => value,
        _ => "未设置".to_owned(),
    }
}

fn compose_diagnostics_report(state: &AppState, host_id: &str, daemon_report: &str) -> String {
    let label = host_label(state, host_id);
    let settings_path = state
        .settings_path
        .clone()
        .or_else(crate::settings::default_settings_path)
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "无法确定".to_owned());
    let capabilities = state.host_registry.capabilities(host_id).len();
    format!(
        "Ait 应用诊断\n============\n客户端: ait-tui v{}\n配置文件: {}\n连接 URL: {}\n目标主机: {} ({}) · {}\n环境: TERM={} · TMUX={} · COLORTERM={} · NO_COLOR={}\n协商能力: {} 项（客户端声明 {} 项）\n\nHost diagnostics ({})\n========================\n{}",
        env!("CARGO_PKG_VERSION"),
        settings_path,
        state.url,
        label,
        host_id,
        connection_status_label(state, host_id),
        env_value("TERM"),
        env_value("TMUX"),
        env_value("COLORTERM"),
        env_value("NO_COLOR"),
        capabilities,
        crate::client::protocol::CAPABILITIES.len(),
        label,
        daemon_report,
    )
}

fn report_title(host_label: &str) -> String {
    format!("诊断报告 · {host_label}")
}

fn update_report_view(
    state: &mut AppState,
    host_id: &str,
    body: Option<String>,
    loading: bool,
    error: Option<String>,
) {
    let label = host_label(state, host_id);
    let expected = report_title(&label);
    let Some(Modal::Settings(modal)) = &mut state.modal else {
        return;
    };
    if modal.section != SettingsSectionId::Diagnostics {
        return;
    }
    if let SettingsSubView::ReportView {
        title,
        body: report_body,
        loading: report_loading,
        error: report_error,
        ..
    } = &mut modal.subview
        && title == &expected
    {
        if let Some(body) = body {
            *report_body = body;
        }
        *report_loading = loading;
        *report_error = error;
    }
}

/// Update the modal's host loading/error card from the selected host cache.
pub fn sync_modal_state(state: &mut AppState) {
    let section = match &state.modal {
        Some(Modal::Settings(modal)) => modal.section,
        _ => return,
    };
    if matches!(
        section,
        SettingsSectionId::HostMetadata
            | SettingsSectionId::HostProviders
            | SettingsSectionId::HostUsage
    ) {
        crate::state::settings::providers::sync_modal_state(state);
        return;
    }
    let is_host_section = section.is_host();
    if !is_host_section {
        return;
    }
    let host_id = selected_host_id(state);
    let connected = host_connected(state, &host_id);
    let cache = state
        .host_settings
        .hosts
        .get(&host_id)
        .cloned()
        .unwrap_or_default();
    let Some(Modal::Settings(modal)) = state.modal.as_mut() else {
        return;
    };
    if !connected {
        modal.loading = false;
        modal.refreshing = false;
        modal.load_error = None;
        return;
    }
    if cache.config.is_none() {
        modal.loading = cache.loading;
        modal.refreshing = false;
        modal.load_error = if cache.loading {
            None
        } else {
            cache.load_error.clone()
        };
    } else {
        modal.loading = false;
        modal.refreshing = cache.refreshing;
        modal.load_error = None;
    }
}

// ---------------------------------------------------------------------------
// Connection lifecycle / realtime subscription
// ---------------------------------------------------------------------------

pub fn on_host_connected(state: &mut AppState, host_id: &str) -> Vec<Action> {
    let host_id = effective_host_id(host_id).to_owned();
    {
        let cache = ensure_placeholder_cache_mut(state, &host_id);
        cache.connected = true;
        cache.subscribed = false;
        cache.loading = false;
        cache.refreshing = false;
        cache.status_loading = false;
        cache.reload_inflight = false;
        cache.restart_inflight = false;
        cache.diagnostics_loading = false;
        cache.saving.clear();
    }
    crate::state::settings::providers::on_host_connected(state, &host_id);
    let mut actions = Vec::new();
    if state.supports_method_for_host(&host_id, SERVER_STATUS_SUBSCRIBE) {
        actions.push(state.issue_host_rpc(
            &host_id,
            SERVER_STATUS_SUBSCRIBE,
            json!({}),
            RequestKind::HostEventsSubscribe,
        ));
    }
    if state.supports_method_for_host(&host_id, SESSION_EVENTS_SUBSCRIBE)
        && state.supports_method_for_host(&host_id, DAEMON_CONFIG_GET)
    {
        ensure_placeholder_cache_mut(state, &host_id).subscribed = true;
        actions.push(state.issue_host_rpc(
            &host_id,
            SESSION_EVENTS_SUBSCRIBE,
            json!({ "events": [DAEMON_CONFIG_CHANGED_EVENT] }),
            RequestKind::HostEventsSubscribe,
        ));
    }
    if matches!(
        &state.modal,
        Some(Modal::Settings(modal)) if modal.section.is_host()
    ) && selected_host_id(state) == host_id
    {
        actions.extend(ensure_section_loaded(state));
    }
    actions
}

pub fn on_host_disconnected(state: &mut AppState, host_id: &str) {
    let host_id = effective_host_id(host_id);
    if let Some(cache) = state.host_settings.hosts.get_mut(host_id) {
        cache.connected = false;
        cache.subscribed = false;
        cache.loading = false;
        cache.refreshing = false;
        cache.status_loading = false;
        cache.reload_inflight = false;
        cache.restart_inflight = false;
        cache.diagnostics_loading = false;
        cache.saving.clear();
    }
    state
        .host_settings
        .pending_patches
        .retain(|_, pending| pending.host_id != host_id);
    crate::state::settings::providers::on_host_disconnected(state, host_id);
    sync_modal_state(state);
}

/// Realtime `status.daemon_config_changed`: update cached persisted baseline
/// only; editor drafts in the active sub-view are intentionally untouched.
pub fn handle_config_changed_event(
    state: &mut AppState,
    host_id: &str,
    params: &Value,
) -> Vec<Action> {
    let host_id = effective_host_id(host_id).to_owned();
    if state.is_local_duplicate_host(&host_id) {
        return Vec::new();
    }
    let Some(config) = params
        .get("config")
        .filter(|value| value.is_object())
        .cloned()
    else {
        return Vec::new();
    };
    let raw = apply_pending_overlay(state, &host_id, config);
    {
        let cache = ensure_placeholder_cache_mut(state, &host_id);
        cache.config = Some(DaemonConfigSnapshot::from_raw(raw));
        cache.loading = false;
        cache.refreshing = false;
        cache.load_error = None;
        cache.refresh_error = None;
        cache.row_errors.clear();
        cache.failed_changes.clear();
    }
    sync_modal_state(state);
    Vec::new()
}

// ---------------------------------------------------------------------------
// RPC result / error handling
// ---------------------------------------------------------------------------

pub fn handle_rpc_result(
    state: &mut AppState,
    method: &str,
    result: &Value,
    host_id: &str,
    context: Option<&PendingRequest>,
) -> Vec<Action> {
    let host_id = effective_host_id(host_id).to_owned();
    match method {
        DAEMON_CONFIG_GET => {
            if let Some(config) = extract_config(result) {
                let raw = apply_pending_overlay(state, &host_id, config);
                let cache = ensure_placeholder_cache_mut(state, &host_id);
                cache.config = Some(DaemonConfigSnapshot::from_raw(raw));
                cache.loading = false;
                cache.refreshing = false;
                cache.load_error = None;
                cache.refresh_error = None;
                cache.row_errors.clear();
                cache.failed_changes.clear();
            } else {
                let cache = ensure_placeholder_cache_mut(state, &host_id);
                cache.loading = false;
                cache.refreshing = false;
                let message = "主机配置响应格式无效（缺少 config）".to_owned();
                if cache.config.is_none() {
                    cache.load_error = Some(message);
                } else {
                    cache.refresh_error = Some(message);
                }
            }
            sync_modal_state(state);
        }
        DAEMON_CONFIG_SET => {
            let seq = context.and_then(|pending| match pending.kind {
                RequestKind::HostConfigSet { seq } => Some(seq),
                _ => None,
            });
            let pending = seq.and_then(|seq| state.host_settings.pending_patches.remove(&seq));
            let item_id = pending.as_ref().map(|pending| pending.item_id.clone());
            if let Some(item_id) = &item_id
                && let Some(cache) = state.host_settings.hosts.get_mut(&host_id)
            {
                cache.saving.remove(item_id);
                cache.row_errors.remove(item_id);
                cache.failed_changes.remove(item_id);
            }
            if let Some(config) = extract_config(result) {
                let raw = apply_pending_overlay(state, &host_id, config);
                let cache = ensure_placeholder_cache_mut(state, &host_id);
                cache.config = Some(DaemonConfigSnapshot::from_raw(raw));
                cache.loading = false;
                cache.refreshing = false;
                cache.load_error = None;
                cache.refresh_error = None;
                if item_id.is_none() {
                    cache.saving.clear();
                    cache.row_errors.clear();
                    cache.failed_changes.clear();
                }
                state.status_message = "设置已保存".to_owned();
            } else if let Some(pending) = pending {
                let current = state
                    .host_settings
                    .hosts
                    .get(&host_id)
                    .and_then(|cache| cache.config.as_ref())
                    .map(|snapshot| snapshot.raw.clone())
                    .unwrap_or_else(|| json!({}));
                let raw = merge_patch_object(Some(&current), &pending.patch);
                let cache = ensure_placeholder_cache_mut(state, &host_id);
                cache.config = Some(DaemonConfigSnapshot::from_raw(raw));
                state.status_message = "设置已保存".to_owned();
            }
            sync_modal_state(state);
        }
        DAEMON_CONFIG_RELOAD => {
            let reload = ReloadResult::from_value(result);
            let applied = reload.applied_paths.len();
            let config = result
                .get("config")
                .and_then(extract_config)
                .map(|config| apply_pending_overlay(state, &host_id, config));
            let cache = ensure_placeholder_cache_mut(state, &host_id);
            cache.reload_inflight = false;
            cache.reload_error = None;
            cache.reload_result = Some(reload);
            if let Some(raw) = config {
                cache.config = Some(DaemonConfigSnapshot::from_raw(raw));
                cache.load_error = None;
                cache.refresh_error = None;
            }
            state.status_message = format!("主机配置已重载（已应用 {applied} 项）");
            sync_modal_state(state);
        }
        DAEMON_GET_STATUS => {
            let status = DaemonStatus::from_value(result);
            if let Some(status) = &status {
                if let Some(server_id) = status
                    .server_id
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                    && let Some(host) = state.hosts.iter_mut().find(|host| host.id == host_id)
                    && host.server_id.is_empty()
                {
                    host.server_id = server_id.to_owned();
                }
                if let Some(version) = status
                    .version
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                    && let Some(host) = state.hosts.iter_mut().find(|host| host.id == host_id)
                    && host.version.is_none()
                {
                    host.version = Some(version.to_owned());
                }
            }
            let cache = ensure_placeholder_cache_mut(state, &host_id);
            cache.status = status;
            cache.status_loading = false;
            cache.status_error = None;
            sync_modal_state(state);
        }
        DIAGNOSTICS_REQUEST => {
            let diagnostic = result
                .get("diagnostic")
                .and_then(Value::as_str)
                .or_else(|| result.as_str())
                .map(str::to_owned);
            let (body, error) = match diagnostic {
                Some(diagnostic) => (
                    Some(compose_diagnostics_report(state, &host_id, &diagnostic)),
                    None,
                ),
                None => (None, Some("诊断响应格式无效（缺少 diagnostic）".to_owned())),
            };
            {
                let cache = ensure_placeholder_cache_mut(state, &host_id);
                cache.diagnostics_loading = false;
                if let Some(body) = &body {
                    cache.diagnostics = Some(body.clone());
                    cache.diagnostics_error = None;
                } else {
                    cache.diagnostics_error = error.clone();
                }
            }
            update_report_view(state, &host_id, body, false, error);
            sync_modal_state(state);
        }
        SERVER_RESTART => {
            let reason = result
                .get("reason")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("settings");
            let cache = ensure_placeholder_cache_mut(state, &host_id);
            cache.restart_inflight = false;
            cache.restart_error = None;
            state.status_message = format!("已请求重启主机守护进程（{reason}）");
            sync_modal_state(state);
        }
        SESSION_EVENTS_SUBSCRIBE => {
            // Subscription id is connection-owned; the socket closes it.
            ensure_placeholder_cache_mut(state, &host_id).subscribed = true;
        }
        _ => {}
    }
    Vec::new()
}

fn permission_error_message(method: &str, code: &str, message: &str, fallback: &str) -> String {
    if matches!(
        code,
        "forbidden" | "permission_denied" | "unauthorized" | "admin_required"
    ) {
        return match method {
            DAEMON_CONFIG_SET => "无权修改该主机配置（需要管理员权限）".to_owned(),
            SERVER_RESTART => "无权重启该主机守护进程（需要管理员权限）".to_owned(),
            DIAGNOSTICS_REQUEST => "无权读取该主机诊断报告".to_owned(),
            _ => "无权限执行该主机操作（需要管理员权限）".to_owned(),
        };
    }
    let trimmed = message.trim();
    if !trimmed.is_empty() {
        trimmed.to_owned()
    } else if !fallback.trim().is_empty() {
        fallback.to_owned()
    } else {
        code.to_owned()
    }
}

pub fn handle_rpc_error(
    state: &mut AppState,
    method: &str,
    error: &str,
    code: &str,
    message: &str,
    host_id: &str,
    kind: &RequestKind,
) -> Vec<Action> {
    let host_id = effective_host_id(host_id).to_owned();
    let display = permission_error_message(method, code, message, error);
    match method {
        DAEMON_CONFIG_GET => {
            let cache = ensure_placeholder_cache_mut(state, &host_id);
            cache.loading = false;
            cache.refreshing = false;
            if cache.config.is_none() {
                cache.load_error = Some(display);
            } else {
                cache.refresh_error = Some(display);
            }
            sync_modal_state(state);
        }
        DAEMON_CONFIG_SET => {
            let seq = match kind {
                RequestKind::HostConfigSet { seq } => Some(*seq),
                _ => None,
            };
            let pending = seq.and_then(|seq| state.host_settings.pending_patches.remove(&seq));
            if let Some(pending) = pending {
                let current = state
                    .host_settings
                    .hosts
                    .get(&host_id)
                    .and_then(|cache| cache.config.as_ref())
                    .map(|snapshot| snapshot.raw.clone())
                    .unwrap_or_else(|| json!({}));
                let rolled_back = rollback_patch(&current, &pending.previous_raw, &pending.patch);
                let cache = ensure_placeholder_cache_mut(state, &host_id);
                cache.config = Some(DaemonConfigSnapshot::from_raw(rolled_back));
                cache.saving.remove(&pending.item_id);
                cache
                    .row_errors
                    .insert(pending.item_id.clone(), display.clone());
                cache
                    .failed_changes
                    .insert(pending.item_id, pending.desired.clone());
            } else {
                let cache = ensure_placeholder_cache_mut(state, &host_id);
                cache.saving.clear();
            }
            state.status_message = display;
            sync_modal_state(state);
        }
        DAEMON_CONFIG_RELOAD => {
            let cache = ensure_placeholder_cache_mut(state, &host_id);
            cache.reload_inflight = false;
            cache.reload_error = Some(display);
            sync_modal_state(state);
        }
        DAEMON_GET_STATUS => {
            let cache = ensure_placeholder_cache_mut(state, &host_id);
            cache.status_loading = false;
            cache.status_error = Some(display);
            sync_modal_state(state);
        }
        DIAGNOSTICS_REQUEST => {
            {
                let cache = ensure_placeholder_cache_mut(state, &host_id);
                cache.diagnostics_loading = false;
                cache.diagnostics_error = Some(display.clone());
            }
            update_report_view(state, &host_id, None, false, Some(display));
            sync_modal_state(state);
        }
        SERVER_RESTART => {
            let cache = ensure_placeholder_cache_mut(state, &host_id);
            cache.restart_inflight = false;
            cache.restart_error = Some(display.clone());
            state.status_message = display;
            sync_modal_state(state);
        }
        SESSION_EVENTS_SUBSCRIBE => {
            if let Some(cache) = state.host_settings.hosts.get_mut(&host_id) {
                cache.subscribed = false;
            }
        }
        _ => {}
    }
    Vec::new()
}

// ---------------------------------------------------------------------------
// Declarative rows
// ---------------------------------------------------------------------------

pub fn section_rows(state: &AppState, section: SettingsSectionId) -> Vec<SettingRowSpec> {
    match section {
        SettingsSectionId::HostOverview => overview_rows(state),
        SettingsSectionId::HostAgents => agents_rows(state),
        SettingsSectionId::HostWorkspaces => workspaces_rows(state),
        _ => Vec::new(),
    }
}

fn overview_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let host_id = selected_host_id(state);
    let host = host_info(state, &host_id);
    let label = host
        .as_ref()
        .map(|host| host.label.clone())
        .unwrap_or_else(|| host_id.clone());
    let connected = host_connected(state, &host_id);
    let cache = state
        .host_settings
        .hosts
        .get(&host_id)
        .cloned()
        .unwrap_or_default();
    let mut rows = Vec::new();
    let identity = match host.as_ref() {
        Some(host) if host.id == LOCAL_HOST_ID => format!("{label}（本机直连 · local）"),
        Some(host) => format!("{label}（在线主机 · {}）", host.id),
        None => host_id.clone(),
    };
    rows.push(make_row(
        ID_OVERVIEW_IDENTITY,
        SettingsSectionId::HostOverview,
        "主机概览",
        "主机",
        Some("当前设置页作用域主机（可用 H 或点击导航栏主机选择器切换）。".to_owned()),
        &["host", "picker", "主机", "切换"],
        SettingControl::ReadOnly { value: identity },
        true,
        false,
        None,
    ));
    rows.push(make_row(
        "host.overview.connection",
        SettingsSectionId::HostOverview,
        "主机概览",
        "连接状态",
        None,
        &["host", "connection", "连接", "状态"],
        SettingControl::ReadOnly {
            value: format!(
                "{} · {}",
                connection_status_label(state, &host_id),
                connection_kind_label(&host_id)
            ),
        },
        true,
        false,
        None,
    ));
    let version = host
        .as_ref()
        .and_then(|host| host_version(state, host))
        .or_else(|| {
            cache
                .status
                .as_ref()
                .and_then(|status| status.version.clone())
        });
    let server_id = cache
        .status
        .as_ref()
        .and_then(|status| status.server_id.clone())
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            host.as_ref()
                .map(|host| host.server_id.clone())
                .filter(|value| !value.trim().is_empty())
        });
    rows.push(make_row(
        "host.overview.version",
        SettingsSectionId::HostOverview,
        "主机概览",
        "daemon 版本",
        None,
        &["host", "version", "版本", "daemon"],
        SettingControl::ReadOnly {
            value: version
                .map(|version| format!("v{version}"))
                .unwrap_or_else(|| "未知".to_owned()),
        },
        true,
        false,
        None,
    ));
    rows.push(make_row(
        "host.overview.server_id",
        SettingsSectionId::HostOverview,
        "主机概览",
        "server_id",
        None,
        &["host", "server_id", "主机", "标识"],
        SettingControl::ReadOnly {
            value: server_id.unwrap_or_else(|| "未知".to_owned()),
        },
        true,
        false,
        None,
    ));
    if let Some(error) = cache.refresh_error.clone() {
        rows.push(refresh_error_row(
            SettingsSectionId::HostOverview,
            "主机概览",
            error,
        ));
    }
    if !connected {
        rows.push(offline_row(
            ID_OVERVIEW_OFFLINE,
            SettingsSectionId::HostOverview,
            &label,
            "主机概览",
        ));
    }
    if cache.loading && cache.config.is_none() {
        rows.push(make_row(
            ID_OVERVIEW_CONFIG_LOADING,
            SettingsSectionId::HostOverview,
            "主机概览",
            "主机配置",
            None,
            &["host", "config", "加载", "配置"],
            SettingControl::ReadOnly {
                value: "加载主机配置…".to_owned(),
            },
            true,
            false,
            None,
        ));
    }
    if connected {
        if state.supports_method_for_host(&host_id, DAEMON_GET_STATUS) {
            if cache.status_loading && cache.status.is_none() {
                rows.push(make_row(
                    ID_OVERVIEW_STATUS_LOADING,
                    SettingsSectionId::HostOverview,
                    "守护进程状态",
                    "守护进程状态",
                    None,
                    &["host", "status", "守护进程", "状态"],
                    SettingControl::ReadOnly {
                        value: "正在获取守护进程状态…".to_owned(),
                    },
                    true,
                    false,
                    None,
                ));
            }
            if let Some(error) = cache.status_error.clone() {
                rows.push(make_row(
                    ID_OVERVIEW_STATUS_ERROR,
                    SettingsSectionId::HostOverview,
                    "守护进程状态",
                    "守护进程状态",
                    Some("按 r 重试获取。".to_owned()),
                    &["host", "status", "error", "状态", "重试"],
                    SettingControl::ReadOnly {
                        value: format!("获取失败：{error}"),
                    },
                    true,
                    false,
                    Some(error),
                ));
            }
            if let Some(status) = &cache.status {
                rows.push(make_row(
                    ID_OVERVIEW_STATUS,
                    SettingsSectionId::HostOverview,
                    "守护进程状态",
                    "进程信息",
                    None,
                    &["host", "status", "pid", "进程", "状态"],
                    SettingControl::ReadOnly {
                        value: format!(
                            "PID {} · 启动时间 {} · 监听 {}",
                            status
                                .pid
                                .map(|pid| pid.to_string())
                                .unwrap_or_else(|| "未知".to_owned()),
                            status
                                .started_at
                                .clone()
                                .filter(|value| !value.trim().is_empty())
                                .unwrap_or_else(|| "未知".to_owned()),
                            status
                                .listen
                                .clone()
                                .filter(|value| !value.trim().is_empty())
                                .unwrap_or_else(|| "未知".to_owned()),
                        ),
                    },
                    true,
                    false,
                    None,
                ));
                if !status.providers.is_empty() {
                    let summary = status
                        .providers
                        .iter()
                        .map(|provider| {
                            let state = if provider.available {
                                "可用".to_owned()
                            } else if let Some(error) = provider.error.as_deref() {
                                format!("不可用（{error}）")
                            } else {
                                "不可用".to_owned()
                            };
                            format!("{}: {state}", provider.provider)
                        })
                        .collect::<Vec<_>>()
                        .join(" · ");
                    rows.push(make_row(
                        "host.overview.providers",
                        SettingsSectionId::HostOverview,
                        "守护进程状态",
                        "Provider 可用性",
                        None,
                        &["host", "provider", "状态", "可用性"],
                        SettingControl::ReadOnly { value: summary },
                        true,
                        false,
                        None,
                    ));
                }
            }
        } else {
            rows.push(make_row(
                "host.overview.status_unsupported",
                SettingsSectionId::HostOverview,
                "守护进程状态",
                "守护进程状态",
                None,
                &["host", "status", "升级", "状态"],
                SettingControl::ReadOnly {
                    value: "当前主机 daemon 不支持 daemon.get_status.request，请升级 aitd"
                        .to_owned(),
                },
                false,
                false,
                None,
            ));
        }
    }

    let reload_supported =
        connected && state.supports_method_for_host(&host_id, DAEMON_CONFIG_RELOAD);
    let reload_description = if reload_supported {
        Some(
            "通知目标主机从磁盘重新读取 config.json，并显示已应用与需要重启的配置路径。".to_owned(),
        )
    } else if !connected {
        Some("主机离线，无法重载配置。".to_owned())
    } else {
        Some("当前主机 daemon 不支持 daemon.config.reload.request，请升级 aitd。".to_owned())
    };
    rows.push(make_row(
        ID_OVERVIEW_RELOAD,
        SettingsSectionId::HostOverview,
        "配置与生命周期",
        "重新加载配置文件",
        reload_description,
        &["host", "reload", "config", "重载", "配置"],
        SettingControl::Action {
            button_label: "重载配置".to_owned(),
            destructive: false,
        },
        reload_supported,
        cache.reload_inflight,
        cache.reload_error.clone(),
    ));
    if let Some(result) = &cache.reload_result {
        rows.push(make_row(
            ID_OVERVIEW_RELOAD_APPLIED,
            SettingsSectionId::HostOverview,
            "配置与生命周期",
            "已应用配置",
            None,
            &["host", "reload", "applied", "重载", "已应用"],
            SettingControl::ReadOnly {
                value: if result.applied_paths.is_empty() {
                    "无".to_owned()
                } else {
                    result.applied_paths.join("、")
                },
            },
            true,
            false,
            None,
        ));
        rows.push(make_row(
            ID_OVERVIEW_RELOAD_RESTART,
            SettingsSectionId::HostOverview,
            "配置与生命周期",
            "需要重启的配置",
            if result.restart_required_paths.is_empty() {
                Some("无需重启守护进程。".to_owned())
            } else {
                Some("以下配置路径需要重启守护进程后生效。".to_owned())
            },
            &["host", "reload", "restart", "重载", "重启"],
            SettingControl::ReadOnly {
                value: if result.restart_required_paths.is_empty() {
                    "无".to_owned()
                } else {
                    result.restart_required_paths.join("、")
                },
            },
            true,
            false,
            None,
        ));
        if !result.override_controlled_paths.is_empty() {
            rows.push(make_row(
                ID_OVERVIEW_RELOAD_OVERRIDE,
                SettingsSectionId::HostOverview,
                "配置与生命周期",
                "启动参数覆盖的配置",
                Some("这些路径由启动参数控制，配置文件修改不会生效。".to_owned()),
                &["host", "reload", "override", "覆盖", "配置"],
                SettingControl::ReadOnly {
                    value: result.override_controlled_paths.join("、"),
                },
                true,
                false,
                None,
            ));
        }
    }

    let restart_supported = connected && state.supports_method_for_host(&host_id, SERVER_RESTART);
    let restart_description = if restart_supported {
        Some(
            "向目标主机发送 server.restart.request（需要管理员权限）；连接会短暂中断并自动重连。"
                .to_owned(),
        )
    } else if !connected {
        Some("主机离线，无法重启守护进程。".to_owned())
    } else {
        Some("当前主机 daemon 不支持 server.restart.request，请升级 aitd。".to_owned())
    };
    rows.push(make_row(
        ID_OVERVIEW_RESTART,
        SettingsSectionId::HostOverview,
        "配置与生命周期",
        "重启守护进程（危险区域）",
        restart_description,
        &["host", "restart", "daemon", "重启", "守护进程"],
        SettingControl::Action {
            button_label: "重启守护进程".to_owned(),
            destructive: true,
        },
        restart_supported,
        cache.restart_inflight,
        cache.restart_error.clone(),
    ));
    rows
}

pub(crate) fn config_section_ready_rows(
    state: &AppState,
    section: SettingsSectionId,
    group_title: &'static str,
    unsupported_id: &str,
) -> Result<(String, HostConfigCache, bool), Vec<SettingRowSpec>> {
    let host_id = selected_host_id(state);
    let label = host_label(state, &host_id);
    if !host_connected(state, &host_id) {
        return Err(vec![offline_row(
            &format!("{}.offline", section_id_prefix(section)),
            section,
            &label,
            group_title,
        )]);
    }
    let can_get = state.supports_method_for_host(&host_id, DAEMON_CONFIG_GET);
    let can_set = can_get && state.supports_method_for_host(&host_id, DAEMON_CONFIG_SET);
    if !can_get {
        return Err(vec![unsupported_row(
            unsupported_id,
            section,
            DAEMON_CONFIG_GET,
            group_title,
        )]);
    }
    let cache = state
        .host_settings
        .hosts
        .get(&host_id)
        .cloned()
        .unwrap_or_default();
    if cache.config.is_none() {
        if cache.loading {
            return Err(Vec::new());
        }
        if let Some(error) = cache.load_error.clone() {
            return Err(vec![load_error_row(
                &format!("{}.load_error", section_id_prefix(section)),
                section,
                group_title,
                error,
            )]);
        }
        return Err(vec![make_row(
            &format!("{}.pending", section_id_prefix(section)),
            section,
            group_title,
            "主机配置",
            Some("尚未加载主机配置，按 r 刷新。".to_owned()),
            &["host", "config", "刷新", "配置"],
            SettingControl::ReadOnly {
                value: "尚未加载主机配置，按 r 刷新".to_owned(),
            },
            false,
            false,
            None,
        )]);
    }
    Ok((host_id, cache, can_set))
}

fn section_id_prefix(section: SettingsSectionId) -> &'static str {
    match section {
        SettingsSectionId::HostOverview => "host.overview",
        SettingsSectionId::HostAgents => "host.agents",
        SettingsSectionId::HostMetadata => "host.metadata",
        SettingsSectionId::HostWorkspaces => "host.workspaces",
        SettingsSectionId::HostProviders => "host.providers",
        SettingsSectionId::HostUsage => "host.usage",
        _ => "host",
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn switch_row(
    id: &str,
    section: SettingsSectionId,
    group_title: &'static str,
    title: &str,
    description: Option<String>,
    keywords: &'static [&'static str],
    value: bool,
    can_set: bool,
    cache: &HostConfigCache,
) -> SettingRowSpec {
    let saving = cache.saving.contains(id);
    let error = cache.row_errors.get(id).cloned();
    make_row(
        id,
        section,
        group_title,
        title,
        with_cap_note(description, can_set),
        keywords,
        SettingControl::Switch { value },
        can_set,
        saving,
        error,
    )
}

fn agents_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let (_host_id, cache, can_set) = match config_section_ready_rows(
        state,
        SettingsSectionId::HostAgents,
        "智能体",
        "host.agents.unsupported",
    ) {
        Ok(ready) => ready,
        Err(rows) => return rows,
    };
    let Some(config) = &cache.config else {
        return Vec::new();
    };
    let section = SettingsSectionId::HostAgents;
    let mut rows = Vec::new();
    if let Some(error) = cache.refresh_error.clone() {
        rows.push(refresh_error_row(section, "智能体", error));
    }
    rows.push(switch_row(
        ID_AGENTS_INJECT_TOOLS,
        section,
        "编排与工具",
        "启用 Ait 工具（MCP 注入）",
        Some("是否向新启动的 Agent 注入 Ait 编排工具（管理 worktree / agent / schedule）；热生效，对新启动 Agent 生效。".to_owned()),
        &["host", "agents", "mcp", "inject", "工具", "注入", "智能体"],
        config.mcp_inject_into_agents.unwrap_or(true),
        can_set,
        &cache,
    ));
    rows.push(switch_row(
        ID_AGENTS_ACCEPT_PEERS,
        section,
        "编排与工具",
        "允许其他主机的 Agent 调用本机",
        Some("允许同账号下其他主机的 Agent 调用本机创建/操作 Agent（安全敏感项，缺失字段按关闭处理）；热生效。".to_owned()),
        &["host", "agents", "mcp", "accept", "peers", "主机", "安全"],
        config.mcp_accept_peers.unwrap_or(false),
        can_set,
        &cache,
    ));
    if let Some(value) = config.background_agent_notifications {
        rows.push(switch_row(
            ID_AGENTS_BACKGROUND_NOTIFICATIONS,
            section,
            "后台与提示",
            "后台智能体完成时通知",
            Some(
                "由其他 Agent / 定时任务 / Bot 启动的后台 Agent 完成时是否推送通知；热生效。"
                    .to_owned(),
            ),
            &[
                "host",
                "agents",
                "background",
                "notifications",
                "后台",
                "通知",
            ],
            value,
            can_set,
            &cache,
        ));
    }
    if let Some(value) = config.prompt_suggestions {
        rows.push(switch_row(
            ID_AGENTS_PROMPT_SUGGESTIONS,
            section,
            "后台与提示",
            "建议后续提示词",
            Some("回合结束后在空 Composer 中以暗灰 ghost text 预测下一条输入（可直接按 Tab 接受）；热生效，会产生额外请求消耗。".to_owned()),
            &["host", "agents", "prompt", "suggestions", "提示", "建议"],
            value,
            can_set,
            &cache,
        ));
    }
    let prompt = config.append_system_prompt.clone().unwrap_or_default();
    let summary = if prompt.trim().is_empty() {
        "(空)".to_owned()
    } else {
        let first = prompt.lines().next().unwrap_or_default().trim();
        let line_count = prompt.lines().count();
        if line_count > 1 {
            format!("{first} …（共 {line_count} 行）")
        } else if first.chars().count() > 48 {
            format!("{}…", first.chars().take(48).collect::<String>())
        } else {
            first.to_owned()
        }
    };
    rows.push(make_row(
        ID_AGENTS_SYSTEM_PROMPT,
        section,
        "系统提示词",
        "追加系统提示词",
        with_cap_note(
            Some(
                "为该主机所有 Agent 追加的全局系统提示词（对后续新会话 / 回合热生效）。".to_owned(),
            ),
            can_set,
        ),
        &[
            "host",
            "agents",
            "system",
            "prompt",
            "append",
            "系统",
            "提示词",
        ],
        SettingControl::MultilineText {
            summary,
            value: prompt,
        },
        can_set,
        cache.saving.contains(ID_AGENTS_SYSTEM_PROMPT),
        cache.row_errors.get(ID_AGENTS_SYSTEM_PROMPT).cloned(),
    ));
    rows
}

fn workspaces_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let ready = config_section_ready_rows(
        state,
        SettingsSectionId::HostWorkspaces,
        "工作区",
        "host.workspaces.unsupported",
    );
    let (_host_id, cache, can_set) = match ready {
        Ok(ready) => ready,
        Err(rows) => return rows,
    };
    let Some(config) = &cache.config else {
        return Vec::new();
    };
    let section = SettingsSectionId::HostWorkspaces;
    let mut rows = Vec::new();
    if let Some(error) = cache.refresh_error.clone() {
        rows.push(refresh_error_row(section, "工作区", error));
    }
    rows.push(switch_row(
        ID_WORKSPACES_AUTO_ARCHIVE,
        section,
        "工作区",
        "合并 PR 后自动归档工作区",
        Some("PR 合并后自动归档干净的 Ait 工作区；热生效。".to_owned()),
        &["host", "workspaces", "archive", "merge", "归档", "工作区"],
        config.auto_archive_after_merge.unwrap_or(false),
        can_set,
        &cache,
    ));
    if let Some(subcommand) = config.git_worktree_subcommand.clone() {
        let preview = format!("git {subcommand}");
        rows.push(make_row(
            ID_WORKSPACES_WORKTREE_SUBCOMMAND,
            section,
            "工作区",
            "Git 工作树子命令",
            with_cap_note(
                Some(format!(
                    "替换 `git worktree` 的子命令（当前 `{preview}`）；仅允许字母数字开头并包含字母、数字、_、.、-；热生效。"
                )),
                can_set,
            ),
            &["host", "workspaces", "git", "worktree", "工作树", "子命令"],
            SettingControl::Text {
                value: subcommand.clone(),
                placeholder: "worktree".to_owned(),
                preview: Some(preview),
            },
            can_set,
            cache
                .saving
                .contains(ID_WORKSPACES_WORKTREE_SUBCOMMAND),
            cache
                .row_errors
                .get(ID_WORKSPACES_WORKTREE_SUBCOMMAND)
                .cloned(),
        ));
    }
    rows
}

pub fn diagnostics_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let host_id = selected_host_id(state);
    let label = host_label(state, &host_id);
    let connected = host_connected(state, &host_id);
    let supported = connected && state.supports_method_for_host(&host_id, DIAGNOSTICS_REQUEST);
    let cache = state
        .host_settings
        .hosts
        .get(&host_id)
        .cloned()
        .unwrap_or_default();
    let section = SettingsSectionId::Diagnostics;
    let mut rows = Vec::new();
    rows.push(make_row(
        ID_DIAGNOSTICS_TARGET,
        section,
        "主机诊断",
        "目标主机",
        Some("可用设置页主机选择器（H）切换诊断目标主机。".to_owned()),
        &["diagnostics", "host", "诊断", "主机"],
        SettingControl::ReadOnly {
            value: format!(
                "{} · {} · {}",
                label,
                connection_status_label(state, &host_id),
                connection_kind_label(&host_id)
            ),
        },
        true,
        false,
        None,
    ));
    let description = if supported {
        Some("向所选主机调用 diagnostics.request 拉取无凭证诊断报告；报告视图支持 Ctrl+Y 复制、e 导出到 /tmp/opencode 或 $TMPDIR。".to_owned())
    } else if !connected {
        Some("主机离线，无法运行诊断。".to_owned())
    } else {
        Some("当前主机 daemon 不支持 diagnostics.request，请升级 aitd。".to_owned())
    };
    rows.push(make_row(
        ID_DIAGNOSTICS_RUN,
        section,
        "主机诊断",
        "运行应用与主机诊断",
        description,
        &["diagnostics", "host", "run", "诊断", "运行"],
        SettingControl::Action {
            button_label: "运行诊断".to_owned(),
            destructive: false,
        },
        supported,
        cache.diagnostics_loading,
        cache.diagnostics_error.clone(),
    ));
    if cache.diagnostics.is_some() {
        rows.push(make_row(
            ID_DIAGNOSTICS_COPY,
            section,
            "主机诊断",
            "复制最近诊断报告",
            Some("复制完整诊断报告到剪贴板（也可在报告视图按 Ctrl+Y）。".to_owned()),
            &["diagnostics", "copy", "复制", "诊断"],
            SettingControl::Action {
                button_label: "复制".to_owned(),
                destructive: false,
            },
            true,
            false,
            None,
        ));
        rows.push(make_row(
            ID_DIAGNOSTICS_EXPORT,
            section,
            "主机诊断",
            "导出最近诊断报告",
            Some(
                "写出纯文本诊断报告到 /tmp/opencode 或 $TMPDIR（也可在报告视图按 e）。".to_owned(),
            ),
            &["diagnostics", "export", "导出", "诊断"],
            SettingControl::Action {
                button_label: "导出".to_owned(),
                destructive: false,
            },
            true,
            false,
            None,
        ));
    }
    rows
}

// ---------------------------------------------------------------------------
// Changes / optimistic updates
// ---------------------------------------------------------------------------

fn valid_worktree_subcommand(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
}

pub(crate) fn apply_patch_change(
    state: &mut AppState,
    host_id: &str,
    item_id: &str,
    section: SettingsSectionId,
    desired: SettingValue,
    patch: Value,
) -> Vec<Action> {
    let host_id = effective_host_id(host_id).to_owned();
    let connected = host_connected(state, &host_id);
    let can_get = state.supports_method_for_host(&host_id, DAEMON_CONFIG_GET);
    let can_set = can_get && state.supports_method_for_host(&host_id, DAEMON_CONFIG_SET);
    if !connected || !can_get || !can_set {
        let message = if !connected {
            "主机离线，无法修改设置".to_owned()
        } else {
            "当前主机 daemon 不支持此能力，请升级 aitd".to_owned()
        };
        let cache = ensure_placeholder_cache_mut(state, &host_id);
        cache.row_errors.insert(item_id.to_owned(), message.clone());
        state.status_message = message;
        return Vec::new();
    }
    let Some(previous_raw) = state
        .host_settings
        .hosts
        .get(&host_id)
        .and_then(|cache| cache.config.as_ref())
        .map(|config| config.raw.clone())
    else {
        return Vec::new();
    };
    if state
        .host_settings
        .hosts
        .get(&host_id)
        .is_some_and(|cache| cache.saving.contains(item_id))
    {
        return Vec::new();
    }
    let optimistic_raw = merge_patch_object(Some(&previous_raw), &patch);
    {
        let cache = ensure_placeholder_cache_mut(state, &host_id);
        cache.config = Some(DaemonConfigSnapshot::from_raw(optimistic_raw));
        cache.saving.insert(item_id.to_owned());
        cache.row_errors.remove(item_id);
        cache.failed_changes.remove(item_id);
    }
    let seq = state.host_settings.next_patch_seq;
    state.host_settings.next_patch_seq = seq.wrapping_add(1);
    state.host_settings.pending_patches.insert(
        seq,
        PendingHostPatch {
            host_id: host_id.clone(),
            item_id: item_id.to_owned(),
            patch: patch.clone(),
            previous_raw,
            desired,
            section,
        },
    );
    vec![state.issue_host_rpc(
        &host_id,
        DAEMON_CONFIG_SET,
        json!({ "config": patch }),
        RequestKind::HostConfigSet { seq },
    )]
}

pub fn apply_change(state: &mut AppState, change: SettingChange) -> Vec<Action> {
    let id = change.item_id.as_str();
    let section = change.section;
    if section == SettingsSectionId::Diagnostics || id.starts_with("diagnostics.host") {
        return match (id, change.value) {
            (ID_DIAGNOSTICS_RUN, SettingValue::Action) => {
                let host_id = selected_host_id(state);
                let Some(action) = request_diagnostics_action(state, &host_id) else {
                    let message = "当前无法运行主机诊断".to_owned();
                    state.status_message = message;
                    return Vec::new();
                };
                let label = host_label(state, &host_id);
                let body = state
                    .host_settings
                    .hosts
                    .get(&host_id)
                    .and_then(|cache| cache.diagnostics.clone())
                    .unwrap_or_default();
                if let Some(Modal::Settings(modal)) = &mut state.modal {
                    modal.subview = SettingsSubView::ReportView {
                        title: report_title(&label),
                        body,
                        scroll: 0,
                        loading: true,
                        error: None,
                    };
                }
                vec![action]
            }
            (ID_DIAGNOSTICS_COPY, SettingValue::Action) => {
                let host_id = selected_host_id(state);
                match state
                    .host_settings
                    .hosts
                    .get(&host_id)
                    .and_then(|cache| cache.diagnostics.clone())
                {
                    Some(text) if !text.is_empty() => {
                        state.status_message = "诊断报告已复制到剪贴板".to_owned();
                        vec![Action::CopyText { text }]
                    }
                    _ => {
                        state.status_message = "暂无诊断报告可复制".to_owned();
                        Vec::new()
                    }
                }
            }
            (ID_DIAGNOSTICS_EXPORT, SettingValue::Action) => {
                let host_id = selected_host_id(state);
                let label = host_label(state, &host_id);
                match state
                    .host_settings
                    .hosts
                    .get(&host_id)
                    .and_then(|cache| cache.diagnostics.clone())
                {
                    Some(text) if !text.is_empty() => {
                        export_report_text(state, &report_title(&label), &text)
                    }
                    _ => {
                        state.status_message = "暂无诊断报告可导出".to_owned();
                        Vec::new()
                    }
                }
            }
            _ => Vec::new(),
        };
    }
    if !section.is_host() {
        return Vec::new();
    }
    let host_id = selected_host_id(state);
    match (id, change.value) {
        (ID_OVERVIEW_RELOAD, SettingValue::Action) => {
            let connected = host_connected(state, &host_id);
            let supported =
                connected && state.supports_method_for_host(&host_id, DAEMON_CONFIG_RELOAD);
            if !supported {
                let message = if !connected {
                    "主机离线，无法重载配置".to_owned()
                } else {
                    "当前主机 daemon 不支持 daemon.config.reload.request，请升级 aitd".to_owned()
                };
                ensure_placeholder_cache_mut(state, &host_id)
                    .reload_error
                    .replace(message.clone());
                state.status_message = message;
                return Vec::new();
            }
            request_reload_action(state, &host_id).into_iter().collect()
        }
        (ID_OVERVIEW_RESTART, SettingValue::Action) => {
            let connected = host_connected(state, &host_id);
            let supported = connected && state.supports_method_for_host(&host_id, SERVER_RESTART);
            if !supported {
                let message = if !connected {
                    "主机离线，无法重启守护进程".to_owned()
                } else {
                    "当前主机 daemon 不支持 server.restart.request，请升级 aitd".to_owned()
                };
                let cache = ensure_placeholder_cache_mut(state, &host_id);
                cache.restart_error = Some(message.clone());
                state.status_message = message;
                return Vec::new();
            }
            if state
                .host_settings
                .hosts
                .get(&host_id)
                .is_some_and(|cache| cache.restart_inflight)
            {
                return Vec::new();
            }
            {
                let cache = ensure_placeholder_cache_mut(state, &host_id);
                cache.restart_inflight = true;
                cache.restart_error = None;
            }
            vec![state.issue_host_rpc(
                &host_id,
                SERVER_RESTART,
                json!({ "reason": "ait-tui settings" }),
                RequestKind::HostRestart,
            )]
        }
        (ID_AGENTS_INJECT_TOOLS, SettingValue::Bool(value)) => apply_patch_change(
            state,
            &host_id,
            id,
            section,
            SettingValue::Bool(value),
            json!({"mcp": {"injectIntoAgents": value}}),
        ),
        (ID_AGENTS_ACCEPT_PEERS, SettingValue::Bool(value)) => apply_patch_change(
            state,
            &host_id,
            id,
            section,
            SettingValue::Bool(value),
            json!({"mcp": {"acceptPeers": value}}),
        ),
        (ID_AGENTS_BACKGROUND_NOTIFICATIONS, SettingValue::Bool(value)) => apply_patch_change(
            state,
            &host_id,
            id,
            section,
            SettingValue::Bool(value),
            json!({"backgroundAgentNotifications": value}),
        ),
        (ID_AGENTS_PROMPT_SUGGESTIONS, SettingValue::Bool(value)) => apply_patch_change(
            state,
            &host_id,
            id,
            section,
            SettingValue::Bool(value),
            json!({"promptSuggestions": value}),
        ),
        (ID_AGENTS_SYSTEM_PROMPT, SettingValue::Text(value)) => apply_patch_change(
            state,
            &host_id,
            id,
            section,
            SettingValue::Text(value.clone()),
            json!({"appendSystemPrompt": value}),
        ),
        (ID_WORKSPACES_AUTO_ARCHIVE, SettingValue::Bool(value)) => apply_patch_change(
            state,
            &host_id,
            id,
            section,
            SettingValue::Bool(value),
            json!({"autoArchiveAfterMerge": value}),
        ),
        (ID_WORKSPACES_WORKTREE_SUBCOMMAND, SettingValue::Text(value)) => {
            let trimmed = value.trim().to_owned();
            if !valid_worktree_subcommand(&trimmed) {
                let message =
                    "无效的 Git 工作树子命令：需以字母或数字开头，且仅包含字母、数字、_、.、-"
                        .to_owned();
                let cache = ensure_placeholder_cache_mut(state, &host_id);
                cache.row_errors.insert(
                    ID_WORKSPACES_WORKTREE_SUBCOMMAND.to_owned(),
                    message.clone(),
                );
                cache
                    .failed_changes
                    .remove(ID_WORKSPACES_WORKTREE_SUBCOMMAND);
                state.status_message = message;
                return Vec::new();
            }
            let current = state
                .host_settings
                .hosts
                .get(&host_id)
                .and_then(|cache| cache.config.as_ref())
                .and_then(|config| config.git_worktree_subcommand.clone());
            if current.as_deref() == Some(trimmed.as_str()) {
                if let Some(cache) = state.host_settings.hosts.get_mut(&host_id) {
                    cache.row_errors.remove(ID_WORKSPACES_WORKTREE_SUBCOMMAND);
                }
                state.status_message = "设置已保存".to_owned();
                return Vec::new();
            }
            apply_patch_change(
                state,
                &host_id,
                id,
                section,
                SettingValue::Text(trimmed.clone()),
                json!({"gitWorktreeSubcommand": trimmed}),
            )
        }
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Settings modal integration helpers
// ---------------------------------------------------------------------------

pub fn ensure_section_loaded(state: &mut AppState) -> Vec<Action> {
    let section = match &state.modal {
        Some(Modal::Settings(modal)) if modal.section.is_host() => modal.section,
        _ => return Vec::new(),
    };
    let host_id = selected_host_id(state);
    let mut actions = Vec::new();
    if matches!(
        section,
        SettingsSectionId::HostMetadata
            | SettingsSectionId::HostProviders
            | SettingsSectionId::HostUsage
    ) {
        actions.extend(crate::state::settings::providers::ensure_section_loaded(state));
    }
    if host_connected(state, &host_id) {
        if state.supports_method_for_host(&host_id, DAEMON_CONFIG_GET) {
            let need_config = state.host_settings.hosts.get(&host_id).is_none_or(|cache| {
                cache.config.is_none() && !cache.loading && cache.load_error.is_none()
            });
            if need_config && let Some(action) = request_config_get_action(state, &host_id) {
                actions.push(action);
            }
        }
        if section == SettingsSectionId::HostOverview
            && state.supports_method_for_host(&host_id, DAEMON_GET_STATUS)
        {
            let need_status = state.host_settings.hosts.get(&host_id).is_none_or(|cache| {
                cache.status.is_none() && !cache.status_loading && cache.status_error.is_none()
            });
            if need_status && let Some(action) = request_status_get_action(state, &host_id) {
                actions.push(action);
            }
        }
    }
    sync_modal_state(state);
    actions
}

pub fn cycle_selected_host(state: &mut AppState, modal: &mut SettingsModal) -> Vec<Action> {
    let hosts = host_infos(state);
    if hosts.len() <= 1 {
        return Vec::new();
    }
    let current = selected_host_id(state);
    let index = hosts
        .iter()
        .position(|host| host.id == current)
        .unwrap_or(0);
    let next = hosts[(index + 1) % hosts.len()].id.clone();
    state.host_settings.selected_host_id = Some(next.clone());
    modal.detail_selected = 0;
    modal.detail_scroll = 0;
    modal.load_error = None;
    modal.loading = false;
    modal.refreshing = false;
    modal.close_subview();
    let mut actions = Vec::new();
    if modal.section.is_host() {
        if let Some(action) = request_config_get_action(state, &next) {
            actions.push(action);
        }
        if modal.section == SettingsSectionId::HostOverview
            && let Some(action) = request_status_get_action(state, &next)
        {
            actions.push(action);
        }
    }
    actions
}

pub fn retry_or_refresh(
    state: &mut AppState,
    modal: &mut SettingsModal,
    row_id: Option<&str>,
) -> Vec<Action> {
    if matches!(
        modal.section,
        SettingsSectionId::HostMetadata
            | SettingsSectionId::HostProviders
            | SettingsSectionId::HostUsage
    ) {
        return crate::state::settings::providers::retry_or_refresh(state, modal, row_id);
    }
    if matches!(modal.subview, SettingsSubView::ReportView { .. }) {
        return retry_diagnostics_report(state, modal);
    }
    if modal.section == SettingsSectionId::Diagnostics {
        if row_id.is_some_and(|id| id.starts_with("diagnostics.host")) {
            return start_diagnostics(state, modal);
        }
        return Vec::new();
    }
    if !modal.section.is_host() {
        return Vec::new();
    }
    modal.load_error = None;
    modal.loading = false;
    modal.refreshing = false;
    let host_id = selected_host_id(state);
    if let Some(row_id) = row_id
        && let Some(value) = state
            .host_settings
            .hosts
            .get(&host_id)
            .and_then(|cache| cache.failed_changes.get(row_id))
            .cloned()
    {
        return apply_change(
            state,
            SettingChange {
                item_id: SettingItemId::from(row_id),
                section: modal.section,
                value,
            },
        );
    }
    let mut actions = Vec::new();
    if row_id == Some(ID_OVERVIEW_RELOAD) {
        if let Some(cache) = state.host_settings.hosts.get_mut(&host_id) {
            cache.reload_error = None;
        }
        if let Some(action) = request_reload_action(state, &host_id) {
            return vec![action];
        }
    }
    if matches!(row_id, Some(ID_OVERVIEW_STATUS | ID_OVERVIEW_STATUS_ERROR))
        && let Some(action) = request_status_get_action(state, &host_id)
    {
        return vec![action];
    }
    if let Some(cache) = state.host_settings.hosts.get_mut(&host_id) {
        cache.row_errors.clear();
        cache.failed_changes.clear();
        cache.refresh_error = None;
    }
    if let Some(action) = request_config_get_action(state, &host_id) {
        actions.push(action);
    }
    if modal.section == SettingsSectionId::HostOverview
        && let Some(action) = request_status_get_action(state, &host_id)
    {
        actions.push(action);
    }
    actions
}

pub fn start_diagnostics(state: &mut AppState, modal: &mut SettingsModal) -> Vec<Action> {
    let host_id = selected_host_id(state);
    let label = host_label(state, &host_id);
    let connected = host_connected(state, &host_id);
    let supported = connected && state.supports_method_for_host(&host_id, DIAGNOSTICS_REQUEST);
    let body = state
        .host_settings
        .hosts
        .get(&host_id)
        .and_then(|cache| cache.diagnostics.clone())
        .unwrap_or_default();
    if !supported {
        let message = if !connected {
            "主机离线，无法运行诊断".to_owned()
        } else {
            "当前主机 daemon 不支持 diagnostics.request，请升级 aitd".to_owned()
        };
        modal.subview = SettingsSubView::ReportView {
            title: report_title(&label),
            body,
            scroll: 0,
            loading: false,
            error: Some(message.clone()),
        };
        let cache = ensure_placeholder_cache_mut(state, &host_id);
        cache.diagnostics_error = Some(message);
        return Vec::new();
    }
    let Some(action) = request_diagnostics_action(state, &host_id) else {
        return Vec::new();
    };
    let body = state
        .host_settings
        .hosts
        .get(&host_id)
        .and_then(|cache| cache.diagnostics.clone())
        .unwrap_or_default();
    modal.detail_scroll = 0;
    modal.subview = SettingsSubView::ReportView {
        title: report_title(&label),
        body,
        scroll: 0,
        loading: true,
        error: None,
    };
    vec![action]
}

pub fn retry_diagnostics_report(state: &mut AppState, modal: &mut SettingsModal) -> Vec<Action> {
    if let SettingsSubView::ReportView { title, .. } = &modal.subview
        && title.starts_with("Provider 诊断")
    {
        return crate::state::settings::providers::retry_provider_diagnostic_report(state, modal);
    }
    let matches_report = matches!(
        &modal.subview,
        SettingsSubView::ReportView { title, .. } if title.starts_with("诊断报告")
    );
    if !matches_report {
        return Vec::new();
    }
    start_diagnostics(state, modal)
}

fn export_dir() -> PathBuf {
    let opencode = PathBuf::from("/tmp/opencode");
    if opencode.is_dir() {
        return opencode;
    }
    std::env::var_os("TMPDIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

fn write_report_file(dir: &std::path::Path, title: &str, body: &str) -> std::io::Result<PathBuf> {
    use std::io::Write;

    fs::create_dir_all(dir)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let mut text = String::new();
    text.push_str(title);
    text.push('\n');
    text.push_str(&"=".repeat(title.chars().count().max(4)));
    text.push_str("\n\n");
    text.push_str(body);
    if !text.ends_with('\n') {
        text.push('\n');
    }

    let candidates = [
        dir.join(format!("ait-tui-diagnostics-{stamp}.txt")),
        dir.join(format!(
            "ait-tui-diagnostics-{stamp}-{}.txt",
            std::process::id()
        )),
        dir.join(format!(
            "ait-tui-diagnostics-{stamp}-{}-{}.txt",
            std::process::id(),
            uuid::Uuid::new_v4()
        )),
    ];
    for path in candidates {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(mut file) => {
                if let Err(err) = file.write_all(text.as_bytes()).and_then(|()| file.sync_all()) {
                    drop(file);
                    let _ = fs::remove_file(&path);
                    return Err(err);
                }
                return Ok(path);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not allocate unique diagnostics report filename",
    ))
}

pub fn export_report_text(state: &mut AppState, title: &str, body: &str) -> Vec<Action> {
    if body.trim().is_empty() {
        state.status_message = "暂无诊断报告可导出".to_owned();
        return Vec::new();
    }
    let dir = export_dir();
    match write_report_file(&dir, title, body) {
        Ok(path) => {
            state.status_message = format!("诊断报告已导出：{}", path.display());
        }
        Err(error) => {
            state.status_message = format!("导出诊断报告失败：{error}");
        }
    }
    Vec::new()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ClickKind, InputMode, SettingsPaneFocus};
    use crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use serde_json::json;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn key_ctrl(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::CONTROL)
    }

    fn input_key(state: &mut AppState, code: KeyCode) -> Vec<Action> {
        crate::ui::input::handle_key(state, key(code))
    }

    fn input_ctrl(state: &mut AppState, code: KeyCode) -> Vec<Action> {
        crate::ui::input::handle_key(state, key_ctrl(code))
    }

    fn host_caps() -> Vec<String> {
        vec![
            DAEMON_CONFIG_GET,
            DAEMON_CONFIG_SET,
            DAEMON_CONFIG_RELOAD,
            DAEMON_GET_STATUS,
            DIAGNOSTICS_REQUEST,
            SERVER_RESTART,
            SESSION_EVENTS_SUBSCRIBE,
            SERVER_STATUS_SUBSCRIBE,
            "workspace.list.request",
            "agent.list.request",
            "provider.usage.list.request",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    fn connect_host(
        state: &mut AppState,
        host_id: &str,
        label: Option<&str>,
        caps: Vec<String>,
    ) -> Vec<Action> {
        if host_id != LOCAL_HOST_ID
            && let Some(label) = label
            && !state.hosts.iter().any(|host| host.id == host_id)
        {
            state.hosts.push(HostInfo {
                id: host_id.to_owned(),
                label: label.to_owned(),
                server_id: format!("srv-{host_id}"),
                version: Some("0.3.25".to_owned()),
            });
        }
        state.on_client_event(crate::client::ClientEvent::Connected {
            host_id: host_id.to_owned(),
            url: label.unwrap_or("ws://local").to_owned(),
            server_info: json!({
                "version": "0.3.25",
                "server_id": format!("srv-{host_id}"),
                "features": [],
                "implemented_capabilities": caps,
            }),
            connection_id: format!("conn-{host_id}"),
            negotiated_capabilities: Vec::new(),
        })
    }

    fn sample_config() -> Value {
        json!({
            "mcp": {"enabled": true, "injectIntoAgents": true, "acceptPeers": false},
            "browserTools": {"enabled": false},
            "providers": {},
            "metadataGeneration": {"providers": []},
            "autoArchiveAfterMerge": false,
            "gitWorktreeSubcommand": "worktree",
            "appendSystemPrompt": "",
            "backgroundAgentNotifications": true,
            "promptSuggestions": true
        })
    }

    fn cfg_result(config: Value) -> Value {
        json!({ "config": config })
    }

    fn deliver_config(state: &mut AppState, host_id: &str, config: Value) {
        state.on_rpc_result_for_host(DAEMON_CONFIG_GET, cfg_result(config), host_id);
    }

    fn open_settings(state: &mut AppState) {
        state.modal = Some(Modal::Settings(Box::default()));
    }

    fn select_section(state: &mut AppState, section: SettingsSectionId) {
        if let Some(Modal::Settings(modal)) = &mut state.modal {
            modal.section = section;
        }
    }

    fn rows_for(state: &AppState, section: SettingsSectionId) -> Vec<SettingRowSpec> {
        section_rows(state, section)
    }

    fn row<'a>(rows: &'a [SettingRowSpec], id: &str) -> &'a SettingRowSpec {
        rows.iter()
            .find(|row| row.id.as_str() == id)
            .unwrap_or_else(|| panic!("missing row {id}"))
    }

    fn send_set_change(
        state: &mut AppState,
        id: &str,
        section: SettingsSectionId,
        value: SettingValue,
    ) -> Vec<Action> {
        state.apply_setting_change(SettingChange {
            item_id: SettingItemId::from(id),
            section,
            value,
        })
    }

    fn connected_local_with_config() -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.connection = crate::state::ConnectionStatus::Connected {
            version: "0.3.25".to_owned(),
        };
        let actions = connect_host(&mut state, LOCAL_HOST_ID, None, host_caps());
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == SESSION_EVENTS_SUBSCRIBE
                    && params["events"] == json!(["status.daemon_config_changed"])
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == SERVER_STATUS_SUBSCRIBE
        )));
        deliver_config(&mut state, LOCAL_HOST_ID, sample_config());
        state
    }

    #[test]
    fn connected_subscribes_only_when_capabilities_declared_and_old_daemon_is_quiet() {
        let mut old = AppState::new("ws://test/v1/ws".to_owned());
        let actions = connect_host(
            &mut old,
            LOCAL_HOST_ID,
            None,
            vec![
                "workspace.list.request".to_owned(),
                "agent.list.request".to_owned(),
            ],
        );
        assert!(
            actions.iter().all(|action| !matches!(
                action,
                Action::Rpc(crate::state::RpcRequest { method, .. })
                    if method == SESSION_EVENTS_SUBSCRIBE || method == SERVER_STATUS_SUBSCRIBE
            )),
            "old daemon should not receive unsupported subscriptions"
        );
        assert!(rows_for(&old, SettingsSectionId::HostAgents)
            .iter()
            .any(|row| matches!(&row.control, SettingControl::ReadOnly { value } if value.contains("请升级 aitd"))));
        let modal = SettingsModal {
            section: SettingsSectionId::HostOverview,
            ..Default::default()
        };
        old.modal = Some(Modal::Settings(Box::new(modal)));
        assert!(ensure_section_loaded(&mut old).is_empty());
    }

    #[test]
    fn minimal_patches_for_agent_workspace_and_formatting() {
        let mut state = connected_local_with_config();
        let actions = send_set_change(
            &mut state,
            ID_AGENTS_INJECT_TOOLS,
            SettingsSectionId::HostAgents,
            SettingValue::Bool(false),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == DAEMON_CONFIG_SET
                    && params["config"] == json!({"mcp": {"injectIntoAgents": false}})
        ));
        let cache = state.host_settings.cache(LOCAL_HOST_ID).unwrap();
        assert!(cache.saving.contains(ID_AGENTS_INJECT_TOOLS));
        assert_eq!(
            cache.config.as_ref().unwrap().mcp_inject_into_agents,
            Some(false)
        );
        // Response replaces config and clears saving.
        state.on_rpc_result_for_host(
            DAEMON_CONFIG_SET,
            cfg_result(json!({
                "mcp": {"enabled": true, "injectIntoAgents": false, "acceptPeers": false},
                "autoArchiveAfterMerge": false,
                "gitWorktreeSubcommand": "worktree",
                "appendSystemPrompt": ""
            })),
            LOCAL_HOST_ID,
        );
        let cache = state.host_settings.cache(LOCAL_HOST_ID).unwrap();
        assert!(!cache.saving.contains(ID_AGENTS_INJECT_TOOLS));
        assert_eq!(
            cache.config.as_ref().unwrap().mcp_inject_into_agents,
            Some(false)
        );

        let actions = send_set_change(
            &mut state,
            ID_AGENTS_ACCEPT_PEERS,
            SettingsSectionId::HostAgents,
            SettingValue::Bool(true),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { params, .. })]
                if params["config"] == json!({"mcp": {"acceptPeers": true}})
        ));

        let actions = send_set_change(
            &mut state,
            ID_AGENTS_SYSTEM_PROMPT,
            SettingsSectionId::HostAgents,
            SettingValue::Text("You are helpful".to_owned()),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { params, .. })]
                if params["config"] == json!({"appendSystemPrompt": "You are helpful"})
        ));

        let actions = send_set_change(
            &mut state,
            ID_AGENTS_BACKGROUND_NOTIFICATIONS,
            SettingsSectionId::HostAgents,
            SettingValue::Bool(false),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { params, .. })]
                if params["config"] == json!({"backgroundAgentNotifications": false})
        ));

        let actions = send_set_change(
            &mut state,
            ID_WORKSPACES_AUTO_ARCHIVE,
            SettingsSectionId::HostWorkspaces,
            SettingValue::Bool(true),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { params, .. })]
                if params["config"] == json!({"autoArchiveAfterMerge": true})
        ));
    }

    #[test]
    fn hide_when_absent_and_worktree_validation() {
        let mut state = connected_local_with_config();
        deliver_config(
            &mut state,
            LOCAL_HOST_ID,
            json!({
                "mcp": {"injectIntoAgents": true},
                "autoArchiveAfterMerge": false,
                "appendSystemPrompt": ""
            }),
        );
        let agent_rows = rows_for(&state, SettingsSectionId::HostAgents);
        assert!(
            agent_rows
                .iter()
                .all(|row| row.id.as_str() != ID_AGENTS_BACKGROUND_NOTIFICATIONS)
        );
        assert!(
            agent_rows
                .iter()
                .all(|row| row.id.as_str() != ID_AGENTS_PROMPT_SUGGESTIONS)
        );
        assert!(
            agent_rows
                .iter()
                .any(|row| row.id.as_str() == ID_AGENTS_ACCEPT_PEERS)
        );
        let workspace_rows = rows_for(&state, SettingsSectionId::HostWorkspaces);
        assert!(
            workspace_rows
                .iter()
                .all(|row| row.id.as_str() != ID_WORKSPACES_WORKTREE_SUBCOMMAND)
        );

        // Restore worktree subcommand and reject invalid values before RPC.
        deliver_config(&mut state, LOCAL_HOST_ID, sample_config());
        let actions = send_set_change(
            &mut state,
            ID_WORKSPACES_WORKTREE_SUBCOMMAND,
            SettingsSectionId::HostWorkspaces,
            SettingValue::Text("bad cmd!".to_owned()),
        );
        assert!(actions.is_empty());
        assert!(state.status_message.contains("无效"));
        let rows = rows_for(&state, SettingsSectionId::HostWorkspaces);
        assert!(
            row(&rows, ID_WORKSPACES_WORKTREE_SUBCOMMAND)
                .error
                .is_some()
        );

        let actions = send_set_change(
            &mut state,
            ID_WORKSPACES_WORKTREE_SUBCOMMAND,
            SettingsSectionId::HostWorkspaces,
            SettingValue::Text("  cow  ".to_owned()),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { params, .. })]
                if params["config"] == json!({"gitWorktreeSubcommand": "cow"})
        ));
    }

    #[test]
    fn optimistic_failure_rolls_back_and_forbidden_message_is_clear() {
        let mut state = connected_local_with_config();
        let action = send_set_change(
            &mut state,
            ID_AGENTS_ACCEPT_PEERS,
            SettingsSectionId::HostAgents,
            SettingValue::Bool(true),
        )
        .pop()
        .expect("set action");
        let (request_id, host_id) = match &action {
            Action::Rpc(request) => (request.request_id.clone(), request.host_id.clone()),
            _ => panic!("expected rpc"),
        };
        assert_eq!(
            state
                .host_settings
                .cache(LOCAL_HOST_ID)
                .unwrap()
                .config
                .as_ref()
                .unwrap()
                .mcp_accept_peers,
            Some(true)
        );
        let actions = state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id,
            method: DAEMON_CONFIG_SET.to_owned(),
            request_id: Some(request_id),
            code: "forbidden".to_owned(),
            message: "admin required".to_owned(),
        });
        assert!(actions.is_empty());
        let cache = state.host_settings.cache(LOCAL_HOST_ID).unwrap();
        assert_eq!(
            cache.config.as_ref().unwrap().mcp_accept_peers,
            Some(false),
            "optimistic value rolls back"
        );
        assert!(!cache.saving.contains(ID_AGENTS_ACCEPT_PEERS));
        let error = cache.row_errors.get(ID_AGENTS_ACCEPT_PEERS).unwrap();
        assert!(error.contains("无权修改该主机配置"), "{error}");
        assert!(cache.failed_changes.contains_key(ID_AGENTS_ACCEPT_PEERS));

        // `r` on the failed row retries the original desired change.
        let mut modal = SettingsModal {
            section: SettingsSectionId::HostAgents,
            ..Default::default()
        };
        let actions = retry_or_refresh(&mut state, &mut modal, Some(ID_AGENTS_ACCEPT_PEERS));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == DAEMON_CONFIG_SET
                    && params["config"] == json!({"mcp": {"acceptPeers": true}})
        ));
    }

    #[test]
    fn multi_host_routing_and_realtime_event_isolated() {
        let mut state = connected_local_with_config();
        let _conn_actions = connect_host(&mut state, "node-remote", Some("Remote"), host_caps());
        deliver_config(
            &mut state,
            "node-remote",
            json!({
                "mcp": {"injectIntoAgents": true, "acceptPeers": true},
                "autoArchiveAfterMerge": false,
                "gitWorktreeSubcommand": "worktree",
                "appendSystemPrompt": "remote",
                "backgroundAgentNotifications": false,
                "promptSuggestions": false
            }),
        );
        assert_eq!(
            state
                .host_settings
                .cache("node-remote")
                .unwrap()
                .config
                .as_ref()
                .unwrap()
                .mcp_accept_peers,
            Some(true)
        );
        assert_eq!(
            state
                .host_settings
                .cache(LOCAL_HOST_ID)
                .unwrap()
                .config
                .as_ref()
                .unwrap()
                .mcp_accept_peers,
            Some(false)
        );

        // HostPicker cycles to the remote host and reloads its config.
        let mut modal = SettingsModal {
            section: SettingsSectionId::HostAgents,
            ..Default::default()
        };
        let actions = cycle_selected_host(&mut state, &mut modal);
        assert_eq!(selected_host_id(&state), "node-remote");
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { host_id, method, .. })]
                if host_id == "node-remote" && method == DAEMON_CONFIG_GET
        ));

        // Remote patch routes to remote host id only.
        let actions = send_set_change(
            &mut state,
            ID_AGENTS_PROMPT_SUGGESTIONS,
            SettingsSectionId::HostAgents,
            SettingValue::Bool(true),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { host_id, method, params, .. })]
                if host_id == "node-remote"
                    && method == DAEMON_CONFIG_SET
                    && params["config"] == json!({"promptSuggestions": true})
        ));

        // Realtime event updates only remote cache.
        state.on_event_for_host(
            DAEMON_CONFIG_CHANGED_EVENT,
            &json!({
                "status": "daemon_config_changed",
                "config": {
                    "mcp": {"injectIntoAgents": false, "acceptPeers": true},
                    "backgroundAgentNotifications": false,
                    "promptSuggestions": false,
                    "appendSystemPrompt": "from-other-client",
                    "autoArchiveAfterMerge": true,
                    "gitWorktreeSubcommand": "cow"
                }
            }),
            "node-remote",
        );
        let remote = state.host_settings.cache("node-remote").unwrap();
        assert_eq!(
            remote
                .config
                .as_ref()
                .unwrap()
                .append_system_prompt
                .as_deref(),
            Some("from-other-client")
        );
        assert_eq!(
            remote.config.as_ref().unwrap().auto_archive_after_merge,
            Some(true)
        );
        let local = state.host_settings.cache(LOCAL_HOST_ID).unwrap();
        assert_eq!(
            local
                .config
                .as_ref()
                .unwrap()
                .append_system_prompt
                .as_deref(),
            Some("")
        );
        assert_eq!(
            local.config.as_ref().unwrap().auto_archive_after_merge,
            Some(false)
        );

        // About/diagnostics sections keep local behavior rows plus host rows.
        let diag_rows = state.settings_rows_for_section(SettingsSectionId::Diagnostics);
        assert!(
            diag_rows
                .iter()
                .any(|row| row.id.as_str() == "diagnostics.client_version")
        );
        assert!(
            diag_rows
                .iter()
                .any(|row| row.id.as_str() == ID_DIAGNOSTICS_RUN)
        );
    }

    #[test]
    fn realtime_event_does_not_overwrite_editing_draft() {
        let mut state = connected_local_with_config();
        open_settings(&mut state);
        select_section(&mut state, SettingsSectionId::HostAgents);
        // Open system prompt multiline editor via keyboard.
        let rows = state.settings_rows_for_section(SettingsSectionId::HostAgents);
        let target = rows
            .iter()
            .position(|row| row.id.as_str() == ID_AGENTS_SYSTEM_PROMPT)
            .unwrap();
        if let Some(Modal::Settings(modal)) = &mut state.modal {
            modal.focus = SettingsPaneFocus::Detail;
            modal.detail_selected = target;
        }
        let _ = input_key(&mut state, KeyCode::Enter);
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal))
                if matches!(modal.subview, SettingsSubView::MultilineEdit { ref item_id, .. } if item_id.as_str() == ID_AGENTS_SYSTEM_PROMPT)
        ));
        for ch in "draft".chars() {
            let _ = input_key(&mut state, KeyCode::Char(ch));
        }
        // Another client changes the persisted baseline while editing.
        state.on_event(
            DAEMON_CONFIG_CHANGED_EVENT,
            &json!({
                "status": "daemon_config_changed",
                "config": {
                    "mcp": {"injectIntoAgents": true, "acceptPeers": false},
                    "backgroundAgentNotifications": false,
                    "promptSuggestions": false,
                    "appendSystemPrompt": "remote-change",
                    "autoArchiveAfterMerge": false,
                    "gitWorktreeSubcommand": "worktree"
                }
            }),
        );
        assert_eq!(
            state
                .host_settings
                .cache(LOCAL_HOST_ID)
                .unwrap()
                .config
                .as_ref()
                .unwrap()
                .append_system_prompt
                .as_deref(),
            Some("remote-change")
        );
        match &state.modal {
            Some(Modal::Settings(modal)) => match &modal.subview {
                SettingsSubView::MultilineEdit { input, .. } => {
                    assert_eq!(input.text(), "draft");
                }
                other => panic!("expected multiline draft, got {other:?}"),
            },
            _ => panic!("settings modal closed"),
        }
    }

    #[test]
    fn restart_requires_confirmation_and_diagnostics_report_copy_export_retry() {
        let mut state = connected_local_with_config();
        open_settings(&mut state);
        select_section(&mut state, SettingsSectionId::HostOverview);
        // Entering overview loads daemon status once.
        assert!(ensure_section_loaded(&mut state).iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == DAEMON_GET_STATUS
        )));
        let rows = state.settings_rows_for_section(SettingsSectionId::HostOverview);
        let restart_index = rows
            .iter()
            .position(|row| row.id.as_str() == ID_OVERVIEW_RESTART)
            .unwrap();
        if let Some(Modal::Settings(modal)) = &mut state.modal {
            modal.focus = SettingsPaneFocus::Detail;
            modal.detail_selected = restart_index;
        }
        // First Enter opens confirmation without sending RPC.
        let actions = input_key(&mut state, KeyCode::Enter);
        assert!(actions.iter().all(|action| !matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == SERVER_RESTART
        )));
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal)) if matches!(modal.subview, SettingsSubView::Confirm { action: crate::state::SettingsConfirmAction::RestartDaemon, .. })
        ));
        // Esc cancels and does not send.
        let _ = input_key(&mut state, KeyCode::Esc);
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal)) if matches!(modal.subview, SettingsSubView::None)
        ));
        // Confirm with y sends server.restart.request.
        let _ = input_key(&mut state, KeyCode::Enter);
        let actions = input_key(&mut state, KeyCode::Char('y'));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { host_id, method, params, .. })]
                if host_id == LOCAL_HOST_ID
                    && method == SERVER_RESTART
                    && params["reason"] == "ait-tui settings"
        ));
        assert!(
            state
                .host_settings
                .cache(LOCAL_HOST_ID)
                .unwrap()
                .restart_inflight
        );

        // Diagnostics action opens ReportView and sends diagnostics.request.
        let mut state = connected_local_with_config();
        open_settings(&mut state);
        select_section(&mut state, SettingsSectionId::Diagnostics);
        let rows = state.settings_rows_for_section(SettingsSectionId::Diagnostics);
        let run_index = rows
            .iter()
            .position(|row| row.id.as_str() == ID_DIAGNOSTICS_RUN)
            .unwrap();
        if let Some(Modal::Settings(modal)) = &mut state.modal {
            modal.focus = SettingsPaneFocus::Detail;
            modal.detail_selected = run_index;
        }
        let actions = input_key(&mut state, KeyCode::Enter);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { host_id, method, .. })]
                if host_id == LOCAL_HOST_ID && method == DIAGNOSTICS_REQUEST
        ));
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal))
                if matches!(&modal.subview, SettingsSubView::ReportView { loading: true, .. })
        ));
        state.on_rpc_result_for_host(
            DIAGNOSTICS_REQUEST,
            json!({"diagnostic": "ait-tui diagnostics\nok"}),
            LOCAL_HOST_ID,
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal))
                if matches!(&modal.subview, SettingsSubView::ReportView { loading: false, body, error: None, .. } if body.contains("ok"))
        ));
        // Ctrl+Y copies the report body.
        let actions = input_ctrl(&mut state, KeyCode::Char('y'));
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text.contains("ait-tui diagnostics")
        ));
        // Error + retry via r reissues diagnostics.request.
        let mut state2 = connected_local_with_config();
        open_settings(&mut state2);
        select_section(&mut state2, SettingsSectionId::Diagnostics);
        let mut modal = match state2.modal.take() {
            Some(Modal::Settings(modal)) => *modal,
            _ => unreachable!(),
        };
        modal.subview = SettingsSubView::ReportView {
            title: report_title("Local"),
            body: String::new(),
            scroll: 0,
            loading: false,
            error: Some("boom".to_owned()),
        };
        let actions = retry_diagnostics_report(&mut state2, &mut modal);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { method, .. })] if method == DIAGNOSTICS_REQUEST
        ));
        assert!(matches!(
            modal.subview,
            SettingsSubView::ReportView {
                loading: true,
                error: None,
                ..
            }
        ));
    }

    #[test]
    fn reload_status_and_online_disable_paths() {
        let mut state = connected_local_with_config();
        let actions = send_set_change(
            &mut state,
            ID_OVERVIEW_RELOAD,
            SettingsSectionId::HostOverview,
            SettingValue::Action,
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { host_id, method, .. })]
                if host_id == LOCAL_HOST_ID && method == DAEMON_CONFIG_RELOAD
        ));
        state.on_rpc_result_for_host(
            DAEMON_CONFIG_RELOAD,
            json!({
                "appliedPaths": ["mcp.acceptPeers"],
                "restartRequiredPaths": ["relay.enabled"],
                "overrideControlledPaths": []
            }),
            LOCAL_HOST_ID,
        );
        let rows = rows_for(&state, SettingsSectionId::HostOverview);
        assert!(
            row(&rows, ID_OVERVIEW_RELOAD_APPLIED).control
                == SettingControl::ReadOnly {
                    value: "mcp.acceptPeers".to_owned()
                }
        );
        assert!(
            row(&rows, ID_OVERVIEW_RELOAD_RESTART).control
                == SettingControl::ReadOnly {
                    value: "relay.enabled".to_owned()
                }
        );

        // Disconnect disables host actions and shows offline rows.
        state.on_client_event(crate::client::ClientEvent::Disconnected {
            host_id: LOCAL_HOST_ID.to_owned(),
            reason: "gone".to_owned(),
        });
        let rows = rows_for(&state, SettingsSectionId::HostOverview);
        assert!(
            row(&rows, ID_OVERVIEW_OFFLINE).control
                == SettingControl::ReadOnly {
                    value: "主机 Local 当前离线，连接恢复后可管理该主机设置".to_owned()
                }
        );
        assert!(!row(&rows, ID_OVERVIEW_RELOAD).enabled);
        assert!(!row(&rows, ID_OVERVIEW_RESTART).enabled);
        assert!(
            rows_for(&state, SettingsSectionId::HostAgents)
                .iter()
                .any(|row| row.id.as_str().ends_with(".offline"))
        );

        // Host picker with one host is inert; `H` with two cycles.
        let mut modal = SettingsModal::default();
        assert!(cycle_selected_host(&mut state, &mut modal).is_empty());
    }

    #[test]
    fn export_writes_report_to_directory() {
        let dir =
            std::env::temp_dir().join(format!("ait-tui-diag-export-{}", uuid::Uuid::new_v4()));
        let path = write_report_file(&dir, "诊断报告 · Local", "body line").unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("诊断报告 · Local"));
        assert!(content.contains("body line"));
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("ait-tui-diagnostics-")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_picker_nav_label_uses_selected_host_and_version() {
        let mut state = connected_local_with_config();
        connect_host(&mut state, "node-remote", Some("Remote"), host_caps());
        assert!(host_picker_label(&state).contains("Local"));
        state.host_settings.selected_host_id = Some("node-remote".to_owned());
        let label = host_picker_label(&state);
        assert!(
            label.contains("Remote") && label.contains("0.3.25"),
            "{label}"
        );
    }

    #[test]
    fn input_mode_draft_and_focus_preserved_when_switching_host_picker_hotkey() {
        let mut state = connected_local_with_config();
        connect_host(&mut state, "node-remote", Some("Remote"), host_caps());
        state.mode = InputMode::Insert;
        state.composer.set_text("draft");
        open_settings(&mut state);
        select_section(&mut state, SettingsSectionId::HostAgents);
        if let Some(Modal::Settings(modal)) = &mut state.modal {
            modal.focus = SettingsPaneFocus::Nav;
        }
        let actions = input_key(&mut state, KeyCode::Char('H'));
        assert_eq!(selected_host_id(&state), "node-remote");
        assert_eq!(state.mode, InputMode::Insert);
        assert_eq!(state.composer.text(), "draft");
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { host_id, method, .. })
                if host_id == "node-remote" && method == DAEMON_CONFIG_GET
        )));
    }

    #[test]
    fn selected_host_defaults_to_workspace_host_then_local() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        connect_host(&mut state, "node-remote", Some("Remote"), host_caps());
        assert_eq!(selected_host_id(&state), LOCAL_HOST_ID);
        let workspace = crate::client::protocol::Workspace {
            id: "wks-remote".to_owned(),
            host_id: "node-remote".to_owned(),
            ..Default::default()
        };
        state.workspaces.push(workspace);
        state.selected_workspace = Some("wks-remote".to_owned());
        assert_eq!(selected_host_id(&state), "node-remote");
        state.selected_workspace = None;
        assert_eq!(selected_host_id(&state), LOCAL_HOST_ID);
    }

    #[test]
    fn host_picker_click_cycles_to_next_host_and_renders_host_group() {
        let mut state = connected_local_with_config();
        connect_host(&mut state, "node-remote", Some("Remote"), host_caps());
        state.host_settings.selected_host_id = Some(LOCAL_HOST_ID.to_owned());
        open_settings(&mut state);
        select_section(&mut state, SettingsSectionId::HostOverview);
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).unwrap();
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut state))
            .unwrap();
        let modal_rect = state.layout.modal.as_ref().expect("modal layout").rect;
        let mut found = None;
        'outer: for y in modal_rect.y..modal_rect.y + modal_rect.height {
            for x in modal_rect.x..modal_rect.x + modal_rect.width {
                let pos = ratatui::layout::Position::new(x, y);
                if let Some(target) = state.layout.hit_map.hit_test(pos, true)
                    && target.kind == ClickKind::SettingsHostPicker
                {
                    found = Some((x, y));
                    break 'outer;
                }
            }
        }
        let (x, y) = found.expect("host picker hit target");
        let actions = crate::ui::input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: x,
                row: y,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert_eq!(selected_host_id(&state), "node-remote");
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { host_id, method, .. })
                if host_id == "node-remote" && method == DAEMON_CONFIG_GET
        )));
    }

    #[test]
    fn entering_host_section_loads_config_and_status_and_retries_load_error() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.connection = crate::state::ConnectionStatus::Connected {
            version: "0.3.25".to_owned(),
        };
        let _ = connect_host(&mut state, LOCAL_HOST_ID, None, host_caps());
        open_settings(&mut state);
        select_section(&mut state, SettingsSectionId::HostOverview);
        let actions = ensure_section_loaded(&mut state);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == DAEMON_CONFIG_GET
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == DAEMON_GET_STATUS
        )));
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal)) if modal.loading
        ));
        // First load fails -> inline error card; `r` retries.
        let get_request = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(crate::state::RpcRequest {
                    request_id, method, ..
                }) if method == DAEMON_CONFIG_GET => Some(request_id.clone()),
                _ => None,
            })
            .unwrap();
        let _ = state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: DAEMON_CONFIG_GET.to_owned(),
            request_id: Some(get_request),
            code: "daemon_io".to_owned(),
            message: "config unreadable".to_owned(),
        });
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal))
                if modal.load_error.as_deref() == Some("config unreadable")
        ));
        let mut modal = match state.modal.take() {
            Some(Modal::Settings(modal)) => *modal,
            _ => unreachable!(),
        };
        let actions = retry_or_refresh(&mut state, &mut modal, None);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == DAEMON_CONFIG_GET
        )));
        assert!(modal.load_error.is_none());
        state.modal = Some(Modal::Settings(Box::new(modal)));
        sync_modal_state(&mut state);
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal)) if modal.loading && modal.load_error.is_none()
        ));
    }

    #[test]
    fn diagnostics_report_combines_local_environment_with_daemon_report() {
        let mut state = connected_local_with_config();
        open_settings(&mut state);
        select_section(&mut state, SettingsSectionId::Diagnostics);
        let mut modal = SettingsModal {
            section: SettingsSectionId::Diagnostics,
            ..Default::default()
        };
        let actions = start_diagnostics(&mut state, &mut modal);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(crate::state::RpcRequest { method, .. })] if method == DIAGNOSTICS_REQUEST
        ));
        state.modal = Some(Modal::Settings(Box::new(modal)));
        state.on_rpc_result_for_host(
            DIAGNOSTICS_REQUEST,
            json!({"diagnostic": "daemon-report-body"}),
            LOCAL_HOST_ID,
        );
        let report = state
            .host_settings
            .cache(LOCAL_HOST_ID)
            .unwrap()
            .diagnostics
            .clone()
            .unwrap();
        assert!(report.contains("Ait 应用诊断"), "{report}");
        assert!(report.contains("ait-tui v"), "{report}");
        assert!(report.contains("daemon-report-body"), "{report}");
        assert!(report.contains("TERM"), "{report}");
    }

    #[test]
    fn refresh_failure_with_cache_keeps_rows_and_shows_retry_error_row() {
        let mut state = connected_local_with_config();
        open_settings(&mut state);
        select_section(&mut state, SettingsSectionId::HostAgents);
        let action = request_config_get_action(&mut state, LOCAL_HOST_ID).expect("refresh action");
        let request_id = match &action {
            Action::Rpc(request) => request.request_id.clone(),
            _ => unreachable!(),
        };
        let _ = state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: DAEMON_CONFIG_GET.to_owned(),
            request_id: Some(request_id),
            code: "daemon_io".to_owned(),
            message: "refresh failed".to_owned(),
        });
        let rows = rows_for(&state, SettingsSectionId::HostAgents);
        let error_row = row(&rows, "host.agents.refresh_error");
        assert_eq!(error_row.error.as_deref(), Some("refresh failed"));
        assert!(
            rows.iter()
                .any(|row| row.id.as_str() == ID_AGENTS_INJECT_TOOLS)
        );
    }

    #[test]
    fn write_report_file_uses_exclusive_0600_and_avoids_symlink_overwrite() {
        let dir = std::env::temp_dir().join(format!(
            "ait-tui-diag-sec-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let path1 = write_report_file(&dir, "Diag", "body-1").expect("first write");
        assert!(path1.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path1).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "diagnostics export should be 0600");
        }
        // Calling again in the same second must pick a unique file instead of overwriting.
        let path2 = write_report_file(&dir, "Diag", "body-2").expect("second write");
        assert_ne!(path1, path2);
        assert!(fs::read_to_string(&path1).unwrap().contains("body-1"));
        assert!(fs::read_to_string(&path2).unwrap().contains("body-2"));
        let _ = fs::remove_dir_all(&dir);
    }
}
