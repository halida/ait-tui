//! Terminal notification runtime detection and Settings rows.
//!
//! Notifications are **disabled by default** (`notifications.enabled = false`).
//! When enabled, the tick loop polls observable Agent state transitions:
//! - a newly pending permission request,
//! - an Agent whose status newly enters `error`,
//! - a background (non-selected) Agent whose turn transitions from working to
//!   idle.
//!
//! Events are de-duplicated per Agent and globally throttled by a 3-second
//! cooldown so streaming updates cannot flood the terminal. The Settings
//! "通知" section exposes the master switch, protocol choice (BEL / OSC 9 /
//! OSC 777 / BEL+OSC 9), per-event switches and a manual `[发送测试]` action
//! that bypasses the cooldown.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::client::protocol::AgentSnapshot;
use crate::notify::{NotifyMethod, TMUX_PASSTHROUGH_HINT};
use crate::settings::{
    NotificationSettings, SelectOption, SettingChange, SettingControl, SettingItemId,
    SettingRowSpec, SettingValue, SettingsSectionId,
};
use crate::state::{Action, AppState};

pub const ID_ENABLED: &str = "notifications.enabled";
pub const ID_METHOD: &str = "notifications.method";
pub const ID_ON_PERMISSION: &str = "notifications.on_permission";
pub const ID_ON_ERROR: &str = "notifications.on_error";
pub const ID_ON_TURN_COMPLETE: &str = "notifications.on_turn_complete";
pub const ID_TEST: &str = "notifications.test";

/// Minimum interval between emitted notifications.
pub const NOTIFICATION_COOLDOWN: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Eq)]
struct AgentNotifyState {
    permission_ids: HashSet<String>,
    status: String,
    working: bool,
    error: Option<String>,
}

#[derive(Debug, Clone)]
struct NotificationEvent {
    title: String,
    body: String,
}

/// Per-Agent observation baseline plus the global cooldown timestamp.
#[derive(Debug, Clone, Default)]
pub struct NotificationRuntime {
    agents: HashMap<String, AgentNotifyState>,
    last_notified_at: Option<Instant>,
    emitted_count: u64,
}

impl NotificationRuntime {
    #[cfg(test)]
    pub fn emitted_count(&self) -> u64 {
        self.emitted_count
    }

    fn observe(
        &mut self,
        agents: &[AgentSnapshot],
        selected_agent: Option<&str>,
        settings: &NotificationSettings,
        now: Instant,
    ) -> Vec<NotificationEvent> {
        let enabled = settings.enabled;
        let mut candidates = Vec::new();
        let mut seen_ids = HashSet::with_capacity(agents.len());

        for agent in agents {
            seen_ids.insert(agent.id.clone());
            let previous = self.agents.get(&agent.id).cloned();
            let current = snapshot_notify_state(agent);

            if settings.on_permission
                && let Some(permission) = new_permission(agent, &current, previous.as_ref())
            {
                let title = format!("等待审批：{}", agent.display_title());
                let body = permission
                    .and_then(|permission| {
                        permission
                            .title
                            .clone()
                            .or_else(|| permission.description.clone())
                            .filter(|text| !text.trim().is_empty())
                            .or_else(|| {
                                let name = permission.name.trim();
                                if name.is_empty() {
                                    None
                                } else {
                                    Some(format!("请求：{name}"))
                                }
                            })
                    })
                    .unwrap_or_else(|| "Agent 正在等待你的确认".to_owned());
                candidates.push(NotificationEvent { title, body });
            }

            if settings.on_error {
                let entered_error = current.status == "error"
                    && previous
                        .as_ref()
                        .is_some_and(|state| state.status != "error");
                if entered_error {
                    let title = format!("Agent 出错：{}", agent.display_title());
                    let body = agent
                        .last_error
                        .clone()
                        .or_else(|| current.error.clone())
                        .filter(|text| !text.trim().is_empty())
                        .unwrap_or_else(|| "Agent 回合执行失败".to_owned());
                    candidates.push(NotificationEvent { title, body });
                }
            }

            if settings.on_turn_complete && selected_agent != Some(agent.id.as_str()) {
                let was_working = previous
                    .as_ref()
                    .map(|state| state.working)
                    .unwrap_or(false);
                let completed = was_working
                    && !current.working
                    && !matches!(current.status.as_str(), "error" | "failed");
                if completed {
                    candidates.push(NotificationEvent {
                        title: format!("回合完成：{}", agent.display_title()),
                        body: "Agent 已完成当前回合".to_owned(),
                    });
                }
            }

            self.agents.insert(agent.id.clone(), current);
        }

        // Forget Agents that left the active directory so reconnects do not
        // grow this map without bound.
        self.agents.retain(|id, _| seen_ids.contains(id));

        if !enabled {
            return Vec::new();
        }

        let mut emitted = Vec::new();
        for event in candidates {
            if let Some(last) = self.last_notified_at
                && now.saturating_duration_since(last) < NOTIFICATION_COOLDOWN
            {
                continue;
            }
            self.last_notified_at = Some(now);
            self.emitted_count += 1;
            emitted.push(event);
        }
        emitted
    }
}

fn snapshot_notify_state(agent: &AgentSnapshot) -> AgentNotifyState {
    let mut permission_ids: HashSet<String> = agent
        .pending_permissions
        .iter()
        .map(|permission| permission.id.clone())
        .collect();
    if permission_ids.is_empty() && agent.has_pending_permission() {
        permission_ids.insert("__attention_permission__".to_owned());
    }
    AgentNotifyState {
        permission_ids,
        status: agent.status.clone(),
        working: agent.is_working(),
        error: agent.last_error.clone(),
    }
}

/// `Some(Some(permission))` for a newly tracked permission with detail,
/// `Some(None)` for an attention-only permission fallback, `None` when the
/// pending set did not change.
fn new_permission<'a>(
    agent: &'a AgentSnapshot,
    current: &AgentNotifyState,
    previous: Option<&AgentNotifyState>,
) -> Option<Option<&'a crate::client::protocol::PendingPermission>> {
    let known = previous.map(|state| &state.permission_ids);
    let newly_attention = current
        .permission_ids
        .iter()
        .any(|id| known.is_none_or(|known| !known.contains(id)));
    if !newly_attention {
        return None;
    }
    Some(
        agent
            .pending_permissions
            .iter()
            .find(|permission| known.is_none_or(|known| !known.contains(&permission.id)))
            .or_else(|| agent.pending_permissions.first()),
    )
}

impl AppState {
    /// Poll observable Agent state and emit terminal notification actions.
    /// Called from the TUI tick loop; cheap when disabled (still refreshes the
    /// per-Agent baseline so enabling later does not replay old state).
    pub fn poll_notifications(&mut self) -> Vec<Action> {
        self.poll_notifications_at(Instant::now())
    }

    /// Deterministic clock variant used by unit tests.
    pub fn poll_notifications_at(&mut self, now: Instant) -> Vec<Action> {
        let settings = self.settings.notifications.clone();
        let events = self.notification_runtime.observe(
            &self.agents,
            self.selected_agent.as_deref(),
            &settings,
            now,
        );
        if events.is_empty() {
            return Vec::new();
        }
        let method = NotifyMethod::from_config(&settings.method);
        events
            .into_iter()
            .map(|event| Action::Notify {
                method,
                title: event.title,
                body: event.body,
            })
            .collect()
    }

    /// Build the `[发送测试]` action. Bypasses the global cooldown and returns
    /// `None` while notifications are disabled.
    pub fn test_notification_action(&self) -> Option<Action> {
        if !self.settings.notifications.enabled {
            return None;
        }
        Some(Action::Notify {
            method: NotifyMethod::from_config(&self.settings.notifications.method),
            title: "ait-tui 测试通知".to_owned(),
            body: "终端通知已生效".to_owned(),
        })
    }
}

fn select_option(id: &str, label: &str) -> SelectOption {
    SelectOption {
        id: id.to_owned(),
        label: label.to_owned(),
    }
}

fn make_row(
    id: &str,
    group_title: &'static str,
    title: &str,
    description: Option<&str>,
    keywords: &'static [&'static str],
    control: SettingControl,
    enabled: bool,
) -> SettingRowSpec {
    SettingRowSpec {
        id: SettingItemId::new(id),
        section: SettingsSectionId::Notifications,
        group_title,
        title: title.to_owned(),
        description: description.map(str::to_owned),
        keywords,
        control,
        enabled,
        saving: false,
        error: None,
    }
}

pub fn section_rows(state: &AppState, section: SettingsSectionId) -> Vec<SettingRowSpec> {
    if section != SettingsSectionId::Notifications {
        return Vec::new();
    }
    let notifications = &state.settings.notifications;
    let method = NotifyMethod::from_config(&notifications.method);
    let method_options = NotifyMethod::all()
        .into_iter()
        .map(|option| select_option(option.as_str(), option.label()))
        .collect();
    let method_description = format!(
        "终端提醒协议：BEL 兼容 SSH/tmux；OSC 9/OSC 777 需终端支持。{TMUX_PASSTHROUGH_HINT}"
    );
    let test_description = if notifications.enabled {
        "立即按当前通知方式发送一条测试提醒，验证终端/SSH/tmux 透传是否生效。"
    } else {
        "先启用终端通知，再发送测试提醒验证终端透传。"
    };
    vec![
        make_row(
            ID_ENABLED,
            "通知",
            "启用终端通知",
            Some(
                "Agent 需要审批、运行出错或后台回合完成时向终端发送提醒（3 秒冷却防抖，同类事件不重复）。默认关闭。",
            ),
            &[
                "notification",
                "notify",
                "enabled",
                "alert",
                "通知",
                "提醒",
                "启用",
            ],
            SettingControl::Switch {
                value: notifications.enabled,
            },
            true,
        ),
        make_row(
            ID_METHOD,
            "通知",
            "通知方式",
            Some(method_description.as_str()),
            &[
                "notification",
                "method",
                "protocol",
                "bell",
                "osc9",
                "osc777",
                "osc",
                "tmux",
                "通知",
                "方式",
                "铃声",
                "弹窗",
            ],
            SettingControl::Select {
                value_id: method.as_str().to_owned(),
                value_label: method.label().to_owned(),
                options: method_options,
            },
            true,
        ),
        make_row(
            ID_ON_PERMISSION,
            "触发事件",
            "待审批权限",
            Some("Agent 新出现待审批权限请求时提醒（默认开启）。"),
            &["permission", "approval", "pending", "审批", "权限", "确认"],
            SettingControl::Switch {
                value: notifications.on_permission,
            },
            true,
        ),
        make_row(
            ID_ON_ERROR,
            "触发事件",
            "Agent 运行出错",
            Some("Agent 状态新转入 error 时提醒（默认开启）。"),
            &["error", "failed", "failure", "出错", "失败", "错误"],
            SettingControl::Switch {
                value: notifications.on_error,
            },
            true,
        ),
        make_row(
            ID_ON_TURN_COMPLETE,
            "触发事件",
            "Agent 回合完成",
            Some("非当前选中的后台 Agent 回合完成时提醒（默认关闭）。"),
            &["turn", "complete", "done", "finished", "回合", "完成"],
            SettingControl::Switch {
                value: notifications.on_turn_complete,
            },
            true,
        ),
        make_row(
            ID_TEST,
            "测试",
            "发送测试通知",
            Some(test_description),
            &["notification", "test", "send", "通知", "测试", "发送"],
            SettingControl::Action {
                button_label: "发送测试".to_owned(),
                destructive: false,
            },
            notifications.enabled,
        ),
    ]
}

fn invalid_value(state: &mut AppState, item: &str) {
    state.status_message = format!("无效的设置值：{item}");
}

pub fn apply_change(state: &mut AppState, change: SettingChange) -> Vec<Action> {
    if change.section != SettingsSectionId::Notifications {
        return Vec::new();
    }
    match (change.item_id.as_str(), change.value) {
        (ID_ENABLED, SettingValue::Bool(value)) => {
            state.update_user_settings(|settings| {
                settings.notifications.enabled = value;
            });
            state.status_message = format!("终端通知：{}", if value { "开启" } else { "关闭" });
            Vec::new()
        }
        (ID_METHOD, SettingValue::Select(value)) => {
            let Some(method) = NotifyMethod::parse(&value) else {
                invalid_value(state, ID_METHOD);
                return Vec::new();
            };
            state.update_user_settings(|settings| {
                settings.notifications.method = method.as_str().to_owned();
            });
            state.status_message = format!("通知方式：{}", method.label());
            Vec::new()
        }
        (ID_ON_PERMISSION, SettingValue::Bool(value)) => {
            state.update_user_settings(|settings| {
                settings.notifications.on_permission = value;
            });
            state.status_message = format!("待审批通知：{}", if value { "开启" } else { "关闭" });
            Vec::new()
        }
        (ID_ON_ERROR, SettingValue::Bool(value)) => {
            state.update_user_settings(|settings| {
                settings.notifications.on_error = value;
            });
            state.status_message = format!("出错通知：{}", if value { "开启" } else { "关闭" });
            Vec::new()
        }
        (ID_ON_TURN_COMPLETE, SettingValue::Bool(value)) => {
            state.update_user_settings(|settings| {
                settings.notifications.on_turn_complete = value;
            });
            state.status_message = format!("回合完成通知：{}", if value { "开启" } else { "关闭" });
            Vec::new()
        }
        (ID_TEST, SettingValue::Action) => {
            if let Some(action) = state.test_notification_action() {
                state.status_message = "已发送终端测试通知".to_owned();
                vec![action]
            } else {
                state.status_message = "请先启用终端通知".to_owned();
                Vec::new()
            }
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::protocol::{AgentSnapshot, PendingPermission};
    use serde_json::json;

    fn agent(id: &str, status: &str, title: &str) -> AgentSnapshot {
        let mut snapshot = AgentSnapshot::from_value(&json!({
            "id": id,
            "provider": "codex",
            "cwd": "/repo",
            "status": status,
            "title": title,
        }))
        .expect("agent snapshot");
        snapshot.host_id = "local".to_owned();
        snapshot
    }

    fn permission(id: &str, title: &str) -> PendingPermission {
        PendingPermission::from_value(&json!({
            "id": id,
            "name": "commandExecution",
            "title": title,
        }))
        .expect("permission")
    }

    fn enable_notifications(state: &mut AppState, method: &str) {
        state.update_user_settings(|settings| {
            settings.notifications.enabled = true;
            settings.notifications.method = method.to_owned();
        });
    }

    #[test]
    fn notifications_section_is_visible_with_expected_default_rows() {
        let state = AppState::new("ws://example.invalid".to_owned());
        assert!(
            state
                .settings_visible_sections()
                .contains(&SettingsSectionId::Notifications)
        );
        assert_eq!(state.settings, crate::settings::UserSettings::default());
        assert!(!state.settings.notifications.enabled);

        let rows = state.settings_rows_for_section(SettingsSectionId::Notifications);
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                ID_ENABLED,
                ID_METHOD,
                ID_ON_PERMISSION,
                ID_ON_ERROR,
                ID_ON_TURN_COMPLETE,
                ID_TEST
            ]
        );
        assert!(matches!(
            rows[0].control,
            SettingControl::Switch { value: false }
        ));
        let SettingControl::Select {
            ref value_id,
            ref options,
            ..
        } = rows[1].control
        else {
            panic!("method should be a select");
        };
        assert_eq!(value_id, "bell");
        assert_eq!(options.len(), 4);
        assert!(matches!(
            rows[2].control,
            SettingControl::Switch { value: true }
        ));
        assert!(matches!(
            rows[3].control,
            SettingControl::Switch { value: true }
        ));
        assert!(matches!(
            rows[4].control,
            SettingControl::Switch { value: false }
        ));
        assert!(!rows[5].enabled, "test action requires enabling first");

        // Search finds the section rows and other rows still work.
        let hits = state.settings_search_rows("OSC 9");
        assert!(hits.iter().any(|row| row.id.as_str() == ID_METHOD));
    }

    #[test]
    fn apply_change_persists_and_takes_effect_immediately() {
        let dir = std::env::temp_dir().join(format!(
            "ait-tui-notifications-settings-test-{}",
            uuid::Uuid::new_v4()
        ));
        let path = dir.join("settings.json");
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.settings_path = Some(path.clone());

        let change = |id: &str, value: SettingValue| SettingChange {
            item_id: SettingItemId::from(id),
            section: SettingsSectionId::Notifications,
            value,
        };
        state.apply_setting_change(change(ID_ENABLED, SettingValue::Bool(true)));
        assert!(state.settings.notifications.enabled);
        let rows = state.settings_rows_for_section(SettingsSectionId::Notifications);
        assert!(
            rows.last().unwrap().enabled,
            "test action unlocks when enabled"
        );

        state.apply_setting_change(change(ID_METHOD, SettingValue::Select("osc777".to_owned())));
        assert_eq!(state.settings.notifications.method, "osc777");
        state.apply_setting_change(change(ID_ON_TURN_COMPLETE, SettingValue::Bool(true)));
        state.apply_setting_change(change(ID_ON_PERMISSION, SettingValue::Bool(false)));
        state.apply_setting_change(change(ID_ON_ERROR, SettingValue::Bool(false)));

        let loaded = crate::settings::load_settings(&path);
        assert!(loaded.warning.is_none());
        assert!(loaded.settings.notifications.enabled);
        assert_eq!(loaded.settings.notifications.method, "osc777");
        assert!(loaded.settings.notifications.on_turn_complete);
        assert!(!loaded.settings.notifications.on_permission);
        assert!(!loaded.settings.notifications.on_error);

        let mut reloaded = AppState::new("ws://example.invalid".to_owned());
        reloaded.init_user_settings_from_path(path.clone());
        assert!(reloaded.settings.notifications.enabled);
        assert_eq!(reloaded.settings.notifications.method, "osc777");

        // Invalid method is rejected without corrupting settings.
        state.apply_setting_change(change(ID_METHOD, SettingValue::Select("bogus".to_owned())));
        assert_eq!(state.settings.notifications.method, "osc777");
        assert!(state.status_message.contains("无效的设置值"));

        // Reset restores disabled default and hides test action.
        state.update_user_settings(|settings| *settings = crate::settings::UserSettings::default());
        assert!(!state.settings.notifications.enabled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_button_requires_enabled_and_emits_action_with_selected_method() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        let change = |id: &str, value: SettingValue| SettingChange {
            item_id: SettingItemId::from(id),
            section: SettingsSectionId::Notifications,
            value,
        };
        let actions = state.apply_setting_change(change(ID_TEST, SettingValue::Action));
        assert!(actions.is_empty());
        assert!(state.status_message.contains("请先启用"));
        assert!(state.test_notification_action().is_none());

        state.apply_setting_change(change(ID_ENABLED, SettingValue::Bool(true)));
        state.apply_setting_change(change(ID_METHOD, SettingValue::Select("both".to_owned())));
        let actions = state.apply_setting_change(change(ID_TEST, SettingValue::Action));
        assert_eq!(actions.len(), 1);
        assert!(matches!(
            &actions[0],
            Action::Notify { method: NotifyMethod::Both, title, body }
                if !title.is_empty() && !body.is_empty()
        ));
        assert_eq!(state.status_message, "已发送终端测试通知");
    }

    #[test]
    fn disabled_by_default_emits_nothing_even_on_events() {
        let dir = std::env::temp_dir().join(format!(
            "ait-tui-notifications-disabled-test-{}",
            uuid::Uuid::new_v4()
        ));
        let path = dir.join("settings.json");
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.init_user_settings_from_path(path.clone());
        assert!(!state.settings.notifications.enabled);

        let mut target = agent("a1", "running", "Worker");
        target
            .pending_permissions
            .push(permission("p1", "运行命令？"));
        state.agents.push(target);
        let now = Instant::now();
        assert!(state.poll_notifications_at(now).is_empty());
        assert_eq!(state.notification_runtime.emitted_count(), 0);

        // Error and turn completion are also silent while disabled.
        state.agents[0].status = "error".to_owned();
        state.agents[0].last_error = Some("boom".to_owned());
        assert!(
            state
                .poll_notifications_at(now + Duration::from_secs(5))
                .is_empty()
        );

        state.agents[0].pending_permissions.clear();
        state.agents[0].status = "idle".to_owned();
        state.agents[0].last_error = None;
        assert!(
            state
                .poll_notifications_at(now + Duration::from_secs(10))
                .is_empty()
        );
        assert!(
            !path.exists(),
            "read-only startup must not write settings.json"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn enabled_permission_event_is_deduplicated_and_cooled_down() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        enable_notifications(&mut state, "osc9");
        let mut target = agent("a1", "running", "Worker");
        target
            .pending_permissions
            .push(permission("p1", "运行命令？"));
        state.agents.push(target);

        let t0 = Instant::now();
        let actions = state.poll_notifications_at(t0);
        assert_eq!(actions.len(), 1);
        match &actions[0] {
            Action::Notify {
                method,
                title,
                body,
            } => {
                assert_eq!(*method, NotifyMethod::Osc9);
                assert!(title.contains("等待审批"), "{title}");
                assert!(title.contains("Worker"));
                assert_eq!(body, "运行命令？");
            }
            other => panic!("expected notify action, got {other:?}"),
        }

        // Same pending permission is not repeated.
        assert!(
            state
                .poll_notifications_at(t0 + Duration::from_secs(1))
                .is_empty()
        );

        // A new permission inside the 3s cooldown is suppressed but not lost
        // forever (dedup baseline advances).
        state.agents[0]
            .pending_permissions
            .push(permission("p2", "访问网络？"));
        let t1 = t0 + Duration::from_secs(1);
        assert!(state.poll_notifications_at(t1).is_empty());
        assert_eq!(state.notification_runtime.emitted_count(), 1);
        assert!(
            state
                .poll_notifications_at(t1 + Duration::from_secs(3))
                .is_empty()
        );

        // A genuinely newer permission after the cooldown emits.
        state.agents[0]
            .pending_permissions
            .push(permission("p3", "删除文件？"));
        let t2 = t1 + Duration::from_millis(3100);
        let actions = state.poll_notifications_at(t2);
        assert_eq!(actions.len(), 1);
        assert!(matches!(
            &actions[0],
            Action::Notify { body, .. } if body == "删除文件？"
        ));
        assert_eq!(state.notification_runtime.emitted_count(), 2);
    }

    #[test]
    fn event_switches_gate_permission_error_and_turn_complete() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        enable_notifications(&mut state, "bell");
        state.update_user_settings(|settings| {
            settings.notifications.on_permission = false;
            settings.notifications.on_error = true;
            settings.notifications.on_turn_complete = true;
        });
        let mut target = agent("a1", "running", "Worker");
        target
            .pending_permissions
            .push(permission("p1", "运行命令？"));
        state.agents.push(target);
        // An Agent already in `error` on first observation is baseline only,
        // not a new transition.
        state.agents.push(agent("a2", "error", "Old failure"));

        let mut now = Instant::now();
        assert!(state.poll_notifications_at(now).is_empty());
        now += Duration::from_secs(4);

        // Transition running -> error emits an error notification.
        state.agents[0].pending_permissions.clear();
        state.agents[0].status = "error".to_owned();
        state.agents[0].last_error = Some("provider failed".to_owned());
        let actions = state.poll_notifications_at(now);
        assert_eq!(actions.len(), 1);
        assert!(matches!(
            &actions[0],
            Action::Notify { method: NotifyMethod::Bell, title, body }
                if title.contains("出错") && body == "provider failed"
        ));
        // Staying in error does not re-emit.
        now += Duration::from_secs(4);
        assert!(state.poll_notifications_at(now).is_empty());

        // Back to running then idle -> completion notification for a
        // background (non-selected) Agent.
        state.agents[0].status = "running".to_owned();
        state.agents[0].last_error = None;
        now += Duration::from_secs(4);
        assert!(state.poll_notifications_at(now).is_empty());
        state.agents[0].status = "idle".to_owned();
        now += Duration::from_secs(4);
        let actions = state.poll_notifications_at(now);
        assert_eq!(actions.len(), 1);
        assert!(matches!(
            &actions[0],
            Action::Notify { title, .. } if title.contains("回合完成")
        ));

        // Selected Agent completion stays quiet.
        state.agents[0].status = "running".to_owned();
        now += Duration::from_secs(4);
        state.poll_notifications_at(now);
        state.agents[0].status = "idle".to_owned();
        state.selected_agent = Some("a1".to_owned());
        now += Duration::from_secs(4);
        assert!(state.poll_notifications_at(now).is_empty());
    }

    #[test]
    fn turn_complete_is_off_by_default_and_error_does_not_count_as_complete() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        enable_notifications(&mut state, "osc777");
        state.agents.push(agent("a1", "running", "Worker"));
        let mut now = Instant::now();
        assert!(state.poll_notifications_at(now).is_empty());

        // Default on_turn_complete = false: running -> idle is silent.
        state.agents[0].status = "idle".to_owned();
        now += Duration::from_secs(4);
        assert!(state.poll_notifications_at(now).is_empty());

        // Turn on completion, verify running -> error only emits error.
        state.update_user_settings(|settings| {
            settings.notifications.on_turn_complete = true;
            settings.notifications.on_error = true;
            settings.notifications.on_permission = false;
        });
        state.agents[0].status = "running".to_owned();
        now += Duration::from_secs(4);
        assert!(state.poll_notifications_at(now).is_empty());
        state.agents[0].status = "error".to_owned();
        now += Duration::from_secs(4);
        let actions = state.poll_notifications_at(now);
        assert_eq!(actions.len(), 1);
        assert!(matches!(
            &actions[0],
            Action::Notify { method: NotifyMethod::Osc777, title, .. }
                if title.contains("出错")
        ));
        assert_eq!(state.notification_runtime.emitted_count(), 1);
    }

    #[test]
    fn permission_attention_fallback_and_removed_agent_cleanup() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        enable_notifications(&mut state, "bell");
        let mut target = agent("a1", "idle", "Worker");
        target.requires_attention = true;
        target.attention_reason = Some("permission".to_owned());
        state.agents.push(target);
        let t0 = Instant::now();
        let actions = state.poll_notifications_at(t0);
        assert_eq!(actions.len(), 1);
        assert!(state.notification_runtime.agents.contains_key("a1"));

        state.agents.clear();
        let _ = state.poll_notifications_at(t0 + Duration::from_secs(4));
        assert!(state.notification_runtime.agents.is_empty());
    }

    #[test]
    fn notifications_render_inside_settings_modal_smoke() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.open_settings_modal();
        let sections = state.settings_visible_sections();
        let index = sections
            .iter()
            .position(|section| *section == SettingsSectionId::Notifications)
            .expect("notifications visible in nav");
        if let Some(crate::state::Modal::Settings(modal)) = &mut state.modal {
            modal.select_nav(index, &sections);
        }
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut state))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let text: String = (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        let compact: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(compact.contains("通知"), "{text}");
        assert!(compact.contains("启用终端通知"), "{text}");
        assert!(compact.contains("发送测试"), "{text}");
    }
}
