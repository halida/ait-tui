use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BotPane {
    #[default]
    Chat,
    Setup,
    Settings,
    Tickets,
    TicketDetail,
    AgentConfigEdit,
    ConfirmRemove,
    ConfirmReset,
    MemoryEdit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BotEditorField {
    #[default]
    Provider,
    Model,
    Search,
    WakeScope,
}

#[derive(Debug, Clone, Default)]
pub struct BotEditor {
    pub selector: ModelSelectorState,
    /// True when editing an existing Bot (`bot.update.request`), false for setup.
    pub editing: bool,
    pub error: Option<String>,
    pub field: BotEditorField,
    pub wake_scope: BotWakeScope,
}

impl Deref for BotEditor {
    type Target = ModelSelectorState;

    fn deref(&self) -> &Self::Target {
        &self.selector
    }
}

impl DerefMut for BotEditor {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.selector
    }
}

/// Reconcile a cached/fresh provider list into the Bot self-model editor,
/// loading cached models immediately and reporting the providers whose model
/// list still needs a network fetch. Extra available providers are prefetched
/// so cross-provider search can match models that were never selected.
fn reconcile_bot_self_editor_providers(
    editor: &mut BotEditor,
    providers: &[ProviderInfo],
    models_cache: &HashMap<String, Vec<ModelInfo>>,
) -> (Option<String>, Vec<String>) {
    let outcome = editor.selector.reconcile_providers(providers, models_cache);
    (outcome.need_models, outcome.extra_models)
}

/// Switch the Bot self-model editor to another provider row, loading cached
/// models when available and requesting a fetch otherwise.
fn apply_bot_self_editor_provider_selection(
    editor: &mut BotEditor,
    next_idx: usize,
    models_cache: &HashMap<String, Vec<ModelInfo>>,
) -> Option<String> {
    let provider = editor
        .selector
        .select_provider_index(next_idx, models_cache)?;
    editor.models_loading.then_some(provider)
}

#[derive(Debug, Clone, Default)]
pub struct BotModal {
    pub host_id: String,
    pub workspace_id: String,
    pub workspace_title: String,
    pub supported: bool,
    pub view: BotPane,
    pub previous_view: BotPane,
    /// Loading the Bot itself (`bot.get.request` in flight).
    pub loading: bool,
    pub loaded: bool,
    pub bot: Option<BotView>,
    pub error: Option<String>,
    pub pending: bool,
    pub conversation: Option<BotConversation>,
    pub turns: Vec<BotTurn>,
    pub history_loaded: bool,
    pub history_loading: bool,
    /// Top line of the chat/settings scroll view; ignored while `follow` is true.
    pub scroll: usize,
    pub follow: bool,
    /// Retry identity for the pending send; kept until the host accepts it.
    pub message_id: Option<String>,
    pub pending_send_text: Option<String>,
    /// Local creation time of the in-flight Bot send, shown while queued.
    pub pending_send_at: Option<String>,
    pub editor: Option<BotEditor>,
    pub selected_agent_config: usize,
    pub agent_config_editor: Option<BotAgentConfigEditor>,
    /// Optimistic target while `bot.update.request` for `wakeScope` is in flight.
    pub wake_scope_pending: Option<BotWakeScope>,
    /// Last error from saving `wakeScope` (reverts display to `bot.wake_scope`).
    pub wake_scope_error: Option<String>,
    /// Keyboard focus on the wake-scope control in `BotPane::Settings`.
    pub wake_scope_focused: bool,
    pub channels: Vec<BotChannel>,
    /// `(text, revision)` loaded via `bot.memory.get.request`.
    pub memory: Option<(String, String)>,
    pub memory_draft: Composer,
    pub tickets: BotTicketsState,
    pub last_poll_tick: u64,
    pub markdown_cache: crate::ui::markdown::MarkdownCache,
    /// Selected logical Bot Chat entry (representative turn index).
    pub selected_entry: Option<usize>,
    /// When the selected row is a folded process segment header, its start index.
    pub selected_collapsed: Option<usize>,
    /// Expanded collapsed process segments keyed by stable segment key.
    pub expanded_entries: HashSet<String>,
    /// Last rendered viewport height / total lines for page scrolling and follow.
    pub viewport_height: usize,
    pub total_lines: usize,
    pub entry_count: usize,
    /// Line span of each visible logical entry keyed by representative turn index.
    pub entry_anchors: HashMap<usize, (usize, usize)>,
    /// Line span of each folded segment header keyed by its stable segment key.
    pub collapsed_anchors: HashMap<String, (usize, usize)>,
    /// Hidden Bot session snapshot fields synced via `agent.get.request`.
    pub session_usage: Option<AgentUsage>,
    pub session_prompt_suggestion: Option<String>,
    pub session_pending_permissions: Vec<PendingPermission>,
    pub session_snapshot_poll_tick: u64,
    /// Whether the in-flight Bot message was queued behind an active turn.
    pub pending_send_queued: bool,
}

/// One logical row of the Bot Chat conversation. Process wake/silent turns can
/// be folded into a single collapsible row in Conversation view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BotChatRow {
    Turn {
        index: usize,
    },
    Collapsed {
        start: usize,
        end: usize,
        key: String,
        count: usize,
        expanded: bool,
    },
}

pub fn bot_turn_is_collapsible(turn: &BotTurn) -> bool {
    turn.silent && (turn.has_wake() || turn.passive)
}

pub fn bot_chat_collapsed_key(turns: &[BotTurn], start: usize) -> String {
    match turns.get(start) {
        Some(turn) if !turn.id.is_empty() => format!("bot-wake:{}", turn.id),
        Some(turn) => format!("bot-wake-seq:{}", turn.sequence),
        None => format!("bot-wake-idx:{start}"),
    }
}

pub fn bot_chat_rows(
    turns: &[BotTurn],
    mode: TimelineMode,
    expanded: &HashSet<String>,
) -> Vec<BotChatRow> {
    if mode == TimelineMode::All {
        return (0..turns.len())
            .map(|index| BotChatRow::Turn { index })
            .collect();
    }
    let mut rows = Vec::new();
    let mut index = 0usize;
    while index < turns.len() {
        if !bot_turn_is_collapsible(&turns[index]) {
            rows.push(BotChatRow::Turn { index });
            index += 1;
            continue;
        }
        let start = index;
        while index < turns.len() && bot_turn_is_collapsible(&turns[index]) {
            index += 1;
        }
        let end = index;
        let key = bot_chat_collapsed_key(turns, start);
        let is_expanded = expanded.contains(&key);
        rows.push(BotChatRow::Collapsed {
            start,
            end,
            key,
            count: end - start,
            expanded: is_expanded,
        });
    }
    rows
}

#[derive(Debug, Clone, Default)]
pub struct BotDirectoryEntry {
    pub host_id: String,
    pub host_label: String,
    pub workspace_id: String,
    pub workspace_title: String,
    pub bot: BotView,
    /// Newest of the Bot's conversation `lastActivityAt` and ticket
    /// `updatedAt`; `None` when both are missing or unsupported by the host.
    pub activity_at: Option<String>,
    /// Directory activity requests still waiting for a response for this row.
    pub activity_pending: usize,
}

#[derive(Debug, Clone, Default)]
pub struct BotDirectoryState {
    pub rows: Vec<BotDirectoryEntry>,
    pub selected: usize,
    pub loading: bool,
    pub loaded: bool,
    /// Workspaces waiting to be asked for their Bot, one in flight per host.
    pub pending: VecDeque<(String, String)>,
    pub inflight: HashMap<String, String>,
    pub errors: Vec<String>,
    pub queried_workspaces: usize,
    /// Generation token copied into in-flight RPC kinds for stale-response guards.
    pub generation: u64,
}

fn compare_bot_directory_entries(
    left: &BotDirectoryEntry,
    right: &BotDirectoryEntry,
) -> std::cmp::Ordering {
    let time_order = right
        .activity_at
        .as_deref()
        .and_then(crate::schedules::parse_iso_ms)
        .cmp(
            &left
                .activity_at
                .as_deref()
                .and_then(crate::schedules::parse_iso_ms),
        );
    let left_paused = !left.bot.state.is_active();
    let right_paused = !right.bot.state.is_active();
    time_order
        .then_with(|| left_paused.cmp(&right_paused))
        .then_with(|| left.host_label.cmp(&right.host_label))
        .then_with(|| left.host_id.cmp(&right.host_id))
        .then_with(|| left.workspace_title.cmp(&right.workspace_title))
        .then_with(|| left.workspace_id.cmp(&right.workspace_id))
}

fn sort_bot_directory_rows(dir: &mut BotDirectoryState) {
    let selected_key = dir
        .rows
        .get(dir.selected)
        .map(|entry| (entry.host_id.clone(), entry.workspace_id.clone()));
    dir.rows.sort_by(compare_bot_directory_entries);
    if let Some((host_id, workspace_id)) = selected_key
        && let Some(index) = dir
            .rows
            .iter()
            .position(|entry| entry.host_id == host_id && entry.workspace_id == workspace_id)
    {
        dir.selected = index;
        return;
    }
    if dir.selected >= dir.rows.len() {
        dir.selected = dir.rows.len().saturating_sub(1);
    }
}

fn refresh_bot_directory_loading(dir: &mut BotDirectoryState) {
    let loading = !dir.pending.is_empty()
        || !dir.inflight.is_empty()
        || dir.rows.iter().any(|entry| entry.activity_pending > 0);
    dir.loading = loading;
    dir.loaded = !loading;
}

impl BotModal {
    fn upsert_turn(&mut self, turn: BotTurn) {
        self.turns.retain(|existing| existing.id != turn.id);
        self.turns.push(turn);
        self.turns.sort_by_key(|turn| turn.sequence);
    }

    fn active_turn(&self) -> Option<&BotTurn> {
        self.turns.iter().find(|turn| turn.is_pending())
    }

    /// Incremental polling cursor: after the loaded turns, or after the
    /// conversation's latest-page cursor when nothing is loaded yet (so an
    /// empty view never starts by paging in the oldest history).
    fn history_poll_after(&self) -> u64 {
        self.turns
            .iter()
            .map(|turn| turn.sequence)
            .max()
            .unwrap_or_else(|| {
                self.conversation
                    .as_ref()
                    .map_or(0, BotConversation::latest_history_after)
            })
    }
}

impl AppState {
    pub(crate) fn bot_request_action(&mut self, host_id: &str, method: &str, params: Value) -> Action {
        self.issue_host_rpc(host_id, method, params, RequestKind::Generic)
    }

    pub(crate) fn bot_request_action_kind(
        &mut self,
        host_id: &str,
        method: &str,
        params: Value,
        kind: RequestKind,
    ) -> Action {
        self.issue_host_rpc(host_id, method, params, kind)
    }

    pub(crate) fn bot_fetch_providers_action(&mut self, host_id: &str) -> Action {
        self.bot_request_action(host_id, "provider.available.list.request", json!({}))
    }

    pub(crate) fn bot_fetch_models_action(&mut self, host_id: &str, provider: String) -> Action {
        self.bot_request_action(
            host_id,
            "provider.models.list.request",
            json!({ "provider": provider }),
        )
    }

    pub(crate) fn bot_host_supports(&self, host_id: &str, method: &str) -> bool {
        self.supports_method_for_host(host_id, method)
    }

    /// Whether the host supports Bot notification wake scope (`bot.notifications.list.request`
    /// alongside core Bot methods; mirrors `ait` `workspaceBotNotifications`).
    pub fn bot_supports_notifications(&self, host_id: &str) -> bool {
        self.supports_bot_for_host(host_id)
            && self.bot_host_supports(host_id, BOT_NOTIFICATIONS_LIST_METHOD)
    }

    /// Whether the active Bot's wake scope can be edited (`host` supports notifications
    /// AND `bot.get` returned `wakeScope`).
    pub fn bot_can_edit_wake_scope(&self, host_id: &str, bot: &BotView) -> bool {
        self.bot_supports_notifications(host_id) && bot.wake_scope.is_some()
    }

    /// Whether the host understands both `bot.pause.request` and `bot.resume.request`
    /// for the Bot Settings enable switch (old daemons without them stay read-only).
    pub fn bot_supports_pause_toggle(&self, host_id: &str) -> bool {
        self.bot_host_supports(host_id, BOT_PAUSE_METHOD)
            && self.bot_host_supports(host_id, BOT_RESUME_METHOD)
    }

    pub fn open_bot_tab(&mut self) -> Vec<Action> {
        let Some(workspace) = self.current_workspace().cloned() else {
            self.status_message = "No workspace selected".to_owned();
            return Vec::new();
        };
        if workspace.id == OTHER_WORKSPACE_ID {
            self.status_message = "No workspace selected".to_owned();
            return Vec::new();
        }
        let ws_id = workspace.id.clone();
        if let Some(existing) = self.bot_tabs.get(&ws_id) {
            let needs_refresh = existing.supported
                && !existing.loading
                && (!existing.loaded
                    || (existing.bot.is_none()
                        && existing.error.is_some()
                        && existing.view == BotPane::Chat));
            let mut actions = self.select_bot_tab();
            if !needs_refresh {
                return actions;
            }
            let Some(modal) = self.bot_tabs.get_mut(&ws_id) else {
                return actions;
            };
            modal.error = None;
            modal.loading = modal.bot.is_none();
            let host_id = modal.host_id.clone();
            let workspace_id = modal.workspace_id.clone();
            let params = json!({ "workspaceId": workspace_id.clone() });
            let kind = RequestKind::BotTab {
                workspace_id: workspace_id.clone(),
            };
            actions.push(self.bot_request_action_kind(&host_id, BOT_GET_METHOD, params, kind));
            self.sync_synthetic_agents();
            return actions;
        }
        let host_id = effective_host_id(&workspace.host_id).to_owned();
        let supported = self.supports_bot_for_host(&host_id);
        let modal = BotModal {
            host_id: host_id.clone(),
            workspace_id: ws_id.clone(),
            workspace_title: workspace.display_name().to_owned(),
            supported,
            loading: supported,
            follow: true,
            ..Default::default()
        };
        self.bot_tabs.insert(ws_id.clone(), modal);
        self.sync_synthetic_agents();
        let mut actions = self.select_bot_tab();
        self.focus = Focus::Timeline;
        self.mode = InputMode::Normal;
        if !supported {
            return actions;
        }
        let params = json!({ "workspaceId": workspace.id.clone() });
        let kind = RequestKind::BotTab {
            workspace_id: workspace.id.clone(),
        };
        actions.push(self.bot_request_action_kind(&host_id, BOT_GET_METHOD, params, kind));
        actions
    }

    pub fn select_bot_tab(&mut self) -> Vec<Action> {
        let Some(ws_id) = self.selected_workspace.clone() else {
            return Vec::new();
        };
        if !self.bot_tabs.contains_key(&ws_id) {
            return Vec::new();
        }
        self.sync_synthetic_agents();
        let actions = self.select_agent(bot_tab_id(&ws_id));
        self.focus = Focus::Timeline;
        self.mode = InputMode::Normal;
        actions
    }

    /// Close the current workspace's Bot tab view only; the Bot itself is
    /// untouched (no `bot.remove.request`).
    pub fn close_bot_tab(&mut self) -> Vec<Action> {
        let Some(ws_id) = self.selected_workspace.clone() else {
            return Vec::new();
        };
        self.close_bot_tab_for(&ws_id)
    }

    pub(crate) fn close_bot_tab_for(&mut self, workspace_id: &str) -> Vec<Action> {
        let Some(modal) = self.bot_tabs.remove(workspace_id) else {
            return Vec::new();
        };
        let session_id = modal
            .conversation
            .as_ref()
            .and_then(|conversation| conversation.session_agent_id.clone());
        let bot_id = bot_tab_id(workspace_id);
        let mut retired_ids = vec![bot_id.clone()];
        if let Some(session_id) = session_id.as_deref() {
            retired_ids.extend(
                self.agents
                    .iter()
                    .chain(self.synthetic_agents.values())
                    .filter(|agent| {
                        agent.id == session_id
                            || agent.parent_agent_id.as_deref() == Some(session_id)
                    })
                    .filter(|agent| {
                        self.open_subagent_tabs.contains(&agent.id)
                            || self.selected_agent.as_deref() == Some(agent.id.as_str())
                    })
                    .map(|agent| agent.id.clone()),
            );
            if self.open_subagent_tabs.contains(session_id)
                || self.selected_agent.as_deref() == Some(session_id)
            {
                retired_ids.push(session_id.to_owned());
            }
        }
        retired_ids.sort();
        retired_ids.dedup();
        for retired_id in &retired_ids {
            self.open_subagent_tabs.remove(retired_id);
        }
        let was_selected = self
            .selected_agent
            .as_deref()
            .is_some_and(|selected| retired_ids.iter().any(|id| id == selected));
        for retired_id in &retired_ids {
            self.discard_agent_draft(retired_id);
        }
        self.sync_synthetic_agents();
        if !was_selected {
            return Vec::new();
        }
        self.mode = InputMode::Normal;
        self.focus = Focus::Timeline;
        let tabs: Vec<String> = self
            .tab_agents_in_workspace(workspace_id)
            .into_iter()
            .map(|agent| agent.id)
            .filter(|id| !is_bot_tab_id(id) && !retired_ids.contains(id))
            .collect();
        let preferred = self
            .workspace_active_agent
            .get(workspace_id)
            .filter(|id| tabs.iter().any(|tab| tab == *id))
            .cloned()
            .or_else(|| tabs.first().cloned());
        match preferred {
            Some(agent_id) => self.select_agent(agent_id),
            None => self.clear_selected_agent(),
        }
    }

    pub fn host_display_label(&self, host_id: &str) -> String {
        self.hosts
            .iter()
            .find(|host| host.id == host_id)
            .map(|host| host.label.clone())
            .unwrap_or_else(|| {
                if host_id == LOCAL_HOST_ID {
                    "Local".to_owned()
                } else {
                    host_id.to_owned()
                }
            })
    }

    pub fn bot_directory(&self) -> Option<&BotDirectoryState> {
        match &self.sidebar_panel {
            SidebarPanel::BotDirectory(dir) => Some(dir),
            _ => None,
        }
    }

    pub fn bot_directory_mut(&mut self) -> Option<&mut BotDirectoryState> {
        match &mut self.sidebar_panel {
            SidebarPanel::BotDirectory(dir) => Some(dir),
            _ => None,
        }
    }

    pub fn history_panel(&self) -> Option<&HistoryModal> {
        match &self.sidebar_panel {
            SidebarPanel::History(modal) => Some(modal.as_ref()),
            _ => None,
        }
    }

    pub fn history_panel_mut(&mut self) -> Option<&mut HistoryModal> {
        match &mut self.sidebar_panel {
            SidebarPanel::History(modal) => Some(modal.as_mut()),
            _ => None,
        }
    }

    pub fn schedules_panel(&self) -> Option<&SchedulesModal> {
        match &self.sidebar_panel {
            SidebarPanel::Schedules(modal) => Some(modal.as_ref()),
            _ => None,
        }
    }

    pub fn schedules_panel_mut(&mut self) -> Option<&mut SchedulesModal> {
        match &mut self.sidebar_panel {
            SidebarPanel::Schedules(modal) => Some(modal.as_mut()),
            _ => None,
        }
    }

    pub fn task_board_panel(&self) -> Option<&TaskBoardModal> {
        match &self.sidebar_panel {
            SidebarPanel::TaskBoard(panel) => Some(panel.as_ref()),
            _ => None,
        }
    }

    pub fn task_board_panel_mut(&mut self) -> Option<&mut TaskBoardModal> {
        match &mut self.sidebar_panel {
            SidebarPanel::TaskBoard(panel) => Some(panel.as_mut()),
            _ => None,
        }
    }

    pub fn active_sidebar_panel(&self) -> SidebarPanelKind {
        match self.sidebar_panel {
            SidebarPanel::TaskBoard(_) => SidebarPanelKind::TaskBoard,
            SidebarPanel::History(_) => SidebarPanelKind::History,
            SidebarPanel::Schedules(_) => SidebarPanelKind::Schedules,
            SidebarPanel::BotDirectory(_) => SidebarPanelKind::BotDirectory,
            SidebarPanel::Workspaces => SidebarPanelKind::Workspaces,
        }
    }

    /// Return to the default Workspace list panel from any left sidebar panel.
    pub fn open_workspaces_panel(&mut self) -> Vec<Action> {
        self.sidebar_visible = true;
        self.focus = Focus::Sidebar;
        self.mode = InputMode::Normal;
        self.sidebar_panel = SidebarPanel::Workspaces;
        Vec::new()
    }

    pub fn is_bot_directory_open(&self) -> bool {
        matches!(self.sidebar_panel, SidebarPanel::BotDirectory(_))
    }

    pub fn is_history_open(&self) -> bool {
        matches!(self.sidebar_panel, SidebarPanel::History(_))
    }

    pub fn is_schedules_open(&self) -> bool {
        matches!(self.sidebar_panel, SidebarPanel::Schedules(_))
    }

    pub fn close_bot_directory(&mut self) {
        if self.is_bot_directory_open() {
            self.sidebar_panel = SidebarPanel::Workspaces;
        }
    }

    pub fn close_history_panel(&mut self) {
        if self.is_history_open() {
            self.sidebar_panel = SidebarPanel::Workspaces;
        }
    }

    pub fn close_schedules_panel(&mut self) {
        if self.is_schedules_open() {
            self.sidebar_panel = SidebarPanel::Workspaces;
        }
    }

    pub fn toggle_bot_directory(&mut self) -> Vec<Action> {
        if self.bot_directory().is_some() {
            self.close_bot_directory();
            Vec::new()
        } else {
            self.open_bot_directory()
        }
    }

    pub fn open_bot_directory(&mut self) -> Vec<Action> {
        self.bot_directory_generation = self.bot_directory_generation.wrapping_add(1);
        let generation = self.bot_directory_generation;
        let mut dir = BotDirectoryState {
            generation,
            ..Default::default()
        };
        let mut host_order: Vec<String> = vec![LOCAL_HOST_ID.to_owned()];
        for host in &self.hosts {
            if !host_order.contains(&host.id) {
                host_order.push(host.id.clone());
            }
        }
        for workspace in &self.workspaces {
            if workspace.id == OTHER_WORKSPACE_ID {
                continue;
            }
            let host_id = effective_host_id(&workspace.host_id).to_owned();
            if !host_order.contains(&host_id) {
                host_order.push(host_id);
            }
        }
        for host_id in host_order {
            let workspace_ids: Vec<String> = self
                .workspaces
                .iter()
                .filter(|workspace| {
                    workspace.id != OTHER_WORKSPACE_ID
                        && effective_host_id(&workspace.host_id) == host_id
                })
                .map(|workspace| workspace.id.clone())
                .collect();
            if workspace_ids.is_empty() {
                continue;
            }
            if !self.supports_bot_for_host(&host_id) {
                dir.errors.push(format!(
                    "{}: 此主机不支持 Bot（需更新主机或连接支持 Bot 的 Host）",
                    self.host_display_label(&host_id)
                ));
                continue;
            }
            dir.queried_workspaces += workspace_ids.len();
            for workspace_id in workspace_ids {
                dir.pending.push_back((host_id.clone(), workspace_id));
            }
        }
        refresh_bot_directory_loading(&mut dir);
        self.sidebar_visible = true;
        self.focus = Focus::Sidebar;
        self.sidebar_panel = SidebarPanel::BotDirectory(dir);
        self.bot_directory_next_actions()
    }

    pub fn refresh_bot_directory(&mut self) -> Vec<Action> {
        self.open_bot_directory()
    }

    pub(crate) fn bot_directory_next_actions(&mut self) -> Vec<Action> {
        let mut specs = Vec::new();
        if let Some(dir) = self.bot_directory_mut() {
            let mut index = 0;
            while index < dir.pending.len() {
                let (host_id, workspace_id) = dir.pending[index].clone();
                if dir.inflight.contains_key(&host_id) {
                    index += 1;
                    continue;
                }
                dir.pending.remove(index);
                dir.inflight.insert(host_id.clone(), workspace_id.clone());
                specs.push((host_id, workspace_id));
            }
            refresh_bot_directory_loading(dir);
        }
        let generation = self.bot_directory().map_or(0, |dir| dir.generation);
        specs
            .into_iter()
            .map(|(host_id, workspace_id)| {
                let params = json!({ "workspaceId": workspace_id.clone() });
                let kind = RequestKind::BotDirectoryGet {
                    workspace_id,
                    generation,
                };
                self.bot_request_action_kind(&host_id, BOT_GET_METHOD, params, kind)
            })
            .collect()
    }

    pub fn move_bot_directory_selection(&mut self, delta: isize) {
        if let Some(dir) = self.bot_directory_mut() {
            let mut list = ListState::new(dir.selected);
            list.move_clamped(delta, dir.rows.len());
            dir.selected = list.selected;
        }
    }

    pub fn bot_directory_home(&mut self) {
        if let Some(dir) = self.bot_directory_mut() {
            let mut list = ListState::new(dir.selected);
            list.home();
            dir.selected = list.selected;
        }
    }

    pub fn bot_directory_end(&mut self) {
        if let Some(dir) = self.bot_directory_mut() {
            let mut list = ListState::new(dir.selected);
            list.end(dir.rows.len());
            dir.selected = list.selected;
        }
    }

    pub fn select_bot_directory_entry(&mut self, index: usize) -> Vec<Action> {
        let Some(dir) = self.bot_directory_mut() else {
            return Vec::new();
        };
        if index >= dir.rows.len() {
            return Vec::new();
        }
        let mut list = ListState::new(dir.selected);
        list.select_clamped(index, dir.rows.len());
        dir.selected = list.selected;
        self.open_selected_bot_directory_entry()
    }

    pub fn open_selected_bot_directory_entry(&mut self) -> Vec<Action> {
        let workspace_id = self
            .bot_directory()
            .and_then(|dir| dir.rows.get(dir.selected))
            .map(|entry| entry.workspace_id.clone());
        let Some(workspace_id) = workspace_id else {
            return Vec::new();
        };
        let mut actions = self.select_workspace(workspace_id);
        actions.extend(self.open_bot_tab());
        actions
    }

    pub(crate) fn handle_bot_directory_get_result(
        &mut self,
        host_id: &str,
        result: &Value,
        context: Option<&PendingRequest>,
    ) -> Vec<Action> {
        let host_id = effective_host_id(host_id).to_owned();
        let stale_generation = context
            .and_then(|ctx| match &ctx.kind {
                RequestKind::BotDirectoryGet { generation, .. } => Some(*generation),
                _ => None,
            })
            .is_some_and(|generation| {
                self.bot_directory()
                    .is_some_and(|dir| dir.generation != generation)
            });
        if stale_generation {
            return Vec::new();
        }
        let context_workspace = context.and_then(|ctx| ctx.workspace_id.clone());
        let workspace_id = self.bot_directory_mut().and_then(|dir| {
            if let Some(workspace_id) = context_workspace {
                if dir.inflight.get(&host_id) == Some(&workspace_id) {
                    dir.inflight.remove(&host_id)
                } else {
                    None
                }
            } else {
                dir.inflight.remove(&host_id)
            }
        });
        let bot = result
            .get("bot")
            .filter(|bot| bot.is_object())
            .and_then(BotView::from_value);
        let Some(workspace_id) = workspace_id else {
            return self.bot_directory_next_actions();
        };
        let workspace = self
            .workspaces
            .iter()
            .find(|workspace| workspace.id == workspace_id)
            .cloned();
        let host_label = self.host_display_label(&host_id);
        let has_bot = bot.is_some();
        let entry = bot.map(|bot| BotDirectoryEntry {
            host_id: host_id.clone(),
            host_label,
            workspace_title: workspace
                .as_ref()
                .map(|workspace| workspace.display_name().to_owned())
                .unwrap_or_else(|| workspace_id.clone()),
            workspace_id: workspace_id.clone(),
            bot,
            activity_at: None,
            activity_pending: 0,
        });
        if let Some(dir) = self.bot_directory_mut() {
            if let Some(entry) = entry {
                dir.rows.push(entry);
                sort_bot_directory_rows(dir);
            }
            refresh_bot_directory_loading(dir);
        }
        let mut actions = self.bot_directory_next_actions();
        if has_bot {
            actions.extend(self.bot_directory_activity_actions(&host_id, &workspace_id));
            if let Some(dir) = self.bot_directory_mut() {
                refresh_bot_directory_loading(dir);
            }
        }
        actions
    }

    /// Queue the per-Workspace activity lookups (`bot.conversation.list` and
    /// `bot.ticket.list`) supported by the host. Missing capabilities simply
    /// skip that source so old daemons fall back to the stable metadata sort.
    fn bot_directory_activity_actions(
        &mut self,
        host_id: &str,
        workspace_id: &str,
    ) -> Vec<Action> {
        let host_id = effective_host_id(host_id).to_owned();
        let Some(generation) = self.bot_directory().map(|dir| dir.generation) else {
            return Vec::new();
        };
        let mut requests: Vec<(&'static str, Value, RequestKind)> = Vec::new();
        if self.bot_host_supports(&host_id, BOT_CONVERSATION_LIST_METHOD) {
            requests.push((
                BOT_CONVERSATION_LIST_METHOD,
                json!({ "workspaceId": workspace_id }),
                RequestKind::BotDirectoryConversations {
                    workspace_id: workspace_id.to_owned(),
                    generation,
                },
            ));
        }
        if self.bot_host_supports(&host_id, BOT_TICKET_LIST_METHOD) {
            requests.push((
                BOT_TICKET_LIST_METHOD,
                json!({
                    "workspaceId": workspace_id,
                    "includeClosed": true,
                    "limit": BOT_TICKET_WITH_CLOSED_LIMIT,
                }),
                RequestKind::BotDirectoryTickets {
                    workspace_id: workspace_id.to_owned(),
                    generation,
                },
            ));
        }
        if requests.is_empty() {
            return Vec::new();
        }
        let Some(entry) = self.bot_directory_mut().and_then(|dir| {
            dir.rows
                .iter_mut()
                .find(|entry| entry.host_id == host_id && entry.workspace_id == workspace_id)
        }) else {
            return Vec::new();
        };
        entry.activity_pending = entry.activity_pending.saturating_add(requests.len());
        requests
            .into_iter()
            .map(|(method, params, kind)| {
                self.bot_request_action_kind(&host_id, method, params, kind)
            })
            .collect()
    }

    fn finish_bot_directory_activity(
        &mut self,
        host_id: &str,
        workspace_id: &str,
        generation: u64,
        latest: Option<String>,
    ) {
        let host_id = effective_host_id(host_id);
        let Some(dir) = self.bot_directory_mut() else {
            return;
        };
        if dir.generation != generation {
            return;
        }
        let Some(entry) = dir
            .rows
            .iter_mut()
            .find(|entry| entry.host_id == host_id && entry.workspace_id == workspace_id)
        else {
            return;
        };
        if entry.activity_pending == 0 {
            return;
        }
        entry.activity_pending -= 1;
        if let Some(latest) = latest {
            entry.activity_at =
                crate::bot::merge_activity_timestamp(entry.activity_at.as_deref(), &latest);
        }
        sort_bot_directory_rows(dir);
        refresh_bot_directory_loading(dir);
    }

    pub(crate) fn handle_bot_directory_activity_result(
        &mut self,
        host_id: &str,
        method: &str,
        result: &Value,
        context: Option<&PendingRequest>,
    ) -> Option<Vec<Action>> {
        let kind = context.map(|ctx| &ctx.kind)?;
        match (method, kind) {
            (
                BOT_CONVERSATION_LIST_METHOD,
                RequestKind::BotDirectoryConversations {
                    workspace_id,
                    generation,
                },
            ) => {
                let latest = crate::bot::latest_conversation_activity(result);
                self.finish_bot_directory_activity(host_id, workspace_id, *generation, latest);
                Some(Vec::new())
            }
            (
                BOT_TICKET_LIST_METHOD,
                RequestKind::BotDirectoryTickets {
                    workspace_id,
                    generation,
                },
            ) => {
                let latest = crate::bot::latest_ticket_activity(result);
                self.finish_bot_directory_activity(host_id, workspace_id, *generation, latest);
                Some(Vec::new())
            }
            _ => None,
        }
    }

    pub fn refresh_bot_modal(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if !modal.supported {
            return Vec::new();
        }
        modal.error = None;
        modal.loading = modal.bot.is_none();
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        let params = json!({ "workspaceId": workspace_id.clone() });
        let kind = RequestKind::BotTab { workspace_id };
        vec![self.bot_request_action_kind(&host_id, BOT_GET_METHOD, params, kind)]
    }

    pub fn open_bot_settings(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if modal.view != BotPane::Settings {
            modal.scroll = 0;
            modal.follow = false;
        }
        modal.view = BotPane::Settings;
        modal.error = None;
        modal.wake_scope_error = None;
        modal.wake_scope_focused = false;
        modal.previous_view = BotPane::Settings;
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        let bot_exists = modal.bot.is_some();
        if !bot_exists {
            return self.open_bot_editor(false);
        }
        let mut actions = Vec::new();
        if self.bot_host_supports(&host_id, BOT_CHANNEL_LIST_METHOD) {
            actions.push(self.bot_request_action(
                &host_id,
                BOT_CHANNEL_LIST_METHOD,
                json!({ "workspaceId": workspace_id }),
            ));
        }
        if self.bot_host_supports(&host_id, BOT_MEMORY_GET_METHOD) {
            actions.push(self.bot_request_action(
                &host_id,
                BOT_MEMORY_GET_METHOD,
                json!({ "workspaceId": workspace_id }),
            ));
        }
        if self.bot_supports_tickets(&host_id) {
            let include_closed = self
                .bot_tabs
                .get(&workspace_id)
                .is_some_and(|modal| modal.tickets.include_closed);
            let tick = self.animation_tick;
            if let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
                modal.tickets.loading = true;
                modal.tickets.last_list_poll_tick = tick;
            }
            actions.push(self.bot_ticket_list_action(&host_id, &workspace_id, include_closed));
        }
        actions
    }

    pub fn open_bot_chat(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.view = BotPane::Chat;
            modal.error = None;
        }
    }

    /// Request the hidden Bot session Agent snapshot via `agent.get.request`.
    /// The response is routed back to the matching Bot tab and never inserted
    /// into the public `agents` list.
    pub(crate) fn bot_session_snapshot_action(&mut self, workspace_id: &str) -> Option<Action> {
        let host_id = {
            let modal = self.bot_tabs.get(workspace_id)?;
            if !Self::bot_session_started(modal) {
                return None;
            }
            effective_host_id(&modal.host_id).to_owned()
        };
        if !self.bot_host_supports(&host_id, "agent.get.request") {
            return None;
        }
        let session_id = self
            .bot_tabs
            .get(workspace_id)?
            .conversation
            .as_ref()?
            .session_agent_id
            .clone()?;
        let kind = RequestKind::BotSessionSnapshot {
            workspace_id: workspace_id.to_owned(),
        };
        Some(self.bot_request_action_kind(
            &host_id,
            "agent.get.request",
            json!({ "agentId": session_id }),
            kind,
        ))
    }

    pub(crate) fn open_bot_editor(&mut self, editing: bool) -> Vec<Action> {
        let Some(workspace_id) = self.selected_bot_workspace().map(str::to_owned) else {
            return Vec::new();
        };
        self.open_bot_editor_for(&workspace_id, editing)
    }

    pub(crate) fn open_bot_editor_for(&mut self, workspace_id: &str, editing: bool) -> Vec<Action> {
        let host_id = self
            .bot_tabs
            .get(workspace_id)
            .map(|modal| effective_host_id(&modal.host_id).to_owned())
            .unwrap_or_else(|| LOCAL_HOST_ID.to_owned());
        let bot_execution = self
            .bot_tabs
            .get(workspace_id)
            .and_then(|modal| modal.bot.as_ref().map(|bot| bot.execution.clone()));
        let selection = if editing {
            bot_execution.map(|execution| (execution.provider, execution.model))
        } else if self.is_bot_tab_active() {
            self.last_agent_selection.clone()
        } else {
            self.current_agent()
                .map(|agent| (agent.provider.clone(), agent.model.clone()))
                .filter(|(provider, _)| !provider.trim().is_empty())
                .or_else(|| self.last_agent_selection.clone())
        };
        let desired_provider = selection
            .as_ref()
            .map(|(provider, _)| provider.clone())
            .unwrap_or_default();
        let requested_model = selection.and_then(|(_, model)| model).unwrap_or_default();
        let cache_key = self.bot_catalog_cache_key(&host_id);
        let cached_providers = self
            .bot_catalog_cache
            .providers
            .get(&cache_key)
            .cloned()
            .unwrap_or_default();
        let cached_models = self
            .bot_catalog_cache
            .models
            .get(&cache_key)
            .cloned()
            .unwrap_or_default();
        let mut editor = BotEditor {
            selector: ModelSelectorState {
                providers_loading: true,
                desired_provider: desired_provider.clone(),
                desired_model: requested_model.clone(),
                ..Default::default()
            },
            editing,
            ..Default::default()
        };
        let mut actions = Vec::new();
        if !cached_providers.is_empty() {
            let (selected_models, extra_models) =
                reconcile_bot_self_editor_providers(&mut editor, &cached_providers, &cached_models);
            if let Some(provider) = selected_models {
                actions.push(self.bot_fetch_models_action(&host_id, provider));
            }
            for provider in extra_models {
                actions.push(self.bot_fetch_models_action(&host_id, provider));
            }
        } else {
            let cached = cached_models.get(&desired_provider).cloned().unwrap_or_default();
            let model_idx = cached
                .iter()
                .position(|model| model.id == requested_model)
                .unwrap_or(0);
            let models_loading = !desired_provider.is_empty() && cached.is_empty();
            editor.desired_model = cached
                .get(model_idx)
                .map(|model| model.id.clone())
                .unwrap_or(requested_model);
            editor.models = cached;
            editor.model_idx = model_idx;
            editor.models_loading = models_loading;
            actions.push(self.bot_fetch_providers_action(&host_id));
            if models_loading {
                actions.push(self.bot_fetch_models_action(&host_id, desired_provider));
            }
        }
        if let Some(modal) = self.bot_tabs.get_mut(workspace_id) {
            modal.view = BotPane::Setup;
            modal.previous_view = BotPane::Setup;
            modal.error = None;
            modal.editor = Some(editor);
        }
        actions
    }

    pub fn open_bot_model_editor(&mut self) -> Vec<Action> {
        self.open_bot_editor(true)
    }

    pub fn open_bot_memory_edit(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        modal.view = BotPane::MemoryEdit;
        modal.error = None;
        modal.scroll = 0;
        modal.follow = true;
        if let Some((text, _)) = &modal.memory {
            modal.memory_draft.set_text(text.clone());
            Vec::new()
        } else {
            let host_id = modal.host_id.clone();
            let workspace_id = modal.workspace_id.clone();
            if self.bot_host_supports(&host_id, BOT_MEMORY_GET_METHOD) {
                vec![self.bot_request_action(
                    &host_id,
                    BOT_MEMORY_GET_METHOD,
                    json!({ "workspaceId": workspace_id }),
                )]
            } else {
                Vec::new()
            }
        }
    }

    pub fn save_bot_memory(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some((_, revision)) = modal.memory.clone() else {
            modal.error = Some("记忆尚未加载".to_owned());
            return Vec::new();
        };
        let text = modal.memory_draft.text().to_owned();
        if text.len() > 32 * 1024 {
            modal.error = Some("记忆不能超过 32 KiB".to_owned());
            return Vec::new();
        }
        modal.pending = true;
        modal.error = None;
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        vec![self.bot_request_action(
            &host_id,
            BOT_MEMORY_UPDATE_METHOD,
            json!({
                "workspaceId": workspace_id,
                "text": text,
                "expected": revision,
            }),
        )]
    }

    pub fn open_bot_confirm_reset(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.previous_view = modal.view;
            modal.view = BotPane::ConfirmReset;
            modal.error = None;
        }
    }

    pub fn open_bot_confirm_remove(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.previous_view = modal.view;
            modal.view = BotPane::ConfirmRemove;
            modal.error = None;
        }
    }

    pub fn bot_confirm_back(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            let previous = modal.previous_view;
            modal.view = match previous {
                BotPane::ConfirmRemove | BotPane::ConfirmReset => BotPane::Settings,
                other => other,
            };
            modal.error = None;
        }
    }

    pub fn confirm_bot_reset(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        if modal.active_turn().is_some() {
            if let Some(modal) = self.active_bot_mut() {
                modal.error = Some("Bot 正在运行，无法重置对话".to_owned());
            }
            return Vec::new();
        }
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        let conversation_id = modal.conversation.as_ref().map(|c| c.id.clone());
        let params = if self.bot_host_supports(&host_id, BOT_CONTEXT_RESET_METHOD) {
            (
                BOT_CONTEXT_RESET_METHOD,
                json!({ "workspaceId": workspace_id }),
            )
        } else if let Some(conversation_id) = conversation_id {
            (
                BOT_CONVERSATION_RESET_METHOD,
                json!({ "workspaceId": workspace_id, "conversationId": conversation_id }),
            )
        } else {
            if let Some(modal) = self.active_bot_mut() {
                modal.error = Some("没有可重置的 Bot 对话".to_owned());
            }
            return Vec::new();
        };
        if let Some(modal) = self.active_bot_mut() {
            modal.pending = true;
            modal.error = None;
        }
        vec![self.bot_request_action(&host_id, params.0, params.1)]
    }

    pub fn confirm_bot_remove(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        modal.pending = true;
        modal.error = None;
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        vec![self.bot_request_action(
            &host_id,
            BOT_REMOVE_METHOD,
            json!({ "workspaceId": workspace_id }),
        )]
    }

    pub fn toggle_bot_pause(&mut self) -> Vec<Action> {
        let Some(host_id) = self.active_bot().map(|modal| modal.host_id.clone()) else {
            return Vec::new();
        };
        let supported = self.bot_supports_pause_toggle(&host_id);
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some(bot) = &modal.bot else {
            return Vec::new();
        };
        if !supported {
            modal.error = Some("此主机不支持开启/关闭 Bot，请升级 aitd".to_owned());
            return Vec::new();
        }
        let method = if bot.state.is_active() {
            BOT_PAUSE_METHOD
        } else if bot.state.is_paused() {
            BOT_RESUME_METHOD
        } else {
            return Vec::new();
        };
        let workspace_id = modal.workspace_id.clone();
        modal.pending = true;
        modal.error = None;
        vec![self.bot_request_action(&host_id, method, json!({ "workspaceId": workspace_id }))]
    }

    pub fn cancel_bot_turn(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        let Some(turn_id) = modal.active_turn().map(|turn| turn.id.clone()) else {
            modal.error = Some("当前没有运行中的 Bot 回合".to_owned());
            return Vec::new();
        };
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        modal.error = None;
        vec![self.bot_request_action(
            &host_id,
            BOT_TURN_CANCEL_METHOD,
            json!({ "workspaceId": workspace_id, "turnId": turn_id }),
        )]
    }

    pub(crate) fn send_bot_text(&mut self, text: String) -> Vec<Action> {
        self.send_bot_text_with_behavior(text, false)
    }

    pub(crate) fn send_bot_text_with_behavior(
        &mut self,
        text: String,
        queued: bool,
    ) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some(bot) = &modal.bot else {
            modal.error = Some("请先设置 Bot".to_owned());
            return Vec::new();
        };
        if !bot.state.is_active() {
            modal.error =
                Some("Bot 已关闭（暂停）；请到 Bot 设置点击「开启 Bot」或按 Space 恢复".to_owned());
            return Vec::new();
        }
        if text.trim().is_empty() {
            return Vec::new();
        }
        if text.len() > 16 * 1024 {
            modal.error = Some("消息不能超过 16 KiB".to_owned());
            return Vec::new();
        }
        let Some(conversation_id) = modal.conversation.as_ref().map(|c| c.id.clone()) else {
            modal.error = Some("Bot 对话尚未就绪，请稍候".to_owned());
            return Vec::new();
        };
        if modal.message_id.is_none() || modal.pending_send_text.as_deref() != Some(text.as_str()) {
            modal.message_id = Some(uuid::Uuid::new_v4().to_string());
            modal.pending_send_text = Some(text.clone());
            modal.pending_send_at = Some(chrono::Utc::now().to_rfc3339());
        }
        let message_id = modal.message_id.clone().unwrap_or_default();
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        modal.pending = true;
        modal.error = None;
        modal.pending_send_queued = queued;
        self.status_message = if queued {
            "Message queued".to_owned()
        } else {
            "Sending message…".to_owned()
        };
        vec![self.bot_request_action(
            &host_id,
            BOT_MESSAGE_SEND_METHOD,
            json!({
                "workspaceId": workspace_id,
                "conversationId": conversation_id,
                "messageId": message_id,
                "text": text,
            }),
        )]
    }

    pub fn send_bot_message(&mut self) -> Vec<Action> {
        self.send_bot_message_with_behavior(false)
    }

    pub(crate) fn send_bot_message_with_behavior(&mut self, queued: bool) -> Vec<Action> {
        if !self.draft_attachments.is_empty() {
            self.status_message = "Bot 消息暂不支持附件".to_owned();
            return Vec::new();
        }
        let text = self.composer.text().to_owned();
        if text.trim().is_empty() {
            self.status_message = "Empty message not sent".to_owned();
            return Vec::new();
        }
        let actions = self.send_bot_text_with_behavior(text, queued);
        if !actions.is_empty() {
            self.composer.take();
            self.reset_composer_autocomplete_ui();
        }
        actions
    }

    pub(crate) fn restore_tab_text(&mut self, tab_id: &str, text: String) {
        if self.selected_agent.as_deref() == Some(tab_id) {
            self.composer.set_text(text);
            return;
        }
        let draft = self
            .agent_drafts
            .entry(tab_id.to_owned())
            .or_insert(AgentDraft {
                composer: Composer::default(),
                attachments: Vec::new(),
            });
        draft.composer.set_text(text);
    }

    pub fn bot_editor_cycle_field(&mut self, backwards: bool) {
        let Some((host_id, editing)) = self.active_bot().and_then(|modal| {
            modal
                .editor
                .as_ref()
                .map(|editor| (modal.host_id.clone(), editor.editing))
        }) else {
            return;
        };
        let has_wake_scope = !editing && self.bot_supports_notifications(&host_id);
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.field = match (editor.field, backwards, has_wake_scope) {
                (BotEditorField::Provider, false, _) => BotEditorField::Model,
                (BotEditorField::Provider, true, true) => BotEditorField::WakeScope,
                (BotEditorField::Provider, true, false) => BotEditorField::Search,
                (BotEditorField::Model, false, _) => BotEditorField::Search,
                (BotEditorField::Model, true, _) => BotEditorField::Provider,
                (BotEditorField::Search, false, true) => BotEditorField::WakeScope,
                (BotEditorField::Search, false, false) => BotEditorField::Provider,
                (BotEditorField::Search, true, _) => BotEditorField::Model,
                (BotEditorField::WakeScope, false, _) => BotEditorField::Provider,
                (BotEditorField::WakeScope, true, _) => BotEditorField::Search,
            };
        }
    }

    pub fn bot_editor_set_wake_scope(&mut self, scope: BotWakeScope) {
        let Some((host_id, editing)) = self.active_bot().and_then(|modal| {
            modal
                .editor
                .as_ref()
                .map(|editor| (modal.host_id.clone(), editor.editing))
        }) else {
            return;
        };
        if editing || !self.bot_supports_notifications(&host_id) {
            return;
        }
        if let Some(modal) = self.active_bot_mut()
            && !modal.pending
            && let Some(editor) = &mut modal.editor
        {
            editor.field = BotEditorField::WakeScope;
            editor.wake_scope = scope;
            editor.error = None;
        }
    }

    pub fn bot_editor_toggle_wake_scope(&mut self) {
        let current = self
            .active_bot()
            .and_then(|modal| modal.editor.as_ref())
            .map(|editor| editor.wake_scope);
        if let Some(current) = current {
            self.bot_editor_set_wake_scope(current.toggled());
        }
    }

    /// Update the active Bot's notification wake scope via `bot.update.request`.
    /// Only sends `{ workspaceId, wakeScope }` (omitting `execution`, per ait's
    /// `BotNotificationSettings` and ADR-271) when gated by both capability
    /// (`bot.notifications.list.request`) and `bot.wake_scope.is_some()`.
    pub fn set_bot_wake_scope(&mut self, next: BotWakeScope) -> Vec<Action> {
        let Some((host_id, workspace_id, pending, wake_pending, bot)) = self.active_bot().map(|m| {
            (
                m.host_id.clone(),
                m.workspace_id.clone(),
                m.pending,
                m.wake_scope_pending,
                m.bot.clone(),
            )
        }) else {
            return Vec::new();
        };
        if pending || wake_pending.is_some() {
            self.status_message = "正在保存通知唤醒范围，请稍候".to_owned();
            return Vec::new();
        }
        let Some(bot) = bot else {
            return Vec::new();
        };
        if bot.state.is_retired() {
            if let Some(modal) = self.active_bot_mut() {
                modal.wake_scope_error = Some("Bot 已移除，无法修改通知唤醒范围".to_owned());
            }
            return Vec::new();
        }
        if !self.bot_can_edit_wake_scope(&host_id, &bot) {
            let reason = if bot.wake_scope.is_none() {
                "此主机未返回通知唤醒范围设置".to_owned()
            } else {
                "此主机不支持修改通知唤醒范围".to_owned()
            };
            self.status_message = reason.clone();
            if let Some(modal) = self.active_bot_mut() {
                modal.wake_scope_error = Some(reason);
            }
            return Vec::new();
        }
        if bot.wake_scope.as_deref() == Some(next.as_str()) {
            if let Some(modal) = self.active_bot_mut() {
                modal.wake_scope_error = None;
            }
            return Vec::new();
        }
        if let Some(modal) = self.active_bot_mut() {
            modal.wake_scope_pending = Some(next);
            modal.wake_scope_error = None;
        }
        self.status_message = "正在保存通知唤醒范围…".to_owned();
        let kind = RequestKind::BotWakeScopeUpdate {
            workspace_id: workspace_id.clone(),
        };
        vec![self.bot_request_action_kind(
            &host_id,
            BOT_UPDATE_METHOD,
            json!({
                "workspaceId": workspace_id,
                "wakeScope": next.as_str(),
            }),
            kind,
        )]
    }

    pub fn toggle_bot_wake_scope(&mut self) -> Vec<Action> {
        let current = self
            .active_bot()
            .and_then(|modal| modal.bot.as_ref())
            .and_then(|bot| bot.wake_scope.as_deref())
            .and_then(BotWakeScope::parse)
            .unwrap_or(BotWakeScope::Own);
        self.set_bot_wake_scope(current.toggled())
    }

    pub fn bot_editor_focus_search(&mut self) {
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.field = BotEditorField::Search;
        }
    }

    pub fn bot_editor_search_push(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.push_search_char(ch);
        }
    }

    pub fn bot_editor_search_paste(&mut self, text: &str) {
        let cleaned: String = text.chars().filter(|ch| !ch.is_control()).collect();
        if cleaned.is_empty() {
            return;
        }
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.paste_search(&cleaned);
        }
    }

    pub fn bot_editor_search_backspace(&mut self) {
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.backspace_search();
        }
    }

    pub fn bot_editor_search_clear(&mut self) {
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.clear_search();
        }
    }

    pub fn bot_editor_move_search(&mut self, delta: isize) {
        let Some(host_id) = self
            .active_bot()
            .map(|modal| effective_host_id(&modal.host_id).to_owned())
        else {
            return;
        };
        let models = self.bot_catalog_models_for_host(&host_id);
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = modal.editor.as_mut()
        {
            let count = editor.global_matches(&models).len();
            editor.move_search(delta, count);
        }
    }

    pub fn bot_editor_move_search_page(&mut self, delta: isize) {
        let Some(host_id) = self
            .active_bot()
            .map(|modal| effective_host_id(&modal.host_id).to_owned())
        else {
            return;
        };
        let models = self.bot_catalog_models_for_host(&host_id);
        if let Some(modal) = self.active_bot_mut()
            && let Some(editor) = modal.editor.as_mut()
        {
            let count = editor.global_matches(&models).len();
            editor.move_search_page(delta, count);
        }
    }

    pub fn bot_editor_choose_search_match(&mut self) -> Vec<Action> {
        if self.active_bot().is_some_and(|modal| modal.pending) {
            return Vec::new();
        }
        let Some(host_id) = self
            .active_bot()
            .map(|modal| effective_host_id(&modal.host_id).to_owned())
        else {
            return Vec::new();
        };
        let cached_models = self.bot_catalog_models_for_host(&host_id);
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        let Some(editor) = modal.editor.as_mut() else {
            return Vec::new();
        };
        let matches = editor.global_matches(&cached_models);
        if matches.is_empty() {
            return Vec::new();
        }
        let idx = editor.search_idx.min(matches.len() - 1);
        let (provider, model) = matches[idx].clone();
        let Some(provider_idx) = editor
            .providers
            .iter()
            .position(|p| p.provider == provider && p.available)
        else {
            return Vec::new();
        };
        let models = cached_models.get(&provider).cloned().unwrap_or_default();
        let model_idx = models.iter().position(|m| m.id == model.id).unwrap_or(0);
        editor.provider_idx = provider_idx;
        editor.desired_provider = provider;
        editor.models = models;
        editor.model_idx = model_idx;
        editor.desired_model = editor
            .models
            .get(model_idx)
            .map(|m| m.id.clone())
            .unwrap_or_else(|| model.id.clone());
        editor.models_loading = false;
        editor.error = None;
        editor.field = BotEditorField::Model;
        editor.search_idx = 0;
        editor.search_filter.clear();
        Vec::new()
    }

    pub fn bot_editor_move_provider(&mut self, delta: isize) -> Vec<Action> {
        self.bot_editor_move_provider_by(delta, true)
    }

    pub fn bot_editor_move_provider_page(&mut self, delta: isize) -> Vec<Action> {
        self.bot_editor_move_provider_by(delta, false)
    }

    pub(crate) fn bot_editor_move_provider_by(&mut self, delta: isize, wrap: bool) -> Vec<Action> {
        let Some(modal) = self.active_bot() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some(editor) = &modal.editor else {
            return Vec::new();
        };
        if editor.providers.is_empty() {
            return Vec::new();
        }
        let len = editor.providers.len();
        let next = if wrap {
            (editor.provider_idx as isize + delta).rem_euclid(len as isize) as usize
        } else {
            page_selection(editor.provider_idx, delta, len)
        };
        if next == editor.provider_idx {
            return Vec::new();
        }
        self.bot_editor_switch_provider_to(next)
    }

    pub fn bot_editor_select_provider(&mut self, index: usize) -> Vec<Action> {
        let Some(modal) = self.active_bot_mut() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some(editor) = &mut modal.editor else {
            return Vec::new();
        };
        if index >= editor.providers.len() {
            return Vec::new();
        }
        editor.field = BotEditorField::Provider;
        editor.error = None;
        if index == editor.provider_idx {
            return Vec::new();
        }
        self.bot_editor_switch_provider_to(index)
    }

    pub(crate) fn bot_editor_switch_provider_to(&mut self, next_idx: usize) -> Vec<Action> {
        let Some(host_id) = self
            .active_bot()
            .map(|modal| effective_host_id(&modal.host_id).to_owned())
        else {
            return Vec::new();
        };
        let cache_key = self.bot_catalog_cache_key(&host_id);
        let cached_models = self
            .bot_catalog_cache
            .models
            .get(&cache_key)
            .cloned()
            .unwrap_or_default();
        let need_models = {
            let Some(modal) = self.active_bot_mut() else {
                return Vec::new();
            };
            let Some(editor) = modal.editor.as_mut() else {
                return Vec::new();
            };
            if next_idx >= editor.providers.len() {
                return Vec::new();
            }
            editor.error = None;
            apply_bot_self_editor_provider_selection(editor, next_idx, &cached_models)
        };
        need_models
            .map(|provider| vec![self.bot_fetch_models_action(&host_id, provider)])
            .unwrap_or_default()
    }

    pub fn bot_editor_move_model(&mut self, delta: isize) {
        self.bot_editor_move_model_by(delta, true);
    }

    pub fn bot_editor_move_model_page(&mut self, delta: isize) {
        self.bot_editor_move_model_by(delta, false);
    }

    pub(crate) fn bot_editor_move_model_by(&mut self, delta: isize, wrap: bool) {
        let Some(modal) = self.active_bot_mut() else {
            return;
        };
        if modal.pending {
            return;
        }
        let Some(editor) = modal.editor.as_mut() else {
            return;
        };
        if editor.models.is_empty() {
            return;
        }
        let len = editor.models.len();
        editor.model_idx = if wrap {
            (editor.model_idx as isize + delta).rem_euclid(len as isize) as usize
        } else {
            page_selection(editor.model_idx, delta, len)
        };
        editor.desired_model = editor
            .selected_model()
            .map(|model| model.id.clone())
            .unwrap_or_default();
        editor.error = None;
    }

    pub fn bot_editor_select_model(&mut self, index: usize) {
        if let Some(modal) = self.active_bot_mut()
            && !modal.pending
            && let Some(editor) = &mut modal.editor
        {
            if index >= editor.models.len() {
                return;
            }
            editor.field = BotEditorField::Model;
            editor.error = None;
            if index != editor.model_idx {
                editor.model_idx = index;
                editor.desired_model = editor
                    .models
                    .get(index)
                    .map(|model| model.id.clone())
                    .unwrap_or_default();
            }
        }
    }

    pub fn bot_editor_submit(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some(editor) = &modal.editor else {
            return Vec::new();
        };
        if editor.models_loading {
            if let Some(modal) = self.active_bot_mut()
                && let Some(editor) = &mut modal.editor
            {
                editor.error = Some("模型列表仍在加载…".to_owned());
            }
            return Vec::new();
        }
        let Some(provider) = editor.selected_provider().filter(|p| p.available) else {
            if let Some(modal) = self.active_bot_mut()
                && let Some(editor) = &mut modal.editor
            {
                editor.error = Some("请选择可用的 Provider".to_owned());
            }
            return Vec::new();
        };
        let provider_name = provider.provider.clone();
        let model = editor.selected_model().map(|model| model.id.clone());
        let editing = editor.editing;
        let wake_scope = editor.wake_scope;
        let existing_mode = if editing {
            modal
                .bot
                .as_ref()
                .filter(|bot| bot.execution.provider == provider_name)
                .map(|bot| {
                    (
                        bot.execution.mode_id.clone(),
                        bot.execution.thinking.clone(),
                    )
                })
        } else {
            None
        };
        let (mode_id, thinking) = existing_mode.unwrap_or((None, None));
        let execution = BotExecution {
            provider: provider_name,
            model,
            mode_id,
            thinking,
        };
        let host_id = modal.host_id.clone();
        let workspace_id = modal.workspace_id.clone();
        let include_wake_scope = !editing && self.bot_supports_notifications(&host_id);
        if let Some(modal) = self.active_bot_mut() {
            modal.pending = true;
            modal.error = None;
            if let Some(editor) = &mut modal.editor {
                editor.error = None;
            }
        }
        let (method, params) = if editing {
            (
                BOT_UPDATE_METHOD,
                json!({ "workspaceId": workspace_id, "execution": execution.to_value() }),
            )
        } else {
            let mut params = json!({
                "workspaceId": workspace_id,
                "execution": execution.to_value(),
            });
            if include_wake_scope {
                params["wakeScope"] = json!(wake_scope.as_str());
            }
            (BOT_SETUP_METHOD, params)
        };
        self.status_message = if editing {
            "保存 Bot 设置…".to_owned()
        } else {
            "创建 Bot…".to_owned()
        };
        vec![self.bot_request_action(&host_id, method, params)]
    }

    pub fn bot_scroll(&mut self, delta: isize) {
        if let Some(modal) = self.active_bot_mut() {
            match modal.view {
                BotPane::Tickets => {
                    let step = if delta > 0 {
                        1
                    } else if delta < 0 {
                        -1
                    } else {
                        0
                    };
                    let len = modal.tickets.summaries.len();
                    if len == 0 {
                        modal.tickets.selected = 0;
                    } else {
                        let next =
                            (modal.tickets.selected as isize + step).clamp(0, (len - 1) as isize);
                        modal.tickets.selected = next as usize;
                    }
                }
                BotPane::TicketDetail => {
                    if delta < 0 {
                        modal.tickets.detail_scroll = modal
                            .tickets
                            .detail_scroll
                            .saturating_sub((-delta) as usize);
                    } else if delta > 0 {
                        modal.tickets.detail_scroll =
                            modal.tickets.detail_scroll.saturating_add(delta as usize);
                    }
                }
                _ => {
                    if delta < 0 {
                        modal.follow = false;
                        modal.scroll = modal.scroll.saturating_sub((-delta) as usize);
                    } else if delta > 0 {
                        modal.scroll = modal.scroll.saturating_add(delta as usize);
                        if modal.view == BotPane::Chat && modal.total_lines > 0 {
                            let max_scroll =
                                modal.total_lines.saturating_sub(modal.viewport_height);
                            modal.scroll = modal.scroll.min(max_scroll);
                            if modal.scroll >= max_scroll {
                                modal.follow = true;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Select the next/previous visible logical Bot Chat entry and scroll the
    /// viewport so the selected entry stays visible.
    pub fn bot_cycle_entry(&mut self, delta: isize) -> bool {
        let Some(modal) = self.active_bot() else {
            return false;
        };
        if modal.view != BotPane::Chat {
            return false;
        }
        let mode = self.timeline_mode;
        let rows = bot_chat_rows(&modal.turns, mode, &modal.expanded_entries);
        if rows.is_empty() {
            return false;
        }
        // Visible logical entries: folded header + (when expanded) its children.
        let mut targets: Vec<(usize, Option<usize>, Option<String>)> = Vec::new();
        for row in rows {
            match row {
                BotChatRow::Collapsed {
                    start,
                    end,
                    key,
                    expanded,
                    ..
                } => {
                    targets.push((start, Some(start), Some(key)));
                    if expanded {
                        for index in start..end {
                            targets.push((index, None, None));
                        }
                    }
                }
                BotChatRow::Turn { index } => targets.push((index, None, None)),
            }
        }
        if targets.is_empty() {
            return false;
        }
        let modal = self.active_bot_mut().expect("active bot");
        let current = modal
            .selected_entry
            .and_then(|selected| {
                targets
                    .iter()
                    .position(|(anchor, collapsed, _)| {
                        *anchor == selected && *collapsed == modal.selected_collapsed
                    })
            })
            .unwrap_or(targets.len() - 1) as isize;
        let next = (current + delta).clamp(0, targets.len() as isize - 1) as usize;
        let (anchor, collapsed, collapsed_key) = targets[next].clone();
        modal.selected_entry = Some(anchor);
        modal.selected_collapsed = collapsed;
        modal.follow = false;
        let lines = if let Some(key) = collapsed_key {
            modal.collapsed_anchors.get(&key).copied()
        } else {
            modal.entry_anchors.get(&anchor).copied()
        };
        if let Some((start, count)) = lines {
            let height = modal.viewport_height.max(1);
            if start < modal.scroll {
                modal.scroll = start;
            } else if start + count > modal.scroll + height {
                modal.scroll = (start + count).saturating_sub(height);
            }
        }
        true
    }

    /// Whether the currently selected Bot Chat turn belongs to a collapsible
    /// process segment in Conversation view.
    pub fn bot_selected_collapsible(&self) -> bool {
        let Some(modal) = self.active_bot() else {
            return false;
        };
        if modal.view != BotPane::Chat || self.timeline_mode != TimelineMode::Conversation {
            return false;
        }
        let Some(selected) = modal.selected_entry else {
            return false;
        };
        bot_chat_rows(&modal.turns, self.timeline_mode, &modal.expanded_entries)
            .iter()
            .any(|row| match row {
                BotChatRow::Collapsed { start, end, .. } => {
                    modal.selected_collapsed == Some(*start)
                        || (*start <= selected && selected < *end)
                }
                BotChatRow::Turn { .. } => false,
            })
    }

    /// Toggle the collapsed process segment containing the selected Bot Chat
    /// turn (or the segment containing the given turn index).
    pub fn bot_toggle_selected_collapsible(&mut self) {
        let Some(modal) = self.active_bot() else {
            return;
        };
        if modal.view != BotPane::Chat || self.timeline_mode != TimelineMode::Conversation {
            return;
        }
        let Some(selected) = modal.selected_entry else {
            return;
        };
        let rows = bot_chat_rows(&modal.turns, self.timeline_mode, &modal.expanded_entries);
        let key = rows.into_iter().find_map(|row| match row {
            BotChatRow::Collapsed {
                start, end, key, ..
            } => {
                let header_selected = modal.selected_collapsed == Some(start);
                let child_selected = modal.selected_collapsed.is_none()
                    && start <= selected
                    && selected < end;
                (header_selected || child_selected).then_some((key, start))
            }
            BotChatRow::Turn { .. } => None,
        });
        let Some((key, anchor)) = key else {
            return;
        };
        let modal = self.active_bot_mut().expect("active bot");
        if !modal.expanded_entries.remove(&key) {
            modal.expanded_entries.insert(key);
        }
        modal.selected_entry = Some(anchor);
        modal.selected_collapsed = Some(anchor);
    }

    pub fn bot_toggle_collapsed_key(&mut self, key: &str, anchor: usize) {
        if let Some(modal) = self.active_bot_mut() {
            modal.selected_entry = Some(anchor);
            modal.selected_collapsed = Some(anchor);
            if !modal.expanded_entries.remove(key) {
                modal.expanded_entries.insert(key.to_owned());
            }
        }
    }

    pub fn bot_select_entry(&mut self, index: usize) {
        if let Some(modal) = self.active_bot_mut() {
            modal.selected_entry = Some(index);
            modal.selected_collapsed = None;
        }
    }

    pub fn bot_scroll_home(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.follow = false;
            modal.scroll = 0;
        }
    }

    pub fn bot_scroll_end(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.follow = true;
        }
    }

    pub fn poll_bot(&mut self) -> Vec<Action> {
        let mut actions = Vec::new();
        let tick = self.animation_tick;
        let host_ids: Vec<String> = self
            .bot_tabs
            .values()
            .map(|modal| effective_host_id(&modal.host_id).to_owned())
            .collect();
        let snapshot_supported: HashMap<String, bool> = host_ids
            .into_iter()
            .map(|host_id| {
                let supported = self.supports_method_for_host(&host_id, "agent.get.request");
                (host_id, supported)
            })
            .collect();
        let mut poll_specs: Vec<(String, String, Value, RequestKind)> = Vec::new();
        for modal in self.bot_tabs.values_mut() {
            if !modal.supported || modal.loading || modal.pending {
                continue;
            }
            if !modal.bot.as_ref().is_some_and(|bot| bot.state.is_active()) {
                continue;
            }
            let Some(conversation_id) = modal.conversation.as_ref().map(|c| c.id.clone()) else {
                continue;
            };
            let pending_ids: Vec<String> = modal
                .turns
                .iter()
                .filter(|turn| turn.is_pending())
                .map(|turn| turn.id.clone())
                .collect();
            let interval = if pending_ids.is_empty() { 25 } else { 8 };
            if tick.saturating_sub(modal.last_poll_tick) < interval {
                continue;
            }
            let after_sequence = modal.history_poll_after();
            let host_id = effective_host_id(&modal.host_id).to_owned();
            let workspace_id = modal.workspace_id.clone();
            modal.last_poll_tick = tick;
            for turn_id in pending_ids {
                poll_specs.push((
                    host_id.clone(),
                    BOT_TURN_GET_METHOD.to_owned(),
                    json!({ "workspaceId": workspace_id, "turnId": turn_id }),
                    RequestKind::Generic,
                ));
            }
            poll_specs.push((
                host_id.clone(),
                BOT_HISTORY_GET_METHOD.to_owned(),
                json!({
                    "workspaceId": workspace_id,
                    "conversationId": conversation_id,
                    "afterSequence": after_sequence,
                    "limit": BOT_HISTORY_PAGE,
                }),
                RequestKind::Generic,
            ));
            let session_started = {
                let Some(conversation) = modal.conversation.as_ref() else {
                    continue;
                };
                if conversation.session_agent_id.is_none() {
                    false
                } else {
                    modal.turns.iter().any(|turn| {
                        turn.generation == conversation.generation && turn.status != "queued"
                    })
                }
            };
            if session_started
                && snapshot_supported.get(&host_id).copied().unwrap_or(false)
                && tick.saturating_sub(modal.session_snapshot_poll_tick) >= interval
                && let Some(session_id) = modal
                    .conversation
                    .as_ref()
                    .and_then(|conversation| conversation.session_agent_id.clone())
            {
                modal.session_snapshot_poll_tick = tick;
                poll_specs.push((
                    host_id,
                    "agent.get.request".to_owned(),
                    json!({ "agentId": session_id }),
                    RequestKind::BotSessionSnapshot {
                        workspace_id: workspace_id.clone(),
                    },
                ));
            }
        }
        for (host_id, method, params, kind) in poll_specs {
            actions.push(self.bot_request_action_kind(&host_id, &method, params, kind));
        }
        actions.extend(self.bot_tickets_poll_tick(tick));
        actions
    }

    pub(crate) fn ordered_bot_tab_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.bot_tabs.keys().cloned().collect();
        keys.sort();
        if let Some(active) = self
            .selected_bot_workspace()
            .filter(|key| self.bot_tabs.contains_key(*key))
            && let Some(pos) = keys.iter().position(|key| key == active)
        {
            let active = keys.remove(pos);
            keys.insert(0, active);
        }
        keys
    }

    pub(crate) fn bot_tab_key_for_response(
        &self,
        host_id: &str,
        method: &str,
        result: Option<&Value>,
    ) -> Option<String> {
        let result_workspace = result
            .and_then(|result| {
                result
                    .get("workspaceId")
                    .and_then(Value::as_str)
                    .or_else(|| result.get("workspace_id").and_then(Value::as_str))
                    .or_else(|| {
                        result
                            .get("bot")
                            .and_then(|bot| bot.get("workspaceId"))
                            .and_then(Value::as_str)
                    })
                    .or_else(|| {
                        result
                            .get("turn")
                            .and_then(|turn| turn.get("workspaceId"))
                            .and_then(Value::as_str)
                    })
                    .or_else(|| {
                        result
                            .get("conversation")
                            .and_then(|conversation| conversation.get("workspaceId"))
                            .and_then(Value::as_str)
                    })
            })
            .map(str::to_owned);
        if let Some(workspace_id) = result_workspace
            && self
                .bot_tabs
                .get(&workspace_id)
                .is_some_and(|modal| modal.host_id == host_id)
        {
            return Some(workspace_id);
        }
        let host_keys: Vec<String> = self
            .ordered_bot_tab_keys()
            .into_iter()
            .filter(|key| {
                self.bot_tabs
                    .get(key)
                    .is_some_and(|modal| modal.host_id == host_id)
            })
            .collect();
        if host_keys.is_empty() {
            return None;
        }
        let result_turn_id = result
            .and_then(|result| {
                result
                    .get("turn")
                    .and_then(|turn| turn.get("id"))
                    .and_then(Value::as_str)
            })
            .map(str::to_owned);
        if let Some(turn_id) = result_turn_id
            && let Some(key) = host_keys.iter().find(|key| {
                self.bot_tabs
                    .get(*key)
                    .is_some_and(|modal| modal.turns.iter().any(|turn| turn.id == turn_id))
            })
        {
            return Some(key.clone());
        }
        let result_conversation_id = result
            .and_then(|result| {
                result
                    .get("conversationId")
                    .and_then(Value::as_str)
                    .or_else(|| {
                        result
                            .get("turn")
                            .and_then(|turn| turn.get("conversationId"))
                            .and_then(Value::as_str)
                    })
                    .or_else(|| {
                        result
                            .get("conversation")
                            .and_then(|conversation| conversation.get("id"))
                            .and_then(Value::as_str)
                    })
                    .or_else(|| {
                        result
                            .get("turns")
                            .and_then(Value::as_array)
                            .and_then(|turns| turns.first())
                            .and_then(|turn| turn.get("conversationId"))
                            .and_then(Value::as_str)
                    })
            })
            .map(str::to_owned);
        if let Some(conversation_id) = result_conversation_id
            && let Some(key) = host_keys.iter().find(|key| {
                self.bot_tabs.get(*key).is_some_and(|modal| {
                    modal
                        .conversation
                        .as_ref()
                        .is_some_and(|conversation| conversation.id == conversation_id)
                })
            })
        {
            return Some(key.clone());
        }
        let result_ticket_id = result
            .and_then(|result| {
                result
                    .get("ticket")
                    .and_then(|ticket| ticket.get("id"))
                    .and_then(Value::as_str)
            })
            .map(str::to_owned);
        if let Some(ticket_id) = result_ticket_id
            && let Some(key) = host_keys.iter().find(|key| {
                self.bot_tabs.get(*key).is_some_and(|modal| {
                    modal.tickets.detail_ticket_id.as_deref() == Some(ticket_id.as_str())
                        || modal
                            .tickets
                            .summaries
                            .iter()
                            .any(|item| item.id == ticket_id)
                })
            })
        {
            return Some(key.clone());
        }
        let wants_response = |modal: &BotModal| match method {
            BOT_GET_METHOD => modal.loading || !modal.loaded,
            BOT_SETUP_METHOD
            | BOT_UPDATE_METHOD
            | BOT_PERMISSIONS_UPDATE_METHOD
            | BOT_PAUSE_METHOD
            | BOT_RESUME_METHOD
            | BOT_REMOVE_METHOD
            | BOT_MEMORY_UPDATE_METHOD
            | BOT_MESSAGE_SEND_METHOD => modal.pending || modal.history_loading,
            BOT_CONVERSATION_OPEN_METHOD
            | BOT_CONVERSATION_RESET_METHOD
            | BOT_CONTEXT_RESET_METHOD
            | BOT_CONVERSATION_LIST_METHOD
            | BOT_HISTORY_GET_METHOD => modal.history_loading || modal.pending,
            BOT_TURN_GET_METHOD | BOT_TURN_CANCEL_METHOD => {
                modal.turns.iter().any(|turn| turn.is_pending())
            }
            BOT_MEMORY_GET_METHOD | BOT_CHANNEL_LIST_METHOD => {
                matches!(modal.view, BotPane::Settings | BotPane::MemoryEdit)
            }
            BOT_TICKET_LIST_METHOD => {
                modal.tickets.loading
                    || matches!(modal.view, BotPane::Tickets | BotPane::TicketDetail)
            }
            BOT_TICKET_GET_METHOD => {
                modal.tickets.detail_loading || modal.view == BotPane::TicketDetail
            }
            BOT_TICKET_UPDATE_METHOD | BOT_TICKET_ANSWER_METHOD => {
                modal.tickets.action_pending || modal.view == BotPane::TicketDetail
            }
            _ => false,
        };
        if let Some(key) = host_keys
            .iter()
            .find(|key| self.bot_tabs.get(*key).is_some_and(wants_response))
        {
            return Some(key.clone());
        }
        if let Some(active) = self.selected_bot_workspace()
            && host_keys.iter().any(|key| key == active)
        {
            return Some(active.to_owned());
        }
        if let Some(selected) = self.selected_workspace.as_deref()
            && host_keys.iter().any(|key| key == selected)
        {
            return Some(selected.to_owned());
        }
        host_keys.into_iter().next()
    }

    pub(crate) fn bot_after_loaded(&mut self, workspace_id: &str) -> Vec<Action> {
        let (host_id, workspace_id, active, has_bot) = match self.bot_tabs.get(workspace_id) {
            Some(modal) => (
                modal.host_id.clone(),
                modal.workspace_id.clone(),
                modal.bot.as_ref().is_some_and(|bot| bot.state.is_active()),
                modal.bot.is_some(),
            ),
            None => return Vec::new(),
        };
        if !has_bot {
            return Vec::new();
        }
        let mut actions = Vec::new();
        let mut history_loading = false;
        if active {
            history_loading = true;
            actions.push(self.bot_request_action(
                &host_id,
                BOT_CONVERSATION_OPEN_METHOD,
                json!({ "workspaceId": workspace_id }),
            ));
        } else if self.bot_host_supports(&host_id, BOT_CONVERSATION_LIST_METHOD) {
            history_loading = true;
            actions.push(self.bot_request_action(
                &host_id,
                BOT_CONVERSATION_LIST_METHOD,
                json!({ "workspaceId": workspace_id }),
            ));
        }
        if self.bot_host_supports(&host_id, BOT_CHANNEL_LIST_METHOD) {
            actions.push(self.bot_request_action(
                &host_id,
                BOT_CHANNEL_LIST_METHOD,
                json!({ "workspaceId": workspace_id }),
            ));
        }
        if self.bot_host_supports(&host_id, BOT_MEMORY_GET_METHOD) {
            actions.push(self.bot_request_action(
                &host_id,
                BOT_MEMORY_GET_METHOD,
                json!({ "workspaceId": workspace_id }),
            ));
        }
        if self.bot_supports_tickets(&host_id) {
            let include_closed = self
                .bot_tabs
                .get(&workspace_id)
                .is_some_and(|modal| modal.tickets.include_closed);
            let tick = self.animation_tick;
            if let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
                modal.tickets.loading = true;
                modal.tickets.last_list_poll_tick = tick;
            }
            actions.push(self.bot_ticket_list_action(&host_id, &workspace_id, include_closed));
        }
        if history_loading && let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
            modal.history_loading = true;
        }
        actions
    }

    pub(crate) fn bot_editor_tab_key_for_host(&self, host_id: &str) -> Option<String> {
        let host = effective_host_id(host_id);
        self.ordered_bot_tab_keys().into_iter().find(|key| {
            self.bot_tabs.get(key).is_some_and(|modal| {
                modal.editor.is_some() && effective_host_id(&modal.host_id) == host
            })
        })
    }

    pub(crate) fn apply_bot_provider_list(
        &mut self,
        host_id: &str,
        providers: &[ProviderInfo],
    ) -> Vec<Action> {
        let host = effective_host_id(host_id).to_owned();
        let cache_key = self.bot_catalog_cache_key(&host);
        if !providers.is_empty() {
            self.bot_catalog_cache
                .providers
                .insert(cache_key.clone(), providers.to_vec());
        }
        let cached_models = self
            .bot_catalog_cache
            .models
            .get(&cache_key)
            .cloned()
            .unwrap_or_default();
        let Some(key) = self.bot_editor_tab_key_for_host(&host) else {
            return Vec::new();
        };
        let (selected_models, extra_models) = {
            let Some(modal) = self.bot_tabs.get_mut(&key) else {
                return Vec::new();
            };
            let Some(editor) = &mut modal.editor else {
                return Vec::new();
            };
            reconcile_bot_self_editor_providers(editor, providers, &cached_models)
        };
        let mut actions = Vec::new();
        if let Some(provider) = selected_models {
            actions.push(self.bot_fetch_models_action(&host, provider));
        }
        for provider in extra_models {
            actions.push(self.bot_fetch_models_action(&host, provider));
        }
        actions
    }

    pub(crate) fn apply_bot_models_result(&mut self, host_id: &str, parsed: &ModelsResult) {
        let host = effective_host_id(host_id).to_owned();
        let cache_key = self.bot_catalog_cache_key(&host);
        if parsed.error.is_none() && !parsed.provider.is_empty() {
            self.bot_catalog_cache
                .models
                .entry(cache_key)
                .or_default()
                .insert(parsed.provider.clone(), parsed.models.clone());
        }
        let keys = self.ordered_bot_tab_keys();
        let Some(key) = keys.into_iter().find(|key| {
            let Some(modal) = self.bot_tabs.get(key) else {
                return false;
            };
            if effective_host_id(&modal.host_id) != host {
                return false;
            }
            modal.editor.as_ref().is_some_and(|editor| {
                let current = editor
                    .selected_provider()
                    .map(|provider| provider.provider.clone())
                    .or_else(|| {
                        (!editor.desired_provider.is_empty())
                            .then(|| editor.desired_provider.clone())
                    });
                current.as_deref() == Some(parsed.provider.as_str())
            })
        }) else {
            return;
        };
        let Some(modal) = self.bot_tabs.get_mut(&key) else {
            return;
        };
        let Some(editor) = &mut modal.editor else {
            return;
        };
        editor.models_loading = false;
        if let Some(error) = &parsed.error {
            editor.error = Some(error.clone());
            return;
        }
        editor.models = parsed.models.clone();
        editor.model_idx = editor
            .models
            .iter()
            .position(|model| model.id == editor.desired_model)
            .unwrap_or(0);
        editor.desired_model = editor
            .models
            .get(editor.model_idx)
            .map(|model| model.id.clone())
            .unwrap_or_default();
    }

    pub(crate) fn handle_bot_provider_error(&mut self, host_id: &str, method: &str, text: &str) {
        let Some(key) = self.bot_editor_tab_key_for_host(host_id) else {
            return;
        };
        let Some(modal) = self.bot_tabs.get_mut(&key) else {
            return;
        };
        let Some(editor) = &mut modal.editor else {
            return;
        };
        if method == "provider.available.list.request" {
            editor.providers_loading = false;
            editor.error = Some(text.to_owned());
        } else if method == "provider.models.list.request" {
            editor.models_loading = false;
            editor.error = Some(text.to_owned());
        }
    }

    pub(crate) fn handle_bot_rpc_error(
        &mut self,
        host_id: &str,
        method: &str,
        code: &str,
        message: &str,
        text: &str,
        context: Option<&PendingRequest>,
    ) -> Vec<Action> {
        if let Some(ctx) = context {
            let directory_activity = match (method, &ctx.kind) {
                (
                    BOT_CONVERSATION_LIST_METHOD,
                    RequestKind::BotDirectoryConversations {
                        workspace_id,
                        generation,
                    },
                )
                | (
                    BOT_TICKET_LIST_METHOD,
                    RequestKind::BotDirectoryTickets {
                        workspace_id,
                        generation,
                    },
                ) => Some((workspace_id.as_str(), *generation)),
                _ => None,
            };
            if let Some((workspace_id, generation)) = directory_activity {
                // Optional activity metadata is best-effort: a failure keeps
                // the Bot listed with the stable fallback ordering and does
                // not surface as a blocking directory error.
                self.finish_bot_directory_activity(host_id, workspace_id, generation, None);
                return Vec::new();
            }
        }
        let directory_get = method == BOT_GET_METHOD
            && (context
                .is_some_and(|ctx| matches!(ctx.kind, RequestKind::BotDirectoryGet { .. }))
                || (context.is_none()
                    && self
                        .bot_directory()
                        .is_some_and(|dir| dir.inflight.contains_key(host_id))));
        if directory_get {
            let stale_generation = context
                .and_then(|ctx| match &ctx.kind {
                    RequestKind::BotDirectoryGet { generation, .. } => Some(*generation),
                    _ => None,
                })
                .is_some_and(|generation| {
                    self.bot_directory()
                        .is_some_and(|dir| dir.generation != generation)
                });
            if stale_generation {
                return Vec::new();
            }
            let context_workspace = context.and_then(|ctx| ctx.workspace_id.clone());
            let workspace_id = self.bot_directory_mut().and_then(|dir| {
                if let Some(workspace_id) = context_workspace {
                    if dir.inflight.get(host_id) == Some(&workspace_id) {
                        dir.inflight.remove(host_id)
                    } else {
                        None
                    }
                } else {
                    dir.inflight.remove(host_id)
                }
            });
            if let Some(workspace_id) = workspace_id
                && let Some(dir) = self.bot_directory_mut()
            {
                dir.errors
                    .push(format!("{workspace_id}: 加载 Bot 失败（{text}）"));
                refresh_bot_directory_loading(dir);
            }
            return self.bot_directory_next_actions();
        }
        let context_key = context
            .and_then(|ctx| ctx.workspace_id.as_deref())
            .filter(|workspace_id| {
                self.bot_tabs
                    .get(*workspace_id)
                    .is_some_and(|modal| modal.host_id == host_id)
            })
            .map(str::to_owned);
        let Some(key) =
            context_key.or_else(|| self.bot_tab_key_for_response(host_id, method, None))
        else {
            return Vec::new();
        };
        if matches!(
            method,
            BOT_TICKET_LIST_METHOD
                | BOT_TICKET_GET_METHOD
                | BOT_TICKET_UPDATE_METHOD
                | BOT_TICKET_ANSWER_METHOD
        ) {
            if self.bot_tabs.get(&key).is_some_and(|modal| modal.bot.is_none()) {
                return Vec::new();
            }
            return self.handle_bot_ticket_rpc_error(&key, method, code, message, text);
        }
        if context
            .is_some_and(|ctx| matches!(ctx.kind, RequestKind::BotWakeScopeUpdate { .. }))
        {
            if let Some(modal) = self.bot_tabs.get_mut(&key) {
                modal.wake_scope_pending = None;
                modal.wake_scope_error = Some(format!("保存通知唤醒范围失败，已恢复原设置: {text}"));
            }
            self.status_message = format!("保存通知唤醒范围失败: {text}");
            return Vec::new();
        }
        let rejected_text = if method == BOT_MESSAGE_SEND_METHOD {
            self.bot_tabs
                .get(&key)
                .and_then(|modal| modal.pending_send_text.clone())
        } else {
            None
        };
        {
            let Some(modal) = self.bot_tabs.get_mut(&key) else {
                return Vec::new();
            };
            modal.loading = false;
            modal.pending = false;
            modal.history_loading = false;
            modal.error = Some(text.to_owned());
            if method == BOT_PERMISSIONS_UPDATE_METHOD
                && let Some(editor) = modal.agent_config_editor.as_mut()
            {
                editor.error = Some(text.to_owned());
            }
            if method == BOT_GET_METHOD {
                modal.loaded = true;
            }
            if method.starts_with("provider.")
                && let Some(editor) = &mut modal.editor
            {
                editor.providers_loading = false;
                editor.models_loading = false;
                editor.error = Some(text.to_owned());
            }
        }
        if let Some(text) = rejected_text {
            self.restore_tab_text(&bot_tab_id(&key), text);
        }
        Vec::new()
    }

    pub(crate) fn handle_bot_rpc_result(
        &mut self,
        host_id: &str,
        method: &str,
        result: &Value,
        context: Option<&PendingRequest>,
    ) -> Vec<Action> {
        let actions = self.handle_bot_rpc_result_inner(host_id, method, result, context);
        self.sync_synthetic_agents();
        self.reconcile_queued_messages_modal();
        actions
    }

    pub(crate) fn handle_bot_rpc_result_inner(
        &mut self,
        host_id: &str,
        method: &str,
        result: &Value,
        context: Option<&PendingRequest>,
    ) -> Vec<Action> {
        if let Some(actions) =
            self.handle_bot_directory_activity_result(host_id, method, result, context)
        {
            return actions;
        }
        let directory_get = method == BOT_GET_METHOD
            && (context
                .is_some_and(|ctx| matches!(ctx.kind, RequestKind::BotDirectoryGet { .. }))
                || (context.is_none()
                    && self
                        .bot_directory()
                        .is_some_and(|dir| dir.inflight.contains_key(host_id))));
        if directory_get {
            return self.handle_bot_directory_get_result(host_id, result, context);
        }
        let context_key = context
            .and_then(|ctx| ctx.workspace_id.as_deref())
            .filter(|workspace_id| {
                self.bot_tabs
                    .get(*workspace_id)
                    .is_some_and(|modal| modal.host_id == host_id)
            })
            .map(str::to_owned);
        let Some(key) =
            context_key.or_else(|| self.bot_tab_key_for_response(host_id, method, Some(result)))
        else {
            return Vec::new();
        };
        let (workspace_id, modal_host) = match self.bot_tabs.get(&key) {
            Some(modal) => (modal.workspace_id.clone(), modal.host_id.clone()),
            None => return Vec::new(),
        };
        match method {
            BOT_GET_METHOD => {
                let bot = result
                    .get("bot")
                    .filter(|bot| bot.is_object())
                    .and_then(BotView::from_value);
                let has_bot = bot.is_some();
                let was_loaded = self.bot_tabs.get(&key).is_some_and(|modal| modal.loaded);
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.loading = false;
                    modal.loaded = true;
                    modal.error = None;
                    if has_bot {
                        modal.bot = bot;
                        clamp_bot_agent_selection(modal);
                        if !was_loaded {
                            modal.view = BotPane::Chat;
                            modal.scroll = 0;
                            modal.follow = true;
                        }
                    }
                }
                if !has_bot {
                    return self.open_bot_editor_for(&key, false);
                }
                let mut actions = self.bot_after_loaded(&key);
                actions.extend(self.bot_session_snapshot_action(&key));
                actions
            }
            BOT_SETUP_METHOD | BOT_UPDATE_METHOD => {
                let bot = result.get("bot").and_then(BotView::from_value);
                let setup = method == BOT_SETUP_METHOD;
                let is_thinking_update = context.is_some_and(|ctx| {
                    matches!(ctx.kind, RequestKind::BotThinkingUpdate { .. })
                });
                let is_wake_scope_update = context.is_some_and(|ctx| {
                    matches!(ctx.kind, RequestKind::BotWakeScopeUpdate { .. })
                });
                let keeping_view = is_thinking_update || is_wake_scope_update;
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    if is_wake_scope_update {
                        modal.wake_scope_pending = None;
                        modal.wake_scope_error = None;
                    } else {
                        modal.pending = false;
                        modal.error = None;
                        modal.editor = None;
                        modal.wake_scope_pending = None;
                        modal.wake_scope_error = None;
                    }
                    if let Some(bot) = bot {
                        modal.bot = Some(bot);
                    }
                    if setup {
                        modal.view = BotPane::Chat;
                    } else if !keeping_view {
                        modal.view = BotPane::Settings;
                    }
                    if setup {
                        modal.conversation = None;
                        modal.turns.clear();
                        modal.history_loaded = false;
                        modal.selected_entry = None;
                        modal.selected_collapsed = None;
                        modal.expanded_entries.clear();
                        modal.session_usage = None;
                        modal.session_prompt_suggestion = None;
                        modal.session_pending_permissions.clear();
                    }
                }
                self.status_message = if setup {
                    "Bot 已创建".to_owned()
                } else if is_thinking_update {
                    "Thinking 已更新".to_owned()
                } else if is_wake_scope_update {
                    "通知唤醒范围已更新".to_owned()
                } else {
                    "Bot 设置已保存".to_owned()
                };
                if setup {
                    self.bot_after_loaded(&key)
                } else if is_wake_scope_update {
                    Vec::new()
                } else {
                    self.bot_session_snapshot_action(&key).into_iter().collect()
                }
            }
            BOT_PERMISSIONS_UPDATE_METHOD => {
                self.handle_bot_permissions_update_result(&key, result);
                Vec::new()
            }
            BOT_PAUSE_METHOD | BOT_RESUME_METHOD => {
                let bot = result.get("bot").and_then(BotView::from_value);
                let resume = method == BOT_RESUME_METHOD;
                let active = bot.as_ref().is_some_and(|b| b.state.is_active());
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.pending = false;
                    modal.error = None;
                    if let Some(bot) = bot {
                        modal.bot = Some(bot);
                    }
                }
                self.status_message = if resume {
                    "Bot 已恢复".to_owned()
                } else {
                    "Bot 已暂停".to_owned()
                };
                if resume && active {
                    self.bot_after_loaded(&key)
                } else {
                    self.bot_session_snapshot_action(&key).into_iter().collect()
                }
            }
            BOT_REMOVE_METHOD => {
                let retired_session = self
                    .bot_tabs
                    .get(&key)
                    .and_then(|modal| modal.conversation.as_ref())
                    .and_then(|conversation| conversation.session_agent_id.clone());
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.pending = false;
                    modal.error = None;
                    modal.bot = None;
                    modal.conversation = None;
                    modal.turns.clear();
                    modal.channels.clear();
                    modal.memory = None;
                    modal.editor = None;
                    modal.wake_scope_pending = None;
                    modal.wake_scope_error = None;
                    modal.wake_scope_focused = false;
                    modal.tickets = BotTicketsState::default();
                    modal.message_id = None;
                    modal.pending_send_text = None;
                    modal.pending_send_at = None;
                    modal.pending_send_queued = false;
                    modal.session_usage = None;
                    modal.session_prompt_suggestion = None;
                    modal.session_pending_permissions.clear();
                    modal.selected_entry = None;
                    modal.selected_collapsed = None;
                    modal.expanded_entries.clear();
                    modal.loaded = true;
                    modal.loading = false;
                    modal.view = BotPane::Settings;
                }
                let mut actions = Vec::new();
                if let Some(session_id) = retired_session {
                    actions.extend(self.retire_bot_session_subagent_tabs(&session_id));
                }
                self.status_message = "Bot 已移除".to_owned();
                actions
            }
            BOT_CONVERSATION_OPEN_METHOD
            | BOT_CONVERSATION_RESET_METHOD
            | BOT_CONTEXT_RESET_METHOD => {
                let reset = method != BOT_CONVERSATION_OPEN_METHOD;
                let conversation = result
                    .get("conversation")
                    .and_then(BotConversation::from_value);
                let conversation_id = conversation.as_ref().map(|c| c.id.clone());
                let history_after = conversation
                    .as_ref()
                    .map_or(0, BotConversation::latest_history_after);
                let session_agent_id = conversation
                    .as_ref()
                    .and_then(|c| c.session_agent_id.clone());
                let previous_session = self
                    .bot_tabs
                    .get(&key)
                    .and_then(|modal| modal.conversation.as_ref())
                    .and_then(|conversation| conversation.session_agent_id.clone());
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.pending = false;
                    modal.error = None;
                    modal.history_loading = conversation_id.is_some();
                    modal.history_loaded = conversation_id.is_none();
                    if reset {
                        modal.turns.clear();
                        modal.scroll = 0;
                        modal.follow = true;
                        modal.view = BotPane::Chat;
                        modal.selected_entry = None;
                        modal.selected_collapsed = None;
                        modal.expanded_entries.clear();
                        modal.session_usage = None;
                        modal.session_prompt_suggestion = None;
                        modal.session_pending_permissions.clear();
                    }
                    if let Some(conversation) = conversation {
                        modal.conversation = Some(conversation);
                    }
                }
                let mut actions = Vec::new();
                if let Some(previous) = previous_session
                    && session_agent_id.as_deref() != Some(previous.as_str())
                {
                    actions.extend(self.retire_bot_session_subagent_tabs(&previous));
                }
                if reset {
                    self.status_message = "Bot 对话已重置".to_owned();
                }
                if let Some(conversation_id) = conversation_id {
                    actions.push(self.bot_request_action(
                        &modal_host,
                        BOT_HISTORY_GET_METHOD,
                        json!({
                            "workspaceId": workspace_id,
                            "conversationId": conversation_id,
                            "afterSequence": history_after,
                            "limit": BOT_HISTORY_PAGE,
                        }),
                    ));
                }
                actions.extend(self.bot_session_snapshot_action(&key));
                actions
            }
            BOT_CONVERSATION_LIST_METHOD => {
                let conversations: Vec<BotConversation> = result
                    .get("conversations")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(BotConversation::from_value)
                            .collect()
                    })
                    .unwrap_or_default();
                let builtin = self
                    .bot_tabs
                    .get(&key)
                    .and_then(|modal| modal.bot.as_ref())
                    .map(|bot| bot.builtin_channel_id.clone())
                    .unwrap_or_default();
                let conversation = conversations
                    .into_iter()
                    .find(|conversation| conversation.channel_id == builtin);
                let conversation_id = conversation.as_ref().map(|c| c.id.clone());
                let history_after = conversation
                    .as_ref()
                    .map_or(0, BotConversation::latest_history_after);
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.history_loading = conversation_id.is_some();
                    modal.history_loaded = conversation_id.is_none();
                    modal.conversation = conversation;
                }
                let mut actions = conversation_id
                    .map(|conversation_id| {
                        vec![self.bot_request_action(
                            &modal_host,
                            BOT_HISTORY_GET_METHOD,
                            json!({
                                "workspaceId": workspace_id,
                                "conversationId": conversation_id,
                                "afterSequence": history_after,
                                "limit": BOT_HISTORY_PAGE,
                            }),
                        )]
                    })
                    .unwrap_or_default();
                actions.extend(self.bot_session_snapshot_action(&key));
                actions
            }
            BOT_HISTORY_GET_METHOD => {
                let turns = result
                    .get("turns")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(BotTurn::from_value)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    for turn in turns {
                        modal.upsert_turn(turn);
                    }
                    modal.history_loading = false;
                    modal.history_loaded = true;
                    modal.error = None;
                }
                self.bot_session_snapshot_action(&key).into_iter().collect()
            }
            BOT_TURN_GET_METHOD => {
                if let Some(turn) = result.get("turn").and_then(BotTurn::from_value)
                    && let Some(modal) = self.bot_tabs.get_mut(&key)
                {
                    modal.upsert_turn(turn);
                }
                self.bot_session_snapshot_action(&key).into_iter().collect()
            }
            BOT_TURN_CANCEL_METHOD => {
                if let Some(turn) = result.get("turn").and_then(BotTurn::from_value)
                    && let Some(modal) = self.bot_tabs.get_mut(&key)
                {
                    modal.upsert_turn(turn);
                }
                self.status_message = "已请求取消 Bot 回合".to_owned();
                self.bot_session_snapshot_action(&key).into_iter().collect()
            }
            BOT_MESSAGE_SEND_METHOD => {
                let accepted = result
                    .get("accepted")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let turn = result.get("turn").and_then(BotTurn::from_value);
                let turn_status = turn.as_ref().map(|turn| turn.status.clone());
                let mut rejected_text = None;
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.pending = false;
                    if !accepted {
                        modal.error = Some("Bot 未接受消息".to_owned());
                        rejected_text = modal.pending_send_text.clone();
                        modal.pending_send_queued = false;
                    } else {
                        modal.error = None;
                        if let Some(turn) = turn {
                            modal.upsert_turn(turn);
                        }
                        modal.message_id = None;
                        modal.pending_send_text = None;
                        modal.pending_send_at = None;
                        modal.follow = true;
                    }
                }
                if let Some(text) = rejected_text {
                    self.restore_tab_text(&bot_tab_id(&key), text);
                }
                self.status_message = if accepted {
                    if turn_status.as_deref() == Some("queued") {
                        "Message queued".to_owned()
                    } else {
                        "消息已发送".to_owned()
                    }
                } else {
                    "Bot 未接受消息".to_owned()
                };
                let mut actions = Vec::new();
                if accepted {
                    actions.extend(self.bot_session_snapshot_action(&key));
                }
                actions
            }
            BOT_MEMORY_GET_METHOD => {
                let text = result
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let revision = result
                    .get("revision")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.memory = Some((text.clone(), revision));
                    if modal.view == BotPane::MemoryEdit {
                        modal.memory_draft.set_text(text);
                    }
                }
                Vec::new()
            }
            BOT_MEMORY_UPDATE_METHOD => {
                let revision = result
                    .get("revision")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.pending = false;
                    modal.error = None;
                    let text = modal.memory_draft.text().to_owned();
                    modal.memory = Some((text, revision));
                    modal.view = BotPane::Settings;
                }
                self.status_message = "Bot 记忆已保存".to_owned();
                Vec::new()
            }
            BOT_CHANNEL_LIST_METHOD => {
                let channels = result
                    .get("channels")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(BotChannel::from_value).collect())
                    .unwrap_or_default();
                if let Some(modal) = self.bot_tabs.get_mut(&key) {
                    modal.channels = channels;
                }
                Vec::new()
            }
            BOT_TICKET_LIST_METHOD
            | BOT_TICKET_GET_METHOD
            | BOT_TICKET_UPDATE_METHOD
            | BOT_TICKET_ANSWER_METHOD => {
                if self.bot_tabs.get(&key).is_some_and(|modal| modal.bot.is_none()) {
                    return Vec::new();
                }
                self.handle_bot_ticket_rpc_result(&key, method, result)
            }
            _ => Vec::new(),
        }
    }

}

