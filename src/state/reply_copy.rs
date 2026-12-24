//! Copy the raw Markdown text of an assistant reply (Agent timeline or Bot
//! Chat), matching ait's turn copy semantics: no role header, timestamp, or
//! extra formatting.

use super::timeline::{item_text, item_type};
use super::{Action, AppState};

impl AppState {
    pub fn copy_selected_reply(&mut self) -> Vec<Action> {
        if self.is_bot_tab_active() {
            return self.copy_selected_bot_reply();
        }
        let Some(agent) = self.current_agent() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        let Some(selected) = self
            .timeline_views
            .get(&agent.id)
            .and_then(|view| view.selected_entry)
        else {
            self.status_message = "请先用 [ / ] 或点击选中一条 Assistant 回复".to_owned();
            return Vec::new();
        };
        self.copy_assistant_reply_at(selected)
    }

    pub fn copy_assistant_reply_at(&mut self, index: usize) -> Vec<Action> {
        let Some(agent) = self.current_agent() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        let Some(entry) = self
            .timelines
            .get(&agent.id)
            .and_then(|timeline| timeline.entries.get(index))
        else {
            self.status_message = "该回复已不存在".to_owned();
            return Vec::new();
        };
        if item_type(&entry.item) != "assistant_message" {
            self.status_message = "只能复制 Assistant 回复".to_owned();
            return Vec::new();
        }
        let text = item_text(&entry.item);
        if text.is_empty() {
            self.status_message = "该回复内容为空".to_owned();
            return Vec::new();
        }
        self.status_message = "回复内容已复制到剪贴板".to_owned();
        vec![Action::CopyText { text }]
    }

    pub fn copy_selected_bot_reply(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot() else {
            self.status_message = "当前没有打开的 Bot 对话".to_owned();
            return Vec::new();
        };
        let Some(selected) = modal.selected_entry else {
            self.status_message = "请先用 [ / ] 或点击选中一条 Bot 回复".to_owned();
            return Vec::new();
        };
        self.copy_bot_reply_at(selected)
    }

    pub fn copy_bot_reply_at(&mut self, turn_index: usize) -> Vec<Action> {
        let Some(turn) = self
            .active_bot()
            .and_then(|modal| modal.turns.get(turn_index))
        else {
            self.status_message = "该回复已不存在".to_owned();
            return Vec::new();
        };
        let text = turn
            .visible_messages()
            .iter()
            .map(|message| message.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        if text.is_empty() {
            self.status_message = "该回复内容为空".to_owned();
            return Vec::new();
        }
        self.status_message = "Bot 回复已复制到剪贴板".to_owned();
        vec![Action::CopyText { text }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bot::{BotNotification, BotTurn, BotTurnMessage};
    use crate::client::protocol::{AgentSnapshot, TimelineEntry, Workspace};
    use crate::state::timeline::Timeline;
    use crate::state::{BotModal, BotPane, TimelineView, bot_tab_id};
    use serde_json::{Value, json};

    fn entry(item: Value) -> TimelineEntry {
        TimelineEntry {
            provider: "codex".to_owned(),
            item,
            timestamp: "2026-12-24T10:00:00Z".to_owned(),
            turn_id: None,
            seq_start: 1,
            seq_end: 1,
        }
    }

    #[test]
    fn agent_reply_copy_requires_selected_assistant_and_checks_boundaries() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        assert!(state.copy_selected_reply().is_empty());
        assert_eq!(state.status_message, "No agent selected");

        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        let raw = "第一行 **粗体**\n\n- 列表项 `code`";
        state.timelines.insert(
            "a1".to_owned(),
            Timeline {
                entries: vec![
                    entry(json!({"type":"user_message","text":"请修复"})),
                    entry(json!({"type":"assistant_message","text": raw, "messageId":"m1"})),
                    entry(json!({"type":"assistant_message","text":"", "messageId":"m2"})),
                ],
                ..Default::default()
            },
        );

        // No selection: explain how to select a reply.
        assert!(state.copy_selected_reply().is_empty());
        assert!(state.status_message.contains("[ / ]"));

        // A selected user message is not copyable.
        state.timeline_views.insert(
            "a1".to_owned(),
            TimelineView {
                selected_entry: Some(0),
                ..Default::default()
            },
        );
        assert!(state.copy_selected_reply().is_empty());
        assert!(state.status_message.contains("Assistant"));

        // Stale/out-of-range and empty replies do not emit clipboard actions.
        assert!(state.copy_assistant_reply_at(99).is_empty());
        assert!(state.status_message.contains("不存在"));
        state.timeline_views.insert(
            "a1".to_owned(),
            TimelineView {
                selected_entry: Some(2),
                ..Default::default()
            },
        );
        assert!(state.copy_selected_reply().is_empty());
        assert!(state.status_message.contains("为空"));

        // Valid selected assistant copies the exact raw Markdown back to
        // `Action::CopyText` (no role header or time decoration).
        state.timeline_views.insert(
            "a1".to_owned(),
            TimelineView {
                selected_entry: Some(1),
                ..Default::default()
            },
        );
        let actions = state.copy_selected_reply();
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == raw
        ));
        assert!(state.status_message.contains("回复内容已复制"));
    }

    #[test]
    fn bot_reply_copy_joins_visible_messages_and_checks_boundaries() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        assert!(state.copy_selected_bot_reply().is_empty());
        assert!(state.status_message.contains("当前没有打开的 Bot 对话"));

        state.workspaces.push(Workspace {
            id: "w1".to_owned(),
            name: "w1".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some(bot_tab_id("w1"));
        state.bot_tabs.insert(
            "w1".to_owned(),
            BotModal {
                workspace_id: "w1".to_owned(),
                view: BotPane::Chat,
                loaded: true,
                turns: vec![
                    BotTurn {
                        id: "t0".to_owned(),
                        messages: vec![
                            BotTurnMessage {
                                id: "m0".to_owned(),
                                text: "first".to_owned(),
                                status: "completed".to_owned(),
                            },
                            BotTurnMessage {
                                id: "m1".to_owned(),
                                text: "second".to_owned(),
                                status: "completed".to_owned(),
                            },
                        ],
                        status: "completed".to_owned(),
                        created_at: "2026-12-24T10:05:00Z".to_owned(),
                        ..Default::default()
                    },
                    BotTurn {
                        id: "t1".to_owned(),
                        reply: Some("legacy reply".to_owned()),
                        status: "completed".to_owned(),
                        ..Default::default()
                    },
                    BotTurn {
                        id: "t2".to_owned(),
                        silent: true,
                        wake: vec![BotNotification {
                            id: "n1".to_owned(),
                            kind: "workspace".to_owned(),
                            title: "event".to_owned(),
                            summary: None,
                        }],
                        messages: vec![BotTurnMessage {
                            id: "m2".to_owned(),
                            text: "hidden silent reply".to_owned(),
                            status: "completed".to_owned(),
                        }],
                        status: "completed".to_owned(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        );

        // No selected turn: guide the user to select one.
        assert!(state.copy_selected_bot_reply().is_empty());
        assert!(state.status_message.contains("[ / ]"));

        // Multiple messages join with a blank line, matching ait turn copy.
        state.active_bot_mut().unwrap().selected_entry = Some(0);
        let actions = state.copy_selected_bot_reply();
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == "first\n\nsecond"
        ));
        assert!(state.status_message.contains("Bot 回复已复制"));

        // Legacy `reply` fallback remains copyable.
        let actions = state.copy_bot_reply_at(1);
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == "legacy reply"
        ));

        // Silent wake turns have no visible reply to copy; stale indices are reported.
        let status_before = state.status_message.clone();
        assert!(state.copy_bot_reply_at(2).is_empty());
        assert!(state.status_message.contains("为空"));
        assert_ne!(state.status_message, status_before);
        assert!(state.copy_bot_reply_at(99).is_empty());
        assert!(state.status_message.contains("不存在"));
    }
}
