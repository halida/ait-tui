//! State management and RPC lifecycle for Workspace Bot Tickets (T8).
//!
//! Mirrors `ait`'s `bot-tickets.tsx` and `bot-ticket-sheet.tsx`:
//! - Lists open (and optionally closed) tickets via `bot.ticket.list.request`
//! - Inspects one ticket's full request, waiting question, assignments, pulls,
//!   and report history via `bot.ticket.get.request`
//! - Answers a blocked worker's question via `bot.ticket.answer.request`
//! - Closes (`done`/`cancelled`/`failed`) or reopens (`open`) tickets via
//!   `bot.ticket.update.request`, with confirmation for destructive actions.

use serde_json::{Value, json};

use crate::bot::{
    BOT_TICKET_ANSWER_METHOD, BOT_TICKET_CAPABILITIES, BOT_TICKET_GET_METHOD,
    BOT_TICKET_LIST_METHOD, BOT_TICKET_MAX_TEXT_CHARS, BOT_TICKET_OPEN_LIMIT,
    BOT_TICKET_UPDATE_METHOD, BOT_TICKET_WITH_CLOSED_LIMIT, BotTicket, BotTicketSummary,
    is_ticket_closed, order_tickets,
};
use crate::ui::composer::Composer;

use super::{Action, AppState, BotPane, Focus, LOCAL_HOST_ID};

/// Poll interval in UI ticks (~120ms/tick): ~10s for list, ~5s for open detail.
const TICKET_LIST_POLL_TICKS: u64 = 80;
const TICKET_DETAIL_POLL_TICKS: u64 = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BotTicketInputMode {
    /// Owner answering a blocked worker's question (`bot.ticket.answer.request`).
    Answer,
    /// Owner entering an optional outcome before closing a ticket.
    CloseOutcome { status: &'static str },
    /// Destructive confirmation before cancelling or marking a ticket failed.
    ConfirmClose {
        status: &'static str,
        outcome: String,
    },
}

#[derive(Debug, Clone, Default)]
pub struct BotTicketsState {
    pub summaries: Vec<BotTicketSummary>,
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<String>,
    pub include_closed: bool,
    pub selected: usize,
    pub detail_ticket_id: Option<String>,
    pub detail: Option<BotTicket>,
    pub detail_loading: bool,
    pub detail_error: Option<String>,
    pub detail_scroll: usize,
    pub action_pending: bool,
    pub action_error: Option<String>,
    pub answer_queued_notice: bool,
    pub input_mode: Option<BotTicketInputMode>,
    pub input: Composer,
    pub last_list_poll_tick: u64,
    pub last_detail_poll_tick: u64,
}

impl BotTicketsState {
    /// Ordered ticket summaries: waiting first, then other open, then closed.
    pub fn ordered_summaries(&self) -> Vec<BotTicketSummary> {
        order_tickets(&self.summaries)
    }

    pub fn selected_summary(&self) -> Option<BotTicketSummary> {
        let ordered = self.ordered_summaries();
        ordered.get(self.selected).cloned()
    }

    pub fn clamp_selection(&mut self) {
        let len = self.summaries.len();
        if len == 0 {
            self.selected = 0;
        } else if self.selected >= len {
            self.selected = len - 1;
        }
    }

    pub fn is_text_input_active(&self) -> bool {
        matches!(
            self.input_mode,
            Some(BotTicketInputMode::Answer | BotTicketInputMode::CloseOutcome { .. })
        )
    }

    pub fn clear_input(&mut self) {
        self.input_mode = None;
        self.input.set_text(String::new());
    }

    fn upsert_summary(&mut self, ticket: &BotTicket) {
        let summary = ticket.to_summary();
        if !self.include_closed && is_ticket_closed(&summary.status) {
            self.summaries.retain(|item| item.id != summary.id);
        } else if let Some(existing) = self
            .summaries
            .iter_mut()
            .find(|item| item.id == summary.id)
        {
            *existing = summary;
        } else {
            self.summaries.insert(0, summary);
        }
        self.clamp_selection();
    }
}

fn is_conflict_error(code: &str, message: &str) -> bool {
    let code_lower = code.to_ascii_lowercase();
    let msg_lower = message.to_ascii_lowercase();
    code_lower == "conflict"
        || code_lower == "failed_precondition"
        || code_lower.contains("conflict")
        || msg_lower.contains("conflict")
}

fn is_resource_exhausted_error(code: &str) -> bool {
    code.eq_ignore_ascii_case("resource_exhausted")
}

impl AppState {
    /// Whether the host supports Bot Tickets (`bot.ticket.list/get/update.request`).
    pub fn bot_supports_tickets(&self, host_id: &str) -> bool {
        BOT_TICKET_CAPABILITIES
            .iter()
            .all(|method| self.bot_host_supports(host_id, method))
    }

    /// Whether the host also supports answering blocked workers via `bot.ticket.answer.request`.
    pub fn bot_supports_ticket_answers(&self, host_id: &str) -> bool {
        self.bot_supports_tickets(host_id)
            && self.bot_host_supports(host_id, BOT_TICKET_ANSWER_METHOD)
    }

    pub(super) fn bot_ticket_list_action(
        &mut self,
        host_id: &str,
        workspace_id: &str,
        include_closed: bool,
    ) -> Action {
        let params = if include_closed {
            json!({
                "workspaceId": workspace_id,
                "includeClosed": true,
                "limit": BOT_TICKET_WITH_CLOSED_LIMIT,
            })
        } else {
            json!({
                "workspaceId": workspace_id,
                "limit": BOT_TICKET_OPEN_LIMIT,
            })
        };
        self.bot_request_action(host_id, BOT_TICKET_LIST_METHOD, params)
    }

    pub(super) fn bot_ticket_get_action(
        &mut self,
        host_id: &str,
        workspace_id: &str,
        ticket_id: &str,
    ) -> Action {
        self.bot_request_action(
            host_id,
            BOT_TICKET_GET_METHOD,
            json!({
                "workspaceId": workspace_id,
                "ticketId": ticket_id,
            }),
        )
    }

    /// Open the Bot Tickets list view for the active Bot Tab.
    pub fn open_bot_tickets(&mut self) -> Vec<Action> {
        let (host_id, workspace_id, has_bot, include_closed) = match self.active_bot() {
            Some(modal) => (
                modal.host_id.clone(),
                modal.workspace_id.clone(),
                modal.bot.is_some(),
                modal.tickets.include_closed,
            ),
            None => return Vec::new(),
        };
        if !has_bot {
            self.status_message = "尚未设置 Bot".to_owned();
            return Vec::new();
        }
        let supported = self.bot_supports_tickets(&host_id);
        let tick = self.animation_tick;
        if let Some(modal) = self.active_bot_mut() {
            modal.previous_view = match modal.view {
                BotPane::Settings => BotPane::Settings,
                _ => BotPane::Chat,
            };
            modal.view = BotPane::Tickets;
            modal.error = None;
            modal.tickets.error = None;
            modal.tickets.clear_input();
            if supported {
                modal.tickets.loading = true;
                modal.tickets.last_list_poll_tick = tick;
            }
        }
        if !supported {
            return Vec::new();
        }
        vec![self.bot_ticket_list_action(&host_id, &workspace_id, include_closed)]
    }

    /// Close the Tickets list and return to where the user opened it from (Chat or Settings).
    pub fn close_bot_tickets(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.tickets.clear_input();
            modal.view = match modal.previous_view {
                BotPane::Settings => BotPane::Settings,
                _ => BotPane::Chat,
            };
            modal.error = None;
        }
    }

    pub fn bot_tickets_refresh(&mut self) -> Vec<Action> {
        let (host_id, workspace_id, view, include_closed, detail_id) = match self.active_bot() {
            Some(modal) => (
                modal.host_id.clone(),
                modal.workspace_id.clone(),
                modal.view,
                modal.tickets.include_closed,
                modal.tickets.detail_ticket_id.clone(),
            ),
            None => return Vec::new(),
        };
        if !self.bot_supports_tickets(&host_id) {
            return Vec::new();
        }
        let tick = self.animation_tick;
        let mut actions = Vec::new();
        if let Some(modal) = self.active_bot_mut() {
            modal.tickets.error = None;
            modal.tickets.action_error = None;
            modal.tickets.loading = true;
            modal.tickets.last_list_poll_tick = tick;
            if view == BotPane::TicketDetail && detail_id.is_some() {
                modal.tickets.detail_error = None;
                modal.tickets.detail_loading = true;
                modal.tickets.last_detail_poll_tick = tick;
            }
        }
        actions.push(self.bot_ticket_list_action(&host_id, &workspace_id, include_closed));
        if view == BotPane::TicketDetail
            && let Some(ticket_id) = detail_id
        {
            actions.push(self.bot_ticket_get_action(&host_id, &workspace_id, &ticket_id));
        }
        actions
    }

    pub fn bot_tickets_toggle_closed(&mut self) -> Vec<Action> {
        let (host_id, workspace_id, next_include_closed) = match self.active_bot_mut() {
            Some(modal) => {
                modal.tickets.include_closed = !modal.tickets.include_closed;
                modal.tickets.error = None;
                (
                    modal.host_id.clone(),
                    modal.workspace_id.clone(),
                    modal.tickets.include_closed,
                )
            }
            None => return Vec::new(),
        };
        if !self.bot_supports_tickets(&host_id) {
            return Vec::new();
        }
        let tick = self.animation_tick;
        if let Some(modal) = self.active_bot_mut() {
            modal.tickets.loading = true;
            modal.tickets.last_list_poll_tick = tick;
        }
        vec![self.bot_ticket_list_action(&host_id, &workspace_id, next_include_closed)]
    }

    pub fn bot_tickets_move(&mut self, delta: isize) {
        let Some(modal) = self.active_bot_mut() else {
            return;
        };
        let len = modal.tickets.summaries.len();
        if len == 0 {
            modal.tickets.selected = 0;
            return;
        }
        let next = (modal.tickets.selected as isize + delta).clamp(0, (len - 1) as isize);
        modal.tickets.selected = next as usize;
    }

    pub fn bot_tickets_home(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.tickets.selected = 0;
        }
    }

    pub fn bot_tickets_end(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.tickets.selected = modal.tickets.summaries.len().saturating_sub(1);
        }
    }

    pub fn bot_tickets_open_row(&mut self, index: usize) -> Vec<Action> {
        if let Some(modal) = self.active_bot_mut() {
            if index >= modal.tickets.summaries.len() {
                return Vec::new();
            }
            modal.tickets.selected = index;
        }
        self.bot_tickets_open_selected()
    }

    pub fn bot_tickets_open_selected(&mut self) -> Vec<Action> {
        let (host_id, workspace_id, ticket_id) = match self.active_bot() {
            Some(modal) => {
                let Some(summary) = modal.tickets.selected_summary() else {
                    return Vec::new();
                };
                (
                    modal.host_id.clone(),
                    modal.workspace_id.clone(),
                    summary.id,
                )
            }
            None => return Vec::new(),
        };
        if !self.bot_supports_tickets(&host_id) {
            return Vec::new();
        }
        let tick = self.animation_tick;
        if let Some(modal) = self.active_bot_mut() {
            let same_ticket = modal.tickets.detail_ticket_id.as_deref() == Some(ticket_id.as_str());
            modal.view = BotPane::TicketDetail;
            modal.tickets.detail_ticket_id = Some(ticket_id.clone());
            if !same_ticket {
                modal.tickets.detail = None;
                modal.tickets.detail_scroll = 0;
                modal.tickets.answer_queued_notice = false;
            }
            modal.tickets.detail_loading = true;
            modal.tickets.detail_error = None;
            modal.tickets.action_error = None;
            modal.tickets.clear_input();
            modal.tickets.last_detail_poll_tick = tick;
        }
        vec![self.bot_ticket_get_action(&host_id, &workspace_id, &ticket_id)]
    }

    pub fn bot_ticket_back_to_list(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.tickets.clear_input();
            modal.tickets.action_error = None;
            modal.view = BotPane::Tickets;
        }
    }

    pub fn bot_ticket_detail_scroll(&mut self, delta: isize) {
        if let Some(modal) = self.active_bot_mut() {
            if delta >= 0 {
                modal.tickets.detail_scroll =
                    modal.tickets.detail_scroll.saturating_add(delta as usize);
            } else {
                modal.tickets.detail_scroll = modal
                    .tickets
                    .detail_scroll
                    .saturating_sub(delta.unsigned_abs());
            }
        }
    }

    pub fn bot_ticket_detail_home(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.tickets.detail_scroll = 0;
        }
    }

    pub fn bot_ticket_detail_end(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.tickets.detail_scroll = usize::MAX;
        }
    }

    /// Enter answer input mode for a waiting-blocked ticket.
    pub fn bot_ticket_start_answer(&mut self) {
        let (host_id, can_answer, reason_err) = match self.active_bot() {
            Some(modal) => {
                let host_id = modal.host_id.clone();
                let Some(ticket) = modal.tickets.detail.as_ref() else {
                    return;
                };
                if !ticket.is_waiting_blocked() {
                    (
                        host_id,
                        false,
                        Some("当前任务不在等待回答阻塞问题的状态".to_owned()),
                    )
                } else {
                    (host_id, true, None)
                }
            }
            None => return,
        };
        if !can_answer {
            if let Some(modal) = self.active_bot_mut() {
                modal.tickets.action_error = reason_err;
            }
            return;
        }
        if !self.bot_supports_ticket_answers(&host_id) {
            if let Some(modal) = self.active_bot_mut() {
                modal.tickets.action_error =
                    Some("当前主机不支持直接回答任务问题（请升级 Host）".to_owned());
            }
            return;
        }
        if let Some(modal) = self.active_bot_mut() {
            modal.tickets.action_error = None;
            modal.tickets.answer_queued_notice = false;
            modal.tickets.input.set_text(String::new());
            modal.tickets.input_mode = Some(BotTicketInputMode::Answer);
        }
    }

    /// Start a status update: reopen directly, or open optional outcome / confirm flow.
    pub fn bot_ticket_start_update(&mut self, status: &'static str) -> Vec<Action> {
        let (host_id, workspace_id, ticket_id, current_status, can_close, pending) =
            match self.active_bot() {
                Some(modal) => {
                    let Some(ticket) = modal.tickets.detail.as_ref() else {
                        return Vec::new();
                    };
                    (
                        modal.host_id.clone(),
                        modal.workspace_id.clone(),
                        ticket.id.clone(),
                        ticket.status.clone(),
                        ticket.can_close(),
                        modal.tickets.action_pending,
                    )
                }
                None => return Vec::new(),
            };
        if pending || !self.bot_supports_tickets(&host_id) {
            return Vec::new();
        }
        match status {
            "open" => {
                if !is_ticket_closed(&current_status) {
                    return Vec::new();
                }
                if let Some(modal) = self.active_bot_mut() {
                    modal.tickets.action_pending = true;
                    modal.tickets.action_error = None;
                    modal.tickets.clear_input();
                }
                vec![self.bot_request_action(
                    &host_id,
                    BOT_TICKET_UPDATE_METHOD,
                    json!({
                        "workspaceId": workspace_id,
                        "ticketId": ticket_id,
                        "status": "open",
                    }),
                )]
            }
            "done" | "cancelled" | "failed" => {
                if !can_close {
                    return Vec::new();
                }
                if let Some(modal) = self.active_bot_mut() {
                    modal.tickets.action_error = None;
                    modal.tickets.input.set_text(String::new());
                    modal.tickets.input_mode = Some(BotTicketInputMode::CloseOutcome { status });
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Submit the active text input (Answer or CloseOutcome).
    pub fn bot_ticket_submit_input(&mut self) -> Vec<Action> {
        let (host_id, workspace_id, mode, text, ticket) = match self.active_bot() {
            Some(modal) => {
                if modal.tickets.action_pending {
                    return Vec::new();
                }
                let Some(mode) = modal.tickets.input_mode.clone() else {
                    return Vec::new();
                };
                (
                    modal.host_id.clone(),
                    modal.workspace_id.clone(),
                    mode,
                    modal.tickets.input.text().trim().to_owned(),
                    modal.tickets.detail.clone(),
                )
            }
            None => return Vec::new(),
        };
        let Some(ticket) = ticket else {
            return Vec::new();
        };
        if text.chars().count() > BOT_TICKET_MAX_TEXT_CHARS {
            if let Some(modal) = self.active_bot_mut() {
                modal.tickets.action_error = Some(format!(
                    "内容超出上限（最多 {BOT_TICKET_MAX_TEXT_CHARS} 字符）"
                ));
            }
            return Vec::new();
        }
        match mode {
            BotTicketInputMode::Answer => {
                if text.is_empty() {
                    if let Some(modal) = self.active_bot_mut() {
                        modal.tickets.action_error = Some("回答内容不能为空".to_owned());
                    }
                    return Vec::new();
                }
                let Some(agent_id) = ticket
                    .waiting
                    .as_ref()
                    .filter(|w| w.is_blocked())
                    .map(|w| w.agent_id.clone())
                    .filter(|id| !id.is_empty())
                else {
                    if let Some(modal) = self.active_bot_mut() {
                        modal.tickets.action_error =
                            Some("任务当前没有等待回答的 worker".to_owned());
                    }
                    return Vec::new();
                };
                if let Some(modal) = self.active_bot_mut() {
                    modal.tickets.action_pending = true;
                    modal.tickets.action_error = None;
                }
                vec![self.bot_request_action(
                    &host_id,
                    BOT_TICKET_ANSWER_METHOD,
                    json!({
                        "workspaceId": workspace_id,
                        "ticketId": ticket.id,
                        "agentId": agent_id,
                        "answer": text,
                    }),
                )]
            }
            BotTicketInputMode::CloseOutcome { status } => {
                if matches!(status, "cancelled" | "failed") {
                    if let Some(modal) = self.active_bot_mut() {
                        modal.tickets.action_error = None;
                        modal.tickets.input_mode = Some(BotTicketInputMode::ConfirmClose {
                            status,
                            outcome: text,
                        });
                    }
                    return Vec::new();
                }
                self.dispatch_bot_ticket_update(&host_id, &workspace_id, &ticket.id, status, &text)
            }
            BotTicketInputMode::ConfirmClose { status, outcome } => self
                .dispatch_bot_ticket_update(&host_id, &workspace_id, &ticket.id, status, &outcome),
        }
    }

    fn dispatch_bot_ticket_update(
        &mut self,
        host_id: &str,
        workspace_id: &str,
        ticket_id: &str,
        status: &'static str,
        outcome: &str,
    ) -> Vec<Action> {
        if let Some(modal) = self.active_bot_mut() {
            modal.tickets.action_pending = true;
            modal.tickets.action_error = None;
        }
        let mut params = json!({
            "workspaceId": workspace_id,
            "ticketId": ticket_id,
            "status": status,
        });
        if status != "open" && !outcome.trim().is_empty() {
            params["outcome"] = json!(outcome.trim());
        }
        vec![self.bot_request_action(host_id, BOT_TICKET_UPDATE_METHOD, params)]
    }

    pub fn bot_ticket_cancel_input(&mut self) {
        if let Some(modal) = self.active_bot_mut() {
            modal.tickets.clear_input();
            modal.tickets.action_error = None;
        }
    }

    /// Open an assigned Agent from the current ticket detail if it belongs to this workspace.
    pub fn bot_ticket_open_agent(&mut self, agent_id: &str) -> Vec<Action> {
        let Some(workspace_id) = self.active_bot().map(|m| m.workspace_id.clone()) else {
            return Vec::new();
        };
        let Some(agent) = self.agent_by_id(agent_id).cloned() else {
            self.status_message = "该 Agent 当前不在会话列表中".to_owned();
            return Vec::new();
        };
        if self.agent_workspace_id(&agent) != workspace_id {
            self.status_message = "该 Agent 不在当前 Workspace 中".to_owned();
            return Vec::new();
        }
        self.focus = Focus::Timeline;
        if agent.parent_agent_id.is_some() || agent.bot_dispatched {
            self.open_subagent(agent_id.to_owned())
        } else {
            self.select_agent(agent_id.to_owned())
        }
    }

    /// Periodic polling for Bot Tickets across open Bot Tabs.
    pub(super) fn bot_tickets_poll_tick(&mut self, tick: u64) -> Vec<Action> {
        let mut actions = Vec::new();
        let keys: Vec<String> = self.bot_tabs.keys().cloned().collect();
        for key in keys {
            let Some((host_id, workspace_id, include_closed, view, detail_id)) =
                self.bot_tabs.get(&key).and_then(|modal| {
                    if !modal.supported || modal.bot.is_none() {
                        return None;
                    }
                    Some((
                        modal.host_id.clone(),
                        modal.workspace_id.clone(),
                        modal.tickets.include_closed,
                        modal.view,
                        modal.tickets.detail_ticket_id.clone(),
                    ))
                })
            else {
                continue;
            };
            if !self.bot_supports_tickets(&host_id) {
                continue;
            }
            let (do_list, do_detail) = match self.bot_tabs.get_mut(&key) {
                Some(modal) => {
                    let do_list = !modal.tickets.loading
                        && !modal.tickets.action_pending
                        && tick.saturating_sub(modal.tickets.last_list_poll_tick)
                            >= TICKET_LIST_POLL_TICKS;
                    let do_detail = view == BotPane::TicketDetail
                        && !modal.tickets.detail_loading
                        && !modal.tickets.action_pending
                        && detail_id.is_some()
                        && tick.saturating_sub(modal.tickets.last_detail_poll_tick)
                            >= TICKET_DETAIL_POLL_TICKS;
                    if do_list {
                        modal.tickets.last_list_poll_tick = tick;
                    }
                    if do_detail {
                        modal.tickets.last_detail_poll_tick = tick;
                    }
                    (do_list, do_detail)
                }
                None => (false, false),
            };
            if do_list {
                actions.push(self.bot_ticket_list_action(&host_id, &workspace_id, include_closed));
            }
            if do_detail && let Some(ticket_id) = detail_id {
                actions.push(self.bot_ticket_get_action(&host_id, &workspace_id, &ticket_id));
            }
        }
        actions
    }

    pub(super) fn handle_bot_ticket_rpc_result(
        &mut self,
        key: &str,
        method: &str,
        result: &Value,
    ) -> Vec<Action> {
        match method {
            BOT_TICKET_LIST_METHOD => {
                let tickets = result
                    .get("tickets")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(BotTicketSummary::from_value)
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(modal) = self.bot_tabs.get_mut(key) {
                    modal.tickets.loading = false;
                    modal.tickets.loaded = true;
                    modal.tickets.error = None;
                    modal.tickets.summaries = tickets;
                    modal.tickets.clamp_selection();
                }
                Vec::new()
            }
            BOT_TICKET_GET_METHOD => {
                let ticket = result.get("ticket").and_then(BotTicket::from_value);
                if let Some(modal) = self.bot_tabs.get_mut(key) {
                    modal.tickets.detail_loading = false;
                    if let Some(ticket) = ticket {
                        modal.tickets.detail_error = None;
                        modal.tickets.upsert_summary(&ticket);
                        if modal.tickets.detail_ticket_id.as_deref() == Some(ticket.id.as_str()) {
                            modal.tickets.detail = Some(ticket);
                        }
                    } else {
                        modal.tickets.detail_error = Some("解析任务详情失败".to_owned());
                    }
                }
                Vec::new()
            }
            BOT_TICKET_UPDATE_METHOD => {
                let ticket = result.get("ticket").and_then(BotTicket::from_value);
                let (host_id, workspace_id, include_closed) = match self.bot_tabs.get_mut(key) {
                    Some(modal) => {
                        modal.tickets.action_pending = false;
                        modal.tickets.action_error = None;
                        modal.tickets.clear_input();
                        if let Some(ticket) = ticket {
                            modal.tickets.upsert_summary(&ticket);
                            if modal.tickets.detail_ticket_id.as_deref() == Some(ticket.id.as_str())
                            {
                                modal.tickets.detail = Some(ticket);
                            }
                        }
                        (
                            modal.host_id.clone(),
                            modal.workspace_id.clone(),
                            modal.tickets.include_closed,
                        )
                    }
                    None => return Vec::new(),
                };
                self.status_message = "任务状态已更新".to_owned();
                if self.bot_supports_tickets(&host_id) {
                    vec![self.bot_ticket_list_action(&host_id, &workspace_id, include_closed)]
                } else {
                    Vec::new()
                }
            }
            BOT_TICKET_ANSWER_METHOD => {
                let ticket = result.get("ticket").and_then(BotTicket::from_value);
                let delivered = result
                    .get("delivered")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let (host_id, workspace_id, include_closed) = match self.bot_tabs.get_mut(key) {
                    Some(modal) => {
                        modal.tickets.action_pending = false;
                        modal.tickets.action_error = None;
                        modal.tickets.answer_queued_notice = !delivered;
                        modal.tickets.clear_input();
                        if let Some(ticket) = ticket {
                            modal.tickets.upsert_summary(&ticket);
                            if modal.tickets.detail_ticket_id.as_deref() == Some(ticket.id.as_str())
                            {
                                modal.tickets.detail = Some(ticket);
                            }
                        }
                        (
                            modal.host_id.clone(),
                            modal.workspace_id.clone(),
                            modal.tickets.include_closed,
                        )
                    }
                    None => return Vec::new(),
                };
                self.status_message = if delivered {
                    "回答已发送给 worker".to_owned()
                } else {
                    "回答已记录，worker 空闲后将自动投递".to_owned()
                };
                if self.bot_supports_tickets(&host_id) {
                    vec![self.bot_ticket_list_action(&host_id, &workspace_id, include_closed)]
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn handle_bot_ticket_rpc_error(
        &mut self,
        key: &str,
        method: &str,
        code: &str,
        message: &str,
        text: &str,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        let conflict = is_conflict_error(code, message);
        let (host_id, workspace_id, detail_id) = match self.bot_tabs.get_mut(key) {
            Some(modal) => {
                match method {
                    BOT_TICKET_LIST_METHOD => {
                        modal.tickets.loading = false;
                        modal.tickets.loaded = true;
                        modal.tickets.error = Some(text.to_owned());
                    }
                    BOT_TICKET_GET_METHOD => {
                        modal.tickets.detail_loading = false;
                        modal.tickets.detail_error = Some(text.to_owned());
                    }
                    BOT_TICKET_UPDATE_METHOD => {
                        modal.tickets.action_pending = false;
                        let friendly = if is_resource_exhausted_error(code) {
                            "进行中的任务已达上限，请先关闭其他任务后再重开".to_owned()
                        } else if conflict {
                            "任务状态已发生变化，正在刷新最新状态".to_owned()
                        } else {
                            text.to_owned()
                        };
                        modal.tickets.action_error = Some(friendly);
                        if matches!(
                            modal.tickets.input_mode,
                            Some(BotTicketInputMode::ConfirmClose { .. })
                        ) {
                            modal.tickets.clear_input();
                        }
                    }
                    BOT_TICKET_ANSWER_METHOD => {
                        modal.tickets.action_pending = false;
                        let friendly = if conflict {
                            "该问题已不再等待当前 worker 回答，正在刷新最新状态".to_owned()
                        } else {
                            text.to_owned()
                        };
                        modal.tickets.action_error = Some(friendly);
                    }
                    _ => {}
                }
                (
                    modal.host_id.clone(),
                    modal.workspace_id.clone(),
                    modal.tickets.detail_ticket_id.clone(),
                )
            }
            None => return Vec::new(),
        };
        if conflict
            && matches!(method, BOT_TICKET_UPDATE_METHOD | BOT_TICKET_ANSWER_METHOD)
            && let Some(ticket_id) = detail_id
        {
            actions.push(self.bot_ticket_get_action(&host_id, &workspace_id, &ticket_id));
        }
        actions
    }

    /// Resolve a friendly display name for an Agent ID from the local directory.
    pub fn bot_ticket_agent_name(&self, host_id: &str, agent_id: &str) -> String {
        if let Some(agent) = self.agents.iter().find(|agent| {
            agent.id == agent_id
                && ((host_id == LOCAL_HOST_ID && agent.host_id == LOCAL_HOST_ID)
                    || agent.host_id == host_id)
        }) {
            let display = agent.display_title();
            let title = display.trim();
            if !title.is_empty() {
                return title.to_owned();
            }
        }
        let short: String = agent_id.chars().take(8).collect();
        format!("Agent {short}")
    }
}

#[cfg(test)]
mod tests {
    use crate::state::RpcRequest;
    use super::*;
    use crate::bot::{BOT_CORE_CAPABILITIES, BotExecution, BotStateKind, BotView};
    use crate::client::ClientEvent;
    use crate::client::protocol::{AgentSnapshot, CAPABILITIES, Workspace};
    use crate::state::{BotModal, bot_tab_id};

    fn setup_bot_state(with_tickets: bool, with_answers: bool) -> AppState {
        let mut state = AppState::new("ws://local".to_owned());
        let mut caps: Vec<String> = BOT_CORE_CAPABILITIES
            .iter()
            .map(|m| (*m).to_owned())
            .collect();
        if with_tickets {
            caps.extend(BOT_TICKET_CAPABILITIES.iter().map(|m| (*m).to_owned()));
        }
        if with_answers {
            caps.push(BOT_TICKET_ANSWER_METHOD.to_owned());
        }
        state.host_registry.set_capabilities(LOCAL_HOST_ID, caps);
        state.workspaces.push(Workspace {
            id: "w1".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            name: "Main WS".to_owned(),
            workspace_directory: "/repo/w1".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.bot_tabs.insert(
            "w1".to_owned(),
            BotModal {
                host_id: LOCAL_HOST_ID.to_owned(),
                workspace_id: "w1".to_owned(),
                workspace_title: "Main WS".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                bot: Some(BotView {
                    workspace_id: "w1".to_owned(),
                    execution: BotExecution {
                        provider: "codex".to_owned(),
                        model: Some("gpt-5".to_owned()),
                        ..Default::default()
                    },
                    state: BotStateKind::Active,
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        state.selected_agent = Some(bot_tab_id("w1"));
        state
    }

    #[test]
    fn capabilities_include_all_bot_ticket_methods() {
        for method in [
            BOT_TICKET_LIST_METHOD,
            BOT_TICKET_GET_METHOD,
            BOT_TICKET_UPDATE_METHOD,
            BOT_TICKET_ANSWER_METHOD,
        ] {
            assert!(
                CAPABILITIES.contains(&method),
                "CAPABILITIES must advertise {method}"
            );
        }
    }

    #[test]
    fn ticket_capability_gates_prevent_unsupported_requests() {
        let mut unsupported = setup_bot_state(false, false);
        assert!(!unsupported.bot_supports_tickets(LOCAL_HOST_ID));
        let actions = unsupported.open_bot_tickets();
        assert!(actions.is_empty());
        assert_eq!(unsupported.active_bot().unwrap().view, BotPane::Tickets);

        // Supports list/get/update, but not answers.
        let mut read_only_answers = setup_bot_state(true, false);
        assert!(read_only_answers.bot_supports_tickets(LOCAL_HOST_ID));
        assert!(!read_only_answers.bot_supports_ticket_answers(LOCAL_HOST_ID));
        read_only_answers.active_bot_mut().unwrap().tickets.detail =
            BotTicket::from_value(&json!({
                "id": "t1",
                "title": "Blocked",
                "status": "waiting",
                "waiting": {"reason": "blocked", "agentId": "a1", "since": "t", "question": "Q?"}
            }));
        read_only_answers.bot_ticket_start_answer();
        assert!(
            read_only_answers
                .active_bot()
                .unwrap()
                .tickets
                .input_mode
                .is_none()
        );
        assert!(
            read_only_answers
                .active_bot()
                .unwrap()
                .tickets
                .action_error
                .is_some()
        );
    }

    #[test]
    fn ticket_list_detail_answer_and_conflict_refresh_lifecycle() {
        let mut state = setup_bot_state(true, true);
        let actions = state.open_bot_tickets();
        assert!(actions.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_TICKET_LIST_METHOD
                    && params["workspaceId"] == "w1"
                    && params["limit"] == BOT_TICKET_OPEN_LIMIT
                    && params.get("includeClosed").is_none()
        )));

        // Toggle closed requests includeClosed: true + limit 64.
        let toggle = state.bot_tickets_toggle_closed();
        assert!(toggle.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_TICKET_LIST_METHOD
                    && params["includeClosed"] == true
                    && params["limit"] == BOT_TICKET_WITH_CLOSED_LIMIT
        )));

        // Deliver list result with open + waiting; waiting sorts first.
        state.on_rpc_result(
            BOT_TICKET_LIST_METHOD,
            json!({
                "tickets": [
                    {"id": "t-open", "title": "Open", "status": "open"},
                    {
                        "id": "t-wait",
                        "title": "Waiting",
                        "status": "waiting",
                        "waiting": {"reason": "blocked", "agentId": "worker-1", "since": "s1", "question": "Which port?"}
                    }
                ]
            }),
        );
        let open_detail = state.bot_tickets_open_selected();
        assert!(open_detail.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_TICKET_GET_METHOD && params["ticketId"] == "t-wait"
        )));
        assert_eq!(state.active_bot().unwrap().view, BotPane::TicketDetail);

        // Deliver detail.
        state.on_rpc_result(
            BOT_TICKET_GET_METHOD,
            json!({
                "ticket": {
                    "id": "t-wait",
                    "title": "Waiting",
                    "status": "waiting",
                    "request": "Configure port",
                    "waiting": {"reason": "blocked", "agentId": "worker-1", "since": "s1", "question": "Which port?"},
                    "reports": []
                }
            }),
        );

        // Start answer; empty answer is rejected locally.
        state.bot_ticket_start_answer();
        assert_eq!(
            state.active_bot().unwrap().tickets.input_mode,
            Some(BotTicketInputMode::Answer)
        );
        assert!(state.bot_ticket_submit_input().is_empty());
        assert!(state.active_bot().unwrap().tickets.action_error.is_some());

        // Valid answer dispatches bot.ticket.answer.request with waiting.agentId.
        state
            .active_bot_mut()
            .unwrap()
            .tickets
            .input
            .set_text("Use 8080".to_owned());
        let sent = state.bot_ticket_submit_input();
        assert!(sent.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_TICKET_ANSWER_METHOD
                    && params["ticketId"] == "t-wait"
                    && params["agentId"] == "worker-1"
                    && params["answer"] == "Use 8080"
        )));

        // Conflict error clears pending and triggers bot.ticket.get.request refresh.
        let retry_actions = state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_TICKET_ANSWER_METHOD.to_owned(),
            request_id: Some("r1".to_owned()),
            code: "conflict".to_owned(),
            message: "worker changed".to_owned(),
        });
        assert!(!state.active_bot().unwrap().tickets.action_pending);
        assert!(retry_actions.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_TICKET_GET_METHOD && params["ticketId"] == "t-wait"
        )));

        // Successful answer with delivered=false sets queued notice & refreshes list.
        let after = state.on_rpc_result(
            BOT_TICKET_ANSWER_METHOD,
            json!({
                "delivered": false,
                "ticket": {
                    "id": "t-wait",
                    "title": "Waiting",
                    "status": "open",
                    "request": "Configure port",
                    "reports": []
                }
            }),
        );
        assert!(state.active_bot().unwrap().tickets.answer_queued_notice);
        assert!(after.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { method, .. }) if method == BOT_TICKET_LIST_METHOD
        )));
    }

    #[test]
    fn ticket_update_confirms_cancel_and_handles_reopen_and_open_limit() {
        let mut state = setup_bot_state(true, true);
        state.active_bot_mut().unwrap().view = BotPane::TicketDetail;
        state.active_bot_mut().unwrap().tickets.detail_ticket_id = Some("t1".to_owned());
        state.active_bot_mut().unwrap().tickets.detail = BotTicket::from_value(&json!({
            "id": "t1",
            "title": "Task",
            "status": "open",
            "request": "Do it"
        }));

        // Cancel requires outcome -> ConfirmClose -> RPC.
        assert!(state.bot_ticket_start_update("cancelled").is_empty());
        assert_eq!(
            state.active_bot().unwrap().tickets.input_mode,
            Some(BotTicketInputMode::CloseOutcome {
                status: "cancelled"
            })
        );
        state
            .active_bot_mut()
            .unwrap()
            .tickets
            .input
            .set_text("No longer needed".to_owned());
        assert!(state.bot_ticket_submit_input().is_empty());
        assert_eq!(
            state.active_bot().unwrap().tickets.input_mode,
            Some(BotTicketInputMode::ConfirmClose {
                status: "cancelled",
                outcome: "No longer needed".to_owned()
            })
        );
        let confirm_actions = state.bot_ticket_submit_input();
        assert!(confirm_actions.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_TICKET_UPDATE_METHOD
                    && params["status"] == "cancelled"
                    && params["outcome"] == "No longer needed"
        )));

        // Mark cancelled in state, then test reopen + resource_exhausted error.
        state.on_rpc_result(
            BOT_TICKET_UPDATE_METHOD,
            json!({
                "changed": true,
                "ticket": {"id": "t1", "title": "Task", "status": "cancelled", "request": "Do it"}
            }),
        );
        let reopen = state.bot_ticket_start_update("open");
        assert!(reopen.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_TICKET_UPDATE_METHOD
                    && params["status"] == "open"
                    && params.get("outcome").is_none()
        )));
        let reopen_id = reopen[0]
            .rpc_request_id()
            .expect("reopen request id")
            .to_owned();
        let _ = state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_TICKET_UPDATE_METHOD.to_owned(),
            request_id: Some(reopen_id),
            code: "resource_exhausted".to_owned(),
            message: "too many open tickets".to_owned(),
        });
        assert!(
            state
                .active_bot()
                .unwrap()
                .tickets
                .action_error
                .as_deref()
                .is_some_and(|msg| msg.contains("上限"))
        );
    }

    #[test]
    fn remote_host_tickets_route_via_request_to_and_open_same_workspace_agent() {
        let mut state = AppState::new("ws://local".to_owned());
        let mut caps: Vec<String> = BOT_CORE_CAPABILITIES
            .iter()
            .map(|m| (*m).to_owned())
            .collect();
        caps.extend(BOT_TICKET_CAPABILITIES.iter().map(|m| (*m).to_owned()));
        state.host_registry.set_capabilities("node-2", caps);
        state.workspaces.push(Workspace {
            id: "w-remote".to_owned(),
            host_id: "node-2".to_owned(),
            name: "Remote WS".to_owned(),
            workspace_directory: "/srv/repo".to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "ag-remote".to_owned(),
            host_id: "node-2".to_owned(),
            title: Some("Worker A".to_owned()),
            cwd: "/srv/repo".to_owned(),
            bot_dispatched: true,
            ..Default::default()
        });
        state.selected_workspace = Some("w-remote".to_owned());
        state.bot_tabs.insert(
            "w-remote".to_owned(),
            BotModal {
                host_id: "node-2".to_owned(),
                workspace_id: "w-remote".to_owned(),
                workspace_title: "Remote WS".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                bot: Some(BotView {
                    workspace_id: "w-remote".to_owned(),
                    state: BotStateKind::Active,
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        state.selected_agent = Some(bot_tab_id("w-remote"));

        let actions = state.open_bot_tickets();
        assert!(actions.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { host_id, method, params, .. })
                if host_id == "node-2"
                    && method == BOT_TICKET_LIST_METHOD
                    && params["workspaceId"] == "w-remote"
        )));
        assert_eq!(state.bot_ticket_agent_name("node-2", "ag-remote"), "Worker A");

        let _ = state.bot_ticket_open_agent("ag-remote");
        assert_eq!(state.selected_agent.as_deref(), Some("ag-remote"));
    }
}
