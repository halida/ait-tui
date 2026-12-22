use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::question::{QuestionForm, QuestionItem};
use crate::ui::composer::Composer;

use super::{Action, AppState, Modal, PermissionResolve, RequestKind, effective_host_id};

pub const QUESTION_SUBMIT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionFocus {
    Options,
    TextInput,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionDraft {
    pub selections: Vec<BTreeSet<usize>>,
    pub other_texts: Vec<String>,
    pub active_idx: usize,
    /// Preserve an unconfirmed submission across close/reopen so it cannot be
    /// accidentally judged twice as a fresh form.
    pub submitting: bool,
    pub uncertain: bool,
}

#[derive(Debug, Clone)]
pub struct QuestionModal {
    pub host_id: String,
    pub agent_id: String,
    pub target_agent_id: String,
    pub requesting_agent_id: Option<String>,
    pub request_id: String,
    pub original_input: Value,
    pub form: QuestionForm,
    pub active_idx: usize,
    pub option_cursor: usize,
    pub selections: Vec<BTreeSet<usize>>,
    pub other_inputs: Vec<Composer>,
    pub focus: QuestionFocus,
    pub scroll: usize,
    pub submitting: bool,
    pub submitted_at: Option<Instant>,
    pub uncertain: bool,
    pub error: Option<String>,
}

impl QuestionModal {
    pub fn active_question(&self) -> Option<&QuestionItem> {
        self.form.questions.get(self.active_idx)
    }

    pub fn active_composer_mut(&mut self) -> Option<&mut Composer> {
        self.other_inputs.get_mut(self.active_idx)
    }

    pub fn is_last_question(&self) -> bool {
        self.active_idx + 1 >= self.form.questions.len()
    }

    pub fn is_question_answered(&self, idx: usize) -> bool {
        let Some(q) = self.form.questions.get(idx) else {
            return false;
        };
        let other = self.other_inputs.get(idx).map(Composer::text).unwrap_or("");
        q.is_answered(self.selections.get(idx), other)
    }

    pub fn active_question_answered(&self) -> bool {
        self.is_question_answered(self.active_idx)
    }

    pub fn all_answered(&self) -> bool {
        let other_texts: Vec<&str> = self.other_inputs.iter().map(Composer::text).collect();
        self.form.all_answered(&self.selections, &other_texts)
    }

    pub fn option_row_count(&self) -> usize {
        let Some(q) = self.active_question() else {
            return 0;
        };
        if q.options.is_empty() {
            0
        } else if q.shows_text_input() {
            q.options.len() + 1
        } else {
            q.options.len()
        }
    }

    pub fn is_cursor_on_other(&self) -> bool {
        let Some(q) = self.active_question() else {
            return false;
        };
        !q.options.is_empty() && q.shows_text_input() && self.option_cursor == q.options.len()
    }

    pub fn set_active_question(&mut self, idx: usize) {
        if self.form.questions.is_empty() {
            return;
        }
        self.active_idx = idx.min(self.form.questions.len() - 1);
        self.option_cursor = 0;
        self.scroll = 0;
        self.focus = if self.active_question().is_some_and(|q| q.options.is_empty()) {
            QuestionFocus::TextInput
        } else {
            QuestionFocus::Options
        };
    }

    pub fn move_option_cursor(&mut self, delta: isize) {
        let count = self.option_row_count();
        if count == 0 {
            return;
        }
        let next = (self.option_cursor as isize + delta).rem_euclid(count as isize) as usize;
        self.option_cursor = next;
    }

    /// Toggle option `opt_idx` for question `q_idx`.
    /// Enforces mutual exclusion with Other text unless `keeps_other_with_selection()`
    /// is true, and auto-advances to the next question on single-select.
    pub fn toggle_option(&mut self, q_idx: usize, opt_idx: usize) {
        let Some(q) = self.form.questions.get(q_idx) else {
            return;
        };
        if opt_idx >= q.options.len() {
            return;
        }
        let multi_select = q.multi_select;
        let keeps_other = q.keeps_other_with_selection();

        if let Some(selected) = self.selections.get_mut(q_idx) {
            if multi_select {
                if !selected.remove(&opt_idx) {
                    selected.insert(opt_idx);
                }
            } else if selected.contains(&opt_idx) {
                selected.clear();
            } else {
                selected.clear();
                selected.insert(opt_idx);
            }
        }

        if !keeps_other
            && let Some(composer) = self.other_inputs.get_mut(q_idx)
            && !composer.is_empty()
        {
            composer.take();
        }

        let has_selection = self
            .selections
            .get(q_idx)
            .is_some_and(|selected| !selected.is_empty());
        if !multi_select
            && has_selection
            && q_idx == self.active_idx
            && q_idx + 1 < self.form.questions.len()
        {
            self.set_active_question(q_idx + 1);
        }
    }

    /// Call after modifying `other_inputs[q_idx]`. Clears option selections
    /// when non-empty text is entered unless `keeps_other_with_selection()` is true.
    pub fn on_other_text_changed(&mut self, q_idx: usize) {
        let Some(q) = self.form.questions.get(q_idx) else {
            return;
        };
        let has_text = self
            .other_inputs
            .get(q_idx)
            .is_some_and(|composer| !composer.is_empty());
        if has_text
            && !q.keeps_other_with_selection()
            && let Some(selected) = self.selections.get_mut(q_idx)
            && !selected.is_empty()
        {
            selected.clear();
        }
    }

    pub fn dismiss_label(&self) -> &str {
        self.form.resolve_dismiss_label("Dismiss")
    }

    pub fn can_edit(&self) -> bool {
        !self.submitting
    }

    pub fn can_submit(&self) -> bool {
        self.all_answered() && (!self.submitting || self.uncertain)
    }

    pub fn can_dismiss(&self) -> bool {
        !self.submitting
    }
}

impl AppState {
    pub fn open_question_modal(&mut self) {
        let Some((agent, permission)) = self.current_permission() else {
            self.status_message = "No pending permission on current agent".to_owned();
            return;
        };
        let Some(form) = permission.question_form().cloned() else {
            self.status_message = "Current permission is not a question form".to_owned();
            return;
        };
        let agent_id = agent.id.clone();
        let host_id = effective_host_id(&agent.host_id).to_owned();
        let target_agent_id = permission.action_agent_id(&agent.id).to_owned();
        let requesting_agent_id = permission.requesting_agent_id.clone();
        let request_id = permission.id.clone();
        let original_input = permission.input().clone();

        let q_len = form.questions.len();
        let mut selections = vec![BTreeSet::new(); q_len];
        let mut other_inputs = vec![Composer::default(); q_len];
        let mut active_idx = 0usize;

        let mut preserved_submitting = false;
        let mut preserved_uncertain = false;
        if let Some(draft) = self
            .question_drafts
            .get(&(agent_id.clone(), request_id.clone()))
        {
            for (i, sel) in draft.selections.iter().enumerate().take(q_len) {
                let max_opts = form.questions[i].options.len();
                selections[i] = sel.iter().copied().filter(|&idx| idx < max_opts).collect();
            }
            for (i, text) in draft.other_texts.iter().enumerate().take(q_len) {
                if !text.is_empty() {
                    other_inputs[i].set_text(text.clone());
                }
            }
            active_idx = draft.active_idx.min(q_len.saturating_sub(1));
            preserved_submitting = draft.submitting;
            preserved_uncertain = draft.uncertain;
        }

        let focus = if form.questions[active_idx].options.is_empty() {
            QuestionFocus::TextInput
        } else {
            QuestionFocus::Options
        };

        self.modal = Some(Modal::Question(Box::new(QuestionModal {
            host_id,
            agent_id,
            target_agent_id,
            requesting_agent_id,
            request_id,
            original_input,
            form,
            active_idx,
            option_cursor: 0,
            selections,
            other_inputs,
            focus,
            scroll: 0,
            submitting: preserved_submitting,
            submitted_at: preserved_submitting.then(Instant::now),
            uncertain: preserved_uncertain,
            error: None,
        })));
    }

    pub fn close_question_modal_saving_draft(&mut self) {
        if let Some(Modal::Question(modal)) = self.modal.take() {
            let draft = QuestionDraft {
                selections: modal.selections,
                other_texts: modal
                    .other_inputs
                    .iter()
                    .map(|composer| composer.text().to_owned())
                    .collect(),
                active_idx: modal.active_idx,
                submitting: modal.submitting,
                uncertain: modal.uncertain,
            };
            self.question_drafts
                .insert((modal.agent_id, modal.request_id), draft);
        }
    }

    pub fn submit_question_modal(&mut self) -> Vec<Action> {
        let Some(Modal::Question(modal)) = &mut self.modal else {
            return Vec::new();
        };
        if !modal.can_submit() {
            return Vec::new();
        }
        let other_texts: Vec<&str> = modal.other_inputs.iter().map(Composer::text).collect();
        let answers = modal.form.build_answers(&modal.selections, &other_texts);
        let updated_input = QuestionForm::build_updated_input(&modal.original_input, answers);

        modal.submitting = true;
        modal.submitted_at = Some(Instant::now());
        modal.uncertain = false;
        modal.error = None;

        let agent_id = modal.target_agent_id.clone();
        let host_id = modal.host_id.clone();
        let request_id = modal.request_id.clone();
        let requesting_agent_id = modal.requesting_agent_id.clone();
        self.status_message = "Submitting answer…".to_owned();

        vec![self.resolve_permission_action(PermissionResolve {
            agent_id,
            host_id,
            request_id,
            behavior: "allow".to_owned(),
            selected_action_id: None,
            requesting_agent_id,
            updated_input: Some(updated_input),
            message: None,
        })]
    }

    pub fn dismiss_question_modal(&mut self) -> Vec<Action> {
        let Some(Modal::Question(modal)) = &mut self.modal else {
            return Vec::new();
        };
        if !modal.can_dismiss() || modal.uncertain {
            return Vec::new();
        }
        modal.submitting = true;
        modal.submitted_at = Some(Instant::now());
        modal.uncertain = false;
        modal.error = None;

        let agent_id = modal.target_agent_id.clone();
        let host_id = modal.host_id.clone();
        let request_id = modal.request_id.clone();
        let requesting_agent_id = modal.requesting_agent_id.clone();

        if modal.form.should_submit_empty_on_dismiss() {
            let empty_answers = modal.form.build_empty_answers();
            let updated_input =
                QuestionForm::build_updated_input(&modal.original_input, empty_answers);
            self.status_message = "Skipping question…".to_owned();
            vec![self.resolve_permission_action(PermissionResolve {
                agent_id,
                host_id,
                request_id,
                behavior: "allow".to_owned(),
                selected_action_id: None,
                requesting_agent_id,
                updated_input: Some(updated_input),
                message: None,
            })]
        } else {
            self.status_message = "Dismissing question…".to_owned();
            vec![self.resolve_permission_action(PermissionResolve {
                agent_id,
                host_id,
                request_id,
                behavior: "deny".to_owned(),
                selected_action_id: None,
                requesting_agent_id,
                updated_input: None,
                message: Some("Dismissed by user".to_owned()),
            })]
        }
    }

    pub fn refresh_question_modal(&mut self) -> Vec<Action> {
        let Some(Modal::Question(modal)) = &mut self.modal else {
            return Vec::new();
        };
        let host_id = modal.host_id.clone();
        self.status_message = "Refreshing question status…".to_owned();
        vec![self.issue_host_rpc(
            &host_id,
            "agent.list.request",
            json!({}),
            RequestKind::Generic,
        )]
    }

    /// Close the Question modal and drop its saved draft if the underlying
    /// pending permission is no longer present on the agent.
    pub fn reconcile_question_modal(&mut self) {
        let Some(Modal::Question(modal)) = &self.modal else {
            return;
        };
        let still_pending = self
            .agents
            .iter()
            .find(|agent| agent.id == modal.agent_id)
            .is_some_and(|agent| {
                agent
                    .pending_permissions
                    .iter()
                    .any(|perm| perm.id == modal.request_id)
            });
        if !still_pending {
            let key = (modal.agent_id.clone(), modal.request_id.clone());
            self.question_drafts.remove(&key);
            self.modal = None;
        }
    }

    /// Poll submission timeout; returns true when the modal switched to the
    /// uncertain/error state.
    pub fn poll_question_timeout(&mut self) -> bool {
        let Some(Modal::Question(modal)) = &mut self.modal else {
            return false;
        };
        if modal.submitting
            && !modal.uncertain
            && modal
                .submitted_at
                .is_some_and(|at| at.elapsed() >= QUESTION_SUBMIT_TIMEOUT)
        {
            modal.uncertain = true;
            modal.error = Some(
                "Timed out waiting for response (5s). Press r to refresh, Enter to retry, or Esc to close."
                    .to_owned(),
            );
            true
        } else {
            false
        }
    }

    pub(super) fn handle_question_rpc_error(&mut self, error: String) {
        if let Some(Modal::Question(modal)) = &mut self.modal
            && modal.submitting
        {
            modal.submitting = false;
            modal.submitted_at = None;
            modal.uncertain = false;
            modal.error = Some(error);
        }
    }

    pub(super) fn handle_question_host_disconnected(&mut self, host_id: &str, reason: &str) {
        if let Some(Modal::Question(modal)) = &mut self.modal
            && modal.submitting
            && effective_host_id(&modal.host_id) == host_id
        {
            modal.submitting = false;
            modal.submitted_at = None;
            modal.uncertain = false;
            modal.error = Some(format!("Disconnected: {reason}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::state::RpcRequest;
    use super::*;
    use crate::client::protocol::{AgentSnapshot, PendingPermission};
    use crate::client::{ClientEvent, LOCAL_HOST_ID};

    fn make_question_permission(id: &str, input: Value) -> PendingPermission {
        PendingPermission::from_value(&json!({
            "id": id,
            "provider": "claude",
            "name": "AskUserQuestion",
            "kind": "question",
            "title": "Question",
            "input": input,
        }))
        .expect("permission")
    }

    fn state_with_permissions(perms: Vec<PendingPermission>) -> AppState {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        let agent = AgentSnapshot {
            id: "a1".to_owned(),
            provider: "claude".to_owned(),
            cwd: "/tmp/repo".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "running".to_owned(),
            title: Some("worker".to_owned()),
            pending_permissions: perms,
            requires_attention: true,
            attention_reason: Some("permission".to_owned()),
            host_id: LOCAL_HOST_ID.to_owned(),
            ..Default::default()
        };
        state.agents.push(agent);
        state.selected_agent = Some("a1".to_owned());
        state
    }

    #[test]
    fn resolve_permission_intercepts_question_for_allow_and_deny() {
        let perm = make_question_permission(
            "q1",
            json!({
                "questions": [{
                    "header": "Color",
                    "question": "Pick a color",
                    "options": [{"label": "Red"}, {"label": "Blue"}],
                    "multiSelect": false
                }]
            }),
        );
        let mut state = state_with_permissions(vec![perm]);

        // Deny must be intercepted (no RPC action emitted).
        let deny_actions = state.resolve_current_permission(false);
        assert!(deny_actions.is_empty());
        assert!(state.modal.is_none());
        assert_eq!(
            state.status_message,
            "Question requires form — press y to answer or dismiss inside"
        );

        // quick_reply_current(false) also routes through resolve_current_permission.
        let quick_deny = state.quick_reply_current(false);
        assert!(quick_deny.is_empty());
        assert!(state.modal.is_none());

        // Allow opens Modal::Question without emitting an RPC.
        let allow_actions = state.resolve_current_permission(true);
        assert!(allow_actions.is_empty());
        assert!(matches!(state.modal, Some(Modal::Question(_))));
    }

    #[test]
    fn invalid_question_payload_degrades_to_plain_permission() {
        let perm = make_question_permission("q-bad", json!({"questions": []}));
        assert!(perm.question_form().is_none());
        let mut state = state_with_permissions(vec![perm]);

        let actions = state.resolve_current_permission(false);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.permission.resolve.request"
                    && params["response"]["behavior"] == "deny"
        ));
    }

    #[test]
    fn other_and_options_mutual_exclusion_vs_coexistence() {
        // Non-array: mutually exclusive.
        let perm = make_question_permission(
            "q1",
            json!({
                "questions": [{
                    "header": "Mode",
                    "question": "Pick or type",
                    "options": [{"label": "Fast"}, {"label": "Safe"}],
                    "multiSelect": false,
                    "allowOther": true
                }]
            }),
        );
        let mut state = state_with_permissions(vec![perm]);
        state.open_question_modal();
        let Some(Modal::Question(modal)) = &mut state.modal else {
            panic!("expected question modal");
        };
        modal.toggle_option(0, 0);
        assert!(modal.selections[0].contains(&0));
        modal.other_inputs[0].set_text("Custom");
        modal.on_other_text_changed(0);
        assert!(modal.selections[0].is_empty());

        modal.toggle_option(0, 1);
        assert!(modal.selections[0].contains(&1));
        assert!(modal.other_inputs[0].is_empty());

        // multiSelect + answerFormat: "array" -> coexist!
        let array_perm = make_question_permission(
            "q2",
            json!({
                "questions": [{
                    "header": "Targets",
                    "question": "Pick targets",
                    "answerKey": "targets",
                    "options": [{"label": "Linux"}, {"label": "macOS"}],
                    "multiSelect": true,
                    "allowOther": true,
                    "answerFormat": "array"
                }]
            }),
        );
        let mut state2 = state_with_permissions(vec![array_perm]);
        state2.open_question_modal();
        let Some(Modal::Question(modal2)) = &mut state2.modal else {
            panic!("expected question modal");
        };
        modal2.toggle_option(0, 0);
        modal2.other_inputs[0].set_text("Windows");
        modal2.on_other_text_changed(0);
        assert!(modal2.selections[0].contains(&0));
        assert_eq!(modal2.other_inputs[0].text(), "Windows");
        modal2.toggle_option(0, 1);
        assert!(modal2.selections[0].contains(&0));
        assert!(modal2.selections[0].contains(&1));
        assert_eq!(modal2.other_inputs[0].text(), "Windows");
    }

    #[test]
    fn dismiss_sends_empty_answers_for_optional_text_or_deny_otherwise() {
        // Optional pure text question: dismiss sends empty answers as allow, ignoring draft.
        let optional = make_question_permission(
            "q-opt",
            json!({
                "questions": [{
                    "header": "Comment",
                    "question": "Optional comment?",
                    "options": [],
                    "allowEmpty": true,
                    "dismissLabel": "Skip"
                }]
            }),
        );
        let mut state = state_with_permissions(vec![optional]);
        state.open_question_modal();
        if let Some(Modal::Question(modal)) = &mut state.modal {
            modal.other_inputs[0].set_text("draft that should be ignored");
        }
        let actions = state.dismiss_question_modal();
        match actions.as_slice() {
            [Action::Rpc(RpcRequest { method, params, .. })] => {
                assert_eq!(method, "agent.permission.resolve.request");
                assert_eq!(params["response"]["behavior"], "allow");
                assert!(params["response"].get("selectedActionId").is_none());
                assert!(params["response"].get("message").is_none());
                assert_eq!(
                    params["response"].get("updatedInput").and_then(|v| v.get("answers")),
                    Some(&json!({"Comment": ""}))
                );
            }
            other => panic!("unexpected actions: {other:?}"),
        }

        // Standard question: dismiss sends deny + "Dismissed by user".
        let required = make_question_permission(
            "q-req",
            json!({
                "questions": [{
                    "header": "Choice",
                    "question": "Pick one",
                    "options": [{"label": "A"}]
                }]
            }),
        );
        let mut state2 = state_with_permissions(vec![required]);
        state2.open_question_modal();
        let actions2 = state2.dismiss_question_modal();
        match actions2.as_slice() {
            [Action::Rpc(RpcRequest { method, params, .. })] => {
                assert_eq!(method, "agent.permission.resolve.request");
                assert_eq!(params["response"]["behavior"], "deny");
                assert!(params["response"].get("updatedInput").is_none());
                assert_eq!(params["response"]["message"], "Dismissed by user");
            }
            other => panic!("unexpected actions: {other:?}"),
        }
    }

    #[test]
    fn esc_saves_and_restores_draft_across_reopen() {
        let perm = make_question_permission(
            "q-draft",
            json!({
                "questions": [
                    {
                        "header": "Q1",
                        "question": "First?",
                        "options": [{"label": "A"}, {"label": "B"}],
                        "multiSelect": true
                    },
                    {
                        "header": "Q2",
                        "question": "Second?",
                        "options": [],
                        "allowOther": true
                    }
                ]
            }),
        );
        let mut state = state_with_permissions(vec![perm]);
        state.open_question_modal();
        if let Some(Modal::Question(modal)) = &mut state.modal {
            modal.toggle_option(0, 1);
            modal.set_active_question(1);
            modal.other_inputs[1].set_text("hello");
        }
        state.close_question_modal_saving_draft();
        assert!(state.modal.is_none());

        state.open_question_modal();
        let Some(Modal::Question(modal)) = &state.modal else {
            panic!("expected reopened modal");
        };
        assert_eq!(modal.active_idx, 1);
        assert_eq!(modal.focus, QuestionFocus::TextInput);
        assert!(modal.selections[0].contains(&1));
        assert_eq!(modal.other_inputs[1].text(), "hello");
    }

    #[test]
    fn rpc_error_disconnect_timeout_and_reconcile() {
        let perm = make_question_permission(
            "q-err",
            json!({
                "questions": [{
                    "header": "Q",
                    "question": "Pick",
                    "options": [{"label": "Yes"}]
                }]
            }),
        );
        let mut state = state_with_permissions(vec![perm]);
        state.open_question_modal();
        if let Some(Modal::Question(modal)) = &mut state.modal {
            modal.toggle_option(0, 0);
        }
        let actions = state.submit_question_modal();
        assert_eq!(actions.len(), 1);

        // RpcError resets submitting and keeps answers for retry.
        state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.permission.resolve.request".to_owned(),
            request_id: Some("r1".to_owned()),
            code: "internal".to_owned(),
            message: "boom".to_owned(),
        });
        let Some(Modal::Question(modal)) = &state.modal else {
            panic!("modal must stay open on rpc error");
        };
        assert!(!modal.submitting);
        assert!(modal.error.as_deref().is_some_and(|e| e.contains("boom")));
        assert!(modal.selections[0].contains(&0));

        // Retry then simulate 5s timeout -> uncertain=true.
        let retry = state.submit_question_modal();
        assert_eq!(retry.len(), 1);
        if let Some(Modal::Question(modal)) = &mut state.modal {
            modal.submitted_at = Some(Instant::now() - Duration::from_secs(6));
        }
        state.poll_question_timeout();
        let Some(Modal::Question(modal)) = &state.modal else {
            panic!("modal must stay open on timeout");
        };
        assert!(modal.uncertain);
        assert!(modal.can_submit());

        // Disconnect while submitting resets submitting and preserves answers.
        state.on_client_event(ClientEvent::Disconnected {
            host_id: LOCAL_HOST_ID.to_owned(),
            reason: "socket closed".to_owned(),
        });
        let Some(Modal::Question(modal)) = &state.modal else {
            panic!("modal must stay open on disconnect");
        };
        assert!(!modal.submitting);
        assert!(!modal.uncertain);
        assert!(
            modal
                .error
                .as_deref()
                .is_some_and(|e| e.contains("Disconnected"))
        );

        // Reconcile closes modal and clears draft when permission resolves via event.
        state.question_drafts.insert(
            ("a1".to_owned(), "q-err".to_owned()),
            QuestionDraft {
                selections: vec![],
                other_texts: vec![],
                active_idx: 0,
                submitting: false,
                uncertain: false,
            },
        );
        state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.permission.resolve.request".to_owned(),
            request_id: "r2".to_owned(),
            result: json!({"agentId": "a1", "requestId": "q-err"}),
        });
        assert!(state.modal.is_none());
        assert!(
            !state
                .question_drafts
                .contains_key(&("a1".to_owned(), "q-err".to_owned()))
        );
    }

    #[test]
    fn owner_and_requesting_agent_ids_are_preserved_and_same_agent_rotates() {
        let perm1 = PendingPermission::from_value(&json!({
            "id": "q-sub-1",
            "provider": "claude",
            "name": "AskUserQuestion",
            "kind": "question",
            "ownerAgentId": "owner-9",
            "requestingAgentId": "child-3",
            "input": {
                "questions": [{
                    "header": "H1",
                    "question": "First?",
                    "options": [{"label": "A"}]
                }]
            }
        }))
        .expect("perm1");
        let perm2 = make_question_permission(
            "q-sub-2",
            json!({
                "questions": [{
                    "header": "H2",
                    "question": "Second?",
                    "options": [{"label": "B"}]
                }]
            }),
        );
        let mut state = state_with_permissions(vec![perm1, perm2]);

        assert_eq!(state.current_permission().unwrap().1.id, "q-sub-1");
        state.select_next_pending();
        assert_eq!(state.current_permission().unwrap().1.id, "q-sub-2");
        state.select_next_pending();
        assert_eq!(state.current_permission().unwrap().1.id, "q-sub-1");

        state.open_question_modal();
        if let Some(Modal::Question(modal)) = &mut state.modal {
            modal.toggle_option(0, 0);
        }
        let actions = state.submit_question_modal();
        match actions.as_slice() {
            [Action::Rpc(RpcRequest { method, params, .. })] => {
                assert_eq!(method, "agent.permission.resolve.request");
                assert_eq!(params["agentId"], "owner-9");
                assert_eq!(params["requestId"], "q-sub-1");
                assert_eq!(params["requestingAgentId"], "child-3");
                let behavior = &params["response"]["behavior"];
                assert_eq!(behavior, "allow");
            }
            other => panic!("unexpected actions: {other:?}"),
        }
    }

    #[test]
    fn uncertain_question_cannot_emit_new_dismiss_and_preserves_lock_on_reopen() {
        let perm = make_question_permission(
            "q-uncertain",
            json!({
                "questions": [{
                    "header": "Q",
                    "question": "Pick",
                    "options": [{"label": "Yes"}]
                }]
            }),
        );
        let mut state = state_with_permissions(vec![perm]);
        state.open_question_modal();
        if let Some(Modal::Question(modal)) = &mut state.modal {
            modal.toggle_option(0, 0);
        }
        let _ = state.submit_question_modal();
        if let Some(Modal::Question(modal)) = &mut state.modal {
            modal.submitted_at = Some(Instant::now() - Duration::from_secs(6));
        }
        state.poll_question_timeout();
        assert!(matches!(&state.modal, Some(Modal::Question(modal)) if modal.uncertain));
        assert!(state.dismiss_question_modal().is_empty());
        assert!(matches!(&state.modal, Some(Modal::Question(modal)) if !modal.can_dismiss()));

        state.close_question_modal_saving_draft();
        state.open_question_modal();
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(modal)) if modal.submitting && modal.uncertain && !modal.can_dismiss()
        ));
    }

    #[test]
    fn remote_disconnect_closes_open_question_modal() {
        let perm = make_question_permission(
            "q-remote",
            json!({
                "questions": [{
                    "header": "Q",
                    "question": "Pick",
                    "options": [{"label": "Yes"}]
                }]
            }),
        );
        let mut state = state_with_permissions(vec![perm]);
        state.agents[0].host_id = "node-remote".to_owned();
        state.open_question_modal();
        assert!(matches!(state.modal, Some(Modal::Question(_))));
        let _ = state.on_client_event(ClientEvent::Disconnected {
            host_id: "node-remote".to_owned(),
            reason: "gone".to_owned(),
        });
        assert!(state.modal.is_none());
    }
}
