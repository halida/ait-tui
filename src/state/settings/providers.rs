//! P1 host metadata generation, provider snapshot/management/diagnostic and
//! multi-host usage settings.
//!
//! All RPCs are routed to the selected HostPicker host and gated by that
//! host's negotiated capabilities/features. Provider enable/disable and
//! metadata selection reuse the host config optimistic-patch path from
//! `state::settings::host` (minimal patches + rollback + hideWhenAbsent).
//! The preferred-model selector reuses `ModelSelectorState` and the shared
//! per-host `bot_catalog_cache`.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::client::protocol::{
    ModelsResult, ProviderDiagnosticResult, ProviderInfo, ProviderSnapshotEntry,
    ProviderSnapshotResult,
};
use crate::settings::{
    SelectOption, SettingChange, SettingControl, SettingItemId, SettingRowSpec, SettingValue,
    SettingsSectionId,
};
use crate::state::settings::host;
use crate::state::{
    Action, AppState, Modal, ModelSelectorState, RequestKind, SettingsModal, SettingsSubView,
    effective_host_id,
};
use crate::usage::{self, UsageDisplayAs, UsageLedgerSummary, UsageListResult, UsageRange};

pub const PROVIDER_SNAPSHOT_GET: &str = "provider.snapshot.get.request";
pub const PROVIDER_SNAPSHOT_REFRESH: &str = "provider.snapshot.refresh.request";
pub const PROVIDER_DIAGNOSTIC: &str = "provider.diagnostic.request";
pub const PROVIDER_SNAPSHOT_UPDATE_EVENT: &str = "provider.snapshot.update";

pub const ID_METADATA_TARGET: &str = "host.metadata.target";
pub const ID_METADATA_LOADING: &str = "host.metadata.loading";
pub const ID_METADATA_SELECTION: &str = "host.metadata.selection";
pub const ID_METADATA_MODEL: &str = "host.metadata.model";
pub const ID_METADATA_CATALOG_LOAD: &str = "host.metadata.catalog_load";
pub const ID_METADATA_UNSUPPORTED: &str = "host.metadata.unsupported";

pub const ID_PROVIDERS_TARGET: &str = "host.providers.target";
pub const ID_PROVIDERS_REFRESH: &str = "host.providers.refresh";
pub const ID_PROVIDERS_LOADING: &str = "host.providers.loading";
pub const ID_PROVIDERS_LOAD_ERROR: &str = "host.providers.load_error";
pub const ID_PROVIDERS_UNSUPPORTED: &str = "host.providers.unsupported";
pub const ID_PROVIDERS_OFFLINE: &str = "host.providers.offline";
pub const ID_PROVIDERS_EMPTY: &str = "host.providers.empty";
pub const ID_PROVIDER_PREFIX: &str = "host.providers.item.";

pub const ID_USAGE_TARGET: &str = "host.usage.target";
pub const ID_USAGE_UNSUPPORTED: &str = "host.usage.unsupported";
pub const ID_USAGE_OFFLINE: &str = "host.usage.offline";
pub const ID_USAGE_LIST_SUMMARY: &str = "host.usage.list_summary";
pub const ID_USAGE_REFRESH: &str = "host.usage.refresh";
pub const ID_USAGE_LEDGER_RANGE: &str = "host.usage.ledger_range";
pub const ID_USAGE_LEDGER_SUMMARY: &str = "host.usage.ledger_summary";
pub const ID_USAGE_LEDGER_REFRESH: &str = "host.usage.ledger_refresh";
pub const ID_USAGE_LEDGER_UNSUPPORTED: &str = "host.usage.ledger_unsupported";
pub const ID_USAGE_OPEN: &str = "host.usage.open";

const MODEL_CHOICE_SEPARATOR: char = '\u{1e}';

fn encode_model_choice(provider: &str, model: &str) -> String {
    format!("{provider}{MODEL_CHOICE_SEPARATOR}{model}")
}

fn decode_model_choice(value: &str) -> Option<(String, String)> {
    let (provider, model) = value.split_once(MODEL_CHOICE_SEPARATOR)?;
    if provider.trim().is_empty() {
        return None;
    }
    Some((provider.to_owned(), model.to_owned()))
}

#[derive(Debug, Clone, Default)]
pub struct ProviderHostCache {
    pub snapshot_entries: Option<Vec<ProviderSnapshotEntry>>,
    pub snapshot_loading: bool,
    pub snapshot_refreshing: bool,
    pub snapshot_refresh_inflight: bool,
    pub snapshot_error: Option<String>,
    pub snapshot_refresh_error: Option<String>,
    pub snapshot_revision: Option<u64>,
    pub snapshot_generation: Option<String>,

    pub diagnostics: std::collections::HashMap<String, String>,
    pub diagnostic_errors: std::collections::HashMap<String, String>,
    pub diagnostic_loading: HashSet<String>,
    pub diagnostic_target: Option<String>,

    pub catalog_providers: Vec<ProviderInfo>,
    pub catalog_loaded: bool,
    pub catalog_loading: bool,
    pub catalog_error: Option<String>,
    pub catalog_pending_models: HashSet<String>,
    pub catalog_force_models: bool,

    pub metadata_draft_preferred: bool,

    pub usage_list: Option<UsageListResult>,
    pub usage_loading: bool,
    pub usage_refreshing: bool,
    pub usage_error: Option<String>,
    pub usage_range: UsageRange,
    pub usage_ledger: Option<UsageLedgerSummary>,
    pub ledger_loading: bool,
    pub ledger_error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ProviderSettingsState {
    pub hosts: std::collections::HashMap<String, ProviderHostCache>,
}

impl ProviderSettingsState {
    pub fn cache(&self, host_id: &str) -> Option<&ProviderHostCache> {
        self.hosts.get(effective_host_id(host_id))
    }

    pub fn cache_mut(&mut self, host_id: &str) -> &mut ProviderHostCache {
        self.hosts
            .entry(effective_host_id(host_id).to_owned())
            .or_default()
    }
}

fn host_feature_disabled(state: &AppState, host_id: &str, feature: &str) -> bool {
    let disabled = format!("{feature}=false");
    state
        .host_registry
        .features(host_id)
        .iter()
        .any(|item| item == &disabled)
}

pub fn provider_configuration_readonly(state: &AppState, host_id: &str) -> bool {
    host_feature_disabled(state, host_id, "providerConfiguration")
}

fn snapshot_supported(state: &AppState, host_id: &str) -> bool {
    state.supports_method_for_host(host_id, PROVIDER_SNAPSHOT_GET)
}

fn snapshot_refresh_supported(state: &AppState, host_id: &str) -> bool {
    state.supports_method_for_host(host_id, PROVIDER_SNAPSHOT_REFRESH)
}

fn diagnostic_supported(state: &AppState, host_id: &str) -> bool {
    state.supports_method_for_host(host_id, PROVIDER_DIAGNOSTIC)
}

fn catalog_supported(state: &AppState, host_id: &str) -> bool {
    state.supports_method_for_host(host_id, "provider.available.list.request")
        && state.supports_method_for_host(host_id, "provider.models.list.request")
}

fn usage_list_supported(state: &AppState, host_id: &str) -> bool {
    state.supports_method_for_host(host_id, usage::USAGE_LIST_METHOD)
}

fn usage_ledger_supported(state: &AppState, host_id: &str) -> bool {
    state.supports_method_for_host(host_id, usage::USAGE_LEDGER_METHOD)
}

fn provider_group(status: &str, enabled: bool) -> &'static str {
    if !enabled {
        "可用"
    } else if status == "error" {
        "需要处理"
    } else if matches!(status, "ready" | "loading") {
        "可用"
    } else {
        "未安装"
    }
}

fn group_order(group: &str) -> usize {
    match group {
        "需要处理" => 0,
        "可用" => 1,
        _ => 2,
    }
}

// ---------------------------------------------------------------------------
// Request helpers
// ---------------------------------------------------------------------------

fn request_snapshot_get(state: &mut AppState, host_id: &str) -> Option<Action> {
    let host = effective_host_id(host_id).to_owned();
    if !host::host_connected(state, &host) || !snapshot_supported(state, &host) {
        return None;
    }
    {
        let cache = state.provider_settings.cache_mut(&host);
        if cache.snapshot_loading {
            return None;
        }
        cache.snapshot_loading = true;
        cache.snapshot_error = None;
    }
    Some(state.issue_host_rpc(
        &host,
        PROVIDER_SNAPSHOT_GET,
        json!({}),
        RequestKind::SettingsProviderSnapshotGet,
    ))
}

fn request_snapshot_get_after_refresh(state: &mut AppState, host_id: &str) -> Option<Action> {
    let host = effective_host_id(host_id).to_owned();
    if !host::host_connected(state, &host) || !snapshot_supported(state, &host) {
        return None;
    }
    {
        let cache = state.provider_settings.cache_mut(&host);
        if cache.snapshot_entries.is_some() {
            if cache.snapshot_refreshing {
                return None;
            }
            cache.snapshot_refreshing = true;
        } else {
            if cache.snapshot_loading {
                return None;
            }
            cache.snapshot_loading = true;
        }
        cache.snapshot_refresh_error = None;
    }
    Some(state.issue_host_rpc(
        &host,
        PROVIDER_SNAPSHOT_GET,
        json!({}),
        RequestKind::SettingsProviderSnapshotGet,
    ))
}

/// `r` in HostProviders: use `provider.snapshot.refresh.request` when declared,
/// otherwise fall back to a forced snapshot get.
pub fn refresh_snapshot_action(state: &mut AppState, host_id: &str) -> Option<Action> {
    let host = effective_host_id(host_id).to_owned();
    if !host::host_connected(state, &host) {
        return None;
    }
    if snapshot_refresh_supported(state, &host) {
        {
            let cache = state.provider_settings.cache_mut(&host);
            if cache.snapshot_refreshing || cache.snapshot_refresh_inflight {
                return None;
            }
            cache.snapshot_refreshing = true;
            cache.snapshot_refresh_inflight = true;
            cache.snapshot_refresh_error = None;
        }
        return Some(state.issue_host_rpc(
            &host,
            PROVIDER_SNAPSHOT_REFRESH,
            json!({}),
            RequestKind::SettingsProviderSnapshotRefresh,
        ));
    }
    if !snapshot_supported(state, &host) {
        return None;
    }
    {
        let cache = state.provider_settings.cache_mut(&host);
        if cache.snapshot_entries.is_some() {
            if cache.snapshot_refreshing {
                return None;
            }
            cache.snapshot_refreshing = true;
            cache.snapshot_refresh_error = None;
        } else {
            if cache.snapshot_loading {
                return None;
            }
            cache.snapshot_loading = true;
            cache.snapshot_error = None;
        }
    }
    Some(state.issue_host_rpc(
        &host,
        PROVIDER_SNAPSHOT_GET,
        json!({}),
        RequestKind::SettingsProviderSnapshotGet,
    ))
}

fn request_catalog_providers(state: &mut AppState, host_id: &str) -> Option<Action> {
    let host = effective_host_id(host_id).to_owned();
    if !host::host_connected(state, &host)
        || !state.supports_method_for_host(&host, "provider.available.list.request")
    {
        return None;
    }
    {
        let cache = state.provider_settings.cache_mut(&host);
        if cache.catalog_loading {
            return None;
        }
        cache.catalog_loading = true;
        cache.catalog_error = None;
    }
    Some(state.issue_host_rpc(
        &host,
        "provider.available.list.request",
        json!({}),
        RequestKind::SettingsProviderCatalogList,
    ))
}

fn ensure_catalog_models_actions(state: &mut AppState, host_id: &str) -> Vec<Action> {
    let host = effective_host_id(host_id).to_owned();
    if !host::host_connected(state, &host)
        || !state.supports_method_for_host(&host, "provider.models.list.request")
    {
        return Vec::new();
    }
    let providers: Vec<String> = state
        .provider_settings
        .cache(&host)
        .map(|cache| {
            cache
                .catalog_providers
                .iter()
                .filter(|provider| provider.available)
                .map(|provider| provider.provider.clone())
                .collect()
        })
        .unwrap_or_default();
    let loaded_models: HashSet<String> = state
        .bot_catalog_cache
        .models
        .get(&state.bot_catalog_cache_key(&host))
        .map(|models| models.keys().cloned().collect())
        .unwrap_or_default();
    let mut actions = Vec::new();
    for provider in providers {
        let should_request = {
            let cache = state.provider_settings.cache_mut(&host);
            let force = cache.catalog_force_models;
            if cache.catalog_pending_models.contains(&provider) {
                false
            } else if !force && loaded_models.contains(&provider) {
                cache.catalog_pending_models.remove(&provider);
                false
            } else {
                cache.catalog_pending_models.insert(provider.clone());
                true
            }
        };
        if should_request {
            actions.push(state.issue_host_rpc(
                &host,
                "provider.models.list.request",
                json!({ "provider": provider }),
                RequestKind::SettingsProviderCatalogModels { provider },
            ));
        }
    }
    if !actions.is_empty() || !loaded_models.is_empty() {
        state.provider_settings.cache_mut(&host).catalog_force_models = false;
    }
    actions
}

fn request_catalog_refresh(state: &mut AppState, host_id: &str) -> Vec<Action> {
    let host = effective_host_id(host_id).to_owned();
    if !host::host_connected(state, &host) || !catalog_supported(state, &host) {
        let message = if !host::host_connected(state, &host) {
            "主机离线，无法加载模型目录".to_owned()
        } else {
            "当前主机 daemon 不支持模型目录（provider.available.list.request / provider.models.list.request），请升级 aitd".to_owned()
        };
        state
            .provider_settings
            .cache_mut(&host)
            .catalog_error = Some(message.clone());
        state.status_message = message;
        return Vec::new();
    }
    {
        let cache = state.provider_settings.cache_mut(&host);
        cache.catalog_loaded = false;
        cache.catalog_error = None;
        cache.catalog_force_models = true;
    }
    request_catalog_providers(state, &host).into_iter().collect()
}

fn request_usage_list(
    state: &mut AppState,
    host_id: &str,
    force_refresh: bool,
) -> Option<Action> {
    let host = effective_host_id(host_id).to_owned();
    if !host::host_connected(state, &host) || !usage_list_supported(state, &host) {
        return None;
    }
    {
        let cache = state.provider_settings.cache_mut(&host);
        if cache.usage_loading || cache.usage_refreshing {
            return None;
        }
        if cache.usage_list.is_some() {
            cache.usage_refreshing = true;
        } else {
            cache.usage_loading = true;
        }
        cache.usage_error = None;
    }
    let params = if force_refresh {
        json!({ "forceRefresh": true })
    } else {
        json!({})
    };
    Some(state.issue_host_rpc(
        &host,
        usage::USAGE_LIST_METHOD,
        params,
        RequestKind::SettingsHostUsageList,
    ))
}

fn request_usage_ledger(
    state: &mut AppState,
    host_id: &str,
    range: UsageRange,
) -> Option<Action> {
    let host = effective_host_id(host_id).to_owned();
    if !host::host_connected(state, &host) || !usage_ledger_supported(state, &host) {
        return None;
    }
    {
        let cache = state.provider_settings.cache_mut(&host);
        if cache.ledger_loading && cache.usage_range == range {
            return None;
        }
        cache.usage_range = range;
        cache.ledger_loading = true;
        cache.ledger_error = None;
    }
    let now = chrono::Utc::now().timestamp_millis();
    let from = now - range.duration_ms();
    let params = usage::ledger_params(range, now);
    Some(state.issue_host_rpc(
        &host,
        usage::USAGE_LEDGER_METHOD,
        params,
        RequestKind::SettingsHostUsageLedger { range, from },
    ))
}

// ---------------------------------------------------------------------------
// Section loading / host lifecycle / modal state
// ---------------------------------------------------------------------------

pub fn ensure_section_loaded(state: &mut AppState) -> Vec<Action> {
    let section = match &state.modal {
        Some(Modal::Settings(modal)) => modal.section,
        _ => return Vec::new(),
    };
    if !matches!(
        section,
        SettingsSectionId::HostMetadata
            | SettingsSectionId::HostProviders
            | SettingsSectionId::HostUsage
    ) {
        return Vec::new();
    }
    let host_id = host::selected_host_id(state);
    let mut actions = Vec::new();
    if host::host_connected(state, &host_id) {
        match section {
            SettingsSectionId::HostProviders => {
                if snapshot_supported(state, &host_id) {
                    let need = state
                        .provider_settings
                        .cache(&host_id)
                        .is_none_or(|cache| {
                            cache.snapshot_entries.is_none()
                                && !cache.snapshot_loading
                                && cache.snapshot_error.is_none()
                        });
                    if need
                        && let Some(action) = request_snapshot_get(state, &host_id)
                    {
                        actions.push(action);
                    }
                }
            }
            SettingsSectionId::HostMetadata => {
                if catalog_supported(state, &host_id) {
                    let (loaded, loading, error) = state
                        .provider_settings
                        .cache(&host_id)
                        .map(|cache| {
                            (
                                cache.catalog_loaded,
                                cache.catalog_loading,
                                cache.catalog_error.clone(),
                            )
                        })
                        .unwrap_or((false, false, None));
                    if !loaded && !loading && error.is_none() {
                        if let Some(action) = request_catalog_providers(state, &host_id) {
                            actions.push(action);
                        }
                    } else if loaded {
                        actions.extend(ensure_catalog_models_actions(state, &host_id));
                    }
                }
            }
            SettingsSectionId::HostUsage => {
                if usage_list_supported(state, &host_id) {
                    let need = state
                        .provider_settings
                        .cache(&host_id)
                        .is_none_or(|cache| {
                            cache.usage_list.is_none()
                                && !cache.usage_loading
                                && !cache.usage_refreshing
                                && cache.usage_error.is_none()
                        });
                    if need
                        && let Some(action) = request_usage_list(state, &host_id, false)
                    {
                        actions.push(action);
                    }
                }
                if usage_ledger_supported(state, &host_id) {
                    let range = state
                        .provider_settings
                        .cache(&host_id)
                        .map(|cache| cache.usage_range)
                        .unwrap_or_default();
                    let need = state
                        .provider_settings
                        .cache(&host_id)
                        .is_none_or(|cache| {
                            cache.usage_ledger.is_none()
                                && !cache.ledger_loading
                                && cache.ledger_error.is_none()
                        });
                    if need
                        && let Some(action) = request_usage_ledger(state, &host_id, range)
                    {
                        actions.push(action);
                    }
                }
            }
            _ => {}
        }
    }
    sync_modal_state(state);
    actions
}

pub fn sync_modal_state(state: &mut AppState) {
    let section = match &state.modal {
        Some(Modal::Settings(modal)) => modal.section,
        _ => return,
    };
    if !matches!(
        section,
        SettingsSectionId::HostMetadata
            | SettingsSectionId::HostProviders
            | SettingsSectionId::HostUsage
    ) {
        return;
    }
    let host_id = host::selected_host_id(state);
    let connected = host::host_connected(state, &host_id);
    let provider_cache = state
        .provider_settings
        .cache(&host_id)
        .cloned()
        .unwrap_or_default();
    let host_cache = state
        .host_settings
        .cache(&host_id)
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
    match section {
        SettingsSectionId::HostProviders => {
            if provider_cache.snapshot_entries.is_none() {
                modal.loading = provider_cache.snapshot_loading;
                modal.refreshing = provider_cache.snapshot_refreshing;
                modal.load_error = if provider_cache.snapshot_loading {
                    None
                } else {
                    provider_cache.snapshot_error.clone()
                };
            } else {
                modal.loading = false;
                modal.refreshing = provider_cache.snapshot_refreshing;
                modal.load_error = None;
            }
        }
        SettingsSectionId::HostMetadata | SettingsSectionId::HostUsage => {
            if host_cache.config.is_none() {
                modal.loading = host_cache.loading;
                modal.refreshing = false;
                modal.load_error = if host_cache.loading {
                    None
                } else {
                    host_cache.load_error.clone()
                };
            } else {
                modal.loading = false;
                modal.refreshing = host_cache.refreshing;
                modal.load_error = None;
            }
        }
        _ => {}
    }
}

pub fn on_host_connected(state: &mut AppState, host_id: &str) {
    let host = effective_host_id(host_id).to_owned();
    let cache = state.provider_settings.cache_mut(&host);
    cache.snapshot_entries = None;
    cache.snapshot_loading = false;
    cache.snapshot_refreshing = false;
    cache.snapshot_refresh_inflight = false;
    cache.snapshot_error = None;
    cache.snapshot_refresh_error = None;
    cache.snapshot_revision = None;
    cache.snapshot_generation = None;
    cache.diagnostics.clear();
    cache.diagnostic_errors.clear();
    cache.diagnostic_loading.clear();
    cache.diagnostic_target = None;
    cache.catalog_providers.clear();
    cache.catalog_loaded = false;
    cache.catalog_loading = false;
    cache.catalog_error = None;
    cache.catalog_pending_models.clear();
    cache.catalog_force_models = false;
    cache.metadata_draft_preferred = false;
    cache.usage_list = None;
    cache.usage_loading = false;
    cache.usage_refreshing = false;
    cache.usage_error = None;
    cache.usage_ledger = None;
    cache.ledger_loading = false;
    cache.ledger_error = None;
}

pub fn on_host_disconnected(state: &mut AppState, host_id: &str) {
    let host = effective_host_id(host_id);
    if let Some(cache) = state.provider_settings.hosts.get_mut(host) {
        cache.snapshot_loading = false;
        cache.snapshot_refreshing = false;
        cache.snapshot_refresh_inflight = false;
        cache.diagnostic_loading.clear();
        cache.catalog_loading = false;
        cache.catalog_pending_models.clear();
        cache.usage_loading = false;
        cache.usage_refreshing = false;
        cache.ledger_loading = false;
    }
}

// ---------------------------------------------------------------------------
// RPC result / error integration
// ---------------------------------------------------------------------------

pub fn is_provider_settings_result_method(method: &str) -> bool {
    matches!(
        method,
        PROVIDER_SNAPSHOT_GET | PROVIDER_SNAPSHOT_REFRESH | PROVIDER_DIAGNOSTIC
    )
}

pub fn is_settings_usage_kind(kind: Option<&RequestKind>) -> bool {
    matches!(
        kind,
        Some(RequestKind::SettingsHostUsageList | RequestKind::SettingsHostUsageLedger { .. })
    )
}

pub fn is_settings_catalog_kind(kind: &RequestKind) -> bool {
    matches!(
        kind,
        RequestKind::SettingsProviderCatalogList | RequestKind::SettingsProviderCatalogModels { .. }
    )
}

fn parse_snapshot_refresh_ack(result: &Value) -> Option<Value> {
    result
        .get("acknowledged")
        .or_else(|| {
            result
                .get("payload")
                .and_then(|payload| payload.get("acknowledged"))
        })
        .cloned()
}

pub fn handle_rpc_result(
    state: &mut AppState,
    method: &str,
    result: &Value,
    host_id: &str,
    context: Option<&crate::state::PendingRequest>,
) -> Vec<Action> {
    let host = effective_host_id(host_id).to_owned();
    match method {
        PROVIDER_SNAPSHOT_GET => {
            let parsed = ProviderSnapshotResult::from_value(result);
            match parsed {
                Some(snapshot) => {
                    let cache = state.provider_settings.cache_mut(&host);
                    if !snapshot.not_modified {
                        cache.snapshot_entries = Some(snapshot.entries);
                    } else if cache.snapshot_entries.is_none() {
                        cache.snapshot_entries = Some(Vec::new());
                    }
                    cache.snapshot_revision = snapshot.revision;
                    cache.snapshot_generation = snapshot.generation;
                    cache.snapshot_loading = false;
                    cache.snapshot_refreshing = false;
                    cache.snapshot_refresh_inflight = false;
                    cache.snapshot_error = None;
                    cache.snapshot_refresh_error = None;
                }
                None => {
                    let message = "Provider 快照响应格式无效（缺少 entries）".to_owned();
                    let cache = state.provider_settings.cache_mut(&host);
                    cache.snapshot_loading = false;
                    cache.snapshot_refreshing = false;
                    cache.snapshot_refresh_inflight = false;
                    if cache.snapshot_entries.is_none() {
                        cache.snapshot_error = Some(message.clone());
                    } else {
                        cache.snapshot_refresh_error = Some(message.clone());
                    }
                    state.status_message = message;
                }
            }
            sync_modal_state(state);
        }
        PROVIDER_SNAPSHOT_REFRESH => {
            let acknowledged = parse_snapshot_refresh_ack(result)
                .and_then(|value| value.as_bool())
                .unwrap_or(true);
            {
                let cache = state.provider_settings.cache_mut(&host);
                cache.snapshot_refreshing = false;
                cache.snapshot_refresh_inflight = false;
                cache.snapshot_refresh_error = None;
            }
            state.status_message = if acknowledged {
                "已请求刷新 Provider 快照".to_owned()
            } else {
                "主机暂未接受 Provider 快照刷新请求".to_owned()
            };
            sync_modal_state(state);
            if acknowledged {
                return request_snapshot_get_after_refresh(state, &host)
                    .into_iter()
                    .collect();
            }
        }
        PROVIDER_DIAGNOSTIC => {
            let context_provider = context.and_then(|pending| match &pending.kind {
                RequestKind::SettingsProviderDiagnostic { provider } => Some(provider.clone()),
                _ => None,
            });
            let parsed = ProviderDiagnosticResult::from_value(result);
            let provider = parsed
                .as_ref()
                .and_then(|parsed| parsed.provider.clone())
                .or(context_provider)
                .or_else(|| {
                    state
                        .provider_settings
                        .cache(&host)
                        .and_then(|cache| cache.diagnostic_target.clone())
                });
            let Some(provider) = provider else {
                let message = "Provider 诊断响应缺少 provider".to_owned();
                state.status_message = message;
                return Vec::new();
            };
            match parsed {
                Some(parsed) => {
                    let body = parsed.diagnostic;
                    {
                        let cache = state.provider_settings.cache_mut(&host);
                        cache.diagnostic_loading.remove(&provider);
                        cache.diagnostic_errors.remove(&provider);
                        cache
                            .diagnostics
                            .insert(provider.clone(), body.clone());
                    }
                    update_provider_report_view(
                        state,
                        &host,
                        &provider,
                        Some(body),
                        false,
                        None,
                    );
                    state.status_message = "Provider 诊断已完成".to_owned();
                }
                None => {
                    let message = "Provider 诊断响应格式无效（缺少 diagnostic）".to_owned();
                    {
                        let cache = state.provider_settings.cache_mut(&host);
                        cache.diagnostic_loading.remove(&provider);
                        cache
                            .diagnostic_errors
                            .insert(provider.clone(), message.clone());
                    }
                    update_provider_report_view(
                        state,
                        &host,
                        &provider,
                        None,
                        false,
                        Some(message.clone()),
                    );
                    state.status_message = message;
                }
            }
            sync_modal_state(state);
        }
        usage::USAGE_LIST_METHOD => {
            let parsed = UsageListResult::from_value(result);
            {
                let cache = state.provider_settings.cache_mut(&host);
                cache.usage_list = Some(parsed);
                cache.usage_loading = false;
                cache.usage_refreshing = false;
                cache.usage_error = None;
            }
            sync_modal_state(state);
        }
        usage::USAGE_LEDGER_METHOD => {
            let (expected_range, from) = match context.map(|pending| &pending.kind) {
                Some(RequestKind::SettingsHostUsageLedger { range, from }) => {
                    (Some(*range), *from)
                }
                _ => (None, 0),
            };
            let cache_range = state
                .provider_settings
                .cache(&host)
                .map(|cache| cache.usage_range)
                .unwrap_or_default();
            if expected_range.is_none_or(|range| range == cache_range) {
                let summary = UsageLedgerSummary::from_value(result, from);
                let cache = state.provider_settings.cache_mut(&host);
                cache.usage_ledger = Some(summary);
                cache.ledger_loading = false;
                cache.ledger_error = None;
            }
            sync_modal_state(state);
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
            PROVIDER_SNAPSHOT_GET | PROVIDER_SNAPSHOT_REFRESH => {
                "无权读取该主机 Provider 快照".to_owned()
            }
            PROVIDER_DIAGNOSTIC => "无权运行该主机 Provider 诊断".to_owned(),
            usage::USAGE_LIST_METHOD | usage::USAGE_LEDGER_METHOD => {
                "无权读取该主机用量数据".to_owned()
            }
            "provider.available.list.request" | "provider.models.list.request" => {
                "无权读取该主机 Provider 目录".to_owned()
            }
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
    let host = effective_host_id(host_id).to_owned();
    let display = permission_error_message(method, code, message, error);
    match method {
        PROVIDER_SNAPSHOT_GET => {
            {
                let cache = state.provider_settings.cache_mut(&host);
                cache.snapshot_loading = false;
                cache.snapshot_refreshing = false;
                cache.snapshot_refresh_inflight = false;
                if cache.snapshot_entries.is_none() {
                    cache.snapshot_error = Some(display.clone());
                } else {
                    cache.snapshot_refresh_error = Some(display.clone());
                }
            }
            state.status_message = display;
            sync_modal_state(state);
        }
        PROVIDER_SNAPSHOT_REFRESH => {
            {
                let cache = state.provider_settings.cache_mut(&host);
                cache.snapshot_refreshing = false;
                cache.snapshot_refresh_inflight = false;
                cache.snapshot_refresh_error = Some(display.clone());
            }
            state.status_message = display;
            sync_modal_state(state);
        }
        PROVIDER_DIAGNOSTIC => {
            let provider = match kind {
                RequestKind::SettingsProviderDiagnostic { provider } => Some(provider.clone()),
                _ => state
                    .provider_settings
                    .cache(&host)
                    .and_then(|cache| cache.diagnostic_target.clone()),
            };
            if let Some(provider) = provider {
                {
                    let cache = state.provider_settings.cache_mut(&host);
                    cache.diagnostic_loading.remove(&provider);
                    cache
                        .diagnostic_errors
                        .insert(provider.clone(), display.clone());
                }
                update_provider_report_view(
                    state,
                    &host,
                    &provider,
                    None,
                    false,
                    Some(display.clone()),
                );
            }
            state.status_message = display;
            sync_modal_state(state);
        }
        usage::USAGE_LIST_METHOD => {
            {
                let cache = state.provider_settings.cache_mut(&host);
                cache.usage_loading = false;
                cache.usage_refreshing = false;
                cache.usage_error = Some(display.clone());
            }
            state.status_message = display;
            sync_modal_state(state);
        }
        usage::USAGE_LEDGER_METHOD => {
            {
                let cache = state.provider_settings.cache_mut(&host);
                cache.ledger_loading = false;
                cache.ledger_error = Some(display.clone());
            }
            state.status_message = display;
            sync_modal_state(state);
        }
        _ => {}
    }
    Vec::new()
}

pub fn on_catalog_providers_result(
    state: &mut AppState,
    host_id: &str,
    providers: &[ProviderInfo],
) -> Vec<Action> {
    let host = effective_host_id(host_id).to_owned();
    {
        let cache = state.provider_settings.cache_mut(&host);
        cache.catalog_providers = providers.to_vec();
        cache.catalog_loaded = true;
        cache.catalog_loading = false;
        cache.catalog_error = None;
    }
    ensure_catalog_models_actions(state, &host)
}

pub fn on_catalog_models_result(state: &mut AppState, host_id: &str, parsed: &ModelsResult) {
    let host = effective_host_id(host_id).to_owned();
    {
        let cache = state.provider_settings.cache_mut(&host);
        cache.catalog_pending_models.remove(&parsed.provider);
        if let Some(error) = parsed
            .error
            .as_deref()
            .filter(|error| !error.trim().is_empty())
        {
            cache.catalog_error = Some(format!("加载 {} 模型失败：{error}", parsed.provider));
        }
    }
    sync_modal_state(state);
}

pub fn handle_catalog_error(
    state: &mut AppState,
    host_id: &str,
    method: &str,
    kind: &RequestKind,
    error: &str,
    code: &str,
    message: &str,
) {
    let host = effective_host_id(host_id).to_owned();
    let display = permission_error_message(method, code, message, error);
    {
        let cache = state.provider_settings.cache_mut(&host);
        if method == "provider.available.list.request" {
            cache.catalog_loading = false;
            cache.catalog_error = Some(format!("无法加载 Provider 目录：{display}"));
        } else if method == "provider.models.list.request" {
            let provider = match kind {
                RequestKind::SettingsProviderCatalogModels { provider } => provider.clone(),
                _ => String::new(),
            };
            if !provider.is_empty() {
                cache.catalog_pending_models.remove(&provider);
                cache.catalog_error = Some(format!("加载 {provider} 模型失败：{display}"));
            }
        }
    }
    state.status_message = display;
}

pub fn handle_snapshot_update_event(
    state: &mut AppState,
    host_id: &str,
    params: &Value,
) -> Vec<Action> {
    let host = effective_host_id(host_id).to_owned();
    let Some(snapshot) = ProviderSnapshotResult::from_value(params) else {
        return Vec::new();
    };
    {
        let cache = state.provider_settings.cache_mut(&host);
        if !snapshot.not_modified && !snapshot.entries.is_empty() {
            cache.snapshot_entries = Some(snapshot.entries);
        }
        if snapshot.revision.is_some() {
            cache.snapshot_revision = snapshot.revision;
        }
        if snapshot.generation.is_some() {
            cache.snapshot_generation = snapshot.generation;
        }
        cache.snapshot_loading = false;
        cache.snapshot_refreshing = false;
        cache.snapshot_refresh_inflight = false;
        cache.snapshot_error = None;
        cache.snapshot_refresh_error = None;
    }
    sync_modal_state(state);
    Vec::new()
}

// ---------------------------------------------------------------------------
// Declarative rows
// ---------------------------------------------------------------------------

fn target_row(
    id: &str,
    section: SettingsSectionId,
    state: &AppState,
    host_id: &str,
    group_title: &'static str,
) -> SettingRowSpec {
    let label = host::host_label(state, host_id);
    let connected = host::host_connected(state, host_id);
    let status = if connected {
        host::connection_status_label(state, host_id)
    } else {
        "离线"
    };
    let kind = host::connection_kind_label(host_id);
    host::make_row(
        id,
        section,
        group_title,
        "目标主机",
        Some(
            "使用设置页主机选择器（H）切换目标主机；所有操作按该主机路由并按其能力门禁。"
                .to_owned(),
        ),
        &["host", "target", "主机", "目标"],
        SettingControl::ReadOnly {
            value: format!("{label} · {status} · {kind}"),
        },
        true,
        false,
        None,
    )
}

pub fn section_rows(state: &AppState, section: SettingsSectionId) -> Vec<SettingRowSpec> {
    match section {
        SettingsSectionId::HostMetadata => metadata_rows(state),
        SettingsSectionId::HostProviders => providers_rows(state),
        SettingsSectionId::HostUsage => usage_rows(state),
        _ => Vec::new(),
    }
}

fn provider_enabled_in_config(cache: &host::HostConfigCache, provider: &str) -> Option<bool> {
    cache
        .config
        .as_ref()
        .and_then(|config| config.raw().get("providers"))
        .and_then(|providers| providers.get(provider))
        .and_then(|entry| entry.get("enabled"))
        .and_then(Value::as_bool)
}

fn providers_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let section = SettingsSectionId::HostProviders;
    let host_id = host::selected_host_id(state);
    let label = host::host_label(state, &host_id);
    let connected = host::host_connected(state, &host_id);
    let cache = state
        .provider_settings
        .cache(&host_id)
        .cloned()
        .unwrap_or_default();
    let host_cache = state
        .host_settings
        .cache(&host_id)
        .cloned()
        .unwrap_or_default();
    let mut rows = vec![target_row(
        ID_PROVIDERS_TARGET,
        section,
        state,
        &host_id,
        "提供方",
    )];
    if !connected {
        rows.push(host::offline_row(
            ID_PROVIDERS_OFFLINE,
            section,
            &label,
            "提供方",
        ));
        return rows;
    }
    if !snapshot_supported(state, &host_id) {
        rows.push(host::unsupported_row(
            ID_PROVIDERS_UNSUPPORTED,
            section,
            PROVIDER_SNAPSHOT_GET,
            "提供方",
        ));
        return rows;
    }
    let refresh_supported =
        snapshot_refresh_supported(state, &host_id) || snapshot_supported(state, &host_id);
    rows.push(host::make_row(
        ID_PROVIDERS_REFRESH,
        section,
        "提供方",
        "Provider 快照",
        Some(
            "按 r 或点击刷新 Provider 快照（provider.snapshot.refresh.request，旧 daemon 回退 get）；Space 切换选中 Provider 启停，Enter 查看错误与诊断。"
                .to_owned(),
        ),
        &[
            "host",
            "providers",
            "snapshot",
            "refresh",
            "提供方",
            "快照",
            "刷新",
        ],
        SettingControl::Action {
            button_label: "刷新快照".to_owned(),
            destructive: false,
        },
        refresh_supported,
        cache.snapshot_loading || cache.snapshot_refreshing || cache.snapshot_refresh_inflight,
        cache.snapshot_refresh_error.clone(),
    ));

    let Some(entries) = cache.snapshot_entries.as_ref() else {
        if cache.snapshot_loading {
            rows.push(host::make_row(
                ID_PROVIDERS_LOADING,
                section,
                "提供方",
                "正在加载 Provider 快照…",
                Some(
                    "通过 provider.snapshot.get.request 获取各 Provider 状态与模型列表。"
                        .to_owned(),
                ),
                &["host", "providers", "loading", "加载", "提供方"],
                SettingControl::ReadOnly {
                    value: "正在加载 Provider 快照…".to_owned(),
                },
                false,
                false,
                None,
            ));
        } else if let Some(error) = cache.snapshot_error.clone() {
            rows.push(host::make_row(
                ID_PROVIDERS_LOAD_ERROR,
                section,
                "提供方",
                "Provider 快照加载失败",
                Some("按 r 重试。".to_owned()),
                &["host", "providers", "error", "加载", "失败", "重试"],
                SettingControl::ReadOnly {
                    value: error.clone(),
                },
                false,
                false,
                Some(error),
            ));
        } else {
            rows.push(host::make_row(
                ID_PROVIDERS_EMPTY,
                section,
                "提供方",
                "尚未加载 Provider 快照",
                Some("按 r 刷新快照。".to_owned()),
                &["host", "providers", "snapshot", "提供方", "快照"],
                SettingControl::ReadOnly {
                    value: "按 r 刷新 Provider 快照".to_owned(),
                },
                false,
                false,
                None,
            ));
        }
        return rows;
    };

    if entries.is_empty() {
        rows.push(host::make_row(
            ID_PROVIDERS_EMPTY,
            section,
            "提供方",
            "未发现 Provider",
            Some("主机未返回任何 Provider 条目。".to_owned()),
            &["host", "providers", "empty", "提供方", "空"],
            SettingControl::ReadOnly {
                value: "未发现 Provider".to_owned(),
            },
            true,
            false,
            None,
        ));
        return rows;
    }

    let feature_readonly = provider_configuration_readonly(state, &host_id);
    let config_capable = state.supports_method_for_host(&host_id, host::DAEMON_CONFIG_GET)
        && state.supports_method_for_host(&host_id, host::DAEMON_CONFIG_SET);
    let config_loaded = host_cache.config.is_some();
    let can_toggle = config_capable && !feature_readonly && config_loaded;
    let mut sorted: Vec<&ProviderSnapshotEntry> = entries.iter().collect();
    sorted.sort_by(|left, right| {
        let left_enabled = provider_enabled_in_config(&host_cache, &left.provider)
            .unwrap_or(left.enabled);
        let right_enabled = provider_enabled_in_config(&host_cache, &right.provider)
            .unwrap_or(right.enabled);
        (
            group_order(provider_group(&left.status, left_enabled)),
            left.provider.clone(),
        )
            .cmp(&(
                group_order(provider_group(&right.status, right_enabled)),
                right.provider.clone(),
            ))
    });
    for entry in sorted {
        let config_enabled = provider_enabled_in_config(&host_cache, &entry.provider);
        let enabled = config_enabled.unwrap_or(entry.enabled);
        let group = provider_group(&entry.status, enabled);
        let item_id = format!("{ID_PROVIDER_PREFIX}{}", entry.provider);
        let title = if entry.display_name() == entry.provider {
            entry.provider.clone()
        } else {
            format!("{} ({})", entry.display_name(), entry.provider)
        };
        let mut status_part = if !enabled {
            "已禁用".to_owned()
        } else {
            match entry.status.as_str() {
                "ready" => "就绪".to_owned(),
                "loading" => "加载中".to_owned(),
                "error" => "错误".to_owned(),
                "unavailable" => "未安装".to_owned(),
                other => other.to_owned(),
            }
        };
        let selectable = entry.selectable_models();
        if !selectable.is_empty() {
            status_part.push_str(&format!(" · {} 个模型", selectable.len()));
            if let Some(default) = entry.default_model() {
                status_part.push_str(&format!(" · 默认 {}", default.display()));
            }
        }
        let mut description =
            format!("状态：{status_part}。Space 切换启用/禁用，Enter 查看错误详情与运行诊断。");
        if let Some(error) = entry.error.as_deref() {
            description.push_str(&format!(" 错误：{error}"));
        }
        if feature_readonly {
            description.push_str(
                " 当前主机由原生 CLI 管理提供方（providerConfiguration=false），开关只读。",
            );
        } else if !config_capable {
            description
                .push_str(" 当前主机 daemon 不支持 daemon.config.get/set.request，开关只读。");
        } else if !config_loaded {
            description.push_str(" 主机配置尚未加载，加载完成后可切换启停。");
        }
        let saving = host_cache.saving.contains(&item_id);
        let error = host_cache.row_errors.get(&item_id).cloned();
        rows.push(host::make_row(
            &item_id,
            section,
            group,
            title,
            Some(description),
            &[
                "host",
                "providers",
                "provider",
                "启用",
                "禁用",
                "诊断",
                "提供方",
            ],
            SettingControl::Switch { value: enabled },
            can_toggle && !saving,
            saving,
            error,
        ));
    }
    rows
}

fn metadata_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let section = SettingsSectionId::HostMetadata;
    let host_id = host::selected_host_id(state);
    let mut rows = vec![target_row(
        ID_METADATA_TARGET,
        section,
        state,
        &host_id,
        "元数据生成",
    )];
    let ready = host::config_section_ready_rows(
        state,
        section,
        "元数据生成",
        ID_METADATA_UNSUPPORTED,
    );
    let (_host_id, host_cache, can_set) = match ready {
        Ok(ready) => ready,
        Err(mut section_rows) => {
            if section_rows.is_empty() {
                section_rows.push(host::make_row(
                    ID_METADATA_LOADING,
                    section,
                    "元数据生成",
                    "加载主机配置",
                    None,
                    &["host", "metadata", "loading", "加载", "元数据"],
                    SettingControl::ReadOnly {
                        value: "加载主机配置…".to_owned(),
                    },
                    false,
                    false,
                    None,
                ));
            }
            rows.append(&mut section_rows);
            return rows;
        }
    };
    if let Some(error) = host_cache.refresh_error.clone() {
        rows.push(host::refresh_error_row(section, "元数据生成", error));
    }
    let provider_cache = state
        .provider_settings
        .cache(&host_id)
        .cloned()
        .unwrap_or_default();
    let raw = host_cache
        .config
        .as_ref()
        .map(|config| config.raw().clone())
        .unwrap_or_else(|| json!({}));
    let configured_providers = raw
        .get("metadataGeneration")
        .and_then(|metadata| metadata.get("providers"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let configured = configured_providers.first().and_then(|entry| {
        let provider = entry.get("provider").and_then(Value::as_str)?;
        if provider.trim().is_empty() {
            return None;
        }
        let model = entry
            .get("model")
            .and_then(Value::as_str)
            .filter(|model| !model.trim().is_empty())
            .map(str::to_owned);
        Some((provider.to_owned(), model))
    });
    let mode_preferred = configured.is_some() || provider_cache.metadata_draft_preferred;
    let catalog_supported = catalog_supported(state, &host_id);
    let selection_enabled = can_set && (mode_preferred || catalog_supported);
    let selection_saving = host_cache.saving.contains(ID_METADATA_SELECTION)
        || host_cache.saving.contains(ID_METADATA_MODEL);
    let selection_error = host_cache
        .row_errors
        .get(ID_METADATA_SELECTION)
        .cloned()
        .or_else(|| host_cache.row_errors.get(ID_METADATA_MODEL).cloned());
    let mut selection_description = "用于生成工作区标题、分支名、提交消息与 PR 草稿的模型策略（热生效）。自动模式由 daemon 自行选择；手动模式指定首选模型。".to_owned();
    if !catalog_supported && !mode_preferred {
        selection_description.push_str(
            " 当前主机 daemon 不支持模型目录（provider.available.list.request / provider.models.list.request），仅可使用自动模式。",
        );
    }
    rows.push(host::make_row(
        ID_METADATA_SELECTION,
        section,
        "元数据生成",
        "模型选择模式",
        Some(selection_description),
        &[
            "host",
            "metadata",
            "generation",
            "selection",
            "auto",
            "preferred",
            "元数据",
            "模型",
            "选择",
        ],
        SettingControl::Select {
            value_id: if mode_preferred {
                "preferred".to_owned()
            } else {
                "automatic".to_owned()
            },
            value_label: if mode_preferred {
                "手动 (preferred)".to_owned()
            } else {
                "自动 (automatic)".to_owned()
            },
            options: vec![
                SelectOption {
                    id: "automatic".to_owned(),
                    label: "自动 (automatic)".to_owned(),
                },
                SelectOption {
                    id: "preferred".to_owned(),
                    label: "手动 (preferred)".to_owned(),
                },
            ],
        },
        selection_enabled && !selection_saving,
        selection_saving,
        selection_error,
    ));

    if mode_preferred {
        let models_by_provider = state.bot_catalog_models_for_host(&host_id);
        let mut selector = ModelSelectorState {
            providers: provider_cache.catalog_providers.clone(),
            ..Default::default()
        };
        selector.search_filter.clear();
        let matches = selector.global_matches(&models_by_provider);
        let options: Vec<SelectOption> = matches
            .iter()
            .map(|(provider, model)| SelectOption {
                id: encode_model_choice(provider, &model.id),
                label: format!("{provider} · {}", model.display()),
            })
            .collect();
        let (value_id, value_label) = match &configured {
            Some((provider, model)) => {
                let model_id = model.clone().unwrap_or_default();
                let label = if model_id.is_empty() {
                    format!("{provider} · 默认模型")
                } else {
                    let matched = matches
                        .iter()
                        .find(|(candidate_provider, candidate_model)| {
                            candidate_provider == provider && candidate_model.id == model_id
                        })
                        .map(|(_, model)| format!("{provider} · {}", model.display()));
                    matched.unwrap_or_else(|| format!("{provider} · {model_id}"))
                };
                (encode_model_choice(provider, &model_id), label)
            }
            None => (
                encode_model_choice("", ""),
                "请选择 Provider 与模型".to_owned(),
            ),
        };
        let catalog_loading =
            provider_cache.catalog_loading || !provider_cache.catalog_pending_models.is_empty();
        let mut model_description =
            "首选元数据生成模型（仅手动模式显示；跨 Provider 搜索并选择，热生效）。".to_owned();
        if !catalog_supported {
            model_description
                .push_str(" 当前主机不支持模型目录，仅可保留已有配置或切换自动模式。");
        } else if catalog_loading {
            model_description.push_str(" 正在加载模型目录…");
        } else if let Some(error) = provider_cache.catalog_error.as_deref() {
            model_description.push_str(&format!(" 目录加载失败：{error}"));
        } else if options.is_empty() {
            model_description.push_str(" 暂无可用模型目录，可点击刷新目录或切换自动模式。");
        }
        let model_saving = host_cache.saving.contains(ID_METADATA_MODEL);
        let has_model_options = !options.is_empty();
        rows.push(host::make_row(
            ID_METADATA_MODEL,
            section,
            "元数据生成",
            "首选模型",
            Some(model_description),
            &[
                "host",
                "metadata",
                "model",
                "provider",
                "selector",
                "元数据",
                "首选",
                "模型",
            ],
            SettingControl::Select {
                value_id,
                value_label,
                options,
            },
            can_set && catalog_supported && has_model_options && !model_saving,
            model_saving,
            host_cache.row_errors.get(ID_METADATA_MODEL).cloned(),
        ));
    }

    if catalog_supported || provider_cache.catalog_error.is_some() {
        let catalog_loading =
            provider_cache.catalog_loading || !provider_cache.catalog_pending_models.is_empty();
        let description = if !catalog_supported {
            "当前主机 daemon 不支持模型目录（provider.available.list.request / provider.models.list.request），请升级 aitd。"
                .to_owned()
        } else {
            "拉取主机 Provider 列表与模型目录，供首选模型跨 Provider 搜索选择（热加载）；命中缓存时不重复请求。"
                .to_owned()
        };
        rows.push(host::make_row(
            ID_METADATA_CATALOG_LOAD,
            section,
            "元数据生成",
            "Provider 模型目录",
            Some(description),
            &[
                "host",
                "metadata",
                "catalog",
                "provider",
                "models",
                "模型目录",
                "目录",
            ],
            SettingControl::Action {
                button_label: "刷新目录".to_owned(),
                destructive: false,
            },
            can_set && catalog_supported && !catalog_loading,
            catalog_loading,
            provider_cache.catalog_error.clone().map(|error| {
                if error.contains("失败") || error.contains("无法") {
                    error
                } else {
                    format!("加载模型目录失败：{error}")
                }
            }),
        ));
    }
    rows
}

fn usage_range_id(range: UsageRange) -> &'static str {
    match range {
        UsageRange::Hours24 => "24h",
        UsageRange::Days7 => "7d",
        UsageRange::Days30 => "30d",
    }
}

fn usage_range_label(range: UsageRange) -> &'static str {
    match range {
        UsageRange::Hours24 => "24 小时 (24h)",
        UsageRange::Days7 => "7 天 (7d)",
        UsageRange::Days30 => "30 天 (30d)",
    }
}

fn parse_usage_range(value: &str) -> Option<UsageRange> {
    match value {
        "24h" => Some(UsageRange::Hours24),
        "7d" => Some(UsageRange::Days7),
        "30d" => Some(UsageRange::Days30),
        _ => None,
    }
}

fn format_usage_list_summary(list: &UsageListResult, display_as: UsageDisplayAs) -> String {
    let now = chrono::Utc::now();
    let mut parts = Vec::new();
    for report in &list.reports {
        let content = report.content();
        if content.windows.is_empty() && content.balances.is_empty() {
            let messages = report.messages(now);
            if !messages.is_empty() {
                parts.push(format!("{}：{}", report.display_name, messages.join("；")));
            } else {
                parts.push(format!("{}：{}", report.display_name, report.status));
            }
            continue;
        }
        let mut windows = Vec::new();
        for window in &content.windows {
            let Some(percent) = window.display_percent(display_as) else {
                continue;
            };
            let reset = usage::format_reset_label(
                window.resets_at.as_deref(),
                report.retained(),
                window.short_label.as_deref(),
                now,
            );
            match reset {
                Some(reset) => {
                    windows.push(format!("{} {:.0}% ({reset})", window.label, percent));
                }
                None => windows.push(format!("{} {:.0}%", window.label, percent)),
            }
        }
        if windows.is_empty() {
            parts.push(format!("{}：{}", report.display_name, report.status));
        } else {
            parts.push(format!("{}：{}", report.display_name, windows.join(" / ")));
        }
    }
    if parts.is_empty() {
        "暂无可用额度数据".to_owned()
    } else {
        parts.join(" · ")
    }
}

fn format_usage_ledger_summary(summary: &UsageLedgerSummary) -> String {
    let history = summary.history();
    if history.is_empty() {
        return "暂无 Token 历史数据".to_owned();
    }
    let totals = &history.totals;
    let tokens = totals.total_tokens();
    let cost = totals
        .reported_cost()
        .unwrap_or_else(|| "费用未报告".to_owned());
    format!(
        "Token 合计 {} · 调用 {} · {}",
        usage::format_amount(tokens as f64, "tokens"),
        totals.calls,
        cost
    )
}

fn usage_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let section = SettingsSectionId::HostUsage;
    let host_id = host::selected_host_id(state);
    let label = host::host_label(state, &host_id);
    let connected = host::host_connected(state, &host_id);
    let cache = state
        .provider_settings
        .cache(&host_id)
        .cloned()
        .unwrap_or_default();
    let mut rows = vec![target_row(
        ID_USAGE_TARGET,
        section,
        state,
        &host_id,
        "使用情况",
    )];
    if !connected {
        rows.push(host::offline_row(
            ID_USAGE_OFFLINE,
            section,
            &label,
            "使用情况",
        ));
        return rows;
    }
    let can_list = usage_list_supported(state, &host_id);
    if !can_list {
        rows.push(host::unsupported_row(
            ID_USAGE_UNSUPPORTED,
            section,
            usage::USAGE_LIST_METHOD,
            "使用情况",
        ));
        return rows;
    }

    let list_value = match &cache.usage_list {
        Some(list) => format_usage_list_summary(list, state.usage.display_as),
        None if cache.usage_loading || cache.usage_refreshing => "正在获取主机额度…".to_owned(),
        None if cache.usage_error.is_some() => "额度加载失败，按 r 重试".to_owned(),
        None => "尚未加载主机额度，按 r 刷新".to_owned(),
    };
    rows.push(host::make_row(
        ID_USAGE_LIST_SUMMARY,
        section,
        "主机额度",
        "额度摘要",
        Some(format!(
            "按所选主机路由 provider.usage.list.request，使用当前展示口径（{}）。",
            match state.usage.display_as {
                UsageDisplayAs::Used => "已用",
                UsageDisplayAs::Remaining => "剩余",
            }
        )),
        &[
            "host", "usage", "quota", "provider", "主机", "额度", "用量",
        ],
        SettingControl::ReadOnly { value: list_value },
        true,
        false,
        None,
    ));
    rows.push(host::make_row(
        ID_USAGE_REFRESH,
        section,
        "主机额度",
        "刷新主机额度",
        Some(
            "强制刷新所选主机额度（provider.usage.list.request 携带 forceRefresh）。".to_owned(),
        ),
        &[
            "host", "usage", "refresh", "quota", "刷新", "额度", "用量",
        ],
        SettingControl::Action {
            button_label: "刷新额度".to_owned(),
            destructive: false,
        },
        can_list,
        cache.usage_loading || cache.usage_refreshing,
        cache.usage_error.clone(),
    ));

    let can_ledger = usage_ledger_supported(state, &host_id);
    if can_ledger {
        rows.push(host::make_row(
            ID_USAGE_LEDGER_RANGE,
            section,
            "额度历史",
            "历史周期",
            Some("切换 Token 历史统计周期并重新查询所选主机（热生效）。".to_owned()),
            &[
                "host", "usage", "ledger", "range", "period", "历史", "周期", "用量",
            ],
            SettingControl::Select {
                value_id: usage_range_id(cache.usage_range).to_owned(),
                value_label: usage_range_label(cache.usage_range).to_owned(),
                options: vec![
                    SelectOption {
                        id: "24h".to_owned(),
                        label: "24 小时 (24h)".to_owned(),
                    },
                    SelectOption {
                        id: "7d".to_owned(),
                        label: "7 天 (7d)".to_owned(),
                    },
                    SelectOption {
                        id: "30d".to_owned(),
                        label: "30 天 (30d)".to_owned(),
                    },
                ],
            },
            !cache.ledger_loading,
            false,
            None,
        ));
        let ledger_value = match &cache.usage_ledger {
            Some(summary) => format_usage_ledger_summary(summary),
            None if cache.ledger_loading => "正在获取 Token 历史…".to_owned(),
            None if cache.ledger_error.is_some() => "历史加载失败，按 r 重试".to_owned(),
            None => "尚未加载 Token 历史，按 r 刷新".to_owned(),
        };
        rows.push(host::make_row(
            ID_USAGE_LEDGER_SUMMARY,
            section,
            "额度历史",
            "Token 历史摘要",
            Some(format!(
                "按所选主机路由 provider.usage.ledger.request（当前周期 {}）。",
                usage_range_label(cache.usage_range)
            )),
            &[
                "host", "usage", "ledger", "history", "tokens", "历史", "用量",
            ],
            SettingControl::ReadOnly {
                value: ledger_value,
            },
            true,
            false,
            None,
        ));
        rows.push(host::make_row(
            ID_USAGE_LEDGER_REFRESH,
            section,
            "额度历史",
            "刷新 Token 历史",
            Some("按当前周期重新查询所选主机的 Token 使用历史。".to_owned()),
            &[
                "host", "usage", "ledger", "refresh", "刷新", "历史", "用量",
            ],
            SettingControl::Action {
                button_label: "刷新历史".to_owned(),
                destructive: false,
            },
            true,
            cache.ledger_loading,
            cache.ledger_error.clone(),
        ));
    } else {
        rows.push(host::make_row(
            ID_USAGE_LEDGER_UNSUPPORTED,
            section,
            "额度历史",
            "Token 历史",
            None,
            &["host", "usage", "ledger", "unsupported", "历史", "升级"],
            SettingControl::ReadOnly {
                value: "当前主机 daemon 不支持 provider.usage.ledger.request，无法查看 Token 历史。"
                    .to_owned(),
            },
            false,
            false,
            None,
        ));
    }

    if effective_host_id(&host_id) == crate::client::LOCAL_HOST_ID {
        rows.push(host::make_row(
            ID_USAGE_OPEN,
            section,
            "本机用量",
            "管理本机用量与 Pin 窗口",
            Some(
                "打开 Usage 弹窗查看额度明细与 Pin 窗口；本机展示偏好（已用/剩余、底栏角标开关）也可在「应用 → 通用」管理。"
                    .to_owned(),
            ),
            &["host", "usage", "open", "modal", "pin", "用量", "弹窗"],
            SettingControl::Action {
                button_label: "打开用量弹窗 (u) →".to_owned(),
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
// Provider diagnostic report sub-view
// ---------------------------------------------------------------------------

fn provider_display_name(state: &AppState, host_id: &str, provider: &str) -> String {
    let host = effective_host_id(host_id);
    state
        .provider_settings
        .cache(host)
        .and_then(|cache| cache.snapshot_entries.as_ref())
        .and_then(|entries| entries.iter().find(|entry| entry.provider == provider))
        .map(|entry| entry.display_name().to_owned())
        .unwrap_or_else(|| provider.to_owned())
}

fn provider_diagnostic_title(state: &AppState, host_id: &str, provider: &str) -> String {
    let host = effective_host_id(host_id);
    let label = host::host_label(state, host);
    let name = provider_display_name(state, host, provider);
    format!("Provider 诊断 · {name} ({provider}) · {label}")
}

fn update_provider_report_view(
    state: &mut AppState,
    host_id: &str,
    provider: &str,
    body: Option<String>,
    loading: bool,
    error: Option<String>,
) {
    let expected = provider_diagnostic_title(state, host_id, provider);
    let Some(Modal::Settings(modal)) = &mut state.modal else {
        return;
    };
    if modal.section != SettingsSectionId::HostProviders {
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

pub fn open_provider_diagnostic(
    state: &mut AppState,
    modal: &mut SettingsModal,
    item_id: &str,
) -> Vec<Action> {
    let Some(provider) = item_id.strip_prefix(ID_PROVIDER_PREFIX) else {
        return Vec::new();
    };
    if provider.is_empty() {
        return Vec::new();
    }
    let provider = provider.to_owned();
    let host = host::selected_host_id(state);
    let connected = host::host_connected(state, &host);
    let supported = connected && diagnostic_supported(state, &host);
    let title = provider_diagnostic_title(state, &host, &provider);
    let body = state
        .provider_settings
        .cache(&host)
        .and_then(|cache| cache.diagnostics.get(&provider))
        .cloned()
        .unwrap_or_default();
    if !supported {
        let message = if !connected {
            "主机离线，无法运行 Provider 诊断".to_owned()
        } else {
            "当前主机 daemon 不支持 provider.diagnostic.request，请升级 aitd".to_owned()
        };
        modal.subview = SettingsSubView::ReportView {
            title,
            body,
            scroll: 0,
            loading: false,
            error: Some(message.clone()),
        };
        let cache = state.provider_settings.cache_mut(&host);
        cache.diagnostic_target = Some(provider.clone());
        cache.diagnostic_errors.insert(provider, message.clone());
        state.status_message = message;
        return Vec::new();
    }
    let already_loading = state
        .provider_settings
        .cache(&host)
        .is_some_and(|cache| cache.diagnostic_loading.contains(&provider));
    {
        let cache = state.provider_settings.cache_mut(&host);
        cache.diagnostic_target = Some(provider.clone());
        cache.diagnostic_errors.remove(&provider);
        if !already_loading {
            cache.diagnostic_loading.insert(provider.clone());
        }
    }
    modal.detail_scroll = 0;
    modal.subview = SettingsSubView::ReportView {
        title,
        body,
        scroll: 0,
        loading: true,
        error: None,
    };
    if already_loading {
        return Vec::new();
    }
    vec![state.issue_host_rpc(
        &host,
        PROVIDER_DIAGNOSTIC,
        json!({ "provider": provider }),
        RequestKind::SettingsProviderDiagnostic { provider },
    )]
}

pub fn retry_provider_diagnostic_report(
    state: &mut AppState,
    modal: &mut SettingsModal,
) -> Vec<Action> {
    let title = match &modal.subview {
        SettingsSubView::ReportView { title, .. } if title.starts_with("Provider 诊断") => {
            title.clone()
        }
        _ => return Vec::new(),
    };
    let host = host::selected_host_id(state);
    let provider = state
        .provider_settings
        .cache(&host)
        .and_then(|cache| cache.diagnostic_target.clone())
        .or_else(|| {
            title
                .split_once('(')
                .and_then(|(_, rest)| rest.split_once(')'))
                .map(|(provider, _)| provider.to_owned())
        });
    let Some(provider) = provider.filter(|provider| !provider.trim().is_empty()) else {
        return Vec::new();
    };
    open_provider_diagnostic(state, modal, &format!("{ID_PROVIDER_PREFIX}{provider}"))
}

// ---------------------------------------------------------------------------
// Changes / retries
// ---------------------------------------------------------------------------

fn set_row_error(state: &mut AppState, host_id: &str, item_id: &str, message: &str) {
    let host = effective_host_id(host_id).to_owned();
    state
        .host_settings
        .cache_mut(&host)
        .row_errors
        .insert(item_id.to_owned(), message.to_owned());
    state.status_message = message.to_owned();
}

fn metadata_apply_change(state: &mut AppState, change: SettingChange) -> Vec<Action> {
    let host_id = host::selected_host_id(state);
    match (change.item_id.as_str(), change.value) {
        (ID_METADATA_SELECTION, SettingValue::Select(value)) => match value.as_str() {
            "automatic" => {
                state
                    .provider_settings
                    .cache_mut(&host_id)
                    .metadata_draft_preferred = false;
                let actions = host::apply_patch_change(
                    state,
                    &host_id,
                    ID_METADATA_SELECTION,
                    SettingsSectionId::HostMetadata,
                    SettingValue::Select("automatic".to_owned()),
                    json!({ "metadataGeneration": { "providers": [] } }),
                );
                if actions.is_empty() {
                    let message = if !host::host_connected(state, &host_id) {
                        "主机离线，无法修改元数据生成设置".to_owned()
                    } else {
                        "当前主机 daemon 不支持此能力，请升级 aitd".to_owned()
                    };
                    set_row_error(state, &host_id, ID_METADATA_SELECTION, &message);
                }
                actions
            }
            "preferred" => {
                if !catalog_supported(state, &host_id) {
                    let message = "当前主机 daemon 不支持模型目录（provider.available.list.request / provider.models.list.request），无法选择首选模型".to_owned();
                    set_row_error(state, &host_id, ID_METADATA_SELECTION, &message);
                    return Vec::new();
                }
                let already_configured = state
                    .host_settings
                    .cache(&host_id)
                    .and_then(|cache| cache.config.as_ref())
                    .and_then(|config| config.raw().get("metadataGeneration"))
                    .and_then(|metadata| metadata.get("providers"))
                    .and_then(Value::as_array)
                    .is_some_and(|providers| !providers.is_empty());
                if already_configured {
                    state.status_message = "设置已保存".to_owned();
                    return Vec::new();
                }
                state
                    .provider_settings
                    .cache_mut(&host_id)
                    .metadata_draft_preferred = true;
                {
                    let host_cache = state.host_settings.cache_mut(&host_id);
                    host_cache.row_errors.remove(ID_METADATA_SELECTION);
                    host_cache.failed_changes.remove(ID_METADATA_SELECTION);
                }
                state.status_message = "请选择首选模型".to_owned();
                let (loaded, loading, error) = state
                    .provider_settings
                    .cache(&host_id)
                    .map(|cache| {
                        (
                            cache.catalog_loaded,
                            cache.catalog_loading,
                            cache.catalog_error.clone(),
                        )
                    })
                    .unwrap_or((false, false, None));
                if loaded {
                    ensure_catalog_models_actions(state, &host_id)
                } else if !loading && error.is_none() {
                    request_catalog_providers(state, &host_id)
                        .into_iter()
                        .collect()
                } else {
                    Vec::new()
                }
            }
            _ => {
                set_row_error(state, &host_id, ID_METADATA_SELECTION, "无效的设置值");
                Vec::new()
            }
        },
        (ID_METADATA_MODEL, SettingValue::Select(value)) => {
            let Some((provider, model)) = decode_model_choice(&value) else {
                set_row_error(state, &host_id, ID_METADATA_MODEL, "无效的首选模型");
                return Vec::new();
            };
            let entry = if model.is_empty() {
                json!({ "provider": provider })
            } else {
                json!({ "provider": provider, "model": model })
            };
            let actions = host::apply_patch_change(
                state,
                &host_id,
                ID_METADATA_MODEL,
                SettingsSectionId::HostMetadata,
                SettingValue::Select(value),
                json!({ "metadataGeneration": { "providers": [entry] } }),
            );
            if actions.is_empty() {
                let message = if !host::host_connected(state, &host_id) {
                    "主机离线，无法修改首选模型".to_owned()
                } else {
                    "当前主机 daemon 不支持此能力，请升级 aitd".to_owned()
                };
                set_row_error(state, &host_id, ID_METADATA_MODEL, &message);
            } else {
                state
                    .provider_settings
                    .cache_mut(&host_id)
                    .metadata_draft_preferred = false;
            }
            actions
        }
        (ID_METADATA_CATALOG_LOAD, SettingValue::Action) => {
            request_catalog_refresh(state, &host_id)
        }
        _ => Vec::new(),
    }
}

fn providers_apply_change(state: &mut AppState, change: SettingChange) -> Vec<Action> {
    let host_id = host::selected_host_id(state);
    let id = change.item_id.as_str();
    if id == ID_PROVIDERS_REFRESH {
        return match change.value {
            SettingValue::Action => match refresh_snapshot_action(state, &host_id) {
                Some(action) => vec![action],
                None => {
                    if !host::host_connected(state, &host_id) {
                        state.status_message = "主机离线，无法刷新 Provider 快照".to_owned();
                    } else if !snapshot_supported(state, &host_id) {
                        state.status_message =
                            "当前主机 daemon 不支持 provider.snapshot.get.request，请升级 aitd"
                                .to_owned();
                    }
                    Vec::new()
                }
            },
            _ => Vec::new(),
        };
    }
    if id.starts_with(ID_PROVIDER_PREFIX) {
        let SettingValue::Bool(enabled) = change.value else {
            return Vec::new();
        };
        let provider = id
            .strip_prefix(ID_PROVIDER_PREFIX)
            .unwrap_or_default()
            .to_owned();
        if provider.is_empty() {
            return Vec::new();
        }
        if !host::host_connected(state, &host_id) {
            let message = "主机离线，无法修改 Provider 配置".to_owned();
            set_row_error(state, &host_id, id, &message);
            return Vec::new();
        }
        if provider_configuration_readonly(state, &host_id) {
            let message =
                "当前主机由原生 CLI 管理提供方（providerConfiguration=false），开关只读"
                    .to_owned();
            set_row_error(state, &host_id, id, &message);
            return Vec::new();
        }
        let can_config = state.supports_method_for_host(&host_id, host::DAEMON_CONFIG_GET)
            && state.supports_method_for_host(&host_id, host::DAEMON_CONFIG_SET);
        if !can_config {
            let message = "当前主机 daemon 不支持修改主机配置，请升级 aitd".to_owned();
            set_row_error(state, &host_id, id, &message);
            return Vec::new();
        }
        let actions = host::apply_patch_change(
            state,
            &host_id,
            id,
            SettingsSectionId::HostProviders,
            SettingValue::Bool(enabled),
            json!({ "providers": { provider: { "enabled": enabled } } }),
        );
        if actions.is_empty()
            && !state
                .host_settings
                .cache(&host_id)
                .is_some_and(|cache| cache.saving.contains(id))
        {
            let message = "主机配置尚未加载，无法切换 Provider 启用状态".to_owned();
            set_row_error(state, &host_id, id, &message);
        }
        return actions;
    }
    Vec::new()
}

fn usage_apply_change(state: &mut AppState, change: SettingChange) -> Vec<Action> {
    let host_id = host::selected_host_id(state);
    let id = change.item_id.as_str();
    match (id, change.value) {
        (ID_USAGE_REFRESH, SettingValue::Action) => {
            if !host::host_connected(state, &host_id) {
                state.status_message = "主机离线，无法刷新额度".to_owned();
                return Vec::new();
            }
            if !usage_list_supported(state, &host_id) {
                state.status_message =
                    "当前主机 daemon 不支持 provider.usage.list.request，请升级 aitd".to_owned();
                return Vec::new();
            }
            state
                .provider_settings
                .cache_mut(&host_id)
                .usage_error = None;
            request_usage_list(state, &host_id, true)
                .into_iter()
                .collect()
        }
        (ID_USAGE_LEDGER_REFRESH, SettingValue::Action) => {
            if !host::host_connected(state, &host_id) {
                state.status_message = "主机离线，无法刷新 Token 历史".to_owned();
                return Vec::new();
            }
            if !usage_ledger_supported(state, &host_id) {
                state.status_message =
                    "当前主机 daemon 不支持 provider.usage.ledger.request，请升级 aitd".to_owned();
                return Vec::new();
            }
            let range = state
                .provider_settings
                .cache(&host_id)
                .map(|cache| cache.usage_range)
                .unwrap_or_default();
            request_usage_ledger(state, &host_id, range)
                .into_iter()
                .collect()
        }
        (ID_USAGE_LEDGER_RANGE, SettingValue::Select(value)) => {
            let Some(range) = parse_usage_range(&value) else {
                set_row_error(state, &host_id, ID_USAGE_LEDGER_RANGE, "无效的历史周期");
                return Vec::new();
            };
            {
                let cache = state.provider_settings.cache_mut(&host_id);
                cache.usage_range = range;
                cache.usage_ledger = None;
                cache.ledger_error = None;
                cache.ledger_loading = false;
            }
            if !host::host_connected(state, &host_id) {
                state.status_message = "主机离线，无法查询 Token 历史".to_owned();
                return Vec::new();
            }
            if !usage_ledger_supported(state, &host_id) {
                state.provider_settings.cache_mut(&host_id).ledger_error = Some(
                    "当前主机 daemon 不支持 provider.usage.ledger.request，请升级 aitd".to_owned(),
                );
                return Vec::new();
            }
            request_usage_ledger(state, &host_id, range)
                .into_iter()
                .collect()
        }
        (ID_USAGE_OPEN, SettingValue::Action) => {
            if effective_host_id(&host_id) == crate::client::LOCAL_HOST_ID {
                state.open_usage_modal()
            } else {
                state.status_message = "仅本机可打开本机 Usage 弹窗".to_owned();
                Vec::new()
            }
        }
        _ => Vec::new(),
    }
}

pub fn apply_change(state: &mut AppState, change: SettingChange) -> Vec<Action> {
    match change.section {
        SettingsSectionId::HostMetadata => metadata_apply_change(state, change),
        SettingsSectionId::HostProviders => providers_apply_change(state, change),
        SettingsSectionId::HostUsage => usage_apply_change(state, change),
        _ => Vec::new(),
    }
}

fn failed_change_retry(
    state: &mut AppState,
    host_id: &str,
    section: SettingsSectionId,
    row_id: &str,
) -> Option<Vec<Action>> {
    let value = state
        .host_settings
        .hosts
        .get(host_id)
        .and_then(|cache| cache.failed_changes.get(row_id))
        .cloned()?;
    Some(apply_change(
        state,
        SettingChange {
            item_id: SettingItemId::from(row_id),
            section,
            value,
        },
    ))
}

pub fn retry_or_refresh(
    state: &mut AppState,
    modal: &mut SettingsModal,
    row_id: Option<&str>,
) -> Vec<Action> {
    if matches!(modal.subview, SettingsSubView::ReportView { .. }) {
        return retry_provider_diagnostic_report(state, modal);
    }
    let host_id = host::selected_host_id(state);
    let mut actions = Vec::new();
    match modal.section {
        SettingsSectionId::HostMetadata => {
            if let Some(row_id) = row_id
                && let Some(retried) = failed_change_retry(
                    state,
                    &host_id,
                    SettingsSectionId::HostMetadata,
                    row_id,
                )
            {
                sync_modal_state(state);
                return retried;
            }
            let retry_catalog = row_id == Some(ID_METADATA_CATALOG_LOAD)
                || state
                    .provider_settings
                    .cache(&host_id)
                    .is_some_and(|cache| cache.catalog_error.is_some());
            if retry_catalog {
                actions.extend(request_catalog_refresh(state, &host_id));
            }
            {
                let cache = state.host_settings.cache_mut(&host_id);
                cache.row_errors.clear();
                cache.failed_changes.clear();
                cache.refresh_error = None;
            }
            if host::host_connected(state, &host_id)
                && state.supports_method_for_host(&host_id, host::DAEMON_CONFIG_GET)
                && let Some(action) = host::request_config_get_action(state, &host_id)
            {
                actions.push(action);
            }
        }
        SettingsSectionId::HostProviders => {
            if let Some(row_id) = row_id
                && row_id.starts_with(ID_PROVIDER_PREFIX)
                && let Some(retried) = failed_change_retry(
                    state,
                    &host_id,
                    SettingsSectionId::HostProviders,
                    row_id,
                )
            {
                sync_modal_state(state);
                return retried;
            }
            if !host::host_connected(state, &host_id) {
                state.status_message = "主机离线，无法刷新 Provider 快照".to_owned();
            } else if !snapshot_supported(state, &host_id) {
                state.status_message =
                    "当前主机 daemon 不支持 provider.snapshot.get.request，请升级 aitd".to_owned();
            } else if let Some(action) = refresh_snapshot_action(state, &host_id) {
                actions.push(action);
            }
        }
        SettingsSectionId::HostUsage => {
            if !host::host_connected(state, &host_id) {
                state.status_message = "主机离线，无法刷新用量数据".to_owned();
            } else {
                let range = state
                    .provider_settings
                    .cache(&host_id)
                    .map(|cache| cache.usage_range)
                    .unwrap_or_default();
                {
                    let cache = state.provider_settings.cache_mut(&host_id);
                    cache.usage_error = None;
                    cache.ledger_error = None;
                }
                if usage_list_supported(state, &host_id)
                    && let Some(action) = request_usage_list(state, &host_id, true)
                {
                    actions.push(action);
                }
                if usage_ledger_supported(state, &host_id) {
                    {
                        let cache = state.provider_settings.cache_mut(&host_id);
                        cache.usage_ledger = None;
                        cache.ledger_loading = false;
                    }
                    if let Some(action) = request_usage_ledger(state, &host_id, range) {
                        actions.push(action);
                    }
                }
                if actions.is_empty() && !usage_list_supported(state, &host_id) {
                    state.status_message =
                        "当前主机 daemon 不支持 provider.usage.list.request，请升级 aitd"
                            .to_owned();
                }
            }
        }
        _ => {}
    }
    sync_modal_state(state);
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ConnectionStatus, HostInfo, SettingsPaneFocus};
    use crossterm::event::KeyCode;
    use serde_json::json;

    fn host_caps() -> Vec<String> {
        vec![
            host::DAEMON_CONFIG_GET,
            host::DAEMON_CONFIG_SET,
            PROVIDER_SNAPSHOT_GET,
            PROVIDER_SNAPSHOT_REFRESH,
            PROVIDER_DIAGNOSTIC,
            "provider.available.list.request",
            "provider.models.list.request",
            "provider.usage.list.request",
            "provider.usage.ledger.request",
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
        if host_id != crate::client::LOCAL_HOST_ID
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

    fn config_result(config: Value) -> Value {
        json!({ "config": config })
    }

    fn connected_state() -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.25".to_owned(),
        };
        let _ = connect_host(&mut state, crate::client::LOCAL_HOST_ID, None, host_caps());
        state.on_rpc_result_for_host(
            host::DAEMON_CONFIG_GET,
            config_result(json!({
                "mcp": {"injectIntoAgents": true, "acceptPeers": false},
                "providers": {"codex": {"enabled": true}, "claude": {"enabled": false}},
                "metadataGeneration": {"providers": []},
                "autoArchiveAfterMerge": false,
                "gitWorktreeSubcommand": "worktree",
                "appendSystemPrompt": ""
            })),
            crate::client::LOCAL_HOST_ID,
        );
        state
    }

    fn open_section(state: &mut AppState, section: SettingsSectionId) {
        state.modal = Some(Modal::Settings(Box::new(SettingsModal {
            section,
            ..Default::default()
        })));
    }

    fn rows_for(state: &AppState, section: SettingsSectionId) -> Vec<SettingRowSpec> {
        section_rows(state, section)
    }

    fn row<'a>(rows: &'a [SettingRowSpec], id: &str) -> &'a SettingRowSpec {
        rows.iter()
            .find(|row| row.id.as_str() == id)
            .unwrap_or_else(|| {
                panic!(
                    "missing row {id}; have {:?}",
                    rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>()
                )
            })
    }

    fn snapshot_payload() -> Value {
        json!({
            "entries": [
                {
                    "provider": "codex",
                    "label": "Codex",
                    "status": "ready",
                    "enabled": true,
                    "models": [
                        {"id": "gpt-5", "label": "GPT-5", "isDefault": true},
                        {"id": "hidden", "label": "Hidden", "isSelectable": false}
                    ]
                },
                {
                    "provider": "claude",
                    "status": "ready",
                    "enabled": false,
                    "models": [{"id": "sonnet", "label": "Sonnet"}]
                },
                {
                    "provider": "broken",
                    "status": "error",
                    "enabled": true,
                    "error": "missing api key"
                },
                {
                    "provider": "missing",
                    "status": "unavailable",
                    "enabled": true
                }
            ],
            "revision": 7,
            "generation": "gen-1"
        })
    }

    fn deliver_snapshot(state: &mut AppState, host_id: &str, payload: Value) {
        state.on_rpc_result_for_host(PROVIDER_SNAPSHOT_GET, payload, host_id);
    }

    fn setting_change(
        state: &mut AppState,
        section: SettingsSectionId,
        id: &str,
        value: SettingValue,
    ) -> Vec<Action> {
        state.apply_setting_change(SettingChange {
            item_id: SettingItemId::from(id),
            section,
            value,
        })
    }

    fn input_key(state: &mut AppState, code: KeyCode) -> Vec<Action> {
        crate::ui::input::handle_key(
            state,
            crossterm::event::KeyEvent::new(code, crossterm::event::KeyModifiers::NONE),
        )
    }

    #[test]
    fn provider_snapshot_rows_group_status_and_show_model_details() {
        let mut state = connected_state();
        open_section(&mut state, SettingsSectionId::HostProviders);
        deliver_snapshot(&mut state, crate::client::LOCAL_HOST_ID, snapshot_payload());
        let rows = rows_for(&state, SettingsSectionId::HostProviders);
        let codex = row(&rows, "host.providers.item.codex");
        assert_eq!(codex.group_title, "可用");
        assert!(matches!(codex.control, SettingControl::Switch { value: true }));
        let description = codex.description.as_deref().unwrap();
        assert!(description.contains("1 个模型"), "{description}");
        assert!(description.contains("默认 GPT-5"), "{description}");
        let claude = row(&rows, "host.providers.item.claude");
        assert!(matches!(claude.control, SettingControl::Switch { value: false }));
        let broken = row(&rows, "host.providers.item.broken");
        assert_eq!(broken.group_title, "需要处理");
        assert!(broken.description.as_deref().unwrap().contains("missing api key"));
        let missing = row(&rows, "host.providers.item.missing");
        assert_eq!(missing.group_title, "未安装");
        let groups: Vec<&str> = rows
            .iter()
            .filter(|row| row.id.as_str().starts_with(ID_PROVIDER_PREFIX))
            .map(|row| row.group_title)
            .collect();
        let first_available = groups.iter().position(|g| *g == "可用").unwrap();
        let first_missing = groups.iter().position(|g| *g == "未安装").unwrap();
        assert!(first_missing > first_available);
        assert_eq!(
            state
                .provider_settings
                .cache(crate::client::LOCAL_HOST_ID)
                .unwrap()
                .snapshot_revision,
            Some(7)
        );
    }

    #[test]
    fn old_daemon_provider_gate_and_feature_readonly() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.25".to_owned(),
        };
        connect_host(
            &mut state,
            crate::client::LOCAL_HOST_ID,
            None,
            vec![
                host::DAEMON_CONFIG_GET.to_owned(),
                host::DAEMON_CONFIG_SET.to_owned(),
            ],
        );
        let rows = rows_for(&state, SettingsSectionId::HostProviders);
        let unsupported = row(&rows, ID_PROVIDERS_UNSUPPORTED);
        assert!(
            unsupported
                .description
                .as_deref()
                .unwrap()
                .contains(PROVIDER_SNAPSHOT_GET)
        );
        assert!(!rows.iter().any(|row| row.id.as_str().starts_with(ID_PROVIDER_PREFIX)));

        let mut state = connected_state();
        state
            .host_registry
            .ensure(crate::client::LOCAL_HOST_ID)
            .features
            .push("providerConfiguration=false".to_owned());
        open_section(&mut state, SettingsSectionId::HostProviders);
        deliver_snapshot(&mut state, crate::client::LOCAL_HOST_ID, snapshot_payload());
        let rows = rows_for(&state, SettingsSectionId::HostProviders);
        let codex = row(&rows, "host.providers.item.codex");
        assert!(!codex.enabled);
        assert!(
            codex
                .description
                .as_deref()
                .unwrap()
                .contains("providerConfiguration=false")
        );
        let actions = setting_change(
            &mut state,
            SettingsSectionId::HostProviders,
            "host.providers.item.codex",
            SettingValue::Bool(false),
        );
        assert!(actions.is_empty());
        assert!(
            state
                .host_settings
                .cache(crate::client::LOCAL_HOST_ID)
                .unwrap()
                .row_errors
                .contains_key("host.providers.item.codex")
        );
    }

    #[test]
    fn provider_toggle_uses_minimal_patch_rolls_back_and_retries() {
        let mut state = connected_state();
        open_section(&mut state, SettingsSectionId::HostProviders);
        deliver_snapshot(&mut state, crate::client::LOCAL_HOST_ID, snapshot_payload());
        let actions = setting_change(
            &mut state,
            SettingsSectionId::HostProviders,
            "host.providers.item.codex",
            SettingValue::Bool(false),
        );
        let request = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) if request.method == host::DAEMON_CONFIG_SET => {
                    Some(request.clone())
                }
                _ => None,
            })
            .expect("config set action");
        assert_eq!(
            request.params,
            json!({"config": {"providers": {"codex": {"enabled": false}}}})
        );
        let cache = state
            .host_settings
            .cache(crate::client::LOCAL_HOST_ID)
            .unwrap();
        assert!(cache.saving.contains("host.providers.item.codex"));
        assert_eq!(provider_enabled_in_config(cache, "codex"), Some(false));
        state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            method: host::DAEMON_CONFIG_SET.to_owned(),
            request_id: Some(request.request_id),
            code: "forbidden".to_owned(),
            message: "admin required".to_owned(),
        });
        let cache = state
            .host_settings
            .cache(crate::client::LOCAL_HOST_ID)
            .unwrap();
        assert_eq!(provider_enabled_in_config(cache, "codex"), Some(true));
        assert!(
            cache
                .row_errors
                .get("host.providers.item.codex")
                .unwrap()
                .contains("无权")
        );
        let mut modal = match state.modal.take() {
            Some(Modal::Settings(modal)) => *modal,
            _ => unreachable!(),
        };
        let retry = retry_or_refresh(&mut state, &mut modal, Some("host.providers.item.codex"));
        assert!(retry.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == host::DAEMON_CONFIG_SET
        )));
        state.modal = Some(Modal::Settings(Box::new(modal)));
        state.on_rpc_result_for_host(
            host::DAEMON_CONFIG_SET,
            config_result(json!({
                "providers": {"codex": {"enabled": false}},
                "metadataGeneration": {"providers": []}
            })),
            crate::client::LOCAL_HOST_ID,
        );
        let cache = state
            .host_settings
            .cache(crate::client::LOCAL_HOST_ID)
            .unwrap();
        assert!(!cache.saving.contains("host.providers.item.codex"));
        assert_eq!(provider_enabled_in_config(cache, "codex"), Some(false));
    }

    #[test]
    fn provider_snapshot_load_retry_and_enter_diagnostic_space_toggle() {
        let mut state = connected_state();
        open_section(&mut state, SettingsSectionId::HostProviders);
        let actions = ensure_section_loaded(&mut state);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == PROVIDER_SNAPSHOT_GET
        )));
        let rows_loading = rows_for(&state, SettingsSectionId::HostProviders);
        assert!(rows_loading.iter().any(|row| row.id.as_str() == ID_PROVIDERS_LOADING));
        let request_id = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) if request.method == PROVIDER_SNAPSHOT_GET => {
                    Some(request.request_id.clone())
                }
                _ => None,
            })
            .unwrap();
        state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            method: PROVIDER_SNAPSHOT_GET.to_owned(),
            request_id: Some(request_id),
            code: "boom".to_owned(),
            message: "snapshot down".to_owned(),
        });
        assert_eq!(
            state
                .provider_settings
                .cache(crate::client::LOCAL_HOST_ID)
                .unwrap()
                .snapshot_error
                .as_deref(),
            Some("snapshot down")
        );
        let mut modal = match state.modal.take() {
            Some(Modal::Settings(modal)) => *modal,
            _ => unreachable!(),
        };
        let retry = retry_or_refresh(&mut state, &mut modal, None);
        let refresh_req = retry
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) if request.method == PROVIDER_SNAPSHOT_REFRESH => {
                    Some(request.clone())
                }
                _ => None,
            })
            .expect("refresh request");
        state.modal = Some(Modal::Settings(Box::new(modal)));
        let followup = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: refresh_req.host_id,
            method: PROVIDER_SNAPSHOT_REFRESH.to_owned(),
            request_id: refresh_req.request_id,
            result: json!({"acknowledged": true}),
        });
        assert!(followup.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == PROVIDER_SNAPSHOT_GET
        )));
        deliver_snapshot(&mut state, crate::client::LOCAL_HOST_ID, snapshot_payload());

        let selected_row = section_rows(&state, SettingsSectionId::HostProviders)
            .iter()
            .position(|row| row.id.as_str() == "host.providers.item.codex")
            .unwrap();
        if let Some(Modal::Settings(modal)) = &mut state.modal {
            modal.focus = SettingsPaneFocus::Detail;
            modal.detail_selected = selected_row;
        }
        let space_actions = input_key(&mut state, KeyCode::Char(' '));
        assert!(space_actions.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == host::DAEMON_CONFIG_SET
        )));
        let enter_actions = input_key(&mut state, KeyCode::Enter);
        assert!(enter_actions.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == PROVIDER_DIAGNOSTIC && params["provider"] == "codex"
        )));
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal))
                if matches!(&modal.subview, SettingsSubView::ReportView { loading: true, .. })
        ));
    }

    #[test]
    fn provider_diagnostic_report_updates_copies_reports_errors_and_retries() {
        let mut state = connected_state();
        open_section(&mut state, SettingsSectionId::HostProviders);
        deliver_snapshot(&mut state, crate::client::LOCAL_HOST_ID, snapshot_payload());
        let actions = setting_change(
            &mut state,
            SettingsSectionId::HostProviders,
            ID_PROVIDERS_REFRESH,
            SettingValue::Action,
        );
        let refresh_req = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) if request.method == PROVIDER_SNAPSHOT_REFRESH => {
                    Some(request.clone())
                }
                _ => None,
            })
            .expect("refresh action");
        assert!(refresh_req.params.as_object().unwrap().is_empty());
        let selected_row = section_rows(&state, SettingsSectionId::HostProviders)
            .iter()
            .position(|row| row.id.as_str() == "host.providers.item.broken")
            .unwrap();
        if let Some(Modal::Settings(modal)) = &mut state.modal {
            modal.focus = SettingsPaneFocus::Detail;
            modal.detail_selected = selected_row;
        }
        let actions = input_key(&mut state, KeyCode::Enter);
        let diag_req = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) if request.method == PROVIDER_DIAGNOSTIC => {
                    Some(request.clone())
                }
                _ => None,
            })
            .expect("diagnostic action");
        assert_eq!(diag_req.params["provider"], "broken");
        state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: diag_req.host_id,
            method: PROVIDER_DIAGNOSTIC.to_owned(),
            request_id: diag_req.request_id,
            result: json!({"provider": "broken", "diagnostic": "provider report body"}),
        });
        let body = match &state.modal {
            Some(Modal::Settings(modal)) => match &modal.subview {
                SettingsSubView::ReportView {
                    title,
                    body,
                    loading,
                    error,
                    ..
                } => {
                    assert!(title.starts_with("Provider 诊断"));
                    assert!(!*loading);
                    assert!(error.is_none());
                    body.clone()
                }
                _ => panic!("expected report view"),
            },
            _ => panic!("expected settings modal"),
        };
        assert_eq!(body, "provider report body");
        let copy = crate::ui::input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                KeyCode::Char('y'),
                crossterm::event::KeyModifiers::CONTROL,
            ),
        );
        assert!(
            matches!(copy.as_slice(), [Action::CopyText { text }] if text == "provider report body")
        );
        state
            .provider_settings
            .cache_mut(crate::client::LOCAL_HOST_ID)
            .diagnostic_errors
            .insert("broken".to_owned(), "failed".to_owned());
        if let Some(Modal::Settings(modal)) = &mut state.modal
            && let SettingsSubView::ReportView { error, .. } = &mut modal.subview
        {
            *error = Some("failed".to_owned());
        }
        let retry = input_key(&mut state, KeyCode::Char('r'));
        assert!(retry.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == PROVIDER_DIAGNOSTIC
        )));
    }

    #[test]
    fn metadata_automatic_preferred_catalog_selection_patches_and_rollback() {
        let mut state = connected_state();
        open_section(&mut state, SettingsSectionId::HostMetadata);
        let rows = rows_for(&state, SettingsSectionId::HostMetadata);
        let selection = row(&rows, ID_METADATA_SELECTION);
        assert!(matches!(
            &selection.control,
            SettingControl::Select { value_id, .. } if value_id == "automatic"
        ));
        assert!(rows.iter().all(|row| row.id.as_str() != ID_METADATA_MODEL));
        let actions = setting_change(
            &mut state,
            SettingsSectionId::HostMetadata,
            ID_METADATA_SELECTION,
            SettingValue::Select("preferred".to_owned()),
        );
        let catalog_req = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) if request.method == "provider.available.list.request" => {
                    Some(request.clone())
                }
                _ => None,
            })
            .expect("provider catalog request");
        let rows = rows_for(&state, SettingsSectionId::HostMetadata);
        assert!(rows.iter().any(|row| row.id.as_str() == ID_METADATA_MODEL));
        let catalog_actions = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: catalog_req.host_id,
            method: "provider.available.list.request".to_owned(),
            request_id: catalog_req.request_id,
            result: json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "claude", "available": true},
                {"provider": "offline", "available": false}
            ]}),
        });
        assert_eq!(
            catalog_actions
                .iter()
                .filter(|action| matches!(
                    action,
                    Action::Rpc(crate::state::RpcRequest { method, .. }) if method == "provider.models.list.request"
                ))
                .count(),
            2
        );
        for action in &catalog_actions {
            if let Action::Rpc(request) = action {
                let provider = request.params["provider"].as_str().unwrap();
                let models = if provider == "codex" {
                    json!({"provider": "codex", "models": [
                        {"id": "gpt-5", "label": "GPT-5"},
                        {"id": "o3", "label": "o3"}
                    ]})
                } else {
                    json!({"provider": "claude", "models": [{"id": "sonnet", "label": "Sonnet"}]})
                };
                state.on_client_event(crate::client::ClientEvent::RpcResult {
                    host_id: request.host_id.clone(),
                    method: request.method.clone(),
                    request_id: request.request_id.clone(),
                    result: models,
                });
            }
        }
        let rows = rows_for(&state, SettingsSectionId::HostMetadata);
        let model_row = row(&rows, ID_METADATA_MODEL);
        let options = match &model_row.control {
            SettingControl::Select { options, .. } => options.clone(),
            _ => panic!("expected model select"),
        };
        assert_eq!(options.len(), 3);
        assert!(
            options
                .iter()
                .any(|option| option.label.contains("codex") && option.label.contains("GPT-5"))
        );
        let chosen = options
            .iter()
            .find(|option| option.label.contains("o3"))
            .unwrap()
            .id
            .clone();
        let actions = setting_change(
            &mut state,
            SettingsSectionId::HostMetadata,
            ID_METADATA_MODEL,
            SettingValue::Select(chosen),
        );
        let request = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) if request.method == host::DAEMON_CONFIG_SET => {
                    Some(request.clone())
                }
                _ => None,
            })
            .expect("metadata patch");
        assert_eq!(
            request.params,
            json!({"config": {"metadataGeneration": {"providers": [{"provider": "codex", "model": "o3"}]}}})
        );
        state.on_rpc_result_for_host(
            host::DAEMON_CONFIG_SET,
            config_result(json!({
                "providers": {},
                "metadataGeneration": {"providers": [{"provider": "codex", "model": "o3"}]}
            })),
            crate::client::LOCAL_HOST_ID,
        );
        let rows = rows_for(&state, SettingsSectionId::HostMetadata);
        let selection = row(&rows, ID_METADATA_SELECTION);
        assert!(matches!(
            &selection.control,
            SettingControl::Select { value_id, .. } if value_id == "preferred"
        ));
        let model = row(&rows, ID_METADATA_MODEL);
        assert!(
            matches!(&model.control, SettingControl::Select { value_label, .. } if value_label.contains("o3")),
            "{:?}",
            model.control
        );
        let actions = setting_change(
            &mut state,
            SettingsSectionId::HostMetadata,
            ID_METADATA_SELECTION,
            SettingValue::Select("automatic".to_owned()),
        );
        let request = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) => Some(request.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            request.params,
            json!({"config": {"metadataGeneration": {"providers": []}}})
        );
        state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            method: host::DAEMON_CONFIG_SET.to_owned(),
            request_id: Some(request.request_id),
            code: "forbidden".to_owned(),
            message: "denied".to_owned(),
        });
        let rows = rows_for(&state, SettingsSectionId::HostMetadata);
        let selection = row(&rows, ID_METADATA_SELECTION);
        assert!(matches!(
            &selection.control,
            SettingControl::Select { value_id, .. } if value_id == "preferred"
        ));
        assert!(selection.error.is_some());
    }

    #[test]
    fn metadata_catalog_unsupported_gate_and_realtime_config_event_updates_rows() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.25".to_owned(),
        };
        connect_host(
            &mut state,
            crate::client::LOCAL_HOST_ID,
            None,
            vec![
                host::DAEMON_CONFIG_GET.to_owned(),
                host::DAEMON_CONFIG_SET.to_owned(),
                PROVIDER_SNAPSHOT_GET.to_owned(),
            ],
        );
        open_section(&mut state, SettingsSectionId::HostMetadata);
        state.on_rpc_result_for_host(
            host::DAEMON_CONFIG_GET,
            config_result(json!({
                "providers": {},
                "metadataGeneration": {"providers": []}
            })),
            crate::client::LOCAL_HOST_ID,
        );
        let rows = rows_for(&state, SettingsSectionId::HostMetadata);
        let selection = row(&rows, ID_METADATA_SELECTION);
        assert!(!selection.enabled);
        assert!(
            selection
                .description
                .as_deref()
                .unwrap()
                .contains("仅可使用自动模式")
        );
        let actions = setting_change(
            &mut state,
            SettingsSectionId::HostMetadata,
            ID_METADATA_SELECTION,
            SettingValue::Select("preferred".to_owned()),
        );
        assert!(actions.is_empty());
        assert!(
            !state
                .provider_settings
                .cache(crate::client::LOCAL_HOST_ID)
                .unwrap()
                .metadata_draft_preferred
        );
        state.on_event_for_host(
            host::DAEMON_CONFIG_CHANGED_EVENT,
            &json!({
                "status": "daemon_config_changed",
                "config": {
                    "providers": {"codex": {"enabled": false}},
                    "metadataGeneration": {"providers": [{"provider": "codex", "model": "gpt-5"}]}
                }
            }),
            crate::client::LOCAL_HOST_ID,
        );
        let rows = rows_for(&state, SettingsSectionId::HostMetadata);
        let selection = row(&rows, ID_METADATA_SELECTION);
        assert!(matches!(
            &selection.control,
            SettingControl::Select { value_id, .. } if value_id == "preferred"
        ));
        open_section(&mut state, SettingsSectionId::HostProviders);
        deliver_snapshot(&mut state, crate::client::LOCAL_HOST_ID, snapshot_payload());
        let provider_rows = rows_for(&state, SettingsSectionId::HostProviders);
        let codex = row(&provider_rows, "host.providers.item.codex");
        assert!(matches!(codex.control, SettingControl::Switch { value: false }));
    }

    #[test]
    fn multi_host_usage_routes_isolated_and_refreshes_list_ledger_range() {
        let mut state = connected_state();
        let _ = connect_host(&mut state, "node-remote", Some("Remote"), host_caps());
        state.host_settings.selected_host_id = Some("node-remote".to_owned());
        open_section(&mut state, SettingsSectionId::HostUsage);
        let actions = ensure_section_loaded(&mut state);
        let list_req = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) if request.method == usage::USAGE_LIST_METHOD => {
                    Some(request.clone())
                }
                _ => None,
            })
            .expect("usage list request");
        let ledger_req = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) if request.method == usage::USAGE_LEDGER_METHOD => {
                    Some(request.clone())
                }
                _ => None,
            })
            .expect("usage ledger request");
        assert_eq!(list_req.host_id, "node-remote");
        assert_eq!(ledger_req.host_id, "node-remote");
        state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: list_req.host_id,
            method: usage::USAGE_LIST_METHOD.to_owned(),
            request_id: list_req.request_id,
            result: json!({
                "fetchedAt": "2026-12-23T00:00:00Z",
                "providers": [{
                    "providerId": "claude",
                    "displayName": "Claude Code",
                    "status": "available",
                    "windows": [{
                        "id": "5h",
                        "label": "5h",
                        "usedPct": 42.0,
                        "resetsAt": "2099-01-01T00:00:00Z"
                    }]
                }]
            }),
        });
        state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: ledger_req.host_id,
            method: usage::USAGE_LEDGER_METHOD.to_owned(),
            request_id: ledger_req.request_id,
            result: json!({
                "rows": [{
                    "key": {"provider": "claude", "model": "sonnet", "day": "2026-12-23"},
                    "calls": 4,
                    "inputTokens": 1200,
                    "outputTokens": 300,
                    "costReportedRequests": 4,
                    "reportedCostUsd": 0.25
                }]
            }),
        });
        let remote_rows = rows_for(&state, SettingsSectionId::HostUsage);
        let summary = row(&remote_rows, ID_USAGE_LIST_SUMMARY);
        match &summary.control {
            SettingControl::ReadOnly { value } => {
                assert!(value.contains("Claude Code"), "{value}");
                assert!(value.contains("42%"), "{value}");
            }
            _ => panic!("expected read-only summary"),
        }
        let ledger_summary = row(&remote_rows, ID_USAGE_LEDGER_SUMMARY);
        match &ledger_summary.control {
            SettingControl::ReadOnly { value } => {
                assert!(value.contains("1.5"), "{value}");
                assert!(value.contains("$0.25"), "{value}");
            }
            _ => panic!("expected read-only ledger summary"),
        }
        state.host_settings.selected_host_id = Some(crate::client::LOCAL_HOST_ID.to_owned());
        let local_rows = rows_for(&state, SettingsSectionId::HostUsage);
        let local_summary = row(&local_rows, ID_USAGE_LIST_SUMMARY);
        assert!(matches!(
            &local_summary.control,
            SettingControl::ReadOnly { value } if value.contains("尚未加载")
        ));
        let actions = setting_change(
            &mut state,
            SettingsSectionId::HostUsage,
            ID_USAGE_LEDGER_RANGE,
            SettingValue::Select("30d".to_owned()),
        );
        let request = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) if request.method == usage::USAGE_LEDGER_METHOD => {
                    Some(request.clone())
                }
                _ => None,
            })
            .expect("ledger 30d request");
        assert_eq!(request.host_id, crate::client::LOCAL_HOST_ID);
        assert!(request.params.get("from").is_some());
        assert_eq!(
            state
                .provider_settings
                .cache(crate::client::LOCAL_HOST_ID)
                .unwrap()
                .usage_range,
            UsageRange::Days30
        );
        let actions = setting_change(
            &mut state,
            SettingsSectionId::HostUsage,
            ID_USAGE_REFRESH,
            SettingValue::Action,
        );
        let request = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) => Some(request.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(request.params["forceRefresh"], true);
        state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            method: usage::USAGE_LIST_METHOD.to_owned(),
            request_id: Some(request.request_id),
            code: "forbidden".to_owned(),
            message: "no access".to_owned(),
        });
        let local_rows = rows_for(&state, SettingsSectionId::HostUsage);
        let refresh_row = row(&local_rows, ID_USAGE_REFRESH);
        assert!(
            refresh_row
                .error
                .as_deref()
                .unwrap()
                .contains("无权读取该主机用量数据")
        );
        let mut modal = match state.modal.take() {
            Some(Modal::Settings(modal)) => *modal,
            _ => unreachable!(),
        };
        let retry = retry_or_refresh(&mut state, &mut modal, None);
        assert!(retry.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == usage::USAGE_LIST_METHOD
        )));
        state.modal = Some(Modal::Settings(Box::new(modal)));
        let mut old = AppState::new("ws://test/v1/ws".to_owned());
        old.connection = ConnectionStatus::Connected {
            version: "0.3.25".to_owned(),
        };
        connect_host(
            &mut old,
            crate::client::LOCAL_HOST_ID,
            None,
            vec![host::DAEMON_CONFIG_GET.to_owned()],
        );
        let old_rows = rows_for(&old, SettingsSectionId::HostUsage);
        let unsupported = row(&old_rows, ID_USAGE_UNSUPPORTED);
        assert!(
            unsupported
                .description
                .as_deref()
                .unwrap()
                .contains(usage::USAGE_LIST_METHOD)
        );
    }

    #[test]
    fn host_switch_isolates_provider_snapshot_and_usage_requests_and_rendering() {
        let mut state = connected_state();
        let _ = connect_host(&mut state, "node-remote", Some("Remote"), host_caps());
        open_section(&mut state, SettingsSectionId::HostProviders);
        let actions = ensure_section_loaded(&mut state);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { host_id, method, .. })
                if host_id == crate::client::LOCAL_HOST_ID && method == PROVIDER_SNAPSHOT_GET
        )));
        let mut modal = match state.modal.take() {
            Some(Modal::Settings(modal)) => *modal,
            _ => unreachable!(),
        };
        let switched = host::cycle_selected_host(&mut state, &mut modal);
        assert_eq!(host::selected_host_id(&state), "node-remote");
        assert!(switched.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { host_id, method, .. })
                if host_id == "node-remote" && method == host::DAEMON_CONFIG_GET
        )));
        state.modal = Some(Modal::Settings(Box::new(modal)));
        let actions = ensure_section_loaded(&mut state);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { host_id, method, .. })
                if host_id == "node-remote" && method == PROVIDER_SNAPSHOT_GET
        )));
        deliver_snapshot(&mut state, "node-remote", snapshot_payload());
        for section in [
            SettingsSectionId::HostProviders,
            SettingsSectionId::HostMetadata,
            SettingsSectionId::HostUsage,
        ] {
            open_section(&mut state, section);
            for (width, height) in [(120, 36), (80, 24), (60, 20), (80, 14)] {
                let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(
                    width, height,
                ))
                .unwrap();
                terminal
                    .draw(|frame| crate::ui::draw(frame, &mut state))
                    .unwrap();
            }
        }
    }

    #[test]
    fn provider_snapshot_update_event_updates_cache_without_closing_subview() {
        let mut state = connected_state();
        open_section(&mut state, SettingsSectionId::HostProviders);
        deliver_snapshot(&mut state, crate::client::LOCAL_HOST_ID, snapshot_payload());
        if let Some(Modal::Settings(modal)) = &mut state.modal {
            modal.subview = SettingsSubView::SelectOverlay {
                item_id: SettingItemId::from("host.test.select"),
                options: vec![SelectOption {
                    id: "a".to_owned(),
                    label: "A".to_owned(),
                }],
                selected: 0,
                filter: "a".to_owned(),
            };
        }
        let actions = state.on_event_for_host(
            PROVIDER_SNAPSHOT_UPDATE_EVENT,
            &json!({
                "entries": [{
                    "provider": "codex",
                    "status": "error",
                    "enabled": true,
                    "error": "new failure"
                }],
                "revision": 9
            }),
            crate::client::LOCAL_HOST_ID,
        );
        assert!(actions.is_empty());
        let cache = state
            .provider_settings
            .cache(crate::client::LOCAL_HOST_ID)
            .unwrap();
        assert_eq!(cache.snapshot_revision, Some(9));
        assert_eq!(cache.snapshot_entries.as_ref().unwrap()[0].status, "error");
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal))
                if matches!(&modal.subview, SettingsSubView::SelectOverlay { filter, .. } if filter == "a")
        ));
    }


    #[test]
    fn metadata_model_select_overlay_previews_without_rpc_and_confirms_once() {
        let mut state = connected_state();
        open_section(&mut state, SettingsSectionId::HostMetadata);
        let actions = setting_change(
            &mut state,
            SettingsSectionId::HostMetadata,
            ID_METADATA_SELECTION,
            SettingValue::Select("preferred".to_owned()),
        );
        let catalog_req = actions
            .iter()
            .find_map(|action| match action {
                Action::Rpc(request) if request.method == "provider.available.list.request" => {
                    Some(request.clone())
                }
                _ => None,
            })
            .unwrap();
        let catalog_actions = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: catalog_req.host_id,
            method: "provider.available.list.request".to_owned(),
            request_id: catalog_req.request_id,
            result: json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "claude", "available": true}
            ]}),
        });
        for action in catalog_actions {
            if let Action::Rpc(request) = action {
                let provider = request.params["provider"].as_str().unwrap();
                let models = if provider == "codex" {
                    json!({"provider": "codex", "models": [
                        {"id": "gpt-5", "label": "GPT-5"},
                        {"id": "o3", "label": "o3"},
                        {"id": "orion", "label": "Orion"}
                    ]})
                } else {
                    json!({"provider": "claude", "models": [{"id": "sonnet", "label": "Sonnet"}]})
                };
                state.on_client_event(crate::client::ClientEvent::RpcResult {
                    host_id: request.host_id,
                    method: request.method,
                    request_id: request.request_id,
                    result: models,
                });
            }
        }
        let model_row = section_rows(&state, SettingsSectionId::HostMetadata)
            .iter()
            .position(|row| row.id.as_str() == ID_METADATA_MODEL)
            .expect("model row");
        if let Some(Modal::Settings(modal)) = &mut state.modal {
            modal.focus = SettingsPaneFocus::Detail;
            modal.detail_selected = model_row;
        }
        // Enter opens the inline selector without sending an RPC yet.
        let open_actions = input_key(&mut state, KeyCode::Enter);
        assert!(open_actions.iter().all(|action| !matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == host::DAEMON_CONFIG_SET
        )));
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal))
                if matches!(&modal.subview, SettingsSubView::SelectOverlay { options, .. } if options.len() == 4)
        ));
        // Moving selection previews locally without touching daemon config.
        let move_actions = input_key(&mut state, KeyCode::Down);
        assert!(move_actions.iter().all(|action| !matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == host::DAEMON_CONFIG_SET
        )));
        // Esc cancels without sending a config patch.
        let cancel_actions = input_key(&mut state, KeyCode::Esc);
        assert!(cancel_actions.iter().all(|action| !matches!(
            action,
            Action::Rpc(crate::state::RpcRequest { method, .. }) if method == host::DAEMON_CONFIG_SET
        )));
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal)) if matches!(modal.subview, SettingsSubView::None)
        ));
        // Reopen, move, Enter confirms exactly one minimal patch.
        let _ = input_key(&mut state, KeyCode::Enter);
        let _ = input_key(&mut state, KeyCode::Down);
        let confirm_actions = input_key(&mut state, KeyCode::Enter);
        let patches: Vec<_> = confirm_actions
            .iter()
            .filter_map(|action| match action {
                Action::Rpc(request) if request.method == host::DAEMON_CONFIG_SET => {
                    Some(request.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(patches.len(), 1, "{confirm_actions:?}");
        let patch = &patches[0].params["config"]["metadataGeneration"]["providers"][0];
        assert_eq!(patch["provider"], "codex");
        assert_eq!(patch["model"], "o3");
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal)) if matches!(modal.subview, SettingsSubView::None)
        ));
    }

}
