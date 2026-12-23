use serde_json::{Value, json};

use crate::client::protocol::AgentSnapshot;

pub const AGENT_FORK_CONTEXT_METHOD: &str = "agent.fork_context.request";
pub const AGENT_CREATE_METHOD: &str = "agent.create.request";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ForkStage {
    #[default]
    RequestingContext,
    CreatingAgent,
}

impl ForkStage {
    pub fn label(self) -> &'static str {
        match self {
            Self::RequestingContext => "正在获取分叉上下文…",
            Self::CreatingAgent => "正在创建分叉 Agent…",
        }
    }
}

/// Fork metadata carried by `NewAgentModal` while the user chooses the target
/// workspace Ait Agent and model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkDraft {
    pub source_agent_id: String,
    pub host_id: String,
    pub source_title: String,
    pub boundary_message_id: String,
    pub boundary_preview: String,
    pub new_title: String,
}

impl ForkDraft {
    pub fn new(
        agent: &AgentSnapshot,
        host_id: String,
        boundary_message_id: String,
        boundary_preview: String,
    ) -> Self {
        let source_title = agent.display_title().to_owned();
        Self {
            source_agent_id: agent.id.clone(),
            host_id,
            new_title: fork_title_for(&source_title),
            source_title,
            boundary_message_id,
            boundary_preview,
        }
    }
}

/// A workspace Ait Agent that can be selected as the target configuration for
/// a forked New Agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkTargetAgent {
    pub id: String,
    pub title: String,
    pub provider: String,
    pub model: Option<String>,
    pub cwd: String,
    pub workspace_id: Option<String>,
    pub mode_id: Option<String>,
    pub thinking_option_id: Option<String>,
}

impl ForkTargetAgent {
    pub fn from_agent(agent: &AgentSnapshot) -> Self {
        Self {
            id: agent.id.clone(),
            title: agent.title.clone().unwrap_or_default(),
            provider: agent.provider.clone(),
            model: agent.model.clone(),
            cwd: agent.cwd.clone(),
            workspace_id: agent.workspace_id.clone(),
            mode_id: agent.mode_id.clone(),
            thinking_option_id: agent.thinking.clone(),
        }
    }

    pub fn display_name(&self) -> String {
        let title = self.title.trim();
        if title.is_empty() {
            format!("agent-{}", self.id.chars().take(8).collect::<String>())
        } else {
            title.to_owned()
        }
    }

    pub fn row_label(&self) -> String {
        match self
            .model
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(model) => format!("{}  [{} · {}]", self.display_name(), self.provider, model),
            None => format!("{}  [{}]", self.display_name(), self.provider),
        }
    }
}

/// In-flight fork flow after the New Agent modal closes: first fetch the
/// context attachment, then create the forked Agent, then hold the attachment
/// until the new Agent's next message.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingFork {
    pub draft: ForkDraft,
    /// Placeholder tab id selected immediately after submit, bound to the real
    /// Agent once `agent.create.request` succeeds.
    pub tab_id: String,
    pub provider: String,
    pub model: Option<String>,
    pub cwd: String,
    pub workspace_id: Option<String>,
    pub mode_id: Option<String>,
    pub thinking_option_id: Option<String>,
    pub idempotency_key: String,
    pub attachment: Option<Value>,
    pub item_count: usize,
    pub stage: ForkStage,
}

impl PendingFork {
    pub fn new(
        draft: ForkDraft,
        target: &ForkTargetAgent,
        model: Option<String>,
    ) -> Self {
        Self {
            draft,
            tab_id: format!(
                "{}{}",
                crate::state::PENDING_AGENT_TAB_PREFIX,
                uuid::Uuid::new_v4().simple()
            ),
            provider: target.provider.clone(),
            model,
            cwd: target.cwd.clone(),
            workspace_id: target.workspace_id.clone(),
            mode_id: target.mode_id.clone(),
            thinking_option_id: target.thinking_option_id.clone(),
            idempotency_key: uuid::Uuid::new_v4().to_string(),
            attachment: None,
            item_count: 0,
            stage: ForkStage::RequestingContext,
        }
    }
}

/// The chat-history attachment returned by `agent.fork_context.request`,
/// held until the forked Agent sends its first message.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingForkContext {
    pub attachment: Value,
    pub item_count: usize,
    pub source_agent_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ForkContextPayload {
    pub source_agent_id: Option<String>,
    pub attachment: Value,
    pub item_count: usize,
    pub boundary_message_id: Option<String>,
    pub boundary_cursor: Option<Value>,
}

#[derive(Debug, Clone)]
pub struct ForkCreatedAgent {
    pub agent_id: String,
}

pub fn build_fork_context_params(agent_id: &str, boundary_message_id: &str) -> Value {
    json!({
        "agentId": agent_id,
        "boundaryMessageId": boundary_message_id,
    })
}

pub fn build_fork_create_params(pending: &PendingFork) -> Value {
    let mut config = json!({
        "provider": pending.provider,
        "cwd": pending.cwd,
    });
    if let Some(model) = pending
        .model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        config["model"] = Value::String(model.to_owned());
    }
    if let Some(mode_id) = pending
        .mode_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        config["modeId"] = Value::String(mode_id.to_owned());
    }
    if let Some(thinking) = pending
        .thinking_option_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        config["thinkingOptionId"] = Value::String(thinking.to_owned());
    }
    if !pending.draft.new_title.trim().is_empty() {
        config["title"] = Value::String(pending.draft.new_title.clone());
    }
    let mut params = json!({
        "config": config,
        "idempotencyKey": pending.idempotency_key,
    });
    if let Some(workspace_id) = pending
        .workspace_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        params["workspaceId"] = Value::String(workspace_id.to_owned());
    }
    params
}

fn response_payload(result: &Value) -> &Value {
    result
        .get("payload")
        .filter(|payload| payload.is_object())
        .unwrap_or(result)
}

pub fn parse_fork_context_response(result: &Value) -> Result<ForkContextPayload, String> {
    let payload = response_payload(result);
    let error = payload
        .get("error")
        .or_else(|| result.get("error"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|error| !error.is_empty());
    if let Some(error) = error {
        return Err(format!("获取分叉上下文失败：{error}"));
    }
    let attachment = payload
        .get("attachment")
        .or_else(|| result.get("attachment"))
        .filter(|value| value.is_object())
        .cloned()
        .ok_or_else(|| "分叉失败：未返回对话上下文附件".to_owned())?;
    let kind = attachment
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if kind != "text" {
        return Err("分叉失败：上下文附件格式无效".to_owned());
    }
    let text = attachment
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if text.trim().is_empty() {
        return Err("分叉失败：对话上下文为空".to_owned());
    }
    let item_count = payload
        .get("itemCount")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let source_agent_id = payload
        .get("agentId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let boundary_message_id = payload
        .get("boundaryMessageId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let boundary_cursor = payload
        .get("boundaryCursor")
        .filter(|value| !value.is_null())
        .cloned();
    Ok(ForkContextPayload {
        source_agent_id,
        attachment,
        item_count,
        boundary_message_id,
        boundary_cursor,
    })
}

pub fn parse_create_agent_response(result: &Value) -> Result<ForkCreatedAgent, String> {
    let payload = response_payload(result);
    let error = payload
        .get("error")
        .or_else(|| result.get("error"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|error| !error.is_empty());
    if let Some(error) = error {
        return Err(format!("创建分叉 Agent 失败：{error}"));
    }
    let agent = payload
        .get("agent")
        .or_else(|| result.get("agent"))
        .and_then(AgentSnapshot::from_value);
    let agent_id = payload
        .get("agentId")
        .or_else(|| result.get("agentId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| agent.as_ref().map(|agent| agent.id.clone()))
        .ok_or_else(|| "创建分叉 Agent 响应缺少 agent".to_owned())?;
    Ok(ForkCreatedAgent { agent_id })
}

pub fn fork_title_for(source_title: &str) -> String {
    let source = source_title.trim();
    let base = if source.is_empty() {
        "Fork".to_owned()
    } else {
        format!("Fork · {source}")
    };
    let mut chars = base.chars();
    let title: String = chars.by_ref().take(120).collect();
    if chars.next().is_some() {
        let mut trimmed: String = title.chars().take(119).collect();
        trimmed.push('…');
        trimmed
    } else {
        title
    }
}

pub fn compact_preview(text: &str, max_chars: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = single.chars();
    let preview: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_fork_context_and_create_params() {
        let params = build_fork_context_params("a1", "msg-1");
        assert_eq!(
            params,
            json!({"agentId": "a1", "boundaryMessageId": "msg-1"})
        );

        let agent = AgentSnapshot::from_value(&json!({
            "id": "a1",
            "provider": "claude",
            "cwd": "/repo",
            "workspaceId": "ws-1",
            "model": "sonnet",
            "currentModeId": "plan",
            "effectiveThinkingOptionId": "high",
            "title": "Fix login"
        }))
        .expect("agent");
        let target = ForkTargetAgent {
            id: "a-guru".to_owned(),
            title: "guru".to_owned(),
            provider: "opencode".to_owned(),
            model: Some("gemini-4-neon".to_owned()),
            cwd: "/repo".to_owned(),
            workspace_id: Some("ws-1".to_owned()),
            mode_id: Some("build".to_owned()),
            thinking_option_id: Some("high".to_owned()),
        };
        let pending = PendingFork::new(
            ForkDraft::new(
                &agent,
                "local".to_owned(),
                "msg-1".to_owned(),
                "preview".to_owned(),
            ),
            &target,
            Some("gpt-override".to_owned()),
        );
        let params = build_fork_create_params(&pending);
        assert_eq!(params["config"]["provider"], "opencode");
        assert_eq!(params["config"]["cwd"], "/repo");
        assert_eq!(params["config"]["model"], "gpt-override");
        assert_eq!(params["config"]["modeId"], "build");
        assert_eq!(params["config"]["thinkingOptionId"], "high");
        assert_eq!(params["config"]["title"], "Fork · Fix login");
        assert_eq!(params["workspaceId"], "ws-1");
        assert_eq!(params["idempotencyKey"], pending.idempotency_key);
        assert!(params.get("initialPrompt").is_none());
        assert!(params.get("attachments").is_none());
    }

    #[test]
    fn parses_fork_context_response_and_errors() {
        let attachment = json!({
            "type": "text",
            "mimeType": "text/plain",
            "contextKind": "chat_history",
            "title": "Chat history",
            "text": "<chat-history-summary>hi</chat-history-summary>"
        });
        let payload = parse_fork_context_response(&json!({
            "requestId": "r1",
            "agentId": "a1",
            "attachment": attachment,
            "itemCount": 4,
            "boundaryMessageId": "msg-1",
            "boundaryCursor": {"epoch": "e1", "seq": 3},
            "error": null
        }))
        .expect("payload");
        assert_eq!(payload.attachment, attachment);
        assert_eq!(payload.item_count, 4);
        assert_eq!(payload.source_agent_id.as_deref(), Some("a1"));
        assert_eq!(payload.boundary_message_id.as_deref(), Some("msg-1"));
        assert_eq!(payload.boundary_cursor, Some(json!({"epoch": "e1", "seq": 3})));

        // Nested payload and missing cursor are accepted too.
        let nested = parse_fork_context_response(&json!({"payload": {
            "attachment": attachment,
            "itemCount": 1,
            "error": null
        }}))
        .expect("nested payload");
        assert_eq!(nested.item_count, 1);
        assert!(nested.boundary_cursor.is_none());

        let err = parse_fork_context_response(&json!({
            "attachment": null,
            "error": "invalid boundary"
        }))
        .unwrap_err();
        assert!(err.contains("invalid boundary"), "{err}");

        let missing = parse_fork_context_response(&json!({
            "attachment": null,
            "error": null
        }))
        .unwrap_err();
        assert!(missing.contains("未返回对话上下文附件"), "{missing}");

        let empty = parse_fork_context_response(&json!({
            "attachment": {"type": "text", "mimeType": "text/plain", "text": "   "}
        }))
        .unwrap_err();
        assert!(empty.contains("对话上下文为空"), "{empty}");
    }

    #[test]
    fn parses_create_agent_response_with_agent_or_agent_id() {
        let created = parse_create_agent_response(&json!({
            "agentId": "a2",
            "agent": {
                "id": "a2",
                "provider": "claude",
                "cwd": "/repo",
                "workspaceId": "ws-1",
                "status": "idle",
                "title": "Fork · Fix login"
            },
            "error": null
        }))
        .expect("created");
        assert_eq!(created.agent_id, "a2");

        let id_only = parse_create_agent_response(&json!({"agentId": "a3", "error": null}))
            .expect("agent id only");
        assert_eq!(id_only.agent_id, "a3");

        let err = parse_create_agent_response(&json!({
            "agent": null,
            "error": "provider unavailable"
        }))
        .unwrap_err();
        assert!(err.contains("provider unavailable"), "{err}");
    }

    #[test]
    fn fork_title_and_preview_fit_limits() {
        assert_eq!(fork_title_for("Fix login"), "Fork · Fix login");
        assert_eq!(fork_title_for("   "), "Fork");
        let long = fork_title_for(&"x".repeat(200));
        assert!(long.chars().count() <= 120);
        assert!(long.ends_with('…'));
        assert_eq!(compact_preview("  a\n b  ", 10), "a b");
        assert_eq!(compact_preview("abcdef", 3), "abc…");
    }
}
