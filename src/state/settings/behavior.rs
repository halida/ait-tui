//! Settings rows and change handlers owned by Worker B:
//! General, Online Service, Diagnostics, About (and the P1 host/notification
//! sections routed here by `section_uses_behavior`).

use std::collections::HashSet;

use crate::client::LOCAL_HOST_ID;
use crate::client::protocol::CAPABILITIES;
use crate::online::Phase as OnlinePhase;
use crate::settings::{
    SelectOption, SendBehavior, SettingChange, SettingControl, SettingItemId, SettingRowSpec,
    SettingValue, SettingsSectionId, UserSettings,
};
use crate::state::{
    Action, AppState, ConnectionStatus, HostInfo, Modal, SettingsConfirmAction, SettingsSubView,
};
use crate::task_board::TaskSort;

#[allow(clippy::too_many_arguments)]
fn make_row(
    id: &str,
    section: SettingsSectionId,
    group_title: &'static str,
    title: &str,
    description: Option<&str>,
    keywords: &'static [&'static str],
    control: SettingControl,
    enabled: bool,
) -> SettingRowSpec {
    SettingRowSpec {
        id: SettingItemId::new(id),
        section,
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

fn select_control(current: &str, options: &[(&str, &str)]) -> SettingControl {
    let value_label = options
        .iter()
        .find(|(id, _)| *id == current)
        .map(|(_, label)| (*label).to_owned())
        .or_else(|| options.first().map(|(_, label)| (*label).to_owned()))
        .unwrap_or_else(|| current.to_owned());
    SettingControl::Select {
        value_id: current.to_owned(),
        value_label,
        options: options
            .iter()
            .map(|(id, label)| SelectOption {
                id: (*id).to_owned(),
                label: (*label).to_owned(),
            })
            .collect(),
    }
}

fn env_label(key: &str) -> String {
    match std::env::var(key) {
        Ok(value) if !value.is_empty() => value,
        _ => "未设置".to_owned(),
    }
}

fn local_settings_path(state: &AppState) -> String {
    state
        .settings_path
        .clone()
        .or_else(crate::settings::default_settings_path)
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "无法确定".to_owned())
}

fn local_config_dir(state: &AppState) -> String {
    state
        .settings_path
        .as_ref()
        .and_then(|path| path.parent().map(|parent| parent.display().to_string()))
        .or_else(|| {
            dirs::config_dir()
                .map(|dir| dir.join("ait-tui").display().to_string())
        })
        .unwrap_or_else(|| "无法确定".to_owned())
}

fn online_entry_label(mode: &str) -> &'static str {
    match mode {
        "cn" => "中国大陆",
        "global" => "海外",
        "custom" => "自定义地址",
        _ => "自动",
    }
}

fn online_signed_in(state: &AppState) -> bool {
    state.online_active
        && !matches!(
            state.online.phase,
            OnlinePhase::SignedOut | OnlinePhase::SigningIn | OnlinePhase::Failed(_)
        )
}

fn online_status_label(state: &AppState) -> String {
    if !state.online_active {
        return "未登录".to_owned();
    }
    match &state.online.phase {
        OnlinePhase::SignedOut => "未登录".to_owned(),
        OnlinePhase::SigningIn if state.online.awaiting_callback => "等待浏览器回调".to_owned(),
        OnlinePhase::SigningIn => "等待浏览器登录".to_owned(),
        OnlinePhase::Connecting => "正在连接在线服务…".to_owned(),
        OnlinePhase::Online => "已登录在线服务".to_owned(),
        OnlinePhase::Retrying(error) => format!("{error}，正在恢复连接…"),
        OnlinePhase::Failed(error) => format!("登录失败：{error}"),
    }
}

fn host_connection_label(state: &AppState, host: &HostInfo) -> &'static str {
    if host.id == LOCAL_HOST_ID {
        match state.connection {
            ConnectionStatus::Connected { .. } => "已连接",
            ConnectionStatus::Connecting => "连接中",
            ConnectionStatus::Disconnected { .. } => "已断开",
        }
    } else if !state.host_registry.capabilities(&host.id).is_empty()
        || host
            .version
            .as_deref()
            .is_some_and(|version| !version.trim().is_empty())
    {
        "已连接"
    } else {
        "在线（未连接）"
    }
}

fn host_version(state: &AppState, host: &HostInfo) -> Option<String> {
    if let Some(version) = host
        .version
        .as_deref()
        .map(str::trim)
        .filter(|version| !version.is_empty())
    {
        return Some(version.to_owned());
    }
    if host.id == LOCAL_HOST_ID
        && let ConnectionStatus::Connected { version } = &state.connection
        && !version.trim().is_empty()
    {
        return Some(version.clone());
    }
    None
}

fn general_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let general = &state.settings.general;
    let usage = &state.settings.usage;
    vec![
        make_row(
            "general.send_behavior",
            SettingsSectionId::General,
            "发送与输入",
            "默认发送行为",
            Some("Agent 运行中按 Enter 发送消息时的行为；Ctrl+J 默认排队，默认排队时 Ctrl+J 改为引导。"),
            &["send", "behavior", "enter", "steer", "interrupt", "queue", "发送", "引导", "排队"],
            select_control(
                general.send_behavior.as_str(),
                &[
                    ("steer", "引导 (steer)"),
                    ("interrupt", "中断 (interrupt)"),
                    ("queue", "排队 (queue)"),
                ],
            ),
            true,
        ),
        make_row(
            "general.default_timeline_mode",
            SettingsSectionId::General,
            "发送与输入",
            "默认对话视图",
            Some("启动时 Timeline / Bot Chat 的默认展示模式，运行中按 v 切换。"),
            &["timeline", "view", "conversation", "all", "对话", "视图"],
            select_control(
                general.default_timeline_mode.as_str(),
                &[
                    ("all", "全部 (all)"),
                    ("conversation", "仅对话 (conversation)"),
                ],
            ),
            true,
        ),
        make_row(
            "general.sidebar_group_mode",
            SettingsSectionId::General,
            "侧边栏与看板",
            "默认侧栏分组",
            Some("左侧 Workspace 列表的分组方式，运行中按 s 切换。"),
            &["sidebar", "group", "status", "project", "host", "侧栏", "分组"],
            select_control(
                general.sidebar_group_mode.as_str(),
                &[
                    ("status", "状态 (status)"),
                    ("project", "项目 (project)"),
                    ("host", "主机 (host)"),
                ],
            ),
            true,
        ),
        make_row(
            "general.task_board_sort",
            SettingsSectionId::General,
            "侧边栏与看板",
            "任务看板默认排序",
            Some("打开任务看板时的默认排序方式。"),
            &["task", "board", "sort", "recent", "oldest", "看板", "排序"],
            select_control(
                general.task_board_sort.as_str(),
                &[
                    ("recent", "最近活动 (recent)"),
                    ("oldest", "最早活动 (oldest)"),
                ],
            ),
            true,
        ),
        make_row(
            "general.task_board_show_children",
            SettingsSectionId::General,
            "侧边栏与看板",
            "任务看板显示子任务",
            Some("打开任务看板时默认展开子任务行。"),
            &["task", "board", "children", "subagent", "看板", "子任务"],
            SettingControl::Switch {
                value: general.task_board_show_children,
            },
            true,
        ),
        make_row(
            "usage.show_status_badge",
            SettingsSectionId::General,
            "用量展示",
            "底栏用量角标",
            Some("在终端底部状态栏右下角显示 pinned 额度角标。"),
            &["usage", "badge", "status", "用量", "角标", "底栏"],
            SettingControl::Switch {
                value: usage.show_status_badge,
            },
            true,
        ),
        make_row(
            "usage.display_as",
            SettingsSectionId::General,
            "用量展示",
            "用量百分比口径",
            Some("用量弹窗与底栏角标显示已用或剩余百分比，与 Usage 弹窗 t 双向同步。"),
            &["usage", "percent", "used", "remaining", "用量", "已用", "剩余"],
            select_control(
                usage.display_as.as_str(),
                &[("used", "已用 (used)"), ("remaining", "剩余 (remaining)")],
            ),
            true,
        ),
        make_row(
            "usage.manage_pins",
            SettingsSectionId::General,
            "用量展示",
            "管理用量与 Pin 窗口",
            Some("打开 Usage 弹窗查看各窗口并切换 pin（也可按 u 打开）。"),
            &["usage", "pin", "window", "用量", "钉住"],
            SettingControl::Action {
                button_label: "打开用量弹窗 (u)".to_owned(),
                destructive: false,
            },
            true,
        ),
        make_row(
            "general.reset_settings",
            SettingsSectionId::General,
            "重置",
            "重置所有本地设置",
            Some("将 settings.json 恢复默认值；不会退出在线账号，也不会删除 online-session.json。"),
            &["reset", "default", "settings", "重置", "恢复默认"],
            SettingControl::Action {
                button_label: "重置所有本地设置".to_owned(),
                destructive: true,
            },
            true,
        ),
    ]
}

fn online_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let active = state.online_active;
    let snapshot = &state.online;
    let account_name = if active && !snapshot.name.trim().is_empty() {
        snapshot.name.clone()
    } else {
        "未登录".to_owned()
    };
    let signed_in = online_signed_in(state);
    let expires = if signed_in {
        snapshot
            .account_expires_at
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("永不过期")
            .to_owned()
    } else if active && matches!(snapshot.phase, OnlinePhase::SigningIn) {
        "—（等待完成登录）".to_owned()
    } else {
        "—".to_owned()
    };
    let entry_label = online_entry_label(state.online_saved.mode.as_str());
    let center = if active && !snapshot.center.trim().is_empty() {
        snapshot.center.as_str()
    } else {
        state
            .online_saved
            .center
            .as_deref()
            .filter(|center| !center.trim().is_empty())
            .unwrap_or("自动选择")
    };
    let online_hosts = if active {
        snapshot.hosts.iter().filter(|host| host.online()).count()
    } else {
        0
    };
    let total_hosts = if active { snapshot.hosts.len() } else { 0 };
    let status = online_status_label(state);

    let mut rows = vec![
        make_row(
            "online.account_summary",
            SettingsSectionId::OnlineService,
            "账号与在线主机摘要",
            "登录账号",
            Some("当前在线服务登录状态与账号名称。"),
            &["online", "account", "login", "在线", "账号", "登录"],
            SettingControl::ReadOnly {
                value: format!("{account_name} · {status}"),
            },
            true,
        ),
        make_row(
            "online.expires_at",
            SettingsSectionId::OnlineService,
            "账号与在线主机摘要",
            "账号到期时间",
            None,
            &["online", "expires", "account", "到期", "账号"],
            SettingControl::ReadOnly { value: expires },
            true,
        ),
        make_row(
            "online.service_entry",
            SettingsSectionId::OnlineService,
            "账号与在线主机摘要",
            "服务入口",
            Some("在线服务入口与当前连接地址。"),
            &["online", "service", "center", "在线", "服务", "入口"],
            SettingControl::ReadOnly {
                value: format!("{entry_label} · {center}"),
            },
            true,
        ),
        make_row(
            "online.hosts_summary",
            SettingsSectionId::OnlineService,
            "账号与在线主机摘要",
            "在线主机数",
            None,
            &["online", "hosts", "主机", "在线"],
            SettingControl::ReadOnly {
                value: format!("{online_hosts} 台在线 / 共 {total_hosts} 台"),
            },
            true,
        ),
    ];

    if active && !snapshot.hosts.is_empty() {
        for (index, host) in snapshot.hosts.iter().enumerate() {
            let online = host.online();
            let dot = if online { "●" } else { "○" };
            let state_label = if online { "在线" } else { host.state.as_str() };
            let mut parts = vec![format!("{dot} {}", host.label())];
            if let Some(platform) = host.platform.as_deref().filter(|value| !value.is_empty()) {
                parts.push(platform.to_owned());
            }
            if let Some(version) = host.app_version.as_deref().filter(|value| !value.is_empty()) {
                parts.push(format!("v{version}"));
            }
            parts.push(state_label.to_owned());
            rows.push(make_row(
                &format!("online.host.{index}"),
                SettingsSectionId::OnlineService,
                "在线主机列表",
                &host.label(),
                None,
                &["online", "host", "主机"],
                SettingControl::ReadOnly {
                    value: parts.join(" · "),
                },
                true,
            ));
        }
    }

    rows.push(make_row(
        "online.manage",
        SettingsSectionId::OnlineService,
        "在线服务管理",
        "在线服务管理",
        Some("打开在线服务弹窗管理登录入口、登录流程与在线主机列表。"),
        &["online", "login", "manage", "在线", "登录", "管理"],
        SettingControl::Action {
            button_label: "打开在线服务管理 (o)".to_owned(),
            destructive: false,
        },
        true,
    ));
    rows.push(make_row(
        "online.logout",
        SettingsSectionId::OnlineService,
        "在线服务管理",
        "退出登录",
        Some("退出在线服务并清除 online-session.json；不会删除其他本地设置。"),
        &["online", "logout", "signout", "退出", "登录"],
        SettingControl::Action {
            button_label: "退出登录".to_owned(),
            destructive: true,
        },
        active,
    ));
    rows
}

fn diagnostics_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let capabilities = state.host_registry.capabilities(LOCAL_HOST_ID).len();
    let env_summary = format!(
        "TERM={} · TMUX={} · COLORTERM={} · NO_COLOR={}",
        env_label("TERM"),
        env_label("TMUX"),
        env_label("COLORTERM"),
        env_label("NO_COLOR"),
    );
    let connection = match &state.connection {
        ConnectionStatus::Connected { version } => format!("已连接 · daemon v{version}"),
        ConnectionStatus::Connecting => "连接中".to_owned(),
        ConnectionStatus::Disconnected { reason } => format!("已断开：{reason}"),
    };
    vec![
        make_row(
            "diagnostics.client_version",
            SettingsSectionId::Diagnostics,
            "本机客户端环境信息",
            "ait-tui 版本",
            None,
            &["diagnostics", "version", "诊断", "版本"],
            SettingControl::ReadOnly {
                value: format!("ait-tui v{}", env!("CARGO_PKG_VERSION")),
            },
            true,
        ),
        make_row(
            "diagnostics.settings_path",
            SettingsSectionId::Diagnostics,
            "本机客户端环境信息",
            "配置文件路径",
            None,
            &["diagnostics", "settings", "path", "诊断", "配置", "路径"],
            SettingControl::ReadOnly {
                value: local_settings_path(state),
            },
            true,
        ),
        make_row(
            "diagnostics.data_dir",
            SettingsSectionId::Diagnostics,
            "本机客户端环境信息",
            "数据目录",
            None,
            &["diagnostics", "data", "directory", "诊断", "数据", "目录"],
            SettingControl::ReadOnly {
                value: local_config_dir(state),
            },
            true,
        ),
        make_row(
            "diagnostics.connection_url",
            SettingsSectionId::Diagnostics,
            "本机客户端环境信息",
            "连接 URL",
            None,
            &["diagnostics", "url", "connection", "诊断", "连接"],
            SettingControl::ReadOnly {
                value: state.url.clone(),
            },
            true,
        ),
        make_row(
            "diagnostics.connection_status",
            SettingsSectionId::Diagnostics,
            "本机客户端环境信息",
            "连接状态",
            None,
            &["diagnostics", "connection", "status", "诊断", "连接", "状态"],
            SettingControl::ReadOnly {
                value: connection,
            },
            true,
        ),
        make_row(
            "diagnostics.env",
            SettingsSectionId::Diagnostics,
            "本机客户端环境信息",
            "终端环境",
            None,
            &["diagnostics", "term", "tmux", "no_color", "诊断", "终端", "环境"],
            SettingControl::ReadOnly { value: env_summary },
            true,
        ),
        make_row(
            "diagnostics.capabilities",
            SettingsSectionId::Diagnostics,
            "本机客户端环境信息",
            "协商能力数量",
            Some("本机 daemon 握手后协商的能力数量与客户端声明上限。"),
            &["diagnostics", "capabilities", "诊断", "能力"],
            SettingControl::ReadOnly {
                value: format!(
                    "已协商 {} 项（客户端声明 {} 项）",
                    capabilities,
                    CAPABILITIES.len()
                ),
            },
            true,
        ),
    ]
}

fn about_rows(state: &AppState) -> Vec<SettingRowSpec> {
    let mut rows = vec![make_row(
        "about.app_version",
        SettingsSectionId::About,
        "应用",
        "应用版本",
        None,
        &["about", "version", "关于", "版本"],
        SettingControl::ReadOnly {
            value: format!("ait-tui v{}", env!("CARGO_PKG_VERSION")),
        },
        true,
    )];

    let hosts = state.task_board_hosts();
    let mut versioned: Vec<(String, String)> = Vec::new();
    for host in &hosts {
        let version = host_version(state, host);
        let status = host_connection_label(state, host);
        let value = match version.as_deref() {
            Some(version) => format!("{status} · daemon v{version}"),
            None => format!("{status} · 版本未知"),
        };
        if let Some(version) = version {
            versioned.push((host.label.clone(), version));
        }
        rows.push(make_row(
            &format!("about.host.{}", host.id),
            SettingsSectionId::About,
            "已连接主机与版本",
            &host.label,
            Some(&host.id),
            &["about", "host", "version", "关于", "主机", "版本"],
            SettingControl::ReadOnly { value },
            true,
        ));
    }

    let distinct_versions: HashSet<&str> = versioned
        .iter()
        .map(|(_, version)| version.as_str())
        .collect();
    if distinct_versions.len() > 1 {
        let details = versioned
            .iter()
            .map(|(label, version)| format!("{label} v{version}"))
            .collect::<Vec<_>>()
            .join("、");
        rows.push(make_row(
            "about.version_mismatch",
            SettingsSectionId::About,
            "已连接主机与版本",
            "版本差异",
            Some("不同主机的 daemon 版本不一致，建议升级较旧主机。"),
            &["about", "version", "mismatch", "关于", "版本", "不一致"],
            SettingControl::ReadOnly {
                value: format!("⚠ 版本不一致：{details}"),
            },
            true,
        ));
    }

    rows
}

pub fn section_rows(state: &AppState, section: SettingsSectionId) -> Vec<SettingRowSpec> {
    match section {
        SettingsSectionId::General => general_rows(state),
        SettingsSectionId::OnlineService => online_rows(state),
        SettingsSectionId::Diagnostics => diagnostics_rows(state),
        SettingsSectionId::About => about_rows(state),
        _ => Vec::new(),
    }
}

fn parse_send_behavior(value: &str) -> Option<SendBehavior> {
    match value {
        "steer" => Some(SendBehavior::Steer),
        "interrupt" => Some(SendBehavior::Interrupt),
        "queue" => Some(SendBehavior::Queue),
        _ => None,
    }
}

fn parse_usage_display(value: &str) -> Option<&'static str> {
    match value {
        "used" => Some("used"),
        "remaining" => Some("remaining"),
        _ => None,
    }
}

fn clear_confirm_subview(state: &mut AppState) {
    if let Some(Modal::Settings(modal)) = &mut state.modal
        && matches!(modal.subview, SettingsSubView::Confirm { .. })
    {
        modal.subview = SettingsSubView::None;
    }
}

/// Execute an already-confirmed Settings action. Public within the crate so
/// the modal input handler can delegate confirmation acceptance if needed.
pub(crate) fn execute_confirm_action(
    state: &mut AppState,
    action: SettingsConfirmAction,
) -> Vec<Action> {
    match action {
        SettingsConfirmAction::ResetLocalSettings => {
            state.update_user_settings(|settings| {
                *settings = UserSettings::default();
            });
            clear_confirm_subview(state);
            state.status_message = "本地设置已重置为默认值".to_owned();
            Vec::new()
        }
        SettingsConfirmAction::LogoutOnline => {
            let actions = state.online_logout();
            clear_confirm_subview(state);
            actions
        }
        SettingsConfirmAction::RestartDaemon => Vec::new(),
    }
}

fn request_confirmation(
    state: &mut AppState,
    action: SettingsConfirmAction,
    message: &str,
) -> Vec<Action> {
    let already_confirmed = matches!(
        &state.modal,
        Some(Modal::Settings(modal))
            if matches!(&modal.subview, SettingsSubView::Confirm { action: pending, .. } if *pending == action)
    );
    if already_confirmed {
        return execute_confirm_action(state, action);
    }
    if let Some(Modal::Settings(modal)) = &mut state.modal {
        modal.subview = SettingsSubView::Confirm {
            action,
            message: message.to_owned(),
            pending: false,
        };
        Vec::new()
    } else {
        execute_confirm_action(state, action)
    }
}

fn sync_open_task_board_sort(state: &mut AppState, sort: TaskSort) {
    if let Some(panel) = state.task_board_panel_mut()
        && panel.sort != sort
    {
        panel.sort = sort;
        panel.selected = 0;
        panel.error = None;
    }
}

fn sync_open_task_board_children(state: &mut AppState, show_children: bool) {
    if let Some(panel) = state.task_board_panel_mut() {
        panel.show_children = show_children;
        panel.error = None;
    }
    let len = state.task_board_visible_keys().len();
    if let Some(panel) = state.task_board_panel_mut() {
        panel.selected = panel.selected.min(len.saturating_sub(1));
    }
}

pub fn apply_change(state: &mut AppState, change: SettingChange) -> Vec<Action> {
    let id = change.item_id.as_str();
    match (id, change.value) {
        ("general.send_behavior", SettingValue::Select(value)) => {
            if let Some(behavior) = parse_send_behavior(&value) {
                state.update_user_settings(|settings| {
                    settings.general.send_behavior = behavior;
                });
                state.status_message = format!("默认发送行为：{}", behavior.as_str());
            }
            Vec::new()
        }
        ("general.default_timeline_mode", SettingValue::Select(value))
            if matches!(value.as_str(), "all" | "conversation") =>
        {
            let mode = value.clone();
            state.update_user_settings(|settings| {
                settings.general.default_timeline_mode = mode;
            });
            state.status_message = format!("Timeline view: {}", state.timeline_mode.label());
            Vec::new()
        }
        ("general.sidebar_group_mode", SettingValue::Select(value))
            if matches!(value.as_str(), "status" | "project" | "host") =>
        {
            let mode = value.clone();
            state.update_user_settings(|settings| {
                settings.general.sidebar_group_mode = mode;
            });
            state.status_message = format!(
                "Sidebar grouped by {}",
                state.sidebar_group_mode.label()
            );
            Vec::new()
        }
        ("general.task_board_sort", SettingValue::Select(value))
            if matches!(value.as_str(), "recent" | "oldest") =>
        {
            let sort = if value == "oldest" {
                TaskSort::Oldest
            } else {
                TaskSort::Recent
            };
            let label = sort.label();
            state.update_user_settings(|settings| {
                settings.general.task_board_sort = value.clone();
            });
            sync_open_task_board_sort(state, sort);
            state.status_message = format!("任务排序：{label}");
            Vec::new()
        }
        ("general.task_board_show_children", SettingValue::Bool(value)) => {
            state.update_user_settings(|settings| {
                settings.general.task_board_show_children = value;
            });
            sync_open_task_board_children(state, value);
            Vec::new()
        }
        ("usage.show_status_badge", SettingValue::Bool(value)) => {
            state.update_user_settings(|settings| {
                settings.usage.show_status_badge = value;
            });
            state.status_message = format!(
                "底栏用量角标：{}",
                if value { "开启" } else { "关闭" }
            );
            Vec::new()
        }
        ("usage.display_as", SettingValue::Select(value)) => {
            if let Some(display_as) = parse_usage_display(&value) {
                state.update_user_settings(|settings| {
                    settings.usage.display_as = display_as.to_owned();
                });
            }
            Vec::new()
        }
        ("usage.manage_pins", SettingValue::Action) => state.open_usage_modal(),
        ("online.manage", SettingValue::Action) => {
            state.open_online_modal();
            Vec::new()
        }
        ("general.reset_settings", SettingValue::Action) => request_confirmation(
            state,
            SettingsConfirmAction::ResetLocalSettings,
            "确认重置所有本地设置？在线账号登录态将保留。",
        ),
        ("online.logout", SettingValue::Action) => {
            if state.online_active {
                request_confirmation(
                    state,
                    SettingsConfirmAction::LogoutOnline,
                    "确认退出在线服务登录？",
                )
            } else {
                Vec::new()
            }
        }
        ("settings.confirm" | "settings.confirm_accept", SettingValue::Action) => {
            let pending = match &state.modal {
                Some(Modal::Settings(modal)) => match &modal.subview {
                    SettingsSubView::Confirm { action, .. } => Some(*action),
                    _ => None,
                },
                _ => None,
            };
            pending
                .map(|action| execute_confirm_action(state, action))
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::{Host as OnlineHost, Snapshot as OnlineSnapshot};
    use crate::state::{InputMode, RpcRequest, SidebarGroupMode};
    use crate::state::timeline::TimelineMode;
    use crate::task_board::TaskSort;
    use crate::usage::UsageDisplayAs;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "ait-tui-behavior-{tag}-{}",
            uuid::Uuid::new_v4()
        ))
    }

    fn row_by_id<'a>(rows: &'a [SettingRowSpec], id: &str) -> &'a SettingRowSpec {
        rows.iter()
            .find(|row| row.id.as_str() == id)
            .unwrap_or_else(|| panic!("missing row {id}"))
    }

    fn select_value(change_id: &str, section: SettingsSectionId, value: &str) -> SettingChange {
        SettingChange {
            item_id: SettingItemId::new(change_id),
            section,
            value: SettingValue::Select(value.to_owned()),
        }
    }

    fn action_change(change_id: &str, section: SettingsSectionId) -> SettingChange {
        SettingChange {
            item_id: SettingItemId::new(change_id),
            section,
            value: SettingValue::Action,
        }
    }

    fn running_agent_state() -> AppState {
        use crate::client::protocol::AgentSnapshot;
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.agents = vec![AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            status: "running".to_owned(),
            title: Some("working".to_owned()),
            ..Default::default()
        }];
        state.selected_agent = Some("a1".to_owned());
        state
    }

    fn send_behavior_param(state: &mut AppState, ctrl_j: bool) -> Option<String> {
        state.composer.set_text("hello");
        let actions = if ctrl_j {
            state.queue_current_composer()
        } else {
            state.send_current_composer()
        };
        match actions.as_slice() {
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.message.send.request" =>
            {
                params
                    .get("activeTurnBehavior")
                    .and_then(|value| value.as_str())
                    .map(str::to_owned)
            }
            other => panic!("expected send request, got {other:?}"),
        }
    }

    #[test]
    fn general_rows_reflect_settings_and_usage_rows() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.settings.general.send_behavior = SendBehavior::Queue;
        state.settings.usage.show_status_badge = false;
        state.settings.usage.display_as = "remaining".to_owned();
        let rows = section_rows(&state, SettingsSectionId::General);
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        for expected in [
            "general.send_behavior",
            "general.default_timeline_mode",
            "general.sidebar_group_mode",
            "general.task_board_sort",
            "general.task_board_show_children",
            "usage.show_status_badge",
            "usage.display_as",
            "usage.manage_pins",
            "general.reset_settings",
        ] {
            assert!(ids.contains(&expected), "missing {expected} in {ids:?}");
        }
        assert!(matches!(
            &row_by_id(&rows, "general.send_behavior").control,
            SettingControl::Select { value_id, value_label, .. }
                if value_id == "queue" && value_label.contains("queue")
        ));
        assert!(matches!(
            &row_by_id(&rows, "usage.show_status_badge").control,
            SettingControl::Switch { value: false }
        ));
        assert!(matches!(
            &row_by_id(&rows, "usage.display_as").control,
            SettingControl::Select { value_id, .. } if value_id == "remaining"
        ));
        assert!(matches!(
            &row_by_id(&rows, "general.reset_settings").control,
            SettingControl::Action { destructive: true, .. }
        ));
    }

    #[test]
    fn general_select_and_switch_changes_apply_persist_and_sync_runtime() {
        let dir = temp_dir("general");
        let path = dir.join("settings.json");
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.init_user_settings_from_path(path.clone());

        let _ = apply_change(
            &mut state,
            select_value(
                "general.send_behavior",
                SettingsSectionId::General,
                "interrupt",
            ),
        );
        let _ = apply_change(
            &mut state,
            select_value(
                "general.default_timeline_mode",
                SettingsSectionId::General,
                "conversation",
            ),
        );
        let _ = apply_change(
            &mut state,
            select_value(
                "general.sidebar_group_mode",
                SettingsSectionId::General,
                "project",
            ),
        );
        let _ = apply_change(
            &mut state,
            select_value(
                "general.task_board_sort",
                SettingsSectionId::General,
                "oldest",
            ),
        );
        let _ = apply_change(
            &mut state,
            SettingChange {
                item_id: SettingItemId::from("general.task_board_show_children"),
                section: SettingsSectionId::General,
                value: SettingValue::Bool(false),
            },
        );
        let _ = apply_change(
            &mut state,
            SettingChange {
                item_id: SettingItemId::from("usage.show_status_badge"),
                section: SettingsSectionId::General,
                value: SettingValue::Bool(false),
            },
        );
        let _ = apply_change(
            &mut state,
            select_value("usage.display_as", SettingsSectionId::General, "remaining"),
        );

        assert_eq!(state.settings.general.send_behavior, SendBehavior::Interrupt);
        assert_eq!(state.timeline_mode, TimelineMode::Conversation);
        assert_eq!(state.sidebar_group_mode, SidebarGroupMode::Project);
        assert_eq!(state.settings.general.task_board_sort, "oldest");
        assert!(!state.settings.general.task_board_show_children);
        assert!(!state.settings.usage.show_status_badge);
        assert_eq!(state.usage.display_as, UsageDisplayAs::Remaining);
        assert!(state.settings_save_error.is_none());

        let loaded = crate::settings::load_settings(&path);
        assert_eq!(loaded.settings, state.settings);

        // Open task board inherits persisted sort/children preferences.
        state.open_task_board();
        let panel = state.task_board_panel().expect("task board panel");
        assert_eq!(panel.sort, TaskSort::Oldest);
        assert!(!panel.show_children);

        // Restart: a fresh state from the same file restores every preference.
        let mut restarted = AppState::new("ws://example.invalid".to_owned());
        restarted.init_user_settings_from_path(path.clone());
        assert_eq!(
            restarted.settings.general.send_behavior,
            SendBehavior::Interrupt
        );
        assert_eq!(restarted.timeline_mode, TimelineMode::Conversation);
        assert_eq!(restarted.sidebar_group_mode, SidebarGroupMode::Project);
        assert_eq!(restarted.settings.general.task_board_sort, "oldest");
        assert!(!restarted.settings.general.task_board_show_children);
        assert!(!restarted.settings.usage.show_status_badge);
        assert_eq!(restarted.usage.display_as, UsageDisplayAs::Remaining);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_select_values_are_ignored() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        let _ = apply_change(
            &mut state,
            select_value("general.send_behavior", SettingsSectionId::General, "bogus"),
        );
        let _ = apply_change(
            &mut state,
            select_value(
                "general.default_timeline_mode",
                SettingsSectionId::General,
                "bogus",
            ),
        );
        let _ = apply_change(
            &mut state,
            select_value(
                "general.sidebar_group_mode",
                SettingsSectionId::General,
                "bogus",
            ),
        );
        let _ = apply_change(
            &mut state,
            select_value("general.task_board_sort", SettingsSectionId::General, "bogus"),
        );
        let _ = apply_change(
            &mut state,
            select_value("usage.display_as", SettingsSectionId::General, "bogus"),
        );
        assert_eq!(state.settings, UserSettings::default());
    }

    #[test]
    fn send_behavior_three_states_and_ctrl_j_inversion() {
        // Default steer: Enter sends steer, Ctrl+J queues.
        let mut state = running_agent_state();
        assert_eq!(state.settings.general.send_behavior, SendBehavior::Steer);
        assert_eq!(send_behavior_param(&mut state, false).as_deref(), Some("steer"));
        assert_eq!(send_behavior_param(&mut state, true).as_deref(), Some("queue"));

        // Interrupt: Enter interrupts, Ctrl+J still queues.
        let _ = apply_change(
            &mut state,
            select_value(
                "general.send_behavior",
                SettingsSectionId::General,
                "interrupt",
            ),
        );
        assert_eq!(
            send_behavior_param(&mut state, false).as_deref(),
            Some("interrupt")
        );
        assert_eq!(send_behavior_param(&mut state, true).as_deref(), Some("queue"));

        // Queue: Enter queues, Ctrl+J reverses to steer.
        let _ = apply_change(
            &mut state,
            select_value("general.send_behavior", SettingsSectionId::General, "queue"),
        );
        assert_eq!(send_behavior_param(&mut state, false).as_deref(), Some("queue"));
        assert_eq!(send_behavior_param(&mut state, true).as_deref(), Some("steer"));

        // Idle agent: Enter sends without activeTurnBehavior (Ctrl+J too).
        state.agents[0].status = "idle".to_owned();
        assert_eq!(send_behavior_param(&mut state, false), None);
        assert_eq!(send_behavior_param(&mut state, true), None);
    }

    #[test]
    fn online_rows_summary_manage_and_confirm_logout() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.online_saved = crate::online::SavedEntry {
            mode: "cn".to_owned(),
            center: Some("https://aitapp.cn/api".to_owned()),
        };
        state.apply_online_snapshot(OnlineSnapshot {
            center: "https://aitapp.cn/api".to_owned(),
            name: "Alice".to_owned(),
            phase: OnlinePhase::Online,
            account_expires_at: Some("2027-01-01T00:00:00Z".to_owned()),
            hosts: vec![OnlineHost {
                host_id: "h1".to_owned(),
                name: "Build box".to_owned(),
                platform: Some("linux".to_owned()),
                node_id: Some("node-1".to_owned()),
                server_id: Some("srv-1".to_owned()),
                instance_id: Some("inst-1".to_owned()),
                app_version: Some("0.3.25".to_owned()),
                state: "online".to_owned(),
                features: Vec::new(),
            }],
            ..Default::default()
        });

        let rows = section_rows(&state, SettingsSectionId::OnlineService);
        assert!(matches!(
            &row_by_id(&rows, "online.account_summary").control,
            SettingControl::ReadOnly { value } if value.contains("Alice") && value.contains("已登录")
        ));
        assert!(matches!(
            &row_by_id(&rows, "online.expires_at").control,
            SettingControl::ReadOnly { value } if value == "2027-01-01T00:00:00Z"
        ));
        assert!(matches!(
            &row_by_id(&rows, "online.service_entry").control,
            SettingControl::ReadOnly { value } if value.contains("中国大陆") && value.contains("aitapp.cn")
        ));
        assert!(matches!(
            &row_by_id(&rows, "online.hosts_summary").control,
            SettingControl::ReadOnly { value } if value.contains("1 台在线 / 共 1 台")
        ));
        assert!(matches!(
            &row_by_id(&rows, "online.host.0").control,
            SettingControl::ReadOnly { value } if value.contains("Build box") && value.contains("0.3.25")
        ));

        // Manage opens the Online modal.
        let actions = apply_change(
            &mut state,
            action_change("online.manage", SettingsSectionId::OnlineService),
        );
        assert!(actions.is_empty());
        assert!(matches!(state.modal, Some(Modal::Online(_))));

        // Logout asks for confirmation first, then emits OnlineLogout.
        state.open_settings_modal();
        let actions = apply_change(
            &mut state,
            action_change("online.logout", SettingsSectionId::OnlineService),
        );
        assert!(actions.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal))
                if matches!(
                    modal.subview,
                    SettingsSubView::Confirm { action: SettingsConfirmAction::LogoutOnline, .. }
                )
        ));
        let actions = apply_change(
            &mut state,
            action_change("online.logout", SettingsSectionId::OnlineService),
        );
        assert!(matches!(actions.as_slice(), [Action::OnlineLogout]));
        assert!(!state.online_active);
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal)) if matches!(modal.subview, SettingsSubView::None)
        ));
        assert!(!row_by_id(
            &section_rows(&state, SettingsSectionId::OnlineService),
            "online.logout"
        )
        .enabled);
    }

    #[test]
    fn usage_manage_and_display_toggles_persist_bidirectionally() {
        let dir = temp_dir("usage");
        let path = dir.join("settings.json");
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.init_user_settings_from_path(path.clone());

        state.usage.list = Some(crate::usage::UsageListResult::from_value(&serde_json::json!({
            "fetchedAt": "2026-12-19T11:34:42Z",
            "providers": [{
                "providerId": "codex", "displayName": "Codex", "status": "available",
                "windows": [
                    {"id": "5h", "label": "5-hour", "shortLabel": "5h", "usedPct": 27.7},
                    {"id": "weekly", "label": "Weekly", "shortLabel": "wk", "usedPct": 43.0, "summary": true}
                ]
            }]
        })));
        state.open_usage_modal();
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char('t')));
        assert_eq!(state.usage.display_as, UsageDisplayAs::Remaining);
        assert_eq!(state.settings.usage.display_as, "remaining");

        // Default pins hold the weekly summary window; move to it, then the
        // first Space snapshots the default set minus the selected window.
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char('j')));
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char(' ')));
        assert_eq!(state.usage.pins, Some(Vec::new()));
        assert_eq!(state.settings.usage.pins, Some(Vec::new()));
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char(' ')));
        assert_eq!(state.settings.usage.pins.as_ref().map(Vec::len), Some(1));

        let loaded = crate::settings::load_settings(&path);
        assert_eq!(loaded.settings.usage.display_as, "remaining");
        assert_eq!(loaded.settings.usage.pins, state.settings.usage.pins);

        // Restart restores Usage display preference and pins.
        let mut restarted = AppState::new("ws://example.invalid".to_owned());
        restarted.init_user_settings_from_path(path.clone());
        assert_eq!(restarted.usage.display_as, UsageDisplayAs::Remaining);
        assert_eq!(restarted.usage.pins, state.settings.usage.pins);

        // Settings map action opens Usage modal; switching display/back also writes.
        restarted.modal = None;
        let _ = apply_change(
            &mut restarted,
            action_change("usage.manage_pins", SettingsSectionId::General),
        );
        assert!(matches!(restarted.modal, Some(Modal::Usage(_))));
        let _ = apply_change(
            &mut restarted,
            select_value("usage.display_as", SettingsSectionId::General, "used"),
        );
        assert_eq!(restarted.usage.display_as, UsageDisplayAs::Used);
        assert_eq!(
            crate::settings::load_settings(&path)
                .settings
                .usage
                .display_as,
            "used"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reset_settings_requires_confirmation_restores_defaults_and_keeps_online_session() {
        let dir = temp_dir("reset");
        let path = dir.join("settings.json");
        let online_session = dir.join("online-session.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&online_session, r#"{"token":"keep-me"}"#).unwrap();

        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.init_user_settings_from_path(path.clone());
        let _ = apply_change(
            &mut state,
            select_value(
                "general.default_timeline_mode",
                SettingsSectionId::General,
                "conversation",
            ),
        );
        let _ = apply_change(
            &mut state,
            select_value(
                "general.sidebar_group_mode",
                SettingsSectionId::General,
                "host",
            ),
        );
        let _ = apply_change(
            &mut state,
            select_value("usage.display_as", SettingsSectionId::General, "remaining"),
        );
        let _ = apply_change(
            &mut state,
            select_value("general.send_behavior", SettingsSectionId::General, "queue"),
        );
        state.update_user_settings(|settings| {
            settings.usage.pins = Some(vec![crate::usage::UsagePin {
                provider_id: "codex".to_owned(),
                window_id: "5h".to_owned(),
            }]);
        });
        assert_ne!(crate::settings::load_settings(&path).settings, UserSettings::default());

        state.open_settings_modal();
        let actions = apply_change(
            &mut state,
            action_change("general.reset_settings", SettingsSectionId::General),
        );
        assert!(actions.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal))
                if matches!(
                    modal.subview,
                    SettingsSubView::Confirm { action: SettingsConfirmAction::ResetLocalSettings, .. }
                )
        ));
        // Not reset until confirmed.
        assert_ne!(state.settings.general.send_behavior, SendBehavior::Steer);

        let actions = apply_change(
            &mut state,
            action_change("general.reset_settings", SettingsSectionId::General),
        );
        assert!(actions.is_empty());
        assert_eq!(state.settings, UserSettings::default());
        assert_eq!(state.sidebar_group_mode, SidebarGroupMode::Status);
        assert_eq!(state.timeline_mode, TimelineMode::All);
        assert_eq!(state.usage.display_as, UsageDisplayAs::Used);
        assert_eq!(state.usage.pins, None);
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal)) if matches!(modal.subview, SettingsSubView::None)
        ));
        assert_eq!(
            crate::settings::load_settings(&path).settings,
            UserSettings::default()
        );
        assert_eq!(
            std::fs::read_to_string(&online_session).unwrap(),
            r#"{"token":"keep-me"}"#
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sidebar_and_timeline_toggles_persist_and_reload() {
        let dir = temp_dir("nav");
        let path = dir.join("settings.json");
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.init_user_settings_from_path(path.clone());
        state.toggle_sidebar_group_mode();
        state.toggle_timeline_mode();
        assert_eq!(state.sidebar_group_mode, SidebarGroupMode::Project);
        assert_eq!(state.timeline_mode, TimelineMode::Conversation);
        assert_eq!(state.settings.general.sidebar_group_mode, "project");
        assert_eq!(state.settings.general.default_timeline_mode, "conversation");
        let loaded = crate::settings::load_settings(&path);
        assert_eq!(loaded.settings.general.sidebar_group_mode, "project");
        assert_eq!(loaded.settings.general.default_timeline_mode, "conversation");

        let mut restarted = AppState::new("ws://example.invalid".to_owned());
        restarted.init_user_settings_from_path(path.clone());
        assert_eq!(restarted.sidebar_group_mode, SidebarGroupMode::Project);
        assert_eq!(restarted.timeline_mode, TimelineMode::Conversation);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn task_board_toggles_persist_and_reopen_keeps_defaults() {
        let dir = temp_dir("board");
        let path = dir.join("settings.json");
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.init_user_settings_from_path(path.clone());
        state.open_task_board();
        state.task_board_toggle_sort();
        state.task_board_toggle_children();
        assert_eq!(state.settings.general.task_board_sort, "oldest");
        assert!(!state.settings.general.task_board_show_children);
        let loaded = crate::settings::load_settings(&path);
        assert_eq!(loaded.settings.general.task_board_sort, "oldest");
        assert!(!loaded.settings.general.task_board_show_children);

        state.close_task_board_panel();
        state.open_task_board();
        let panel = state.task_board_panel().unwrap();
        assert_eq!(panel.sort, TaskSort::Oldest);
        assert!(!panel.show_children);

        // Changing the settings row while the board is already open syncs it.
        let _ = apply_change(
            &mut state,
            select_value(
                "general.task_board_sort",
                SettingsSectionId::General,
                "recent",
            ),
        );
        let _ = apply_change(
            &mut state,
            SettingChange {
                item_id: SettingItemId::from("general.task_board_show_children"),
                section: SettingsSectionId::General,
                value: SettingValue::Bool(true),
            },
        );
        let panel = state.task_board_panel().unwrap();
        assert_eq!(panel.sort, TaskSort::Recent);
        assert!(panel.show_children);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn diagnostics_rows_show_local_environment_info() {
        let mut state = AppState::new("ws://example.invalid/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.25".to_owned(),
        };
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec!["workspace.list.request".to_owned(), "agent.list.request".to_owned()],
        );
        let rows = section_rows(&state, SettingsSectionId::Diagnostics);
        assert!(matches!(
            &row_by_id(&rows, "diagnostics.client_version").control,
            SettingControl::ReadOnly { value } if value.contains(env!("CARGO_PKG_VERSION"))
        ));
        assert!(matches!(
            &row_by_id(&rows, "diagnostics.connection_url").control,
            SettingControl::ReadOnly { value } if value == "ws://example.invalid/v1/ws"
        ));
        assert!(matches!(
            &row_by_id(&rows, "diagnostics.connection_status").control,
            SettingControl::ReadOnly { value } if value.contains("0.3.25")
        ));
        assert!(matches!(
            &row_by_id(&rows, "diagnostics.capabilities").control,
            SettingControl::ReadOnly { value } if value.contains("已协商 2 项")
        ));
        assert!(matches!(
            &row_by_id(&rows, "diagnostics.env").control,
            SettingControl::ReadOnly { value } if value.contains("TERM=") && value.contains("NO_COLOR=")
        ));
        assert!(
            matches!(
                &row_by_id(&rows, "diagnostics.settings_path").control,
                SettingControl::ReadOnly { value } if !value.is_empty()
            )
        );
    }

    #[test]
    fn about_lists_hosts_and_marks_version_mismatch() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.25".to_owned(),
        };
        state.hosts = vec![
            HostInfo {
                id: LOCAL_HOST_ID.to_owned(),
                label: "Local".to_owned(),
                server_id: "srv-local".to_owned(),
                version: Some("0.3.25".to_owned()),
            },
            HostInfo {
                id: "node-remote".to_owned(),
                label: "RemoteBox".to_owned(),
                server_id: "srv-remote".to_owned(),
                version: Some("0.3.21".to_owned()),
            },
            HostInfo {
                id: "node-unknown".to_owned(),
                label: "Pending".to_owned(),
                server_id: "srv-pending".to_owned(),
                version: None,
            },
        ];
        state.host_registry.set_capabilities(
            "node-remote",
            vec!["workspace.list.request".to_owned()],
        );
        let rows = section_rows(&state, SettingsSectionId::About);
        assert!(matches!(
            &row_by_id(&rows, "about.app_version").control,
            SettingControl::ReadOnly { value } if value.contains(env!("CARGO_PKG_VERSION"))
        ));
        assert!(matches!(
            &row_by_id(&rows, "about.host.local").control,
            SettingControl::ReadOnly { value } if value.contains("已连接") && value.contains("0.3.25")
        ));
        assert!(matches!(
            &row_by_id(&rows, "about.host.node-remote").control,
            SettingControl::ReadOnly { value } if value.contains("已连接") && value.contains("0.3.21")
        ));
        assert!(matches!(
            &row_by_id(&rows, "about.host.node-unknown").control,
            SettingControl::ReadOnly { value } if value.contains("在线（未连接）") && value.contains("版本未知")
        ));
        let mismatch = row_by_id(&rows, "about.version_mismatch");
        assert!(matches!(
            &mismatch.control,
            SettingControl::ReadOnly { value }
                if value.contains("版本不一致")
                    && value.contains("Local v0.3.25")
                    && value.contains("RemoteBox v0.3.21")
        ));

        // Matching versions hide the mismatch warning.
        state.hosts[1].version = Some("0.3.25".to_owned());
        let rows = section_rows(&state, SettingsSectionId::About);
        assert!(
            rows.iter()
                .all(|row| row.id.as_str() != "about.version_mismatch")
        );
    }

    #[test]
    fn disabling_status_badge_hides_bottom_right_render_and_persists() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let dir = temp_dir("badge");
        let path = dir.join("settings.json");
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.init_user_settings_from_path(path.clone());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.25".to_owned(),
        };
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec!["provider.usage.list.request".to_owned()],
        );
        state.usage.list = Some(crate::usage::UsageListResult::from_value(
            &serde_json::json!({
                "fetchedAt": "2026-12-19T11:34:42Z",
                "providers": [{
                    "providerId": "codex", "displayName": "Codex", "status": "available",
                    "windows": [{"id": "5h", "label": "5h", "shortLabel": "5h", "usedPct": 27.7}]
                }]
            }),
        ));
        let footer = |state: &mut AppState| -> String {
            let backend = TestBackend::new(120, 24);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| crate::ui::draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            (0..120).map(|x| buffer[(x, 23)].symbol()).collect()
        };

        let shown = footer(&mut state);
        assert!(
            shown.contains("CO ") && shown.contains('⠃'),
            "badge should render by default: {shown:?}"
        );

        let _ = apply_change(
            &mut state,
            SettingChange {
                item_id: SettingItemId::from("usage.show_status_badge"),
                section: SettingsSectionId::General,
                value: SettingValue::Bool(false),
            },
        );
        let hidden = footer(&mut state);
        assert!(
            !hidden.contains("CO ") && !hidden.contains('⠃'),
            "badge should be hidden when disabled: {hidden:?}"
        );
        assert!(state.usage.list.is_some(), "quota data stays cached");
        assert!(
            !crate::settings::load_settings(&path)
                .settings
                .usage
                .show_status_badge
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compatibility_noop_without_modal_and_input_mode_unchanged() {
        // Confirmation helpers do not change input mode / focus.
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.mode = InputMode::Normal;
        let _ = apply_change(
            &mut state,
            action_change("general.reset_settings", SettingsSectionId::General),
        );
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(state.settings, UserSettings::default());
    }
}
