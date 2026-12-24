//! Quota-exhaustion continuation state for the Agent Tab.
//!
//! Mirrors ait's "订阅额度接力" (ADR-1034): when the current Agent's terminal
//! failure carries `runtimeInfo.extra.quotaFailure`, offer a one-time
//! continuation bound to that failure. The schedule list is queried through
//! the existing `schedule.list.request`; confirming creates a one-shot
//! `schedule.create.request` with `quotaFailureId`; canceling deletes that
//! reservation. Everything durable lives on the host daemon; this state only
//! tracks the visible offer, inline custom-time editor and pending RPC guards.

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Value, json};

use crate::quota::{self, QuotaFailure};
use crate::schedules::{self, ScheduleSummary};

use super::{
    Action, AppState, OTHER_WORKSPACE_ID, RequestKind, SchedulesView, effective_host_id,
    is_pending_agent_tab_id,
};

#[derive(Debug, Clone, Default)]
pub struct QuotaResumeListCache {
    pub schedules: Option<Vec<ScheduleSummary>>,
    pub loading: bool,
    pub error: Option<String>,
    pub last_request_tick: Option<u64>,
    pub last_success_tick: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct QuotaResumeUi {
    pub custom_edit: bool,
    pub custom_initialized: bool,
    pub custom_time: crate::ui::composer::Composer,
    pub submitting: bool,
    pub deleting: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct QuotaResumeState {
    /// Schedule list cache keyed by normalized `(host_id, workspace_id)`.
    pub lists: HashMap<(String, String), QuotaResumeListCache>,
    /// Inline card state keyed by quota failure UUID.
    pub ui: HashMap<String, QuotaResumeUi>,
    /// Last wall-clock second drawn, so countdown text refreshes once a second.
    pub last_redraw_second: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct QuotaResumeView {
    pub host_id: String,
    pub workspace_id: String,
    pub agent_id: String,
    pub provider: String,
    pub failure: QuotaFailure,
    /// Whether this host advertised `schedule.list/create/delete.request`.
    pub supported: bool,
    pub list_loaded: bool,
    pub list_loading: bool,
    pub list_error: Option<String>,
    pub reservation: Option<ScheduleSummary>,
    pub submitting: bool,
    pub deleting: bool,
    pub error: Option<String>,
    pub custom_edit: bool,
    pub custom_time: String,
    pub custom_cursor: usize,
    pub now_ms: i64,
    /// `reset + 2m` when still in the future.
    pub auto_resume_ms: Option<i64>,
}

#[derive(Debug, Clone)]
struct QuotaResumeTarget {
    host_id: String,
    workspace_id: String,
    agent_id: String,
    provider: String,
    failure: QuotaFailure,
    supported: bool,
}

impl AppState {
    fn quota_resume_target(&self) -> Option<QuotaResumeTarget> {
        if self.is_file_tab_active() || self.is_bot_tab_active() {
            return None;
        }
        let agent = self.current_agent()?;
        if is_pending_agent_tab_id(&agent.id) || agent.is_archived() || agent.status != "error" {
            return None;
        }
        let failure = agent.quota_failure.clone()?;
        let host_id = effective_host_id(&agent.host_id).to_owned();
        let workspace_id = agent
            .workspace_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty() && *id != OTHER_WORKSPACE_ID)
            .map(str::to_owned)
            .or_else(|| {
                let fallback = self.agent_workspace_id(agent);
                (fallback != OTHER_WORKSPACE_ID && !fallback.is_empty()).then_some(fallback)
            })?;
        let supported = [
            schedules::SCHEDULE_LIST_METHOD,
            schedules::SCHEDULE_CREATE_METHOD,
            schedules::SCHEDULE_DELETE_METHOD,
        ]
        .iter()
        .all(|method| self.supports_method_for_host(&host_id, method));
        Some(QuotaResumeTarget {
            host_id,
            workspace_id,
            agent_id: agent.id.clone(),
            provider: agent.provider.clone(),
            failure,
            supported,
        })
    }

    /// Keep inline editor state in sync with the current failure fact and
    /// prune entries whose failure is no longer present on any Agent.
    pub fn sync_quota_resume_ui(&mut self) {
        let now_ms = Utc::now().timestamp_millis();
        let active_failures: HashSet<String> = self
            .agents
            .iter()
            .filter(|agent| agent.status == "error" && !agent.is_archived())
            .filter_map(|agent| {
                agent
                    .quota_failure
                    .as_ref()
                    .map(|failure| failure.id.clone())
            })
            .collect();
        let QuotaResumeState { ui, .. } = &mut self.quota_resume;
        ui.retain(|failure_id, state| {
            state.submitting || state.deleting || active_failures.contains(failure_id)
        });
        let Some(target) = self.quota_resume_target() else {
            return;
        };
        let auto = target.failure.auto_resume_ms(now_ms);
        let state = self
            .quota_resume
            .ui
            .entry(target.failure.id.clone())
            .or_default();
        if !state.custom_initialized {
            if let Some(auto) = auto {
                state
                    .custom_time
                    .set_text(quota::suggested_custom_text(auto));
            } else {
                // No reliable reset time: show the inline time input directly,
                // matching ait; Esc leaves the field so global keys remain usable.
                state.custom_edit = true;
                state.custom_time.set_text("");
            }
            state.custom_initialized = true;
        }
    }

    pub fn current_quota_resume_view(&self) -> Option<QuotaResumeView> {
        let target = self.quota_resume_target()?;
        let now_ms = Utc::now().timestamp_millis();
        let auto_resume_ms = target.failure.auto_resume_ms(now_ms);
        let cache = self
            .quota_resume
            .lists
            .get(&(target.host_id.clone(), target.workspace_id.clone()));
        let reservation = cache
            .and_then(|cache| cache.schedules.as_ref())
            .and_then(|schedules| {
                schedules
                    .iter()
                    .find(|schedule| {
                        quota::reservation_matches(
                            schedule,
                            &target.failure.id,
                            &target.agent_id,
                            &target.workspace_id,
                        )
                    })
                    .cloned()
            });
        let ui = self.quota_resume.ui.get(&target.failure.id);
        let custom_edit = ui
            .map(|state| state.custom_edit)
            .unwrap_or(auto_resume_ms.is_none());
        let custom_time = ui
            .map(|state| state.custom_time.text().to_owned())
            .unwrap_or_else(|| {
                auto_resume_ms
                    .map(quota::suggested_custom_text)
                    .unwrap_or_default()
            });
        let custom_cursor = ui
            .map(|state| state.custom_time.cursor())
            .unwrap_or(custom_time.len());
        Some(QuotaResumeView {
            host_id: target.host_id,
            workspace_id: target.workspace_id,
            agent_id: target.agent_id,
            provider: target.provider,
            failure: target.failure,
            supported: target.supported,
            list_loaded: cache.and_then(|cache| cache.schedules.as_ref()).is_some(),
            list_loading: cache.is_some_and(|cache| cache.loading),
            list_error: cache.and_then(|cache| cache.error.clone()),
            reservation,
            submitting: ui.is_some_and(|state| state.submitting),
            deleting: ui.is_some_and(|state| state.deleting),
            error: ui.and_then(|state| state.error.clone()),
            custom_edit,
            custom_time,
            custom_cursor,
            now_ms,
            auto_resume_ms,
        })
    }

    pub fn quota_resume_has_reservation(&self) -> bool {
        self.current_quota_resume_view()
            .is_some_and(|view| view.reservation.is_some())
    }

    pub fn quota_resume_custom_edit_active(&self) -> bool {
        self.current_quota_resume_view()
            .is_some_and(|view| view.supported && view.custom_edit && view.reservation.is_none())
    }

    fn issue_quota_list_request(&mut self, host_id: &str, workspace_id: &str) -> Action {
        let host = effective_host_id(host_id).to_owned();
        let key = (host.clone(), workspace_id.to_owned());
        let tick = self.animation_tick;
        let cache = self.quota_resume.lists.entry(key).or_default();
        cache.loading = true;
        cache.error = None;
        cache.last_request_tick = Some(tick);
        self.issue_host_rpc(
            &host,
            schedules::SCHEDULE_LIST_METHOD,
            json!({ "workspaceId": workspace_id }),
            RequestKind::QuotaResumeList {
                workspace_id: workspace_id.to_owned(),
            },
        )
    }

    /// Per-tick quota continuation work: one-second countdown redraw while the
    /// card is visible, initial list fetch, and five-second refresh only while
    /// a reservation is pending. List errors wait for manual retry (`r`/click),
    /// and create/delete failures never automatically retry.
    pub fn poll_quota_resume(&mut self) -> (Vec<Action>, bool) {
        self.sync_quota_resume_ui();
        let now_second = Utc::now().timestamp();
        let mut redraw = false;
        if let Some(view) = self.current_quota_resume_view() {
            if self.quota_resume.last_redraw_second != Some(now_second) {
                self.quota_resume.last_redraw_second = Some(now_second);
                redraw = true;
            }
            if !view.supported {
                return (Vec::new(), redraw);
            }
            let key = (view.host_id.clone(), view.workspace_id.clone());
            let tick = self.animation_tick;
            let should_request = {
                let cache = self.quota_resume.lists.entry(key).or_default();
                !cache.loading
                    && ((cache.schedules.is_none() && cache.error.is_none())
                        || (cache.schedules.is_some()
                            && view.reservation.is_some()
                            && cache.last_request_tick.is_none_or(|last| {
                                tick.saturating_sub(last) >= quota::REFRESH_TICKS
                            })))
            };
            if should_request {
                let action = self.issue_quota_list_request(&view.host_id, &view.workspace_id);
                return (vec![action], redraw);
            }
        } else {
            self.quota_resume.last_redraw_second = None;
        }
        (Vec::new(), redraw)
    }

    pub fn retry_quota_list(&mut self) -> Vec<Action> {
        self.sync_quota_resume_ui();
        let Some(view) = self.current_quota_resume_view() else {
            return Vec::new();
        };
        if !view.supported {
            self.status_message = "当前主机不支持自动继续（请升级 aitd）".to_owned();
            return Vec::new();
        }
        if view.list_loading || view.submitting || view.deleting {
            return Vec::new();
        }
        self.status_message = "正在刷新计划列表…".to_owned();
        vec![self.issue_quota_list_request(&view.host_id, &view.workspace_id)]
    }

    pub fn submit_quota_resume(&mut self) -> Vec<Action> {
        self.sync_quota_resume_ui();
        let Some(view) = self.current_quota_resume_view() else {
            return Vec::new();
        };
        if !view.supported {
            self.status_message = "当前主机不支持自动继续（请升级 aitd）".to_owned();
            return Vec::new();
        }
        if view.submitting || view.deleting || view.reservation.is_some() {
            return Vec::new();
        }
        if !view.list_loaded {
            self.status_message = if view.list_error.is_some() {
                "计划列表加载失败，按 r 重试".to_owned()
            } else {
                "正在加载计划，请稍候…".to_owned()
            };
            return Vec::new();
        }
        if view.list_loading {
            self.status_message = "正在刷新计划，请稍候…".to_owned();
            return Vec::new();
        }
        let now_ms = Utc::now().timestamp_millis();
        let planned = if view.custom_edit || view.auto_resume_ms.is_none() {
            if !view.custom_edit && view.auto_resume_ms.is_none() {
                self.status_message = "按 E 指定继续时间".to_owned();
                return Vec::new();
            }
            match schedules::parse_local_datetime(&view.custom_time) {
                Ok(iso) => {
                    let planned_ms = schedules::parse_iso_ms(&iso).unwrap_or(0);
                    if planned_ms <= now_ms {
                        self.set_quota_resume_error(
                            &view.failure.id,
                            "请输入晚于当前时间的本地时间（YYYY-MM-DD HH:mm）",
                        );
                        return Vec::new();
                    }
                    iso
                }
                Err(error) => {
                    self.set_quota_resume_error(&view.failure.id, &error);
                    return Vec::new();
                }
            }
        } else {
            let Some(auto) = view.auto_resume_ms else {
                return Vec::new();
            };
            if auto <= now_ms {
                self.set_quota_resume_error(
                    &view.failure.id,
                    "请输入晚于当前时间的本地时间（YYYY-MM-DD HH:mm）",
                );
                return Vec::new();
            }
            quota::local_iso_ms(auto)
        };
        let time_label = quota::local_hhmm_iso(&planned);
        if let Some(state) = self.quota_resume.ui.get_mut(&view.failure.id) {
            state.submitting = true;
            state.error = None;
        }
        self.status_message = format!("正在安排 {time_label} 自动继续…");
        let params = quota::create_params(
            &view.workspace_id,
            &view.agent_id,
            &view.failure.id,
            &planned,
        );
        vec![self.issue_host_rpc(
            &view.host_id,
            schedules::SCHEDULE_CREATE_METHOD,
            params,
            RequestKind::QuotaResumeCreate {
                workspace_id: view.workspace_id,
                failure_id: view.failure.id,
            },
        )]
    }

    pub fn cancel_quota_resume(&mut self) -> Vec<Action> {
        self.sync_quota_resume_ui();
        let Some(view) = self.current_quota_resume_view() else {
            return Vec::new();
        };
        if !view.supported {
            self.status_message = "当前主机不支持自动继续（请升级 aitd）".to_owned();
            return Vec::new();
        }
        if view.submitting || view.deleting {
            return Vec::new();
        }
        let Some(reservation) = view.reservation.clone() else {
            return Vec::new();
        };
        if reservation.quota_failure_id.as_deref() != Some(view.failure.id.as_str()) {
            return Vec::new();
        }
        if let Some(state) = self.quota_resume.ui.get_mut(&view.failure.id) {
            state.deleting = true;
            state.error = None;
        }
        self.status_message = "正在取消自动继续预约…".to_owned();
        vec![self.issue_host_rpc(
            &view.host_id,
            schedules::SCHEDULE_DELETE_METHOD,
            json!({ "scheduleId": reservation.id }),
            RequestKind::QuotaResumeDelete {
                failure_id: view.failure.id,
                schedule_id: reservation.id,
            },
        )]
    }

    pub fn toggle_quota_custom_edit(&mut self) -> Vec<Action> {
        self.sync_quota_resume_ui();
        let Some(view) = self.current_quota_resume_view() else {
            return Vec::new();
        };
        if !view.supported || view.reservation.is_some() || view.submitting || view.deleting {
            return Vec::new();
        }
        let Some(state) = self.quota_resume.ui.get_mut(&view.failure.id) else {
            return Vec::new();
        };
        if view.custom_edit {
            // With a reliable reset time, E returns to the default offer.
            // Without one, E also leaves the inline field; Esc has the same effect.
            state.custom_edit = false;
        } else {
            state.custom_edit = true;
            if !state.custom_initialized {
                if let Some(auto) = view.auto_resume_ms {
                    state
                        .custom_time
                        .set_text(quota::suggested_custom_text(auto));
                }
                state.custom_initialized = true;
            }
        }
        state.error = None;
        Vec::new()
    }

    pub fn leave_quota_custom_edit(&mut self) {
        self.sync_quota_resume_ui();
        if let Some(view) = self.current_quota_resume_view()
            && let Some(state) = self.quota_resume.ui.get_mut(&view.failure.id)
        {
            state.custom_edit = false;
            state.error = None;
        }
    }

    fn set_quota_resume_error(&mut self, failure_id: &str, error: &str) {
        self.sync_quota_resume_ui();
        if let Some(state) = self.quota_resume.ui.get_mut(failure_id) {
            state.error = Some(error.to_owned());
        }
        self.status_message = error.to_owned();
    }

    /// Route Normal-mode keys while the inline custom-time field is active.
    /// Only consumed keys are returned; global navigation/modals were already
    /// handled by the caller before this hook.
    pub fn handle_quota_custom_key(&mut self, key: KeyEvent) -> Option<Vec<Action>> {
        self.sync_quota_resume_ui();
        let view = self.current_quota_resume_view()?;
        if !view.supported
            || !view.custom_edit
            || view.reservation.is_some()
            || view.submitting
            || view.deleting
        {
            return None;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Esc => {
                self.leave_quota_custom_edit();
                Some(Vec::new())
            }
            KeyCode::Enter => Some(self.submit_quota_resume()),
            KeyCode::Char('s') if ctrl && !alt => Some(self.submit_quota_resume()),
            KeyCode::Char('u') if ctrl && !alt => {
                if let Some(state) = self.quota_resume.ui.get_mut(&view.failure.id) {
                    state.custom_time.set_text("");
                    state.error = None;
                }
                Some(Vec::new())
            }
            KeyCode::Char(ch) if !ctrl && !alt => {
                if is_allowed_time_char(ch)
                    && let Some(state) = self.quota_resume.ui.get_mut(&view.failure.id)
                {
                    state.custom_time.insert_char(ch);
                    state.error = None;
                }
                Some(Vec::new())
            }
            _ => {
                if let Some(state) = self.quota_resume.ui.get_mut(&view.failure.id)
                    && state.custom_time.apply_edit_key(&key)
                {
                    state.error = None;
                }
                Some(Vec::new())
            }
        }
    }

    /// Bracketed paste into the inline custom-time field.
    pub fn paste_quota_custom_time(&mut self, text: &str) -> bool {
        self.sync_quota_resume_ui();
        let Some(view) = self.current_quota_resume_view() else {
            return false;
        };
        if !view.supported
            || !view.custom_edit
            || view.reservation.is_some()
            || view.submitting
            || view.deleting
        {
            return false;
        }
        let cleaned: String = text
            .chars()
            .filter(|ch| is_allowed_time_char(*ch))
            .collect();
        if let Some(state) = self.quota_resume.ui.get_mut(&view.failure.id) {
            if !cleaned.is_empty() {
                state.custom_time.insert_str(&cleaned);
            }
            state.error = None;
        }
        true
    }

    fn upsert_schedule_summary_in_modal(&mut self, summary: &ScheduleSummary) {
        if let Some(modal) = self.schedules_panel_mut() {
            if let Some(entry) = modal.entries.iter_mut().find(|entry| {
                effective_host_id(&entry.host_id) == effective_host_id(&summary.host_id)
                    && entry.id == summary.id
            }) {
                *entry = summary.clone();
            } else {
                modal.entries.push(summary.clone());
            }
        }
    }

    fn remove_schedule_from_modal(&mut self, host_id: &str, schedule_id: &str) {
        let host = effective_host_id(host_id).to_owned();
        if let Some(modal) = self.schedules_panel_mut() {
            modal.entries.retain(|entry| {
                !(effective_host_id(&entry.host_id) == host && entry.id == schedule_id)
            });
            let detail_matches = modal.detail.as_ref().is_some_and(|detail| {
                effective_host_id(&detail.host_id) == host && detail.schedule_id == schedule_id
            });
            if detail_matches {
                modal.detail = None;
                if modal.view == SchedulesView::Detail {
                    modal.view = SchedulesView::List;
                }
            }
        }
    }

    pub(super) fn remove_schedule_from_quota_caches(&mut self, host_id: &str, schedule_id: &str) {
        let host = effective_host_id(host_id).to_owned();
        for cache in self.quota_resume.lists.values_mut() {
            if let Some(schedules) = &mut cache.schedules {
                schedules.retain(|schedule| {
                    !(effective_host_id(&schedule.host_id) == host && schedule.id == schedule_id)
                });
            }
        }
    }

    pub(super) fn sync_schedule_into_quota_caches(
        &mut self,
        host_id: &str,
        schedule: &ScheduleSummary,
    ) {
        if schedule.quota_failure_id.is_none() {
            return;
        }
        let host = effective_host_id(host_id).to_owned();
        let Some(workspace_id) = schedule.workspace_id.as_deref() else {
            return;
        };
        let key = (host.clone(), workspace_id.to_owned());
        let summary = schedule.without_runs();
        let cache = self.quota_resume.lists.entry(key).or_default();
        if let Some(schedules) = &mut cache.schedules {
            if let Some(existing) = schedules.iter_mut().find(|entry| entry.id == summary.id) {
                *existing = summary;
            } else {
                schedules.push(summary);
            }
        } else {
            cache.schedules = Some(vec![summary]);
        }
    }

    pub(super) fn clear_quota_host_state(&mut self, host_id: &str) {
        let host = effective_host_id(host_id).to_owned();
        self.quota_resume
            .lists
            .retain(|(cache_host, _), _| cache_host != &host);
        let failure_ids: HashSet<String> = self
            .agents
            .iter()
            .filter(|agent| effective_host_id(&agent.host_id) == host)
            .filter_map(|agent| {
                agent
                    .quota_failure
                    .as_ref()
                    .map(|failure| failure.id.clone())
            })
            .collect();
        self.quota_resume
            .ui
            .retain(|failure_id, _| !failure_ids.contains(failure_id));
    }

    pub(super) fn handle_quota_list_result(
        &mut self,
        host_id: &str,
        workspace_id: &str,
        result: &Value,
    ) -> Vec<Action> {
        let host = effective_host_id(host_id).to_owned();
        let key = (host.clone(), workspace_id.to_owned());
        let parsed = schedules::ScheduleListPayload::from_value(result);
        let tick = self.animation_tick;
        let cache = self.quota_resume.lists.entry(key).or_default();
        cache.loading = false;
        if let Some(error) = parsed.error {
            cache.error = Some(error);
            return Vec::new();
        }
        let mut list = parsed.schedules;
        for schedule in &mut list {
            schedule.host_id = host.clone();
            schedule.runs.clear();
        }
        cache.schedules = Some(list);
        cache.error = None;
        cache.last_success_tick = Some(tick);
        Vec::new()
    }

    pub(super) fn handle_quota_create_result(
        &mut self,
        host_id: &str,
        workspace_id: &str,
        failure_id: &str,
        result: &Value,
    ) -> Vec<Action> {
        let envelope = schedules::ScheduleEnvelope::from_value(result);
        if let Some(state) = self.quota_resume.ui.get_mut(failure_id) {
            state.submitting = false;
        }
        if let Some(error) = envelope.error {
            self.set_quota_resume_error(failure_id, &format!("安排自动继续失败：{error}"));
            return Vec::new();
        }
        let Some(mut schedule) = envelope.schedule else {
            self.set_quota_resume_error(failure_id, "安排自动继续失败：计划未返回");
            return Vec::new();
        };
        schedule.host_id = effective_host_id(host_id).to_owned();
        let summary = schedule.without_runs();
        let key = (
            effective_host_id(host_id).to_owned(),
            workspace_id.to_owned(),
        );
        let tick = self.animation_tick;
        let cache = self.quota_resume.lists.entry(key).or_default();
        cache.loading = false;
        cache.error = None;
        cache.last_success_tick = Some(tick);
        cache.last_request_tick = Some(tick);
        if let Some(schedules) = &mut cache.schedules {
            if let Some(existing) = schedules.iter_mut().find(|entry| entry.id == summary.id) {
                *existing = summary.clone();
            } else {
                schedules.push(summary.clone());
            }
        } else {
            cache.schedules = Some(vec![summary.clone()]);
        }
        if let Some(state) = self.quota_resume.ui.get_mut(failure_id) {
            state.submitting = false;
            state.custom_edit = false;
            state.error = None;
        }
        self.upsert_schedule_summary_in_modal(&summary);
        let time = summary
            .next_run_at
            .as_deref()
            .map(quota::local_hhmm_iso)
            .unwrap_or_else(|| "稍后".to_owned());
        self.status_message = format!("已安排 {time} 自动继续");
        Vec::new()
    }

    pub(super) fn handle_quota_delete_result(
        &mut self,
        host_id: &str,
        failure_id: &str,
        schedule_id: &str,
        result: &Value,
    ) -> Vec<Action> {
        let payload = schedules::ScheduleDeletePayload::from_value(result);
        if let Some(state) = self.quota_resume.ui.get_mut(failure_id) {
            state.deleting = false;
        }
        if let Some(error) = payload.error {
            self.set_quota_resume_error(failure_id, &format!("取消自动继续预约失败：{error}"));
            return Vec::new();
        }
        let deleted_id = payload
            .schedule_id
            .unwrap_or_else(|| schedule_id.to_owned());
        self.remove_schedule_from_quota_caches(host_id, &deleted_id);
        self.remove_schedule_from_modal(host_id, &deleted_id);
        let auto = self
            .quota_resume_target()
            .and_then(|target| target.failure.auto_resume_ms(Utc::now().timestamp_millis()));
        if let Some(state) = self.quota_resume.ui.get_mut(failure_id) {
            state.deleting = false;
            state.error = None;
            state.custom_edit = auto.is_none();
        }
        self.status_message = "已取消自动继续预约".to_owned();
        Vec::new()
    }

    pub(super) fn handle_quota_request_error(
        &mut self,
        pending: &super::rpc::PendingRequest,
        error: &str,
        _code: &str,
        message: &str,
    ) {
        let detail = if message.trim().is_empty() {
            error.to_owned()
        } else {
            message.trim().to_owned()
        };
        match &pending.kind {
            RequestKind::QuotaResumeList { workspace_id } => {
                let key = (
                    effective_host_id(&pending.host_id).to_owned(),
                    workspace_id.clone(),
                );
                let cache = self.quota_resume.lists.entry(key).or_default();
                cache.loading = false;
                cache.error = Some(detail);
            }
            RequestKind::QuotaResumeCreate { failure_id, .. } => {
                if let Some(state) = self.quota_resume.ui.get_mut(failure_id) {
                    state.submitting = false;
                    state.error = Some(format!("安排自动继续失败：{detail}"));
                }
            }
            RequestKind::QuotaResumeDelete { failure_id, .. } => {
                if let Some(state) = self.quota_resume.ui.get_mut(failure_id) {
                    state.deleting = false;
                    state.error = Some(format!("取消自动继续预约失败：{detail}"));
                }
            }
            _ => {}
        }
    }
}

fn is_allowed_time_char(ch: char) -> bool {
    ch.is_ascii_digit() || matches!(ch, '-' | ':' | ' ' | 'T')
}

/// Subtitle wording for the timeline notice of a quota-paused turn.
pub const QUOTA_PAUSED_LABEL: &str = "因额度上限暂停";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::LOCAL_HOST_ID;
    use crate::client::protocol::{AgentSnapshot, Workspace};
    use crate::quota::{REFRESH_TICKS, RESET_GRACE_MS};
    use crate::schedules::ScheduleListPayload;
    use crate::state::{ConnectionStatus, RpcRequest};
    use chrono::{Duration, SecondsFormat, Utc};
    use serde_json::{Value, json};

    const FAILURE_ID: &str = "22222222-2222-4222-8222-222222222222";
    const AGENT_ID: &str = "agent-1";
    const WORKSPACE_ID: &str = "wks_1";

    fn future_iso(offset_seconds: i64) -> String {
        (Utc::now() + Duration::seconds(offset_seconds)).to_rfc3339_opts(SecondsFormat::Secs, true)
    }

    fn quota_agent(reset: Option<String>) -> AgentSnapshot {
        AgentSnapshot {
            id: AGENT_ID.to_owned(),
            provider: "claude".to_owned(),
            cwd: "/tmp/ait".to_owned(),
            workspace_id: Some(WORKSPACE_ID.to_owned()),
            status: "error".to_owned(),
            title: Some("quota task".to_owned()),
            host_id: LOCAL_HOST_ID.to_owned(),
            quota_failure: Some(QuotaFailure {
                id: FAILURE_ID.to_owned(),
                resets_at: reset,
                window: Some("5h".to_owned()),
            }),
            ..Default::default()
        }
    }

    fn quota_state(reset: Option<String>) -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.27".to_owned(),
        };
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                schedules::SCHEDULE_LIST_METHOD.to_owned(),
                schedules::SCHEDULE_CREATE_METHOD.to_owned(),
                schedules::SCHEDULE_DELETE_METHOD.to_owned(),
            ],
        );
        state.workspaces.push(Workspace {
            id: WORKSPACE_ID.to_owned(),
            project_id: "prj_1".to_owned(),
            name: "ait".to_owned(),
            title: Some("ait".to_owned()),
            project_display_name: "ait".to_owned(),
            workspace_directory: "/tmp/ait".to_owned(),
            status: "done".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        state.agents.push(quota_agent(reset));
        state.selected_agent = Some(AGENT_ID.to_owned());
        state.selected_workspace = Some(WORKSPACE_ID.to_owned());
        state
    }

    fn schedule_value(id: &str, status: &str, extra: Value) -> Value {
        let mut value = json!({
            "id": id,
            "workspaceId": WORKSPACE_ID,
            "name": "自动继续",
            "prompt": quota::SCHEDULE_PROMPT,
            "cadence": {"type": "once", "at": future_iso(7200)},
            "target": {"type": "agent", "agentId": AGENT_ID},
            "status": status,
            "createdAt": "2026-12-24T08:00:00Z",
            "updatedAt": "2026-12-24T08:00:00Z",
            "quotaFailureId": FAILURE_ID,
            "nextRunAt": future_iso(7320),
            "maxRuns": 1
        });
        if let Some(patch) = extra.as_object() {
            for (key, item) in patch {
                value[key] = item.clone();
            }
        }
        value
    }

    fn list_payload(schedules: Vec<Value>) -> Value {
        json!({"schedules": schedules, "error": null})
    }

    fn rpc_of<'a>(actions: &'a [Action], method: &str) -> Vec<&'a RpcRequest> {
        actions
            .iter()
            .filter_map(|action| match action {
                Action::Rpc(request) if request.method == method => Some(request),
                _ => None,
            })
            .collect()
    }

    fn load_list(state: &mut AppState, schedules: Vec<Value>) {
        state.handle_quota_list_result(LOCAL_HOST_ID, WORKSPACE_ID, &list_payload(schedules));
    }

    #[test]
    fn poll_requests_workspace_list_once_and_loads_existing_reservation() {
        let reset = future_iso(3600);
        let mut state = quota_state(Some(reset.clone()));
        let (actions, redraw) = state.poll_quota_resume();
        assert!(redraw);
        let requests = rpc_of(&actions, schedules::SCHEDULE_LIST_METHOD);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].params["workspaceId"], WORKSPACE_ID);
        assert!(matches!(
            state
                .quota_resume
                .lists
                .get(&(LOCAL_HOST_ID.to_owned(), WORKSPACE_ID.to_owned()))
                .map(|cache| cache.loading),
            Some(true)
        ));

        // In-flight requests are not duplicated on subsequent ticks.
        assert!(state.poll_quota_resume().0.is_empty());

        load_list(
            &mut state,
            vec![schedule_value("sched-1", "active", json!({}))],
        );
        let view = state.current_quota_resume_view().expect("quota view");
        assert_eq!(
            view.reservation
                .as_ref()
                .map(|schedule| schedule.id.as_str()),
            Some("sched-1")
        );
        assert_eq!(view.failure.window.as_deref(), Some("5h"));

        // A pending reservation refreshes every five seconds, not every tick.
        state.animation_tick = REFRESH_TICKS - 1;
        assert!(state.poll_quota_resume().0.is_empty());
        state.animation_tick = REFRESH_TICKS;
        let (refresh, _) = state.poll_quota_resume();
        assert_eq!(rpc_of(&refresh, schedules::SCHEDULE_LIST_METHOD).len(), 1);
        assert!(state.poll_quota_resume().0.is_empty());
    }

    #[test]
    fn list_error_waits_for_manual_retry_and_blocks_create() {
        let mut state = quota_state(Some(future_iso(3600)));
        let (actions, _) = state.poll_quota_resume();
        assert_eq!(rpc_of(&actions, schedules::SCHEDULE_LIST_METHOD).len(), 1);
        state.handle_quota_list_result(
            LOCAL_HOST_ID,
            WORKSPACE_ID,
            &json!({"schedules": [], "error": "host offline"}),
        );
        let view = state.current_quota_resume_view().unwrap();
        assert_eq!(view.list_error.as_deref(), Some("host offline"));
        assert!(!view.list_loaded);
        for _ in 0..REFRESH_TICKS * 2 {
            state.animation_tick += 1;
            assert!(
                state.poll_quota_resume().0.is_empty(),
                "list errors must not spin automatic retries"
            );
        }
        assert!(state.submit_quota_resume().is_empty());
        assert!(state.status_message.contains("按 r 重试"));
        let retry = state.retry_quota_list();
        assert_eq!(rpc_of(&retry, schedules::SCHEDULE_LIST_METHOD).len(), 1);
        assert!(state.current_quota_resume_view().unwrap().list_loading);
    }

    #[test]
    fn unsupported_host_is_gated_and_old_daemon_without_fact_hides_card() {
        let mut state = quota_state(Some(future_iso(3600)));
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                schedules::SCHEDULE_LIST_METHOD.to_owned(),
                schedules::SCHEDULE_CREATE_METHOD.to_owned(),
            ],
        );
        let view = state.current_quota_resume_view().expect("quota view");
        assert!(!view.supported);
        assert!(state.poll_quota_resume().0.is_empty());
        assert!(state.submit_quota_resume().is_empty());
        assert!(state.retry_quota_list().is_empty());
        assert!(state.status_message.contains("不支持自动继续"));
        assert!(state.quota_resume.lists.is_empty());

        // Older daemons simply never emit runtimeInfo.extra.quotaFailure.
        state.agents[0].quota_failure = None;
        assert!(state.current_quota_resume_view().is_none());
        assert!(state.poll_quota_resume().0.is_empty());
    }

    #[test]
    fn submit_creates_one_shot_continuation_with_quota_failure_and_reset_grace() {
        let reset = future_iso(3600);
        let reset_ms = schedules::parse_iso_ms(&reset).unwrap();
        let expected_ms = reset_ms + RESET_GRACE_MS;
        let mut state = quota_state(Some(reset));
        let _ = state.poll_quota_resume();
        load_list(&mut state, Vec::new());
        let actions = state.submit_quota_resume();
        let creates = rpc_of(&actions, schedules::SCHEDULE_CREATE_METHOD);
        assert_eq!(creates.len(), 1);
        let params = &creates[0].params;
        assert_eq!(params["workspaceId"], WORKSPACE_ID);
        assert_eq!(params["quotaFailureId"], FAILURE_ID);
        assert_eq!(
            params["target"],
            json!({"type": "agent", "agentId": AGENT_ID})
        );
        assert_eq!(params["maxRuns"], 1);
        assert_eq!(params["name"], "自动继续");
        assert_eq!(params["prompt"], quota::SCHEDULE_PROMPT);
        assert_eq!(params["cadence"]["type"], "once");
        assert_eq!(
            schedules::parse_iso_ms(params["cadence"]["at"].as_str().unwrap()),
            Some(expected_ms)
        );
        assert!(params.get("runOnCreate").is_none());
        assert!(state.current_quota_resume_view().unwrap().submitting);
        // Double-submit while in flight is ignored.
        assert!(state.submit_quota_resume().is_empty());

        let request_id = creates[0].request_id.clone();
        let pending = state.take_pending_request(&request_id).unwrap();
        let result = json!({
            "schedule": schedule_value("sched-1", "active", json!({"nextRunAt": quota::local_iso_ms(expected_ms)})),
            "error": null
        });
        let follow = state.on_rpc_result_for_host_with_context(
            schedules::SCHEDULE_CREATE_METHOD,
            result,
            LOCAL_HOST_ID,
            Some(&pending),
        );
        assert!(follow.is_empty());
        let view = state.current_quota_resume_view().unwrap();
        assert!(!view.submitting);
        assert!(view.reservation.is_some());
        assert!(state.status_message.contains("自动继续"));
        assert_eq!(
            view.reservation.unwrap().quota_failure_id.as_deref(),
            Some(FAILURE_ID)
        );
        assert!(
            state.submit_quota_resume().is_empty(),
            "scheduled card cannot duplicate"
        );
    }

    #[test]
    fn create_and_delete_errors_unlock_with_inline_error_without_retry_loops() {
        let mut state = quota_state(Some(future_iso(3600)));
        load_list(&mut state, Vec::new());
        let actions = state.submit_quota_resume();
        let request = rpc_of(&actions, schedules::SCHEDULE_CREATE_METHOD)[0];
        let pending = state.take_pending_request(&request.request_id).unwrap();
        let follow = state.fail_pending_request_with_code(
            pending,
            "schedule.create.request failed: conflict: already exists",
            "conflict",
            "already exists",
        );
        assert!(follow.is_empty());
        let view = state.current_quota_resume_view().unwrap();
        assert!(!view.submitting);
        assert!(view.error.as_deref().unwrap().contains("安排自动继续失败"));
        assert!(view.error.as_deref().unwrap().contains("already exists"));
        for _ in 0..REFRESH_TICKS * 2 {
            state.animation_tick += 1;
            assert!(state.poll_quota_resume().0.is_empty());
        }

        let mut state = quota_state(Some(future_iso(3600)));
        load_list(
            &mut state,
            vec![schedule_value("sched-1", "active", json!({}))],
        );
        let actions = state.cancel_quota_resume();
        let deletes = rpc_of(&actions, schedules::SCHEDULE_DELETE_METHOD);
        assert_eq!(deletes.len(), 1);
        assert_eq!(deletes[0].params["scheduleId"], "sched-1");
        assert!(state.current_quota_resume_view().unwrap().deleting);
        assert!(state.cancel_quota_resume().is_empty());
        let pending = state.take_pending_request(&deletes[0].request_id).unwrap();
        state.fail_pending_request_with_code(
            pending,
            "schedule.delete.request failed: not_found",
            "not_found",
            "missing schedule",
        );
        let view = state.current_quota_resume_view().unwrap();
        assert!(!view.deleting);
        assert!(
            view.error
                .as_deref()
                .unwrap()
                .contains("取消自动继续预约失败")
        );
        assert!(
            view.reservation.is_some(),
            "failed cancel keeps reservation"
        );
    }

    #[test]
    fn custom_time_validates_and_submits_exact_local_time_even_without_reset() {
        let mut state = quota_state(Some(future_iso(3600)));
        load_list(&mut state, Vec::new());
        state.sync_quota_resume_ui();
        assert!(!state.current_quota_resume_view().unwrap().custom_edit);
        state.toggle_quota_custom_edit();
        let view = state.current_quota_resume_view().unwrap();
        assert!(view.custom_edit);
        let auto_ms = view.auto_resume_ms.unwrap();
        assert_eq!(view.custom_time, quota::suggested_custom_text(auto_ms));
        state.toggle_quota_custom_edit();
        assert!(!state.current_quota_resume_view().unwrap().custom_edit);

        state.toggle_quota_custom_edit();
        state
            .quota_resume
            .ui
            .get_mut(FAILURE_ID)
            .unwrap()
            .custom_time
            .set_text("bad");
        assert!(state.submit_quota_resume().is_empty());
        assert!(
            state
                .current_quota_resume_view()
                .unwrap()
                .error
                .as_deref()
                .unwrap()
                .contains("YYYY-MM-DD HH:mm")
        );

        let past = quota::local_datetime_ms(Utc::now().timestamp_millis() - 600_000);
        state
            .quota_resume
            .ui
            .get_mut(FAILURE_ID)
            .unwrap()
            .custom_time
            .set_text(past);
        assert!(state.submit_quota_resume().is_empty());
        assert!(
            state
                .current_quota_resume_view()
                .unwrap()
                .error
                .as_deref()
                .unwrap()
                .contains("晚于当前时间")
        );

        let future_ms = (Utc::now().timestamp_millis() + 2 * 3_600_000).div_euclid(60_000) * 60_000;
        let local = quota::local_datetime_ms(future_ms);
        state
            .quota_resume
            .ui
            .get_mut(FAILURE_ID)
            .unwrap()
            .custom_time
            .set_text(&local);
        let actions = state.submit_quota_resume();
        let creates = rpc_of(&actions, schedules::SCHEDULE_CREATE_METHOD);
        assert_eq!(creates.len(), 1);
        assert_eq!(
            schedules::parse_iso_ms(creates[0].params["cadence"]["at"].as_str().unwrap()),
            Some(future_ms)
        );

        // Provider gave no reliable reset time: input is shown directly and
        // an explicit future time is required.
        let mut state = quota_state(None);
        load_list(&mut state, Vec::new());
        state.sync_quota_resume_ui();
        let view = state.current_quota_resume_view().unwrap();
        assert!(view.custom_edit);
        assert!(view.auto_resume_ms.is_none());
        assert!(state.submit_quota_resume().is_empty());
        assert!(state.current_quota_resume_view().unwrap().error.is_some());
        state
            .quota_resume
            .ui
            .get_mut(FAILURE_ID)
            .unwrap()
            .custom_time
            .set_text(&local);
        let actions = state.submit_quota_resume();
        assert_eq!(rpc_of(&actions, schedules::SCHEDULE_CREATE_METHOD).len(), 1);
    }

    #[test]
    fn cancel_success_clears_reservation_and_manual_input_clears_offer() {
        let mut state = quota_state(None);
        load_list(
            &mut state,
            vec![schedule_value("sched-1", "active", json!({}))],
        );
        let actions = state.cancel_quota_resume();
        let deletes = rpc_of(&actions, schedules::SCHEDULE_DELETE_METHOD);
        assert_eq!(deletes.len(), 1);
        let pending = state.take_pending_request(&deletes[0].request_id).unwrap();
        let follow = state.on_rpc_result_for_host_with_context(
            schedules::SCHEDULE_DELETE_METHOD,
            json!({"scheduleId": "sched-1", "error": null}),
            LOCAL_HOST_ID,
            Some(&pending),
        );
        assert!(follow.is_empty());
        let view = state.current_quota_resume_view().unwrap();
        assert!(view.reservation.is_none());
        assert!(!view.deleting);
        assert!(
            view.custom_edit,
            "no reset time returns directly to custom input"
        );
        assert!(!state.status_message.is_empty());

        // Manual new input / new autonomous turn invalidates the failure fact,
        // hiding the card and dropping pending UI state.
        let mut state = quota_state(Some(future_iso(3600)));
        load_list(
            &mut state,
            vec![schedule_value("sched-1", "active", json!({}))],
        );
        state.sync_quota_resume_ui();
        state.agents[0].status = "running".to_owned();
        state.agents[0].quota_failure = None;
        assert!(state.current_quota_resume_view().is_none());
        state.sync_quota_resume_ui();
        assert!(state.quota_resume.ui.is_empty());
        assert!(state.submit_quota_resume().is_empty());
        assert!(state.cancel_quota_resume().is_empty());
    }

    #[test]
    fn agent_update_event_feeds_quota_offer_and_disconnect_clears_cache() {
        let mut state = quota_state(None);
        state.agents[0].status = "idle".to_owned();
        state.agents[0].quota_failure = None;
        assert!(state.current_quota_resume_view().is_none());
        let reset = future_iso(5400);
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": AGENT_ID,
                    "provider": "claude",
                    "cwd": "/tmp/ait",
                    "workspaceId": WORKSPACE_ID,
                    "status": "error",
                    "title": "quota task",
                    "runtimeInfo": {
                        "extra": {
                            "quotaFailure": {
                                "id": FAILURE_ID,
                                "resetsAt": reset,
                                "window": "5h"
                            }
                        }
                    }
                }
            }),
        );
        let view = state.current_quota_resume_view().expect("event-fed offer");
        assert_eq!(view.failure.window.as_deref(), Some("5h"));
        let (actions, _) = state.poll_quota_resume();
        assert_eq!(rpc_of(&actions, schedules::SCHEDULE_LIST_METHOD).len(), 1);
        load_list(
            &mut state,
            vec![schedule_value("sched-1", "active", json!({}))],
        );
        assert!(state.quota_resume_has_reservation());

        state.clear_quota_host_state(LOCAL_HOST_ID);
        assert!(state.quota_resume.lists.is_empty());
        assert!(state.quota_resume.ui.is_empty());
        assert!(!state.quota_resume_has_reservation());
    }

    #[test]
    fn schedule_list_parsing_keeps_quota_failure_id_for_reservations() {
        let payload = ScheduleListPayload::from_value(&json!({
            "schedules": [schedule_value("sched-1", "active", json!({}))]
        }));
        assert_eq!(payload.schedules.len(), 1);
        assert_eq!(
            payload.schedules[0].quota_failure_id.as_deref(),
            Some(FAILURE_ID)
        );
    }
}
