use std::time::{Duration, Instant};

use serde_json::json;

use crate::client::protocol::{PendingPermission, PermissionAction};
use crate::ui::markdown::MarkdownCache;

use super::{
    Action, AppState, Modal, PermissionResolve, RequestKind, effective_host_id, scroll_usize,
    short_id,
};

/// Threshold after which a pending permission resolution is flagged slow/unconfirmed.
pub const PERMISSION_SLOW_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionActionEmphasis {
    Primary,
    Outline,
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionActionChoice {
    pub id: String,
    pub label: String,
    pub behavior: String,
    pub variant: Option<String>,
    pub intent: Option<String>,
    /// True when the action comes from the daemon's `actions` list and should
    /// send `selectedActionId`; false for synthetic fallback Allow/Deny choices.
    pub send_action_id: bool,
}

impl PermissionActionChoice {
    pub fn from_action(action: PermissionAction) -> Self {
        let label = if action.label.trim().is_empty() {
            if action.behavior == "allow" {
                "Allow".to_owned()
            } else {
                "Deny".to_owned()
            }
        } else {
            action.label
        };
        Self {
            id: action.id,
            label,
            behavior: action.behavior,
            variant: action.variant,
            intent: action.intent,
            send_action_id: true,
        }
    }

    pub fn emphasis(&self) -> PermissionActionEmphasis {
        if self.behavior == "deny" {
            PermissionActionEmphasis::Deny
        } else if self.variant.as_deref() == Some("primary") {
            PermissionActionEmphasis::Primary
        } else {
            PermissionActionEmphasis::Outline
        }
    }
}

pub fn resolve_permission_actions(permission: &PendingPermission) -> Vec<PermissionActionChoice> {
    let actions = permission.actions();
    if !actions.is_empty() {
        return actions
            .into_iter()
            .map(PermissionActionChoice::from_action)
            .collect();
    }
    vec![
        PermissionActionChoice {
            id: "reject".to_owned(),
            label: "Deny".to_owned(),
            behavior: "deny".to_owned(),
            variant: Some("danger".to_owned()),
            intent: Some("dismiss".to_owned()),
            send_action_id: false,
        },
        PermissionActionChoice {
            id: "accept".to_owned(),
            label: if permission.is_plan() {
                "Implement".to_owned()
            } else {
                "Allow".to_owned()
            },
            behavior: "allow".to_owned(),
            variant: Some("primary".to_owned()),
            intent: None,
            send_action_id: false,
        },
    ]
}

fn default_action_cursor(
    permission: &PendingPermission,
    actions: &[PermissionActionChoice],
) -> usize {
    if let Some(preferred) = permission.preferred_action(true)
        && let Some(idx) = actions.iter().position(|a| a.id == preferred.id)
    {
        return idx;
    }
    if let Some(idx) = actions
        .iter()
        .position(|a| a.emphasis() == PermissionActionEmphasis::Primary)
    {
        return idx;
    }
    actions
        .iter()
        .position(|a| a.behavior == "allow")
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct PermissionDetailModal {
    pub host_id: String,
    pub agent_id: String,
    pub agent_title: String,
    pub target_agent_id: String,
    pub requesting_agent_id: Option<String>,
    pub permission: PendingPermission,
    pub actions: Vec<PermissionActionChoice>,
    pub action_cursor: usize,
    pub plan_expanded: bool,
    pub scroll: usize,
    pub submitting: bool,
    pub submitting_action_id: Option<String>,
    pub submitted_at: Option<Instant>,
    pub slow: bool,
    pub uncertain: bool,
    pub error: Option<String>,
    pub markdown_cache: MarkdownCache,
}

impl PermissionDetailModal {
    pub fn from_permission(
        host_id: String,
        agent_id: String,
        agent_title: String,
        permission: PendingPermission,
    ) -> Self {
        let target_agent_id = permission.action_agent_id(&agent_id).to_owned();
        let requesting_agent_id = permission.requesting_agent_id.clone();
        let actions = resolve_permission_actions(&permission);
        let action_cursor = default_action_cursor(&permission, &actions);
        Self {
            host_id,
            agent_id,
            agent_title,
            target_agent_id,
            requesting_agent_id,
            permission,
            actions,
            action_cursor,
            plan_expanded: true,
            scroll: 0,
            submitting: false,
            submitting_action_id: None,
            submitted_at: None,
            slow: false,
            uncertain: false,
            error: None,
            markdown_cache: MarkdownCache::default(),
        }
    }

    pub fn is_plan_request(&self) -> bool {
        self.permission.is_plan()
    }

    pub fn plan_markdown(&self) -> Option<String> {
        self.permission.plan_markdown()
    }

    pub fn plan_status_text(&self) -> Option<&'static str> {
        if self.uncertain {
            Some("Response unconfirmed")
        } else if self.slow {
            Some("Waiting for host…")
        } else if self.submitting {
            Some("Submitting…")
        } else if self.is_plan_request() {
            Some("Pending approval")
        } else if self.plan_markdown().is_some() {
            Some("Proposed plan")
        } else {
            None
        }
    }

    pub fn can_submit(&self) -> bool {
        !self.submitting || self.uncertain
    }

    pub fn move_action_cursor(&mut self, delta: isize) {
        let len = self.actions.len();
        if len == 0 {
            return;
        }
        self.action_cursor =
            (self.action_cursor as isize + delta).rem_euclid(len as isize) as usize;
    }

    pub fn toggle_plan_expanded(&mut self) {
        if self.plan_markdown().is_some() {
            self.plan_expanded = !self.plan_expanded;
        }
    }
}

impl AppState {
    /// Open the detail modal for the current pending permission.
    /// Question permissions route directly to `Modal::Question`.
    pub fn open_permission_detail_modal(&mut self) {
        let Some((agent, permission)) = self.current_permission() else {
            if self.total_pending_permissions() > 0 {
                self.status_message =
                    "Pending approval is on another agent — press p to jump".to_owned();
            } else {
                self.status_message = "No pending permission on current agent".to_owned();
            }
            return;
        };
        if permission.question_form().is_some() {
            self.open_question_modal();
            return;
        }
        let host_id = effective_host_id(&agent.host_id).to_owned();
        let agent_id = agent.id.clone();
        let agent_title = agent.display_title();
        let permission = permission.clone();
        let mut modal =
            PermissionDetailModal::from_permission(host_id, agent_id, agent_title, permission);
        if let Some(preserved) = self
            .permission_detail_preserved
            .remove(&(modal.agent_id.clone(), modal.permission.id.clone()))
        {
            modal.submitting = preserved.submitting;
            modal.submitting_action_id = preserved.submitting_action_id;
            modal.submitted_at = preserved.submitted_at;
            modal.slow = preserved.slow;
            modal.uncertain = preserved.uncertain;
            modal.error = preserved.error;
        }
        self.modal = Some(Modal::PermissionDetail(Box::new(modal)));
    }

    pub fn close_permission_detail_modal(&mut self) {
        let Some(Modal::PermissionDetail(modal)) = &self.modal else {
            return;
        };
        if modal.submitting && !modal.uncertain {
            return;
        }
        let key = (modal.agent_id.clone(), modal.permission.id.clone());
        if modal.submitting {
            self.permission_detail_preserved.insert(
                key,
                super::PreservedPermissionDetail {
                    submitting: modal.submitting,
                    submitting_action_id: modal.submitting_action_id.clone(),
                    submitted_at: modal.submitted_at.or(Some(Instant::now())),
                    slow: modal.slow,
                    uncertain: modal.uncertain,
                    error: modal.error.clone(),
                },
            );
        } else {
            self.permission_detail_preserved.remove(&key);
        }
        self.modal = None;
    }

    pub fn scroll_permission_detail(&mut self, delta: isize) {
        if let Some(Modal::PermissionDetail(modal)) = &mut self.modal {
            modal.scroll = scroll_usize(modal.scroll, delta);
        }
    }

    pub fn toggle_permission_detail_plan(&mut self) {
        if let Some(Modal::PermissionDetail(modal)) = &mut self.modal {
            modal.toggle_plan_expanded();
        }
    }

    pub fn submit_permission_detail_selected(&mut self) -> Vec<Action> {
        let idx = match &self.modal {
            Some(Modal::PermissionDetail(modal)) => modal.action_cursor,
            _ => return Vec::new(),
        };
        self.submit_permission_detail_action(idx)
    }

    pub fn submit_permission_detail_preferred(&mut self, allow: bool) -> Vec<Action> {
        let idx = {
            let Some(Modal::PermissionDetail(modal)) = &self.modal else {
                return Vec::new();
            };
            let preferred_id = modal.permission.preferred_action(allow).map(|a| a.id);
            let behavior = if allow { "allow" } else { "deny" };
            preferred_id
                .as_deref()
                .and_then(|id| modal.actions.iter().position(|a| a.id == id))
                .or_else(|| modal.actions.iter().position(|a| a.behavior == behavior))
        };
        if let Some(idx) = idx {
            self.submit_permission_detail_action(idx)
        } else {
            Vec::new()
        }
    }

    pub fn submit_permission_detail_action(&mut self, index: usize) -> Vec<Action> {
        let Some(Modal::PermissionDetail(modal)) = &mut self.modal else {
            return Vec::new();
        };
        if !modal.can_submit() {
            return Vec::new();
        }
        let Some(choice) = modal.actions.get(index).cloned() else {
            return Vec::new();
        };
        modal.action_cursor = index;
        modal.submitting = true;
        modal.submitting_action_id = Some(choice.id.clone());
        modal.submitted_at = Some(Instant::now());
        modal.slow = false;
        modal.uncertain = false;
        modal.error = None;

        let agent_id = modal.target_agent_id.clone();
        let host_id = modal.host_id.clone();
        let request_id = modal.permission.id.clone();
        let requesting_agent_id = modal.requesting_agent_id.clone();
        let selected_action_id = choice.send_action_id.then_some(choice.id.clone());
        let message = (choice.behavior == "deny").then(|| "Denied by user".to_owned());

        self.status_message = format!("{} ({})", choice.label, short_id(&request_id));

        vec![self.resolve_permission_action(PermissionResolve {
            agent_id,
            host_id,
            request_id,
            behavior: choice.behavior,
            selected_action_id,
            requesting_agent_id,
            updated_input: None,
            message,
        })]
    }

    pub fn check_permission_detail_status(&mut self) -> Vec<Action> {
        let Some(Modal::PermissionDetail(modal)) = &mut self.modal else {
            return Vec::new();
        };
        let host_id = modal.host_id.clone();
        self.status_message = "Checking permission status…".to_owned();
        vec![self.issue_host_rpc(
            &host_id,
            "agent.list.request",
            json!({}),
            RequestKind::Generic,
        )]
    }

    /// Cycle to the next (`delta > 0`) or previous (`delta < 0`) pending permission
    /// while keeping the permission detail modal open (or switching to Question modal
    /// if the newly selected permission is a question form).
    pub fn cycle_permission_detail(&mut self, delta: isize) -> Vec<Action> {
        let actions = if delta >= 0 {
            self.select_next_pending()
        } else {
            self.select_prev_pending()
        };
        if self.current_permission().is_some() {
            self.open_permission_detail_modal();
        }
        actions
    }

    pub fn select_prev_pending(&mut self) -> Vec<Action> {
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
            if current_offset > 0 {
                let prev_offset = current_offset - 1;
                self.pending_permission_offsets
                    .insert(current_id, prev_offset);
                self.status_message = format!(
                    "Pending approval {}/{} on current agent",
                    prev_offset + 1,
                    count
                );
                return Vec::new();
            } else if pending.len() == 1 {
                let last_offset = count - 1;
                self.pending_permission_offsets
                    .insert(current_id, last_offset);
                self.status_message = format!(
                    "Pending approval {}/{} on current agent",
                    last_offset + 1,
                    count
                );
                return Vec::new();
            }
        }
        let current_pos = self
            .selected_agent
            .as_deref()
            .and_then(|id| pending.iter().position(|item| item == id));
        let prev = match current_pos {
            Some(index) => pending[(index + pending.len() - 1) % pending.len()].clone(),
            None => pending.last().cloned().unwrap_or_default(),
        };
        if self.selected_agent.as_deref() == Some(prev.as_str()) {
            self.status_message = format!("Pending approval on current agent ({})", pending.len());
            return Vec::new();
        }
        if let Some((last_offset, is_subagent)) = self.agent_by_id(&prev).map(|agent| {
            (
                agent.pending_permissions.len().saturating_sub(1),
                !self.is_workspace_root_agent(agent),
            )
        }) {
            self.pending_permission_offsets
                .insert(prev.clone(), last_offset);
            if is_subagent {
                self.open_subagent_tabs.insert(prev.clone());
            }
        }
        self.select_agent(prev)
    }

    /// Close the PermissionDetail modal if its underlying permission is no longer
    /// pending, or refresh its snapshot if it is still pending.
    pub fn reconcile_permission_detail_modal(&mut self) {
        let Some(Modal::PermissionDetail(modal)) = &self.modal else {
            return;
        };
        let agent_id = modal.agent_id.clone();
        let request_id = modal.permission.id.clone();
        let found = self
            .agents
            .iter()
            .find(|agent| agent.id == agent_id)
            .and_then(|agent| {
                agent
                    .pending_permissions
                    .iter()
                    .find(|perm| perm.id == request_id)
                    .map(|perm| (agent.display_title(), perm.clone()))
            });
        match found {
            None => {
                self.permission_detail_preserved
                    .remove(&(agent_id, request_id));
                self.modal = None;
            }
            Some((agent_title, updated_perm)) => {
                if let Some(Modal::PermissionDetail(modal)) = &mut self.modal {
                    modal.agent_title = agent_title;
                    if modal.permission != updated_perm {
                        let prev_selected_id =
                            modal.actions.get(modal.action_cursor).map(|a| a.id.clone());
                        modal.actions = resolve_permission_actions(&updated_perm);
                        modal.action_cursor = prev_selected_id
                            .as_deref()
                            .and_then(|id| modal.actions.iter().position(|a| a.id == id))
                            .unwrap_or_else(|| {
                                default_action_cursor(&updated_perm, &modal.actions)
                            });
                        modal.permission = updated_perm;
                    }
                }
            }
        }
    }

    /// Poll UI timeouts; returns true when the submitted state crossed the
    /// slow/uncertain threshold and the modal needs a repaint.
    pub fn poll_permission_detail_timeout(&mut self) -> bool {
        let Some(Modal::PermissionDetail(modal)) = &mut self.modal else {
            return false;
        };
        if modal.submitting
            && !modal.uncertain
            && modal
                .submitted_at
                .is_some_and(|at| at.elapsed() >= PERMISSION_SLOW_TIMEOUT)
        {
            modal.slow = true;
            modal.uncertain = true;
            true
        } else {
            false
        }
    }

    pub(super) fn handle_permission_detail_rpc_error(&mut self, error: String) {
        if let Some(Modal::PermissionDetail(modal)) = &mut self.modal
            && modal.submitting
        {
            modal.submitting = false;
            modal.submitting_action_id = None;
            modal.submitted_at = None;
            modal.slow = false;
            modal.uncertain = false;
            modal.error = Some(error);
        }
    }

    pub(super) fn handle_permission_detail_host_disconnected(
        &mut self,
        host_id: &str,
        reason: &str,
    ) {
        if let Some(Modal::PermissionDetail(modal)) = &mut self.modal
            && modal.submitting
            && effective_host_id(&modal.host_id) == host_id
        {
            modal.submitting = false;
            modal.submitting_action_id = None;
            modal.submitted_at = None;
            modal.slow = false;
            modal.uncertain = false;
            modal.error = Some(format!("Disconnected: {reason}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::state::RpcRequest;
    use super::*;
    use crate::client::LOCAL_HOST_ID;
    use crate::client::protocol::AgentSnapshot;

    fn make_state_with_perms(perms: Vec<PendingPermission>) -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            provider: "codex".to_owned(),
            status: "running".to_owned(),
            title: Some("Worker".to_owned()),
            pending_permissions: perms,
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        state
    }

    #[test]
    fn opens_permission_detail_lists_all_actions_and_submits_non_primary() {
        let perm = PendingPermission::from_value(&json!({
            "id": "p1",
            "provider": "claude",
            "name": "Bash",
            "kind": "tool",
            "title": "Run shell command",
            "description": "Execute test suite",
            "detail": {"type": "shell", "command": "cargo test", "cwd": "/repo"},
            "actions": [
                {"id": "deny", "label": "Deny", "behavior": "deny", "variant": "danger", "intent": "dismiss"},
                {"id": "allow_once", "label": "Allow once", "behavior": "allow", "variant": "primary"},
                {"id": "allow_session", "label": "Allow for session", "behavior": "allow", "variant": "outline"}
            ]
        }))
        .unwrap();
        assert_eq!(perm.extra_action_count(), 1);
        let mut state = make_state_with_perms(vec![perm]);
        state.open_permission_detail_modal();
        let Some(Modal::PermissionDetail(modal)) = &mut state.modal else {
            panic!("expected PermissionDetail modal");
        };
        assert_eq!(modal.actions.len(), 3);
        // Defaults to primary allow action (index 1).
        assert_eq!(modal.action_cursor, 1);
        modal.move_action_cursor(1);
        assert_eq!(modal.action_cursor, 2);

        let actions = state.submit_permission_detail_selected();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.permission.resolve.request"
                    && params["agentId"] == "a1"
                    && params["requestId"] == "p1"
                    && params["response"]["behavior"] == "allow"
                    && params["response"]["selectedActionId"] == "allow_session"
        ));
    }

    #[test]
    fn fallback_actions_do_not_send_synthetic_action_id() {
        let perm = PendingPermission::from_value(&json!({
            "id": "p-plain",
            "provider": "codex",
            "name": "bash",
            "kind": "tool",
            "detail": {"type": "shell", "command": "ls"}
        }))
        .unwrap();
        let mut state = make_state_with_perms(vec![perm]);
        state.open_permission_detail_modal();
        let actions = state.submit_permission_detail_selected();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.permission.resolve.request"
                    && params["response"]["behavior"] == "allow"
                    && params["response"].get("selectedActionId").is_none()
        ));
    }

    #[test]
    fn plan_request_extracts_markdown_and_toggles_collapse() {
        let perm = PendingPermission::from_value(&json!({
            "id": "p-plan",
            "provider": "codex",
            "name": "CodexPlanApproval",
            "kind": "plan",
            "metadata": {"planText": "# Plan\n\n- Step 1\n- Step 2"},
            "actions": [
                {"id": "dismiss", "label": "Dismiss", "behavior": "deny", "intent": "dismiss"},
                {"id": "implement", "label": "Implement", "behavior": "allow", "variant": "primary", "intent": "implement"}
            ]
        }))
        .unwrap();
        assert!(perm.is_plan());
        assert_eq!(
            perm.plan_markdown().as_deref(),
            Some("# Plan\n\n- Step 1\n- Step 2")
        );
        let mut state = make_state_with_perms(vec![perm]);
        state.open_permission_detail_modal();
        let Some(Modal::PermissionDetail(modal)) = &state.modal else {
            panic!("expected PermissionDetail");
        };
        assert!(modal.plan_expanded);
        assert_eq!(modal.plan_status_text(), Some("Pending approval"));
        state.toggle_permission_detail_plan();
        let Some(Modal::PermissionDetail(modal)) = &state.modal else {
            panic!("expected PermissionDetail");
        };
        assert!(!modal.plan_expanded);
    }

    #[test]
    fn slow_timeout_rpc_error_and_reconcile_close_modal() {
        let perm = PendingPermission::from_value(&json!({
            "id": "p1",
            "provider": "codex",
            "name": "bash",
            "kind": "tool",
            "actions": [
                {"id": "allow", "label": "Allow", "behavior": "allow", "variant": "primary"}
            ]
        }))
        .unwrap();
        let mut state = make_state_with_perms(vec![perm]);
        state.open_permission_detail_modal();
        let _ = state.submit_permission_detail_selected();
        if let Some(Modal::PermissionDetail(modal)) = &mut state.modal {
            modal.submitted_at = Some(Instant::now() - Duration::from_secs(6));
        }
        state.poll_permission_detail_timeout();
        let Some(Modal::PermissionDetail(modal)) = &state.modal else {
            panic!("expected PermissionDetail");
        };
        assert!(modal.slow);
        assert!(modal.uncertain);
        assert_eq!(modal.plan_status_text(), Some("Response unconfirmed"));

        // Check status emits agent.list.request.
        let check = state.check_permission_detail_status();
        assert!(matches!(
            check.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == "agent.list.request"
        ));

        // RPC error unlocks submitting and records error.
        state.handle_permission_detail_rpc_error("rpc failed".to_owned());
        let Some(Modal::PermissionDetail(modal)) = &state.modal else {
            panic!("expected PermissionDetail");
        };
        assert!(!modal.submitting);
        assert!(!modal.uncertain);
        assert_eq!(modal.error.as_deref(), Some("rpc failed"));

        // Resolving removes permission and closes modal.
        state.on_rpc_result(
            "agent.permission.resolve.request",
            json!({"agentId": "a1", "requestId": "p1"}),
        );
        assert!(state.modal.is_none());
    }

    #[test]
    fn question_permission_routes_to_question_modal() {
        let perm = PendingPermission::from_value(&json!({
            "id": "q1",
            "provider": "claude",
            "name": "AskUserQuestion",
            "kind": "question",
            "input": {
                "questions": [{
                    "question": "Pick one",
                    "header": "Choice",
                    "options": [{"label": "A"}, {"label": "B"}]
                }]
            }
        }))
        .unwrap();
        let mut state = make_state_with_perms(vec![perm]);
        state.open_permission_detail_modal();
        assert!(matches!(state.modal, Some(Modal::Question(_))));
    }

    #[test]
    fn cycle_permission_detail_switches_within_agent_and_back() {
        let p1 = PendingPermission::from_value(&json!({
            "id": "p1", "provider": "codex", "name": "bash", "kind": "tool"
        }))
        .unwrap();
        let p2 = PendingPermission::from_value(&json!({
            "id": "p2", "provider": "codex", "name": "edit", "kind": "tool"
        }))
        .unwrap();
        let mut state = make_state_with_perms(vec![p1, p2]);
        state.open_permission_detail_modal();
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if m.permission.id == "p1"
        ));
        let _ = state.cycle_permission_detail(1);
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if m.permission.id == "p2"
        ));
        let _ = state.cycle_permission_detail(-1);
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if m.permission.id == "p1"
        ));
    }
}
