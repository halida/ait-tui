use std::collections::HashSet;

use serde_json::{Value, json};

use crate::side_questions::{
    SIDE_QUESTION_ASK_METHOD, SIDE_QUESTION_CANCEL_METHOD, SIDE_QUESTION_HISTORY_METHOD,
    SideAskReceipt, SideQuestionsState, SideTopic, format_reason_zh, format_topic_markdown,
};
use crate::ui::composer::Composer;

use super::{Action, AppState, Modal, PendingRequest, RequestKind, effective_host_id};

#[derive(Debug, Clone)]
pub struct SideQuestionCompose {
    /// `None` starts a new topic; `Some(id)` asks a follow-up inside that topic.
    pub record_id: Option<String>,
    pub composer: Composer,
}

#[derive(Debug, Clone, Default)]
pub struct SideQuestionsModal {
    pub host_id: String,
    pub agent_id: String,
    pub loading: bool,
    pub submitting: bool,
    pub cancelling: bool,
    pub selected_idx: usize,
    pub list_scroll: usize,
    pub list_viewport_rows: usize,
    pub detail_scroll: usize,
    pub detail_viewport_rows: usize,
    pub detail_max_scroll: usize,
    pub focus_detail: bool,
    pub compose: Option<SideQuestionCompose>,
    pub history: Option<SideQuestionsState>,
    pub error: Option<String>,
    pub follow_selection: bool,
    pub pending_reveal: Option<String>,
}

impl SideQuestionsModal {
    pub fn new(host_id: String, agent_id: String) -> Self {
        Self {
            host_id,
            agent_id,
            loading: false,
            submitting: false,
            cancelling: false,
            selected_idx: 0,
            list_scroll: 0,
            list_viewport_rows: 0,
            detail_scroll: 0,
            detail_viewport_rows: 0,
            detail_max_scroll: 0,
            focus_detail: false,
            compose: None,
            history: None,
            error: None,
            follow_selection: false,
            pending_reveal: None,
        }
    }
}

impl AppState {
    pub fn host_supports_side_questions(&self, host_id: &str) -> bool {
        self.supports_method_for_host(host_id, SIDE_QUESTION_ASK_METHOD)
            && self.supports_method_for_host(host_id, SIDE_QUESTION_HISTORY_METHOD)
    }

    pub fn side_questions_supported_for_current_agent(&self) -> bool {
        if self.is_file_tab_active() || self.is_bot_tab_active() {
            return false;
        }
        let Some(agent) = self.current_agent() else {
            return false;
        };
        if super::is_pending_agent_tab_id(&agent.id) {
            return false;
        }
        self.host_supports_side_questions(effective_host_id(&agent.host_id))
    }

    pub(crate) fn provider_declares_btw_command(&self, cache_key: &str) -> bool {
        self.composer_autocomplete
            .commands_cache
            .get(cache_key)
            .is_some_and(|cached| {
                cached
                    .commands
                    .iter()
                    .any(|cmd| cmd.name.eq_ignore_ascii_case("btw"))
            })
    }

    /// Merges realtime `agent.side_questions` (from `agent.update`) with the
    /// fetched `modal.history` so full history stays visible while active runs
    /// stream live updates.
    pub fn effective_side_questions(
        &self,
        modal: &SideQuestionsModal,
    ) -> Option<SideQuestionsState> {
        let live = self
            .agent_by_id(&modal.agent_id)
            .and_then(|agent| agent.side_questions.clone());
        match (live, modal.history.clone()) {
            (Some(mut live_state), Some(hist)) => {
                let mut seen: HashSet<String> =
                    live_state.records.iter().map(|t| t.id.clone()).collect();
                for topic in hist.records {
                    if seen.insert(topic.id.clone()) {
                        live_state.records.push(topic);
                    }
                }
                if live_state.reveal.is_none() {
                    live_state.reveal = hist.reveal;
                }
                if live_state.unavailable_reason.is_none() {
                    live_state.unavailable_reason = hist.unavailable_reason;
                }
                if live_state.error.is_none() {
                    live_state.error = hist.error;
                }
                Some(live_state)
            }
            (Some(live_state), None) => Some(live_state),
            (None, Some(hist)) => Some(hist),
            (None, None) => None,
        }
    }

    pub fn open_side_questions_modal(&mut self) -> Vec<Action> {
        let Some(agent) = self.current_agent() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if self.is_bot_tab_active() || self.is_file_tab_active() {
            self.status_message = "当前 Tab 不支持侧边追问".to_owned();
            return Vec::new();
        }
        if super::is_pending_agent_tab_id(&agent.id) {
            self.status_message = "Agent 正在启动中，请等待创建完成…".to_owned();
            return Vec::new();
        }
        let host_id = effective_host_id(&agent.host_id).to_owned();
        if !self.host_supports_side_questions(&host_id) {
            self.status_message = "当前 Host 不支持侧边追问".to_owned();
            return Vec::new();
        }
        let agent_id = agent.id.clone();
        let mut modal = SideQuestionsModal::new(host_id.clone(), agent_id.clone());
        modal.loading = true;
        self.modal = Some(Modal::SideQuestions(Box::new(modal)));
        vec![self.request_side_questions_history(&host_id, &agent_id)]
    }

    pub fn open_side_questions_with_question(&mut self, question: String) -> Vec<Action> {
        let Some(agent) = self.current_agent() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        let host_id = effective_host_id(&agent.host_id).to_owned();
        if !self.host_supports_side_questions(&host_id) {
            self.status_message = "当前 Host 不支持侧边追问".to_owned();
            return Vec::new();
        }
        let agent_id = agent.id.clone();
        let mut modal = SideQuestionsModal::new(host_id.clone(), agent_id.clone());
        modal.submitting = true;
        self.status_message = "正在提交侧边追问…".to_owned();
        self.modal = Some(Modal::SideQuestions(Box::new(modal)));
        vec![self.request_side_question_ask(&host_id, &agent_id, question, None)]
    }

    pub fn refresh_side_questions(&mut self) -> Vec<Action> {
        let (host_id, agent_id) = match &mut self.modal {
            Some(Modal::SideQuestions(modal)) => {
                modal.loading = true;
                modal.error = None;
                (modal.host_id.clone(), modal.agent_id.clone())
            }
            _ => return Vec::new(),
        };
        vec![self.request_side_questions_history(&host_id, &agent_id)]
    }

    pub fn start_new_side_question(&mut self) {
        if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
            modal.compose = Some(SideQuestionCompose {
                record_id: None,
                composer: Composer::default(),
            });
            modal.error = None;
        }
    }

    pub fn start_followup_side_question(&mut self) {
        let selected = self.selected_side_topic();
        let Some(topic) = selected else {
            if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
                modal.error = Some("当前没有可继续追问的主题".to_owned());
            }
            return;
        };
        if !topic.can_follow_up() {
            if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
                modal.error = Some("该追问主题尚未完成，暂不能继续追问".to_owned());
            }
            return;
        }
        let record_id = topic.id.clone();
        if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
            modal.compose = Some(SideQuestionCompose {
                record_id: Some(record_id),
                composer: Composer::default(),
            });
            modal.error = None;
        }
    }

    pub fn cancel_side_question_compose(&mut self) {
        if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
            modal.compose = None;
            modal.error = None;
        }
    }

    pub fn submit_side_question_compose(&mut self) -> Vec<Action> {
        let (host_id, agent_id, record_id, question) = match &self.modal {
            Some(Modal::SideQuestions(modal)) => {
                if modal.submitting {
                    return Vec::new();
                }
                let Some(compose) = &modal.compose else {
                    return Vec::new();
                };
                let text = compose.composer.text().trim().to_owned();
                if text.is_empty() {
                    if let Some(Modal::SideQuestions(m)) = &mut self.modal {
                        m.error = Some("追问内容不能为空".to_owned());
                    }
                    return Vec::new();
                }
                (
                    modal.host_id.clone(),
                    modal.agent_id.clone(),
                    compose.record_id.clone(),
                    text,
                )
            }
            _ => return Vec::new(),
        };
        if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
            modal.compose = None;
            modal.submitting = true;
            modal.error = None;
        }
        self.status_message = "正在提交侧边追问…".to_owned();
        vec![self.request_side_question_ask(&host_id, &agent_id, question, record_id)]
    }

    pub fn cancel_running_side_question(&mut self) -> Vec<Action> {
        let (host_id, agent_id, record_id) = match &self.modal {
            Some(Modal::SideQuestions(modal)) => {
                if modal.cancelling {
                    return Vec::new();
                }
                let effective = self.effective_side_questions(modal);
                let running_id = effective
                    .as_ref()
                    .and_then(|s| s.active_running_id())
                    .map(str::to_owned);
                (modal.host_id.clone(), modal.agent_id.clone(), running_id)
            }
            _ => return Vec::new(),
        };
        let Some(record_id) = record_id else {
            if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
                modal.error = Some("当前没有运行中的侧边追问".to_owned());
            }
            return Vec::new();
        };
        if !self.supports_method_for_host(&host_id, SIDE_QUESTION_CANCEL_METHOD) {
            if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
                modal.error = Some("当前 Host 不支持取消侧边追问".to_owned());
            }
            return Vec::new();
        }
        if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
            modal.cancelling = true;
            modal.error = None;
        }
        vec![self.issue_host_rpc(
            &host_id,
            SIDE_QUESTION_CANCEL_METHOD,
            json!({ "agentId": agent_id, "recordId": record_id }),
            RequestKind::SideQuestionCancel {
                host_id: effective_host_id(&host_id).to_owned(),
                agent_id,
            },
        )]
    }

    pub fn copy_selected_side_question(&mut self) -> Vec<Action> {
        let Some(topic) = self.selected_side_topic() else {
            if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
                modal.error = Some("当前没有可复制的追问主题".to_owned());
            }
            return Vec::new();
        };
        let text = format_topic_markdown(&topic);
        self.status_message = "已复制侧边追问内容".to_owned();
        vec![Action::CopyText { text }]
    }

    pub fn toggle_side_questions_focus(&mut self) {
        if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
            modal.focus_detail = !modal.focus_detail;
        }
    }

    pub fn select_side_topic_delta(&mut self, delta: isize) {
        let count = match &self.modal {
            Some(Modal::SideQuestions(modal)) => self
                .effective_side_questions(modal)
                .map(|s| s.records.len())
                .unwrap_or(0),
            _ => return,
        };
        if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
            modal.error = None;
            if count == 0 {
                modal.selected_idx = 0;
            } else {
                let current = modal.selected_idx.min(count - 1) as isize;
                let next = (current + delta).rem_euclid(count as isize) as usize;
                if next != modal.selected_idx {
                    modal.detail_scroll = 0;
                }
                modal.selected_idx = next;
                modal.follow_selection = true;
            }
        }
    }

    pub fn scroll_side_questions_detail(&mut self, delta: isize) {
        if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
            let max = modal.detail_max_scroll as isize;
            modal.detail_scroll =
                (modal.detail_scroll as isize + delta).clamp(0, max.max(0)) as usize;
        }
    }

    pub fn side_questions_scroll_home(&mut self) {
        let is_detail = matches!(
            &self.modal,
            Some(Modal::SideQuestions(m)) if m.focus_detail
        );
        if is_detail {
            if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
                modal.detail_scroll = 0;
            }
        } else if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
            modal.selected_idx = 0;
            modal.list_scroll = 0;
            modal.detail_scroll = 0;
            modal.follow_selection = false;
        }
    }

    pub fn side_questions_scroll_end(&mut self) {
        let (is_detail, count) = match &self.modal {
            Some(Modal::SideQuestions(modal)) => {
                let count = self
                    .effective_side_questions(modal)
                    .map(|s| s.records.len())
                    .unwrap_or(0);
                (modal.focus_detail, count)
            }
            _ => return,
        };
        if is_detail {
            if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
                modal.detail_scroll = modal.detail_max_scroll;
            }
        } else if let Some(Modal::SideQuestions(modal)) = &mut self.modal {
            modal.selected_idx = count.saturating_sub(1);
            modal.detail_scroll = 0;
            modal.follow_selection = true;
        }
    }

    pub fn side_questions_detail_page(&self) -> isize {
        match &self.modal {
            Some(Modal::SideQuestions(modal)) if modal.detail_viewport_rows > 0 => {
                modal.detail_viewport_rows.clamp(1, super::PAGE_SCROLL_LINES) as isize
            }
            _ => super::PAGE_SCROLL_LINES as isize,
        }
    }

    pub fn selected_side_topic(&self) -> Option<SideTopic> {
        let Some(Modal::SideQuestions(modal)) = &self.modal else {
            return None;
        };
        let state = self.effective_side_questions(modal)?;
        if state.records.is_empty() {
            return None;
        }
        let idx = modal.selected_idx.min(state.records.len() - 1);
        state.records.get(idx).cloned()
    }

    fn request_side_questions_history(&mut self, host_id: &str, agent_id: &str) -> Action {
        self.issue_host_rpc(
            host_id,
            SIDE_QUESTION_HISTORY_METHOD,
            json!({ "agentId": agent_id }),
            RequestKind::SideQuestionHistory {
                host_id: effective_host_id(host_id).to_owned(),
                agent_id: agent_id.to_owned(),
            },
        )
    }

    fn request_side_question_ask(
        &mut self,
        host_id: &str,
        agent_id: &str,
        question: String,
        record_id: Option<String>,
    ) -> Action {
        let mut params = json!({
            "agentId": agent_id,
            "requestId": uuid::Uuid::new_v4().to_string(),
            "question": question,
        });
        if let Some(record_id) = record_id {
            params["recordId"] = Value::String(record_id);
        }
        self.issue_host_rpc(
            host_id,
            SIDE_QUESTION_ASK_METHOD,
            params,
            RequestKind::SideQuestionAsk {
                host_id: effective_host_id(host_id).to_owned(),
                agent_id: agent_id.to_owned(),
            },
        )
    }

    fn matches_side_questions_modal(
        modal: &SideQuestionsModal,
        host_id: &str,
        agent_id: &str,
    ) -> bool {
        effective_host_id(&modal.host_id) == effective_host_id(host_id)
            && modal.agent_id == agent_id
    }

    fn reveal_side_topic_if_present(&mut self, target_id: &str) {
        let idx = match &self.modal {
            Some(Modal::SideQuestions(modal)) => self
                .effective_side_questions(modal)
                .and_then(|s| s.records.iter().position(|t| t.id == target_id)),
            _ => None,
        };
        if let Some(idx) = idx
            && let Some(Modal::SideQuestions(modal)) = &mut self.modal
        {
            if modal.selected_idx != idx {
                modal.detail_scroll = 0;
            }
            modal.selected_idx = idx;
            modal.follow_selection = true;
            modal.pending_reveal = None;
        }
    }

    pub(super) fn sync_side_questions_modal_from_agent(&mut self, agent_id: &str) {
        let reveal = match &self.modal {
            Some(Modal::SideQuestions(modal)) if modal.agent_id == agent_id => {
                let live_reveal = self
                    .agent_by_id(agent_id)
                    .and_then(|a| a.side_questions.as_ref())
                    .and_then(|sq| sq.reveal.clone());
                modal.pending_reveal.clone().or(live_reveal)
            }
            _ => return,
        };
        if let Some(target_id) = reveal {
            self.reveal_side_topic_if_present(&target_id);
        }
    }

    pub(super) fn handle_side_question_ask_result(
        &mut self,
        host_id: &str,
        result: &Value,
        context: Option<&PendingRequest>,
    ) -> Vec<Action> {
        let req_agent_id = context.and_then(|ctx| match &ctx.kind {
            RequestKind::SideQuestionAsk { agent_id, .. } => Some(agent_id.as_str()),
            _ => None,
        });
        let receipt = SideAskReceipt::from_value(result);
        let Some(Modal::SideQuestions(modal)) = &mut self.modal else {
            return Vec::new();
        };
        if let Some(agent_id) = req_agent_id
            && !Self::matches_side_questions_modal(modal, host_id, agent_id)
        {
            return Vec::new();
        }
        modal.submitting = false;
        let target_host = modal.host_id.clone();
        let target_agent = modal.agent_id.clone();
        match receipt {
            SideAskReceipt::Accepted { record_id, .. } => {
                modal.error = None;
                modal.loading = true;
                if let Some(id) = record_id {
                    modal.pending_reveal = Some(id.clone());
                    self.reveal_side_topic_if_present(&id);
                }
                self.status_message = "侧边追问已提交".to_owned();
                vec![self.request_side_questions_history(&target_host, &target_agent)]
            }
            SideAskReceipt::Rejected { reason } => {
                let msg = format_reason_zh(reason.as_deref().unwrap_or_default());
                modal.error = Some(msg.clone());
                self.status_message = msg;
                Vec::new()
            }
            SideAskReceipt::Uncertain { reason } => {
                let suffix = reason
                    .as_deref()
                    .map(|r| format!("（{r}）"))
                    .unwrap_or_default();
                let msg = format!("提交状态未知{suffix}，请勿重复提交，正在核对历史…");
                modal.error = Some(msg.clone());
                modal.loading = true;
                self.status_message = msg;
                vec![self.request_side_questions_history(&target_host, &target_agent)]
            }
        }
    }

    pub(super) fn handle_side_question_cancel_result(
        &mut self,
        host_id: &str,
        result: &Value,
        context: Option<&PendingRequest>,
    ) -> Vec<Action> {
        let req_agent_id = context.and_then(|ctx| match &ctx.kind {
            RequestKind::SideQuestionCancel { agent_id, .. } => Some(agent_id.as_str()),
            _ => None,
        });
        let cancelled = result
            .get("payload")
            .unwrap_or(result)
            .get("cancelled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let Some(Modal::SideQuestions(modal)) = &mut self.modal else {
            return Vec::new();
        };
        if let Some(agent_id) = req_agent_id
            && !Self::matches_side_questions_modal(modal, host_id, agent_id)
        {
            return Vec::new();
        }
        modal.cancelling = false;
        let target_host = modal.host_id.clone();
        let target_agent = modal.agent_id.clone();
        if cancelled {
            modal.error = None;
            modal.loading = true;
            self.status_message = "已取消侧边追问".to_owned();
            vec![self.request_side_questions_history(&target_host, &target_agent)]
        } else {
            modal.error = Some("当前没有可取消的运行中追问".to_owned());
            Vec::new()
        }
    }

    pub(super) fn handle_side_question_history_result(
        &mut self,
        host_id: &str,
        result: &Value,
        context: Option<&PendingRequest>,
    ) {
        let req_agent_id = context.and_then(|ctx| match &ctx.kind {
            RequestKind::SideQuestionHistory { agent_id, .. } => Some(agent_id.as_str()),
            _ => None,
        });
        let parsed = SideQuestionsState::from_value(result);
        let reveal_target = {
            let Some(Modal::SideQuestions(modal)) = &mut self.modal else {
                return;
            };
            if let Some(agent_id) = req_agent_id
                && !Self::matches_side_questions_modal(modal, host_id, agent_id)
            {
                return;
            }
            modal.loading = false;
            if let Some(state) = parsed {
                let reveal = modal.pending_reveal.clone().or_else(|| state.reveal.clone());
                modal.history = Some(state);
                reveal
            } else {
                modal.error = Some("侧边追问历史解析失败".to_owned());
                None
            }
        };
        if let Some(target_id) = reveal_target {
            self.reveal_side_topic_if_present(&target_id);
        }
    }

    pub(super) fn handle_side_question_error(
        &mut self,
        host_id: &str,
        error: &str,
        context: Option<&PendingRequest>,
    ) {
        let Some(Modal::SideQuestions(modal)) = &mut self.modal else {
            return;
        };
        let req_agent_id = context.and_then(|ctx| match &ctx.kind {
            RequestKind::SideQuestionAsk { agent_id, .. }
            | RequestKind::SideQuestionCancel { agent_id, .. }
            | RequestKind::SideQuestionHistory { agent_id, .. } => Some(agent_id.as_str()),
            _ => None,
        });
        if let Some(agent_id) = req_agent_id
            && !Self::matches_side_questions_modal(modal, host_id, agent_id)
        {
            return;
        }
        match context.map(|ctx| &ctx.kind) {
            Some(RequestKind::SideQuestionAsk { .. }) => modal.submitting = false,
            Some(RequestKind::SideQuestionCancel { .. }) => modal.cancelling = false,
            Some(RequestKind::SideQuestionHistory { .. }) => modal.loading = false,
            _ => {
                modal.submitting = false;
                modal.cancelling = false;
                modal.loading = false;
            }
        }
        modal.error = Some(error.to_owned());
    }
}
