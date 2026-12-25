use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarGroupMode {
    #[default]
    Status,
    Project,
    Host,
}

impl SidebarGroupMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Status => Self::Project,
            Self::Project => Self::Host,
            Self::Host => Self::Status,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Status => "Status",
            Self::Project => "Project",
            Self::Host => "Host",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusBucket {
    NeedsInput,
    Failed,
    Attention,
    Running,
    Done,
}

impl StatusBucket {
    pub const ORDER: [Self; 5] = [
        Self::NeedsInput,
        Self::Failed,
        Self::Running,
        Self::Attention,
        Self::Done,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::NeedsInput => "status:needs_input",
            Self::Failed => "status:failed",
            Self::Attention => "status:attention",
            Self::Running => "status:running",
            Self::Done => "status:done",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsInput => "Needs input",
            Self::Failed => "Failed",
            Self::Attention => "Ready to review",
            Self::Running => "Working",
            Self::Done => "Done",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SidebarWorkspaceItem {
    pub workspace_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    /// Host name shown dim at the end of the row (empty in Host grouping,
    /// where the group header already names the host).
    pub host_label: String,
    pub bucket: StatusBucket,
    pub agent_count: usize,
    pub pending_count: usize,
}

#[derive(Debug, Clone)]
pub struct SidebarGroup {
    pub key: String,
    pub label: String,
    pub bucket: Option<StatusBucket>,
    pub pinned: bool,
    pub collapsed: bool,
    pub items: Vec<SidebarWorkspaceItem>,
}

/// Mutually-exclusive left sidebar panel. At most one of TaskBoard / History
/// / Schedules / BotDirectory can be active; everything else falls back to
/// the Workspaces list.
#[derive(Debug, Clone, Default)]
pub enum SidebarPanel {
    #[default]
    Workspaces,
    TaskBoard(Box<TaskBoardModal>),
    History(Box<HistoryModal>),
    Schedules(Box<SchedulesModal>),
    BotDirectory(BotDirectoryState),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarPanelKind {
    Workspaces,
    TaskBoard,
    History,
    Schedules,
    BotDirectory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SidebarGroupsCacheKey {
    directory_rev: u64,
    collapsed_groups_rev: u64,
    mode: u8,
    fingerprint: u64,
}

pub(crate) struct SidebarGroupsCache {
    key: SidebarGroupsCacheKey,
    groups: Vec<SidebarGroup>,
    #[cfg(test)]
    builds: u64,
}

impl AppState {
    pub fn bump_directory_rev(&mut self) {
        self.directory_rev = self.directory_rev.wrapping_add(1);
        self.sidebar_groups_cache.replace(None);
    }

    pub fn toggle_sidebar_group_mode(&mut self) {
        let next = self.sidebar_group_mode.toggle();
        let mode = match next {
            SidebarGroupMode::Status => "status",
            SidebarGroupMode::Project => "project",
            SidebarGroupMode::Host => "host",
        };
        self.update_user_settings(|settings| {
            settings.general.sidebar_group_mode = mode.to_owned();
        });
        self.status_message = format!("Sidebar grouped by {}", self.sidebar_group_mode.label());
    }

    pub fn toggle_sidebar_group(&mut self, key: &str) {
        if !self.collapsed_groups.remove(key) {
            self.collapsed_groups.insert(key.to_owned());
        }
        self.collapsed_groups_rev = self.collapsed_groups_rev.wrapping_add(1);
    }

    pub(crate) fn agent_workspace_id(&self, agent: &AgentSnapshot) -> String {
        if let Some(workspace_id) = agent.workspace_id.as_deref()
            && self.workspaces.iter().any(|w| w.id == workspace_id)
        {
            return workspace_id.to_owned();
        }
        if !agent.cwd.is_empty()
            && let Some(workspace) = self
                .workspaces
                .iter()
                .find(|w| w.workspace_directory == agent.cwd)
        {
            return workspace.id.clone();
        }
        OTHER_WORKSPACE_ID.to_owned()
    }

    pub fn agents_in_workspace(&self, workspace_id: &str) -> Vec<&AgentSnapshot> {
        let mut list: Vec<&AgentSnapshot> = self
            .agents
            .iter()
            .filter(|agent| self.agent_workspace_id(agent) == workspace_id)
            .collect();
        let order = self.workspace_tab_order.get(workspace_id);
        let rank =
            |agent: &AgentSnapshot| order.and_then(|ids| ids.iter().position(|id| id == &agent.id));
        list.sort_by(|a, b| {
            // 用户手动调整过顺序的 Tab 保持显式顺序；未记录的 Agent 按原规则排在后面。
            match (rank(a), rank(b)) {
                (Some(left), Some(right)) => return left.cmp(&right),
                (Some(_), None) => return std::cmp::Ordering::Less,
                (None, Some(_)) => return std::cmp::Ordering::Greater,
                (None, None) => {}
            }
            let a_closed = a.status == "closed";
            let b_closed = b.status == "closed";
            a_closed
                .cmp(&b_closed)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    #[allow(dead_code)]
    pub fn current_workspace_agents(&self) -> Vec<&AgentSnapshot> {
        let Some(ws_id) = self.selected_workspace.as_deref() else {
            return Vec::new();
        };
        self.agents_in_workspace(ws_id)
    }

    /// Whether `agent` is a workspace root that opens a tab by default.
    /// Only agents without a parent and not dispatched by a Workspace Bot
    /// (`ait.bot.*` labels) are roots; every subagent (same workspace,
    /// cross-workspace, orphaned, or spawned by a hidden Bot session) and every
    /// Bot-dispatched task stays out of the tab bar until the user explicitly
    /// opens it.
    pub fn is_workspace_root_agent(&self, agent: &AgentSnapshot) -> bool {
        agent.parent_agent_id.is_none() && !agent.is_bot_dispatched()
    }

    pub(crate) fn bot_agent_owner_workspace(&self, agent: &AgentSnapshot) -> String {
        if let Some(scope) = agent.bot_scope.as_deref()
            && !scope.trim().is_empty()
        {
            return scope.to_owned();
        }
        self.agent_workspace_id(agent)
    }

    /// Whether `agent` occupies a workspace tab: root agents, explicitly
    /// opened subagents, and the synthetic Workspace Bot tab.
    pub fn is_visible_tab_agent(&self, agent: &AgentSnapshot) -> bool {
        is_bot_tab_id(&agent.id)
            || is_file_tab_id(&agent.id)
            || self.is_workspace_root_agent(agent)
            || self.open_subagent_tabs.contains(&agent.id)
    }

    /// Agent id whose children the active view presents as subagents.
    /// Every tab (normal Agent or Workspace Bot) uses the same selected tab id.
    pub fn subagent_parent_id(&self) -> Option<String> {
        self.selected_agent.clone()
    }

    /// Whether `id` is the hidden session agent of any open Workspace Bot.
    /// The daemon excludes these internal Agents from `agent.list.request`, so
    /// they never exist in `self.agents`; other endpoints still address them by
    /// full id (ADR-221).
    pub fn is_bot_session_agent(&self, id: &str) -> bool {
        self.bot_tabs.values().any(|modal| {
            modal
                .conversation
                .as_ref()
                .and_then(|conversation| conversation.session_agent_id.as_deref())
                == Some(id)
        })
    }

    /// A Bot turn creates the hidden session only when it starts running, and
    /// reset rotates it. Mirror `ait`, which exposes the session row only after
    /// a started (non-queued) turn of the current conversation generation.
    pub(crate) fn bot_session_started(modal: &BotModal) -> bool {
        let Some(conversation) = modal.conversation.as_ref() else {
            return false;
        };
        if conversation.session_agent_id.is_none() {
            return false;
        }
        modal
            .turns
            .iter()
            .any(|turn| turn.generation == conversation.generation && turn.status != "queued")
    }

    /// Data adapter: synthesize the AgentSnapshot behind a Workspace Bot tab
    /// so the common tab, composer, subagent and input paths can treat it as
    /// an ordinary Agent tab.
    pub(crate) fn bot_tab_snapshot(&self, modal: &BotModal) -> AgentSnapshot {
        let execution = modal.bot.as_ref().map(|bot| &bot.execution);
        let running = modal.turns.iter().any(|turn| turn.is_pending());
        let status = if modal.loading && !modal.loaded {
            "initializing"
        } else if running {
            "running"
        } else if modal.error.is_some() && modal.bot.is_none() {
            "error"
        } else {
            "idle"
        };
        let provider = execution
            .map(|execution| execution.provider.clone())
            .filter(|provider| !provider.trim().is_empty())
            .unwrap_or_else(|| "bot".to_owned());
        let cwd = self
            .workspaces
            .iter()
            .find(|workspace| workspace.id == modal.workspace_id)
            .map(|workspace| workspace.workspace_directory.clone())
            .unwrap_or_default();
        let updated_at = modal
            .turns
            .iter()
            .filter_map(|turn| (!turn.created_at.is_empty()).then_some(turn.created_at.clone()))
            .max();
        let session_agent_id = modal
            .conversation
            .as_ref()
            .and_then(|conversation| conversation.session_agent_id.clone());
        let mut pending_permissions: Vec<PendingPermission> = Vec::new();
        let active_turn_pending = modal
            .turns
            .iter()
            .filter(|turn| turn.is_pending())
            .flat_map(|turn| turn.pending_permissions.iter().cloned())
            .chain(modal.session_pending_permissions.iter().cloned());
        for mut permission in active_turn_pending {
            if pending_permissions
                .iter()
                .any(|existing: &PendingPermission| existing.id == permission.id)
            {
                continue;
            }
            if permission
                .owner_agent_id
                .as_deref()
                .is_none_or(|owner| owner.trim().is_empty())
                && let Some(session_id) = session_agent_id.as_deref()
            {
                permission.owner_agent_id = Some(session_id.to_owned());
            }
            pending_permissions.push(permission);
        }
        AgentSnapshot {
            id: bot_tab_id(&modal.workspace_id),
            provider,
            cwd,
            workspace_id: Some(modal.workspace_id.clone()),
            model: execution.and_then(|execution| execution.model.clone()),
            thinking: execution.and_then(|execution| execution.thinking.clone()),
            mode: execution.and_then(|execution| execution.mode_id.clone()),
            mode_id: execution.and_then(|execution| execution.mode_id.clone()),
            status: status.to_owned(),
            title: Some("🤖 Bot".to_owned()),
            last_error: modal.error.clone(),
            updated_at,
            host_id: modal.host_id.clone(),
            last_usage: modal.session_usage.clone(),
            prompt_suggestion: modal.session_prompt_suggestion.clone(),
            pending_permissions,
            ..Default::default()
        }
    }

    pub(crate) fn bot_session_snapshot_for(&self, modal: &BotModal) -> Option<AgentSnapshot> {
        if !Self::bot_session_started(modal) {
            return None;
        }
        let conversation = modal.conversation.as_ref()?;
        let session_id = conversation.session_agent_id.clone()?;
        let provider = modal
            .bot
            .as_ref()
            .map(|bot| bot.execution.provider.clone())
            .filter(|provider| !provider.trim().is_empty())
            .unwrap_or_else(|| "bot".to_owned());
        let cwd = self
            .workspaces
            .iter()
            .find(|workspace| workspace.id == modal.workspace_id)
            .map(|workspace| workspace.workspace_directory.clone())
            .unwrap_or_default();
        let running = modal.turns.iter().any(|turn| turn.is_pending());
        let updated_at = modal
            .turns
            .iter()
            .filter_map(|turn| (!turn.created_at.is_empty()).then_some(turn.created_at.clone()))
            .max();
        Some(AgentSnapshot {
            id: session_id,
            provider,
            cwd,
            workspace_id: Some(modal.workspace_id.clone()),
            status: if running { "running" } else { "idle" }.to_owned(),
            title: Some("Bot session".to_owned()),
            updated_at,
            host_id: modal.host_id.clone(),
            parent_agent_id: Some(bot_tab_id(&modal.workspace_id)),
            ..Default::default()
        })
    }

    /// Rebuild the data-adapter AgentSnapshots from the open Bot tabs: one
    /// synthetic snapshot per Bot tab and one for its hidden conversation
    /// session (a child of the Bot tab, listed as its subagent).
    pub fn sync_synthetic_agents(&mut self) {
        let mut snapshots = HashMap::new();
        for modal in self.bot_tabs.values() {
            let tab = self.bot_tab_snapshot(modal);
            snapshots.insert(tab.id.clone(), tab);
            if let Some(session) = self.bot_session_snapshot_for(modal) {
                snapshots.insert(session.id.clone(), session);
            }
        }
        for tab in self.file_tab_snapshots() {
            snapshots.insert(tab.id.clone(), tab);
        }
        for pending in self.pending_new_agents.values() {
            let snapshot = pending.snapshot();
            snapshots.insert(snapshot.id.clone(), snapshot);
        }
        self.synthetic_agents = snapshots;
    }

    /// Subagent rows of the active tab.
    pub fn current_subagents(&self) -> Vec<&AgentSnapshot> {
        let Some(parent_id) = self.selected_agent.as_deref() else {
            return Vec::new();
        };
        self.subagents_of(parent_id)
    }

    /// Direct children of `parent_agent_id` (and for a Workspace Bot tab,
    /// top-level tasks dispatched by that Bot), active/running/needs-input
    /// first, closed last, then newest `updated_at` and id ascending.
    pub fn subagents_of(&self, parent_agent_id: &str) -> Vec<&AgentSnapshot> {
        let bot_workspace = bot_tab_workspace(parent_agent_id);
        let mut seen = HashSet::new();
        let mut list: Vec<&AgentSnapshot> = self
            .agents
            .iter()
            .chain(self.synthetic_agents.values())
            .filter(|agent| {
                agent.parent_agent_id.as_deref() == Some(parent_agent_id)
                    || bot_workspace.is_some_and(|ws_id| {
                        agent.parent_agent_id.is_none()
                            && agent.is_bot_dispatched()
                            && self.bot_agent_owner_workspace(agent) == ws_id
                    })
            })
            .filter(|agent| seen.insert(agent.id.as_str()))
            .collect();
        let rank = |agent: &AgentSnapshot| -> u8 {
            if agent.status == "closed" {
                3
            } else if agent.has_pending_permission() || agent.status == "needs_input" {
                0
            } else if matches!(agent.status.as_str(), "running" | "initializing") {
                1
            } else {
                2
            }
        };
        list.sort_by(|a, b| {
            rank(a)
                .cmp(&rank(b))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    /// Tabs shown for `workspace_id`: workspace root agents, explicitly opened
    /// subagents (including a Bot's hidden session) and the Workspace Bot tab.
    pub fn tab_agents_in_workspace(&self, workspace_id: &str) -> Vec<AgentSnapshot> {
        let mut list: Vec<AgentSnapshot> = self
            .agents_in_workspace(workspace_id)
            .into_iter()
            .filter(|agent| self.is_visible_tab_agent(agent))
            .cloned()
            .collect();
        for snapshot in self.synthetic_agents.values() {
            let matches_ws = snapshot.workspace_id.as_deref() == Some(workspace_id)
                || (is_pending_agent_tab_id(&snapshot.id)
                    && self.agent_workspace_id(snapshot) == workspace_id);
            if !matches_ws {
                continue;
            }
            if !self.is_visible_tab_agent(snapshot) {
                continue;
            }
            if !self.agents.iter().any(|agent| agent.id == snapshot.id) {
                list.push(snapshot.clone());
            }
        }
        let order = self.workspace_tab_order.get(workspace_id);
        let rank =
            |agent: &AgentSnapshot| order.and_then(|ids| ids.iter().position(|id| id == &agent.id));
        list.sort_by(|a, b| {
            match (rank(a), rank(b)) {
                (Some(left), Some(right)) => return left.cmp(&right),
                (Some(_), None) => return std::cmp::Ordering::Less,
                (None, Some(_)) => return std::cmp::Ordering::Greater,
                (None, None) => {}
            }
            let a_closed = a.status == "closed";
            let b_closed = b.status == "closed";
            let a_bot = is_bot_tab_id(&a.id);
            let b_bot = is_bot_tab_id(&b.id);
            let a_file = is_file_tab_id(&a.id);
            let b_file = is_file_tab_id(&b.id);
            a_closed
                .cmp(&b_closed)
                .then_with(|| a_bot.cmp(&b_bot))
                .then_with(|| a_file.cmp(&b_file))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    pub fn current_workspace_tabs(&self) -> Vec<AgentSnapshot> {
        let Some(ws_id) = self.selected_workspace.as_deref() else {
            return Vec::new();
        };
        self.tab_agents_in_workspace(ws_id)
    }

    #[allow(dead_code)]
    pub fn has_bot_tab(&self, workspace_id: &str) -> bool {
        self.bot_tabs.contains_key(workspace_id)
    }

    pub fn is_bot_tab_active(&self) -> bool {
        self.selected_bot_workspace().is_some()
    }

    pub(crate) fn selected_bot_workspace(&self) -> Option<&str> {
        let ws_id = self.selected_agent.as_deref().and_then(bot_tab_workspace)?;
        (self.selected_workspace.as_deref() == Some(ws_id) && self.bot_tabs.contains_key(ws_id))
            .then_some(ws_id)
    }

    pub fn active_bot(&self) -> Option<&BotModal> {
        let ws_id = self.selected_bot_workspace()?;
        self.bot_tabs.get(ws_id)
    }

    pub fn active_bot_mut(&mut self) -> Option<&mut BotModal> {
        let ws_id = self.selected_bot_workspace()?.to_owned();
        self.bot_tabs.get_mut(&ws_id)
    }

    pub(crate) fn workspace_bucket(
        &self,
        workspace: Option<&Workspace>,
        agents: &[&AgentSnapshot],
    ) -> StatusBucket {
        if agents.iter().any(|a| a.has_pending_permission())
            || workspace.is_some_and(|w| w.status == "needs_input")
        {
            return StatusBucket::NeedsInput;
        }
        if agents.iter().any(|a| {
            a.status == "error"
                || a.status == "failed"
                || a.attention_reason.as_deref() == Some("error")
        }) || workspace.is_some_and(|w| w.status == "failed" || w.status == "error")
        {
            return StatusBucket::Failed;
        }
        if agents
            .iter()
            .any(|a| a.status == "running" || a.status == "initializing")
            || workspace.is_some_and(|w| w.status == "running")
        {
            return StatusBucket::Running;
        }
        if agents.iter().any(|a| a.requires_attention)
            || workspace.is_some_and(|w| w.status == "attention")
        {
            return StatusBucket::Attention;
        }
        StatusBucket::Done
    }

    pub(crate) fn workspace_latest_ts(
        &self,
        workspace: Option<&Workspace>,
        agents: &[&AgentSnapshot],
    ) -> String {
        let mut best = workspace
            .map(|w| w.latest_timestamp().to_owned())
            .unwrap_or_default();
        for agent in agents {
            if let Some(ts) = agent.updated_at.as_deref()
                && ts > best.as_str()
            {
                best = ts.to_owned();
            }
        }
        best
    }

    pub(crate) fn sidebar_groups_fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        let mode = match self.sidebar_group_mode {
            SidebarGroupMode::Status => 0u8,
            SidebarGroupMode::Project => 1,
            SidebarGroupMode::Host => 2,
        };
        mode.hash(&mut hasher);
        self.collapsed_groups.len().hash(&mut hasher);
        let mut collapsed: Vec<&String> = self.collapsed_groups.iter().collect();
        collapsed.sort();
        for key in collapsed {
            key.hash(&mut hasher);
        }
        self.hosts.len().hash(&mut hasher);
        for host in &self.hosts {
            host.id.hash(&mut hasher);
            host.label.hash(&mut hasher);
            host.server_id.hash(&mut hasher);
        }
        self.workspaces.len().hash(&mut hasher);
        for ws in &self.workspaces {
            ws.id.hash(&mut hasher);
            ws.project_id.hash(&mut hasher);
            ws.name.hash(&mut hasher);
            ws.title.hash(&mut hasher);
            ws.project_display_name.hash(&mut hasher);
            ws.project_custom_name.hash(&mut hasher);
            ws.workspace_directory.hash(&mut hasher);
            ws.status.hash(&mut hasher);
            ws.pinned_at.hash(&mut hasher);
            ws.status_entered_at.hash(&mut hasher);
            ws.activity_at.hash(&mut hasher);
            ws.labels.hash(&mut hasher);
            ws.host_id.hash(&mut hasher);
        }
        self.agents.len().hash(&mut hasher);
        for agent in &self.agents {
            agent.id.hash(&mut hasher);
            agent.host_id.hash(&mut hasher);
            agent.workspace_id.hash(&mut hasher);
            agent.cwd.hash(&mut hasher);
            agent.status.hash(&mut hasher);
            agent.updated_at.hash(&mut hasher);
            agent.requires_attention.hash(&mut hasher);
            agent.attention_reason.hash(&mut hasher);
            agent.archived_at.hash(&mut hasher);
            agent.pending_permissions.len().hash(&mut hasher);
            agent.parent_agent_id.hash(&mut hasher);
            agent.bot_dispatched.hash(&mut hasher);
        }
        hasher.finish()
    }

    pub fn sidebar_groups(&self) -> Vec<SidebarGroup> {
        let key = SidebarGroupsCacheKey {
            directory_rev: self.directory_rev,
            collapsed_groups_rev: self.collapsed_groups_rev,
            mode: match self.sidebar_group_mode {
                SidebarGroupMode::Status => 0,
                SidebarGroupMode::Project => 1,
                SidebarGroupMode::Host => 2,
            },
            fingerprint: self.sidebar_groups_fingerprint(),
        };
        if let Some(groups) = self
            .sidebar_groups_cache
            .borrow()
            .as_ref()
            .filter(|cache| cache.key == key)
            .map(|cache| cache.groups.clone())
        {
            return groups;
        }
        let groups = self.compute_sidebar_groups();
        #[cfg(test)]
        let builds = {
            let mut cache = self.sidebar_groups_cache.borrow_mut();
            let builds = cache.as_ref().map(|cache| cache.builds).unwrap_or(0) + 1;
            *cache = Some(SidebarGroupsCache {
                key,
                groups: groups.clone(),
                builds,
            });
            builds
        };
        #[cfg(not(test))]
        {
            *self.sidebar_groups_cache.borrow_mut() = Some(SidebarGroupsCache {
                key,
                groups: groups.clone(),
            });
        }
        #[cfg(test)]
        let _ = builds;
        groups
    }

    #[cfg(test)]
    pub fn sidebar_groups_build_count(&self) -> u64 {
        self.sidebar_groups_cache
            .borrow()
            .as_ref()
            .map(|cache| cache.builds)
            .unwrap_or(0)
    }

    pub(crate) fn compute_sidebar_groups(&self) -> Vec<SidebarGroup> {
        struct WsEntry<'a> {
            id: String,
            workspace: Option<&'a Workspace>,
            title: String,
            project_key: String,
            project_label: String,
            host_id: String,
            host_label: String,
            bucket: StatusBucket,
            pinned_at: Option<String>,
            latest_ts: String,
            agent_count: usize,
            pending_count: usize,
        }

        let mut all_entries: Vec<WsEntry<'_>> = Vec::new();
        for ws in &self.workspaces {
            let agents = self.agents_in_workspace(&ws.id);
            let pending_count: usize = agents.iter().map(|a| a.pending_count()).sum();
            let bucket = self.workspace_bucket(Some(ws), &agents);
            let latest_ts = self.workspace_latest_ts(Some(ws), &agents);
            all_entries.push(WsEntry {
                id: ws.id.clone(),
                workspace: Some(ws),
                title: ws.display_name().to_owned(),
                project_key: ws.project_key(),
                project_label: ws.project_label().to_owned(),
                host_id: effective_host_id(&ws.host_id).to_owned(),
                host_label: self.host_label(&ws.host_id),
                bucket,
                pinned_at: ws.pinned_at.clone(),
                latest_ts,
                agent_count: agents.len(),
                pending_count,
            });
        }

        let orphans = self.agents_in_workspace(OTHER_WORKSPACE_ID);
        if !orphans.is_empty() {
            let pending_count: usize = orphans.iter().map(|a| a.pending_count()).sum();
            let bucket = self.workspace_bucket(None, &orphans);
            let latest_ts = self.workspace_latest_ts(None, &orphans);
            all_entries.push(WsEntry {
                id: OTHER_WORKSPACE_ID.to_owned(),
                workspace: None,
                title: "Other Agents".to_owned(),
                project_key: "__other__".to_owned(),
                project_label: "Other".to_owned(),
                host_id: LOCAL_HOST_ID.to_owned(),
                host_label: self.host_label(LOCAL_HOST_ID),
                bucket,
                pinned_at: None,
                latest_ts,
                agent_count: orphans.len(),
                pending_count,
            });
        }

        let to_item =
            |entry: &WsEntry<'_>, show_project: bool, show_host: bool| SidebarWorkspaceItem {
                workspace_id: entry.id.clone(),
                title: entry.title.clone(),
                subtitle: if show_project && entry.workspace.is_some() {
                    Some(entry.project_label.clone())
                } else {
                    None
                },
                host_label: if show_host {
                    entry.host_label.clone()
                } else {
                    String::new()
                },
                bucket: entry.bucket,
                agent_count: entry.agent_count,
                pending_count: entry.pending_count,
            };

        let mut groups = Vec::new();
        let mut pinned_indices: Vec<usize> = all_entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.pinned_at.is_some())
            .map(|(i, _)| i)
            .collect();
        pinned_indices.sort_by(|&a, &b| {
            all_entries[b]
                .pinned_at
                .cmp(&all_entries[a].pinned_at)
                .then_with(|| all_entries[b].latest_ts.cmp(&all_entries[a].latest_ts))
        });

        if !pinned_indices.is_empty() {
            let key = "pinned".to_owned();
            groups.push(SidebarGroup {
                collapsed: self.collapsed_groups.contains(&key),
                key,
                label: "Pinned".to_owned(),
                bucket: None,
                pinned: true,
                items: pinned_indices
                    .iter()
                    .map(|&i| to_item(&all_entries[i], true, true))
                    .collect(),
            });
        }

        match self.sidebar_group_mode {
            SidebarGroupMode::Status => {
                let mut buckets: HashMap<StatusBucket, Vec<usize>> = HashMap::new();
                for (i, entry) in all_entries.iter().enumerate() {
                    if entry.pinned_at.is_some() {
                        continue;
                    }
                    buckets.entry(entry.bucket).or_default().push(i);
                }
                for bucket in StatusBucket::ORDER {
                    let Some(mut indices) = buckets.remove(&bucket) else {
                        continue;
                    };
                    indices.sort_by(|&a, &b| {
                        all_entries[b]
                            .latest_ts
                            .cmp(&all_entries[a].latest_ts)
                            .then_with(|| {
                                all_entries[a]
                                    .title
                                    .to_lowercase()
                                    .cmp(&all_entries[b].title.to_lowercase())
                            })
                    });
                    let key = bucket.key().to_owned();
                    groups.push(SidebarGroup {
                        collapsed: self.collapsed_groups.contains(&key),
                        key,
                        label: bucket.label().to_owned(),
                        bucket: Some(bucket),
                        pinned: false,
                        items: indices
                            .into_iter()
                            .map(|i| to_item(&all_entries[i], true, true))
                            .collect(),
                    });
                }
            }
            SidebarGroupMode::Project => {
                struct ProjectBucket {
                    label: String,
                    latest_ts: String,
                    indices: Vec<usize>,
                }
                let mut by_project: HashMap<String, ProjectBucket> = HashMap::new();
                for (i, entry) in all_entries.iter().enumerate() {
                    let proj_key = format!("project:{}", entry.project_key);
                    let bucket = by_project.entry(proj_key).or_insert_with(|| ProjectBucket {
                        label: entry.project_label.clone(),
                        latest_ts: String::new(),
                        indices: Vec::new(),
                    });
                    if entry.latest_ts > bucket.latest_ts {
                        bucket.latest_ts = entry.latest_ts.clone();
                    }
                    bucket.indices.push(i);
                }
                let mut project_list: Vec<_> = by_project.into_iter().collect();
                project_list.sort_by(|(ka, ba), (kb, bb)| {
                    let a_other = ka == "project:__other__";
                    let b_other = kb == "project:__other__";
                    a_other
                        .cmp(&b_other)
                        .then_with(|| bb.latest_ts.cmp(&ba.latest_ts))
                        .then_with(|| ba.label.to_lowercase().cmp(&bb.label.to_lowercase()))
                });
                for (key, mut bucket) in project_list {
                    bucket.indices.sort_by(|&a, &b| {
                        let pa = all_entries[a].pinned_at.is_some();
                        let pb = all_entries[b].pinned_at.is_some();
                        pb.cmp(&pa)
                            .then_with(|| all_entries[b].latest_ts.cmp(&all_entries[a].latest_ts))
                            .then_with(|| {
                                all_entries[a]
                                    .title
                                    .to_lowercase()
                                    .cmp(&all_entries[b].title.to_lowercase())
                            })
                    });
                    groups.push(SidebarGroup {
                        collapsed: self.collapsed_groups.contains(&key),
                        key,
                        label: bucket.label,
                        bucket: None,
                        pinned: false,
                        items: bucket
                            .indices
                            .into_iter()
                            .map(|i| to_item(&all_entries[i], false, true))
                            .collect(),
                    });
                }
            }
            SidebarGroupMode::Host => {
                // Registry order first (local daemon, then online siblings);
                // hosts absent from the registry follow by label.
                let mut order: Vec<String> =
                    self.hosts.iter().map(|host| host.id.clone()).collect();
                let mut extra: Vec<String> = Vec::new();
                for entry in &all_entries {
                    if !order.contains(&entry.host_id) && !extra.contains(&entry.host_id) {
                        extra.push(entry.host_id.clone());
                    }
                }
                extra.sort_by(|a, b| {
                    self.host_label(a)
                        .to_lowercase()
                        .cmp(&self.host_label(b).to_lowercase())
                });
                order.extend(extra);
                for host_id in order {
                    let mut indices: Vec<usize> = all_entries
                        .iter()
                        .enumerate()
                        .filter(|(_, entry)| entry.host_id == host_id)
                        .map(|(i, _)| i)
                        .collect();
                    if indices.is_empty() {
                        continue;
                    }
                    indices.sort_by(|&a, &b| {
                        let pa = all_entries[a].pinned_at.is_some();
                        let pb = all_entries[b].pinned_at.is_some();
                        pb.cmp(&pa)
                            .then_with(|| all_entries[b].latest_ts.cmp(&all_entries[a].latest_ts))
                            .then_with(|| {
                                all_entries[a]
                                    .title
                                    .to_lowercase()
                                    .cmp(&all_entries[b].title.to_lowercase())
                            })
                    });
                    let key = format!("host:{host_id}");
                    groups.push(SidebarGroup {
                        collapsed: self.collapsed_groups.contains(&key),
                        key,
                        label: self.host_label(&host_id),
                        bucket: None,
                        pinned: false,
                        items: indices
                            .into_iter()
                            .map(|i| to_item(&all_entries[i], true, false))
                            .collect(),
                    });
                }
            }
        }

        groups
    }

    pub fn ordered_workspace_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for group in &self.sidebar_groups() {
            if group.collapsed {
                continue;
            }
            for item in &group.items {
                if seen.insert(item.workspace_id.clone()) {
                    out.push(item.workspace_id.clone());
                }
            }
        }
        if out.is_empty() {
            for ws in &self.workspaces {
                if seen.insert(ws.id.clone()) {
                    out.push(ws.id.clone());
                }
            }
        }
        out
    }

    pub fn ordered_agent_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for ws_id in self.ordered_workspace_ids() {
            for agent in self.agents_in_workspace(&ws_id) {
                if seen.insert(agent.id.clone()) {
                    out.push(agent.id.clone());
                }
            }
        }
        for agent in &self.agents {
            if seen.insert(agent.id.clone()) {
                out.push(agent.id.clone());
            }
        }
        out
    }

    /// First visible tab across ordered workspaces, falling back to any agent.
    pub(crate) fn first_tab_agent_id(&self) -> Option<String> {
        for ws_id in self.ordered_workspace_ids() {
            if let Some(agent) = self.tab_agents_in_workspace(&ws_id).into_iter().next() {
                return Some(agent.id);
            }
        }
        self.ordered_agent_ids().into_iter().find(|id| {
            self.agent_by_id(id)
                .is_some_and(|agent| self.is_visible_tab_agent(agent))
        })
    }

    pub fn agent_by_id(&self, id: &str) -> Option<&AgentSnapshot> {
        self.agents
            .iter()
            .find(|agent| agent.id == id)
            .or_else(|| self.synthetic_agents.get(id))
    }

    /// Whether the current tab still exists after a list refresh. File tabs,
    /// Bot tabs and explicitly opened hidden Bot sessions are valid selections
    /// even though they are not part of `agent.list.request` entries.
    pub(crate) fn selected_tab_is_available(&self) -> bool {
        let Some(id) = self.selected_agent.as_deref() else {
            return false;
        };
        if is_file_tab_id(id) {
            return self.file_tabs.contains_key(id);
        }
        if let Some(workspace_id) = bot_tab_workspace(id) {
            return self.bot_tabs.contains_key(workspace_id);
        }
        if is_pending_agent_tab_id(id) {
            return self.pending_new_agents.contains_key(id);
        }
        self.agent_by_id(id)
            .is_some_and(|agent| self.is_visible_tab_agent(agent))
    }

    /// Reselect a neighbor after the previously selected tab was removed.
    /// `workspace_id`/`closed_idx` describe the old tab's position before removal;
    /// preferring the tab now at that index (right neighbor), then the previous
    /// one, then the first remaining tab in the workspace.
    pub(crate) fn select_neighbor_after_removal(
        &mut self,
        workspace_id: Option<&str>,
        closed_idx: Option<usize>,
        fallback_global: bool,
    ) -> Vec<Action> {
        let mut target = None;
        if let Some(workspace_id) = workspace_id {
            let tabs: Vec<String> = self
                .tab_agents_in_workspace(workspace_id)
                .into_iter()
                .map(|agent| agent.id)
                .collect();
            if let Some(idx) = closed_idx {
                target = tabs.get(idx).cloned().or_else(|| {
                    idx.checked_sub(1)
                        .and_then(|previous| tabs.get(previous))
                        .cloned()
                });
            }
            target = target.or_else(|| tabs.first().cloned());
        }
        if target.is_none() && fallback_global {
            target = self.first_tab_agent_id();
        }
        match target {
            Some(agent_id) => self.select_agent(agent_id),
            None => self.clear_selected_agent(),
        }
    }

    pub fn current_agent(&self) -> Option<&AgentSnapshot> {
        self.selected_agent
            .as_deref()
            .and_then(|id| self.agent_by_id(id))
    }

    pub fn current_workspace(&self) -> Option<&Workspace> {
        if let Some(workspace_id) = self.selected_workspace.as_deref()
            && let Some(workspace) = self.workspaces.iter().find(|w| w.id == workspace_id)
        {
            return Some(workspace);
        }
        if let Some(agent) = self.current_agent()
            && let Some(workspace_id) = agent.workspace_id.as_deref()
            && let Some(workspace) = self.workspaces.iter().find(|w| w.id == workspace_id)
        {
            return Some(workspace);
        }
        if let Some(agent) = self.current_agent()
            && !agent.cwd.is_empty()
            && let Some(workspace) = self
                .workspaces
                .iter()
                .find(|w| w.workspace_directory == agent.cwd)
        {
            return Some(workspace);
        }
        self.workspaces.first()
    }

    pub fn current_timeline(&self) -> Option<&Timeline> {
        let id = self.selected_agent.as_deref()?;
        self.timelines.get(id)
    }

    pub fn view_mut(&mut self, agent_id: &str) -> &mut TimelineView {
        self.timeline_views.entry(agent_id.to_owned()).or_default()
    }

    pub fn current_view_mut(&mut self) -> Option<&mut TimelineView> {
        let id = self.selected_agent.clone()?;
        Some(self.view_mut(&id))
    }

    /// Unified content scrolling for Agent and Bot tabs.
    pub fn scroll_current_up(&mut self, lines: usize) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.scroll_up(lines.min(u16::MAX as usize) as u16);
        } else if self.is_bot_tab_active() {
            self.bot_scroll(-(lines as isize));
        } else if let Some(view) = self.current_view_mut() {
            view.scroll_up(lines);
        }
    }

    pub fn scroll_current_down(&mut self, lines: usize) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.scroll_down(lines.min(u16::MAX as usize) as u16);
        } else if self.is_bot_tab_active() {
            self.bot_scroll(lines as isize);
        } else if let Some(view) = self.current_view_mut() {
            view.scroll_down(lines);
        }
    }

    fn bot_page_step(&self) -> usize {
        match self.active_bot() {
            Some(modal) if modal.view == BotPane::Chat && modal.viewport_height > 0 => {
                modal.viewport_height.saturating_sub(1).max(1)
            }
            _ => PAGE_SCROLL_LINES,
        }
    }

    pub fn page_up_current(&mut self) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.page_up();
        } else if self.is_bot_tab_active() {
            let step = self.bot_page_step();
            self.bot_scroll(-(step as isize));
        } else if let Some(view) = self.current_view_mut() {
            view.page_up();
        }
    }

    pub fn page_down_current(&mut self) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.page_down();
        } else if self.is_bot_tab_active() {
            let step = self.bot_page_step();
            self.bot_scroll(step as isize);
        } else if let Some(view) = self.current_view_mut() {
            view.page_down();
        }
    }

    pub fn home_current(&mut self) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.home();
        } else if self.is_bot_tab_active() {
            self.bot_scroll_home();
        } else if let Some(view) = self.current_view_mut() {
            view.home();
        }
    }

    pub fn end_current(&mut self) {
        if let Some(tab) = self.active_file_tab_mut() {
            tab.end();
        } else if self.is_bot_tab_active() {
            self.bot_scroll_end();
        } else if let Some(view) = self.current_view_mut() {
            view.end();
        }
    }

    /// Toggle 全部/对话 view. When not following the bottom, remember the
    /// original entry currently at the top so the next render keeps position.
    pub fn toggle_timeline_mode(&mut self) {
        let mode = match self.timeline_mode.toggle() {
            TimelineMode::All => "all",
            TimelineMode::Conversation => "conversation",
        };
        self.update_user_settings(|settings| {
            settings.general.default_timeline_mode = mode.to_owned();
        });
        if let Some(agent_id) = self.selected_agent.clone() {
            let view = self.view_mut(&agent_id);
            if !view.follow {
                view.pending_scroll_entry = view.top_entry.or(view.selected_entry);
            }
        }
        self.status_message = format!("Timeline view: {}", self.timeline_mode.label());
    }

    pub fn total_pending_permissions(&self) -> usize {
        let mut total: usize = self
            .agents
            .iter()
            .filter(|agent| !self.is_bot_session_agent(&agent.id))
            .map(AgentSnapshot::pending_count)
            .sum();
        for modal in self.bot_tabs.values() {
            total += self.bot_tab_snapshot(modal).pending_count();
        }
        total
    }

    pub fn pending_agent_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .ordered_agent_ids()
            .into_iter()
            .filter(|id| {
                !self.is_bot_session_agent(id)
                    && self
                        .agent_by_id(id)
                        .is_some_and(AgentSnapshot::has_pending_permission)
            })
            .collect();
        let mut workspace_order = self.ordered_workspace_ids();
        let mut extra_keys: Vec<String> = self
            .bot_tabs
            .keys()
            .filter(|key| !workspace_order.contains(key))
            .cloned()
            .collect();
        extra_keys.sort();
        workspace_order.extend(extra_keys);
        for workspace_id in workspace_order {
            let Some(modal) = self.bot_tabs.get(&workspace_id) else {
                continue;
            };
            let snapshot = self.bot_tab_snapshot(modal);
            if snapshot.has_pending_permission() && !ids.contains(&snapshot.id) {
                ids.push(snapshot.id);
            }
        }
        ids
    }

    pub fn current_permission(&self) -> Option<(&AgentSnapshot, &PendingPermission)> {
        let agent = self.current_agent()?;
        if agent.pending_permissions.is_empty() {
            return None;
        }
        let offset = self
            .pending_permission_offsets
            .get(&agent.id)
            .copied()
            .unwrap_or(0)
            % agent.pending_permissions.len();
        let permission = agent.pending_permissions.get(offset)?;
        Some((agent, permission))
    }

    /// 1-based position and total count of the active permission on the current agent.
    pub fn current_permission_position(&self) -> Option<(usize, usize)> {
        let agent = self.current_agent()?;
        let len = agent.pending_permissions.len();
        if len == 0 {
            return None;
        }
        let offset = self
            .pending_permission_offsets
            .get(&agent.id)
            .copied()
            .unwrap_or(0)
            % len;
        Some((offset + 1, len))
    }

    pub fn current_agent_running(&self) -> bool {
        self.current_agent()
            .is_some_and(|agent| agent.status == "running")
    }

    /// Whether any visible spinner/animation/loading state needs periodic
    /// repaint ticks while idle.
    pub fn has_active_animation(&self) -> bool {
        if matches!(self.connection, ConnectionStatus::Connecting) {
            return true;
        }
        if self
            .agents
            .iter()
            .any(|agent| matches!(agent.status.as_str(), "running" | "initializing"))
        {
            return true;
        }
        if self.online_active
            && matches!(
                self.online.phase,
                OnlinePhase::SigningIn | OnlinePhase::Connecting | OnlinePhase::Retrying(_)
            )
        {
            return true;
        }
        if self.usage.list_loading || self.usage.list_refreshing || self.usage.list_inflight {
            return true;
        }
        if self
            .composer_autocomplete
            .file_loading
            || self
                .composer_autocomplete
                .commands_cache
                .values()
                .any(|cached| cached.loading)
        {
            return true;
        }
        if self.file_tabs.values().any(|tab| tab.request_inflight) || self.pending_send.is_some() {
            return true;
        }
        if self.bot_directory().is_some_and(|dir| {
            dir.loading || !dir.pending.is_empty() || !dir.inflight.is_empty()
        }) {
            return true;
        }
        if self.bot_tabs.values().any(|modal| {
            modal.loading
                || modal.pending
                || modal.history_loading
                || modal.tickets.loading
                || modal.tickets.detail_loading
                || modal.tickets.action_pending
                || modal.turns.iter().any(|turn| turn.is_pending())
                || modal
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.providers_loading || editor.models_loading)
                || modal.agent_config_editor.as_ref().is_some_and(|editor| {
                    editor.providers_loading
                        || editor.models_loading
                        || editor.modes_loading
                        || editor.features_loading
                })
        }) {
            return true;
        }
        if self.history_panel().is_some_and(|modal| {
            modal.loading
                || modal.archive_pending.is_some()
                || modal.unarchive_pending.is_some()
                || modal
                    .host_states
                    .values()
                    .any(|state| state.loading || state.loading_more)
        }) {
            return true;
        }
        if self.schedules_panel().is_some_and(|modal| {
            !modal.pending_ops.is_empty()
                || modal
                    .host_states
                    .values()
                    .any(|state| state.loading)
                || modal.detail.as_ref().is_some_and(|detail| detail.loading)
        }) {
            return true;
        }
        match &self.modal {
            Some(Modal::Usage(modal)) => modal.ledger_loading,
            Some(Modal::NewAgent(modal)) => modal.providers_loading || modal.models_loading,
            Some(Modal::Picker(modal)) => modal.loading,
            Some(Modal::ShareFile(modal)) => modal.received.is_none(),
            Some(Modal::PermissionDetail(modal)) => modal.submitting,
            Some(Modal::Question(modal)) => modal.submitting,
            Some(Modal::GitDiff(modal)) => modal.status_loading || modal.diff_loading,
            Some(Modal::NewWorkspace(modal)) => modal.pending,
            Some(Modal::ArchiveWorkspace(modal)) => modal.pending,
            Some(Modal::RenameAgent(modal)) => modal.pending,
            Some(Modal::RenameWorkspace(modal)) => modal.pending,
            Some(Modal::Rewind(modal)) => modal.pending,
            _ => false,
        }
    }

}

impl AppState {
    pub fn select_workspace(&mut self, workspace_id: String) -> Vec<Action> {
        self.selected_workspace = Some(workspace_id.clone());
        self.mode = InputMode::Normal;
        let ws_tabs: Vec<String> = self
            .tab_agents_in_workspace(&workspace_id)
            .into_iter()
            .map(|agent| agent.id)
            .filter(|id| !is_bot_tab_id(id))
            .collect();
        let preferred = self
            .workspace_active_agent
            .get(&workspace_id)
            .filter(|id| ws_tabs.iter().any(|tab| tab == *id))
            .cloned()
            .or_else(|| ws_tabs.first().cloned());
        if let Some(agent_id) = preferred {
            self.select_agent(agent_id)
        } else {
            self.clear_selected_agent()
        }
    }

    pub(crate) fn clear_selected_agent(&mut self) -> Vec<Action> {
        let previous_host = self
            .selected_agent
            .as_deref()
            .map(|id| self.host_for_agent(id));
        self.stash_active_draft();
        self.selected_agent = None;
        let mut actions = Vec::new();
        if let Some(action) = self.take_timeline_subscription_action(previous_host.as_deref()) {
            actions.push(action);
        }
        actions
    }

    pub fn select_agent(&mut self, agent_id: String) -> Vec<Action> {
        if is_file_tab_id(&agent_id) {
            let Some((ws_id, is_stale)) = self
                .file_tabs
                .get(&agent_id)
                .map(|tab| (tab.workspace_id.clone(), tab.stale))
            else {
                return Vec::new();
            };
            self.selected_workspace = Some(ws_id);
            let mut actions = Vec::new();
            if self.selected_agent.as_deref() != Some(agent_id.as_str()) {
                let previous_host = self
                    .selected_agent
                    .as_deref()
                    .map(|id| self.host_for_agent(id));
                self.stash_active_draft();
                self.selected_agent = Some(agent_id.clone());
                self.mode = InputMode::Normal;
                if let Some(action) =
                    self.take_timeline_subscription_action(previous_host.as_deref())
                {
                    actions.push(action);
                }
            }
            if is_stale {
                actions.extend(self.refresh_file_tab(&agent_id));
            }
            return actions;
        }
        if is_bot_tab_id(&agent_id) {
            let Some(ws_id) = bot_tab_workspace(&agent_id).map(str::to_owned) else {
                return Vec::new();
            };
            if !self.bot_tabs.contains_key(&ws_id) {
                return Vec::new();
            }
            self.selected_workspace = Some(ws_id);
            if self.selected_agent.as_deref() == Some(agent_id.as_str()) {
                return Vec::new();
            }
            let previous_host = self
                .selected_agent
                .as_deref()
                .map(|id| self.host_for_agent(id));
            self.stash_active_draft();
            self.selected_agent = Some(agent_id.clone());
            self.restore_agent_draft(&agent_id);
            self.mode = InputMode::Normal;
            let mut actions = Vec::new();
            if let Some(action) =
                self.take_timeline_subscription_action(previous_host.as_deref())
            {
                actions.push(action);
            }
            return actions;
        }
        if is_pending_agent_tab_id(&agent_id) {
            if !self.pending_new_agents.contains_key(&agent_id) {
                return Vec::new();
            }
            if let Some(snapshot) = self.agent_by_id(&agent_id).cloned() {
                let ws_id = self.agent_workspace_id(&snapshot);
                self.selected_workspace = Some(ws_id.clone());
                self.workspace_active_agent.insert(ws_id, agent_id.clone());
            }
            if self.selected_agent.as_deref() == Some(agent_id.as_str()) {
                return Vec::new();
            }
            let previous_host = self
                .selected_agent
                .as_deref()
                .map(|id| self.host_for_agent(id));
            self.stash_active_draft();
            self.selected_agent = Some(agent_id.clone());
            self.restore_agent_draft(&agent_id);
            self.reset_composer_autocomplete_ui();
            self.mode = InputMode::Normal;
            let mut actions = Vec::new();
            if let Some(action) =
                self.take_timeline_subscription_action(previous_host.as_deref())
            {
                actions.push(action);
            }
            return actions;
        }
        if let Some(agent) = self.agent_by_id(&agent_id).cloned() {
            let ws_id = self.agent_workspace_id(&agent);
            self.selected_workspace = Some(ws_id.clone());
            self.workspace_active_agent.insert(ws_id, agent_id.clone());
        }
        if self.selected_agent.as_deref() == Some(agent_id.as_str()) {
            return Vec::new();
        }
        let previous_host = self
            .selected_agent
            .as_deref()
            .map(|id| self.host_for_agent(id));
        self.stash_active_draft();
        self.selected_agent = Some(agent_id.clone());
        self.restore_agent_draft(&agent_id);
        self.reset_composer_autocomplete_ui();
        self.mode = InputMode::Normal;
        let mut actions = Vec::new();
        if let Some(action) = self.take_timeline_subscription_action(previous_host.as_deref()) {
            actions.push(action);
        }
        actions.push(self.fetch_timeline_action(agent_id.clone()));
        actions.push(self.subscribe_timeline_action(agent_id));
        actions
    }

    /// Open a subagent as a tab (even in another workspace) and focus its timeline.
    pub fn open_subagent(&mut self, agent_id: String) -> Vec<Action> {
        self.open_subagent_tabs.insert(agent_id.clone());
        if let Some(workspace_id) = self
            .agent_by_id(&agent_id)
            .map(|agent| self.agent_workspace_id(agent))
        {
            self.selected_workspace = Some(workspace_id);
        }
        let actions = self.select_agent(agent_id);
        self.focus = Focus::Timeline;
        actions
    }

}

impl AppState {
    pub fn move_selection(&mut self, delta: isize) -> Vec<Action> {
        let ids = self.ordered_workspace_ids();
        if ids.is_empty() {
            return Vec::new();
        }
        let current = self
            .selected_workspace
            .as_deref()
            .and_then(|id| ids.iter().position(|item| item == id))
            .unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(ids.len() as isize) as usize;
        if ids[next] == ids[current] && self.selected_workspace.is_some() {
            return Vec::new();
        }
        self.select_workspace(ids[next].clone())
    }

    /// Clamped PageUp/PageDown movement for the workspace list (no wrap).
    pub fn move_selection_page(&mut self, delta: isize) -> Vec<Action> {
        let ids = self.ordered_workspace_ids();
        if ids.is_empty() {
            return Vec::new();
        }
        let current = self
            .selected_workspace
            .as_deref()
            .and_then(|id| ids.iter().position(|item| item == id))
            .unwrap_or(0);
        let next = page_selection(current, delta, ids.len());
        if next == current {
            return Vec::new();
        }
        self.select_workspace(ids[next].clone())
    }

    pub fn move_agent_tab(&mut self, delta: isize) -> Vec<Action> {
        let ids: Vec<String> = self
            .current_workspace_tabs()
            .into_iter()
            .map(|a| a.id)
            .collect();
        let total = ids.len();
        if total == 0 {
            return Vec::new();
        }
        let current = self
            .selected_agent
            .as_deref()
            .and_then(|id| ids.iter().position(|item| item == id))
            .unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(total as isize) as usize;
        if next == current && self.selected_agent.as_deref() == Some(ids[next].as_str()) {
            return Vec::new();
        }
        self.select_agent(ids[next].clone())
    }

    /// 将当前 Agent Tab 在当前 Workspace 内左/右移动一位（`delta` 为 -1 / 1）。
    pub fn move_current_tab(&mut self, delta: isize) -> Vec<Action> {
        let Some(agent_id) = self.selected_agent.clone() else {
            self.status_message = "No agent tab to move".to_owned();
            return Vec::new();
        };
        let Some(workspace_id) = self
            .agent_by_id(&agent_id)
            .map(|agent| self.agent_workspace_id(agent))
        else {
            self.status_message = "No agent tab to move".to_owned();
            return Vec::new();
        };
        let ids: Vec<String> = self
            .tab_agents_in_workspace(&workspace_id)
            .into_iter()
            .map(|agent| agent.id)
            .collect();
        let Some(pos) = ids.iter().position(|id| id == &agent_id) else {
            return Vec::new();
        };
        let target = pos as isize + delta;
        if target < 0 {
            self.status_message = "Tab is already first".to_owned();
            return Vec::new();
        }
        if target >= ids.len() as isize {
            self.status_message = "Tab is already last".to_owned();
            return Vec::new();
        }
        let mut order = ids;
        let moved = order.remove(pos);
        order.insert(target as usize, moved);
        self.workspace_tab_order.insert(workspace_id, order);
        self.status_message = "Tab moved".to_owned();
        Vec::new()
    }

    pub fn select_agent_tab_index(&mut self, index: usize) -> Vec<Action> {
        let Some(agent_id) = self
            .current_workspace_tabs()
            .get(index)
            .map(|a| a.id.clone())
        else {
            return Vec::new();
        };
        self.select_agent(agent_id)
    }

    pub fn refresh_actions(&mut self) -> Vec<Action> {
        if self.is_file_tab_active() {
            return self.refresh_active_file_tab();
        }
        if self.is_bot_tab_active() {
            self.status_message = "Refreshing Bot…".to_owned();
            return self.refresh_bot_modal();
        }
        let mut actions = Vec::new();
        let local_subscriptions = {
            let state = self.host_registry.ensure(LOCAL_HOST_ID);
            (
                state.workspace_subscription_id.take(),
                state.agent_subscription_id.take(),
            )
        };
        if let Some(id) = local_subscriptions.0 {
            actions.push(self.release_subscription_action(id));
        }
        if let Some(id) = local_subscriptions.1 {
            actions.push(self.release_subscription_action(id));
        }
        let previous_host = self
            .selected_agent
            .as_deref()
            .map(|id| self.host_for_agent(id));
        if let Some(action) = self.take_timeline_subscription_action(previous_host.as_deref()) {
            actions.push(action);
        }
        actions.push(self.issue_local_rpc(
            "workspace.list.request",
            json!({ "subscribe": {} }),
            RequestKind::Generic,
        ));
        actions.push(self.issue_local_rpc(
            "agent.list.request",
            json!({ "scope": "active", "subscribe": {} }),
            RequestKind::Generic,
        ));
        if let Some(agent_id) = self.selected_agent.clone()
            && !is_file_tab_id(&agent_id)
            && !is_bot_tab_id(&agent_id)
            && !is_pending_agent_tab_id(&agent_id)
        {
            actions.push(self.fetch_timeline_action(agent_id.clone()));
            actions.push(self.subscribe_timeline_action(agent_id));
        }
        self.status_message = "Refreshed".to_owned();
        actions
    }

    pub fn select_next_pending(&mut self) -> Vec<Action> {
        let pending = self.pending_agent_ids();
        if pending.is_empty() {
            self.status_message = "No pending approvals".to_owned();
            return Vec::new();
        }
        if let Some(current_id) = self.selected_agent.clone()
            && let Some(agent) = self.agent_by_id(&current_id)
            && agent.pending_permissions.len() > 1
        {
            let count = agent.pending_permissions.len();
            let current_offset = self
                .pending_permission_offsets
                .get(&current_id)
                .copied()
                .unwrap_or(0)
                % count;
            if current_offset + 1 < count {
                let next_offset = current_offset + 1;
                self.pending_permission_offsets
                    .insert(current_id, next_offset);
                self.status_message = format!(
                    "Pending approval {}/{} on current agent",
                    next_offset + 1,
                    count
                );
                return Vec::new();
            } else if pending.len() == 1 {
                self.pending_permission_offsets.insert(current_id, 0);
                self.status_message = format!("Pending approval 1/{count} on current agent");
                return Vec::new();
            } else {
                self.pending_permission_offsets.insert(current_id, 0);
            }
        }
        let current_pos = self
            .selected_agent
            .as_deref()
            .and_then(|id| pending.iter().position(|item| item == id));
        let next = match current_pos {
            Some(index) => pending[(index + 1) % pending.len()].clone(),
            None => pending.first().cloned().unwrap_or_default(),
        };
        if self.selected_agent.as_deref() == Some(next.as_str()) {
            self.status_message = format!("Pending approval on current agent ({})", pending.len());
            return Vec::new();
        }
        if self
            .agent_by_id(&next)
            .is_some_and(|agent| !self.is_workspace_root_agent(agent))
        {
            self.open_subagent_tabs.insert(next.clone());
        }
        self.select_agent(next)
    }

    pub fn cancel_current(&mut self) -> Vec<Action> {
        if self.is_file_tab_active() {
            self.status_message = "文件预览 Tab 无需停止运行".to_owned();
            return Vec::new();
        }
        if self.is_bot_tab_active() {
            return self.cancel_bot_turn();
        }
        let Some(agent) = self.current_agent() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if agent.status != "running" {
            self.status_message = format!("Agent is {}; nothing to cancel", agent.status);
            return Vec::new();
        }
        let agent_id = agent.id.clone();
        let host_id = effective_host_id(&agent.host_id).to_owned();
        let keep_queue = self.supports_method_for_host(
            &host_id,
            crate::client::protocol::AGENT_QUEUE_UPDATE_METHOD,
        );
        let has_queued = agent
            .input_queue
            .as_ref()
            .is_some_and(|queue| !queue.next_turn.is_empty() || !queue.next_step.is_empty())
            || self
                .local_queued_sends
                .iter()
                .any(|send| send.agent_id == agent_id);
        let (params, status) = if keep_queue {
            let status = if has_queued {
                "Cancelling current turn (queued messages kept)…"
            } else {
                "Cancelling agent…"
            };
            (json!({ "agentId": agent_id, "keepQueue": true }), status)
        } else {
            (json!({ "agentId": agent_id }), "Cancelling agent…")
        };
        self.status_message = status.to_owned();
        vec![self.issue_host_rpc(
            &host_id,
            "agent.cancel.request",
            params,
            RequestKind::Generic,
        )]
    }

    pub fn archive_current(&mut self) -> Vec<Action> {
        let Some(agent_id) = self.selected_agent.clone() else {
            self.status_message = "No agent tab to close".to_owned();
            return Vec::new();
        };
        self.close_agent_tab(agent_id)
    }

    /// Close an agent tab: the Workspace Bot tab only closes its view, a
    /// subagent only loses its tab view (layout-only), root agents are archived
    /// through the daemon.
    pub fn close_agent_tab(&mut self, agent_id: String) -> Vec<Action> {
        if is_file_tab_id(&agent_id) {
            return self.close_file_tab(&agent_id);
        }
        if let Some(workspace_id) = bot_tab_workspace(&agent_id).map(str::to_owned) {
            return self.close_bot_tab_for(&workspace_id);
        }
        if is_pending_agent_tab_id(&agent_id) {
            return self.remove_pending_agent_tab(&agent_id, true);
        }
        let Some(agent) = self.agent_by_id(&agent_id).cloned() else {
            return self.archive_agent(agent_id);
        };
        if self.is_workspace_root_agent(&agent) {
            return self.archive_agent(agent_id);
        }
        self.open_subagent_tabs.remove(&agent_id);
        let mut actions = Vec::new();
        if self.selected_agent.as_deref() == Some(agent_id.as_str()) {
            let ws_id = self.agent_workspace_id(&agent);
            let tabs: Vec<String> = self
                .tab_agents_in_workspace(&ws_id)
                .into_iter()
                .map(|a| a.id)
                .filter(|id| id != &agent_id)
                .collect();
            let preferred_parent = agent.parent_agent_id.clone().or_else(|| {
                agent
                    .is_bot_dispatched()
                    .then(|| bot_tab_id(&self.bot_agent_owner_workspace(&agent)))
            });
            let parent = preferred_parent
                .as_deref()
                .filter(|parent_id| tabs.iter().any(|id| id == parent_id))
                .map(str::to_owned);
            let target = parent.or_else(|| tabs.first().cloned());
            actions = match target {
                Some(target) => self.select_agent(target),
                None => self.clear_selected_agent(),
            };
            self.focus = Focus::Timeline;
            self.mode = InputMode::Normal;
        }
        self.status_message = format!("Closed subagent tab {}", short_id(&agent_id));
        actions
    }

    pub fn archive_agent(&mut self, agent_id: String) -> Vec<Action> {
        let host_id = self.host_for_agent(&agent_id);
        self.status_message = format!("Closing tab {}…", short_id(&agent_id));
        vec![self.issue_host_rpc(
            &host_id,
            "agent.archive.request",
            json!({ "agentId": agent_id }),
            RequestKind::Generic,
        )]
    }

}

impl AppState {
    pub(crate) fn remove_workspace_and_reselect(&mut self, workspace_id: &str) -> Vec<Action> {
        if workspace_id == OTHER_WORKSPACE_ID {
            return Vec::new();
        }
        let was_selected = self.selected_workspace.as_deref() == Some(workspace_id);
        let previous_host = self
            .selected_agent
            .as_deref()
            .map(|id| self.host_for_agent(id));
        let ordered_before = self.ordered_workspace_ids();
        let closed_idx = ordered_before.iter().position(|id| id == workspace_id);
        let removed_agents: Vec<String> = self
            .agents_in_workspace(workspace_id)
            .iter()
            .map(|agent| agent.id.clone())
            .collect();
        self.workspaces.retain(|ws| ws.id != workspace_id);
        let removed_bot_session = self.bot_tabs.remove(workspace_id).and_then(|modal| {
            modal
                .conversation
                .as_ref()
                .and_then(|conversation| conversation.session_agent_id.clone())
        });
        if let Some(session_id) = removed_bot_session.as_deref() {
            let retired: Vec<String> = self
                .synthetic_agents
                .values()
                .filter(|agent| {
                    agent.id == session_id || agent.parent_agent_id.as_deref() == Some(session_id)
                })
                .map(|agent| agent.id.clone())
                .collect();
            for id in retired {
                self.open_subagent_tabs.remove(&id);
                self.discard_agent_draft(&id);
            }
        }
        let bot_draft_id = bot_tab_id(workspace_id);
        self.discard_agent_draft(&bot_draft_id);
        let removed_pending: Vec<String> = self
            .pending_new_agents
            .iter()
            .filter(|(_, pending)| pending.workspace_id.as_deref() == Some(workspace_id))
            .map(|(id, _)| id.clone())
            .collect();
        for pending_id in removed_pending {
            self.pending_new_agents.remove(&pending_id);
            self.timelines.remove(&pending_id);
            self.timeline_views.remove(&pending_id);
            self.discard_agent_draft(&pending_id);
        }
        let mut unsub_actions = self.remove_file_tabs_for_workspace(workspace_id);
        self.sync_synthetic_agents();
        for agent_id in &removed_agents {
            self.agents.retain(|agent| &agent.id != agent_id);
            self.open_subagent_tabs.remove(agent_id);
            self.timelines.remove(agent_id);
            self.timeline_views.remove(agent_id);
            self.discard_agent_draft(agent_id);
        }
        self.prune_local_queued_sends(false);
        self.reconcile_queued_messages_modal();
        self.bump_directory_rev();
        self.workspace_active_agent.remove(workspace_id);
        self.workspace_tab_order.remove(workspace_id);
        if !was_selected {
            return unsub_actions;
        }
        let remaining: Vec<String> = ordered_before
            .into_iter()
            .filter(|id| id != workspace_id)
            .collect();
        if let Some(next_id) = closed_idx
            .and_then(|idx| {
                remaining
                    .get(idx)
                    .or_else(|| idx.checked_sub(1).and_then(|p| remaining.get(p)))
            })
            .or_else(|| remaining.first())
            .cloned()
            .or_else(|| self.workspaces.first().map(|ws| ws.id.clone()))
        {
            unsub_actions.extend(self.select_workspace(next_id));
            return unsub_actions;
        }
        self.selected_workspace = None;
        self.selected_agent = None;
        if let Some(action) = self.take_timeline_subscription_action(previous_host.as_deref()) {
            unsub_actions.push(action);
        }
        unsub_actions
    }

    pub fn open_subagents_picker(&mut self) -> Vec<Action> {
        self.sync_synthetic_agents();
        let Some(parent_agent_id) = self.subagent_parent_id() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        let subagents: Vec<AgentSnapshot> = self
            .subagents_of(&parent_agent_id)
            .into_iter()
            .cloned()
            .collect();
        if subagents.is_empty() {
            self.status_message = "No subagents for current agent".to_owned();
            return Vec::new();
        }
        let options: Vec<SelectOption> = subagents
            .iter()
            .map(|subagent| {
                let (symbol, _) = crate::ui::sidebar::status_symbol(subagent);
                let open = if self.open_subagent_tabs.contains(&subagent.id) {
                    " [open]"
                } else {
                    ""
                };
                let pending = if subagent.has_pending_permission() {
                    " [!]"
                } else {
                    ""
                };
                SelectOption {
                    id: subagent.id.clone(),
                    label: format!(
                        "{symbol} {} [{} · {}]{open}{pending}",
                        subagent.display_title(),
                        subagent.status,
                        subagent.provider
                    ),
                }
            })
            .collect();
        let title = format!("Subagents ({})", options.len());
        self.modal = Some(Modal::Picker(PickerModal {
            kind: PickerKind::Subagent {
                parent_agent_id: parent_agent_id.clone(),
            },
            agent_id: parent_agent_id,
            provider: String::new(),
            current_id: None,
            title,
            options,
            selected_idx: 0,
            loading: false,
            filter: String::new(),
            error: None,
        }));
        Vec::new()
    }

    /// Close layout-only tabs of a retired Bot session (the hidden session tab
    /// itself and any visible child tabs spawned from it).
    pub(crate) fn retire_bot_session_subagent_tabs(&mut self, session_agent_id: &str) -> Vec<Action> {
        let mut retired_ids: Vec<String> = self
            .agents
            .iter()
            .chain(self.synthetic_agents.values())
            .filter(|agent| {
                (agent.id == session_agent_id
                    || agent.parent_agent_id.as_deref() == Some(session_agent_id))
                    && (self.open_subagent_tabs.contains(&agent.id)
                        || self.selected_agent.as_deref() == Some(agent.id.as_str()))
            })
            .map(|agent| agent.id.clone())
            .collect();
        if retired_ids.is_empty() && self.open_subagent_tabs.contains(session_agent_id) {
            retired_ids.push(session_agent_id.to_owned());
        }
        retired_ids.sort();
        retired_ids.dedup();
        for retired_id in &retired_ids {
            self.open_subagent_tabs.remove(retired_id);
        }
        let mut actions = Vec::new();
        if let Some(selected) = self.selected_agent.clone()
            && retired_ids.contains(&selected)
        {
            let next = self.selected_workspace.as_deref().and_then(|workspace_id| {
                self.tab_agents_in_workspace(workspace_id)
                    .into_iter()
                    .find(|agent| !retired_ids.contains(&agent.id))
                    .map(|agent| agent.id)
            });
            actions = match next {
                Some(agent_id) => self.select_agent(agent_id),
                None => self.clear_selected_agent(),
            };
        }
        for retired_id in &retired_ids {
            self.discard_agent_draft(retired_id);
        }
        actions
    }

}

impl AppState {
    pub(crate) fn remove_agent_and_reselect(&mut self, agent_id: &str) -> Vec<Action> {
        let was_selected = self.selected_agent.as_deref() == Some(agent_id);
        let previous_host = self
            .selected_agent
            .as_deref()
            .map(|id| self.host_for_agent(id));
        let ws_id = self
            .agent_by_id(agent_id)
            .map(|a| self.agent_workspace_id(a))
            .or_else(|| self.selected_workspace.clone());
        let closed_idx = ws_id.as_deref().and_then(|id| {
            self.tab_agents_in_workspace(id)
                .into_iter()
                .position(|agent| agent.id == agent_id)
        });

        self.agents.retain(|a| a.id != agent_id);
        self.pending_thinking.remove(agent_id);
        self.open_subagent_tabs.remove(agent_id);
        self.timelines.remove(agent_id);
        self.timeline_views.remove(agent_id);
        self.workspace_active_agent.retain(|_, v| v != agent_id);
        self.discard_agent_draft(agent_id);
        self.prune_local_queued_sends(false);
        self.reconcile_queued_messages_modal();
        self.bump_directory_rev();

        if !was_selected {
            return Vec::new();
        }

        let remaining: Vec<String> = ws_id
            .as_deref()
            .map(|id| {
                self.tab_agents_in_workspace(id)
                    .into_iter()
                    .map(|agent| agent.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        if let Some(next_id) = closed_idx
            .and_then(|idx| {
                remaining
                    .get(idx)
                    .or_else(|| idx.checked_sub(1).and_then(|p| remaining.get(p)))
            })
            .or_else(|| remaining.first())
            .cloned()
        {
            return self.select_agent(next_id);
        }

        self.selected_agent = None;
        let mut actions = Vec::new();
        if let Some(action) = self.take_timeline_subscription_action(previous_host.as_deref()) {
            actions.push(action);
        }
        actions
    }

}

