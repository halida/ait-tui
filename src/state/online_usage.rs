use super::*;

/// Shared provider quota snapshot and refresh state for both the Usage modal
/// and the compact status-bar indicator (one request path, no duplicate fetch).
#[derive(Debug, Clone, Default)]
pub struct UsageState {
    pub list: Option<UsageListResult>,
    pub list_loading: bool,
    pub list_refreshing: bool,
    pub list_error: Option<String>,
    pub list_inflight: bool,
    pub last_request_tick: Option<u64>,
    pub display_as: UsageDisplayAs,
    /// Explicit user pin selection; `None` follows ait defaults.
    pub pins: Option<Vec<UsagePin>>,
    /// Selected usage window for pin toggling in the Usage modal.
    pub selected_window: Option<UsagePin>,
}

impl AppState {
    pub fn open_context_usage_modal(&mut self) -> Vec<Action> {
        let Some(agent) = self.current_agent() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        let (host_id, target_agent_id) = if let Some(bot_modal) = self.active_bot() {
            let host_id = effective_host_id(&bot_modal.host_id).to_owned();
            let target = bot_modal
                .conversation
                .as_ref()
                .and_then(|c| c.session_agent_id.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            (host_id, target)
        } else {
            let host_id = effective_host_id(&agent.host_id).to_owned();
            let target = (!is_pending_agent_tab_id(&agent.id)
                && !is_file_tab_id(&agent.id)
                && !is_bot_tab_id(&agent.id))
            .then(|| agent.id.clone());
            (host_id, target)
        };
        let supported = target_agent_id.is_some()
            && self.supports_method_for_host(
                &host_id,
                crate::client::protocol::AGENT_STATISTICS_GET_METHOD,
            );
        let modal = ContextUsageModal {
            host_id: host_id.clone(),
            target_agent_id: target_agent_id.clone(),
            supported,
            loading: supported,
            ..Default::default()
        };
        self.modal = Some(Modal::ContextUsage(modal));
        if supported && let Some(agent_id) = target_agent_id {
            vec![self.request_agent_statistics(&host_id, &agent_id)]
        } else {
            Vec::new()
        }
    }

    pub fn refresh_context_usage_modal(&mut self) -> Vec<Action> {
        let (host_id, agent_id) = match &mut self.modal {
            Some(Modal::ContextUsage(modal)) if modal.supported => {
                let Some(agent_id) = modal.target_agent_id.clone() else {
                    return Vec::new();
                };
                modal.loading = true;
                modal.error = None;
                (modal.host_id.clone(), agent_id)
            }
            _ => return Vec::new(),
        };
        vec![self.request_agent_statistics(&host_id, &agent_id)]
    }

    fn request_agent_statistics(&mut self, host_id: &str, agent_id: &str) -> Action {
        self.issue_host_rpc(
            host_id,
            crate::client::protocol::AGENT_STATISTICS_GET_METHOD,
            json!({ "agentId": agent_id }),
            RequestKind::AgentStatistics {
                host_id: effective_host_id(host_id).to_owned(),
                agent_id: agent_id.to_owned(),
            },
        )
    }

    pub fn scroll_context_usage(&mut self, delta: isize) {
        if let Some(Modal::ContextUsage(modal)) = &mut self.modal {
            let next = (modal.scroll as isize + delta).max(0);
            modal.scroll = next.min(u16::MAX as isize) as u16;
        }
    }

    pub fn context_usage_scroll_home(&mut self) {
        if let Some(Modal::ContextUsage(modal)) = &mut self.modal {
            modal.scroll = 0;
        }
    }

    pub fn context_usage_scroll_end(&mut self) {
        if let Some(Modal::ContextUsage(modal)) = &mut self.modal {
            modal.scroll = u16::MAX;
        }
    }

    pub fn open_usage_modal(&mut self) -> Vec<Action> {
        if matches!(self.modal, Some(Modal::Usage(_))) {
            return Vec::new();
        }
        let supports_list = self.supports_usage_list();
        let supports_ledger = supports_list && self.supports_usage_ledger();
        let modal = UsageModal {
            supports_list,
            supports_ledger,
            ledger_loading: supports_ledger,
            ..Default::default()
        };
        self.modal = Some(Modal::Usage(modal));
        self.sync_usage_selection();
        let mut actions = Vec::new();
        if supports_list {
            if let Some(action) = self.request_usage_list(false) {
                actions.push(action);
            }
            if supports_ledger {
                actions.extend(self.request_usage_ledger_action());
            }
        }
        actions
    }

    pub fn refresh_usage_modal(&mut self) -> Vec<Action> {
        let (supported, ledger_available) = match &self.modal {
            Some(Modal::Usage(modal)) => (
                modal.supports_list,
                modal.supports_ledger && modal.ledger_inflight.is_none(),
            ),
            _ => return Vec::new(),
        };
        if !supported {
            return Vec::new();
        }
        let mut actions = Vec::new();
        if let Some(action) = self.request_usage_list(true) {
            actions.push(action);
        }
        if ledger_available {
            actions.extend(self.request_usage_ledger_action());
        }
        actions
    }

    /// Single shared path for requesting the provider quota list. Concurrent
    /// callers (badge poll, modal open, modal refresh) share one in-flight request.
    pub fn request_usage_list(&mut self, force: bool) -> Option<Action> {
        if !self.connection.is_connected() || !self.supports_usage_list() {
            return None;
        }
        if self.usage.list_inflight && !force {
            return None;
        }
        self.usage.list_inflight = true;
        self.usage.last_request_tick = Some(self.animation_tick);
        self.usage.list_error = None;
        if self.usage.list.is_some() {
            self.usage.list_refreshing = true;
        } else {
            self.usage.list_loading = true;
        }
        let params = if force {
            json!({ "forceRefresh": true })
        } else {
            json!({})
        };
        Some(self.issue_local_rpc(
            usage::USAGE_LIST_METHOD,
            params,
            RequestKind::Generic,
        ))
    }

    /// Periodic refresh on the UI tick, matching ait's 60s usage stale window.
    pub fn poll_usage(&mut self) -> Vec<Action> {
        const REFRESH_TICKS: u64 = 500;
        if !self.connection.is_connected()
            || !self.supports_usage_list()
            || self.usage.list_inflight
        {
            return Vec::new();
        }
        if self
            .usage
            .last_request_tick
            .is_some_and(|tick| self.animation_tick.saturating_sub(tick) < REFRESH_TICKS)
        {
            return Vec::new();
        }
        self.request_usage_list(false).into_iter().collect()
    }

    pub fn set_usage_range(&mut self, range: UsageRange) -> Vec<Action> {
        let should_request = match &mut self.modal {
            Some(Modal::Usage(modal)) => {
                if modal.range == range {
                    return Vec::new();
                }
                modal.range = range;
                modal.ledger = None;
                modal.ledger_error = None;
                modal.scroll = 0;
                if !modal.supports_ledger {
                    return Vec::new();
                }
                if modal.ledger_inflight.is_some() {
                    modal.ledger_loading = true;
                    return Vec::new();
                }
                modal.ledger_loading = true;
                true
            }
            _ => return Vec::new(),
        };
        if should_request {
            self.request_usage_ledger_action().into_iter().collect()
        } else {
            Vec::new()
        }
    }

    pub fn cycle_usage_range(&mut self, forward: bool) -> Vec<Action> {
        let Some(Modal::Usage(modal)) = &self.modal else {
            return Vec::new();
        };
        let range = if forward {
            modal.range.next()
        } else {
            modal.range.previous()
        };
        self.set_usage_range(range)
    }

    pub fn toggle_usage_display(&mut self) {
        if !matches!(self.modal, Some(Modal::Usage(_))) {
            return;
        }
        let next = self.usage.display_as.toggled();
        let value = match next {
            UsageDisplayAs::Used => "used",
            UsageDisplayAs::Remaining => "remaining",
        };
        self.update_user_settings(|settings| {
            settings.usage.display_as = value.to_owned();
        });
    }

    pub fn usage_items(&self) -> Vec<UsagePin> {
        self.usage
            .list
            .as_ref()
            .map(usage::usage_items)
            .unwrap_or_default()
    }

    pub(crate) fn sync_usage_selection(&mut self) {
        let items = self.usage_items();
        if self
            .usage
            .selected_window
            .as_ref()
            .is_some_and(|selected| items.contains(selected))
        {
            return;
        }
        self.usage.selected_window = items.first().cloned();
    }

    pub fn move_usage_selection(&mut self, delta: isize) {
        if !matches!(self.modal, Some(Modal::Usage(_))) {
            return;
        }
        let items = self.usage_items();
        if items.is_empty() {
            self.usage.selected_window = None;
            return;
        }
        let current = self
            .usage
            .selected_window
            .as_ref()
            .and_then(|selected| items.iter().position(|item| item == selected));
        let next = match current {
            Some(index) => (index as isize + delta).clamp(0, items.len() as isize - 1) as usize,
            None if delta >= 0 => 0,
            None => items.len() - 1,
        };
        self.usage.selected_window = Some(items[next].clone());
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.follow_selection = true;
        }
    }

    pub fn toggle_usage_pin(&mut self) {
        if !matches!(self.modal, Some(Modal::Usage(_))) {
            return;
        }
        self.sync_usage_selection();
        let Some(selected) = self.usage.selected_window.clone() else {
            return;
        };
        let Some(list) = self.usage.list.as_ref() else {
            return;
        };
        let mut pins =
            usage::effective_usage_pins(list, self.usage.pins.as_deref(), self.usage.display_as);
        if let Some(index) = pins.iter().position(|pin| pin == &selected) {
            pins.remove(index);
        } else {
            pins.push(selected);
        }
        let new_pins = Some(pins);
        self.update_user_settings(|settings| {
            settings.usage.pins = new_pins.clone();
        });
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.follow_selection = true;
        }
    }

    pub fn scroll_usage(&mut self, delta: isize) {
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.follow_selection = false;
            let mut scroll = ScrollState::new(modal.scroll);
            scroll.scroll_by(delta);
            modal.scroll = scroll.get();
        }
    }

    pub fn usage_scroll_home(&mut self) {
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.follow_selection = false;
            let mut scroll = ScrollState::new(modal.scroll);
            scroll.home();
            modal.scroll = scroll.get();
        }
    }

    pub fn usage_scroll_end(&mut self) {
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.follow_selection = false;
            let mut scroll = ScrollState::new(modal.scroll);
            scroll.end();
            modal.scroll = scroll.get();
        }
    }

    /// Scroll the Help modal content by `delta` lines (clamped again on render).
    pub fn scroll_help(&mut self, delta: isize) {
        let mut scroll = ScrollState::new(self.help_scroll);
        scroll.scroll_by(delta);
        self.help_scroll = scroll.get();
    }

    /// Scroll the Online Service modal body by `delta` lines.
    pub fn scroll_online(&mut self, delta: isize) {
        if let Some(Modal::Online(modal)) = &mut self.modal {
            let mut scroll = ScrollState::new(modal.scroll);
            scroll.scroll_by(delta);
            modal.scroll = scroll.get();
        }
    }

    /// Scroll the Question modal body by `delta` lines.
    pub fn scroll_question(&mut self, delta: isize) {
        if let Some(Modal::Question(modal)) = &mut self.modal {
            modal.scroll = page_scroll_offset(modal.scroll, delta);
        }
    }

    pub(crate) fn request_usage_ledger_action(&mut self) -> Option<Action> {
        let range = match &mut self.modal {
            Some(Modal::Usage(modal)) if modal.supports_ledger => modal.range,
            _ => return None,
        };
        let now = chrono::Utc::now().timestamp_millis();
        let from = now - range.duration_ms();
        if let Some(Modal::Usage(modal)) = &mut self.modal {
            modal.ledger_loading = true;
            modal.ledger_error = None;
            modal.ledger_inflight = Some(range);
            modal.ledger_from = Some(from);
        }
        let params = usage::ledger_params(range, now);
        Some(self.issue_local_rpc(
            usage::USAGE_LEDGER_METHOD,
            params,
            RequestKind::Generic,
        ))
    }

}

impl AppState {
    pub fn open_online_modal(&mut self) {
        if let Some(Modal::Online(modal)) = &mut self.modal {
            modal.error = None;
            return;
        }
        self.modal = Some(Modal::Online(self.online_modal_from_saved()));
    }

    pub(crate) fn online_modal_from_saved(&self) -> OnlineModal {
        let saved = &self.online_saved;
        let mut modal = OnlineModal {
            manual: crate::online::prefer_manual_login(),
            ..Default::default()
        };
        match saved.mode.as_str() {
            "cn" => modal.choice = 1,
            "global" => modal.choice = 2,
            "custom" => {
                if let Some(center) = saved
                    .center
                    .as_deref()
                    .filter(|center| !center.trim().is_empty())
                {
                    modal.choice = 3;
                    modal.custom_url.set_text(center);
                }
            }
            _ => {}
        }
        modal
    }

    pub fn apply_online_snapshot(&mut self, snapshot: OnlineSnapshot) {
        if matches!(snapshot.phase, OnlinePhase::SignedOut) {
            self.online_active = false;
            self.online = OnlineSnapshot::default();
        } else {
            self.online_active = true;
            self.online = snapshot;
        }
        self.sync_online_hosts();
    }

    /// Rebuild the remote-host registry from the latest online snapshot:
    /// local daemon first, then every online sibling host except our own.
    pub(crate) fn sync_online_hosts(&mut self) {
        let local_label = self
            .hosts
            .iter()
            .find(|host| host.id == LOCAL_HOST_ID)
            .map(|host| host.label.clone())
            .unwrap_or_else(|| "Local".to_owned());
        let mut hosts = vec![HostInfo {
            id: LOCAL_HOST_ID.to_owned(),
            label: local_label,
            server_id: self.local_server_id.clone(),
            version: None,
        }];
        if self.online_active {
            for host in &self.online.hosts {
                if !host.online() {
                    continue;
                }
                let Some(node_id) = host.node_id.as_deref().filter(|id| !id.is_empty()) else {
                    continue;
                };
                if self.online.own_node.as_deref() == Some(node_id) {
                    continue;
                }
                // The local daemon also appears in the online list under its
                // own node; its server_id matches the direct connection.
                if !self.local_server_id.is_empty()
                    && host.server_id.as_deref() == Some(self.local_server_id.as_str())
                {
                    continue;
                }
                if hosts.iter().any(|known| known.id == node_id) {
                    continue;
                }
                hosts.push(HostInfo {
                    id: node_id.to_owned(),
                    label: host.label(),
                    server_id: host.server_id.clone().unwrap_or_default(),
                    version: None,
                });
            }
        }
        self.hosts = hosts;
        self.bump_directory_rev();
    }

    pub fn host_label(&self, host_id: &str) -> String {
        let effective = effective_host_id(host_id);
        self.hosts
            .iter()
            .find(|host| host.id == effective)
            .map(|host| host.label.clone())
            .unwrap_or_else(|| effective.to_owned())
    }

    /// True when `host_id` is the local daemon reached through the Hub
    /// (same server_id as the direct connection): its records duplicate
    /// the local ones and must never enter the merged lists.
    pub fn is_local_duplicate_host(&self, host_id: &str) -> bool {
        host_id != LOCAL_HOST_ID
            && !self.local_server_id.is_empty()
            && self.hosts.iter().any(|host| {
                host.id == host_id
                    && !host.server_id.is_empty()
                    && host.server_id == self.local_server_id
            })
    }

    /// Drop every workspace/agent record belonging to `host_id`, clearing
    /// dangling selections. Used on remote disconnect and task teardown.
    pub fn remove_host_records(&mut self, host_id: &str) {
        let removed_agents: Vec<String> = self
            .agents
            .iter()
            .filter(|agent| effective_host_id(&agent.host_id) == host_id)
            .map(|agent| agent.id.clone())
            .collect();
        let removed_workspaces: Vec<String> = self
            .workspaces
            .iter()
            .filter(|workspace| effective_host_id(&workspace.host_id) == host_id)
            .map(|workspace| workspace.id.clone())
            .collect();
        self.workspaces
            .retain(|workspace| effective_host_id(&workspace.host_id) != host_id);
        self.agents
            .retain(|agent| effective_host_id(&agent.host_id) != host_id);
        for agent_id in &removed_agents {
            self.pending_thinking.remove(agent_id);
            self.open_subagent_tabs.remove(agent_id);
            self.discard_agent_draft(agent_id);
        }
        let removed_bot_tabs: Vec<String> = self
            .bot_tabs
            .iter()
            .filter(|(workspace_id, modal)| {
                modal.host_id == host_id || removed_workspaces.contains(workspace_id)
            })
            .map(|(workspace_id, _)| workspace_id.clone())
            .collect();
        for workspace_id in &removed_bot_tabs {
            if let Some(modal) = self.bot_tabs.get(workspace_id)
                && let Some(session_id) = modal
                    .conversation
                    .as_ref()
                    .and_then(|conversation| conversation.session_agent_id.as_deref())
            {
                self.open_subagent_tabs.remove(session_id);
            }
            self.discard_agent_draft(&bot_tab_id(workspace_id));
        }
        self.bot_tabs.retain(|workspace_id, modal| {
            modal.host_id != host_id && !removed_workspaces.contains(workspace_id)
        });
        self.remove_file_tabs_for_host(host_id);
        self.sync_synthetic_agents();
        self.clear_schedule_host_state(host_id);
        self.prune_history_host(host_id);
        self.clear_bot_catalog_cache_for_host(host_id);
        self.bump_directory_rev();
        if self
            .selected_agent
            .as_deref()
            .is_some_and(|id| self.agent_by_id(id).is_none())
        {
            self.selected_agent = None;
        }
        if self
            .selected_workspace
            .as_deref()
            .is_some_and(|id| !self.workspaces.iter().any(|w| w.id == id))
        {
            self.selected_workspace = None;
        }
    }

    /// Host that owns a workspace (local when unknown or untagged).
    pub fn host_for_workspace(&self, workspace_id: &str) -> String {
        self.workspaces
            .iter()
            .find(|workspace| workspace.id == workspace_id)
            .map(|workspace| effective_host_id(&workspace.host_id).to_owned())
            .unwrap_or_else(|| LOCAL_HOST_ID.to_owned())
    }

    /// Host that owns an agent (local when unknown or untagged).
    pub fn host_for_agent(&self, agent_id: &str) -> String {
        self.agent_by_id(agent_id)
            .map(|agent| effective_host_id(&agent.host_id).to_owned())
            .unwrap_or_else(|| LOCAL_HOST_ID.to_owned())
    }

    pub(crate) fn begin_online_login(&mut self, entry: OnlineEntry, manual: bool) -> Vec<Action> {
        let center = match &entry {
            OnlineEntry::Cn => crate::online::DEFAULT_CENTER.to_owned(),
            OnlineEntry::Global => crate::online::GLOBAL_CENTER.to_owned(),
            OnlineEntry::Custom(url) => url.clone(),
            OnlineEntry::Auto => String::new(),
        };
        self.online_active = true;
        self.online = OnlineSnapshot {
            center,
            phase: OnlinePhase::SigningIn,
            manual_callback: manual,
            ..Default::default()
        };
        if let Some(Modal::Online(modal)) = &mut self.modal {
            modal.error = None;
            modal.editing_custom = false;
            modal.callback_url = Composer::default();
        }
        self.status_message = "Opening browser for online service sign-in…".to_owned();
        vec![Action::OnlineLogin { entry, manual }]
    }

    pub fn online_toggle_manual(&mut self) {
        if self.online_active {
            return;
        }
        if let Some(Modal::Online(modal)) = &mut self.modal
            && !modal.editing_custom
        {
            modal.manual = !modal.manual;
        }
    }

    pub fn submit_online_callback(&mut self) -> Vec<Action> {
        let Some(Modal::Online(modal)) = self.modal.clone() else {
            return Vec::new();
        };
        if !self.online_active || !self.online.awaiting_callback {
            return Vec::new();
        }
        let url = modal.callback_url.text().trim().to_owned();
        if url.is_empty() {
            if let Some(Modal::Online(modal)) = &mut self.modal {
                modal.error = Some("Paste the redirected browser URL.".to_owned());
            }
            return Vec::new();
        }
        if let Some(Modal::Online(modal)) = &mut self.modal {
            modal.callback_url = Composer::default();
            modal.error = None;
        }
        self.online.callback_error = None;
        self.status_message = "Submitting sign-in callback…".to_owned();
        vec![Action::OnlineCallback { url }]
    }

    pub fn copy_online_url(&mut self) -> Vec<Action> {
        let Some(url) = self.online.browser_url.clone() else {
            return Vec::new();
        };
        self.status_message = "Login URL copied to clipboard".to_owned();
        vec![Action::CopyText { text: url }]
    }

    pub fn copy_agent_id(&mut self, agent_id: &str) -> Vec<Action> {
        let agent_id = agent_id.trim();
        if agent_id.is_empty() {
            return Vec::new();
        }
        self.status_message = format!("Agent ID 已复制到剪贴板: {agent_id}");
        vec![Action::CopyText {
            text: agent_id.to_owned(),
        }]
    }

    pub fn copy_current_agent_id(&mut self) -> Vec<Action> {
        if self.is_bot_tab_active() {
            let session_id = self.active_bot().and_then(|modal| {
                if Self::bot_session_started(modal) {
                    modal
                        .conversation
                        .as_ref()
                        .and_then(|conversation| conversation.session_agent_id.clone())
                } else {
                    None
                }
            });
            let Some(session_id) = session_id else {
                self.status_message = "Bot 会话尚未启动，暂无可复制的 Agent ID".to_owned();
                return Vec::new();
            };
            self.status_message = format!("Bot 会话 ID 已复制到剪贴板: {session_id}");
            return vec![Action::CopyText { text: session_id }];
        }
        let Some(agent_id) = self.current_agent().map(|agent| agent.id.clone()) else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if is_pending_agent_tab_id(&agent_id) {
            self.status_message = "Agent 正在启动中，暂无可复制的 Agent ID".to_owned();
            return Vec::new();
        }
        self.copy_agent_id(&agent_id)
    }

    pub fn confirm_online_modal(&mut self) -> Vec<Action> {
        let Some(Modal::Online(modal)) = self.modal.clone() else {
            return Vec::new();
        };
        if self.online_active {
            return Vec::new();
        }
        if modal.editing_custom {
            let raw = modal.custom_url.text().trim().to_owned();
            if raw.is_empty() {
                if let Some(Modal::Online(modal)) = &mut self.modal {
                    modal.error = Some("Enter your service URL.".to_owned());
                }
                return Vec::new();
            }
            let center = match normalize_center(&raw) {
                Ok(center) => center,
                Err(message) => {
                    if let Some(Modal::Online(modal)) = &mut self.modal {
                        modal.error = Some(message);
                    }
                    return Vec::new();
                }
            };
            self.online_saved = crate::online::SavedEntry {
                mode: "custom".to_owned(),
                center: Some(center.clone()),
            };
            return self.begin_online_login(OnlineEntry::Custom(center), modal.manual);
        }
        let entry = match modal.choice {
            0 => OnlineEntry::Auto,
            1 => OnlineEntry::Cn,
            2 => OnlineEntry::Global,
            _ => {
                let raw = modal.custom_url.text().trim().to_owned();
                if raw.is_empty() {
                    if let Some(Modal::Online(modal)) = &mut self.modal {
                        modal.editing_custom = true;
                        modal.error = None;
                    }
                    return Vec::new();
                }
                let center = match normalize_center(&raw) {
                    Ok(center) => center,
                    Err(message) => {
                        if let Some(Modal::Online(modal)) = &mut self.modal {
                            modal.error = Some(message);
                        }
                        return Vec::new();
                    }
                };
                self.online_saved = crate::online::SavedEntry {
                    mode: "custom".to_owned(),
                    center: Some(center.clone()),
                };
                return self.begin_online_login(OnlineEntry::Custom(center), modal.manual);
            }
        };
        let (mode, center) = match &entry {
            OnlineEntry::Auto => ("auto", None),
            OnlineEntry::Cn => ("cn", None),
            OnlineEntry::Global => ("global", None),
            OnlineEntry::Custom(center) => ("custom", Some(center.clone())),
        };
        self.online_saved = crate::online::SavedEntry {
            mode: mode.to_owned(),
            center,
        };
        self.begin_online_login(entry, modal.manual)
    }

    pub fn edit_online_custom(&mut self) {
        if self.online_active {
            return;
        }
        if let Some(Modal::Online(modal)) = &mut self.modal {
            modal.choice = 3;
            modal.editing_custom = true;
            modal.error = None;
        }
    }

    pub fn online_back_or_close(&mut self) {
        if let Some(Modal::Online(modal)) = &mut self.modal
            && modal.editing_custom
        {
            modal.editing_custom = false;
            modal.error = None;
            return;
        }
        self.modal = None;
    }

    pub fn online_logout(&mut self) -> Vec<Action> {
        if !self.online_active {
            return Vec::new();
        }
        self.online_active = false;
        self.online = OnlineSnapshot::default();
        if matches!(self.modal, Some(Modal::Online(_))) {
            self.modal = Some(Modal::Online(self.online_modal_from_saved()));
        }
        self.status_message = "Signing out of online service…".to_owned();
        vec![Action::OnlineLogout]
    }

    pub fn move_online_choice(&mut self, delta: isize) {
        if self.online_active {
            return;
        }
        if let Some(Modal::Online(modal)) = &mut self.modal
            && !modal.editing_custom
        {
            modal.choice = (modal.choice as isize + delta).rem_euclid(4) as usize;
            modal.error = None;
        }
    }

}

