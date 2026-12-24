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
