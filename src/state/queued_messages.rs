use super::*;

use crate::client::protocol::AgentInputQueue;

/// Target identity captured when the read-only queued-messages modal opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueuedMessagesTarget {
    Agent(String),
    Bot(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedMessagesModal {
    pub target: QueuedMessagesTarget,
    pub scroll: usize,
    pub viewport_rows: usize,
    pub max_scroll: usize,
    pub selected_idx: usize,
    pub follow_selection: bool,
    pub editing: Option<Composer>,
    pub pending_action: Option<String>,
    pub error: Option<String>,
}

impl QueuedMessagesModal {
    pub fn new(target: QueuedMessagesTarget) -> Self {
        Self {
            target,
            scroll: 0,
            viewport_rows: 0,
            max_scroll: 0,
            selected_idx: 0,
            follow_selection: false,
            editing: None,
            pending_action: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueuedMessageKind {
    NextTurn,
    NextStep,
    LocalPending,
    LocalQueued,
    BotQueued,
    BotPending,
}

impl QueuedMessageKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::NextTurn => "下一轮",
            Self::NextStep => "当前回合下一步（steer）",
            Self::LocalPending => "提交中",
            Self::LocalQueued => "已排队（等待 Host 同步）",
            Self::BotQueued => "Bot 排队中",
            Self::BotPending => "Bot 提交中",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedMessageItem {
    pub kind: QueuedMessageKind,
    pub message_id: String,
    pub text: String,
    pub created_at: Option<String>,
    pub image_count: usize,
    pub attachment_count: usize,
    pub position_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedMessagesView {
    /// `Agent` or `Bot`.
    pub target_kind: &'static str,
    pub target_title: String,
    pub target_id: String,
    pub host_id: String,
    pub detail: String,
    /// Whether the Host reports a daemon-owned queue snapshot (older daemons
    /// only expose locally-submitted queued messages).
    pub snapshot_supported: bool,
    /// Whether the Host supports interactive queue mutations (edit/steer/remove).
    pub can_manage: bool,
    pub items: Vec<QueuedMessageItem>,
}

/// A locally queued message waiting for its daemon queue snapshot or for the
/// next turn to start. Kept separately so old daemons without `inputQueue`
/// still expose recent queued content, and reconciled away as soon as the
/// authoritative snapshot/live event/timeline covers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalQueuedSend {
    pub host_id: String,
    pub agent_id: String,
    pub message_id: String,
    pub text: String,
    pub created_at: Option<String>,
    pub image_count: usize,
    pub attachment_count: usize,
    pub accepted: bool,
}

impl AppState {
    pub fn open_queued_messages_modal(&mut self) -> Vec<Action> {
        if self.is_file_tab_active() {
            self.status_message = "当前 Tab 不支持排队消息".to_owned();
            return Vec::new();
        }
        let Some(selected_agent) = self.selected_agent.clone() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        let target = if let Some(workspace_id) = self.selected_bot_workspace().map(str::to_owned) {
            QueuedMessagesTarget::Bot(workspace_id)
        } else {
            QueuedMessagesTarget::Agent(selected_agent)
        };
        self.modal = Some(Modal::QueuedMessages(QueuedMessagesModal::new(target)));
        Vec::new()
    }

    pub fn scroll_queued_messages(&mut self, delta: isize) {
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            let max = modal.max_scroll as isize;
            modal.scroll = (modal.scroll as isize + delta).clamp(0, max.max(0)) as usize;
            modal.follow_selection = false;
        }
    }

    pub fn queued_messages_is_selectable(&self) -> bool {
        let Some(Modal::QueuedMessages(modal)) = &self.modal else {
            return false;
        };
        self.queued_messages_view(&modal.target)
            .is_some_and(|view| view.can_manage && !view.items.is_empty())
    }

    pub fn queued_messages_scroll_home(&mut self) {
        let selectable = self.queued_messages_is_selectable();
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            if selectable {
                modal.selected_idx = 0;
            }
            modal.scroll = 0;
            modal.follow_selection = false;
        }
    }

    pub fn queued_messages_scroll_end(&mut self) {
        let count = if self.queued_messages_is_selectable() {
            self.modal.as_ref().and_then(|m| match m {
                Modal::QueuedMessages(modal) => self
                    .queued_messages_view(&modal.target)
                    .map(|view| view.items.len()),
                _ => None,
            })
        } else {
            None
        };
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            if let Some(count) = count {
                modal.selected_idx = count.saturating_sub(1);
            }
            modal.scroll = modal.max_scroll;
            modal.follow_selection = false;
        }
    }

    pub fn queued_messages_page(&self) -> isize {
        let rows = match &self.modal {
            Some(Modal::QueuedMessages(modal)) if modal.viewport_rows > 0 => modal.viewport_rows,
            _ => PAGE_SCROLL_LINES,
        };
        rows.clamp(1, PAGE_SCROLL_LINES) as isize
    }

    pub fn select_queued_message_delta(&mut self, delta: isize) {
        let Some(target) = self.modal.as_ref().and_then(|modal| match modal {
            Modal::QueuedMessages(m) => Some(m.target.clone()),
            _ => None,
        }) else {
            return;
        };
        let count = self
            .queued_messages_view(&target)
            .map(|view| view.items.len())
            .unwrap_or(0);
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            modal.error = None;
            if count == 0 {
                modal.selected_idx = 0;
            } else {
                let current = modal.selected_idx.min(count - 1) as isize;
                modal.selected_idx = (current + delta).rem_euclid(count as isize) as usize;
                modal.follow_selection = true;
            }
        }
    }

    pub fn select_queued_message_index(&mut self, idx: usize) {
        let Some(target) = self.modal.as_ref().and_then(|modal| match modal {
            Modal::QueuedMessages(m) => Some(m.target.clone()),
            _ => None,
        }) else {
            return;
        };
        let count = self
            .queued_messages_view(&target)
            .map(|view| view.items.len())
            .unwrap_or(0);
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            modal.error = None;
            modal.selected_idx = if count == 0 {
                0
            } else {
                modal.follow_selection = true;
                idx.min(count - 1)
            };
        }
    }

    fn selected_manageable_queued_item(
        &self,
    ) -> Result<(String, String, QueuedMessageItem), String> {
        let Some(Modal::QueuedMessages(modal)) = &self.modal else {
            return Err("排队消息弹窗未打开".to_owned());
        };
        if modal.pending_action.is_some() {
            return Err("上一个队列操作尚未完成，请稍候".to_owned());
        }
        let Some(view) = self.queued_messages_view(&modal.target) else {
            return Err("目标 Agent / Bot 已不可用".to_owned());
        };
        if !view.can_manage {
            return Err("当前目标不支持编辑或管理排队消息".to_owned());
        }
        let Some(item) = view
            .items
            .get(modal.selected_idx.min(view.items.len().saturating_sub(1)))
            .cloned()
        else {
            return Err("当前没有可操作的排队消息".to_owned());
        };
        if !matches!(
            item.kind,
            QueuedMessageKind::NextTurn | QueuedMessageKind::NextStep
        ) || item.message_id.trim().is_empty()
        {
            return Err("该消息尚未由 Host 托管，暂不支持修改".to_owned());
        }
        Ok((view.host_id, view.target_id, item))
    }

    pub fn start_edit_queued_message(&mut self) {
        let item = match self.selected_manageable_queued_item() {
            Ok((_, _, item)) => item,
            Err(message) => {
                if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
                    modal.error = Some(message);
                }
                return;
            }
        };
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            let mut composer = Composer::default();
            composer.set_text(item.text);
            modal.editing = Some(composer);
            modal.error = None;
        }
    }

    pub fn cancel_edit_queued_message(&mut self) {
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            modal.editing = None;
            modal.error = None;
        }
    }

    pub fn submit_edit_queued_message(&mut self) -> Vec<Action> {
        let text = match &self.modal {
            Some(Modal::QueuedMessages(modal)) => match &modal.editing {
                Some(composer) => composer.text().to_owned(),
                None => return Vec::new(),
            },
            _ => return Vec::new(),
        };
        if text.trim().is_empty() {
            if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
                modal.error = Some("输入内容不能为空".to_owned());
            }
            return Vec::new();
        }
        let (host_id, agent_id, item) = match self.selected_manageable_queued_item() {
            Ok(tuple) => tuple,
            Err(message) => {
                if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
                    modal.error = Some(message);
                }
                return Vec::new();
            }
        };
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            modal.editing = None;
            modal.error = None;
            modal.pending_action = Some("edit".to_owned());
        }
        vec![self.issue_host_rpc(
            &host_id,
            crate::client::protocol::AGENT_QUEUE_UPDATE_METHOD,
            json!({
                "agentId": agent_id,
                "messageId": item.message_id,
                "action": "edit",
                "text": text,
            }),
            RequestKind::AgentQueueUpdate {
                host_id: effective_host_id(&host_id).to_owned(),
                agent_id,
                action: "edit".to_owned(),
            },
        )]
    }

    pub fn remove_selected_queued_message(&mut self) -> Vec<Action> {
        let (host_id, agent_id, item) = match self.selected_manageable_queued_item() {
            Ok(tuple) => tuple,
            Err(message) => {
                if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
                    modal.error = Some(message);
                }
                return Vec::new();
            }
        };
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            modal.error = None;
            modal.pending_action = Some("remove".to_owned());
        }
        vec![self.issue_host_rpc(
            &host_id,
            crate::client::protocol::AGENT_QUEUE_UPDATE_METHOD,
            json!({
                "agentId": agent_id,
                "messageId": item.message_id,
                "action": "remove",
            }),
            RequestKind::AgentQueueUpdate {
                host_id: effective_host_id(&host_id).to_owned(),
                agent_id,
                action: "remove".to_owned(),
            },
        )]
    }

    pub fn steer_selected_queued_message(&mut self) -> Vec<Action> {
        let (host_id, agent_id, item) = match self.selected_manageable_queued_item() {
            Ok(tuple) => tuple,
            Err(message) => {
                if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
                    modal.error = Some(message);
                }
                return Vec::new();
            }
        };
        if item.kind == QueuedMessageKind::NextStep {
            if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
                modal.error = Some("该消息已在当前回合下一步（steer）队列中".to_owned());
            }
            return Vec::new();
        }
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            modal.error = None;
            modal.pending_action = Some("steer".to_owned());
        }
        vec![self.issue_host_rpc(
            &host_id,
            crate::client::protocol::AGENT_QUEUE_UPDATE_METHOD,
            json!({
                "agentId": agent_id,
                "messageId": item.message_id,
                "action": "steer",
            }),
            RequestKind::AgentQueueUpdate {
                host_id: effective_host_id(&host_id).to_owned(),
                agent_id,
                action: "steer".to_owned(),
            },
        )]
    }

    fn clamp_queued_modal_selection(&mut self, target_agent_id: &str) {
        let matches_target = matches!(
            &self.modal,
            Some(Modal::QueuedMessages(modal))
                if matches!(&modal.target, QueuedMessagesTarget::Agent(id) if id == target_agent_id)
        );
        if !matches_target {
            return;
        }
        let count = self
            .queued_messages_view(&QueuedMessagesTarget::Agent(target_agent_id.to_owned()))
            .map(|view| view.items.len())
            .unwrap_or(0);
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            modal.selected_idx = if count == 0 {
                0
            } else {
                modal.selected_idx.min(count - 1)
            };
        }
    }

    pub(super) fn handle_queue_update_result(
        &mut self,
        host_id: &str,
        result: &Value,
        context: Option<&PendingRequest>,
    ) {
        let (req_agent_id, req_action) = match context.map(|ctx| &ctx.kind) {
            Some(RequestKind::AgentQueueUpdate {
                agent_id, action, ..
            }) => (Some(agent_id.as_str()), Some(action.as_str())),
            _ => (None, None),
        };
        let target_agent_id = result
            .get("agentId")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
            .or(req_agent_id)
            .map(str::to_owned);
        if let (Some(agent_id), Some(queue_val)) = (
            target_agent_id.as_deref(),
            result.get("queue").filter(|v| v.is_object()),
        ) {
            if let Some(agent) = self.agents.iter_mut().find(|a| {
                a.id == agent_id && effective_host_id(&a.host_id) == effective_host_id(host_id)
            }) {
                agent.input_queue = Some(AgentInputQueue::from_value(queue_val));
            }
            self.prune_local_queued_sends(true);
        }
        let error_text = result
            .get("error")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let accepted = result.get("accepted").and_then(Value::as_bool);
        let rejected = accepted == Some(false) || (accepted.is_none() && error_text.is_some());
        let mapped_error = rejected.then(|| {
            match result.get("code").and_then(Value::as_str) {
                Some("queue-item-not-found") => "该排队消息已开始执行或不存在".to_owned(),
                Some("steer-unavailable") => "当前 Agent 不支持中途引导（steer）".to_owned(),
                Some("invalid-input") => "输入内容无效".to_owned(),
                _ => error_text
                    .map(str::to_owned)
                    .unwrap_or_else(|| "排队消息操作失败".to_owned()),
            }
        });
        if let Some(agent_id) = target_agent_id.as_deref() {
            if let Some(Modal::QueuedMessages(modal)) = &mut self.modal
                && matches!(&modal.target, QueuedMessagesTarget::Agent(id) if id == agent_id)
            {
                modal.pending_action = None;
                modal.error = mapped_error.clone();
            }
            self.clamp_queued_modal_selection(agent_id);
        }
        if let Some(err) = mapped_error {
            self.status_message = err;
        } else {
            self.status_message = match req_action {
                Some("edit") => "已更新排队消息",
                Some("remove") => "已移出队列",
                Some("steer") => "已转为当前回合引导",
                _ => "队列已更新",
            }
            .to_owned();
        }
    }

    pub(super) fn handle_queue_update_error(
        &mut self,
        _host_id: &str,
        error: &str,
        context: Option<&PendingRequest>,
    ) {
        let req_agent_id = match context.map(|ctx| &ctx.kind) {
            Some(RequestKind::AgentQueueUpdate { agent_id, .. }) => Some(agent_id.as_str()),
            _ => None,
        };
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            let matches_target = match (&modal.target, req_agent_id) {
                (QueuedMessagesTarget::Agent(id), Some(req_id)) => id == req_id,
                _ => false,
            };
            if matches_target {
                modal.pending_action = None;
                modal.error = Some(error.to_owned());
            }
        }
    }

    /// Close the modal if its captured target disappeared, was archived, or its
    /// Bot was removed (shared by Agent/Bot removal, archive and disconnect paths).
    pub fn reconcile_queued_messages_modal(&mut self) {
        let should_close = match &self.modal {
            Some(Modal::QueuedMessages(modal)) => match &modal.target {
                QueuedMessagesTarget::Agent(agent_id) => self
                    .agent_by_id(agent_id)
                    .is_none_or(|agent| agent.is_archived()),
                QueuedMessagesTarget::Bot(workspace_id) => self
                    .bot_tabs
                    .get(workspace_id)
                    .is_none_or(|bot| bot.bot.is_none()),
            },
            _ => false,
        };
        if should_close {
            self.modal = None;
        }
    }

    pub fn close_queued_messages_modal_if_host(&mut self, host_id: &str) {
        let target = match &self.modal {
            Some(Modal::QueuedMessages(modal)) => modal.target.clone(),
            _ => return,
        };
        let target_host = match &target {
            QueuedMessagesTarget::Agent(agent_id) => self
                .agent_by_id(agent_id)
                .map(|agent| effective_host_id(&agent.host_id).to_owned()),
            QueuedMessagesTarget::Bot(workspace_id) => self
                .bot_tabs
                .get(workspace_id)
                .map(|bot| effective_host_id(&bot.host_id).to_owned()),
        }
        .unwrap_or_else(|| LOCAL_HOST_ID.to_owned());
        if target_host == effective_host_id(host_id) {
            self.modal = None;
        }
    }

    pub fn clear_queued_state_for_host(&mut self, host_id: &str) {
        let host = effective_host_id(host_id).to_owned();
        self.local_queued_sends
            .retain(|send| effective_host_id(&send.host_id) != host);
        for agent in &mut self.agents {
            if effective_host_id(&agent.host_id) == host {
                agent.input_queue = None;
            }
        }
        self.close_queued_messages_modal_if_host(&host);
    }

    pub(crate) fn record_local_queued_send(
        &mut self,
        host_id: &str,
        agent_id: &str,
        message_id: &str,
        text: &str,
        image_count: usize,
        attachment_count: usize,
    ) {
        self.local_queued_sends.push(LocalQueuedSend {
            host_id: effective_host_id(host_id).to_owned(),
            agent_id: agent_id.to_owned(),
            message_id: message_id.to_owned(),
            text: text.to_owned(),
            created_at: Some(chrono::Utc::now().to_rfc3339()),
            image_count,
            attachment_count,
            accepted: false,
        });
    }

    pub(crate) fn accept_local_queued_send(&mut self, message_id: &str, placement: Option<&str>) {
        if placement.is_some_and(|placement| !placement.is_empty() && placement != "queued") {
            // The daemon placed it immediately (started/steering), not queued.
            self.remove_local_queued_send(message_id);
            return;
        }
        if let Some(local) = self
            .local_queued_sends
            .iter_mut()
            .find(|send| send.message_id == message_id)
        {
            local.accepted = true;
        }
    }

    pub(crate) fn remove_local_queued_send(&mut self, message_id: &str) {
        self.local_queued_sends
            .retain(|send| send.message_id != message_id);
    }

    pub(crate) fn prune_local_queued_sends(&mut self, daemon_authoritative: bool) {
        if self.local_queued_sends.is_empty() {
            return;
        }
        let mut kept = Vec::with_capacity(self.local_queued_sends.len());
        for send in std::mem::take(&mut self.local_queued_sends) {
            let Some(agent) = self.agent_by_id(&send.agent_id) else {
                continue;
            };
            if agent.is_archived() || matches!(agent.status.as_str(), "closed") {
                continue;
            }
            if let Some(queue) = &agent.input_queue {
                if queue.contains_message(&send.message_id) {
                    // The daemon snapshot owns this item now.
                    continue;
                }
                if daemon_authoritative && send.accepted {
                    continue;
                }
            }
            if send.accepted && !matches!(agent.status.as_str(), "running" | "initializing") {
                continue;
            }
            let seen_in_timeline = self.timelines.get(&send.agent_id).is_some_and(|timeline| {
                timeline.entries.iter().any(|entry| {
                    entry.item_type() == "user_message"
                        && (entry.item.get("clientMessageId").and_then(Value::as_str)
                            == Some(send.message_id.as_str())
                            || entry.item.get("messageId").and_then(Value::as_str)
                                == Some(send.message_id.as_str()))
                })
            });
            if seen_in_timeline {
                continue;
            }
            kept.push(send);
        }
        self.local_queued_sends = kept;
    }

    pub fn queued_messages_view(
        &self,
        target: &QueuedMessagesTarget,
    ) -> Option<QueuedMessagesView> {
        match target {
            QueuedMessagesTarget::Agent(agent_id) => {
                let agent = self.agent_by_id(agent_id)?;
                let host_id = effective_host_id(&agent.host_id).to_owned();
                let model = agent
                    .model
                    .as_deref()
                    .map(str::trim)
                    .filter(|model| !model.is_empty())
                    .unwrap_or("-");
                let detail = format!(
                    "{} · {} · {}",
                    if agent.provider.trim().is_empty() {
                        "-"
                    } else {
                        agent.provider.trim()
                    },
                    model,
                    if agent.status.trim().is_empty() {
                        "unknown"
                    } else {
                        agent.status.trim()
                    }
                );
                let mut items = Vec::new();
                if let Some(queue) = &agent.input_queue {
                    for (idx, item) in queue.next_turn.iter().enumerate() {
                        items.push(queued_item_from_input(
                            item,
                            QueuedMessageKind::NextTurn,
                            format!("下一轮 · 第 {}/{} 位", idx + 1, queue.next_turn.len()),
                        ));
                    }
                    for (idx, item) in queue.next_step.iter().enumerate() {
                        items.push(queued_item_from_input(
                            item,
                            QueuedMessageKind::NextStep,
                            format!(
                                "当前回合下一步 · 第 {}/{} 位",
                                idx + 1,
                                queue.next_step.len()
                            ),
                        ));
                    }
                }
                let daemon_ids: HashSet<&str> = agent
                    .input_queue
                    .as_ref()
                    .map(queue_message_ids)
                    .unwrap_or_default();
                let local_count = self
                    .local_queued_sends
                    .iter()
                    .filter(|send| {
                        send.agent_id == *agent_id && !daemon_ids.contains(send.message_id.as_str())
                    })
                    .count();
                let mut local_index = 0usize;
                for send in &self.local_queued_sends {
                    if send.agent_id != *agent_id || daemon_ids.contains(send.message_id.as_str()) {
                        continue;
                    }
                    local_index += 1;
                    let kind = if send.accepted {
                        QueuedMessageKind::LocalQueued
                    } else {
                        QueuedMessageKind::LocalPending
                    };
                    items.push(QueuedMessageItem {
                        kind,
                        message_id: send.message_id.clone(),
                        text: send.text.clone(),
                        created_at: send.created_at.clone(),
                        image_count: send.image_count,
                        attachment_count: send.attachment_count,
                        position_label: if send.accepted {
                            format!(
                                "下一轮 · 第 {}/{} 位（等待 Host 同步）",
                                local_index, local_count
                            )
                        } else {
                            format!("提交中 · 第 {}/{} 位", local_index, local_count)
                        },
                    });
                }
                let can_manage = self.supports_method_for_host(
                    &host_id,
                    crate::client::protocol::AGENT_QUEUE_UPDATE_METHOD,
                );
                Some(QueuedMessagesView {
                    target_kind: "Agent",
                    target_title: agent.display_title(),
                    target_id: agent.id.clone(),
                    host_id,
                    detail,
                    snapshot_supported: agent.input_queue.is_some(),
                    can_manage,
                    items,
                })
            }
            QueuedMessagesTarget::Bot(workspace_id) => {
                let modal = self.bot_tabs.get(workspace_id)?;
                let host_id = effective_host_id(&modal.host_id).to_owned();
                let execution = modal
                    .bot
                    .as_ref()
                    .map(|bot| &bot.execution)
                    .map(|execution| {
                        let model = execution
                            .model
                            .as_deref()
                            .filter(|model| !model.trim().is_empty())
                            .unwrap_or("-");
                        format!("{} · {}", execution.provider, model)
                    })
                    .unwrap_or_else(|| "未设置".to_owned());
                let conversation = modal
                    .conversation
                    .as_ref()
                    .map(|conversation| conversation.id.clone())
                    .unwrap_or_else(|| "未就绪".to_owned());
                let session = modal
                    .conversation
                    .as_ref()
                    .and_then(|conversation| conversation.session_agent_id.clone())
                    .unwrap_or_else(|| "-".to_owned());
                let detail =
                    format!("conversation ({conversation}) · session ({session}) · {execution}");

                let queued_turns: Vec<&crate::bot::BotTurn> = modal
                    .turns
                    .iter()
                    .filter(|turn| turn.status == "queued")
                    .collect();
                let queued_ids: HashSet<&str> = queued_turns
                    .iter()
                    .filter_map(|turn| {
                        let id = if turn.message_id.is_empty() {
                            turn.id.as_str()
                        } else {
                            turn.message_id.as_str()
                        };
                        (!id.is_empty()).then_some(id)
                    })
                    .collect();
                let mut items = Vec::new();
                for (idx, turn) in queued_turns.iter().enumerate() {
                    let id = if turn.message_id.is_empty() {
                        turn.id.clone()
                    } else {
                        turn.message_id.clone()
                    };
                    items.push(QueuedMessageItem {
                        kind: QueuedMessageKind::BotQueued,
                        message_id: id,
                        text: turn.text.clone(),
                        created_at: (!turn.created_at.trim().is_empty())
                            .then(|| turn.created_at.clone()),
                        image_count: 0,
                        attachment_count: 0,
                        position_label: format!(
                            "Bot 排队中 · 第 {}/{} 位",
                            idx + 1,
                            queued_turns.len()
                        ),
                    });
                }
                let pending_duplicate = modal
                    .message_id
                    .as_deref()
                    .is_some_and(|id| queued_ids.contains(id));
                if modal.pending
                    && modal.pending_send_queued
                    && !pending_duplicate
                    && let Some(text) = modal
                        .pending_send_text
                        .as_deref()
                        .filter(|text| !text.trim().is_empty())
                {
                    items.push(QueuedMessageItem {
                        kind: QueuedMessageKind::BotPending,
                        message_id: modal.message_id.clone().unwrap_or_default(),
                        text: text.to_owned(),
                        created_at: modal.pending_send_at.clone(),
                        image_count: 0,
                        attachment_count: 0,
                        position_label: format!(
                            "Bot 提交中 · 第 {}/{} 位",
                            items.len() + 1,
                            items.len() + 1
                        ),
                    });
                }
                Some(QueuedMessagesView {
                    target_kind: "Bot",
                    target_title: if modal.workspace_title.trim().is_empty() {
                        workspace_id.clone()
                    } else {
                        modal.workspace_title.clone()
                    },
                    target_id: workspace_id.clone(),
                    host_id,
                    detail,
                    snapshot_supported: true,
                    can_manage: false,
                    items,
                })
            }
        }
    }
}

fn queue_message_ids(queue: &AgentInputQueue) -> HashSet<&str> {
    queue
        .next_turn
        .iter()
        .chain(queue.next_step.iter())
        .map(|item| item.message_id.as_str())
        .collect()
}

fn queued_item_from_input(
    item: &crate::client::protocol::AgentQueuedInput,
    kind: QueuedMessageKind,
    position_label: String,
) -> QueuedMessageItem {
    QueuedMessageItem {
        kind,
        message_id: item.message_id.clone(),
        text: item.text.clone(),
        created_at: item.created_at.clone(),
        image_count: item.image_count,
        attachment_count: item.attachment_count,
        position_label,
    }
}
