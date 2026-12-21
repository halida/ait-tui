use std::collections::HashMap;

use serde_json::{Value, json};

use crate::client::LOCAL_HOST_ID;
use crate::client::protocol::{AgentSnapshot, Workspace};
use crate::history::{
    AGENT_HISTORY_METHOD, AGENT_REFRESH_METHOD, HistoryEntry, HistoryPage, HistoryPlacement,
    history_params, sort_history_entries,
};
use crate::ui::composer::Composer;

use super::{Action, AppState, Focus, HostInfo, InputMode, effective_host_id};

pub const AGENT_ARCHIVE_METHOD: &str = "agent.archive.request";
pub const OBSERVED_SUBAGENTS_METHOD: &str = "agent.subagents.list.request";

#[derive(Debug, Clone, Default)]
pub struct HostHistoryState {
    pub supported: bool,
    pub loading: bool,
    pub loaded: bool,
    pub loading_more: bool,
    pub error: Option<String>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
    pub search_truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistoryFocus {
    #[default]
    List,
    Search,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryAgentRef {
    pub host_id: String,
    pub agent_id: String,
}

#[derive(Debug, Clone)]
pub struct HistoryConfirmArchive {
    pub host_id: String,
    pub agent_id: String,
    pub title: String,
    pub host_label: String,
}

#[derive(Debug, Clone, Default)]
pub struct HistoryModal {
    pub hosts: Vec<HostInfo>,
    /// 0 = all hosts, N = hosts[N - 1].
    pub host_filter: usize,
    pub host_states: HashMap<String, HostHistoryState>,
    pub entries: Vec<HistoryEntry>,
    pub selected: usize,
    pub search: Composer,
    pub applied_search: String,
    pub search_supported: bool,
    pub focus: HistoryFocus,
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<String>,
    pub confirm_archive: Option<HistoryConfirmArchive>,
    pub archive_pending: Option<HistoryAgentRef>,
    pub unarchive_pending: Option<HistoryAgentRef>,
}

impl HistoryModal {
    pub fn target_host_ids(&self) -> Vec<String> {
        if self.host_filter == 0 {
            self.hosts.iter().map(|host| host.id.clone()).collect()
        } else {
            self.hosts
                .get(self.host_filter - 1)
                .map(|host| vec![host.id.clone()])
                .unwrap_or_default()
        }
    }

    pub fn host_filter_label(&self) -> String {
        if self.host_filter == 0 {
            "全部".to_owned()
        } else {
            self.hosts
                .get(self.host_filter - 1)
                .map(|host| host.label.clone())
                .unwrap_or_else(|| "全部".to_owned())
        }
    }

    pub fn host_label(&self, host_id: &str) -> String {
        let effective = effective_host_id(host_id);
        self.hosts
            .iter()
            .find(|host| host.id == effective)
            .map(|host| host.label.clone())
            .unwrap_or_else(|| {
                if effective == LOCAL_HOST_ID {
                    "Local".to_owned()
                } else {
                    effective.to_owned()
                }
            })
    }

    pub fn selected_entry(&self) -> Option<&HistoryEntry> {
        self.entries.get(self.selected)
    }

    pub fn loading_more(&self) -> bool {
        self.host_states.values().any(|state| state.loading_more)
    }

    pub fn any_has_more(&self) -> bool {
        self.host_states
            .values()
            .any(|state| state.supported && state.has_more && state.next_cursor.is_some())
    }

    pub fn any_search_truncated(&self) -> bool {
        self.host_states
            .values()
            .any(|state| state.search_truncated)
    }

    fn sync_loading(&mut self) {
        self.loading = self.host_states.values().any(|state| state.loading);
        self.loaded = !self.loading;
    }
}

impl AppState {
    pub fn host_reachable(&self, host_id: &str) -> bool {
        let host_id = effective_host_id(host_id);
        if host_id == LOCAL_HOST_ID {
            self.connection.is_connected()
        } else {
            !self.is_local_duplicate_host(host_id)
                && self
                    .host_capabilities
                    .get(host_id)
                    .is_some_and(|caps| !caps.is_empty())
        }
    }

    fn history_request_action(host_id: &str, method: &str, params: Value) -> Action {
        if effective_host_id(host_id) == LOCAL_HOST_ID {
            Action::Request {
                method: method.to_owned(),
                params,
            }
        } else {
            Action::RequestTo {
                host_id: host_id.to_owned(),
                method: method.to_owned(),
                params,
            }
        }
    }

    fn history_hosts_snapshot(&self) -> Vec<HostInfo> {
        let mut hosts = self.hosts.clone();
        if hosts.is_empty() {
            hosts.push(HostInfo {
                id: LOCAL_HOST_ID.to_owned(),
                label: "Local".to_owned(),
                server_id: self.local_server_id.clone(),
            });
        }
        hosts
    }

    pub fn toggle_history_panel(&mut self) -> Vec<Action> {
        if self.history_panel.is_some() {
            self.close_history_panel();
            Vec::new()
        } else {
            self.open_history_modal()
        }
    }

    pub fn open_history_modal(&mut self) -> Vec<Action> {
        self.bot_directory = None;
        self.schedules_panel = None;
        self.task_board_panel = None;
        self.sidebar_visible = true;
        self.focus = Focus::Sidebar;
        self.mode = InputMode::Normal;
        if self.history_panel.is_some() {
            return Vec::new();
        }
        self.history_panel = Some(Box::new(HistoryModal {
            hosts: self.history_hosts_snapshot(),
            host_filter: 0,
            focus: HistoryFocus::List,
            ..Default::default()
        }));
        self.refresh_history_modal()
    }

    pub fn refresh_history_modal(&mut self) -> Vec<Action> {
        let Some(modal) = self.history_panel.as_ref() else {
            return Vec::new();
        };
        let previous_host = if modal.host_filter == 0 {
            None
        } else {
            modal
                .hosts
                .get(modal.host_filter - 1)
                .map(|host| host.id.clone())
        };
        let hosts = self.history_hosts_snapshot();
        let host_filter = previous_host
            .as_deref()
            .and_then(|id| {
                hosts
                    .iter()
                    .position(|host| host.id == id)
                    .map(|index| index + 1)
            })
            .unwrap_or(0);
        let target_ids: Vec<String> = if host_filter == 0 {
            hosts.iter().map(|host| host.id.clone()).collect()
        } else {
            hosts
                .get(host_filter - 1)
                .map(|host| vec![host.id.clone()])
                .unwrap_or_default()
        };
        let reachable_ids: Vec<String> = target_ids
            .iter()
            .filter(|host_id| self.host_reachable(host_id))
            .cloned()
            .collect();
        let all_support_history = !reachable_ids.is_empty()
            && reachable_ids
                .iter()
                .all(|host_id| self.supports_method_for_host(host_id, AGENT_HISTORY_METHOD));
        let applied_search = modal.applied_search.trim().to_owned();
        let effective_search = if all_support_history {
            applied_search.clone()
        } else {
            String::new()
        };

        let mut states = HashMap::new();
        let mut requests = Vec::new();
        for host_id in &target_ids {
            let reachable = reachable_ids.iter().any(|id| id == host_id);
            let supported =
                reachable && self.supports_method_for_host(host_id, AGENT_HISTORY_METHOD);
            let state = HostHistoryState {
                supported,
                loading: supported,
                loaded: !supported,
                ..Default::default()
            };
            if supported {
                let include_observed =
                    self.supports_method_for_host(host_id, OBSERVED_SUBAGENTS_METHOD);
                requests.push(Self::history_request_action(
                    host_id,
                    AGENT_HISTORY_METHOD,
                    history_params(None, &effective_search, include_observed),
                ));
            }
            states.insert(host_id.clone(), state);
        }

        if let Some(modal) = self.history_panel.as_mut() {
            modal.hosts = hosts;
            modal.host_filter = host_filter;
            modal.host_states = states;
            modal.entries.clear();
            modal.selected = 0;
            modal.search_supported = all_support_history;
            modal.confirm_archive = None;
            modal.archive_pending = None;
            modal.sync_loading();
            modal.error = None;
        }
        requests
    }

    pub fn load_more_history(&mut self) -> Vec<Action> {
        let Some(modal) = self.history_panel.as_ref() else {
            return Vec::new();
        };
        let target_ids = modal.target_host_ids();
        let effective_search = if modal.search_supported {
            modal.applied_search.trim().to_owned()
        } else {
            String::new()
        };
        let mut requests_spec = Vec::new();
        for host_id in target_ids {
            let Some(state) = modal.host_states.get(&host_id) else {
                continue;
            };
            if !state.supported
                || !state.has_more
                || state.loading
                || state.loading_more
                || state.next_cursor.is_none()
            {
                continue;
            }
            let cursor = state.next_cursor.clone().unwrap_or_default();
            let include_observed =
                self.supports_method_for_host(&host_id, OBSERVED_SUBAGENTS_METHOD);
            requests_spec.push((host_id, cursor, include_observed));
        }
        if requests_spec.is_empty() {
            return Vec::new();
        }
        let Some(modal) = self.history_panel.as_mut() else {
            return Vec::new();
        };
        let mut actions = Vec::with_capacity(requests_spec.len());
        for (host_id, cursor, include_observed) in requests_spec {
            if let Some(state) = modal.host_states.get_mut(&host_id) {
                state.loading_more = true;
            }
            actions.push(Self::history_request_action(
                &host_id,
                AGENT_HISTORY_METHOD,
                history_params(Some(&cursor), &effective_search, include_observed),
            ));
        }
        actions
    }

    pub fn cycle_history_host_filter(&mut self, forward: bool) -> Vec<Action> {
        let Some(modal) = self.history_panel.as_mut() else {
            return Vec::new();
        };
        if modal.hosts.len() <= 1 {
            return Vec::new();
        }
        let total = modal.hosts.len() + 1;
        modal.host_filter = if forward {
            (modal.host_filter + 1) % total
        } else {
            (modal.host_filter + total - 1) % total
        };
        modal.selected = 0;
        modal.error = None;
        modal.confirm_archive = None;
        self.refresh_history_modal()
    }

    pub fn move_history_selection(&mut self, delta: isize) {
        let Some(modal) = self.history_panel.as_mut() else {
            return;
        };
        let len = modal.entries.len() as isize;
        if len == 0 {
            modal.selected = 0;
            return;
        }
        modal.selected = (modal.selected as isize + delta).clamp(0, len - 1) as usize;
    }

    pub fn history_selection_home(&mut self) {
        if let Some(modal) = self.history_panel.as_mut() {
            modal.selected = 0;
        }
    }

    pub fn history_selection_end(&mut self) {
        if let Some(modal) = self.history_panel.as_mut() {
            modal.selected = modal.entries.len().saturating_sub(1);
        }
    }

    pub fn focus_history_search(&mut self) {
        let Some(modal) = self.history_panel.as_mut() else {
            return;
        };
        if !modal.search_supported {
            modal.error = Some("当前主机不支持搜索（需更新主机）".to_owned());
            return;
        }
        modal.focus = HistoryFocus::Search;
        modal.error = None;
    }

    pub fn history_search_paste(&mut self, text: &str) {
        let Some(modal) = self.history_panel.as_mut() else {
            return;
        };
        if modal.focus != HistoryFocus::Search || modal.confirm_archive.is_some() {
            return;
        }
        let cleaned: String = text.chars().filter(|ch| !ch.is_control()).collect();
        modal.search.insert_str(&cleaned);
        modal.error = None;
    }

    pub fn submit_history_search(&mut self) -> Vec<Action> {
        let query = match self.history_panel.as_mut() {
            Some(modal) => {
                modal.focus = HistoryFocus::List;
                modal.search.text().trim().to_owned()
            }
            _ => return Vec::new(),
        };
        let changed = match self.history_panel.as_ref() {
            Some(modal) => modal.applied_search != query,
            _ => false,
        };
        if !changed {
            return Vec::new();
        }
        if let Some(modal) = self.history_panel.as_mut() {
            modal.applied_search = query;
            modal.selected = 0;
            modal.error = None;
        }
        self.refresh_history_modal()
    }

    pub fn clear_history_search(&mut self) -> Vec<Action> {
        let should_refresh = match self.history_panel.as_mut() {
            Some(modal) => {
                let had_search =
                    !modal.applied_search.trim().is_empty() || !modal.search.is_empty();
                modal.search = Composer::default();
                modal.applied_search.clear();
                modal.focus = HistoryFocus::List;
                modal.selected = 0;
                modal.error = None;
                had_search
            }
            _ => false,
        };
        if should_refresh {
            self.refresh_history_modal()
        } else {
            Vec::new()
        }
    }

    pub fn open_selected_history_entry(&mut self) -> Vec<Action> {
        let Some(entry) = self.history_panel.as_ref().and_then(|modal| modal.selected_entry().cloned()) else {
            return Vec::new();
        };
        if entry.is_archived() {
            if let Some(modal) = self.history_panel.as_mut() {
                modal.error = Some("该会话已归档，按 u 取消归档并打开".to_owned());
            }
            return Vec::new();
        }
        if let Some(modal) = self.history_panel.as_mut() {
            modal.error = None;
        }
        self.mode = InputMode::Normal;
        let actions =
            self.open_history_agent(&entry.host_id, entry.agent.clone(), entry.placement.clone());
        self.focus = super::Focus::Timeline;
        actions
    }

    fn open_history_agent(
        &mut self,
        host_id: &str,
        mut agent: AgentSnapshot,
        placement: HistoryPlacement,
    ) -> Vec<Action> {
        let host_id = effective_host_id(host_id).to_owned();
        agent.host_id = host_id.clone();
        let agent_id = agent.id.clone();
        if let Some(workspace_id) = agent
            .workspace_id
            .clone()
            .filter(|id| !id.trim().is_empty())
        {
            let exists = self.workspaces.iter().any(|workspace| {
                workspace.id == workspace_id && effective_host_id(&workspace.host_id) == host_id
            });
            if !exists {
                let workspace_name = placement
                    .workspace_name
                    .clone()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| placement.project_name.clone());
                let project_name = if placement.project_name.trim().is_empty() {
                    placement.project_key.clone()
                } else {
                    placement.project_name.clone()
                };
                self.workspaces.push(Workspace {
                    id: workspace_id,
                    project_id: placement.project_key.clone(),
                    name: workspace_name.clone(),
                    title: placement.workspace_name.clone(),
                    project_display_name: project_name,
                    workspace_directory: placement.cwd.clone().unwrap_or_else(|| agent.cwd.clone()),
                    status: "done".to_owned(),
                    host_id: host_id.clone(),
                    ..Default::default()
                });
            }
        }
        if self.agent_by_id(&agent_id).is_none() {
            self.upsert_agent(agent);
        }
        let is_subagent = self
            .agent_by_id(&agent_id)
            .is_some_and(|current| !self.is_workspace_root_agent(current));
        if is_subagent {
            let actions = self.open_subagent(agent_id);
            self.focus = super::Focus::Timeline;
            actions
        } else {
            let actions = self.select_agent(agent_id);
            self.focus = super::Focus::Timeline;
            actions
        }
    }

    pub fn request_archive_selected_history(&mut self) -> Vec<Action> {
        let Some(entry) = self.history_panel.as_ref().and_then(|modal| modal.selected_entry().cloned()) else {
            return Vec::new();
        };
        let host_id = effective_host_id(&entry.host_id).to_owned();
        let host_label = self.host_label(&entry.host_id);
        if !self.host_reachable(&host_id) {
            if let Some(modal) = self.history_panel.as_mut() {
                modal.error = Some(format!("{host_label} 离线"));
            }
            return Vec::new();
        }
        if entry.is_archived() {
            if let Some(modal) = self.history_panel.as_mut() {
                modal.error = Some("该会话已归档".to_owned());
            }
            return Vec::new();
        }
        if entry.agent.status == "running" {
            if let Some(modal) = self.history_panel.as_mut() {
                modal.error = None;
                modal.confirm_archive = Some(HistoryConfirmArchive {
                    host_id,
                    agent_id: entry.agent.id.clone(),
                    title: entry.title(),
                    host_label,
                });
            }
            return Vec::new();
        }
        let agent_id = entry.agent.id.clone();
        if let Some(modal) = self.history_panel.as_mut() {
            modal.confirm_archive = None;
            modal.archive_pending = Some(HistoryAgentRef {
                host_id: host_id.clone(),
                agent_id: agent_id.clone(),
            });
            modal.error = None;
        }
        self.status_message = "正在归档会话…".to_owned();
        vec![Self::history_request_action(
            &host_id,
            AGENT_ARCHIVE_METHOD,
            json!({ "agentId": agent_id }),
        )]
    }

    pub fn confirm_history_archive(&mut self) -> Vec<Action> {
        let Some(confirm) = (match self.history_panel.as_mut() {
            Some(modal) => modal.confirm_archive.take(),
            _ => None,
        }) else {
            return Vec::new();
        };
        if !self.host_reachable(&confirm.host_id) {
            if let Some(modal) = self.history_panel.as_mut() {
                modal.error = Some(format!("{} 离线", confirm.host_label));
            }
            return Vec::new();
        }
        let agent_id = confirm.agent_id.clone();
        if let Some(modal) = self.history_panel.as_mut() {
            modal.archive_pending = Some(HistoryAgentRef {
                host_id: confirm.host_id.clone(),
                agent_id: agent_id.clone(),
            });
            modal.error = None;
        }
        self.status_message = "正在归档会话…".to_owned();
        vec![Self::history_request_action(
            &confirm.host_id,
            AGENT_ARCHIVE_METHOD,
            json!({ "agentId": agent_id }),
        )]
    }

    pub fn cancel_history_archive(&mut self) {
        if let Some(modal) = self.history_panel.as_mut() {
            modal.confirm_archive = None;
            modal.error = None;
        }
    }

    pub fn request_unarchive_selected_history(&mut self) -> Vec<Action> {
        let Some(entry) = self.history_panel.as_ref().and_then(|modal| modal.selected_entry().cloned()) else {
            return Vec::new();
        };
        if !entry.is_archived() {
            if let Some(modal) = self.history_panel.as_mut() {
                modal.error = Some("该会话未归档".to_owned());
            }
            return Vec::new();
        }
        let host_id = effective_host_id(&entry.host_id).to_owned();
        let host_label = self.host_label(&entry.host_id);
        if !self.host_reachable(&host_id) {
            if let Some(modal) = self.history_panel.as_mut() {
                modal.error = Some(format!("{host_label} 离线"));
            }
            return Vec::new();
        }
        if !self.supports_method_for_host(&host_id, AGENT_REFRESH_METHOD) {
            if let Some(modal) = self.history_panel.as_mut() {
                modal.error = Some("当前主机不支持取消归档（需更新主机）".to_owned());
            }
            return Vec::new();
        }
        let agent_id = entry.agent.id.clone();
        if let Some(modal) = self.history_panel.as_mut() {
            modal.unarchive_pending = Some(HistoryAgentRef {
                host_id: host_id.clone(),
                agent_id: agent_id.clone(),
            });
            modal.error = None;
        }
        self.status_message = "正在取消归档并打开会话…".to_owned();
        vec![Self::history_request_action(
            &host_id,
            AGENT_REFRESH_METHOD,
            json!({ "agentId": agent_id }),
        )]
    }

    pub(super) fn handle_history_result(&mut self, host_id: &str, result: &Value) {
        let page = HistoryPage::from_value(host_id, result);
        let search_active = match self.history_panel.as_ref() {
            Some(modal) => {
                modal.search_supported && !modal.applied_search.trim().is_empty()
            }
            _ => false,
        };
        let workspace_names: HashMap<String, (String, String)> = self
            .workspaces
            .iter()
            .filter(|workspace| effective_host_id(&workspace.host_id) == host_id)
            .map(|workspace| {
                (
                    workspace.id.clone(),
                    (
                        workspace.display_name().to_owned(),
                        workspace.project_label().to_owned(),
                    ),
                )
            })
            .collect();
        let Some(modal) = self.history_panel.as_mut() else {
            return;
        };
        if !modal.host_states.contains_key(host_id) {
            return;
        }
        {
            let Some(state) = modal.host_states.get_mut(host_id) else {
                return;
            };
            state.loading = false;
            state.loading_more = false;
            state.loaded = true;
            state.error = page.error.clone();
            if page.error.is_none() {
                state.next_cursor = page.next_cursor.clone();
                state.has_more = page.has_more;
                state.search_truncated = search_active && page.search_truncated;
            }
        }
        if page.error.is_none() {
            for mut entry in page.entries {
                if let Some(workspace_id) = entry.agent.workspace_id.as_deref()
                    && let Some((workspace_name, project_name)) = workspace_names.get(workspace_id)
                {
                    if entry
                        .placement
                        .workspace_name
                        .as_deref()
                        .is_none_or(|name| name.trim().is_empty())
                    {
                        entry.placement.workspace_name = Some(workspace_name.clone());
                    }
                    if entry.placement.project_name.trim().is_empty() {
                        entry.placement.project_name = project_name.clone();
                    }
                }
                if let Some(existing) = modal.entries.iter_mut().find(|existing| {
                    effective_host_id(&existing.host_id) == host_id
                        && existing.agent.id == entry.agent.id
                }) {
                    *existing = entry;
                } else {
                    modal.entries.push(entry);
                }
            }
            sort_history_entries(&mut modal.entries);
            if modal.selected >= modal.entries.len() {
                modal.selected = modal.entries.len().saturating_sub(1);
            }
        }
        modal.sync_loading();
    }

    pub(super) fn handle_history_rpc_error(&mut self, host_id: &str, method: &str, error: &str) {
        match method {
            AGENT_HISTORY_METHOD => {
                if let Some(modal) = self.history_panel.as_mut() {
                    if let Some(state) = modal.host_states.get_mut(host_id) {
                        state.loading = false;
                        state.loading_more = false;
                        state.loaded = true;
                        state.error = Some(error.to_owned());
                    }
                    modal.sync_loading();
                }
            }
            AGENT_ARCHIVE_METHOD => {
                if let Some(modal) = self.history_panel.as_mut() {
                    modal.archive_pending = None;
                    modal.confirm_archive = None;
                    modal.error = Some(format!("归档失败：{error}"));
                }
            }
            AGENT_REFRESH_METHOD => {
                if let Some(modal) = self.history_panel.as_mut() {
                    modal.unarchive_pending = None;
                    modal.error = Some(format!("取消归档失败：{error}"));
                }
            }
            _ => {}
        }
    }

    pub(super) fn handle_history_archive_result(
        &mut self,
        host_id: &str,
        result: &Value,
    ) -> Option<Vec<Action>> {
        let host_id = effective_host_id(host_id).to_owned();
        let pending = match self.history_panel.as_ref() {
            Some(modal) => modal.archive_pending.clone(),
            _ => None,
        };
        let result_agent_id = result
            .get("agentId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let agent_id = match (&pending, result_agent_id) {
            (Some(pending), Some(result_id))
                if pending.host_id == host_id && pending.agent_id == result_id =>
            {
                result_id
            }
            (Some(pending), None) if pending.host_id == host_id => pending.agent_id.clone(),
            _ => return None,
        };
        let archived_at = result
            .get("archivedAt")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());
        if let Some(modal) = self.history_panel.as_mut() {
            modal.archive_pending = None;
            modal.confirm_archive = None;
            modal.error = None;
            if let Some(entry) = modal.entries.iter_mut().find(|entry| {
                effective_host_id(&entry.host_id) == host_id && entry.agent.id == agent_id
            }) {
                entry.agent.archived_at = Some(archived_at);
                entry.agent.status = "closed".to_owned();
            }
        }
        let actions = self.remove_agent_and_reselect(&agent_id);
        self.status_message = "已归档会话".to_owned();
        Some(actions)
    }

    pub(super) fn handle_agent_refresh_result(
        &mut self,
        host_id: &str,
        result: &Value,
    ) -> Vec<Action> {
        let pending = match self.history_panel.as_ref() {
            Some(modal) => modal.unarchive_pending.clone(),
            _ => None,
        };
        let parsed_agent = result.get("agent").and_then(AgentSnapshot::from_value);
        let Some(pending) = pending else {
            if let Some(mut agent) = parsed_agent {
                agent.host_id = host_id.to_owned();
                if !agent.is_archived() {
                    self.upsert_agent(agent);
                }
            }
            return Vec::new();
        };
        if pending.host_id != effective_host_id(host_id) {
            return Vec::new();
        }
        let Some(mut agent) = parsed_agent else {
            if let Some(modal) = self.history_panel.as_mut() {
                modal.unarchive_pending = None;
                modal.error = Some("取消归档未返回会话".to_owned());
            }
            return Vec::new();
        };
        agent.host_id = host_id.to_owned();
        agent.archived_at = None;
        let placement = match self.history_panel.as_ref() {
            Some(modal) => modal
                .entries
                .iter()
                .find(|entry| {
                    effective_host_id(&entry.host_id) == pending.host_id
                        && entry.agent.id == pending.agent_id
                })
                .map(|entry| entry.placement.clone())
                .unwrap_or_default(),
            _ => HistoryPlacement::default(),
        };
        if let Some(modal) = self.history_panel.as_mut() {
            modal.unarchive_pending = None;
            modal.error = None;
            if let Some(entry) = modal.entries.iter_mut().find(|entry| {
                effective_host_id(&entry.host_id) == pending.host_id
                    && entry.agent.id == pending.agent_id
            }) {
                entry.agent.archived_at = None;
                entry.agent.status = agent.status.clone();
            }
        }
        self.mode = InputMode::Normal;
        let actions = self.open_history_agent(&pending.host_id, agent, placement);
        self.focus = super::Focus::Timeline;
        self.status_message = "已取消归档并打开会话".to_owned();
        actions
    }

    pub(super) fn prune_history_host(&mut self, host_id: &str) {
        let effective = effective_host_id(host_id).to_owned();
        let Some(modal) = self.history_panel.as_mut() else {
            return;
        };
        modal.host_states.remove(&effective);
        modal
            .entries
            .retain(|entry| effective_host_id(&entry.host_id) != effective);
        if effective != LOCAL_HOST_ID
            && let Some(position) = modal.hosts.iter().position(|host| host.id == effective)
        {
            modal.hosts.remove(position);
            if modal.host_filter == position + 1 {
                modal.host_filter = 0;
            } else if modal.host_filter > position + 1 {
                modal.host_filter -= 1;
            }
        }
        if modal.selected >= modal.entries.len() {
            modal.selected = modal.entries.len().saturating_sub(1);
        }
        modal.search_supported = !modal.host_states.is_empty()
            && modal.host_states.values().all(|state| state.supported);
        modal.sync_loading();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ClientEvent;
    use crate::state::ConnectionStatus;
    use serde_json::json;

    fn history_state() -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.21".to_owned(),
        };
        state.server_capabilities = vec![
            AGENT_HISTORY_METHOD.to_owned(),
            AGENT_ARCHIVE_METHOD.to_owned(),
            AGENT_REFRESH_METHOD.to_owned(),
            OBSERVED_SUBAGENTS_METHOD.to_owned(),
        ];
        state
            .host_capabilities
            .insert(LOCAL_HOST_ID.to_owned(), state.server_capabilities.clone());
        state.workspaces.push(Workspace {
            id: "wks_1".to_owned(),
            project_id: "prj_1".to_owned(),
            name: "ait".to_owned(),
            title: Some("ait".to_owned()),
            project_display_name: "Ait".to_owned(),
            workspace_directory: "/tmp/ait".to_owned(),
            status: "done".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "agent_active".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("wks_1".to_owned()),
            cwd: "/tmp/ait".to_owned(),
            status: "idle".to_owned(),
            title: Some("Active work".to_owned()),
            updated_at: Some("2026-12-20T08:00:00Z".to_owned()),
            host_id: LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        });
        state
    }

    fn history_entry_json(input: &serde_json::Value) -> serde_json::Value {
        let id = input.get("id").and_then(Value::as_str).unwrap_or("agt");
        let title = input
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Session");
        let updated = input
            .get("updatedAt")
            .and_then(Value::as_str)
            .unwrap_or("2026-12-20T08:00:00Z");
        json!({
            "agent": {
                "id": id,
                "provider": "codex",
                "status": input.get("status").and_then(Value::as_str).unwrap_or("idle"),
                "title": title,
                "cwd": "/tmp/ait",
                "workspaceId": "wks_1",
                "updatedAt": updated,
                "archivedAt": input.get("archivedAt").cloned().unwrap_or(Value::Null)
            },
            "project": {
                "projectKey": "/tmp/ait",
                "projectName": "Ait",
                "workspaceName": "ait",
                "checkout": {"cwd": "/tmp/ait", "currentBranch": "main"}
            }
        })
    }

    fn history_page(entries: Vec<Value>, has_more: bool, cursor: Option<&str>) -> Value {
        json!({
            "entries": entries,
            "pageInfo": {"nextCursor": cursor, "prevCursor": null, "hasMore": has_more}
        })
    }

    #[test]
    fn opens_with_protocol_params_and_merges_history_across_hosts() {
        let mut state = history_state();
        state.hosts.push(HostInfo {
            id: "node-1".to_owned(),
            label: "Remote".to_owned(),
            server_id: "srv-1".to_owned(),
        });
        state
            .host_capabilities
            .insert("node-1".to_owned(), vec![AGENT_HISTORY_METHOD.to_owned()]);
        let actions = state.open_history_modal();
        assert!(state.is_history_open());
        assert!(state.modal.is_none());
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            Action::Request { method, params }
                if method == AGENT_HISTORY_METHOD
                    && params["sort"][0]["key"] == "updated_at"
                    && params["sort"][0]["direction"] == "desc"
                    && params["page"]["limit"] == 200
                    && params.get("includeObserved") == Some(&json!(true))
        ));
        assert!(matches!(
            &actions[1],
            Action::RequestTo { host_id, method, params }
                if host_id == "node-1"
                    && method == AGENT_HISTORY_METHOD
                    && params.get("includeObserved").is_none()
        ));

        state.on_rpc_result(
            AGENT_HISTORY_METHOD,
            history_page(
                vec![history_entry_json(&json!({
                    "id": "older",
                    "title": "Older",
                    "updatedAt": "2026-12-19T08:00:00Z",
                    "archivedAt": "2026-12-19T09:00:00Z"
                }))],
                false,
                None,
            ),
        );
        state.on_rpc_result_for_host(
            AGENT_HISTORY_METHOD,
            history_page(
                vec![history_entry_json(&json!({
                    "id": "newer",
                    "title": "Newer",
                    "updatedAt": "2026-12-20T09:00:00Z"
                }))],
                false,
                None,
            ),
            "node-1",
        );
        let Some(modal) = state.history_panel.as_ref() else {
            panic!("history modal expected");
        };
        let ids: Vec<&str> = modal
            .entries
            .iter()
            .map(|entry| entry.agent.id.as_str())
            .collect();
        assert_eq!(ids, ["newer", "older"]);
        assert!(modal.entries[1].is_archived());
        assert_eq!(modal.host_label(&modal.entries[1].host_id), "Local");
        assert!(modal.loaded);
        assert!(!modal.loading);
        assert!(modal.search_supported);
    }

    #[test]
    fn search_and_pagination_use_daemon_query_and_per_host_cursors() {
        let mut state = history_state();
        state.close_history_panel();
        state.open_history_modal();
        state.on_rpc_result(
            AGENT_HISTORY_METHOD,
            history_page(vec![], true, Some("cursor-1")),
        );
        state.focus_history_search();
        if let Some(modal) = state.history_panel.as_mut() {
            modal.search.insert_str("trmnl");
        }
        let actions = state.submit_history_search();
        assert!(matches!(
            &actions[0],
            Action::Request { method, params }
                if method == AGENT_HISTORY_METHOD && params["search"] == "trmnl"
        ));
        state.on_rpc_result(
            AGENT_HISTORY_METHOD,
            json!({
                "entries": [history_entry_json(&json!({"id": "top", "title": "Top match", "updatedAt": "2026-12-20T09:00:00Z"}))],
                "pageInfo": {"nextCursor": null, "prevCursor": null, "hasMore": false},
                "searchTruncated": true
            }),
        );
        if let Some(modal) = state.history_panel.as_mut() {
            assert!(modal.any_search_truncated());
            assert_eq!(modal.applied_search, "trmnl");
        }

        // Clearing search resets the query and reloads page one.
        let actions = state.clear_history_search();
        assert!(matches!(
            &actions[0],
            Action::Request { params, .. } if params.get("search").is_none()
        ));
        state.on_rpc_result(
            AGENT_HISTORY_METHOD,
            history_page(
                vec![history_entry_json(
                    &json!({"id": "page-1", "title": "Page 1"}),
                )],
                true,
                Some("cursor-2"),
            ),
        );
        let actions = state.load_more_history();
        assert!(matches!(
            &actions[0],
            Action::Request { method, params }
                if method == AGENT_HISTORY_METHOD
                    && params["page"]["cursor"] == "cursor-2"
        ));
        state.on_rpc_result(
            AGENT_HISTORY_METHOD,
            history_page(
                vec![
                    history_entry_json(&json!({"id": "page-1", "title": "Page 1"})),
                    history_entry_json(&json!({"id": "page-2", "title": "Page 2"})),
                ],
                false,
                None,
            ),
        );
        let Some(modal) = state.history_panel.as_ref() else {
            panic!("history modal expected");
        };
        assert_eq!(modal.entries.len(), 2);
        assert!(modal.entries.iter().any(|entry| entry.agent.id == "page-2"));
    }

    #[test]
    fn search_is_gated_when_any_target_host_lacks_history_support() {
        let mut state = history_state();
        state.hosts.push(HostInfo {
            id: "node-old".to_owned(),
            label: "Old".to_owned(),
            server_id: "srv-old".to_owned(),
        });
        state.host_capabilities.insert(
            "node-old".to_owned(),
            vec!["workspace.list.request".to_owned()],
        );
        let actions = state.open_history_modal();
        assert_eq!(actions.len(), 1);
        let Some(modal) = state.history_panel.as_ref() else {
            panic!("history modal expected");
        };
        assert!(!modal.search_supported);
        assert_eq!(modal.search, Composer::default());
        state.focus_history_search();
        let Some(modal) = state.history_panel.as_ref() else {
            panic!("history modal expected");
        };
        assert_eq!(modal.focus, HistoryFocus::List);
        assert!(modal.error.is_some());
    }

    #[test]
    fn active_entry_opens_archived_entry_requires_unarchive() {
        let mut state = history_state();
        state.close_history_panel();
        state.open_history_modal();
        state.on_rpc_result(
            AGENT_HISTORY_METHOD,
            history_page(
                vec![
                    history_entry_json(&json!({"id": "agent_active", "title": "Active work"})),
                    history_entry_json(&json!({
                        "id": "agent_archived",
                        "title": "Archived work",
                        "updatedAt": "2026-12-19T08:00:00Z",
                        "archivedAt": "2026-12-19T09:00:00Z"
                    })),
                ],
                false,
                None,
            ),
        );
        let actions = state.open_selected_history_entry();
        assert!(state.modal.is_none());
        assert!(state.is_history_open());
        assert_eq!(state.focus, Focus::Timeline);
        assert_eq!(state.selected_agent.as_deref(), Some("agent_active"));
        assert_eq!(state.selected_workspace.as_deref(), Some("wks_1"));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::FetchTimeline { agent_id, .. } if agent_id == "agent_active"
        )));

        state.close_history_panel();
        state.open_history_modal();
        state.on_rpc_result(
            AGENT_HISTORY_METHOD,
            history_page(
                vec![history_entry_json(&json!({
                    "id": "agent_archived",
                    "title": "Archived work",
                    "updatedAt": "2026-12-19T08:00:00Z",
                    "archivedAt": "2026-12-19T09:00:00Z"
                }))],
                false,
                None,
            ),
        );
        let actions = state.open_selected_history_entry();
        assert!(actions.is_empty());
        let Some(modal) = state.history_panel.as_ref() else {
            panic!("archived session keeps history open with hint");
        };
        assert!(modal.error.as_deref().unwrap_or("").contains("已归档"));

        let actions = state.request_unarchive_selected_history();
        assert!(matches!(
            &actions[0],
            Action::Request { method, params }
                if method == AGENT_REFRESH_METHOD && params["agentId"] == "agent_archived"
        ));
        let actions = state.on_rpc_result(
            AGENT_REFRESH_METHOD,
            json!({
                "status": "agent_refreshed",
                "agentId": "agent_archived",
                "agent": {
                    "id": "agent_archived",
                    "provider": "codex",
                    "workspaceId": "wks_1",
                    "cwd": "/tmp/ait",
                    "status": "idle",
                    "title": "Archived work",
                    "updatedAt": "2026-12-20T10:00:00Z",
                    "archivedAt": null
                }
            }),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.selected_agent.as_deref(), Some("agent_archived"));
        assert!(
            state
                .agent_by_id("agent_archived")
                .is_some_and(|agent| !agent.is_archived())
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::FetchTimeline { agent_id, .. } if agent_id == "agent_archived"
        )));
    }

    #[test]
    fn archive_confirms_running_sessions_and_updates_history_entries() {
        let mut state = history_state();
        state.close_history_panel();
        state.open_history_modal();
        state.on_rpc_result(
            AGENT_HISTORY_METHOD,
            history_page(
                vec![
                    history_entry_json(&json!({
                        "id": "agent_running",
                        "title": "Running work",
                        "status": "running",
                        "updatedAt": "2026-12-20T09:00:00Z"
                    })),
                    history_entry_json(&json!({
                        "id": "agent_active",
                        "title": "Active work",
                        "updatedAt": "2026-12-20T08:00:00Z"
                    })),
                ],
                false,
                None,
            ),
        );
        // Running entry asks for confirmation first.
        let actions = state.request_archive_selected_history();
        assert!(actions.is_empty());
        let Some(modal) = state.history_panel.as_ref() else {
            panic!("history modal expected");
        };
        assert!(modal.confirm_archive.is_some());
        let actions = state.confirm_history_archive();
        assert!(matches!(
            &actions[0],
            Action::Request { method, params }
                if method == AGENT_ARCHIVE_METHOD && params["agentId"] == "agent_running"
        ));
        let actions = state.on_rpc_result(
            AGENT_ARCHIVE_METHOD,
            json!({"agentId": "agent_running", "archivedAt": "2026-12-20T10:00:00Z"}),
        );
        assert!(actions.is_empty());
        let Some(modal) = state.history_panel.as_ref() else {
            panic!("history stays open after archive");
        };
        let entry = modal
            .entries
            .iter()
            .find(|entry| entry.agent.id == "agent_running")
            .unwrap();
        assert!(entry.is_archived());
        assert_eq!(entry.agent.status, "closed");

        // Selecting the non-running active entry archives immediately.
        state.move_history_selection(1);
        let actions = state.request_archive_selected_history();
        assert!(matches!(
            &actions[0],
            Action::Request { method, params }
                if method == AGENT_ARCHIVE_METHOD && params["agentId"] == "agent_active"
        ));
        state.on_rpc_result(
            AGENT_ARCHIVE_METHOD,
            json!({"agentId": "agent_active", "archivedAt": "2026-12-20T10:05:00Z"}),
        );
        assert!(state.agent_by_id("agent_active").is_none());
        assert_eq!(state.status_message, "已归档会话");
    }

    #[test]
    fn history_rpc_errors_and_host_pruning_reset_modal_state() {
        let mut state = history_state();
        state.hosts.push(HostInfo {
            id: "node-1".to_owned(),
            label: "Remote".to_owned(),
            server_id: "srv-1".to_owned(),
        });
        state
            .host_capabilities
            .insert("node-1".to_owned(), vec![AGENT_HISTORY_METHOD.to_owned()]);
        state.close_history_panel();
        state.open_history_modal();
        state.on_rpc_result_for_host(
            AGENT_HISTORY_METHOD,
            history_page(
                vec![history_entry_json(
                    &json!({"id": "remote-1", "title": "Remote"}),
                )],
                false,
                None,
            ),
            "node-1",
        );
        state.remove_host_records("node-1");
        let Some(modal) = state.history_panel.as_ref() else {
            panic!("history modal expected");
        };
        assert!(modal.entries.is_empty());
        assert!(modal.hosts.iter().all(|host| host.id != "node-1"));

        state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: AGENT_HISTORY_METHOD.to_owned(),
            request_id: None,
            code: "agent_io".to_owned(),
            message: "boom".to_owned(),
        });
        let Some(modal) = state.history_panel.as_ref() else {
            panic!("history modal expected");
        };
        assert!(!modal.loading);
        assert!(modal.loaded);
        assert_eq!(
            modal
                .host_states
                .get(LOCAL_HOST_ID)
                .and_then(|state| state.error.as_deref()),
            Some("agent.history.get.request failed: agent_io: boom")
        );
    }
}
