use std::collections::HashMap;

use serde_json::{Value, json};

use crate::autocomplete::{
    AGENT_COMMANDS_LIST_METHOD, AGENT_COMMANDS_LIST_V2_METHOD, ActiveTrigger, AgentSlashCommand,
    AutocompleteItem, AutocompleteMode, COMPOSER_FILE_SUGGESTIONS_LIMIT, WorkspaceSuggestionEntry,
    apply_file_mention_replacement, apply_slash_command_replacement, filter_and_rank_commands,
    find_active_trigger, parse_agent_commands_response, parse_workspace_suggestions,
};
use crate::command_center::DIRECTORY_SUGGESTIONS_METHOD;

use super::{
    Action, AppState, BotPane, InputMode, PendingRequest, RequestKind, bot_tab_id,
    effective_host_id, is_pending_agent_tab_id,
};

const COMPOSER_FILE_DEBOUNCE_TICKS: u8 = 1;
/// Cache slash commands per agent for ~60s (500 * 120ms tick).
const AGENT_COMMANDS_CACHE_TICKS: u64 = 500;

#[derive(Debug, Clone, Default)]
pub struct CachedAgentCommands {
    pub host_id: String,
    pub commands: Vec<AgentSlashCommand>,
    pub loading: bool,
    pub error: Option<String>,
    pub fetched_tick: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ComposerAutocompleteState {
    pub commands_cache: HashMap<String, CachedAgentCommands>,
    pub commands_inflight_agent: Option<(String, String)>,
    pub file_entries: Vec<WorkspaceSuggestionEntry>,
    pub file_loading: bool,
    pub file_error: Option<String>,
    pub file_pending_debounce_ticks: Option<u8>,
    pub file_last_requested: Option<(String, String, String)>,
    pub file_inflight: Option<(String, String, String)>,
    pub selected_idx: usize,
    pub scroll: usize,
    pub last_trigger_key: Option<(AutocompleteMode, usize, String)>,
    pub dismissed: bool,
}

#[derive(Debug, Clone)]
pub struct ComposerAutocompleteView {
    pub mode: AutocompleteMode,
    pub items: Vec<AutocompleteItem>,
    pub selected_idx: usize,
    pub scroll: usize,
    pub loading: bool,
    pub error: Option<String>,
}

struct ComposerAutocompleteContext {
    cache_key: String,
    command_agent_id: String,
    draft_config: Option<Value>,
    host_id: String,
    cwd: String,
}

impl ComposerAutocompleteContext {
    fn can_query_commands(&self) -> bool {
        !self.command_agent_id.is_empty() || self.draft_config.is_some()
    }
}

fn client_btw_command() -> AgentSlashCommand {
    AgentSlashCommand {
        name: "btw".to_owned(),
        description: "侧边追问（不打断当前对话）".to_owned(),
        argument_hint: "[问题]".to_owned(),
        kind: Some("command".to_owned()),
        source: Some("client".to_owned()),
        aliases: Vec::new(),
        menu_visible: Some(true),
        menu_aliases: Vec::new(),
    }
}

impl AppState {
    pub fn agent_commands_list_method(&self, host_id: &str) -> Option<&'static str> {
        if self.supports_method_for_host(host_id, AGENT_COMMANDS_LIST_V2_METHOD) {
            Some(AGENT_COMMANDS_LIST_V2_METHOD)
        } else if self.supports_method_for_host(host_id, AGENT_COMMANDS_LIST_METHOD) {
            Some(AGENT_COMMANDS_LIST_METHOD)
        } else {
            None
        }
    }

    pub fn host_supports_agent_commands(&self, host_id: &str) -> bool {
        self.agent_commands_list_method(host_id).is_some()
    }

    fn composer_autocomplete_context(&self) -> Option<ComposerAutocompleteContext> {
        if self.is_file_tab_active() {
            return None;
        }
        if let Some(modal) = self.active_bot() {
            if modal.view != BotPane::Chat {
                return None;
            }
            let host_id = effective_host_id(&modal.host_id).to_owned();
            let cwd = self
                .workspaces
                .iter()
                .find(|w| w.id == modal.workspace_id)
                .map(|w| w.workspace_directory.clone())
                .unwrap_or_default();
            let session_agent_id = modal
                .conversation
                .as_ref()
                .and_then(|c| c.session_agent_id.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let draft_config = modal.bot.as_ref().and_then(|bot| {
                let provider = bot.execution.provider.trim();
                if provider.is_empty() || cwd.trim().is_empty() {
                    return None;
                }
                let mut obj = serde_json::Map::new();
                obj.insert("provider".to_owned(), json!(provider));
                obj.insert("cwd".to_owned(), json!(cwd));
                if let Some(model) = bot
                    .execution
                    .model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    obj.insert("model".to_owned(), json!(model));
                }
                if let Some(thinking) = bot
                    .execution
                    .thinking
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    obj.insert("thinkingOptionId".to_owned(), json!(thinking));
                }
                if let Some(mode_id) = bot
                    .execution
                    .mode_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    obj.insert("modeId".to_owned(), json!(mode_id));
                }
                Some(Value::Object(obj))
            });
            let (cache_key, command_agent_id) = if let Some(session_id) = session_agent_id {
                (session_id.clone(), session_id)
            } else {
                (bot_tab_id(&modal.workspace_id), String::new())
            };
            return Some(ComposerAutocompleteContext {
                cache_key,
                command_agent_id,
                draft_config,
                host_id,
                cwd,
            });
        }
        let agent_id = self.selected_agent.as_deref()?;
        let agent = self.agent_by_id(agent_id)?;
        let host_id = effective_host_id(&agent.host_id).to_owned();
        let cwd = if !agent.cwd.trim().is_empty() {
            agent.cwd.clone()
        } else {
            self.selected_workspace
                .as_deref()
                .and_then(|ws_id| self.workspaces.iter().find(|w| w.id == ws_id))
                .map(|w| w.workspace_directory.clone())
                .unwrap_or_default()
        };
        Some(ComposerAutocompleteContext {
            cache_key: agent.id.clone(),
            command_agent_id: if is_pending_agent_tab_id(&agent.id) {
                String::new()
            } else {
                agent.id.clone()
            },
            draft_config: None,
            host_id,
            cwd,
        })
    }

    pub fn active_composer_trigger(&self) -> Option<ActiveTrigger> {
        if self.mode != InputMode::Insert
            || self.modal.is_some()
            || self.is_file_tab_active()
            || self
                .active_bot()
                .is_some_and(|modal| modal.view != BotPane::Chat)
        {
            return None;
        }
        find_active_trigger(self.composer.text(), self.composer.cursor())
    }

    pub fn composer_autocomplete_visible(&self) -> bool {
        if self.composer_autocomplete.dismissed {
            return false;
        }
        let Some(trigger) = self.active_composer_trigger() else {
            return false;
        };
        let Some(ctx) = self.composer_autocomplete_context() else {
            return false;
        };
        match trigger {
            ActiveTrigger::Command(range) => {
                let btw_available = self.active_bot().is_none()
                    && !ctx.command_agent_id.is_empty()
                    && self.host_supports_side_questions(&ctx.host_id);
                let btw_matches = btw_available
                    && !filter_and_rank_commands(&[client_btw_command()], &range.query, range.position)
                        .is_empty();
                let commands_supported =
                    ctx.can_query_commands() && self.host_supports_agent_commands(&ctx.host_id);
                if !commands_supported {
                    return btw_matches;
                }
                if let Some(cached) = self
                    .composer_autocomplete
                    .commands_cache
                    .get(&ctx.cache_key)
                    && !cached.loading
                    && cached.error.is_none()
                    && cached.commands.is_empty()
                {
                    return btw_matches;
                }
                true
            }
            ActiveTrigger::File(_) => {
                self.host_supports_directory_suggestions(&ctx.host_id) && !ctx.cwd.trim().is_empty()
            }
        }
    }

    pub fn composer_autocomplete_overlay_active(&self) -> bool {
        self.composer_autocomplete_overlay_visible && self.composer_autocomplete_visible()
    }

    pub fn composer_autocomplete_view(&self) -> Option<ComposerAutocompleteView> {
        if !self.composer_autocomplete_visible() {
            return None;
        }
        let trigger = self.active_composer_trigger()?;
        let ctx = self.composer_autocomplete_context()?;
        let (items, loading, error) = match &trigger {
            ActiveTrigger::Command(range) => {
                let btw_available = self.active_bot().is_none()
                    && !ctx.command_agent_id.is_empty()
                    && self.host_supports_side_questions(&ctx.host_id);
                let (mut commands, cached_loading, cached_error) = if let Some(cached) = self
                    .composer_autocomplete
                    .commands_cache
                    .get(&ctx.cache_key)
                {
                    (cached.commands.clone(), cached.loading, cached.error.clone())
                } else {
                    let loading =
                        ctx.can_query_commands() && self.host_supports_agent_commands(&ctx.host_id);
                    (Vec::new(), loading, None)
                };
                if btw_available && !commands.iter().any(|cmd| cmd.name.eq_ignore_ascii_case("btw"))
                {
                    commands.push(client_btw_command());
                }
                let ranked = filter_and_rank_commands(&commands, &range.query, range.position);
                let items: Vec<AutocompleteItem> =
                    ranked.into_iter().map(AutocompleteItem::Command).collect();
                let loading = cached_loading && items.is_empty();
                (items, loading, cached_error)
            }
            ActiveTrigger::File(_) => {
                let items = self
                    .composer_autocomplete
                    .file_entries
                    .iter()
                    .cloned()
                    .map(AutocompleteItem::WorkspaceEntry)
                    .collect();
                (
                    items,
                    self.composer_autocomplete.file_loading,
                    self.composer_autocomplete.file_error.clone(),
                )
            }
        };
        let selected_idx = if items.is_empty() {
            0
        } else {
            self.composer_autocomplete.selected_idx.min(items.len() - 1)
        };
        Some(ComposerAutocompleteView {
            mode: trigger.mode(),
            items,
            selected_idx,
            scroll: self.composer_autocomplete.scroll,
            loading,
            error,
        })
    }

    pub fn reset_composer_autocomplete_ui(&mut self) {
        self.composer_autocomplete.selected_idx = 0;
        self.composer_autocomplete.scroll = 0;
        self.composer_autocomplete.last_trigger_key = None;
        self.composer_autocomplete.dismissed = false;
        self.composer_autocomplete.file_pending_debounce_ticks = None;
        self.composer_autocomplete.file_loading = false;
        self.composer_autocomplete.file_error = None;
        self.composer_autocomplete.file_entries.clear();
        self.composer_autocomplete.file_last_requested = None;
        self.composer_autocomplete.file_inflight = None;
    }

    pub fn clear_autocomplete_cache_for_agent(&mut self, agent_id: &str) {
        self.composer_autocomplete.commands_cache.remove(agent_id);
        if self
            .composer_autocomplete
            .commands_inflight_agent
            .as_ref()
            .is_some_and(|(_, id)| id == agent_id)
        {
            self.composer_autocomplete.commands_inflight_agent = None;
        }
    }

    pub fn clear_autocomplete_cache_for_host(&mut self, host_id: &str) {
        let host_id = effective_host_id(host_id);
        self.composer_autocomplete
            .commands_cache
            .retain(|_, entry| effective_host_id(&entry.host_id) != host_id);
        if self
            .composer_autocomplete
            .commands_inflight_agent
            .as_ref()
            .is_some_and(|(h, _)| effective_host_id(h) == host_id)
        {
            self.composer_autocomplete.commands_inflight_agent = None;
        }
        if self
            .composer_autocomplete
            .file_inflight
            .as_ref()
            .is_some_and(|(h, _, _)| effective_host_id(h) == host_id)
        {
            self.composer_autocomplete.file_inflight = None;
            self.composer_autocomplete.file_loading = false;
        }
    }

    /// Synchronizes autocomplete state with the current composer text/cursor
    /// and returns any RPC requests that should be dispatched immediately.
    pub fn sync_composer_autocomplete(&mut self) -> Vec<Action> {
        let Some(trigger) = self.active_composer_trigger() else {
            self.reset_composer_autocomplete_ui();
            return Vec::new();
        };
        let Some(ctx) = self.composer_autocomplete_context() else {
            self.reset_composer_autocomplete_ui();
            return Vec::new();
        };

        let key = (trigger.mode(), trigger.start(), trigger.query().to_owned());
        if self.composer_autocomplete.last_trigger_key.as_ref() != Some(&key) {
            self.composer_autocomplete.last_trigger_key = Some(key);
            self.composer_autocomplete.selected_idx = 0;
            self.composer_autocomplete.scroll = 0;
            self.composer_autocomplete.dismissed = false;
        }

        if self.composer_autocomplete.dismissed {
            return Vec::new();
        }

        match trigger {
            ActiveTrigger::Command(_) => {
                self.composer_autocomplete.file_pending_debounce_ticks = None;
                self.composer_autocomplete.file_loading = false;
                if !ctx.can_query_commands() {
                    return Vec::new();
                }
                let Some(method) = self.agent_commands_list_method(&ctx.host_id) else {
                    return Vec::new();
                };
                let needs_fetch = match self
                    .composer_autocomplete
                    .commands_cache
                    .get(&ctx.cache_key)
                {
                    None => true,
                    Some(cached) => {
                        !cached.loading
                            && (cached.error.is_some()
                                || self.animation_tick.saturating_sub(cached.fetched_tick)
                                    >= AGENT_COMMANDS_CACHE_TICKS)
                    }
                };
                if !needs_fetch {
                    return Vec::new();
                }
                let entry = self
                    .composer_autocomplete
                    .commands_cache
                    .entry(ctx.cache_key.clone())
                    .or_default();
                entry.host_id = ctx.host_id.clone();
                entry.loading = true;
                entry.error = None;
                self.composer_autocomplete.commands_inflight_agent =
                    Some((ctx.host_id.clone(), ctx.cache_key.clone()));

                let mut params = json!({
                    "agentId": ctx.command_agent_id,
                });
                if let Some(draft_config) = ctx.draft_config {
                    params["draftConfig"] = draft_config;
                }
                vec![self.issue_host_rpc(
                    &ctx.host_id,
                    method,
                    params,
                    RequestKind::Generic,
                )]
            }
            ActiveTrigger::File(range) => {
                if !self.host_supports_directory_suggestions(&ctx.host_id)
                    || ctx.cwd.trim().is_empty()
                {
                    self.composer_autocomplete.file_pending_debounce_ticks = None;
                    self.composer_autocomplete.file_loading = false;
                    return Vec::new();
                }
                let req_key = (ctx.host_id, ctx.cwd, range.query);
                if self.composer_autocomplete.file_last_requested.as_ref() == Some(&req_key)
                    && !self.composer_autocomplete.file_loading
                    && self.composer_autocomplete.file_error.is_none()
                {
                    self.composer_autocomplete.file_pending_debounce_ticks = None;
                    return Vec::new();
                }
                self.composer_autocomplete.file_loading = true;
                self.composer_autocomplete.file_error = None;
                if req_key.2.is_empty() {
                    self.composer_autocomplete.file_pending_debounce_ticks = None;
                    return self.dispatch_composer_file_search();
                }
                self.composer_autocomplete.file_pending_debounce_ticks =
                    Some(COMPOSER_FILE_DEBOUNCE_TICKS);
                Vec::new()
            }
        }
    }

    pub fn poll_composer_autocomplete(&mut self) -> Vec<Action> {
        let Some(ticks) = self.composer_autocomplete.file_pending_debounce_ticks else {
            return Vec::new();
        };
        if ticks > 0 {
            self.composer_autocomplete.file_pending_debounce_ticks = Some(ticks - 1);
            return Vec::new();
        }
        self.composer_autocomplete.file_pending_debounce_ticks = None;
        self.dispatch_composer_file_search()
    }

    pub fn dispatch_composer_file_search(&mut self) -> Vec<Action> {
        let Some(ActiveTrigger::File(range)) = self.active_composer_trigger() else {
            self.composer_autocomplete.file_loading = false;
            return Vec::new();
        };
        if self.composer_autocomplete.dismissed {
            self.composer_autocomplete.file_loading = false;
            return Vec::new();
        }
        let Some(ctx) = self.composer_autocomplete_context() else {
            self.composer_autocomplete.file_loading = false;
            return Vec::new();
        };
        let host_id = ctx.host_id;
        let cwd = ctx.cwd;
        if !self.host_supports_directory_suggestions(&host_id) || cwd.trim().is_empty() {
            self.composer_autocomplete.file_loading = false;
            return Vec::new();
        }
        let key = (host_id.clone(), cwd.clone(), range.query.clone());
        self.composer_autocomplete.file_loading = true;
        self.composer_autocomplete.file_error = None;
        self.composer_autocomplete.file_last_requested = Some(key.clone());
        self.composer_autocomplete.file_inflight = Some(key);

        let params = json!({
            "cwd": cwd,
            "query": range.query,
            "includeFiles": true,
            "includeDirectories": true,
            "limit": COMPOSER_FILE_SUGGESTIONS_LIMIT,
        });
        let kind = RequestKind::ComposerFileSearch {
            cwd: params["cwd"].as_str().unwrap_or_default().to_owned(),
            query: params["query"].as_str().unwrap_or_default().to_owned(),
        };
        vec![self.issue_host_rpc(
            &host_id,
            DIRECTORY_SUGGESTIONS_METHOD,
            params,
            kind,
        )]
    }

    pub(super) fn on_agent_commands_list_result(&mut self, host_id: &str, result: Value) {
        let parsed = parse_agent_commands_response(&result);
        let target_agent = if !parsed.agent_id.is_empty() {
            parsed.agent_id
        } else if let Some((h, id)) = self.composer_autocomplete.commands_inflight_agent.as_ref()
            && effective_host_id(h) == effective_host_id(host_id)
        {
            id.clone()
        } else {
            return;
        };
        if self
            .composer_autocomplete
            .commands_inflight_agent
            .as_ref()
            .is_some_and(|(_, id)| id == &target_agent)
        {
            self.composer_autocomplete.commands_inflight_agent = None;
        }
        let entry = self
            .composer_autocomplete
            .commands_cache
            .entry(target_agent)
            .or_default();
        entry.host_id = effective_host_id(host_id).to_owned();
        entry.loading = false;
        entry.fetched_tick = self.animation_tick;
        if let Some(err) = parsed.error {
            entry.error = Some(err);
        } else {
            entry.error = None;
            entry.commands = parsed.commands;
        }
    }

    pub(super) fn on_agent_commands_list_error(
        &mut self,
        host_id: &str,
        code: &str,
        message: String,
    ) {
        let host_id = effective_host_id(host_id);
        let agent_id = self
            .composer_autocomplete
            .commands_inflight_agent
            .as_ref()
            .and_then(|(h, id)| (effective_host_id(h) == host_id).then(|| id.clone()))
            .or_else(|| self.selected_agent.clone());
        if self
            .composer_autocomplete
            .commands_inflight_agent
            .as_ref()
            .is_some_and(|(h, _)| effective_host_id(h) == host_id)
        {
            self.composer_autocomplete.commands_inflight_agent = None;
        }
        let Some(agent_id) = agent_id else {
            return;
        };
        let entry = self
            .composer_autocomplete
            .commands_cache
            .entry(agent_id)
            .or_default();
        entry.host_id = host_id.to_owned();
        entry.loading = false;
        if code == "unsupported_capability" {
            entry.commands.clear();
            entry.error = None;
        } else {
            entry.error = Some(message);
        }
        entry.fetched_tick = self.animation_tick;
    }

    pub(super) fn on_composer_directory_suggestions_result(
        &mut self,
        host_id: &str,
        result: Value,
        context: Option<&PendingRequest>,
    ) {
        let ctx_query = context.and_then(|ctx| match &ctx.kind {
            RequestKind::ComposerFileSearch { cwd, query } => Some((cwd.clone(), query.clone())),
            _ => None,
        });
        let expected_query = if let Some((_, query)) = &ctx_query {
            query.clone()
        } else {
            match self.active_composer_trigger() {
                Some(ActiveTrigger::File(range)) => range.query,
                _ => return,
            }
        };
        let Some(inflight) = self.composer_autocomplete.file_inflight.as_ref() else {
            return;
        };
        if effective_host_id(&inflight.0) != effective_host_id(host_id) {
            return;
        }
        if let Some((cwd, query)) = ctx_query {
            if inflight.2 != query || inflight.1 != cwd {
                return;
            }
        } else if inflight.2 != expected_query {
            return;
        }
        self.composer_autocomplete.file_inflight = None;
        let parsed = parse_workspace_suggestions(&result);
        self.composer_autocomplete.file_loading = false;
        self.composer_autocomplete.file_error = parsed.error;
        self.composer_autocomplete.file_entries = parsed.entries;
        self.composer_autocomplete.selected_idx = 0;
        self.composer_autocomplete.scroll = 0;
    }

    pub(super) fn on_composer_directory_suggestions_error(
        &mut self,
        host_id: &str,
        message: String,
        context: Option<&PendingRequest>,
    ) {
        let ctx = context.and_then(|ctx| match &ctx.kind {
            RequestKind::ComposerFileSearch { cwd, query } => Some((cwd.clone(), query.clone())),
            _ => None,
        });
        let expected_query = if let Some((_, query)) = &ctx {
            Some(query.clone())
        } else {
            match self.active_composer_trigger() {
                Some(ActiveTrigger::File(range)) => Some(range.query),
                _ => None,
            }
        };
        let Some(inflight) = self.composer_autocomplete.file_inflight.as_ref() else {
            return;
        };
        if effective_host_id(&inflight.0) != effective_host_id(host_id) {
            return;
        }
        if let Some((cwd, query)) = ctx {
            if inflight.2 != query || inflight.1 != cwd {
                return;
            }
        } else if expected_query.as_deref() != Some(inflight.2.as_str()) {
            return;
        }
        self.composer_autocomplete.file_inflight = None;
        self.composer_autocomplete.file_loading = false;
        self.composer_autocomplete.file_entries.clear();
        self.composer_autocomplete.file_error = Some(message);
    }

    pub fn move_composer_autocomplete_selection(&mut self, delta: isize) -> bool {
        let Some(view) = self.composer_autocomplete_view() else {
            return false;
        };
        if view.items.is_empty() {
            return false;
        }
        let len = view.items.len() as isize;
        let current = view.selected_idx as isize;
        let next = (current + delta).rem_euclid(len) as usize;
        self.composer_autocomplete.selected_idx = next;
        true
    }

    pub fn dismiss_composer_autocomplete(&mut self) -> bool {
        if !self.composer_autocomplete_visible() {
            return false;
        }
        self.composer_autocomplete.dismissed = true;
        self.composer_autocomplete.file_pending_debounce_ticks = None;
        true
    }

    pub fn apply_composer_autocomplete_selection(&mut self) -> bool {
        let Some(view) = self.composer_autocomplete_view() else {
            return false;
        };
        if view.items.is_empty() {
            return false;
        }
        self.apply_composer_autocomplete_index(view.selected_idx)
    }

    pub fn apply_composer_autocomplete_index(&mut self, index: usize) -> bool {
        let Some(view) = self.composer_autocomplete_view() else {
            return false;
        };
        let Some(item) = view.items.get(index).cloned() else {
            return false;
        };
        let Some(trigger) = self.active_composer_trigger() else {
            return false;
        };
        let (next_text, next_cursor) = match (trigger, item) {
            (ActiveTrigger::Command(range), AutocompleteItem::Command(cmd)) => {
                apply_slash_command_replacement(self.composer.text(), &range, &cmd.name)
            }
            (ActiveTrigger::File(range), AutocompleteItem::WorkspaceEntry(entry)) => {
                apply_file_mention_replacement(self.composer.text(), &range, &entry.path)
            }
            _ => return false,
        };
        self.composer.set_text_and_cursor(next_text, next_cursor);
        self.reset_composer_autocomplete_ui();
        true
    }

    /// Follow-up prompt suggestion for the active agent when the composer is
    /// empty and the agent is idle (mirrors `ait`'s `usePromptSuggestion`).
    pub fn current_prompt_suggestion(&self) -> Option<&str> {
        if self.modal.is_some()
            || self.is_file_tab_active()
            || !self.composer.is_empty()
            || !self.draft_attachments.is_empty()
            || self.current_agent_running()
        {
            return None;
        }
        self.current_agent()?.prompt_suggestion.as_deref()
    }

    /// Accepts the active prompt suggestion into the composer (`Tab` in Insert
    /// mode when the draft is empty and autocomplete is not open).
    pub fn accept_prompt_suggestion(&mut self) -> bool {
        if self.mode != InputMode::Insert || self.composer_autocomplete_visible() {
            return false;
        }
        let Some(suggestion) = self.current_prompt_suggestion().map(str::to_owned) else {
            return false;
        };
        self.composer.set_text(suggestion);
        self.reset_composer_autocomplete_ui();
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::client::LOCAL_HOST_ID;
    use crate::state::RpcRequest;
    use super::*;
    use crate::client::protocol::{AgentSnapshot, Workspace};

    fn test_state_with_agent(caps: &[&str]) -> AppState {
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".into());
        state.host_registry.set_capabilities(LOCAL_HOST_ID, caps.iter().map(|s| (*s).to_owned()).collect());
        state.workspaces.push(Workspace {
            id: "ws-1".into(),
            name: "demo".into(),
            workspace_directory: "/repo".into(),
            host_id: LOCAL_HOST_ID.into(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "agent-1".into(),
            provider: "claude".into(),
            cwd: "/repo".into(),
            workspace_id: Some("ws-1".into()),
            status: "idle".into(),
            host_id: LOCAL_HOST_ID.into(),
            prompt_suggestion: Some("Run cargo test".into()),
            ..Default::default()
        });
        state.selected_workspace = Some("ws-1".into());
        state.selected_agent = Some("agent-1".into());
        state.mode = InputMode::Insert;
        state
    }

    #[test]
    fn slash_command_requests_caches_filters_and_applies() {
        let mut state = test_state_with_agent(&[AGENT_COMMANDS_LIST_METHOD]);
        state.composer.set_text("/");
        let actions = state.sync_composer_autocomplete();
        assert_eq!(actions.len(), 1);
        match &actions[0] {
            Action::Rpc(RpcRequest { method, params, .. }) => {
                assert_eq!(method, AGENT_COMMANDS_LIST_METHOD);
                assert_eq!(params["agentId"], "agent-1");
            }
            other => panic!("unexpected action: {other:?}"),
        }
        assert!(state.composer_autocomplete_visible());

        state.on_agent_commands_list_result(
            LOCAL_HOST_ID,
            json!({
                "agentId": "agent-1",
                "commands": [
                    { "name": "compact", "description": "Compact history", "argumentHint": "" },
                    { "name": "clear", "description": "Clear chat", "argumentHint": "" }
                ],
                "error": null
            }),
        );
        let view = state.composer_autocomplete_view().expect("view");
        assert_eq!(view.items.len(), 2);
        assert!(!view.loading);

        // Filter by typing "cl"
        state.composer.set_text("/cl");
        let actions2 = state.sync_composer_autocomplete();
        assert!(actions2.is_empty(), "should hit commands cache");
        let view2 = state.composer_autocomplete_view().expect("filtered view");
        assert_eq!(view2.items.len(), 1);

        assert!(state.apply_composer_autocomplete_selection());
        assert_eq!(state.composer.text(), "/clear ");
        assert_eq!(state.composer.cursor(), 7);
        assert!(!state.composer_autocomplete_visible());
    }

    #[test]
    fn capability_missing_gracefully_degrades_without_requests() {
        let mut state = test_state_with_agent(&[]);
        state.composer.set_text("/comp");
        assert!(state.sync_composer_autocomplete().is_empty());
        assert!(!state.composer_autocomplete_visible());

        state.composer.set_text("@src");
        assert!(state.sync_composer_autocomplete().is_empty());
        assert!(!state.composer_autocomplete_visible());
    }

    #[test]
    fn file_mention_debounces_routes_to_remote_host_and_inserts_path() {
        let mut state = test_state_with_agent(&[]);
        state.agents[0].host_id = "node-remote".into();
        state.host_registry.set_capabilities("node-remote", vec![DIRECTORY_SUGGESTIONS_METHOD.to_owned()]);

        state.composer.set_text("check @src/m");
        assert!(state.sync_composer_autocomplete().is_empty());
        assert!(state.composer_autocomplete_visible());

        // 1st tick decrements debounce 1 -> 0; 2nd tick dispatches request.
        assert!(state.poll_composer_autocomplete().is_empty());
        let actions = state.poll_composer_autocomplete();
        assert_eq!(actions.len(), 1);
        match &actions[0] {
            Action::Rpc(RpcRequest { host_id, method, params, .. }) => {
                assert_eq!(host_id, "node-remote");
                assert_eq!(method, DIRECTORY_SUGGESTIONS_METHOD);
                assert_eq!(params["cwd"], "/repo");
                assert_eq!(params["query"], "src/m");
                assert_eq!(params["includeFiles"], true);
                assert_eq!(params["includeDirectories"], true);
            }
            other => panic!("unexpected action: {other:?}"),
        }

        state.on_composer_directory_suggestions_result(
            "node-remote",
            json!({
                "entries": [
                    { "path": "src/main.rs", "kind": "file" },
                    { "path": "src/models", "kind": "directory" }
                ],
                "error": null
            }),
            None,
        );
        let view = state.composer_autocomplete_view().expect("file view");
        assert_eq!(view.items.len(), 2);

        assert!(state.move_composer_autocomplete_selection(1));
        assert!(state.apply_composer_autocomplete_selection());
        assert_eq!(state.composer.text(), "check @src/models ");
    }

    #[test]
    fn dismiss_hides_popup_until_query_changes() {
        let mut state = test_state_with_agent(&[AGENT_COMMANDS_LIST_METHOD]);
        state.composer.set_text("/c");
        let _ = state.sync_composer_autocomplete();
        assert!(state.composer_autocomplete_visible());
        assert!(state.dismiss_composer_autocomplete());
        assert!(!state.composer_autocomplete_visible());

        // Typing another char re-opens autocomplete.
        state.composer.insert_char('l');
        let _ = state.sync_composer_autocomplete();
        assert!(state.composer_autocomplete_visible());
    }

    #[test]
    fn prompt_suggestion_shows_when_idle_and_empty_and_accepts_into_composer() {
        let mut state = test_state_with_agent(&[]);
        assert_eq!(state.current_prompt_suggestion(), Some("Run cargo test"));
        assert!(state.accept_prompt_suggestion());
        assert_eq!(state.composer.text(), "Run cargo test");
        assert!(state.current_prompt_suggestion().is_none());

        // Hidden while running.
        state.composer.take();
        state.agents[0].status = "running".into();
        assert!(state.current_prompt_suggestion().is_none());
    }

    #[test]
    fn bot_chat_supports_file_mentions_and_slash_commands_while_subviews_do_not() {
        use crate::bot::{BotConversation, BotExecution, BotView};
        use crate::state::BotModal;

        let mut state =
            test_state_with_agent(&[AGENT_COMMANDS_LIST_METHOD, DIRECTORY_SUGGESTIONS_METHOD]);
        let mut bot_modal = BotModal {
            host_id: LOCAL_HOST_ID.into(),
            workspace_id: "ws-1".into(),
            workspace_title: "demo".into(),
            supported: true,
            view: BotPane::Chat,
            loaded: true,
            bot: Some(BotView {
                execution: BotExecution {
                    provider: "claude".into(),
                    model: Some("sonnet".into()),
                    ..Default::default()
                },
                ..Default::default()
            }),
            conversation: Some(BotConversation {
                id: "conv-1".into(),
                session_agent_id: Some("bot-session-1".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        state.bot_tabs.insert("ws-1".into(), bot_modal.clone());
        state.selected_agent = Some(bot_tab_id("ws-1"));
        state.sync_synthetic_agents();

        // 1. `@` file mention works in Bot Chat using the workspace cwd.
        state.composer.set_text("check @");
        let actions = state.sync_composer_autocomplete();
        assert_eq!(actions.len(), 1);
        match &actions[0] {
            Action::Rpc(RpcRequest { method, params, .. }) => {
                assert_eq!(method, DIRECTORY_SUGGESTIONS_METHOD);
                assert_eq!(params["cwd"], "/repo");
            }
            other => panic!("unexpected action: {other:?}"),
        }
        assert!(state.composer_autocomplete_visible());

        // 2. `/` slash command uses Bot's session_agent_id when present.
        state.composer.set_text("/");
        let cmd_actions = state.sync_composer_autocomplete();
        assert_eq!(cmd_actions.len(), 1);
        match &cmd_actions[0] {
            Action::Rpc(RpcRequest { method, params, .. }) => {
                assert_eq!(method, AGENT_COMMANDS_LIST_METHOD);
                assert_eq!(params["agentId"], "bot-session-1");
                assert_eq!(params["draftConfig"]["provider"], "claude");
                assert_eq!(params["draftConfig"]["cwd"], "/repo");
            }
            other => panic!("unexpected action: {other:?}"),
        }
        state.on_agent_commands_list_result(
            LOCAL_HOST_ID,
            json!({
                "agentId": "bot-session-1",
                "commands": [{ "name": "review", "description": "Review", "argumentHint": "" }],
                "error": null
            }),
        );
        assert!(state.apply_composer_autocomplete_selection());
        assert_eq!(state.composer.text(), "/review ");

        // 3. Without session_agent_id, `/` falls back to draftConfig.
        bot_modal.conversation = None;
        state.bot_tabs.insert("ws-1".into(), bot_modal.clone());
        state.composer.set_text("/");
        let draft_actions = state.sync_composer_autocomplete();
        assert_eq!(draft_actions.len(), 1);
        match &draft_actions[0] {
            Action::Rpc(RpcRequest { method, params, .. }) => {
                assert_eq!(method, AGENT_COMMANDS_LIST_METHOD);
                assert_eq!(params["agentId"], "");
                assert_eq!(params["draftConfig"]["provider"], "claude");
                assert_eq!(params["draftConfig"]["cwd"], "/repo");
            }
            other => panic!("unexpected action: {other:?}"),
        }

        // 4. Bot Settings subview disables composer autocomplete.
        bot_modal.view = BotPane::Settings;
        state.bot_tabs.insert("ws-1".into(), bot_modal);
        state.composer.set_text("@src");
        assert!(state.sync_composer_autocomplete().is_empty());
        assert!(!state.composer_autocomplete_visible());
    }

    #[test]
    fn stale_composer_file_response_keeps_new_query_loading() {
        let mut state = test_state_with_agent(&[]);
        state.host_registry.ensure(LOCAL_HOST_ID).capabilities.push(DIRECTORY_SUGGESTIONS_METHOD.to_owned());
        state.composer.set_text("@src");
        assert!(state.sync_composer_autocomplete().is_empty());
        assert!(state.poll_composer_autocomplete().is_empty());
        let old_actions = state.poll_composer_autocomplete();
        let old_id = old_actions[0]
            .rpc_request_id()
            .expect("old request id")
            .to_owned();
        state.composer.set_text("@tests");
        let _ = state.sync_composer_autocomplete();
        assert!(state.poll_composer_autocomplete().is_empty());
        let new_actions = state.poll_composer_autocomplete();
        let new_id = new_actions[0]
            .rpc_request_id()
            .expect("new request id")
            .to_owned();
        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: DIRECTORY_SUGGESTIONS_METHOD.to_owned(),
            request_id: old_id,
            result: json!({"entries": [{"path": "src/old.rs", "kind": "file"}], "error": null}),
        });
        assert!(state.composer_autocomplete.file_loading);
        assert!(state.composer_autocomplete.file_entries.is_empty());
        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: DIRECTORY_SUGGESTIONS_METHOD.to_owned(),
            request_id: new_id,
            result: json!({"entries": [{"path": "tests/new.rs", "kind": "file"}], "error": null}),
        });
        assert!(!state.composer_autocomplete.file_loading);
        assert_eq!(
            state.composer_autocomplete.file_entries[0].path,
            "tests/new.rs"
        );
    }

    #[test]
    fn slash_command_prefers_v2_when_both_v1_and_v2_supported() {
        let mut state =
            test_state_with_agent(&[AGENT_COMMANDS_LIST_METHOD, AGENT_COMMANDS_LIST_V2_METHOD]);
        state.composer.set_text("/");
        let actions = state.sync_composer_autocomplete();
        assert_eq!(actions.len(), 1);
        let request_id = match &actions[0] {
            Action::Rpc(RpcRequest {
                request_id,
                method,
                params,
                ..
            }) => {
                assert_eq!(method, AGENT_COMMANDS_LIST_V2_METHOD);
                assert_eq!(params["agentId"], "agent-1");
                request_id.clone()
            }
            other => panic!("unexpected action: {other:?}"),
        };
        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: AGENT_COMMANDS_LIST_V2_METHOD.to_owned(),
            request_id,
            result: json!({
                "agentId": "agent-1",
                "commands": [
                    { "name": "compact", "description": "Compact history", "argumentHint": "" }
                ],
                "error": null
            }),
        });
        assert!(state.composer_autocomplete_visible());
        let view = state.composer_autocomplete_view().expect("view");
        assert_eq!(view.items.len(), 1);
        assert!(!view.loading);
        assert!(view.error.is_none());
    }

    #[test]
    fn slash_command_falls_back_to_v1_when_only_v1_supported() {
        let mut state = test_state_with_agent(&[AGENT_COMMANDS_LIST_METHOD]);
        state.composer.set_text("/");
        let actions = state.sync_composer_autocomplete();
        assert_eq!(actions.len(), 1);
        match &actions[0] {
            Action::Rpc(RpcRequest { method, .. }) => {
                assert_eq!(method, AGENT_COMMANDS_LIST_METHOD);
            }
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn v1_unsupported_capability_silently_caches_empty_hides_and_skips_refetch() {
        let mut state = test_state_with_agent(&[AGENT_COMMANDS_LIST_METHOD]);
        state.composer.set_text("/");
        let actions = state.sync_composer_autocomplete();
        assert_eq!(actions.len(), 1);
        let request_id = actions[0].rpc_request_id().expect("request id").to_owned();

        let _ = state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: AGENT_COMMANDS_LIST_METHOD.to_owned(),
            request_id: Some(request_id),
            code: "unsupported_capability".to_owned(),
            message: "Capability was not negotiated".to_owned(),
        });

        let cached = state
            .composer_autocomplete
            .commands_cache
            .get("agent-1")
            .expect("cached entry");
        assert!(!cached.loading);
        assert!(cached.error.is_none());
        assert!(cached.commands.is_empty());
        assert!(!state.composer_autocomplete_visible());
        assert!(state.composer_autocomplete_view().is_none());

        state.composer.insert_char('c');
        let next_actions = state.sync_composer_autocomplete();
        assert!(next_actions.is_empty(), "should not refetch on subsequent input");
        assert!(!state.composer_autocomplete_visible());
    }

    #[test]
    fn v2_empty_commands_hides_popup_while_unmatched_filter_stays_visible() {
        let mut state =
            test_state_with_agent(&[AGENT_COMMANDS_LIST_METHOD, AGENT_COMMANDS_LIST_V2_METHOD]);
        state.composer.set_text("/");
        let actions = state.sync_composer_autocomplete();
        let request_id = actions[0].rpc_request_id().expect("request id").to_owned();

        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: AGENT_COMMANDS_LIST_V2_METHOD.to_owned(),
            request_id,
            result: json!({
                "agentId": "agent-1",
                "commands": [],
                "error": null
            }),
        });
        assert!(!state.composer_autocomplete_visible());
        assert!(state.composer_autocomplete_view().is_none());

        // When commands exist but query matches none, popup stays visible for "No matching commands".
        state.on_agent_commands_list_result(
            LOCAL_HOST_ID,
            json!({
                "agentId": "agent-1",
                "commands": [
                    { "name": "compact", "description": "Compact history", "argumentHint": "" }
                ],
                "error": null
            }),
        );
        state.composer.set_text("/zzz");
        let _ = state.sync_composer_autocomplete();
        assert!(state.composer_autocomplete_visible());
        let view = state.composer_autocomplete_view().expect("filtered view");
        assert!(view.items.is_empty());
        assert!(!view.loading);
        assert!(view.error.is_none());
    }

    #[test]
    fn non_unsupported_capability_error_preserves_error_display() {
        let mut state =
            test_state_with_agent(&[AGENT_COMMANDS_LIST_METHOD, AGENT_COMMANDS_LIST_V2_METHOD]);
        state.composer.set_text("/");
        let actions = state.sync_composer_autocomplete();
        let request_id = actions[0].rpc_request_id().expect("request id").to_owned();

        let _ = state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: AGENT_COMMANDS_LIST_V2_METHOD.to_owned(),
            request_id: Some(request_id),
            code: "agent_io".to_owned(),
            message: "Command catalog failed".to_owned(),
        });

        assert!(state.composer_autocomplete_visible());
        let view = state.composer_autocomplete_view().expect("error view");
        assert!(!view.loading);
        assert!(
            view.error
                .as_deref()
                .is_some_and(|e| e.contains("agent_io") && e.contains("Command catalog failed"))
        );
    }

    #[test]
    fn btw_client_command_appears_even_when_provider_has_no_commands() {
        use crate::side_questions::{SIDE_QUESTION_ASK_METHOD, SIDE_QUESTION_HISTORY_METHOD};

        let mut state = test_state_with_agent(&[
            AGENT_COMMANDS_LIST_V2_METHOD,
            SIDE_QUESTION_ASK_METHOD,
            SIDE_QUESTION_HISTORY_METHOD,
        ]);
        state.agents[0].provider = "antigravity".to_owned();
        state.on_agent_commands_list_result(
            LOCAL_HOST_ID,
            json!({ "agentId": "agent-1", "commands": [], "error": null }),
        );

        // `/b` shows `/btw` even though provider returned empty commands.
        state.composer.set_text("/b");
        assert!(state.composer_autocomplete_visible());
        let view = state.composer_autocomplete_view().expect("btw view");
        assert!(view.items.iter().any(|item| matches!(
            item,
            AutocompleteItem::Command(cmd) if cmd.name == "btw" && cmd.source.as_deref() == Some("client")
        )));

        // Non-matching prefix `/xyz` still hides popup when provider has no commands.
        state.composer.set_text("/xyz");
        assert!(!state.composer_autocomplete_visible());
    }
}
