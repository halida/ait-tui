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
}

impl QueuedMessagesModal {
    pub fn new(target: QueuedMessagesTarget) -> Self {
        Self {
            target,
            scroll: 0,
            viewport_rows: 0,
            max_scroll: 0,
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
        }
    }

    pub fn queued_messages_scroll_home(&mut self) {
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            modal.scroll = 0;
        }
    }

    pub fn queued_messages_scroll_end(&mut self) {
        if let Some(Modal::QueuedMessages(modal)) = &mut self.modal {
            modal.scroll = modal.max_scroll;
        }
    }

    pub fn queued_messages_page(&self) -> isize {
        let rows = match &self.modal {
            Some(Modal::QueuedMessages(modal)) if modal.viewport_rows > 0 => modal.viewport_rows,
            _ => PAGE_SCROLL_LINES,
        };
        rows.clamp(1, PAGE_SCROLL_LINES) as isize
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
                Some(QueuedMessagesView {
                    target_kind: "Agent",
                    target_title: agent.display_title(),
                    target_id: agent.id.clone(),
                    host_id,
                    detail,
                    snapshot_supported: agent.input_queue.is_some(),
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
