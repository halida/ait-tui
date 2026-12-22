use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use crate::client::LOCAL_HOST_ID;
use crate::client::protocol::{AgentSnapshot, ModelInfo, ModelsResult, ProviderInfo, Workspace};
use crate::schedules::{
    self, NewAgentConfig, ScheduleCadence, ScheduleDerivedState, ScheduleDraft, ScheduleSummary,
    ScheduleTarget,
};
use crate::ui::composer::Composer;

use super::{Action, AppState, Focus, HostInfo, InputMode, effective_host_id};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulePendingOp {
    Pause,
    Resume,
    RunNow,
    Delete,
}

impl SchedulePendingOp {
    pub fn method(self) -> &'static str {
        match self {
            Self::Pause => schedules::SCHEDULE_PAUSE_METHOD,
            Self::Resume => schedules::SCHEDULE_RESUME_METHOD,
            Self::RunNow => schedules::SCHEDULE_RUN_ONCE_METHOD,
            Self::Delete => schedules::SCHEDULE_DELETE_METHOD,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PendingScheduleOp {
    pub host_id: String,
    pub schedule_id: String,
    pub op: SchedulePendingOp,
}

#[derive(Debug, Clone, Default)]
pub struct HostSchedulesState {
    pub supported: bool,
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ScheduleDetailState {
    pub host_id: String,
    pub schedule_id: String,
    pub stored: Option<ScheduleSummary>,
    pub loading: bool,
    pub error: Option<String>,
    pub selected_run: usize,
    pub scroll: u16,
}

#[derive(Debug, Clone)]
pub struct ScheduleConfirmDelete {
    pub host_id: String,
    pub schedule_id: String,
    pub title: String,
    pub from_detail: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SchedulesView {
    #[default]
    List,
    Detail,
    Form,
    ConfirmDelete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CadenceFormKind {
    Once,
    Every,
    Cron,
}

impl CadenceFormKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Once => "单次执行",
            Self::Every => "固定间隔",
            Self::Cron => "日历 / Cron",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Once => Self::Every,
            Self::Every => Self::Cron,
            Self::Cron => Self::Once,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetFormKind {
    Agent,
    NewAgent,
}

impl TargetFormKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Agent => "已有 Agent",
            Self::NewAgent => "每次运行新建 Agent",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            Self::Agent => Self::NewAgent,
            Self::NewAgent => Self::Agent,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScheduleField {
    Host,
    Workspace,
    Name,
    Prompt,
    CadenceType,
    OnceAt,
    EveryValue,
    CronExpression,
    CronTimezone,
    TargetKind,
    Agent,
    Provider,
    Model,
    Cwd,
    MaxRuns,
    ExpiresAt,
    RunOnCreate,
}

impl ScheduleField {
    pub fn label(self) -> &'static str {
        match self {
            Self::Host => "主机",
            Self::Workspace => "工作区",
            Self::Name => "名称",
            Self::Prompt => "提示词",
            Self::CadenceType => "触发方式",
            Self::OnceAt => "触发时间",
            Self::EveryValue => "固定间隔",
            Self::CronExpression => "Cron 表达式",
            Self::CronTimezone => "IANA 时区",
            Self::TargetKind => "执行 Agent",
            Self::Agent => "选择 Agent",
            Self::Provider => "Provider",
            Self::Model => "Model",
            Self::Cwd => "工作目录",
            Self::MaxRuns => "最多运行次数",
            Self::ExpiresAt => "截止时间",
            Self::RunOnCreate => "创建后立即运行",
        }
    }

    pub fn is_text(self) -> bool {
        matches!(
            self,
            Self::Name
                | Self::Prompt
                | Self::OnceAt
                | Self::EveryValue
                | Self::CronExpression
                | Self::CronTimezone
                | Self::Cwd
                | Self::MaxRuns
                | Self::ExpiresAt
        )
    }
}

#[derive(Debug, Clone)]
pub struct ScheduleFormState {
    pub editing: Option<ScheduleSummary>,
    pub from_detail: bool,
    pub field: ScheduleField,
    pub hosts: Vec<HostInfo>,
    pub host_idx: usize,
    pub workspace_idx: usize,
    pub name: Composer,
    pub prompt: Composer,
    pub cadence_kind: CadenceFormKind,
    pub once_at: Composer,
    pub every_value: Composer,
    pub cron_expression: Composer,
    pub cron_timezone: Composer,
    pub target_kind: TargetFormKind,
    pub desired_agent: Option<String>,
    pub agent_idx: usize,
    pub provider_idx: usize,
    pub model_idx: usize,
    pub providers: Vec<ProviderInfo>,
    pub providers_loading: bool,
    pub models: Vec<ModelInfo>,
    pub models_loading: bool,
    pub models_provider: String,
    pub models_error: Option<String>,
    pub desired_provider: Option<String>,
    pub desired_model: Option<String>,
    pub base_config: Option<NewAgentConfig>,
    pub cwd: Composer,
    pub max_runs: Composer,
    pub expires_at: Composer,
    pub run_on_create: bool,
    pub errors: HashMap<ScheduleField, String>,
    pub error: Option<String>,
    pub pending: bool,
    pub scroll: u16,
    /// User scrolled the form manually (PageUp/PageDown/wheel); keep the offset
    /// instead of snapping back to the focused field on render.
    pub manual_scroll: bool,
}

impl Default for ScheduleFormState {
    fn default() -> Self {
        Self {
            editing: None,
            from_detail: false,
            field: ScheduleField::Workspace,
            hosts: Vec::new(),
            host_idx: 0,
            workspace_idx: 0,
            name: Composer::default(),
            prompt: Composer::default(),
            cadence_kind: CadenceFormKind::Cron,
            once_at: Composer::default(),
            every_value: Composer::default(),
            cron_expression: Composer::default(),
            cron_timezone: Composer::default(),
            target_kind: TargetFormKind::NewAgent,
            desired_agent: None,
            agent_idx: 0,
            provider_idx: 0,
            model_idx: 0,
            providers: Vec::new(),
            providers_loading: false,
            models: Vec::new(),
            models_loading: false,
            models_provider: String::new(),
            models_error: None,
            desired_provider: None,
            desired_model: None,
            base_config: None,
            cwd: Composer::default(),
            max_runs: Composer::default(),
            expires_at: Composer::default(),
            run_on_create: false,
            errors: HashMap::new(),
            error: None,
            pending: false,
            scroll: 0,
            manual_scroll: false,
        }
    }
}

impl ScheduleFormState {
    pub fn fields(&self) -> Vec<ScheduleField> {
        let editing = self.editing.is_some();
        let legacy_workspace = self
            .editing
            .as_ref()
            .is_some_and(|schedule| schedule.workspace_id.is_none());
        let mut fields = Vec::new();
        if !editing {
            fields.push(ScheduleField::Host);
        }
        if !editing || legacy_workspace {
            fields.push(ScheduleField::Workspace);
        }
        fields.push(ScheduleField::Name);
        fields.push(ScheduleField::Prompt);
        fields.push(ScheduleField::CadenceType);
        match self.cadence_kind {
            CadenceFormKind::Once => fields.push(ScheduleField::OnceAt),
            CadenceFormKind::Every => fields.push(ScheduleField::EveryValue),
            CadenceFormKind::Cron => {
                fields.push(ScheduleField::CronExpression);
                fields.push(ScheduleField::CronTimezone);
            }
        }
        fields.push(ScheduleField::TargetKind);
        match self.target_kind {
            TargetFormKind::Agent => fields.push(ScheduleField::Agent),
            TargetFormKind::NewAgent => {
                fields.push(ScheduleField::Provider);
                fields.push(ScheduleField::Model);
                fields.push(ScheduleField::Cwd);
            }
        }
        fields.push(ScheduleField::MaxRuns);
        fields.push(ScheduleField::ExpiresAt);
        if !editing {
            fields.push(ScheduleField::RunOnCreate);
        }
        fields
    }

    pub fn cycle_field(&mut self, backward: bool) {
        let fields = self.fields();
        let current = fields
            .iter()
            .position(|field| *field == self.field)
            .unwrap_or(0);
        let next = if backward {
            (current + fields.len() - 1) % fields.len()
        } else {
            (current + 1) % fields.len()
        };
        self.field = fields[next];
        self.manual_scroll = false;
        self.error = None;
    }

    pub fn selected_host_id(&self) -> String {
        self.hosts
            .get(self.host_idx)
            .map(|host| host.id.clone())
            .unwrap_or_else(|| LOCAL_HOST_ID.to_owned())
    }

    pub fn selected_host_label(&self) -> String {
        self.hosts
            .get(self.host_idx)
            .map(|host| host.label.clone())
            .unwrap_or_else(|| "Local".to_owned())
    }

    pub fn composer_for(&self, field: ScheduleField) -> Option<&Composer> {
        match field {
            ScheduleField::Name => Some(&self.name),
            ScheduleField::Prompt => Some(&self.prompt),
            ScheduleField::OnceAt => Some(&self.once_at),
            ScheduleField::EveryValue => Some(&self.every_value),
            ScheduleField::CronExpression => Some(&self.cron_expression),
            ScheduleField::CronTimezone => Some(&self.cron_timezone),
            ScheduleField::Cwd => Some(&self.cwd),
            ScheduleField::MaxRuns => Some(&self.max_runs),
            ScheduleField::ExpiresAt => Some(&self.expires_at),
            _ => None,
        }
    }

    pub fn active_composer_mut(&mut self) -> Option<&mut Composer> {
        match self.field {
            ScheduleField::Name => Some(&mut self.name),
            ScheduleField::Prompt => Some(&mut self.prompt),
            ScheduleField::OnceAt => Some(&mut self.once_at),
            ScheduleField::EveryValue => Some(&mut self.every_value),
            ScheduleField::CronExpression => Some(&mut self.cron_expression),
            ScheduleField::CronTimezone => Some(&mut self.cron_timezone),
            ScheduleField::Cwd => Some(&mut self.cwd),
            ScheduleField::MaxRuns => Some(&mut self.max_runs),
            ScheduleField::ExpiresAt => Some(&mut self.expires_at),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SchedulesModal {
    pub hosts: Vec<HostInfo>,
    /// 0 = all hosts, N = hosts[N - 1].
    pub host_filter: usize,
    pub host_states: HashMap<String, HostSchedulesState>,
    /// All loaded schedules merged across hosts (runs omitted).
    pub entries: Vec<ScheduleSummary>,
    pub selected: usize,
    pub ended_limit: usize,
    pub pending_ops: Vec<PendingScheduleOp>,
    pub view: SchedulesView,
    pub detail: Option<ScheduleDetailState>,
    pub confirm: Option<ScheduleConfirmDelete>,
    pub form: Option<ScheduleFormState>,
    pub error: Option<String>,
    pub scroll: u16,
}

impl SchedulesModal {
    pub fn selected_host_selection(&self) -> Option<String> {
        if self.host_filter == 0 {
            None
        } else {
            self.hosts
                .get(self.host_filter - 1)
                .map(|host| host.id.clone())
        }
    }

    pub fn show_host_in_rows(&self) -> bool {
        self.hosts.len() > 1 && self.host_filter == 0
    }

    pub fn host_label(&self, host_id: &str) -> String {
        let effective = effective_host_id(host_id);
        self.hosts
            .iter()
            .find(|host| host.id == effective)
            .map(|host| host.label.clone())
            .unwrap_or_else(|| effective.to_owned())
    }

    pub fn pending_for(&self, host_id: &str, schedule_id: &str) -> Option<SchedulePendingOp> {
        self.pending_ops
            .iter()
            .find(|pending| pending.host_id == host_id && pending.schedule_id == schedule_id)
            .map(|pending| pending.op)
    }

    pub fn mark_pending(&mut self, host_id: &str, schedule_id: &str, op: SchedulePendingOp) {
        if self.pending_for(host_id, schedule_id).is_none() {
            self.pending_ops.push(PendingScheduleOp {
                host_id: host_id.to_owned(),
                schedule_id: schedule_id.to_owned(),
                op,
            });
        }
    }

    pub fn take_pending_by_method(
        &mut self,
        host_id: &str,
        method: &str,
    ) -> Option<PendingScheduleOp> {
        let position = self
            .pending_ops
            .iter()
            .position(|pending| pending.host_id == host_id && pending.op.method() == method)?;
        Some(self.pending_ops.remove(position))
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedScheduleRow {
    pub host_id: String,
    pub schedule: ScheduleSummary,
    pub state: ScheduleDerivedState,
    pub title: String,
    pub target_label: String,
    pub provider: Option<String>,
    pub meta: String,
    pub pending: Option<SchedulePendingOp>,
}

impl AppState {
    pub fn supports_method_for_host(&self, host_id: &str, method: &str) -> bool {
        if effective_host_id(host_id) == LOCAL_HOST_ID {
            self.supports_method(method)
        } else {
            self.host_capabilities
                .get(host_id)
                .is_some_and(|caps| caps.iter().any(|item| item == method))
        }
    }

    pub fn agent_directory_loaded(&self, host_id: &str) -> bool {
        self.agents_loaded_hosts
            .contains(effective_host_id(host_id))
    }

    fn schedule_request_action(host_id: &str, method: &str, params: Value) -> Action {
        if host_id == LOCAL_HOST_ID {
            Action::Request {
                method: method.to_owned(),
                params,
            }
        } else {
            Action::RequestTo {
                host_id: host_id.to_owned(),
                method: method.to_owned(),
                params,
            }
        }
    }

    // -- Schedules modal ----------------------------------------------------

    pub fn toggle_schedules_panel(&mut self) -> Vec<Action> {
        if self.schedules_panel.is_some() {
            self.close_schedules_panel();
            Vec::new()
        } else {
            self.open_schedules_modal()
        }
    }

    pub fn open_schedules_modal(&mut self) -> Vec<Action> {
        self.bot_directory = None;
        self.history_panel = None;
        self.task_board_panel = None;
        self.sidebar_visible = true;
        self.focus = Focus::Sidebar;
        self.mode = InputMode::Normal;
        if self.schedules_panel.is_some() {
            return Vec::new();
        }
        let mut hosts = self.hosts.clone();
        if hosts.is_empty() {
            hosts.push(HostInfo {
                id: LOCAL_HOST_ID.to_owned(),
                label: "Local".to_owned(),
                server_id: self.local_server_id.clone(),
            });
        }
        let mut host_states = HashMap::new();
        for host in &hosts {
            host_states.insert(host.id.clone(), HostSchedulesState::default());
        }
        self.schedules_panel = Some(Box::new(SchedulesModal {
            hosts,
            host_filter: 0,
            host_states,
            entries: Vec::new(),
            selected: 0,
            ended_limit: 10,
            pending_ops: Vec::new(),
            view: SchedulesView::List,
            detail: None,
            confirm: None,
            form: None,
            error: None,
            scroll: 0,
        }));
        self.refresh_schedules_modal()
    }

    pub fn refresh_schedules_modal(&mut self) -> Vec<Action> {
        let Some(modal) = self.schedules_panel.as_ref() else {
            return Vec::new();
        };
        let hosts = modal.hosts.clone();
        let mut states = Vec::new();
        for host in hosts {
            let supported = !self.is_local_duplicate_host(&host.id)
                && self.supports_method_for_host(&host.id, schedules::SCHEDULE_LIST_METHOD);
            states.push((host.id, supported));
        }
        let mut requests = Vec::new();
        if let Some(modal) = self.schedules_panel.as_mut() {
            modal.error = None;
            let host_ids: HashSet<String> =
                modal.hosts.iter().map(|host| host.id.clone()).collect();
            modal
                .entries
                .retain(|entry| host_ids.contains(effective_host_id(&entry.host_id)));
            for (host_id, supported) in states {
                let state = modal.host_states.entry(host_id.clone()).or_default();
                state.supported = supported;
                state.loading = supported;
                state.error = None;
                if supported {
                    requests.push(Self::schedule_request_action(
                        &host_id,
                        schedules::SCHEDULE_LIST_METHOD,
                        json!({}),
                    ));
                }
            }
        }
        requests
    }

    pub fn cycle_schedule_host_filter(&mut self, forward: bool) -> Vec<Action> {
        let Some(modal) = self.schedules_panel.as_mut() else {
            return Vec::new();
        };
        let total = modal.hosts.len() + 1;
        modal.host_filter = if forward {
            (modal.host_filter + 1) % total
        } else {
            (modal.host_filter + total - 1) % total
        };
        modal.selected = 0;
        modal.scroll = 0;
        modal.ended_limit = 10;
        modal.detail = None;
        modal.confirm = None;
        modal.error = None;
        if modal.view != SchedulesView::Form {
            modal.view = SchedulesView::List;
        }
        Vec::new()
    }

    fn resolve_schedule_row(&self, schedule: &ScheduleSummary, now_ms: i64) -> ResolvedScheduleRow {
        let host_id = effective_host_id(&schedule.host_id).to_owned();
        let mut schedule = schedule.clone();
        schedule.host_id = host_id.clone();
        let agent = match &schedule.target {
            ScheduleTarget::Agent { agent_id } => self
                .agents
                .iter()
                .find(|agent| agent.id == *agent_id && effective_host_id(&agent.host_id) == host_id)
                .map(|agent| {
                    (
                        agent.title.as_deref().unwrap_or(""),
                        agent.provider.as_str(),
                    )
                }),
            ScheduleTarget::NewAgent { .. } => None,
        };
        let workspace_name = schedule.workspace_id.as_deref().and_then(|workspace_id| {
            self.workspaces
                .iter()
                .find(|workspace| {
                    workspace.id == workspace_id && effective_host_id(&workspace.host_id) == host_id
                })
                .map(|workspace| workspace.display_name().to_owned())
        });
        let project_name = match &schedule.target {
            ScheduleTarget::NewAgent { config } => config.cwd.as_deref().and_then(|cwd| {
                self.workspaces
                    .iter()
                    .find(|workspace| {
                        effective_host_id(&workspace.host_id) == host_id
                            && workspace.workspace_directory.trim() == cwd.trim()
                    })
                    .map(|workspace| workspace.project_label().to_owned())
            }),
            ScheduleTarget::Agent { .. } => None,
        };
        let state = schedules::derive_state(
            &schedule,
            now_ms,
            self.agent_directory_loaded(&host_id),
            |agent_id| {
                self.agents.iter().any(|agent| {
                    agent.id == agent_id && effective_host_id(&agent.host_id) == host_id
                })
            },
        );
        let target = schedules::resolve_target(
            &schedule,
            agent,
            workspace_name.as_deref(),
            project_name.as_deref(),
        );
        let (show_host, host_label, pending) = match self.schedules_panel.as_ref() {
            Some(modal) => (
                modal.show_host_in_rows(),
                modal.host_label(&host_id),
                modal.pending_for(&host_id, &schedule.id),
            ),
            _ => (false, self.host_label(&host_id), None),
        };
        let meta = schedules::format_meta(
            &schedule,
            state,
            now_ms,
            show_host.then_some(host_label.as_str()),
        );
        ResolvedScheduleRow {
            host_id,
            title: schedules::resolve_title(&schedule),
            target_label: target.label,
            provider: target.provider,
            state,
            meta,
            pending,
            schedule,
        }
    }

    pub fn schedule_sections(
        &self,
        now_ms: i64,
    ) -> (Vec<ResolvedScheduleRow>, Vec<ResolvedScheduleRow>) {
        let Some(modal) = self.schedules_panel.as_ref() else {
            return (Vec::new(), Vec::new());
        };
        let filter_host = modal.selected_host_selection();
        let mut runnable = Vec::new();
        let mut ended = Vec::new();
        for schedule in &modal.entries {
            let host_id = effective_host_id(&schedule.host_id);
            if filter_host.as_deref().is_some_and(|host| host != host_id) {
                continue;
            }
            let row = self.resolve_schedule_row(schedule, now_ms);
            if schedules::schedule_bucket(row.state) == schedules::ScheduleBucket::Runnable {
                runnable.push(row);
            } else {
                ended.push(row);
            }
        }
        runnable.sort_by(|a, b| {
            schedules::parse_iso_ms(&b.schedule.created_at)
                .unwrap_or(0)
                .cmp(&schedules::parse_iso_ms(&a.schedule.created_at).unwrap_or(0))
        });
        ended.sort_by(|a, b| {
            schedules::schedule_end_time(&b.schedule, b.state)
                .cmp(&schedules::schedule_end_time(&a.schedule, a.state))
                .then_with(|| a.host_id.cmp(&b.host_id))
                .then_with(|| a.schedule.id.cmp(&b.schedule.id))
        });
        (runnable, ended)
    }

    pub fn schedule_visible_rows(&self, now_ms: i64) -> Vec<ResolvedScheduleRow> {
        let limit = match self.schedules_panel.as_ref() {
            Some(modal) => modal.ended_limit,
            _ => 10,
        };
        let (runnable, ended) = self.schedule_sections(now_ms);
        let mut rows = runnable;
        rows.extend(ended.into_iter().take(limit));
        rows
    }

    pub fn selected_schedule_row(&self) -> Option<ResolvedScheduleRow> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let rows = self.schedule_visible_rows(now_ms);
        if rows.is_empty() {
            return None;
        }
        let index = match self.schedules_panel.as_ref() {
            Some(modal) => modal.selected.min(rows.len() - 1),
            _ => 0,
        };
        rows.into_iter().nth(index)
    }

    pub fn schedule_row_for_key(
        &self,
        host_id: &str,
        schedule_id: &str,
        now_ms: i64,
    ) -> Option<ResolvedScheduleRow> {
        let modal = self.schedules_panel.as_ref()?;
        if let Some(schedule) = modal
            .entries
            .iter()
            .find(|entry| effective_host_id(&entry.host_id) == host_id && entry.id == schedule_id)
            .cloned()
        {
            return Some(self.resolve_schedule_row(&schedule, now_ms));
        }
        modal
            .detail
            .as_ref()
            .filter(|detail| detail.host_id == host_id && detail.schedule_id == schedule_id)
            .and_then(|detail| detail.stored.clone())
            .map(|schedule| self.resolve_schedule_row(&schedule, now_ms))
    }

    fn current_schedule_action_row(&self, now_ms: i64) -> Option<ResolvedScheduleRow> {
        match self.schedules_panel.as_ref() {
            Some(modal) if modal.view == SchedulesView::Detail => {
                modal.detail.as_ref().and_then(|detail| {
                    self.schedule_row_for_key(&detail.host_id, &detail.schedule_id, now_ms)
                })
            }
            _ => self.selected_schedule_row(),
        }
    }

    pub fn move_schedule_selection(&mut self, delta: isize) {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let len = self.schedule_visible_rows(now_ms).len();
        if let Some(modal) = self.schedules_panel.as_mut() {
            if len == 0 {
                modal.selected = 0;
            } else {
                let current = modal.selected.min(len - 1) as isize;
                modal.selected = (current + delta).clamp(0, len as isize - 1) as usize;
            }
        }
    }

    pub fn load_more_schedules(&mut self) {
        if let Some(modal) = self.schedules_panel.as_mut() {
            modal.ended_limit = modal.ended_limit.saturating_add(10);
        }
    }

    pub fn schedules_handle_scroll(&mut self, delta: isize) {
        let view = self.schedules_panel.as_ref().map(|modal| modal.view);
        match view {
            Some(SchedulesView::Detail) => {
                self.scroll_schedule_detail(delta * 3);
            }
            Some(SchedulesView::List) => {
                self.move_schedule_selection(delta);
            }
            Some(SchedulesView::Form) => {
                if let Some(form) = self
                    .schedules_panel
                    .as_mut()
                    .and_then(|modal| modal.form.as_mut())
                {
                    form.manual_scroll = true;
                    let step = delta * 3;
                    form.scroll = if step < 0 {
                        form.scroll.saturating_sub((-step) as u16)
                    } else {
                        form.scroll.saturating_add(step as u16)
                    };
                }
            }
            _ => {}
        }
    }

    fn set_schedules_error(&mut self, message: &str) -> Vec<Action> {
        if let Some(modal) = self.schedules_panel.as_mut() {
            modal.error = Some(message.to_owned());
        }
        Vec::new()
    }

    pub fn toggle_selected_schedule_pause(&mut self) -> Vec<Action> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let Some(row) = self.current_schedule_action_row(now_ms) else {
            return self.set_schedules_error("请选择一个计划");
        };
        self.toggle_schedule_pause_for(&row.host_id, &row.schedule, row.state)
    }

    fn toggle_schedule_pause_for(
        &mut self,
        host_id: &str,
        schedule: &ScheduleSummary,
        state: ScheduleDerivedState,
    ) -> Vec<Action> {
        if !matches!(
            state,
            ScheduleDerivedState::Active | ScheduleDerivedState::Paused
        ) {
            return self.set_schedules_error("只能暂停或恢复进行中的计划");
        }
        let op = if schedule.status == "paused" {
            SchedulePendingOp::Resume
        } else {
            SchedulePendingOp::Pause
        };
        if !self.supports_method_for_host(host_id, op.method()) {
            return self.set_schedules_error("当前主机不支持此操作");
        }
        if let Some(modal) = self.schedules_panel.as_mut() {
            if modal.pending_for(host_id, &schedule.id).is_some() {
                return Vec::new();
            }
            modal.mark_pending(host_id, &schedule.id, op);
            modal.error = None;
        }
        self.status_message = match op {
            SchedulePendingOp::Pause => "正在暂停计划…",
            SchedulePendingOp::Resume => "正在恢复计划…",
            _ => "",
        }
        .to_owned();
        vec![Self::schedule_request_action(
            host_id,
            op.method(),
            json!({ "scheduleId": schedule.id }),
        )]
    }

    pub fn run_selected_schedule_now(&mut self) -> Vec<Action> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let Some(row) = self.current_schedule_action_row(now_ms) else {
            return self.set_schedules_error("请选择一个计划");
        };
        let host_id = row.host_id.clone();
        let schedule = row.schedule.clone();
        self.run_schedule_now_for(&host_id, &schedule, row.state)
    }

    fn run_schedule_now_for(
        &mut self,
        host_id: &str,
        schedule: &ScheduleSummary,
        state: ScheduleDerivedState,
    ) -> Vec<Action> {
        if !matches!(
            state,
            ScheduleDerivedState::Active | ScheduleDerivedState::Paused
        ) || !matches!(schedule.target, ScheduleTarget::NewAgent { .. })
        {
            return self.set_schedules_error("只有新建 Agent 且进行中的计划可以立即运行");
        }
        if !self.supports_method_for_host(host_id, schedules::SCHEDULE_RUN_ONCE_METHOD) {
            return self.set_schedules_error("当前主机不支持此操作");
        }
        if let Some(modal) = self.schedules_panel.as_mut() {
            if modal.pending_for(host_id, &schedule.id).is_some() {
                return Vec::new();
            }
            modal.mark_pending(host_id, &schedule.id, SchedulePendingOp::RunNow);
            modal.error = None;
        }
        self.status_message = "正在运行计划…".to_owned();
        vec![Self::schedule_request_action(
            host_id,
            schedules::SCHEDULE_RUN_ONCE_METHOD,
            json!({ "scheduleId": schedule.id }),
        )]
    }

    pub fn request_delete_selected_schedule(&mut self) -> Vec<Action> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let Some(row) = self.current_schedule_action_row(now_ms) else {
            return self.set_schedules_error("请选择一个计划");
        };
        let from_detail = matches!(
            self.schedules_panel.as_ref(),
            Some(modal) if modal.view == SchedulesView::Detail
        );
        self.open_delete_confirm(&row.host_id, &row.schedule.id, &row.title, from_detail);
        Vec::new()
    }

    fn open_delete_confirm(
        &mut self,
        host_id: &str,
        schedule_id: &str,
        title: &str,
        from_detail: bool,
    ) {
        if let Some(modal) = self.schedules_panel.as_mut() {
            if modal.pending_for(host_id, schedule_id).is_some() {
                return;
            }
            modal.confirm = Some(ScheduleConfirmDelete {
                host_id: host_id.to_owned(),
                schedule_id: schedule_id.to_owned(),
                title: title.to_owned(),
                from_detail,
            });
            modal.view = SchedulesView::ConfirmDelete;
            modal.error = None;
        }
    }

    pub fn cancel_schedule_delete(&mut self) {
        if let Some(modal) = self.schedules_panel.as_mut() {
            let from_detail = modal
                .confirm
                .take()
                .is_some_and(|confirm| confirm.from_detail);
            modal.error = None;
            if from_detail && modal.detail.is_some() {
                modal.view = SchedulesView::Detail;
            } else {
                modal.view = SchedulesView::List;
            }
        }
    }

    pub fn confirm_schedule_delete(&mut self) -> Vec<Action> {
        let Some(modal) = self.schedules_panel.as_ref() else {
            return Vec::new();
        };
        let Some(confirm) = modal.confirm.clone() else {
            return Vec::new();
        };
        if modal
            .pending_for(&confirm.host_id, &confirm.schedule_id)
            .is_some()
        {
            return Vec::new();
        }
        if !self.supports_method_for_host(&confirm.host_id, schedules::SCHEDULE_DELETE_METHOD) {
            return self.set_schedules_error("当前主机不支持删除计划");
        }
        if let Some(modal) = self.schedules_panel.as_mut() {
            modal.mark_pending(
                &confirm.host_id,
                &confirm.schedule_id,
                SchedulePendingOp::Delete,
            );
            modal.error = None;
        }
        self.status_message = "正在删除计划…".to_owned();
        vec![Self::schedule_request_action(
            &confirm.host_id,
            schedules::SCHEDULE_DELETE_METHOD,
            json!({ "scheduleId": confirm.schedule_id }),
        )]
    }

    pub fn open_schedule_detail(&mut self) -> Vec<Action> {
        let Some(row) = self.selected_schedule_row() else {
            return self.set_schedules_error("请选择一个计划");
        };
        let host_id = row.host_id.clone();
        let schedule_id = row.schedule.id.clone();
        let supported = self.supports_method_for_host(&host_id, schedules::SCHEDULE_INSPECT_METHOD);
        if let Some(modal) = self.schedules_panel.as_mut() {
            modal.detail = Some(ScheduleDetailState {
                host_id: host_id.clone(),
                schedule_id: schedule_id.clone(),
                stored: Some(row.schedule.without_runs()),
                loading: supported,
                error: (!supported).then(|| "当前主机不支持查看计划详情".to_owned()),
                ..Default::default()
            });
            modal.view = SchedulesView::Detail;
            modal.confirm = None;
            modal.error = None;
        }
        if supported {
            vec![Self::schedule_request_action(
                &host_id,
                schedules::SCHEDULE_INSPECT_METHOD,
                json!({ "scheduleId": schedule_id }),
            )]
        } else {
            Vec::new()
        }
    }

    pub fn refresh_schedule_detail(&mut self) -> Vec<Action> {
        let Some(modal) = self.schedules_panel.as_ref() else {
            return Vec::new();
        };
        let Some(detail) = &modal.detail else {
            return Vec::new();
        };
        let host_id = detail.host_id.clone();
        let schedule_id = detail.schedule_id.clone();
        if !self.supports_method_for_host(&host_id, schedules::SCHEDULE_INSPECT_METHOD) {
            return self.set_schedules_error("当前主机不支持查看计划详情");
        }
        if let Some(modal) = self.schedules_panel.as_mut() {
            if let Some(detail) = &mut modal.detail {
                detail.loading = true;
                detail.error = None;
            }
            modal.error = None;
        }
        vec![Self::schedule_request_action(
            &host_id,
            schedules::SCHEDULE_INSPECT_METHOD,
            json!({ "scheduleId": schedule_id }),
        )]
    }

    pub fn back_to_schedule_list(&mut self) {
        if let Some(modal) = self.schedules_panel.as_mut() {
            modal.view = SchedulesView::List;
            modal.detail = None;
            modal.confirm = None;
            modal.error = None;
        }
    }

    pub fn move_schedule_run_selection(&mut self, delta: isize) {
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(detail) = &mut modal.detail
        {
            let len = detail
                .stored
                .as_ref()
                .map(|schedule| schedule.runs.len())
                .unwrap_or(0);
            if len == 0 {
                detail.selected_run = 0;
            } else {
                let current = detail.selected_run.min(len - 1) as isize;
                detail.selected_run = (current + delta).clamp(0, len as isize - 1) as usize;
            }
            detail.scroll = 0;
        }
    }

    /// Scroll the schedule create/edit form by `delta` rows (PageUp/PageDown).
    pub fn scroll_schedule_form(&mut self, delta: isize) {
        if let Some(form) = self
            .schedules_panel
            .as_mut()
            .and_then(|modal| modal.form.as_mut())
        {
            form.manual_scroll = true;
            form.scroll = if delta < 0 {
                form.scroll
                    .saturating_sub(delta.unsigned_abs().min(u16::MAX as usize) as u16)
            } else {
                form.scroll
                    .saturating_add(delta.min(u16::MAX as isize) as u16)
            };
        }
    }

    pub fn scroll_schedule_detail(&mut self, delta: isize) {
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(detail) = &mut modal.detail
        {
            detail.scroll = if delta < 0 {
                detail
                    .scroll
                    .saturating_sub(delta.unsigned_abs().min(u16::MAX as usize) as u16)
            } else {
                detail
                    .scroll
                    .saturating_add(delta.min(u16::MAX as isize) as u16)
            };
        }
    }

    pub fn activate_selected_schedule_run(&mut self) -> Vec<Action> {
        let Some(modal) = self.schedules_panel.as_ref() else {
            return Vec::new();
        };
        let Some(detail) = &modal.detail else {
            return Vec::new();
        };
        let Some(run) = detail
            .stored
            .as_ref()
            .and_then(|schedule| schedule.runs.get(detail.selected_run))
        else {
            return self.set_schedules_error("该计划还没有运行记录");
        };
        let Some(agent_id) = run.agent_id.clone() else {
            return self.set_schedules_error("该运行记录没有关联 Agent");
        };
        let host_id = detail.host_id.clone();
        let found = self
            .agents
            .iter()
            .any(|agent| agent.id == agent_id && effective_host_id(&agent.host_id) == host_id);
        if !found {
            return self.set_schedules_error("该 Agent 已不可用");
        }
        self.mode = InputMode::Normal;
        self.focus = Focus::Timeline;
        self.select_agent(agent_id)
    }

    // -- Schedules handlers -------------------------------------------------

    pub(super) fn handle_schedule_list_result(&mut self, host_id: &str, result: &Value) {
        let parsed = schedules::ScheduleListPayload::from_value(result);
        let mut schedules = parsed.schedules;
        for schedule in &mut schedules {
            schedule.host_id = host_id.to_owned();
        }
        if let Some(modal) = self.schedules_panel.as_mut() {
            let state = modal.host_states.entry(host_id.to_owned()).or_default();
            state.supported = true;
            state.loading = false;
            state.loaded = true;
            if let Some(error) = parsed.error {
                state.error = Some(error);
                return;
            }
            state.error = None;
            modal
                .entries
                .retain(|entry| effective_host_id(&entry.host_id) != host_id);
            for schedule in schedules {
                modal.entries.push(schedule.without_runs());
            }
            modal.error = None;
        }
    }

    pub(super) fn handle_schedule_inspect_result(&mut self, host_id: &str, result: &Value) {
        let envelope = schedules::ScheduleEnvelope::from_value(result);
        let Some(modal) = self.schedules_panel.as_mut() else {
            return;
        };
        if let Some(error) = envelope.error {
            if let Some(detail) = &mut modal.detail {
                detail.loading = false;
                detail.error = Some(error);
            }
            return;
        }
        let Some(mut schedule) = envelope.schedule else {
            if let Some(detail) = &mut modal.detail {
                detail.loading = false;
                detail.error = Some("计划未返回".to_owned());
            }
            return;
        };
        schedule.host_id = host_id.to_owned();
        let summary = schedule.without_runs();
        if let Some(entry) = modal
            .entries
            .iter_mut()
            .find(|entry| effective_host_id(&entry.host_id) == host_id && entry.id == schedule.id)
        {
            *entry = summary;
        }
        if let Some(detail) = &mut modal.detail
            && detail.host_id == host_id
            && detail.schedule_id == schedule.id
        {
            let count = schedule.runs.len();
            detail.selected_run = detail.selected_run.min(count.saturating_sub(1));
            detail.stored = Some(schedule);
            detail.loading = false;
            detail.error = None;
        }
    }

    pub(super) fn handle_schedule_logs_result(&mut self, host_id: &str, result: &Value) {
        let parsed = schedules::ScheduleLogsPayload::from_value(result);
        if let Some(error) = parsed.error {
            if let Some(modal) = self.schedules_panel.as_mut()
                && let Some(detail) = &mut modal.detail
                && detail.host_id == host_id
            {
                detail.error = Some(error);
            }
            return;
        }
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(detail) = &mut modal.detail
            && detail.host_id == host_id
        {
            if let Some(stored) = &mut detail.stored {
                stored.runs = parsed.runs;
                let count = stored.runs.len();
                detail.selected_run = detail.selected_run.min(count.saturating_sub(1));
            }
            detail.loading = false;
            detail.error = None;
        }
    }

    pub(super) fn handle_schedule_mutation_result(
        &mut self,
        host_id: &str,
        method: &str,
        result: &Value,
    ) {
        let envelope = schedules::ScheduleEnvelope::from_value(result);
        if let Some(error) = envelope.error {
            self.handle_schedule_rpc_error(host_id, method, &error);
            self.status_message = format!("{method} failed: {error}");
            return;
        }
        let is_form_submit = method == schedules::SCHEDULE_CREATE_METHOD
            || method == schedules::SCHEDULE_UPDATE_METHOD;
        if is_form_submit {
            let Some(mut schedule) = envelope.schedule else {
                self.handle_schedule_rpc_error(host_id, method, "计划未返回");
                return;
            };
            schedule.host_id = host_id.to_owned();
            let summary = schedule.without_runs();
            let is_update = method == schedules::SCHEDULE_UPDATE_METHOD;
            let mut closed_form = false;
            if let Some(modal) = self.schedules_panel.as_mut() {
                if let Some(entry) = modal.entries.iter_mut().find(|entry| {
                    effective_host_id(&entry.host_id) == host_id && entry.id == schedule.id
                }) {
                    *entry = summary;
                } else {
                    modal.entries.push(summary);
                }
                let from_detail = modal.form.take().is_some_and(|form| {
                    closed_form = true;
                    form.from_detail
                });
                modal.error = None;
                if is_update {
                    let detail_matches = modal.detail.as_ref().is_some_and(|detail| {
                        detail.host_id == host_id && detail.schedule_id == schedule.id
                    });
                    if from_detail && detail_matches {
                        if let Some(detail) = &mut modal.detail {
                            let count = schedule.runs.len();
                            detail.selected_run = detail.selected_run.min(count.saturating_sub(1));
                            detail.stored = Some(schedule);
                            detail.loading = false;
                            detail.error = None;
                        }
                        modal.view = SchedulesView::Detail;
                    } else {
                        modal.detail = None;
                        modal.view = SchedulesView::List;
                    }
                } else {
                    modal.detail = None;
                    modal.view = SchedulesView::List;
                    modal.selected = 0;
                }
            }
            if closed_form {
                self.status_message = if is_update {
                    "已保存计划".to_owned()
                } else {
                    "已创建计划".to_owned()
                };
            }
            return;
        }

        let pending = match self.schedules_panel.as_mut() {
            Some(modal) => modal.take_pending_by_method(host_id, method),
            _ => None,
        };
        let Some(mut schedule) = envelope.schedule else {
            self.handle_schedule_rpc_error(host_id, method, "计划未返回");
            return;
        };
        schedule.host_id = host_id.to_owned();
        let summary = schedule.without_runs();
        if let Some(modal) = self.schedules_panel.as_mut() {
            if let Some(entry) = modal.entries.iter_mut().find(|entry| {
                effective_host_id(&entry.host_id) == host_id && entry.id == schedule.id
            }) {
                *entry = summary;
            } else {
                modal.entries.push(summary);
            }
            if let Some(detail) = &mut modal.detail
                && detail.host_id == host_id
                && detail.schedule_id == schedule.id
            {
                if method == schedules::SCHEDULE_RUN_ONCE_METHOD {
                    let count = schedule.runs.len();
                    detail.selected_run = detail.selected_run.min(count.saturating_sub(1));
                    detail.stored = Some(schedule);
                } else if let Some(stored) = &mut detail.stored {
                    let runs = std::mem::take(&mut stored.runs);
                    let mut merged = schedule.without_runs();
                    merged.runs = runs;
                    *stored = merged;
                }
            }
            modal.error = None;
            let _ = pending;
        }
        self.status_message = match method {
            schedules::SCHEDULE_PAUSE_METHOD => "已暂停计划",
            schedules::SCHEDULE_RESUME_METHOD => "已恢复计划",
            schedules::SCHEDULE_RUN_ONCE_METHOD => "已运行计划",
            _ => "",
        }
        .to_owned();
    }

    pub(super) fn handle_schedule_delete_result(&mut self, host_id: &str, result: &Value) {
        let payload = schedules::ScheduleDeletePayload::from_value(result);
        let mut removed = false;
        if let Some(modal) = self.schedules_panel.as_mut() {
            let pending = modal.take_pending_by_method(host_id, schedules::SCHEDULE_DELETE_METHOD);
            if let Some(error) = payload.error {
                modal.error = Some(error);
                return;
            }
            let Some(schedule_id) = payload
                .schedule_id
                .or_else(|| pending.map(|pending| pending.schedule_id))
            else {
                modal.error = Some("计划未返回".to_owned());
                return;
            };
            modal.entries.retain(|entry| {
                !(effective_host_id(&entry.host_id) == host_id && entry.id == schedule_id)
            });
            let detail_matches = modal.detail.as_ref().is_some_and(|detail| {
                detail.host_id == host_id && detail.schedule_id == schedule_id
            });
            modal.confirm = None;
            modal.error = None;
            if detail_matches {
                modal.detail = None;
                modal.view = SchedulesView::List;
            } else if modal.view == SchedulesView::ConfirmDelete {
                modal.view = SchedulesView::List;
            }
            removed = true;
        }
        if removed {
            self.status_message = "已删除计划".to_owned();
        }
    }

    pub(super) fn handle_schedule_rpc_error(&mut self, host_id: &str, method: &str, error: &str) {
        match method {
            schedules::SCHEDULE_INSPECT_METHOD => {
                if let Some(modal) = self.schedules_panel.as_mut()
                    && let Some(detail) = &mut modal.detail
                    && detail.host_id == host_id
                {
                    detail.loading = false;
                    detail.error = Some(error.to_owned());
                }
            }
            schedules::SCHEDULE_CREATE_METHOD | schedules::SCHEDULE_UPDATE_METHOD => {
                if let Some(modal) = self.schedules_panel.as_mut() {
                    if let Some(form) = &mut modal.form {
                        form.pending = false;
                        form.error = Some(format!("无法保存计划：{error}"));
                    } else {
                        modal.error = Some(error.to_owned());
                    }
                }
            }
            _ => {
                if let Some(modal) = self.schedules_panel.as_mut() {
                    modal.take_pending_by_method(host_id, method);
                    modal.error = Some(error.to_owned());
                }
            }
        }
    }

    // -- Schedule form ------------------------------------------------------

    fn form_workspaces_for(&self, host_id: &str) -> Vec<&Workspace> {
        self.workspaces
            .iter()
            .filter(|workspace| effective_host_id(&workspace.host_id) == host_id)
            .collect()
    }

    pub fn schedule_form_workspaces(&self, form: &ScheduleFormState) -> Vec<&Workspace> {
        self.form_workspaces_for(&form.selected_host_id())
    }

    pub fn schedule_form_selected_workspace(&self, form: &ScheduleFormState) -> Option<&Workspace> {
        let workspaces = self.schedule_form_workspaces(form);
        if workspaces.is_empty() {
            return None;
        }
        let index = form.workspace_idx.min(workspaces.len() - 1);
        Some(workspaces[index])
    }

    fn form_agent_options<'a>(
        &'a self,
        form: &ScheduleFormState,
        workspace_id: Option<&str>,
    ) -> Vec<&'a AgentSnapshot> {
        let host_id = form.selected_host_id();
        self.agents
            .iter()
            .filter(|agent| effective_host_id(&agent.host_id) == host_id)
            .filter(|agent| {
                workspace_id.is_none_or(|workspace_id| {
                    agent
                        .workspace_id
                        .as_deref()
                        .is_none_or(|id| id == workspace_id)
                })
            })
            .collect()
    }

    pub fn schedule_form_agent_options(&self, form: &ScheduleFormState) -> Vec<(String, String)> {
        let workspace_id = self
            .schedule_form_selected_workspace(form)
            .map(|workspace| workspace.id.clone());
        self.form_agent_options(form, workspace_id.as_deref())
            .into_iter()
            .map(|agent| (agent.id.clone(), agent.display_title()))
            .collect()
    }

    pub fn schedule_form_selected_agent(&self, form: &ScheduleFormState) -> Option<String> {
        let workspace_id = self
            .schedule_form_selected_workspace(form)
            .map(|workspace| workspace.id.clone());
        let agents = self.form_agent_options(form, workspace_id.as_deref());
        if let Some(desired) = form
            .desired_agent
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            return agents
                .iter()
                .any(|agent| agent.id == desired)
                .then(|| desired.to_owned());
        }
        if form.editing.is_some() {
            return None;
        }
        if agents.is_empty() {
            return None;
        }
        let index = form.agent_idx.min(agents.len() - 1);
        Some(agents[index].id.clone())
    }

    pub fn schedule_form_selected_provider(&self, form: &ScheduleFormState) -> Option<String> {
        if let Some(provider) = form
            .desired_provider
            .clone()
            .filter(|provider| !provider.trim().is_empty())
        {
            return Some(provider);
        }
        form.providers
            .get(form.provider_idx)
            .filter(|provider| provider.available)
            .map(|provider| provider.provider.clone())
    }

    pub fn schedule_form_selected_model(&self, form: &ScheduleFormState) -> Option<String> {
        if let Some(model) = form
            .desired_model
            .clone()
            .filter(|model| !model.trim().is_empty())
        {
            return Some(model);
        }
        if form.editing.is_some() {
            return None;
        }
        form.models
            .get(form.model_idx)
            .map(|model| model.id.clone())
    }

    fn schedule_form_provider_actions(&self, form: &ScheduleFormState) -> Vec<Action> {
        let host_id = form.selected_host_id();
        let mut actions = Vec::new();
        let can_list = self.supports_method_for_host(&host_id, "provider.available.list.request");
        if form.target_kind == TargetFormKind::NewAgent && form.providers_loading && can_list {
            actions.push(Self::schedule_request_action(
                &host_id,
                "provider.available.list.request",
                json!({}),
            ));
        }
        if form.target_kind == TargetFormKind::NewAgent
            && form.models_loading
            && !form.models_provider.is_empty()
            && self.supports_method_for_host(&host_id, "provider.models.list.request")
        {
            actions.push(Self::schedule_request_action(
                &host_id,
                "provider.models.list.request",
                json!({ "provider": form.models_provider }),
            ));
        }
        actions
    }

    fn apply_cached_models(&self, form: &mut ScheduleFormState) {
        if let Some(provider) = form.desired_provider.clone()
            && let Some(models) = self.provider_models_cache.get(&provider)
            && !models.is_empty()
        {
            form.models = models.clone();
            form.models_provider = provider;
            form.model_idx = form
                .desired_model
                .as_deref()
                .and_then(|id| form.models.iter().position(|model| model.id == id))
                .unwrap_or(0);
            if form.editing.is_none()
                && let Some(model) = form.models.get(form.model_idx)
            {
                form.desired_model = Some(model.id.clone());
            }
        }
    }

    pub fn open_schedule_create_form(&mut self) -> Vec<Action> {
        let Some(modal) = self.schedules_panel.as_ref() else {
            return Vec::new();
        };
        let mut hosts = modal.hosts.clone();
        if hosts.is_empty() {
            hosts.push(HostInfo {
                id: LOCAL_HOST_ID.to_owned(),
                label: "Local".to_owned(),
                server_id: self.local_server_id.clone(),
            });
        }
        let selected_filter = modal.selected_host_selection();
        let current_host = self
            .selected_workspace
            .as_deref()
            .map(|id| self.host_for_workspace(id));
        let host_idx = selected_filter
            .as_deref()
            .or(current_host.as_deref())
            .and_then(|host_id| hosts.iter().position(|host| host.id == host_id))
            .unwrap_or(0);
        let from_detail = modal.view == SchedulesView::Detail;
        let host_id = hosts[host_idx].id.clone();
        let workspaces = self.form_workspaces_for(&host_id);
        let workspace_idx = self
            .selected_workspace
            .as_deref()
            .and_then(|selected| workspaces.iter().position(|ws| ws.id == selected))
            .unwrap_or(0);
        let mut form = ScheduleFormState {
            hosts,
            host_idx,
            workspace_idx,
            from_detail,
            field: ScheduleField::Workspace,
            ..Default::default()
        };
        let next_hour = chrono::Utc::now() + chrono::Duration::hours(1);
        form.once_at.set_text(schedules::format_local_datetime(Some(
            &next_hour.to_rfc3339(),
        )));
        form.every_value.set_text("1h");
        form.cron_expression.set_text("0 9 * * *");
        form.cron_timezone.set_text("Asia/Shanghai");
        let selection = self
            .current_agent()
            .map(|agent| (agent.provider.clone(), agent.model.clone()))
            .filter(|(provider, _)| !provider.trim().is_empty())
            .or_else(|| self.last_agent_selection.clone());
        if let Some((provider, model)) = selection {
            form.desired_provider = Some(provider);
            form.desired_model = model;
        }
        self.apply_cached_models(&mut form);
        if let Some(workspace) =
            workspaces.get(workspace_idx.min(workspaces.len().saturating_sub(1)))
        {
            form.cwd.set_text(workspace.workspace_directory.clone());
        }
        let can_list = self.supports_method_for_host(&host_id, "provider.available.list.request");
        form.providers_loading = can_list;
        form.models_loading = form.desired_provider.is_some()
            && form.models.is_empty()
            && self.supports_method_for_host(&host_id, "provider.models.list.request");
        if let Some(provider) = form.desired_provider.clone()
            && form.models_loading
        {
            form.models_provider = provider;
        }
        let actions = self.schedule_form_provider_actions(&form);
        if let Some(modal) = self.schedules_panel.as_mut() {
            modal.form = Some(form);
            modal.view = SchedulesView::Form;
            modal.confirm = None;
            modal.error = None;
        }
        self.status_message = "新建计划".to_owned();
        actions
    }

    pub fn open_schedule_edit_form(&mut self) -> Vec<Action> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let Some(row) = self.current_schedule_action_row(now_ms) else {
            return self.set_schedules_error("请选择一个计划");
        };
        if row.pending.is_some() {
            return self.set_schedules_error("操作进行中，请稍候");
        }
        if !self.supports_method_for_host(&row.host_id, schedules::SCHEDULE_UPDATE_METHOD) {
            return self.set_schedules_error("当前主机不支持编辑计划");
        }
        let original = row.schedule.clone();
        let Some(modal) = self.schedules_panel.as_ref() else {
            return Vec::new();
        };
        let mut hosts = modal.hosts.clone();
        if hosts.is_empty() {
            hosts.push(HostInfo {
                id: row.host_id.clone(),
                label: self.host_label(&row.host_id),
                server_id: String::new(),
            });
        }
        let host_idx = hosts
            .iter()
            .position(|host| host.id == row.host_id)
            .unwrap_or(0);
        let from_detail = modal.view == SchedulesView::Detail;
        let workspaces = self.form_workspaces_for(&row.host_id);
        let workspace_idx = original
            .workspace_id
            .as_deref()
            .and_then(|id| workspaces.iter().position(|workspace| workspace.id == id))
            .unwrap_or(0);
        let mut form = ScheduleFormState {
            editing: Some(original.clone()),
            from_detail,
            hosts,
            host_idx,
            workspace_idx,
            ..Default::default()
        };
        form.field = if original.workspace_id.is_none() {
            ScheduleField::Workspace
        } else {
            ScheduleField::Name
        };
        if let Some(name) = original.name.as_deref() {
            form.name.set_text(name);
        }
        form.prompt.set_text(original.prompt.clone());
        match &original.cadence {
            ScheduleCadence::Once { at } => {
                form.cadence_kind = CadenceFormKind::Once;
                form.once_at
                    .set_text(schedules::format_local_input_for_edit(Some(at)));
            }
            ScheduleCadence::Every { every_ms } => {
                form.cadence_kind = CadenceFormKind::Every;
                form.every_value
                    .set_text(schedules::format_every_duration(*every_ms));
            }
            ScheduleCadence::Cron {
                expression,
                timezone,
            } => {
                form.cadence_kind = CadenceFormKind::Cron;
                form.cron_expression.set_text(expression.clone());
                form.cron_timezone
                    .set_text(timezone.clone().unwrap_or_default());
            }
        }
        match &original.target {
            ScheduleTarget::Agent { .. } => {
                form.target_kind = TargetFormKind::Agent;
                let workspace_id = workspaces
                    .get(workspace_idx.min(workspaces.len().saturating_sub(1)))
                    .map(|workspace| workspace.id.clone());
                let agents = self.form_agent_options(&form, workspace_id.as_deref());
                let agent_id = match &original.target {
                    ScheduleTarget::Agent { agent_id } => Some(agent_id.as_str()),
                    _ => None,
                };
                form.desired_agent = agent_id.map(str::to_owned);
                form.agent_idx = agent_id
                    .and_then(|id| agents.iter().position(|agent| agent.id == id))
                    .unwrap_or(0);
            }
            ScheduleTarget::NewAgent { config } => {
                form.target_kind = TargetFormKind::NewAgent;
                form.desired_provider = Some(config.provider.clone());
                form.desired_model = config.model.clone();
                form.base_config = Some(config.clone());
                // Preserve an unset cwd instead of silently rewriting it to the workspace directory.
                form.cwd.set_text(config.cwd.clone().unwrap_or_default());
            }
        }
        if let Some(max_runs) = original.max_runs {
            form.max_runs.set_text(max_runs.to_string());
        }
        if let Some(expires_at) = original.expires_at.as_deref() {
            form.expires_at
                .set_text(schedules::format_local_input_for_edit(Some(expires_at)));
        }
        self.apply_cached_models(&mut form);
        let can_list =
            self.supports_method_for_host(&row.host_id, "provider.available.list.request");
        form.providers_loading = form.target_kind == TargetFormKind::NewAgent && can_list;
        form.models_loading = form.target_kind == TargetFormKind::NewAgent
            && form.desired_provider.is_some()
            && form.models.is_empty()
            && self.supports_method_for_host(&row.host_id, "provider.models.list.request");
        if let Some(provider) = form.desired_provider.clone()
            && form.models_loading
        {
            form.models_provider = provider;
        }
        let actions = self.schedule_form_provider_actions(&form);
        if let Some(modal) = self.schedules_panel.as_mut() {
            modal.form = Some(form);
            modal.view = SchedulesView::Form;
            modal.confirm = None;
            modal.error = None;
        }
        self.status_message = "编辑计划".to_owned();
        actions
    }

    pub fn schedule_form_cycle_field(&mut self, backward: bool) {
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
        {
            form.cycle_field(backward);
        }
    }

    pub fn schedule_form_move_host(&mut self, delta: isize) -> Vec<Action> {
        let host_id = match self.schedules_panel.as_ref() {
            Some(modal) => {
                let Some(form) = &modal.form else {
                    return Vec::new();
                };
                if form.hosts.is_empty() {
                    return Vec::new();
                }
                let index = ((form.host_idx as isize + delta).rem_euclid(form.hosts.len() as isize))
                    as usize;
                let host_id = form.hosts[index].id.clone();
                Some(host_id)
            }
            _ => None,
        };
        let Some(host_id) = host_id else {
            return Vec::new();
        };
        let can_list = self.supports_method_for_host(&host_id, "provider.available.list.request");
        let can_models = self.supports_method_for_host(&host_id, "provider.models.list.request");
        let workspace_dir = {
            let workspaces = self.form_workspaces_for(&host_id);
            workspaces
                .first()
                .map(|workspace| workspace.workspace_directory.clone())
        };
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
        {
            let index =
                ((form.host_idx as isize + delta).rem_euclid(form.hosts.len() as isize)) as usize;
            form.host_idx = index;
            form.workspace_idx = 0;
            form.desired_agent = None;
            form.agent_idx = 0;
            form.errors.clear();
            form.error = None;
            if form.target_kind == TargetFormKind::NewAgent {
                if let Some(dir) = workspace_dir {
                    form.cwd.set_text(dir);
                }
                form.providers.clear();
                form.provider_idx = 0;
                form.models.clear();
                form.model_idx = 0;
                form.models_provider.clear();
                form.models_error = None;
                form.providers_loading = can_list;
                form.models_loading = form.desired_provider.is_some() && can_models;
                if form.models_loading
                    && let Some(provider) = form.desired_provider.clone()
                {
                    form.models_provider = provider;
                }
            }
        }
        match self.schedules_panel.as_ref() {
            Some(modal) => modal
                .form
                .as_ref()
                .map(|form| self.schedule_form_provider_actions(form))
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    pub fn schedule_form_move_workspace(&mut self, delta: isize) {
        let (host_id, len) = match self.schedules_panel.as_ref() {
            Some(modal) => {
                let Some(form) = &modal.form else {
                    return;
                };
                let host_id = form.selected_host_id();
                let len = self.form_workspaces_for(&host_id).len();
                (host_id, len)
            }
            _ => return,
        };
        if len == 0 {
            return;
        }
        let index = match self.schedules_panel.as_ref() {
            Some(modal) => {
                let Some(form) = &modal.form else {
                    return;
                };
                ((form.workspace_idx as isize + delta).rem_euclid(len as isize)) as usize
            }
            _ => return,
        };
        let dir = self
            .form_workspaces_for(&host_id)
            .get(index)
            .map(|workspace| workspace.workspace_directory.clone());
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
        {
            form.workspace_idx = index;
            form.desired_agent = None;
            form.agent_idx = 0;
            form.errors.clear();
            form.error = None;
            if form.target_kind == TargetFormKind::NewAgent
                && let Some(dir) = dir
            {
                form.cwd.set_text(dir);
            }
        }
    }

    pub fn schedule_form_cycle_cadence(&mut self, forward: bool) {
        let Some(modal) = self.schedules_panel.as_mut() else {
            return;
        };
        let Some(form) = &mut modal.form else {
            return;
        };
        form.cadence_kind = if forward {
            form.cadence_kind.next()
        } else {
            let next = form.cadence_kind.next();
            next.next()
        };
        if form.once_at.is_empty() {
            let next_hour = chrono::Utc::now() + chrono::Duration::hours(1);
            form.once_at.set_text(schedules::format_local_datetime(Some(
                &next_hour.to_rfc3339(),
            )));
        }
        if form.every_value.is_empty() {
            form.every_value.set_text("1h");
        }
        if form.cron_expression.is_empty() {
            form.cron_expression.set_text("0 9 * * *");
        }
        if form.cron_timezone.is_empty() {
            form.cron_timezone.set_text("Asia/Shanghai");
        }
        form.errors.clear();
        form.error = None;
    }

    pub fn schedule_form_toggle_target(&mut self) -> Vec<Action> {
        let host_id = match self.schedules_panel.as_mut() {
            Some(modal) => {
                let Some(form) = &mut modal.form else {
                    return Vec::new();
                };
                form.target_kind = form.target_kind.toggled();
                form.errors.clear();
                form.error = None;
                if form.target_kind == TargetFormKind::NewAgent
                    && form.providers.is_empty()
                    && !form.providers_loading
                {
                    form.providers_loading = true;
                }
                if form.target_kind == TargetFormKind::NewAgent
                    && let Some(provider) = form.desired_provider.clone()
                    && form.models.is_empty()
                    && !form.models_loading
                    && form.models_provider.is_empty()
                {
                    form.models_provider = provider;
                    form.models_loading = true;
                }
                form.selected_host_id()
            }
            _ => return Vec::new(),
        };
        let can_list = self.supports_method_for_host(&host_id, "provider.available.list.request");
        let can_models = self.supports_method_for_host(&host_id, "provider.models.list.request");
        let form_snapshot = match self.schedules_panel.as_ref() {
            Some(modal) => modal.form.clone(),
            _ => None,
        };
        let Some(mut form) = form_snapshot else {
            return Vec::new();
        };
        if !can_list {
            form.providers_loading = false;
        }
        if !can_models {
            form.models_loading = false;
        }
        let actions = self.schedule_form_provider_actions(&form);
        if let Some(modal) = self.schedules_panel.as_mut() {
            modal.form = Some(form);
        }
        actions
    }

    pub fn schedule_form_move_provider(&mut self, delta: isize) -> Vec<Action> {
        let host_id = match self.schedules_panel.as_ref() {
            Some(modal) => modal.form.as_ref().map(|form| form.selected_host_id()),
            _ => None,
        };
        let Some(host_id) = host_id else {
            return Vec::new();
        };
        let can_models = self.supports_method_for_host(&host_id, "provider.models.list.request");
        let provider = match self.schedules_panel.as_mut() {
            Some(modal) => {
                let Some(form) = &mut modal.form else {
                    return Vec::new();
                };
                if form.providers.is_empty() {
                    return Vec::new();
                }
                let len = form.providers.len();
                let start = form.provider_idx.min(len - 1);
                let mut chosen = None;
                for step in 1..=len {
                    let candidate = if delta < 0 {
                        (start + len - step % len) % len
                    } else {
                        (start + step) % len
                    };
                    if form.providers[candidate].available {
                        chosen = Some(candidate);
                        break;
                    }
                }
                let Some(chosen) = chosen else {
                    return Vec::new();
                };
                form.provider_idx = chosen;
                let provider = form.providers[form.provider_idx].provider.clone();
                form.desired_provider = Some(provider.clone());
                form.desired_model = None;
                form.models.clear();
                form.model_idx = 0;
                form.models_provider = provider.clone();
                form.models_error = None;
                form.errors.clear();
                form.error = None;
                form.models_loading = can_models;
                provider
            }
            _ => return Vec::new(),
        };
        if can_models {
            vec![Self::schedule_request_action(
                &host_id,
                "provider.models.list.request",
                json!({ "provider": provider }),
            )]
        } else {
            Vec::new()
        }
    }

    pub fn schedule_form_move_model(&mut self, delta: isize) {
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
        {
            if form.models.is_empty() {
                return;
            }
            let len = form.models.len() as isize;
            form.model_idx = (form.model_idx as isize + delta).rem_euclid(len) as usize;
            form.desired_model = form
                .models
                .get(form.model_idx)
                .map(|model| model.id.clone());
            form.errors.clear();
            form.error = None;
        }
    }

    pub fn schedule_form_move_agent(&mut self, delta: isize) {
        let workspace_id = match self.schedules_panel.as_ref() {
            Some(modal) => modal.form.as_ref().and_then(|form| {
                self.schedule_form_selected_workspace(form)
                    .map(|workspace| workspace.id.clone())
            }),
            _ => None,
        };
        let agent_ids: Vec<String> = match self.schedules_panel.as_ref() {
            Some(modal) => modal
                .form
                .as_ref()
                .map(|form| {
                    self.form_agent_options(form, workspace_id.as_deref())
                        .into_iter()
                        .map(|agent| agent.id.clone())
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        let len = agent_ids.len();
        if len == 0 {
            return;
        }
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
        {
            form.agent_idx = (form.agent_idx as isize + delta).rem_euclid(len as isize) as usize;
            form.desired_agent = agent_ids.get(form.agent_idx).cloned();
            form.errors.clear();
            form.error = None;
        }
    }

    pub fn schedule_form_toggle_run_on_create(&mut self) {
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
        {
            form.run_on_create = !form.run_on_create;
            form.errors.clear();
            form.error = None;
        }
    }

    pub fn schedule_form_advance_field(&mut self) {
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
            && form.field != ScheduleField::Prompt
        {
            form.cycle_field(false);
        }
    }

    pub fn schedule_form_paste(&mut self, text: &str) {
        let Some(modal) = self.schedules_panel.as_mut() else {
            return;
        };
        let Some(form) = &mut modal.form else {
            return;
        };
        if form.pending || !form.field.is_text() {
            return;
        }
        let is_prompt = form.field == ScheduleField::Prompt;
        if let Some(composer) = form.active_composer_mut() {
            if is_prompt {
                let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
                let cleaned: String = normalized
                    .chars()
                    .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
                    .collect();
                composer.insert_str(&cleaned);
            } else {
                let cleaned: String = text.chars().filter(|ch| !ch.is_control()).collect();
                composer.insert_str(&cleaned);
            }
        }
        let field = form.field;
        form.errors.remove(&field);
        form.error = None;
    }

    pub fn submit_schedule_form(&mut self) -> Vec<Action> {
        let Some(modal) = self.schedules_panel.as_ref() else {
            return Vec::new();
        };
        let Some(form) = &modal.form else {
            return Vec::new();
        };
        if form.pending {
            return Vec::new();
        }
        let field_order = form.fields();
        let host_id = form.selected_host_id();
        let editing = form.editing.clone();
        let mut errors = HashMap::new();
        let workspace_id = self
            .schedule_form_selected_workspace(form)
            .map(|workspace| workspace.id.clone())
            .or_else(|| {
                editing
                    .as_ref()
                    .and_then(|original| original.workspace_id.clone())
            })
            .unwrap_or_default();
        if workspace_id.is_empty() {
            errors.insert(ScheduleField::Workspace, "请选择工作区".to_owned());
        }
        let prompt = form.prompt.text().trim().to_owned();
        if prompt.is_empty() {
            errors.insert(ScheduleField::Prompt, "请输入提示词".to_owned());
        }
        let name = Some(form.name.text().trim().to_owned()).filter(|name| !name.is_empty());
        let original_once = editing
            .as_ref()
            .and_then(|original| match &original.cadence {
                ScheduleCadence::Once { at }
                    if schedules::format_local_input_for_edit(Some(at))
                        == form.once_at.text().trim() =>
                {
                    Some(ScheduleCadence::Once { at: at.clone() })
                }
                _ => None,
            });
        let cadence = match form.cadence_kind {
            CadenceFormKind::Once => match original_once {
                Some(cadence) => Some(cadence),
                None => match schedules::parse_local_datetime(form.once_at.text()) {
                    Ok(at) => Some(ScheduleCadence::Once { at }),
                    Err(error) => {
                        errors.insert(ScheduleField::OnceAt, error);
                        None
                    }
                },
            },
            CadenceFormKind::Every => {
                match schedules::parse_every_duration(form.every_value.text()) {
                    Ok(every_ms) => Some(ScheduleCadence::Every { every_ms }),
                    Err(error) => {
                        errors.insert(ScheduleField::EveryValue, error);
                        None
                    }
                }
            }
            CadenceFormKind::Cron => {
                let expression = form.cron_expression.text().trim().to_owned();
                let timezone = form.cron_timezone.text().trim().to_owned();
                let expression_ok = match schedules::validate_cron(&expression) {
                    Ok(()) => true,
                    Err(error) => {
                        errors.insert(ScheduleField::CronExpression, error);
                        false
                    }
                };
                let timezone_ok = match schedules::validate_timezone(&timezone) {
                    Ok(()) => true,
                    Err(error) => {
                        errors.insert(ScheduleField::CronTimezone, error);
                        false
                    }
                };
                if expression_ok && timezone_ok {
                    Some(ScheduleCadence::Cron {
                        expression,
                        timezone: Some(timezone).filter(|zone| !zone.is_empty()),
                    })
                } else {
                    None
                }
            }
        };
        let target = match form.target_kind {
            TargetFormKind::Agent => match self.schedule_form_selected_agent(form) {
                Some(agent_id) => Some(ScheduleTarget::Agent { agent_id }),
                None => {
                    errors.insert(ScheduleField::Agent, "请选择 Agent".to_owned());
                    None
                }
            },
            TargetFormKind::NewAgent => {
                let provider = self.schedule_form_selected_provider(form);
                match provider {
                    Some(provider) => {
                        let mut config = form.base_config.clone().unwrap_or_default();
                        config.provider = provider;
                        config.model = self
                            .schedule_form_selected_model(form)
                            .map(|model| model.trim().to_owned())
                            .filter(|model| !model.is_empty());
                        config.cwd =
                            Some(form.cwd.text().trim().to_owned()).filter(|cwd| !cwd.is_empty());
                        Some(ScheduleTarget::NewAgent { config })
                    }
                    None => {
                        errors.insert(ScheduleField::Provider, "请选择 Provider".to_owned());
                        None
                    }
                }
            }
        };
        let max_runs = match schedules::parse_max_runs(form.max_runs.text()) {
            Ok(value) => value,
            Err(error) => {
                errors.insert(ScheduleField::MaxRuns, error);
                None
            }
        };
        let expires_text = form.expires_at.text().trim().to_owned();
        let original_expires = editing.as_ref().and_then(|original| {
            original.expires_at.as_deref().and_then(|expires| {
                (schedules::format_local_input_for_edit(Some(expires)) == expires_text)
                    .then(|| expires.to_owned())
            })
        });
        let expires_at = if expires_text.is_empty() {
            None
        } else if let Some(expires) = original_expires {
            Some(expires)
        } else {
            match schedules::parse_local_datetime(&expires_text) {
                Ok(value) => Some(value),
                Err(error) => {
                    errors.insert(ScheduleField::ExpiresAt, error);
                    None
                }
            }
        };
        let run_on_create = form.run_on_create;
        if !errors.is_empty() {
            let first_field = field_order
                .iter()
                .copied()
                .find(|field| errors.contains_key(field))
                .or_else(|| errors.keys().next().copied())
                .unwrap_or(ScheduleField::Workspace);
            if let Some(modal) = self.schedules_panel.as_mut()
                && let Some(form) = &mut modal.form
            {
                form.errors = errors;
                form.field = first_field;
                form.error = None;
            }
            return Vec::new();
        }
        let (Some(cadence), Some(target)) = (cadence, target) else {
            return Vec::new();
        };
        let draft = ScheduleDraft {
            workspace_id,
            name,
            prompt,
            cadence,
            target,
            max_runs,
            expires_at,
            run_on_create,
        };
        let (method, params) = if let Some(original) = editing {
            match schedules::update_params(&original, &draft) {
                Ok(params) => (schedules::SCHEDULE_UPDATE_METHOD, params),
                Err(message) => {
                    if let Some(modal) = self.schedules_panel.as_mut()
                        && let Some(form) = &mut modal.form
                    {
                        form.error = Some(message);
                    }
                    return Vec::new();
                }
            }
        } else {
            (
                schedules::SCHEDULE_CREATE_METHOD,
                schedules::create_params(&draft),
            )
        };
        if !self.supports_method_for_host(&host_id, method) {
            if let Some(modal) = self.schedules_panel.as_mut()
                && let Some(form) = &mut modal.form
            {
                form.error = Some("当前主机不支持此操作".to_owned());
            }
            return Vec::new();
        }
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
        {
            form.pending = true;
            form.errors.clear();
            form.error = None;
        }
        self.status_message = if method == schedules::SCHEDULE_UPDATE_METHOD {
            "正在保存计划…".to_owned()
        } else {
            "正在创建计划…".to_owned()
        };
        vec![Self::schedule_request_action(&host_id, method, params)]
    }
}

impl AppState {
    pub(super) fn apply_schedule_provider_list(
        &mut self,
        host_id: &str,
        providers: Vec<ProviderInfo>,
    ) -> Vec<Action> {
        let host = effective_host_id(host_id);
        let mut schedule_model_request: Option<(String, String)> = None;
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
            && effective_host_id(&form.selected_host_id()) == host
        {
            form.providers = providers;
            form.providers_loading = false;
            let desired = form.desired_provider.clone();
            let chosen = desired
                .as_deref()
                .and_then(|name| {
                    form.providers
                        .iter()
                        .position(|p| p.provider == name && p.available)
                })
                .or_else(|| form.providers.iter().position(|p| p.available))
                .unwrap_or(0);
            form.provider_idx = chosen.min(form.providers.len().saturating_sub(1));
            let chosen_name = if form.editing.is_some() && desired.is_some() {
                desired.clone()
            } else {
                form.providers
                    .get(form.provider_idx)
                    .map(|provider| provider.provider.clone())
            };
            if chosen_name != form.desired_provider {
                form.desired_provider = chosen_name.clone();
                form.desired_model = None;
                form.models.clear();
                form.model_idx = 0;
                form.models_provider.clear();
                form.models_loading = false;
            }
            if let Some(provider) = chosen_name
                && (form.models_provider != provider || form.models.is_empty())
                && !form.models_loading
            {
                form.models_loading = true;
                form.models_error = None;
                form.models_provider = provider.clone();
                schedule_model_request = Some((form.selected_host_id(), provider));
            }
        }
        let mut actions = Vec::new();
        if let Some((host_id, provider)) = schedule_model_request {
            actions.push(Self::schedule_request_action(
                &host_id,
                "provider.models.list.request",
                json!({ "provider": provider }),
            ));
        }
        actions
    }

    pub(super) fn apply_schedule_models_result(
        &mut self,
        host_id: &str,
        parsed: &ModelsResult,
    ) {
        let host = effective_host_id(host_id);
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
            && effective_host_id(&form.selected_host_id()) == host
            && (form.models_provider == parsed.provider
                || form.desired_provider.as_deref() == Some(parsed.provider.as_str()))
        {
            form.models_loading = false;
            if let Some(error) = parsed.error.clone() {
                form.models_error = Some(error);
            } else {
                form.models = parsed.models.clone();
                let desired = form.desired_model.clone();
                let position = desired
                    .as_deref()
                    .and_then(|id| form.models.iter().position(|model| model.id == id));
                form.model_idx = position.unwrap_or(0);
                if (position.is_some() || form.editing.is_none())
                    && let Some(model) = form.models.get(form.model_idx)
                {
                    form.desired_model = Some(model.id.clone());
                }
            }
        }
    }

    pub(super) fn handle_schedule_provider_error(&mut self, host_id: &str, text: &str) {
        let host = effective_host_id(host_id);
        if let Some(modal) = self.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
            && effective_host_id(&form.selected_host_id()) == host
        {
            form.providers_loading = false;
            form.models_loading = false;
            form.models_error = Some(text.to_owned());
        }
    }

    pub(super) fn record_schedule_host_capabilities(&mut self, host_id: String, caps: Vec<String>) {
        self.host_capabilities.insert(host_id.clone(), caps);
        self.agents_loaded_hosts.remove(&host_id);
    }

    pub(super) fn clear_schedule_host_state(&mut self, host_id: &str) {
        self.host_capabilities.remove(host_id);
        self.agents_loaded_hosts.remove(host_id);
    }

    pub(super) fn mark_schedule_agents_loaded(&mut self, host_id: &str) {
        self.agents_loaded_hosts.insert(host_id.to_owned());
    }

    pub(super) fn maybe_refresh_schedules_on_event(
        &mut self,
        method: &str,
        params: &Value,
    ) -> Option<Vec<Action>> {
        // The daemon does not push schedule updates today; refresh when a
        // future build emits schedule events/notifications while the modal is open.
        let is_schedule_event = method.starts_with("schedule")
            || params
                .get("kind")
                .and_then(Value::as_str)
                .is_some_and(|kind| kind == "schedule_succeeded" || kind == "schedule_failed");
        if is_schedule_event && self.schedules_panel.is_some() {
            Some(self.refresh_schedules_modal())
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ClientEvent;
    use crate::state::ConnectionStatus;
    use serde_json::json;

    fn schedule_test_state() -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.21".to_owned(),
        };
        state.server_capabilities = schedules::SCHEDULE_METHODS
            .iter()
            .map(|method| (*method).to_owned())
            .chain([
                "provider.available.list.request".to_owned(),
                "provider.models.list.request".to_owned(),
            ])
            .collect();
        state
            .host_capabilities
            .insert(LOCAL_HOST_ID.to_owned(), state.server_capabilities.clone());
        state.workspaces.push(Workspace {
            id: "wks_1".to_owned(),
            project_id: "prj_1".to_owned(),
            name: "ait".to_owned(),
            title: Some("ait".to_owned()),
            project_display_name: "ait".to_owned(),
            workspace_directory: "/tmp/ait".to_owned(),
            status: "done".to_owned(),
            labels: vec![],
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "agent-1".to_owned(),
            provider: "codex".to_owned(),
            cwd: "/tmp/ait".to_owned(),
            workspace_id: Some("wks_1".to_owned()),
            model: Some("gpt-5".to_owned()),
            status: "idle".to_owned(),
            title: Some("fix-login-bug".to_owned()),
            ..Default::default()
        });
        state
    }

    fn schedule_json(id: &str, name: &str, extra: Value) -> Value {
        let mut value = json!({
            "id": id,
            "workspaceId": "wks_1",
            "name": name,
            "prompt": "总结今天的进展",
            "cadence": {"type": "cron", "expression": "0 9 * * *", "timezone": "Asia/Shanghai"},
            "target": {"type": "new-agent", "config": {
                "provider": "claude", "cwd": "/tmp/ait", "model": "sonnet"
            }},
            "status": "active",
            "createdAt": "2026-12-19T10:00:00Z",
            "updatedAt": "2026-12-19T10:00:00Z",
            "nextRunAt": "2099-12-20T01:00:00Z",
            "lastRunAt": null,
            "pausedAt": null,
            "expiresAt": null,
            "maxRuns": null
        });
        if let (Some(dst), Some(src)) = (value.as_object_mut(), extra.as_object()) {
            for (key, item) in src {
                dst.insert(key.clone(), item.clone());
            }
        }
        value
    }

    #[test]
    fn schedules_modal_lists_across_hosts_and_filters_by_host() {
        let mut state = schedule_test_state();
        state.hosts.push(HostInfo {
            id: "node-1".to_owned(),
            label: "t14".to_owned(),
            server_id: "srv-remote".to_owned(),
        });
        state.host_capabilities.insert(
            "node-1".to_owned(),
            schedules::SCHEDULE_METHODS
                .iter()
                .map(|method| (*method).to_owned())
                .collect(),
        );
        let actions = state.open_schedules_modal();
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            Action::Request { method, params }
                if method == schedules::SCHEDULE_LIST_METHOD && params == &json!({})
        ));
        assert!(matches!(
            &actions[1],
            Action::RequestTo { host_id, method, .. }
                if host_id == "node-1" && method == schedules::SCHEDULE_LIST_METHOD
        ));

        state.on_rpc_result(
            schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [
                schedule_json("s-local-1", "每日报告", json!({})),
                schedule_json("s-local-2", "周报", json!({"status": "paused"}))
            ], "error": null}),
        );
        state.on_rpc_result_for_host(
            schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [], "error": "remote down"}),
            "node-1",
        );
        let (runnable, _) =
            state.schedule_sections(schedules::parse_iso_ms("2026-12-19T12:00:00Z").unwrap());
        assert_eq!(runnable.len(), 2, "remote failure keeps local schedules");
        assert!(runnable[0].meta.starts_with("Local · "));
        {
            let Some(modal) = state.schedules_panel.as_ref() else {
                panic!("schedules modal open");
            };
            assert_eq!(
                modal
                    .host_states
                    .get("node-1")
                    .and_then(|h| h.error.as_deref()),
                Some("remote down")
            );
        }

        state.on_rpc_result_for_host(
            schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [
                schedule_json("s-remote-1", "远端任务", json!({"status": "completed"}))
            ], "error": null}),
            "node-1",
        );
        let (runnable, ended) =
            state.schedule_sections(schedules::parse_iso_ms("2026-12-19T12:00:00Z").unwrap());
        assert_eq!(runnable.len(), 2);
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].host_id, "node-1");
        assert!(ended[0].meta.starts_with("t14 · "));

        state.cycle_schedule_host_filter(true);
        let (runnable, ended) =
            state.schedule_sections(schedules::parse_iso_ms("2026-12-19T12:00:00Z").unwrap());
        assert_eq!(runnable.len(), 2);
        assert!(ended.is_empty());
        state.cycle_schedule_host_filter(true);
        let (runnable, ended) =
            state.schedule_sections(schedules::parse_iso_ms("2026-12-19T12:00:00Z").unwrap());
        assert!(runnable.is_empty());
        assert_eq!(ended.len(), 1);
        state.cycle_schedule_host_filter(true);
        let Some(modal) = state.schedules_panel.as_ref() else {
            panic!("schedules modal open");
        };
        assert_eq!(modal.host_filter, 0);
    }

    #[test]
    fn schedule_actions_update_local_list_and_handle_errors() {
        let mut state = schedule_test_state();
        state.open_schedules_modal();
        state.on_rpc_result(
            schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [
                schedule_json("s-1", "每日报告", json!({"createdAt": "2026-12-19T11:00:00Z"})),
                schedule_json("s-2", "旧任务", json!({
                    "createdAt": "2026-12-18T11:00:00Z",
                    "target": {"type": "agent", "agentId": "agent-1"}
                }))
            ], "error": null}),
        );
        // Newest created first; Space pauses the active schedule.
        let actions = state.toggle_selected_schedule_pause();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == schedules::SCHEDULE_PAUSE_METHOD && params["scheduleId"] == "s-1"
        ));
        state.on_rpc_result(
            schedules::SCHEDULE_PAUSE_METHOD,
            json!({
                "schedule": schedule_json("s-1", "每日报告", json!({
                    "createdAt": "2026-12-19T11:00:00Z",
                    "status": "paused"
                })),
                "error": null
            }),
        );
        {
            let Some(modal) = state.schedules_panel.as_ref() else {
                panic!("schedules modal open");
            };
            assert!(modal.pending_ops.is_empty());
            let entry = modal
                .entries
                .iter()
                .find(|entry| entry.id == "s-1")
                .expect("s-1");
            assert_eq!(entry.status, "paused");
        }
        // Paused new-agent schedules can still run now.
        let actions = state.run_selected_schedule_now();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == schedules::SCHEDULE_RUN_ONCE_METHOD && params["scheduleId"] == "s-1"
        ));
        state.on_rpc_result(
            schedules::SCHEDULE_RUN_ONCE_METHOD,
            json!({
                "schedule": schedule_json("s-1", "每日报告", json!({
                    "createdAt": "2026-12-19T11:00:00Z",
                    "status": "paused",
                    "runs": [{"id": "r1", "scheduledFor": "2026-12-19T11:30:00Z",
                              "startedAt": "2026-12-19T11:30:00Z", "endedAt": null,
                              "status": "running", "agentId": null, "output": null, "error": null}]
                })),
                "error": null
            }),
        );
        // Agent-target schedules only allow pause/resume, not run now.
        state.move_schedule_selection(1);
        let actions = state.run_selected_schedule_now();
        assert!(actions.is_empty());
        {
            let Some(modal) = state.schedules_panel.as_ref() else {
                panic!("schedules modal open");
            };
            assert!(modal.error.as_deref().is_some());
        }
        // Delete needs confirmation, then removes the entry on response.
        state.request_delete_selected_schedule();
        assert!(matches!(
            state.schedules_panel.as_ref(),
            Some(modal) if modal.view == SchedulesView::ConfirmDelete
        ));
        assert!(state.confirm_schedule_delete().iter().any(|action| matches!(
            action,
            Action::Request { method, params }
                if method == schedules::SCHEDULE_DELETE_METHOD && params["scheduleId"] == "s-2"
        )));
        state.on_rpc_result(
            schedules::SCHEDULE_DELETE_METHOD,
            json!({"scheduleId": "s-2", "error": null}),
        );
        {
            let Some(modal) = state.schedules_panel.as_ref() else {
                panic!("schedules modal open");
            };
            assert_eq!(modal.view, SchedulesView::List);
            assert!(modal.entries.iter().all(|entry| entry.id != "s-2"));
        }

        // RPC error envelope clears pending and surfaces in the modal footer.
        state.on_rpc_result(
            schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [schedule_json("s-3", "错误任务", json!({}))], "error": null}),
        );
        state.toggle_selected_schedule_pause();
        state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: schedules::SCHEDULE_PAUSE_METHOD.to_owned(),
            request_id: Some("req".to_owned()),
            code: "schedule_request_failed".to_owned(),
            message: "failed".to_owned(),
        });
        let Some(modal) = state.schedules_panel.as_ref() else {
            panic!("schedules modal open");
        };
        assert!(modal.pending_ops.is_empty());
        assert!(
            modal
                .error
                .as_deref()
                .is_some_and(|error| error.contains("failed"))
        );
    }

    #[test]
    fn schedule_forms_build_create_and_update_payloads() {
        let mut state = schedule_test_state();
        state.open_schedules_modal();
        state.on_rpc_result(
            schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [], "error": null}),
        );
        let actions = state.open_schedule_create_form();
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Request { method, .. } if method == "provider.available.list.request"
        )));
        {
            let Some(modal) = state.schedules_panel.as_mut() else {
                panic!("schedules modal open");
            };
            let Some(form) = &mut modal.form else {
                panic!("form open");
            };
            form.name.set_text("每日总结");
            form.prompt.set_text("总结今天的进展");
            form.cadence_kind = CadenceFormKind::Every;
            form.every_value.set_text("2h");
            form.target_kind = TargetFormKind::NewAgent;
            form.desired_provider = Some("claude".to_owned());
            form.desired_model = Some("sonnet".to_owned());
            form.providers.clear();
            form.models.clear();
            form.cwd.set_text("/tmp/ait");
            form.max_runs.set_text("5");
            form.expires_at.set_text("2026-12-31 10:00");
            form.run_on_create = true;
        }
        let actions = state.submit_schedule_form();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == schedules::SCHEDULE_CREATE_METHOD
                    && params["workspaceId"] == "wks_1"
                    && params["name"] == "每日总结"
                    && params["prompt"] == "总结今天的进展"
                    && params["cadence"] == json!({"type": "every", "everyMs": 7_200_000})
                    && params["target"]["type"] == "new-agent"
                    && params["target"]["config"]["provider"] == "claude"
                    && params["target"]["config"]["model"] == "sonnet"
                    && params["target"]["config"]["cwd"] == "/tmp/ait"
                    && params["maxRuns"] == 5
                    && params["runOnCreate"] == true
                    && params["expiresAt"].as_str().is_some()
        ));
        let created = schedule_json(
            "s-new",
            "每日总结",
            json!({
                "cadence": {"type": "every", "everyMs": 7_200_000},
                "maxRuns": 5,
                "expiresAt": "2026-12-31T02:00:00Z"
            }),
        );
        state.on_rpc_result(
            schedules::SCHEDULE_CREATE_METHOD,
            json!({"schedule": created, "error": null}),
        );
        {
            let Some(modal) = state.schedules_panel.as_ref() else {
                panic!("schedules modal open");
            };
            assert_eq!(modal.view, SchedulesView::List);
            assert!(modal.form.is_none());
            assert!(modal.entries.iter().any(|entry| entry.id == "s-new"));
        }
        // Edit prefills and submits only the changed field.
        let actions = state.open_schedule_edit_form();
        assert!(actions.iter().all(|action| !matches!(
            action,
            Action::Request { method, .. } if method == schedules::SCHEDULE_CREATE_METHOD
        )));
        state.schedule_form_cycle_field(false); // Name -> Prompt
        {
            let Some(modal) = state.schedules_panel.as_mut() else {
                panic!("schedules modal open");
            };
            let form = modal.form.as_mut().expect("edit form");
            assert_eq!(form.field, ScheduleField::Prompt);
            assert_eq!(form.every_value.text(), "2h");
            form.prompt.set_text("新的提示词");
        }
        let actions = state.submit_schedule_form();
        assert!(matches!(
            actions.as_slice(),
            [Action::Request { method, params }]
                if method == schedules::SCHEDULE_UPDATE_METHOD
                    && params["scheduleId"] == "s-new"
                    && params["prompt"] == "新的提示词"
                    && params.get("name").is_none()
                    && params.get("cadence").is_none()
                    && params.get("maxRuns").is_none()
        ));
        let updated = schedule_json(
            "s-new",
            "每日总结",
            json!({
                "prompt": "新的提示词",
                "cadence": {"type": "every", "everyMs": 7_200_000},
                "maxRuns": 5,
                "expiresAt": "2026-12-31T02:00:00Z"
            }),
        );
        state.on_rpc_result(
            schedules::SCHEDULE_UPDATE_METHOD,
            json!({"schedule": updated, "error": null}),
        );
        let Some(modal) = state.schedules_panel.as_ref() else {
            panic!("schedules modal open");
        };
        assert!(modal.form.is_none());
        let entry = modal
            .entries
            .iter()
            .find(|entry| entry.id == "s-new")
            .expect("updated entry");
        assert_eq!(entry.prompt, "新的提示词");

        // Validation flags fields instead of sending a request.
        state.open_schedule_create_form();
        {
            let Some(modal) = state.schedules_panel.as_mut() else {
                panic!("schedules modal open");
            };
            let form = modal.form.as_mut().expect("create form");
            form.prompt.set_text("");
            form.cadence_kind = CadenceFormKind::Every;
            form.every_value.set_text("");
        }
        let actions = state.submit_schedule_form();
        assert!(actions.is_empty());
        let Some(modal) = state.schedules_panel.as_ref() else {
            panic!("schedules modal open");
        };
        let form = modal.form.as_ref().expect("create form");
        assert!(form.errors.contains_key(&ScheduleField::Prompt));
        assert!(form.errors.contains_key(&ScheduleField::EveryValue));
    }

    #[test]
    fn editing_schedule_preserves_unset_model_cwd_and_missing_agent() {
        let mut state = schedule_test_state();
        state.provider_models_cache.insert(
            "claude".to_owned(),
            vec![ModelInfo {
                id: "sonnet".to_owned(),
                label: "Sonnet".to_owned(),
                thinking_options: vec![],
            }],
        );
        state.open_schedules_modal();
        state.on_rpc_result(
            schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [
                schedule_json("s-unset", "未设置", json!({
                    "target": {"type": "new-agent", "config": {"provider": "claude"}}
                }))
            ], "error": null}),
        );
        let _ = state.open_schedule_edit_form();
        {
            let modal = state.schedules_panel.as_ref().unwrap();
            let form = modal.form.as_ref().expect("edit form");
            assert!(form.cwd.is_empty(), "unset cwd must stay empty");
            assert_eq!(
                form.desired_model, None,
                "unset model must not backfill item 0"
            );
        }
        if let Some(modal) = state.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
        {
            form.prompt.set_text("改提示词");
        }
        let actions = state.submit_schedule_form();
        assert!(
            matches!(
                actions.as_slice(),
                [Action::Request { method, params }]
                    if method == schedules::SCHEDULE_UPDATE_METHOD
                        && params["prompt"] == "改提示词"
                        && params.get("newAgentConfig").is_none()
            ),
            "unexpected update params: {actions:?}"
        );

        // Missing original Agent target must error instead of backfilling option 0.
        let mut missing = schedule_test_state();
        missing.open_schedules_modal();
        missing.on_rpc_result(
            schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [
                schedule_json("s-missing", "缺失 Agent", json!({
                    "target": {"type": "agent", "agentId": "gone-agent"}
                }))
            ], "error": null}),
        );
        let _ = missing.open_schedule_edit_form();
        let actions = missing.submit_schedule_form();
        assert!(actions.is_empty());
        let form = missing
            .schedules_panel
            .as_ref()
            .and_then(|modal| modal.form.as_ref())
            .expect("edit form");
        assert!(form.errors.contains_key(&ScheduleField::Agent));
    }

    #[test]
    fn schedule_form_invalid_timezone_preserves_entered_state() {
        let mut state = schedule_test_state();
        state.open_schedules_modal();
        state.on_rpc_result(
            schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [], "error": null}),
        );
        let _ = state.open_schedule_create_form();
        if let Some(modal) = state.schedules_panel.as_mut()
            && let Some(form) = &mut modal.form
        {
            form.name.set_text("保留状态");
            form.prompt.set_text("do work");
            form.cadence_kind = CadenceFormKind::Cron;
            form.cron_expression.set_text("0 9 * * *");
            form.cron_timezone.set_text("Mars/Olympus");
            form.desired_provider = Some("codex".to_owned());
        }
        let actions = state.submit_schedule_form();
        assert!(actions.is_empty());
        let modal = state.schedules_panel.as_ref().unwrap();
        assert_eq!(modal.view, SchedulesView::Form);
        let form = modal.form.as_ref().expect("form stays open");
        assert!(!form.pending);
        assert!(form.errors.contains_key(&ScheduleField::CronTimezone));
        assert_eq!(form.name.text(), "保留状态");
        assert_eq!(form.prompt.text(), "do work");
        assert_eq!(form.cron_expression.text(), "0 9 * * *");
        assert_eq!(form.cron_timezone.text(), "Mars/Olympus");
    }

}
