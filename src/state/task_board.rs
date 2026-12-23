use serde_json::{Value, json};

use crate::client::LOCAL_HOST_ID;
use crate::client::protocol::AgentSnapshot;
use crate::task_board::{
    AGENT_ATTENTION_CLEAR_METHOD, BoardTask, TaskBoardModel, TaskFilters, TaskSort,
    build_task_board, filter_task_board, flatten_visible_rows, project_options, task_actions,
};
use crate::ui::composer::Composer;

use super::{
    Action, AppState, Focus, HostInfo, InputMode, RequestKind, SidebarPanel, effective_host_id,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskBoardFocus {
    #[default]
    List,
    Search,
}

#[derive(Debug, Clone)]
pub struct TaskBoardConfirmArchive {
    pub agent_id: String,
    pub host_id: String,
    pub title: String,
    pub host_label: String,
}

#[derive(Debug, Clone)]
pub struct TaskBoardModal {
    pub focus: TaskBoardFocus,
    pub selected: usize,
    pub search: Composer,
    pub applied_search: String,
    /// 0 = all hosts, N = hosts[N - 1] in `AppState::task_board_hosts`.
    pub host_filter: usize,
    pub project_filter: Option<String>,
    pub sort: TaskSort,
    pub show_children: bool,
    pub confirm_archive: Option<TaskBoardConfirmArchive>,
    pub error: Option<String>,
}

impl Default for TaskBoardModal {
    fn default() -> Self {
        Self {
            focus: TaskBoardFocus::List,
            selected: 0,
            search: Composer::default(),
            applied_search: String::new(),
            host_filter: 0,
            project_filter: None,
            sort: TaskSort::Recent,
            show_children: true,
            confirm_archive: None,
            error: None,
        }
    }
}

impl AppState {
    pub fn task_board_hosts(&self) -> Vec<HostInfo> {
        if self.hosts.is_empty() {
            vec![HostInfo {
                id: LOCAL_HOST_ID.to_owned(),
                label: "Local".to_owned(),
                server_id: self.local_server_id.clone(),
                version: None,
            }]
        } else {
            self.hosts.clone()
        }
    }

    pub fn task_board_model(&self) -> TaskBoardModel {
        build_task_board(&self.agents, &self.workspaces, &|host_id| {
            self.host_label(host_id)
        })
    }

    pub fn is_task_board_open(&self) -> bool {
        matches!(self.sidebar_panel, SidebarPanel::TaskBoard(_))
    }

    pub fn close_task_board_panel(&mut self) {
        if self.is_task_board_open() {
            self.sidebar_panel = SidebarPanel::Workspaces;
        }
    }

    pub fn toggle_task_board_panel(&mut self) -> Vec<Action> {
        if self.is_task_board_open() {
            self.close_task_board_panel();
            Vec::new()
        } else {
            self.open_task_board()
        }
    }

    /// Open the Task Board in the left sidebar (replacing the Workspace list
    /// like History/Schedules/Bot) while keeping Timeline/Composer visible.
    pub fn open_task_board(&mut self) -> Vec<Action> {
        self.sidebar_visible = true;
        self.focus = Focus::Sidebar;
        self.mode = InputMode::Normal;
        if !self.is_task_board_open() {
            let sort = if self.settings.general.task_board_sort == "oldest" {
                TaskSort::Oldest
            } else {
                TaskSort::Recent
            };
            let show_children = self.settings.general.task_board_show_children;
            self.sidebar_panel = SidebarPanel::TaskBoard(Box::new(TaskBoardModal {
                sort,
                show_children,
                ..Default::default()
            }));
        }
        Vec::new()
    }

    pub fn task_board_host_filter_id(&self) -> Option<String> {
        let panel = self.task_board_panel()?;
        if panel.host_filter == 0 {
            return None;
        }
        let hosts = self.task_board_hosts();
        hosts
            .get(panel.host_filter.saturating_sub(1))
            .map(|host| host.id.clone())
    }

    pub fn task_board_host_filter_label(&self) -> String {
        let panel = match self.task_board_panel() {
            Some(panel) => panel,
            None => return "全部".to_owned(),
        };
        if panel.host_filter == 0 {
            return "全部".to_owned();
        }
        let hosts = self.task_board_hosts();
        hosts
            .get(panel.host_filter.saturating_sub(1))
            .map(|host| host.label.clone())
            .unwrap_or_else(|| "全部".to_owned())
    }

    pub fn task_board_project_label(&self, project_key: &str) -> String {
        let model = self.task_board_model();
        project_options(&model.roots, None)
            .into_iter()
            .find(|(key, _)| key == project_key)
            .map(|(_, label)| label)
            .unwrap_or_else(|| project_key.to_owned())
    }

    pub fn task_board_filters(&self, panel: &TaskBoardModal) -> TaskFilters {
        let hosts = self.task_board_hosts();
        let host_id = if panel.host_filter == 0 {
            None
        } else {
            hosts
                .get(panel.host_filter.saturating_sub(1))
                .map(|host| host.id.clone())
        };
        TaskFilters {
            host_id,
            project_key: panel.project_filter.clone(),
            search: panel.applied_search.trim().to_owned(),
            sort: panel.sort,
        }
    }

    pub(crate) fn task_board_visible_keys(&self) -> Vec<String> {
        let Some(panel) = self.task_board_panel() else {
            return Vec::new();
        };
        let model = self.task_board_model();
        let filters = self.task_board_filters(panel);
        let visible = filter_task_board(&model.roots, &filters);
        flatten_visible_rows(&visible, panel.show_children)
            .into_iter()
            .map(|row| row.task.key.clone())
            .collect()
    }

    pub fn task_board_selected_key(&self) -> Option<String> {
        let keys = self.task_board_visible_keys();
        if keys.is_empty() {
            return None;
        }
        let selected = self
            .task_board_panel()
            .map(|panel| panel.selected.min(keys.len() - 1))
            .unwrap_or(0);
        Some(keys[selected].clone())
    }

    pub fn task_board_current_task(&self) -> Option<BoardTask> {
        let key = self.task_board_selected_key()?;
        let model = self.task_board_model();
        model.find(&key).cloned()
    }

    fn task_board_set_error(&mut self, message: &str) {
        if let Some(panel) = self.task_board_panel_mut() {
            panel.error = Some(message.to_owned());
        }
    }

    pub fn task_board_move_selection(&mut self, delta: isize) {
        let len = self.task_board_visible_keys().len();
        let Some(panel) = self.task_board_panel_mut() else {
            return;
        };
        if len == 0 {
            panel.selected = 0;
            return;
        }
        let current = panel.selected.min(len - 1) as isize;
        panel.selected = (current + delta).clamp(0, len as isize - 1) as usize;
    }

    pub fn task_board_move_selection_page(&mut self, delta: isize) {
        let len = self.task_board_visible_keys().len();
        let Some(panel) = self.task_board_panel_mut() else {
            return;
        };
        if len == 0 {
            panel.selected = 0;
            return;
        }
        panel.selected = super::page_selection(panel.selected, delta, len);
    }

    pub fn task_board_selection_home(&mut self) {
        if let Some(panel) = self.task_board_panel_mut() {
            panel.selected = 0;
        }
    }

    pub fn task_board_selection_end(&mut self) {
        let len = self.task_board_visible_keys().len();
        if let Some(panel) = self.task_board_panel_mut() {
            panel.selected = len.saturating_sub(1);
        }
    }

    pub fn task_board_toggle_children(&mut self) {
        let show_children = if let Some(panel) = self.task_board_panel_mut() {
            panel.show_children = !panel.show_children;
            panel.error = None;
            Some(panel.show_children)
        } else {
            None
        };
        let Some(show_children) = show_children else {
            return;
        };
        self.update_user_settings(|settings| {
            settings.general.task_board_show_children = show_children;
        });
        let len = self.task_board_visible_keys().len();
        if let Some(panel) = self.task_board_panel_mut() {
            panel.selected = panel.selected.min(len.saturating_sub(1));
        }
    }

    pub fn task_board_toggle_sort(&mut self) {
        let (sort, label) = if let Some(panel) = self.task_board_panel_mut() {
            panel.sort = panel.sort.toggle();
            panel.selected = 0;
            panel.error = None;
            (panel.sort, panel.sort.label())
        } else {
            return;
        };
        let value = match sort {
            TaskSort::Recent => "recent",
            TaskSort::Oldest => "oldest",
        };
        self.update_user_settings(|settings| {
            settings.general.task_board_sort = value.to_owned();
        });
        self.status_message = format!("任务排序：{label}");
    }

    pub fn task_board_cycle_host_filter(&mut self, forward: bool) {
        let host_count = self.task_board_hosts().len();
        let Some(panel) = self.task_board_panel_mut() else {
            return;
        };
        let total = host_count + 1;
        panel.host_filter = if forward {
            (panel.host_filter + 1) % total
        } else {
            (panel.host_filter + total - 1) % total
        };
        panel.project_filter = None;
        panel.selected = 0;
        panel.error = None;
    }

    pub fn task_board_cycle_project_filter(&mut self, forward: bool) {
        let model = self.task_board_model();
        let host_id = self.task_board_host_filter_id();
        let options = project_options(&model.roots, host_id.as_deref());
        let Some(panel) = self.task_board_panel_mut() else {
            return;
        };
        let total = options.len() + 1;
        let current = panel
            .project_filter
            .as_deref()
            .and_then(|key| options.iter().position(|(option_key, _)| option_key == key))
            .map(|index| index + 1)
            .unwrap_or(0);
        let next = if forward {
            (current + 1) % total
        } else {
            (current + total - 1) % total
        };
        panel.project_filter = (next > 0).then(|| options[next - 1].0.clone());
        panel.selected = 0;
        panel.error = None;
    }

    pub fn task_board_focus_search(&mut self) {
        if let Some(panel) = self.task_board_panel_mut() {
            panel.focus = TaskBoardFocus::Search;
            panel.error = None;
        }
    }

    pub fn task_board_search_paste(&mut self, text: &str) {
        let Some(panel) = self.task_board_panel_mut() else {
            return;
        };
        if panel.focus != TaskBoardFocus::Search || panel.confirm_archive.is_some() {
            return;
        }
        let cleaned: String = text.chars().filter(|ch| !ch.is_control()).collect();
        panel.search.insert_str(&cleaned);
        panel.error = None;
    }

    pub fn task_board_submit_search(&mut self) {
        let query = match self.task_board_panel_mut() {
            Some(panel) => {
                panel.focus = TaskBoardFocus::List;
                panel.search.text().trim().to_owned()
            }
            None => return,
        };
        if let Some(panel) = self.task_board_panel_mut() {
            panel.applied_search = query;
            panel.selected = 0;
            panel.error = None;
        }
    }

    pub fn task_board_clear_search(&mut self) {
        if let Some(panel) = self.task_board_panel_mut() {
            panel.search = Composer::default();
            panel.applied_search.clear();
            panel.selected = 0;
            panel.error = None;
        }
    }

    fn open_task_board_agent_for_task(&mut self, task: &BoardTask) -> Vec<Action> {
        if self.agent_by_id(&task.agent.id).is_none() {
            self.task_board_set_error("关联的 Agent 已不存在");
            return Vec::new();
        }
        if let Some(panel) = self.task_board_panel_mut() {
            panel.error = None;
            panel.focus = TaskBoardFocus::List;
        }
        let actions = if self.is_workspace_root_agent(&task.agent) {
            self.select_agent(task.agent.id.clone())
        } else {
            self.open_subagent(task.agent.id.clone())
        };
        self.focus = Focus::Timeline;
        self.mode = InputMode::Normal;
        actions
    }

    /// Clicking a task row / Enter: jump straight to its Agent tab (no detail page).
    pub fn open_task_board_agent_for(&mut self, key: String) -> Vec<Action> {
        let model = self.task_board_model();
        let Some(task) = model.find(&key).cloned() else {
            self.task_board_set_error("任务已不存在");
            return Vec::new();
        };
        let visible_keys = self.task_board_visible_keys();
        if let Some(panel) = self.task_board_panel_mut()
            && let Some(position) = visible_keys.iter().position(|visible| visible == &key)
        {
            panel.selected = position;
        }
        self.open_task_board_agent_for_task(&task)
    }

    pub fn task_board_open_selected_agent(&mut self) -> Vec<Action> {
        let Some(task) = self.task_board_current_task() else {
            self.task_board_set_error("暂无任务");
            return Vec::new();
        };
        self.open_task_board_agent_for_task(&task)
    }

    pub fn task_board_cancel_selected(&mut self) -> Vec<Action> {
        let Some(task) = self.task_board_current_task() else {
            self.task_board_set_error("暂无任务");
            return Vec::new();
        };
        let actions = task_actions(&task);
        if !actions.stop {
            self.task_board_set_error("任务未在运行");
            return Vec::new();
        }
        if let Some(panel) = self.task_board_panel_mut() {
            panel.error = None;
        }
        let agent_id = task.agent.id.clone();
        let host_id = effective_host_id(&task.agent.host_id).to_owned();
        self.status_message = format!("正在停止 {}…", task.title());
        vec![self.issue_host_rpc(
            &host_id,
            "agent.cancel.request",
            json!({ "agentId": agent_id }),
            RequestKind::Generic,
        )]
    }

    pub fn task_board_clear_selected_attention(&mut self) -> Vec<Action> {
        let Some(task) = self.task_board_current_task() else {
            self.task_board_set_error("暂无任务");
            return Vec::new();
        };
        let actions = task_actions(&task);
        if !actions.read {
            self.task_board_set_error("该任务没有需要清除的关注");
            return Vec::new();
        }
        let host_id = effective_host_id(&task.agent.host_id).to_owned();
        if !self.supports_method_for_host(&host_id, AGENT_ATTENTION_CLEAR_METHOD) {
            self.task_board_set_error("当前主机不支持清除 attention（需更新主机）");
            return Vec::new();
        }
        if let Some(panel) = self.task_board_panel_mut() {
            panel.error = None;
        }
        let params = json!({ "agentId": task.agent.id });
        self.status_message = "正在清除任务 attention…".to_owned();
        vec![self.issue_host_rpc(
            &host_id,
            AGENT_ATTENTION_CLEAR_METHOD,
            params,
            RequestKind::Generic,
        )]
    }

    pub fn task_board_request_archive(&mut self) -> Vec<Action> {
        let Some(task) = self.task_board_current_task() else {
            self.task_board_set_error("暂无任务");
            return Vec::new();
        };
        let actions = task_actions(&task);
        if !actions.archive {
            self.task_board_set_error("任务仍在运行或等待处理，先停止/处理后再归档");
            return Vec::new();
        }
        let confirm = TaskBoardConfirmArchive {
            agent_id: task.agent.id.clone(),
            host_id: effective_host_id(&task.agent.host_id).to_owned(),
            title: task.title(),
            host_label: task.host_label.clone(),
        };
        if let Some(panel) = self.task_board_panel_mut() {
            panel.confirm_archive = Some(confirm);
            panel.error = None;
        }
        Vec::new()
    }

    pub fn task_board_cancel_archive(&mut self) {
        if let Some(panel) = self.task_board_panel_mut() {
            panel.confirm_archive = None;
            panel.error = None;
        }
    }

    pub fn task_board_confirm_archive(&mut self) -> Vec<Action> {
        let Some(confirm) = self
            .task_board_panel_mut()
            .and_then(|panel| panel.confirm_archive.take())
        else {
            return Vec::new();
        };
        if let Some(panel) = self.task_board_panel_mut() {
            panel.error = None;
        }
        self.status_message = format!("正在归档任务 {}…", confirm.title);
        vec![self.issue_host_rpc(
            &confirm.host_id,
            "agent.archive.request",
            json!({ "agentId": confirm.agent_id }),
            RequestKind::Generic,
        )]
    }

    pub fn task_board_refresh(&mut self) -> Vec<Action> {
        if let Some(panel) = self.task_board_panel_mut() {
            panel.error = None;
        }
        let actions = self.refresh_actions();
        self.status_message = "任务看板已刷新".to_owned();
        actions
    }

    pub(super) fn handle_task_board_attention_result(
        &mut self,
        host_id: &str,
        result: &Value,
    ) {
        let mut updated = 0usize;
        let snapshots = result
            .get("agents")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let single = result.get("agent").filter(|value| value.is_object()).cloned();
        for value in snapshots.into_iter().chain(single) {
            if let Some(mut agent) = AgentSnapshot::from_value(&value) {
                agent.host_id = host_id.to_owned();
                self.upsert_agent(agent);
                updated += 1;
            }
        }
        if updated > 0 {
            self.status_message = "已清除任务 attention".to_owned();
            if let Some(panel) = self.task_board_panel_mut() {
                panel.error = None;
            }
        } else if let Some(error) = result
            .get("error")
            .and_then(Value::as_str)
            .filter(|error| !error.trim().is_empty())
        {
            self.task_board_set_error(&format!("清除 attention 失败：{error}"));
        }
    }

    pub(super) fn handle_task_board_rpc_error(&mut self, method: &str, error: &str) {
        if !matches!(
            method,
            "agent.cancel.request" | "agent.archive.request" | AGENT_ATTENTION_CLEAR_METHOD
        ) {
            return;
        }
        if let Some(panel) = self.task_board_panel_mut() {
            panel.confirm_archive = None;
            panel.error = Some(format!("任务操作失败：{error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::state::RpcRequest;
    use super::*;
    use crate::client::protocol::Workspace;
    use crate::state::{StatusBucket, TaskBoardFocus};

    fn workspace(id: &str, title: &str, host: &str) -> Workspace {
        Workspace {
            id: id.to_owned(),
            project_id: "p1".to_owned(),
            name: title.to_owned(),
            title: Some(title.to_owned()),
            project_display_name: "Ait".to_owned(),
            workspace_directory: "/repo/ait".to_owned(),
            status: "done".to_owned(),
            host_id: host.to_owned(),
            ..Default::default()
        }
    }

    fn agent(
        id: &str,
        title: &str,
        host: &str,
        workspace: &str,
        status: &str,
        updated: &str,
    ) -> AgentSnapshot {
        AgentSnapshot {
            id: id.to_owned(),
            provider: "codex".to_owned(),
            cwd: "/repo/ait".to_owned(),
            workspace_id: Some(workspace.to_owned()),
            model: Some("gpt-5".to_owned()),
            status: status.to_owned(),
            title: Some(title.to_owned()),
            updated_at: Some(updated.to_owned()),
            host_id: host.to_owned(),
            ..Default::default()
        }
    }

    fn state_with_tasks() -> AppState {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.hosts = vec![
            HostInfo {
                id: LOCAL_HOST_ID.to_owned(),
                label: "Local".to_owned(),
                server_id: "srv-local".to_owned(),
                version: None,
            },
            HostInfo {
                id: "node-b".to_owned(),
                label: "RemoteB".to_owned(),
                server_id: "srv-b".to_owned(),
                version: None,
            },
        ];
        state.host_registry.ensure(LOCAL_HOST_ID).capabilities.push(AGENT_ATTENTION_CLEAR_METHOD.to_owned());
        state.workspaces = vec![
            workspace("w1", "ait", LOCAL_HOST_ID),
            workspace("w2", "docs", "node-b"),
        ];
        let mut needs = agent(
            "a-needs",
            "Fix permission",
            LOCAL_HOST_ID,
            "w1",
            "needs_input",
            "2026-12-21T10:00:00Z",
        );
        needs.requires_attention = true;
        needs.attention_reason = Some("permission".to_owned());
        let mut running = agent(
            "a-run",
            "Build feature",
            LOCAL_HOST_ID,
            "w1",
            "running",
            "2026-12-21T11:00:00Z",
        );
        running.requires_attention = false;
        let mut child = agent(
            "a-child",
            "Child helper",
            LOCAL_HOST_ID,
            "w1",
            "running",
            "2026-12-21T12:00:00Z",
        );
        child.parent_agent_id = Some("a-run".to_owned());
        let mut review = agent(
            "a-review",
            "Review diff",
            LOCAL_HOST_ID,
            "w1",
            "idle",
            "2026-12-21T09:00:00Z",
        );
        review.requires_attention = true;
        review.attention_reason = Some("finished".to_owned());
        let failed = agent(
            "a-failed",
            "Broken worker",
            "node-b",
            "w2",
            "error",
            "2026-12-21T08:00:00Z",
        );
        let done = agent(
            "a-done",
            "Ship docs",
            "node-b",
            "w2",
            "idle",
            "2026-12-21T07:00:00Z",
        );
        state.agents = vec![needs, running, child, review, failed, done];
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("a-done".to_owned());
        state
    }

    #[test]
    fn open_toggle_switches_panels_and_focus() {
        assert!(
            crate::client::protocol::CAPABILITIES.contains(&AGENT_ATTENTION_CLEAR_METHOD),
            "handshake must advertise attention clear capability"
        );
        let mut state = state_with_tasks();
        state.sidebar_panel = SidebarPanel::BotDirectory(Default::default());
        state.sidebar_panel = SidebarPanel::History(Default::default());
        state.sidebar_panel = SidebarPanel::Schedules(Default::default());
        state.focus = Focus::Timeline;
        state.mode = InputMode::Insert;
        state.sidebar_visible = false;

        let actions = state.open_task_board();
        assert!(actions.is_empty());
        assert!(state.is_task_board_open());
        assert!(state.bot_directory().is_none());
        assert!(!state.is_history_open());
        assert!(!state.is_schedules_open());
        assert_eq!(state.active_sidebar_panel(), crate::state::SidebarPanelKind::TaskBoard);
        assert!(state.sidebar_visible);
        assert_eq!(state.focus, Focus::Sidebar);
        assert_eq!(state.mode, InputMode::Normal);

        // Opening History/Schedules/Bot closes the Task Board (mutually exclusive).
        state.toggle_history_panel();
        assert!(!state.is_task_board_open());
        state.open_task_board();
        assert!(state.is_task_board_open());
        let _ = state.toggle_task_board_panel();
        assert!(!state.is_task_board_open());
        let _ = state.toggle_task_board_panel();
        assert!(state.is_task_board_open());
    }

    fn visible_ids(state: &AppState) -> Vec<String> {
        state
            .task_board_visible_keys()
            .into_iter()
            .map(|key| key.split('\u{1f}').nth(1).unwrap_or("").to_owned())
            .collect()
    }

    fn select_task(state: &mut AppState, id: &str) {
        let suffix = format!("\u{1f}{id}");
        let keys = state.task_board_visible_keys();
        let position = keys
            .iter()
            .position(|key| key.ends_with(&suffix))
            .unwrap_or_else(|| panic!("task {id} not visible in {keys:?}"));
        state.task_board_panel_mut().unwrap().selected = position;
    }

    #[test]
    fn rows_toggle_children_and_selection_clamps() {
        let mut state = state_with_tasks();
        state.open_task_board();
        let roots = visible_ids(&state);
        assert_eq!(roots.len(), 6);
        assert_eq!(roots[0], "a-needs");

        state.task_board_move_selection(1);
        assert_eq!(state.task_board_selected_key().unwrap(), crate::task_board::task_key(LOCAL_HOST_ID, "a-run"));
        // Child row follows its parent when children are visible.
        state.task_board_move_selection(1);
        assert_eq!(state.task_board_selected_key().unwrap(), crate::task_board::task_key(LOCAL_HOST_ID, "a-child"));

        state.task_board_toggle_children();
        let keys = state.task_board_visible_keys();
        assert_eq!(keys.len(), 5);
        assert!(keys.iter().all(|key| !key.ends_with("a-child")));
        // Selection stays in range after child rows disappear.
        assert_eq!(state.task_board_panel().unwrap().selected, 2);

        state.task_board_selection_home();
        assert_eq!(state.task_board_selected_key().unwrap(), crate::task_board::task_key(LOCAL_HOST_ID, "a-needs"));
        state.task_board_selection_end();
        assert_eq!(
            state.task_board_selected_key().unwrap(),
            crate::task_board::task_key("node-b", "a-done")
        );
        state.task_board_move_selection(10);
        assert_eq!(
            state.task_board_selected_key().unwrap(),
            crate::task_board::task_key("node-b", "a-done")
        );
        state.task_board_move_selection_page(-10);
        assert_eq!(state.task_board_selected_key().unwrap(), crate::task_board::task_key(LOCAL_HOST_ID, "a-needs"));
    }

    #[test]
    fn filters_search_sort_and_selection_flow() {
        use crate::task_board::{TaskLane, filter_task_board, task_lane};

        let mut state = state_with_tasks();
        state.open_task_board();

        // Host filter cycles all -> Local -> RemoteB -> all.
        state.task_board_cycle_host_filter(true);
        assert_eq!(state.task_board_host_filter_id().as_deref(), Some(LOCAL_HOST_ID));
        assert_eq!(state.task_board_host_filter_label(), "Local");
        assert_eq!(visible_ids(&state).len(), 4);
        state.task_board_cycle_host_filter(true);
        assert_eq!(state.task_board_host_filter_id().as_deref(), Some("node-b"));
        assert_eq!(visible_ids(&state).len(), 2);
        state.task_board_cycle_host_filter(true);
        assert_eq!(state.task_board_host_filter_id(), None);

        // Project filter cycles all -> Ait -> all; cycles within selected host.
        state.task_board_cycle_host_filter(true);
        state.task_board_cycle_project_filter(true);
        let project_key = state
            .task_board_panel()
            .unwrap()
            .project_filter
            .clone()
            .expect("project filter selected");
        assert_eq!(state.task_board_project_label(&project_key), "Ait");
        state.task_board_cycle_project_filter(true);
        assert!(state.task_board_panel().unwrap().project_filter.is_none());

        // Search submit filters across host/project; clear resets.
        state.task_board_cycle_host_filter(true);
        state.task_board_cycle_host_filter(true); // back to all
        state.task_board_focus_search();
        state.task_board_search_paste("helper");
        state.task_board_submit_search();
        assert_eq!(state.task_board_panel().unwrap().focus, TaskBoardFocus::List);
        assert_eq!(visible_ids(&state), vec!["a-run", "a-child"]);
        state.task_board_clear_search();
        assert_eq!(visible_ids(&state).len(), 6);

        // Sort toggles oldest first inside the Review lane.
        state.task_board_toggle_sort();
        let model = state.task_board_model();
        let filters = state.task_board_filters(state.task_board_panel().unwrap());
        let visible = filter_task_board(&model.roots, &filters);
        let review: Vec<&str> = visible
            .iter()
            .filter(|task| task_lane(task.bucket) == TaskLane::Review)
            .map(|task| task.agent.id.as_str())
            .collect();
        assert_eq!(review, vec!["a-failed", "a-review"]);
    }

    #[test]
    fn actions_stop_clear_attention_open_and_archive_confirmation() {
        let mut state = state_with_tasks();
        state.open_task_board();

        // a-needs is needs_input (not an active turn): stop is unavailable and archive is blocked.
        let actions = state.task_board_cancel_selected();
        assert!(actions.is_empty(), "needs_input task has no running turn to stop");
        assert!(
            state
                .task_board_panel()
                .unwrap()
                .error
                .as_deref()
                .is_some_and(|error| error.contains("未在运行"))
        );
        let actions = state.task_board_request_archive();
        assert!(actions.is_empty());
        assert!(state.task_board_panel().unwrap().confirm_archive.is_none());

        // Move to running root -> stop emits CancelAgent; archive blocked while active.
        state.task_board_move_selection(1);
        let actions = state.task_board_cancel_selected();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.cancel.request" && params["agentId"] == "a-run"
        ));
        assert!(state.task_board_request_archive().is_empty());
        assert!(state.task_board_panel().unwrap().confirm_archive.is_none());

        // Detail on a-review (attention, not active): clear attention emits request, archive asks confirmation.
        select_task(&mut state, "a-review");
        let actions = state.task_board_clear_selected_attention();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == AGENT_ATTENTION_CLEAR_METHOD && params["agentId"] == "a-review"
        ));

        let actions = state.task_board_request_archive();
        assert!(actions.is_empty());
        assert_eq!(
            state
                .task_board_panel()
                .unwrap()
                .confirm_archive
                .as_ref()
                .map(|confirm| confirm.agent_id.as_str()),
            Some("a-review")
        );
        state.task_board_cancel_archive();
        assert!(state.task_board_panel().unwrap().confirm_archive.is_none());
        state.task_board_request_archive();
        let actions = state.task_board_confirm_archive();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.archive.request" && params["agentId"] == "a-review"
        ));

        // Remote host attention clear routes via RequestTo.
        state.host_registry.set_capabilities("node-b", vec![AGENT_ATTENTION_CLEAR_METHOD.to_owned()]);
        let mut remote_attention = agent(
            "a-remote-attn",
            "Remote attention",
            "node-b",
            "w2",
            "idle",
            "2026-12-21T13:00:00Z",
        );
        remote_attention.requires_attention = true;
        remote_attention.attention_reason = Some("finished".to_owned());
        state.agents.push(remote_attention);
        select_task(&mut state, "a-remote-attn");
        let actions = state.task_board_clear_selected_attention();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { host_id, method, params, .. })]
                if host_id == "node-b"
                    && method == AGENT_ATTENTION_CLEAR_METHOD
                    && params["agentId"] == "a-remote-attn"
        ));
    }

    #[test]
    fn archive_confirm_returns_action_and_removes_agent() {
        let mut state = state_with_tasks();
        state.open_task_board();
        select_task(&mut state, "a-review");
        let _ = state.task_board_request_archive();
        let actions = state.task_board_confirm_archive();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.archive.request" && params["agentId"] == "a-review"
        ));
        state.on_rpc_result(
            "agent.archive.request",
            json!({"agentId": "a-review", "archivedAt": "2026-12-21T16:00:00Z"}),
        );
        assert!(state.agent_by_id("a-review").is_none());
        assert!(
            state
                .task_board_panel()
                .unwrap()
                .confirm_archive
                .is_none()
        );
        assert!(
            state
                .task_board_selected_key()
                .is_some_and(|key| !key.ends_with("\u{1f}a-review"))
        );
    }

    #[test]
    fn open_agent_uses_root_tab_or_subagent_tab() {
        let mut state = state_with_tasks();
        state.open_task_board();
        // Move to running root a-run.
        state.task_board_move_selection(1);
        let actions = state.task_board_open_selected_agent();
        assert_eq!(state.selected_agent.as_deref(), Some("a-run"));
        assert_eq!(state.focus, Focus::Timeline);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.timeline.set_subscription.request"
                    && params["agentIds"][0] == "a-run"
        )));
        assert!(!state.open_subagent_tabs.contains("a-run"));

        // Child task opens as explicit subagent tab and moves to its workspace.
        state.focus = Focus::Sidebar;
        let actions = state.open_task_board_agent_for(crate::task_board::task_key(
            LOCAL_HOST_ID,
            "a-child",
        ));
        assert_eq!(state.selected_agent.as_deref(), Some("a-child"));
        assert!(state.open_subagent_tabs.contains("a-child"));
        assert_eq!(state.focus, Focus::Timeline);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.timeline.set_subscription.request"
                    && params["agentIds"][0] == "a-child"
        )));

        // Bot dispatched top-level task also opens as explicit subagent tab.
        let mut bot_task = agent(
            "a-bot-task",
            "Bot dispatched",
            LOCAL_HOST_ID,
            "w1",
            "idle",
            "2026-12-21T14:00:00Z",
        );
        bot_task.bot_scope = Some("w1".to_owned());
        bot_task.bot_dispatched = true;
        state.agents.push(bot_task);
        state.focus = Focus::Sidebar;
        let _ = state.open_task_board_agent_for(crate::task_board::task_key(
            LOCAL_HOST_ID,
            "a-bot-task",
        ));
        assert_eq!(state.selected_agent.as_deref(), Some("a-bot-task"));
        assert!(state.open_subagent_tabs.contains("a-bot-task"));
    }

    #[test]
    fn attention_result_upserts_snapshot_and_error_sets_panel_error() {
        let mut state = state_with_tasks();
        state.open_task_board();

        state.handle_task_board_attention_result(
            LOCAL_HOST_ID,
            &json!({
                "agents": [{
                    "id": "a-review",
                    "provider": "codex",
                    "cwd": "/repo/ait",
                    "workspaceId": "w1",
                    "status": "idle",
                    "title": "Review diff",
                    "updatedAt": "2026-12-21T09:00:00Z",
                    "requiresAttention": false
                }]
            }),
        );
        let agent = state.agent_by_id("a-review").expect("agent");
        assert!(!agent.requires_attention);
        assert_eq!(
            agent
                .pending_permissions
                .len(),
            0
        );
        assert_eq!(state.status_message, "已清除任务 attention");

        state.handle_task_board_rpc_error(AGENT_ATTENTION_CLEAR_METHOD, "boom");
        assert!(
            state
                .task_board_panel()
                .unwrap()
                .error
                .as_deref()
                .is_some_and(|error| error.contains("boom"))
        );
    }

    #[test]
    fn board_model_flags_pending_and_waiting_tasks() {
        let mut state = state_with_tasks();
        state.open_task_board();
        let model = state.task_board_model();
        let needs = model
            .find(&crate::task_board::task_key(LOCAL_HOST_ID, "a-needs"))
            .expect("needs task");
        assert_eq!(needs.own_bucket, StatusBucket::NeedsInput);
        assert!(crate::task_board::task_awaiting_confirmation(
            &agent("idle", "Idle", LOCAL_HOST_ID, "w1", "idle", "t")
        ));
        assert!(!crate::task_board::task_awaiting_confirmation(
            &agent("run", "Run", LOCAL_HOST_ID, "w1", "running", "t")
        ));
    }

    #[test]
    fn task_board_k_does_not_close_during_search_or_confirm() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut state = state_with_tasks();
        state.open_task_board();
        state.task_board_focus_search();
        let actions = crate::ui::input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('K'), KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert!(state.task_board_panel().is_some(), "K in search must not close panel");
        assert_eq!(state.task_board_panel().unwrap().search.text(), "K");

        state.task_board_panel_mut().unwrap().focus = TaskBoardFocus::List;
        select_task(&mut state, "a-review");
        let _ = state.task_board_request_archive();
        assert!(state.task_board_panel().unwrap().confirm_archive.is_some());
        let actions = crate::ui::input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('K'), KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert!(state.task_board_panel().unwrap().confirm_archive.is_some());
    }
}
