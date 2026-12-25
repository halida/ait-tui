use super::*;

/// Synthetic tab id prefix for a New Agent create request that has been
/// submitted but has not received its real `agentId` yet.
pub const PENDING_AGENT_TAB_PREFIX: &str = "pending-agent:";

pub fn is_pending_agent_tab_id(tab_id: &str) -> bool {
    tab_id.starts_with(PENDING_AGENT_TAB_PREFIX)
}

/// Client-side placeholder for an in-flight `agent.create.request`. It owns a
/// synthetic tab until the daemon responds with the created Agent snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingNewAgent {
    pub tab_id: String,
    pub host_id: String,
    pub workspace_id: Option<String>,
    pub provider: String,
    pub model: Option<String>,
    pub cwd: String,
}

impl PendingNewAgent {
    pub fn snapshot(&self) -> AgentSnapshot {
        let title = if self.provider.trim().is_empty() {
            "启动中…".to_owned()
        } else {
            format!("启动中·{}", self.provider.trim())
        };
        AgentSnapshot {
            id: self.tab_id.clone(),
            provider: self.provider.clone(),
            cwd: self.cwd.clone(),
            workspace_id: self.workspace_id.clone(),
            model: self.model.clone(),
            status: "initializing".to_owned(),
            title: Some(title),
            host_id: self.host_id.clone(),
            ..Default::default()
        }
    }
}

impl AppState {
    pub(crate) fn add_pending_new_agent(&mut self, pending: PendingNewAgent) -> String {
        let tab_id = pending.tab_id.clone();
        self.pending_new_agents.insert(tab_id.clone(), pending);
        self.sync_synthetic_agents();
        self.bump_directory_rev();
        tab_id
    }

    /// Remove a placeholder tab and all per-tab state. When it was the active
    /// tab and `reselect` is true, fall back to a neighboring tab.
    pub(crate) fn remove_pending_agent_tab(
        &mut self,
        tab_id: &str,
        reselect: bool,
    ) -> Vec<Action> {
        let pending = self.pending_new_agents.remove(tab_id);
        self.pending_new_agent_fallback.retain(|id| id != tab_id);
        let was_selected = self.selected_agent.as_deref() == Some(tab_id);
        let snapshot = pending.as_ref().map(PendingNewAgent::snapshot);
        let ws_id = pending
            .as_ref()
            .and_then(|p| p.workspace_id.clone())
            .filter(|ws_id| self.workspaces.iter().any(|w| w.id == *ws_id))
            .or_else(|| {
                snapshot
                    .as_ref()
                    .map(|agent| self.agent_workspace_id(agent))
            })
            .or_else(|| self.selected_workspace.clone());
        let closed_idx = ws_id.as_deref().and_then(|ws| {
            self.tab_agents_in_workspace(ws)
                .into_iter()
                .position(|agent| agent.id == tab_id)
        });
        let remaining: Vec<String> = ws_id
            .as_deref()
            .map(|ws| {
                self.tab_agents_in_workspace(ws)
                    .into_iter()
                    .map(|agent| agent.id)
                    .filter(|id| id != tab_id)
                    .collect()
            })
            .unwrap_or_default();

        if was_selected {
            self.discard_agent_draft(tab_id);
        } else {
            self.agent_drafts.remove(tab_id);
        }
        self.timelines.remove(tab_id);
        self.timeline_views.remove(tab_id);
        self.open_subagent_tabs.remove(tab_id);
        self.workspace_active_agent
            .retain(|_, active| active != tab_id);
        for ids in self.workspace_tab_order.values_mut() {
            ids.retain(|id| id != tab_id);
        }
        self.sync_synthetic_agents();
        self.bump_directory_rev();

        let mut actions = Vec::new();
        if was_selected && reselect {
            let next = closed_idx
                .and_then(|idx| {
                    remaining
                        .get(idx)
                        .or_else(|| idx.checked_sub(1).and_then(|prev| remaining.get(prev)))
                })
                .or_else(|| remaining.first())
                .cloned();
            actions = match next {
                Some(next_id) => self.select_agent(next_id),
                None => self.clear_selected_agent(),
            };
        }
        actions
    }

    /// Bind a successful `agent.create.request` response to the placeholder
    /// tab. If the user switched away, tabs update in place without stealing
    /// focus; if the user closed the placeholder, the created Agent is still
    /// stored without reopening/selecting a tab.
    pub(crate) fn handle_new_agent_create_result(
        &mut self,
        host_id: &str,
        result: &Value,
        tab_id: &str,
    ) -> Vec<Action> {
        if let Some(error) = result
            .get("error")
            .and_then(Value::as_str)
            .filter(|error| !error.trim().is_empty())
        {
            let actions = self.remove_pending_agent_tab(tab_id, true);
            self.pending_cached_model_checks.retain(|c| c.tab_id != tab_id);
            self.status_message = format!("Create agent failed: {error}");
            return actions;
        }
        let pending = self.pending_new_agents.get(tab_id).cloned();
        let mut snapshot = result.get("agent").and_then(AgentSnapshot::from_value);
        let agent_id = snapshot
            .as_ref()
            .map(|agent| agent.id.clone())
            .or_else(|| {
                result
                    .get("agentId")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            });
        let Some(agent_id) = agent_id else {
            let actions = self.remove_pending_agent_tab(tab_id, true);
            self.pending_cached_model_checks.retain(|c| c.tab_id != tab_id);
            self.status_message = "Create agent failed: missing agent id".to_owned();
            return actions;
        };

        let host_id = effective_host_id(host_id).to_owned();
        let was_selected = self.selected_agent.as_deref() == Some(tab_id);
        let mut agent = match snapshot.take() {
            Some(mut agent) => {
                if agent.id.trim().is_empty() {
                    agent.id = agent_id.clone();
                }
                if agent.host_id.trim().is_empty() {
                    agent.host_id = host_id;
                }
                if agent.workspace_id.is_none() {
                    agent.workspace_id = pending.as_ref().and_then(|p| p.workspace_id.clone());
                }
                if agent.provider.trim().is_empty()
                    && let Some(pending) = pending.as_ref()
                {
                    agent.provider = pending.provider.clone();
                }
                if agent.model.is_none() {
                    agent.model = pending.as_ref().and_then(|p| p.model.clone());
                }
                if agent.cwd.trim().is_empty()
                    && let Some(pending) = pending.as_ref()
                {
                    agent.cwd = pending.cwd.clone();
                }
                agent
            }
            None => {
                let mut agent = pending
                    .as_ref()
                    .map(PendingNewAgent::snapshot)
                    .unwrap_or_default();
                agent.id = agent_id.clone();
                agent.host_id = host_id;
                agent.title = None;
                agent
            }
        };
        if agent.id != agent_id {
            agent.id = agent_id.clone();
        }
        self.upsert_agent(agent);

        // Clean placeholder-only state and remap per-tab references.
        self.pending_new_agents.remove(tab_id);
        self.open_subagent_tabs.remove(tab_id);
        self.timelines.remove(tab_id);
        if pending.is_some() {
            for active in self.workspace_active_agent.values_mut() {
                if active == tab_id {
                    *active = agent_id.clone();
                }
            }
            if was_selected {
                let ws_id = self
                    .selected_workspace
                    .clone()
                    .unwrap_or_else(|| OTHER_WORKSPACE_ID.to_owned());
                self.workspace_active_agent.insert(ws_id, agent_id.clone());
            }
        } else {
            self.workspace_active_agent
                .retain(|_, active| active != tab_id);
        }
        for ids in self.workspace_tab_order.values_mut() {
            for id in ids.iter_mut() {
                if id == tab_id {
                    *id = agent_id.clone();
                }
            }
        }
        if let Some(draft) = self.agent_drafts.remove(tab_id) {
            self.agent_drafts.insert(agent_id.clone(), draft);
        }

        let mut actions = Vec::new();
        if was_selected {
            self.selected_agent = Some(agent_id.clone());
            if let Some(view) = self.timeline_views.remove(tab_id) {
                self.timeline_views.insert(agent_id.clone(), view);
            }
            if !is_file_tab_id(&agent_id) && !is_bot_tab_id(&agent_id) {
                actions.push(self.fetch_timeline_action(agent_id.clone()));
                actions.push(self.subscribe_timeline_action(agent_id.clone()));
            }
        } else {
            self.timeline_views.remove(tab_id);
        }
        self.sync_synthetic_agents();
        self.bump_directory_rev();
        self.status_message = format!("Created agent {}", short_id(&agent_id));
        actions
    }
}
