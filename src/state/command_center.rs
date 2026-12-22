use std::cmp::Ordering;
use std::collections::HashMap;

use serde_json::{Value, json};

use crate::client::LOCAL_HOST_ID;
use crate::command_center::{
    CommandActionKind, CommandCenterItem, CommandCenterScore, CommandCenterSection,
    DEFAULT_CATEGORY_RESULT_LIMIT, DIRECTORY_SUGGESTIONS_METHOD, FILE_SEARCH_LIMIT,
    FileSearchEntry, ROOT_ACTIONS, join_subtitle_parts, parse_directory_suggestions, save_recent,
    score_search_fields,
};
use crate::ui::composer::Composer;

use super::{
    Action, AppState, Focus, InputMode, Modal, RequestContext, RequestOrigin, effective_host_id,
    page_selection,
};

const FILE_SEARCH_DEBOUNCE_TICKS: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommandCenterScope {
    #[default]
    All,
    Files,
}

impl CommandCenterScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Files => "文件",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::All => Self::Files,
            Self::Files => Self::All,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CommandCenterModal {
    pub query: Composer,
    pub scope: CommandCenterScope,
    pub selected_id: Option<String>,
    pub scroll: usize,
    pub file_workspace_id: Option<String>,
    pub file_host_id: String,
    pub file_cwd: Option<String>,
    pub file_supported: bool,
    pub file_entries: Vec<FileSearchEntry>,
    pub file_loading: bool,
    pub file_error: Option<String>,
    pub pending_debounce_ticks: Option<u8>,
    pub last_requested_query: Option<String>,
    pub inflight_query: Option<String>,
}

impl CommandCenterModal {
    pub fn raw_query(&self) -> &str {
        self.query.text()
    }

    /// Effective query for file search (strips a leading `@` trigger when in All scope).
    pub fn effective_file_query(&self) -> String {
        let trimmed = self.query.text().trim();
        if self.scope == CommandCenterScope::All
            && let Some(stripped) = trimmed.strip_prefix('@')
        {
            return stripped.trim_start().to_owned();
        }
        trimmed.to_owned()
    }

    /// Whether file search should run for the current scope/query.
    pub fn should_search_files(&self) -> bool {
        if !self.file_supported || self.file_cwd.is_none() {
            return false;
        }
        self.scope == CommandCenterScope::Files || !self.query.text().trim().is_empty()
    }

    pub fn on_query_changed(&mut self) {
        self.selected_id = None;
        self.scroll = 0;
        self.schedule_file_search();
    }

    pub fn set_scope(&mut self, scope: CommandCenterScope) -> bool {
        if self.scope == scope {
            return false;
        }
        self.scope = scope;
        if scope == CommandCenterScope::Files {
            let text = self.query.text().to_owned();
            if let Some(rest) = text.strip_prefix('@') {
                self.query.set_text(rest.trim_start().to_owned());
            }
        }
        self.selected_id = None;
        self.scroll = 0;
        self.schedule_file_search();
        true
    }

    pub fn schedule_file_search(&mut self) {
        if !self.should_search_files() {
            self.pending_debounce_ticks = None;
            self.file_loading = false;
            self.file_error = None;
            self.file_entries.clear();
            self.last_requested_query = None;
            return;
        }
        let query = self.effective_file_query();
        if self.last_requested_query.as_deref() == Some(query.as_str())
            && !self.file_loading
            && self.file_error.is_none()
        {
            self.pending_debounce_ticks = None;
            return;
        }
        self.file_loading = true;
        self.file_error = None;
        if query.is_empty() {
            // Immediate fetch when switching to Files scope with empty query.
            self.pending_debounce_ticks = Some(0);
        } else {
            self.pending_debounce_ticks = Some(FILE_SEARCH_DEBOUNCE_TICKS);
        }
    }
}

impl AppState {
    pub fn host_supports_directory_suggestions(&self, host_id: &str) -> bool {
        let host_id = effective_host_id(host_id);
        if host_id == LOCAL_HOST_ID {
            self.supports_method(DIRECTORY_SUGGESTIONS_METHOD)
        } else {
            self.host_capabilities
                .get(host_id)
                .is_some_and(|caps| caps.iter().any(|c| c == DIRECTORY_SUGGESTIONS_METHOD))
        }
    }

    fn command_center_file_target(&self) -> (Option<String>, String, Option<String>) {
        if let Some(ws_id) = self.selected_workspace.as_deref()
            && let Some(ws) = self.workspaces.iter().find(|w| w.id == ws_id)
            && !ws.workspace_directory.trim().is_empty()
        {
            return (
                Some(ws.id.clone()),
                effective_host_id(&ws.host_id).to_owned(),
                Some(ws.workspace_directory.clone()),
            );
        }
        if let Some(agent_id) = self.selected_agent.as_deref()
            && let Some(agent) = self.agent_by_id(agent_id)
            && !agent.cwd.trim().is_empty()
        {
            return (
                agent.workspace_id.clone(),
                effective_host_id(&agent.host_id).to_owned(),
                Some(agent.cwd.clone()),
            );
        }
        (None, LOCAL_HOST_ID.to_owned(), None)
    }

    pub fn open_command_center(&mut self) -> Vec<Action> {
        let (file_workspace_id, file_host_id, file_cwd) = self.command_center_file_target();
        let file_supported = self.host_supports_directory_suggestions(&file_host_id);
        let modal = CommandCenterModal {
            file_workspace_id,
            file_host_id,
            file_cwd,
            file_supported,
            ..Default::default()
        };
        self.modal = Some(Modal::CommandCenter(Box::new(modal)));
        Vec::new()
    }

    pub fn toggle_command_center(&mut self) -> Vec<Action> {
        if matches!(self.modal, Some(Modal::CommandCenter(_))) {
            self.modal = None;
            Vec::new()
        } else {
            self.open_command_center()
        }
    }

    pub fn poll_command_center(&mut self) -> Vec<Action> {
        let Some(Modal::CommandCenter(modal)) = &mut self.modal else {
            return Vec::new();
        };
        let Some(ticks) = modal.pending_debounce_ticks else {
            return Vec::new();
        };
        if ticks > 0 {
            modal.pending_debounce_ticks = Some(ticks - 1);
            return Vec::new();
        }
        modal.pending_debounce_ticks = None;
        self.dispatch_command_center_file_search()
    }

    pub fn dispatch_command_center_file_search(&mut self) -> Vec<Action> {
        let Some(Modal::CommandCenter(modal)) = &mut self.modal else {
            return Vec::new();
        };
        if !modal.should_search_files() {
            modal.file_loading = false;
            return Vec::new();
        }
        let Some(cwd) = modal.file_cwd.clone() else {
            modal.file_loading = false;
            return Vec::new();
        };
        let host_id = modal.file_host_id.clone();
        let query = modal.effective_file_query();
        modal.file_loading = true;
        modal.file_error = None;
        modal.last_requested_query = Some(query.clone());
        modal.inflight_query = Some(query.clone());

        let params = json!({
            "cwd": cwd,
            "query": query,
            "includeFiles": true,
            "includeDirectories": false,
            "limit": FILE_SEARCH_LIMIT,
        });
        if effective_host_id(&host_id) == LOCAL_HOST_ID {
            vec![Action::Request {
                method: DIRECTORY_SUGGESTIONS_METHOD.to_owned(),
                params,
            }]
        } else {
            vec![Action::RequestTo {
                host_id,
                method: DIRECTORY_SUGGESTIONS_METHOD.to_owned(),
                params,
            }]
        }
    }

    pub(super) fn on_directory_suggestions_result(
        &mut self,
        host_id: &str,
        result: Value,
        context: Option<&RequestContext>,
    ) {
        let Some(Modal::CommandCenter(modal)) = &mut self.modal else {
            return;
        };
        if effective_host_id(&modal.file_host_id) != effective_host_id(host_id) {
            return;
        }
        let expected = modal.effective_file_query();
        let context_query = context.and_then(|ctx| match &ctx.origin {
            RequestOrigin::CommandCenterFileSearch { cwd, query } => {
                Some((cwd.clone(), query.clone()))
            }
            _ => None,
        });
        if let Some((cwd, query)) = context_query {
            if modal.file_cwd.as_deref() != Some(cwd.as_str())
                || query != expected
                || modal.inflight_query.as_deref() != Some(query.as_str())
            {
                return;
            }
        } else if modal.inflight_query.as_deref() != Some(expected.as_str()) {
            return;
        }
        modal.inflight_query = None;
        let parsed = parse_directory_suggestions(&result);
        modal.file_loading = false;
        modal.file_error = parsed.error;
        modal.file_entries = parsed.entries;
    }

    pub(super) fn on_directory_suggestions_error(
        &mut self,
        host_id: &str,
        message: String,
        context: Option<&RequestContext>,
    ) {
        let Some(Modal::CommandCenter(modal)) = &mut self.modal else {
            return;
        };
        if effective_host_id(&modal.file_host_id) != effective_host_id(host_id) {
            return;
        }
        let expected = modal.effective_file_query();
        let context_query = context.and_then(|ctx| match &ctx.origin {
            RequestOrigin::CommandCenterFileSearch { cwd, query } => {
                Some((cwd.clone(), query.clone()))
            }
            _ => None,
        });
        if let Some((cwd, query)) = context_query {
            if modal.file_cwd.as_deref() != Some(cwd.as_str())
                || query != expected
                || modal.inflight_query.as_deref() != Some(query.as_str())
            {
                return;
            }
        } else if modal.inflight_query.as_deref() != Some(expected.as_str()) {
            return;
        }
        modal.inflight_query = None;
        modal.file_loading = false;
        modal.file_entries.clear();
        modal.file_error = Some(message);
    }

    pub fn command_center_sections(&self) -> Vec<CommandCenterSection> {
        let Some(Modal::CommandCenter(modal)) = self.modal.as_ref() else {
            return Vec::new();
        };
        let query = modal.raw_query().trim();
        let show_host = self.hosts.len() > 1;

        if modal.scope == CommandCenterScope::Files {
            let file_ws = modal
                .file_workspace_id
                .clone()
                .or_else(|| self.selected_workspace.clone())
                .unwrap_or_else(|| super::OTHER_WORKSPACE_ID.to_owned());
            let file_host = modal.file_host_id.clone();
            let file_cwd = modal.file_cwd.clone().unwrap_or_default();
            let items = modal
                .file_entries
                .iter()
                .map(|entry| CommandCenterItem::File {
                    id: format!("file:{}", entry.path),
                    workspace_id: file_ws.clone(),
                    host_id: file_host.clone(),
                    cwd: file_cwd.clone(),
                    path: entry.path.clone(),
                    name: entry.name.clone(),
                    directory: entry.directory.clone(),
                })
                .collect::<Vec<_>>();
            return if items.is_empty() {
                Vec::new()
            } else {
                vec![CommandCenterSection {
                    id: "files",
                    title: "文件",
                    items,
                }]
            };
        }

        // 1. Build actions
        let mut action_scored: Vec<(Option<CommandCenterScore>, usize, CommandCenterItem)> =
            Vec::new();
        for (idx, spec) in ROOT_ACTIONS.iter().enumerate() {
            if query.is_empty() && !spec.always_visible {
                continue;
            }
            let score = if query.is_empty() {
                None
            } else {
                let mut visible = vec![spec.title];
                if let Some(sub) = spec.subtitle {
                    visible.push(sub);
                }
                let matched = score_search_fields(query, &visible, spec.keywords);
                if matched.is_none() {
                    continue;
                }
                matched
            };
            action_scored.push((
                score,
                idx,
                CommandCenterItem::Action {
                    id: spec.id.to_owned(),
                    kind: spec.kind,
                    title: spec.title.to_owned(),
                    subtitle: spec.subtitle.map(ToOwned::to_owned),
                    shortcut: spec.shortcut.map(ToOwned::to_owned),
                },
            ));
        }
        if !query.is_empty() {
            action_scored.sort_by(|a, b| match (a.0, b.0) {
                (Some(sa), Some(sb)) => sa.cmp_full(&sb).then_with(|| a.1.cmp(&b.1)),
                _ => a.1.cmp(&b.1),
            });
        }
        let action_items: Vec<CommandCenterItem> =
            action_scored.into_iter().map(|(_, _, item)| item).collect();

        // 2. Build workspaces
        let mut workspace_title_by_id: HashMap<&str, String> = HashMap::new();
        let mut workspace_rows: Vec<(Option<CommandCenterScore>, CommandCenterItem)> = Vec::new();
        for ws in &self.workspaces {
            let title = ws
                .title
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or(&ws.name)
                .to_owned();
            workspace_title_by_id.insert(ws.id.as_str(), title.clone());
            let project = ws
                .project_custom_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(ws.project_display_name.as_str());
            let host_label = show_host.then(|| self.host_display_label(&ws.host_id));
            let subtitle = join_subtitle_parts([
                host_label.as_deref(),
                (!project.is_empty() && project != title).then_some(project),
                (!ws.status.is_empty()).then_some(ws.status.as_str()),
            ]);
            let activity_at = ws
                .activity_at
                .as_deref()
                .or(ws.status_entered_at.as_deref())
                .unwrap_or("")
                .to_owned();
            let score = if query.is_empty() {
                None
            } else {
                let matched = score_search_fields(
                    query,
                    &[title.as_str(), subtitle.as_str()],
                    &[ws.workspace_directory.as_str(), ws.name.as_str()],
                );
                if matched.is_none() {
                    continue;
                }
                matched
            };
            workspace_rows.push((
                score,
                CommandCenterItem::Workspace {
                    id: format!("workspace:{}", ws.id),
                    workspace_id: ws.id.clone(),
                    host_id: effective_host_id(&ws.host_id).to_owned(),
                    title,
                    subtitle,
                    activity_at,
                },
            ));
        }
        workspace_rows.sort_by(|(sa, ia), (sb, ib)| {
            let score_ord = match (sa, sb) {
                (Some(a), Some(b)) => a.cmp_built_in(b),
                _ => Ordering::Equal,
            };
            let act_a = match ia {
                CommandCenterItem::Workspace { activity_at, .. } => activity_at.as_str(),
                _ => "",
            };
            let act_b = match ib {
                CommandCenterItem::Workspace { activity_at, .. } => activity_at.as_str(),
                _ => "",
            };
            score_ord.then_with(|| act_b.cmp(act_a))
        });
        if query.is_empty() {
            workspace_rows.truncate(DEFAULT_CATEGORY_RESULT_LIMIT);
        }
        let workspace_items: Vec<CommandCenterItem> =
            workspace_rows.into_iter().map(|(_, item)| item).collect();

        // 3. Build agents (including subagents)
        let mut agent_rows: Vec<(Option<CommandCenterScore>, CommandCenterItem)> = Vec::new();
        for agent in &self.agents {
            let title = agent
                .title
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or("New agent")
                .to_owned();
            let ws_title = agent
                .workspace_id
                .as_deref()
                .and_then(|id| workspace_title_by_id.get(id))
                .map(String::as_str);
            let host_label = show_host.then(|| self.host_display_label(&agent.host_id));
            let is_subagent = !self.is_workspace_root_agent(agent);
            let role_tag = if agent.parent_agent_id.is_some() {
                Some("subagent")
            } else if agent.is_bot_dispatched() {
                Some("bot")
            } else {
                None
            };
            let subtitle = join_subtitle_parts([
                host_label.as_deref(),
                ws_title,
                role_tag,
                (!agent.provider.is_empty()).then_some(agent.provider.as_str()),
            ]);
            let activity_at = agent.updated_at.clone().unwrap_or_default();
            let score = if query.is_empty() {
                None
            } else {
                let matched = score_search_fields(
                    query,
                    &[title.as_str(), subtitle.as_str()],
                    &[agent.cwd.as_str(), agent.model.as_deref().unwrap_or("")],
                );
                if matched.is_none() {
                    continue;
                }
                matched
            };
            agent_rows.push((
                score,
                CommandCenterItem::Agent {
                    id: format!("agent:{}", agent.id),
                    agent_id: agent.id.clone(),
                    workspace_id: agent.workspace_id.clone(),
                    host_id: effective_host_id(&agent.host_id).to_owned(),
                    title,
                    subtitle,
                    status: agent.status.clone(),
                    is_subagent,
                    activity_at,
                },
            ));
        }
        agent_rows.sort_by(|(sa, ia), (sb, ib)| {
            let score_ord = match (sa, sb) {
                (Some(a), Some(b)) => a.cmp_built_in(b),
                _ => Ordering::Equal,
            };
            let act_a = match ia {
                CommandCenterItem::Agent { activity_at, .. } => activity_at.as_str(),
                _ => "",
            };
            let act_b = match ib {
                CommandCenterItem::Agent { activity_at, .. } => activity_at.as_str(),
                _ => "",
            };
            score_ord.then_with(|| act_b.cmp(act_a))
        });
        if query.is_empty() {
            agent_rows.truncate(DEFAULT_CATEGORY_RESULT_LIMIT);
        }
        let agent_items: Vec<CommandCenterItem> =
            agent_rows.into_iter().map(|(_, item)| item).collect();

        // 4. Build recent section (only on empty query)
        let mut sections: Vec<CommandCenterSection> = Vec::new();
        if query.is_empty() && !self.command_center_recent.ids.is_empty() {
            let mut recent_items: Vec<CommandCenterItem> = Vec::new();
            for recent_id in &self.command_center_recent.ids {
                if recent_items.len() >= DEFAULT_CATEGORY_RESULT_LIMIT {
                    break;
                }
                if let Some(found) =
                    self.resolve_recent_item(recent_id, &workspace_title_by_id, show_host)
                {
                    recent_items.push(found);
                }
            }
            if !recent_items.is_empty() {
                sections.push(CommandCenterSection {
                    id: "recent",
                    title: "最近使用",
                    items: recent_items,
                });
            }
        }

        if !action_items.is_empty() {
            sections.push(CommandCenterSection {
                id: "actions",
                title: "动作",
                items: action_items,
            });
        }
        if !workspace_items.is_empty() {
            sections.push(CommandCenterSection {
                id: "workspaces",
                title: "Workspaces",
                items: workspace_items,
            });
        }
        if !agent_items.is_empty() {
            sections.push(CommandCenterSection {
                id: "agents",
                title: "Agents",
                items: agent_items,
            });
        }
        if !query.is_empty() && !modal.file_entries.is_empty() {
            let file_ws = modal
                .file_workspace_id
                .clone()
                .or_else(|| self.selected_workspace.clone())
                .unwrap_or_else(|| super::OTHER_WORKSPACE_ID.to_owned());
            let file_host = modal.file_host_id.clone();
            let file_cwd = modal.file_cwd.clone().unwrap_or_default();
            let file_items = modal
                .file_entries
                .iter()
                .map(|entry| CommandCenterItem::File {
                    id: format!("file:{}", entry.path),
                    workspace_id: file_ws.clone(),
                    host_id: file_host.clone(),
                    cwd: file_cwd.clone(),
                    path: entry.path.clone(),
                    name: entry.name.clone(),
                    directory: entry.directory.clone(),
                })
                .collect();
            sections.push(CommandCenterSection {
                id: "files",
                title: "文件",
                items: file_items,
            });
        }

        sections
    }

    fn resolve_recent_item(
        &self,
        id: &str,
        workspace_title_by_id: &HashMap<&str, String>,
        show_host: bool,
    ) -> Option<CommandCenterItem> {
        if let Some(spec) = ROOT_ACTIONS.iter().find(|s| s.id == id) {
            return Some(CommandCenterItem::Action {
                id: format!("recent:{}", spec.id),
                kind: spec.kind,
                title: spec.title.to_owned(),
                subtitle: spec.subtitle.map(ToOwned::to_owned),
                shortcut: spec.shortcut.map(ToOwned::to_owned),
            });
        }
        if let Some(ws_id) = id.strip_prefix("workspace:")
            && let Some(ws) = self.workspaces.iter().find(|w| w.id == ws_id)
        {
            let title = ws
                .title
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or(&ws.name)
                .to_owned();
            let host_label = show_host.then(|| self.host_display_label(&ws.host_id));
            let subtitle = join_subtitle_parts([
                host_label.as_deref(),
                (!ws.status.is_empty()).then_some(ws.status.as_str()),
            ]);
            return Some(CommandCenterItem::Workspace {
                id: format!("recent:workspace:{}", ws.id),
                workspace_id: ws.id.clone(),
                host_id: effective_host_id(&ws.host_id).to_owned(),
                title,
                subtitle,
                activity_at: ws.activity_at.clone().unwrap_or_default(),
            });
        }
        if let Some(agent_id) = id.strip_prefix("agent:")
            && let Some(agent) = self.agents.iter().find(|a| a.id == agent_id)
        {
            let title = agent
                .title
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or("New agent")
                .to_owned();
            let ws_title = agent
                .workspace_id
                .as_deref()
                .and_then(|wid| workspace_title_by_id.get(wid))
                .map(String::as_str);
            let host_label = show_host.then(|| self.host_display_label(&agent.host_id));
            let is_subagent = !self.is_workspace_root_agent(agent);
            let role_tag = if agent.parent_agent_id.is_some() {
                Some("subagent")
            } else if agent.is_bot_dispatched() {
                Some("bot")
            } else {
                None
            };
            let subtitle = join_subtitle_parts([host_label.as_deref(), ws_title, role_tag]);
            return Some(CommandCenterItem::Agent {
                id: format!("recent:agent:{}", agent.id),
                agent_id: agent.id.clone(),
                workspace_id: agent.workspace_id.clone(),
                host_id: effective_host_id(&agent.host_id).to_owned(),
                title,
                subtitle,
                status: agent.status.clone(),
                is_subagent,
                activity_at: agent.updated_at.clone().unwrap_or_default(),
            });
        }
        None
    }

    pub fn command_center_flat_items(&self) -> Vec<CommandCenterItem> {
        self.command_center_sections()
            .into_iter()
            .flat_map(|section| section.items)
            .collect()
    }

    pub fn command_center_selected_index(&self, items: &[CommandCenterItem]) -> Option<usize> {
        if items.is_empty() {
            return None;
        }
        let selected_id = match self.modal.as_ref() {
            Some(Modal::CommandCenter(modal)) => modal.selected_id.as_deref(),
            _ => return None,
        };
        if let Some(id) = selected_id
            && let Some(pos) = items.iter().position(|item| item.id() == id)
        {
            return Some(pos);
        }
        Some(0)
    }

    pub fn move_command_center_selection(&mut self, delta: isize) {
        let items = self.command_center_flat_items();
        if items.is_empty() {
            if let Some(Modal::CommandCenter(modal)) = &mut self.modal {
                modal.selected_id = None;
            }
            return;
        }
        let current = self.command_center_selected_index(&items).unwrap_or(0) as isize;
        let len = items.len() as isize;
        let next = (current + delta).rem_euclid(len) as usize;
        if let Some(Modal::CommandCenter(modal)) = &mut self.modal {
            modal.selected_id = Some(items[next].id().to_owned());
        }
    }

    /// PageUp/PageDown jumps through Command Center results, clamped at both ends.
    pub fn move_command_center_selection_page(&mut self, delta: isize) {
        let items = self.command_center_flat_items();
        if items.is_empty() {
            if let Some(Modal::CommandCenter(modal)) = &mut self.modal {
                modal.selected_id = None;
            }
            return;
        }
        let current = self.command_center_selected_index(&items).unwrap_or(0);
        let next = page_selection(current, delta, items.len());
        if let Some(Modal::CommandCenter(modal)) = &mut self.modal {
            modal.selected_id = Some(items[next].id().to_owned());
        }
    }

    pub fn confirm_command_center_selection(&mut self) -> Vec<Action> {
        let items = self.command_center_flat_items();
        let Some(idx) = self.command_center_selected_index(&items) else {
            return Vec::new();
        };
        self.execute_command_center_item(items[idx].clone())
    }

    /// Insert the currently selected Command Center file item as `@path ` into
    /// the active Agent Composer and enter Insert mode (`Ctrl+I`).
    pub fn insert_command_center_file_selection(&mut self) -> Vec<Action> {
        let items = self.command_center_flat_items();
        let Some(idx) = self.command_center_selected_index(&items) else {
            return Vec::new();
        };
        let CommandCenterItem::File { path, .. } = &items[idx] else {
            return Vec::new();
        };
        let path = path.clone();
        self.modal = None;
        if self.selected_agent.is_some() && !self.is_file_tab_active() {
            let needs_space = !self.composer.is_empty()
                && !self
                    .composer
                    .text()
                    .chars()
                    .last()
                    .is_some_and(char::is_whitespace);
            if needs_space {
                self.composer.insert_char(' ');
            }
            let mention = crate::autocomplete::format_file_mention(&path);
            self.composer.insert_str(&format!("{mention} "));
            self.mode = InputMode::Insert;
            self.status_message = format!("Inserted file reference: {mention}");
        } else {
            let mention = crate::autocomplete::format_file_mention(&path);
            self.status_message = format!("请先切回 Agent Tab 再插入 {mention}");
        }
        Vec::new()
    }

    pub fn execute_command_center_index(&mut self, index: usize) -> Vec<Action> {
        let items = self.command_center_flat_items();
        let Some(item) = items.get(index).cloned() else {
            return Vec::new();
        };
        self.execute_command_center_item(item)
    }

    pub fn execute_command_center_item(&mut self, item: CommandCenterItem) -> Vec<Action> {
        // Special action: switch to Files scope inside Command Center without closing.
        if let CommandCenterItem::Action {
            kind: CommandActionKind::SearchFiles,
            ..
        } = &item
        {
            if let Some(Modal::CommandCenter(modal)) = &mut self.modal {
                modal.set_scope(CommandCenterScope::Files);
                if modal.pending_debounce_ticks == Some(0) {
                    modal.pending_debounce_ticks = None;
                    return self.dispatch_command_center_file_search();
                }
            }
            return Vec::new();
        }

        // Record into recent history (strip `recent:` prefix; skip file paths to keep config clean).
        let record_id = match &item {
            CommandCenterItem::File { .. } => None,
            other => Some(
                other
                    .id()
                    .strip_prefix("recent:")
                    .unwrap_or(other.id())
                    .to_owned(),
            ),
        };
        if let Some(id) = record_id {
            self.command_center_recent.record(&id);
            if !cfg!(test) {
                save_recent(&self.command_center_recent);
            }
        }

        self.modal = None;

        match item {
            CommandCenterItem::Workspace { workspace_id, .. } => {
                self.focus = Focus::Timeline;
                self.select_workspace(workspace_id)
            }
            CommandCenterItem::Agent {
                agent_id,
                workspace_id,
                is_subagent,
                ..
            } => {
                self.focus = Focus::Timeline;
                if is_subagent {
                    self.open_subagent(agent_id)
                } else {
                    let mut actions = Vec::new();
                    if let Some(ws_id) = workspace_id
                        && self.selected_workspace.as_deref() != Some(ws_id.as_str())
                    {
                        actions.extend(self.select_workspace(ws_id));
                    }
                    actions.extend(self.select_agent(agent_id));
                    actions
                }
            }
            CommandCenterItem::File {
                workspace_id,
                host_id,
                cwd,
                path,
                ..
            } => {
                if cwd.trim().is_empty() {
                    self.status_message = format!("无法打开文件 {path}：缺少工作区目录");
                    Vec::new()
                } else {
                    self.open_file_tab(workspace_id, host_id, cwd, path)
                }
            }
            CommandCenterItem::Action { kind, .. } => match kind {
                CommandActionKind::NewWorkspace => self.open_new_workspace_modal(),
                CommandActionKind::NewAgent => self.open_new_agent_modal(),
                CommandActionKind::OpenTaskBoard => self.open_task_board(),
                CommandActionKind::OpenHistory => self.open_history_modal(),
                CommandActionKind::OpenSchedules => self.open_schedules_modal(),
                CommandActionKind::OpenGlobalBots => self.open_bot_directory(),
                CommandActionKind::OpenCurrentBot => self.open_bot_tab(),
                CommandActionKind::OpenUsage => self.open_usage_modal(),
                CommandActionKind::OpenGitDiff => self.open_git_diff_modal(),
                CommandActionKind::OpenOnline => {
                    self.open_online_modal();
                    Vec::new()
                }
                CommandActionKind::OpenHelp => {
                    self.modal = Some(Modal::Help);
                    self.help_scroll = 0;
                    self.help_page_rows = 0;
                    Vec::new()
                }
                CommandActionKind::ToggleSidebar => {
                    self.sidebar_visible = !self.sidebar_visible;
                    Vec::new()
                }
                CommandActionKind::CycleSidebarGrouping => {
                    self.toggle_sidebar_group_mode();
                    Vec::new()
                }
                CommandActionKind::ToggleTimelineMode => {
                    self.toggle_timeline_mode();
                    Vec::new()
                }
                CommandActionKind::Refresh => self.refresh_actions(),
                CommandActionKind::RenameCurrentAgent => self.open_rename_agent_modal(),
                CommandActionKind::RenameCurrentWorkspace => self.open_rename_workspace_modal(),
                CommandActionKind::ArchiveCurrentWorkspace => self.open_archive_workspace_modal(),
                CommandActionKind::ShareFile => self.open_share_file_modal(),
                CommandActionKind::SearchFiles => Vec::new(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::protocol::{AgentSnapshot, Workspace};
    use crate::state::HostInfo;

    fn make_workspace(id: &str, title: &str, dir: &str, host_id: &str, act: &str) -> Workspace {
        Workspace {
            id: id.to_owned(),
            project_id: "proj-1".to_owned(),
            name: title.to_owned(),
            title: Some(title.to_owned()),
            project_display_name: "ait".to_owned(),
            project_custom_name: None,
            workspace_directory: dir.to_owned(),
            status: "idle".to_owned(),
            pinned_at: None,
            status_entered_at: Some(act.to_owned()),
            activity_at: Some(act.to_owned()),
            labels: Vec::new(),
            host_id: host_id.to_owned(),
        }
    }

    fn make_agent(
        id: &str,
        ws_id: &str,
        title: &str,
        parent: Option<&str>,
        host_id: &str,
        updated: &str,
    ) -> AgentSnapshot {
        AgentSnapshot {
            id: id.to_owned(),
            provider: "claude".to_owned(),
            cwd: "/repo/ait".to_owned(),
            workspace_id: Some(ws_id.to_owned()),
            model: Some("sonnet".to_owned()),
            thinking: None,
            mode: None,
            mode_id: None,
            available_modes: Vec::new(),
            status: "idle".to_owned(),
            title: Some(title.to_owned()),
            pending_permissions: Vec::new(),
            requires_attention: false,
            attention_reason: None,
            updated_at: Some(updated.to_owned()),
            last_error: None,
            active_turn: None,
            host_id: host_id.to_owned(),
            parent_agent_id: parent.map(ToOwned::to_owned),
            bot_scope: None,
            bot_dispatched: false,
            archived_at: None,
            last_usage: None,
            prompt_suggestion: None,
            rewind: Default::default(),
        }
    }

    fn test_state() -> AppState {
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.server_capabilities = vec![DIRECTORY_SUGGESTIONS_METHOD.to_owned()];
        state.workspaces = vec![
            make_workspace(
                "ws_1",
                "Alpha Repo",
                "/repo/alpha",
                LOCAL_HOST_ID,
                "2026-12-21T10:00:00Z",
            ),
            make_workspace(
                "ws_2",
                "Beta Service",
                "/repo/beta",
                LOCAL_HOST_ID,
                "2026-12-21T11:00:00Z",
            ),
        ];
        state.agents = vec![
            make_agent(
                "ag_1",
                "ws_1",
                "Fix login bug",
                None,
                LOCAL_HOST_ID,
                "2026-12-21T10:30:00Z",
            ),
            make_agent(
                "ag_sub",
                "ws_1",
                "Research helper",
                Some("ag_1"),
                LOCAL_HOST_ID,
                "2026-12-21T10:40:00Z",
            ),
            make_agent(
                "ag_2",
                "ws_2",
                "Deploy worker",
                None,
                LOCAL_HOST_ID,
                "2026-12-21T11:30:00Z",
            ),
        ];
        state.selected_workspace = Some("ws_1".to_owned());
        state.selected_agent = Some("ag_1".to_owned());
        state
    }

    #[test]
    fn command_center_sections_group_filter_and_rank_results() {
        let mut state = test_state();
        state.open_command_center();

        let sections = state.command_center_sections();
        let ids: Vec<&str> = sections.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec!["actions", "workspaces", "agents"]);
        // Empty query orders workspaces/agents by recency desc.
        if let CommandCenterItem::Workspace { workspace_id, .. } = &sections[1].items[0] {
            assert_eq!(workspace_id, "ws_2");
        } else {
            panic!("expected workspace item");
        }

        // Typing filters across actions, workspaces, agents
        if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
            modal.query.set_text("beta");
            modal.on_query_changed();
        }
        let filtered = state.command_center_flat_items();
        assert!(filtered.iter().any(|item| matches!(
            item,
            CommandCenterItem::Workspace { workspace_id, .. } if workspace_id == "ws_2"
        )));
        assert!(!filtered.iter().any(|item| matches!(
            item,
            CommandCenterItem::Workspace { workspace_id, .. } if workspace_id == "ws_1"
        )));
    }

    #[test]
    fn command_center_opens_bot_dispatched_task_as_explicit_tab() {
        let mut state = test_state();
        let mut bot_task = make_agent(
            "ag_bot_task",
            "ws_1",
            "Bot dispatched task",
            None,
            LOCAL_HOST_ID,
            "2026-12-21T06:13:00Z",
        );
        bot_task.bot_scope = Some("ws_1".to_owned());
        bot_task.bot_dispatched = true;
        state.agents.push(bot_task);
        assert!(
            !state
                .tab_agents_in_workspace("ws_1")
                .iter()
                .any(|a| a.id == "ag_bot_task")
        );

        state.open_command_center();
        let item = state
            .command_center_flat_items()
            .into_iter()
            .find(|i| matches!(i, CommandCenterItem::Agent { agent_id, .. } if agent_id == "ag_bot_task"))
            .expect("bot task item");
        let _ = state.execute_command_center_item(item);
        assert_eq!(state.selected_agent.as_deref(), Some("ag_bot_task"));
        assert!(state.open_subagent_tabs.contains("ag_bot_task"));
        assert!(
            state
                .tab_agents_in_workspace("ws_1")
                .iter()
                .any(|a| a.id == "ag_bot_task")
        );
    }

    #[test]
    fn command_center_executes_workspace_subagent_action_and_records_recent() {
        let mut state = test_state();
        state.open_command_center();

        // Execute subagent: opens subagent tab and records recent.
        let sub_item = state
            .command_center_flat_items()
            .into_iter()
            .find(
                |i| matches!(i, CommandCenterItem::Agent { agent_id, .. } if agent_id == "ag_sub"),
            )
            .expect("subagent item");
        let _ = state.execute_command_center_item(sub_item);
        assert!(state.modal.is_none());
        assert_eq!(state.selected_agent.as_deref(), Some("ag_sub"));
        assert!(state.open_subagent_tabs.contains("ag_sub"));
        assert_eq!(
            state.command_center_recent.ids.first().map(String::as_str),
            Some("agent:ag_sub")
        );

        // Re-opening shows Recent section first on empty query.
        state.open_command_center();
        let sections = state.command_center_sections();
        assert_eq!(sections[0].id, "recent");
        assert_eq!(sections[0].items[0].id(), "recent:agent:ag_sub");
    }

    #[test]
    fn command_center_file_search_debounces_routes_and_inserts_reference() {
        let mut state = test_state();
        state.open_command_center();

        if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
            modal.query.set_text("main");
            modal.on_query_changed();
            assert_eq!(modal.pending_debounce_ticks, Some(1));
        }

        // First tick decrements debounce to 0, second tick dispatches RPC.
        assert!(state.poll_command_center().is_empty());
        let actions = state.poll_command_center();
        assert_eq!(actions.len(), 1);
        match &actions[0] {
            Action::Request { method, params } => {
                assert_eq!(method, DIRECTORY_SUGGESTIONS_METHOD);
                assert_eq!(params["cwd"], "/repo/alpha");
                assert_eq!(params["query"], "main");
                assert_eq!(params["includeFiles"], true);
                assert_eq!(params["includeDirectories"], false);
                assert_eq!(params["limit"], 100);
            }
            other => panic!("expected Request, got {other:?}"),
        }

        // Receive response
        state.on_directory_suggestions_result(
            LOCAL_HOST_ID,
            json!({
                "directories": [],
                "entries": [
                    { "path": "src/main.rs", "kind": "file" }
                ],
                "error": null,
                "requestId": "r1"
            }),
            None,
        );
        let file_item = state
            .command_center_flat_items()
            .into_iter()
            .find(|i| matches!(i, CommandCenterItem::File { path, .. } if path == "src/main.rs"))
            .expect("file result");

        // Enter / click opens (or focuses) a File Tab instead of inserting @path.
        state
            .server_capabilities
            .push(crate::file_tab::FS_EXPLORER_METHOD.to_owned());
        let open_actions = state.execute_command_center_item(file_item);
        assert!(state.modal.is_none());
        assert_eq!(state.mode, InputMode::Normal);
        assert!(state.is_file_tab_active());
        assert!(open_actions.iter().any(|a| matches!(
            a,
            Action::Request { method, .. } if method == crate::file_tab::FS_EXPLORER_METHOD
        )));

        // Switch back to Agent Tab and verify Ctrl+I inserts `@path ` and enters Insert mode.
        let _ = state.select_agent("ag_1".to_owned());
        state.open_command_center();
        if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
            modal.set_scope(CommandCenterScope::Files);
            modal.file_entries = vec![crate::command_center::describe_file_path("src/main.rs")];
        }
        let _ = state.insert_command_center_file_selection();
        assert!(state.modal.is_none());
        assert_eq!(state.mode, InputMode::Insert);
        assert_eq!(state.composer.text(), "@src/main.rs ");
    }

    #[test]
    fn command_center_file_search_respects_capability_and_remote_host() {
        let mut state = test_state();
        // Old daemon without directory.suggestions.request
        state.server_capabilities.clear();
        state.open_command_center();
        if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
            assert!(!modal.file_supported);
            modal.set_scope(CommandCenterScope::Files);
            assert!(modal.pending_debounce_ticks.is_none());
        }
        assert!(state.poll_command_center().is_empty());

        // Remote host with capability routes via Action::RequestTo
        state.hosts.push(HostInfo {
            id: "node-remote".to_owned(),
            label: "RemoteBox".to_owned(),
            server_id: "srv-remote".to_owned(),
        });
        state.host_capabilities.insert(
            "node-remote".to_owned(),
            vec![DIRECTORY_SUGGESTIONS_METHOD.to_owned()],
        );
        state.workspaces.push(make_workspace(
            "ws_r",
            "Remote WS",
            "/srv/remote",
            "node-remote",
            "2026-12-21T12:00:00Z",
        ));
        state.selected_workspace = Some("ws_r".to_owned());
        state.open_command_center();
        if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
            assert!(modal.file_supported);
            modal.set_scope(CommandCenterScope::Files);
        }
        let actions = state.poll_command_center();
        assert!(matches!(
            actions.first(),
            Some(Action::RequestTo { host_id, method, .. })
                if host_id == "node-remote" && method == DIRECTORY_SUGGESTIONS_METHOD
        ));
    }

    #[test]
    fn command_center_drops_stale_file_search_response() {
        let mut state = test_state();
        state.open_command_center();
        if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
            modal.query.set_text("old");
            modal.on_query_changed();
        }
        let _ = state.poll_command_center();
        let _ = state.poll_command_center();
        // User types more before old response arrives
        if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
            modal.query.set_text("new");
            modal.on_query_changed();
        }
        state.on_directory_suggestions_result(
            LOCAL_HOST_ID,
            json!({
                "entries": [{ "path": "src/old.rs", "kind": "file" }],
                "error": null
            }),
            None,
        );
        if let Some(Modal::CommandCenter(modal)) = &state.modal {
            assert!(modal.file_entries.is_empty());
        }
    }

    #[test]
    fn command_center_stale_response_does_not_clear_new_request_loading() {
        let mut state = test_state();
        state.open_command_center();
        if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
            modal.query.set_text("old");
            modal.on_query_changed();
        }
        let _ = state.poll_command_center();
        let old_actions = state.poll_command_center();
        let old_params = match &old_actions[0] {
            Action::Request { method, params } if method == DIRECTORY_SUGGESTIONS_METHOD => {
                params.clone()
            }
            other => panic!("unexpected action {other:?}"),
        };
        state.register_request(
            LOCAL_HOST_ID,
            "old",
            DIRECTORY_SUGGESTIONS_METHOD,
            &old_params,
        );
        if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
            modal.query.set_text("new");
            modal.on_query_changed();
        }
        let _ = state.poll_command_center();
        let new_actions = state.poll_command_center();
        let new_params = match &new_actions[0] {
            Action::Request { method, params } if method == DIRECTORY_SUGGESTIONS_METHOD => {
                params.clone()
            }
            other => panic!("unexpected action {other:?}"),
        };
        state.register_request(
            LOCAL_HOST_ID,
            "new",
            DIRECTORY_SUGGESTIONS_METHOD,
            &new_params,
        );
        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: DIRECTORY_SUGGESTIONS_METHOD.to_owned(),
            request_id: "old".to_owned(),
            result: json!({"entries": [{"path": "src/old.rs", "kind": "file"}], "error": null}),
        });
        if let Some(Modal::CommandCenter(modal)) = &state.modal {
            assert!(modal.file_entries.is_empty());
            assert!(modal.file_loading);
        }
        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: DIRECTORY_SUGGESTIONS_METHOD.to_owned(),
            request_id: "new".to_owned(),
            result: json!({"entries": [{"path": "src/new.rs", "kind": "file"}], "error": null}),
        });
        if let Some(Modal::CommandCenter(modal)) = &state.modal {
            assert!(!modal.file_loading);
            assert_eq!(modal.file_entries[0].path, "src/new.rs");
        }
    }

    #[test]
    fn command_center_scope_strips_at_and_insert_escapes_whitespace_paths() {
        let mut state = test_state();
        state.open_command_center();
        if let Some(Modal::CommandCenter(modal)) = &mut state.modal {
            modal.query.set_text("@my docs");
            assert!(modal.set_scope(CommandCenterScope::Files));
            assert_eq!(modal.query.text(), "my docs");
            modal.file_entries =
                vec![crate::command_center::describe_file_path("my docs/a b.md")];
        }
        let _ = state.insert_command_center_file_selection();
        assert_eq!(state.composer.text(), "@\"my docs/a b.md\" ");
        assert_eq!(state.mode, InputMode::Insert);
    }

}
