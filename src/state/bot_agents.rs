use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::bot::{
    BOT_AGENT_CONFIGS_FEATURE, BOT_PERMISSIONS_UPDATE_METHOD, BotAgentConfig, BotAgentFeatureValue,
    BotView, MAX_BOT_AGENT_CONFIGS, PROVIDER_FEATURES_LIST_METHOD, PROVIDER_MODES_LIST_METHOD,
};
use crate::client::LOCAL_HOST_ID;
use crate::client::protocol::{
    FeaturesResult, ModelInfo, ModelsResult, ModesResult, ProviderFeatureInfo, ProviderFeatureKind,
    ProviderInfo, ProviderModeInfo, SelectOption,
};

use super::{Action, AppState, BotModal, BotPane};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BotAgentConfigField {
    #[default]
    Provider,
    Model,
    Thinking,
    Mode,
    Feature(usize),
}

#[derive(Debug, Clone, Default)]
pub struct BotAgentConfigEditor {
    /// `None` when adding a new config, `Some(idx)` when editing an existing entry.
    pub edit_index: Option<usize>,
    pub field: BotAgentConfigField,
    pub providers: Vec<ProviderInfo>,
    pub providers_loading: bool,
    pub provider_idx: usize,
    pub desired_provider: String,
    pub models: Vec<ModelInfo>,
    pub models_loading: bool,
    pub model_idx: usize,
    pub desired_model: String,
    pub modes: Vec<ProviderModeInfo>,
    pub modes_loading: bool,
    pub mode_idx: usize,
    pub desired_mode_id: String,
    pub thinking_idx: usize,
    pub desired_thinking_id: Option<String>,
    pub features: Vec<ProviderFeatureInfo>,
    pub features_loading: bool,
    pub features_loaded: bool,
    pub features_error: Option<String>,
    pub feature_values: BTreeMap<String, BotAgentFeatureValue>,
    pub error: Option<String>,
}

impl BotAgentConfigEditor {
    pub fn for_add() -> Self {
        Self {
            providers_loading: true,
            ..Default::default()
        }
    }

    pub fn for_edit(index: usize, config: &BotAgentConfig) -> Self {
        Self {
            edit_index: Some(index),
            providers_loading: true,
            desired_provider: config.provider.clone(),
            desired_model: config.model.clone(),
            desired_mode_id: config.mode_id.clone(),
            desired_thinking_id: config.thinking_option_id.clone(),
            feature_values: config.feature_values.clone(),
            ..Default::default()
        }
    }

    pub fn selected_provider(&self) -> Option<&ProviderInfo> {
        self.providers
            .get(self.provider_idx)
            .filter(|provider| provider.available)
    }

    pub fn selected_model(&self) -> Option<&ModelInfo> {
        self.models.get(self.model_idx)
    }

    pub fn selected_mode(&self) -> Option<&ProviderModeInfo> {
        self.modes.get(self.mode_idx)
    }

    pub fn thinking_options(&self) -> &[SelectOption] {
        self.selected_model()
            .map(|model| model.thinking_options.as_slice())
            .unwrap_or(&[])
    }

    pub fn selected_thinking_id(&self) -> Option<String> {
        let options = self.thinking_options();
        if options.is_empty() {
            None
        } else {
            options.get(self.thinking_idx).map(|opt| opt.id.clone())
        }
    }

    pub fn selection_ready(&self) -> bool {
        let Some(provider) = self.selected_provider() else {
            return false;
        };
        if provider.provider.is_empty() {
            return false;
        }
        let Some(model) = self.selected_model() else {
            return false;
        };
        if self.selected_mode().is_none() {
            return false;
        }
        if !model.thinking_options.is_empty() && self.selected_thinking_id().is_none() {
            return false;
        }
        true
    }

    pub fn visible_fields(&self) -> Vec<BotAgentConfigField> {
        let mut fields = vec![BotAgentConfigField::Provider, BotAgentConfigField::Model];
        if !self.thinking_options().is_empty() {
            fields.push(BotAgentConfigField::Thinking);
        }
        fields.push(BotAgentConfigField::Mode);
        for index in 0..self.features.len() {
            fields.push(BotAgentConfigField::Feature(index));
        }
        fields
    }

    pub fn normalize_field(&mut self) {
        let fields = self.visible_fields();
        if !fields.contains(&self.field) {
            self.field = fields
                .first()
                .copied()
                .unwrap_or(BotAgentConfigField::Provider);
        }
    }

    pub fn resolved_feature_values(&self) -> BTreeMap<String, BotAgentFeatureValue> {
        let mut values = BTreeMap::new();
        for feature in &self.features {
            match &feature.kind {
                ProviderFeatureKind::Toggle { default } => {
                    let flag = match self.feature_values.get(&feature.id) {
                        Some(BotAgentFeatureValue::Bool(v)) => *v,
                        _ => *default,
                    };
                    values.insert(feature.id.clone(), BotAgentFeatureValue::Bool(flag));
                }
                ProviderFeatureKind::Select { default, options } => {
                    let chosen = match self.feature_values.get(&feature.id) {
                        Some(BotAgentFeatureValue::String(id))
                            if options.iter().any(|opt| opt.id == *id) =>
                        {
                            Some(id.clone())
                        }
                        _ => default
                            .clone()
                            .filter(|id| options.iter().any(|opt| opt.id == *id)),
                    };
                    if let Some(id) = chosen {
                        values.insert(feature.id.clone(), BotAgentFeatureValue::String(id));
                    }
                }
            }
        }
        values
    }

    pub fn build_config(&self) -> Result<BotAgentConfig, &'static str> {
        let provider = self
            .selected_provider()
            .map(|p| p.provider.clone())
            .ok_or("请选择可用的服务提供方")?;
        let model = self
            .selected_model()
            .map(|m| m.id.clone())
            .ok_or("请选择可用的模型")?;
        let mode_id = self
            .selected_mode()
            .map(|m| m.id.clone())
            .ok_or("请选择权限模式")?;
        let thinking_options = self.thinking_options();
        let thinking_option_id = if thinking_options.is_empty() {
            None
        } else {
            Some(self.selected_thinking_id().ok_or("请选择推理选项")?)
        };
        if self.features_loading {
            return Err("正在加载功能配置，请稍候");
        }
        if self.features_error.is_some() {
            return Err("功能配置加载失败，请按 r 重试");
        }
        if !self.features_loaded {
            return Err("功能配置尚未就绪，请稍候");
        }
        let feature_values = self.resolved_feature_values();
        for feature in &self.features {
            if !feature_values.contains_key(&feature.id) {
                return Err("存在未选择的功能配置项");
            }
        }
        let config = BotAgentConfig {
            provider,
            model,
            mode_id,
            thinking_option_id,
            feature_values,
        };
        config.validate()?;
        Ok(config)
    }

    fn clear_features(&mut self) {
        self.features.clear();
        self.features_loading = false;
        self.features_loaded = false;
        self.features_error = None;
    }

    fn sync_thinking_index(&mut self) {
        let desired = self.desired_thinking_id.clone();
        let (next_idx, next_id) = {
            let options = self.thinking_options();
            if options.is_empty() {
                (0, None)
            } else {
                let idx = desired
                    .as_deref()
                    .and_then(|id| options.iter().position(|opt| opt.id == id))
                    .unwrap_or(0);
                let id = options.get(idx).map(|opt| opt.id.clone());
                (idx, id)
            }
        };
        self.thinking_idx = next_idx;
        self.desired_thinking_id = next_id;
    }
}

impl AppState {
    pub fn bot_host_has_feature(&self, host_id: &str, feature: &str) -> bool {
        let features = if host_id == LOCAL_HOST_ID {
            &self.server_features
        } else {
            match self.host_features.get(host_id) {
                Some(features) => features,
                None => return false,
            }
        };
        features.iter().any(|item| item == feature)
    }

    /// Whether the host supports exact `agentConfigs` on Bot permissions.
    pub fn bot_supports_agent_configs(&self, host_id: &str, bot: &BotView) -> bool {
        self.bot_host_has_feature(host_id, BOT_AGENT_CONFIGS_FEATURE)
            || bot
                .permissions
                .as_ref()
                .is_some_and(|permissions| permissions.has_agent_configs)
    }

    /// Whether the user can add/edit/remove Bot launchable Agent configs.
    pub fn bot_can_edit_agent_configs(&self, host_id: &str, bot: &BotView) -> bool {
        bot.permissions.is_some()
            && self.bot_supports_agent_configs(host_id, bot)
            && self.bot_host_supports(host_id, BOT_PERMISSIONS_UPDATE_METHOD)
    }

    pub fn bot_agent_config_move_selection(&mut self, delta: isize) {
        let Some(modal) = self.active_bot_mut() else {
            return;
        };
        let len = modal
            .bot
            .as_ref()
            .and_then(|bot| bot.permissions.as_ref())
            .map(|p| p.agent_configs_slice().len())
            .unwrap_or(0);
        if len == 0 {
            modal.selected_agent_config = 0;
            return;
        }
        let next = (modal.selected_agent_config as isize + delta).clamp(0, (len - 1) as isize);
        modal.selected_agent_config = next as usize;
    }

    pub fn bot_agent_config_select(&mut self, index: usize) {
        let Some(modal) = self.active_bot_mut() else {
            return;
        };
        let len = modal
            .bot
            .as_ref()
            .and_then(|bot| bot.permissions.as_ref())
            .map(|p| p.agent_configs_slice().len())
            .unwrap_or(0);
        if index < len {
            modal.selected_agent_config = index;
        }
    }

    pub fn open_bot_agent_config_add(&mut self) -> Vec<Action> {
        let Some(workspace_id) = self.selected_bot_workspace().map(str::to_owned) else {
            return Vec::new();
        };
        let (host_id, can_edit, count) = match self.bot_tabs.get(&workspace_id) {
            Some(modal) => match modal.bot.as_ref() {
                Some(bot) => (
                    modal.host_id.clone(),
                    self.bot_can_edit_agent_configs(&modal.host_id, bot),
                    bot.permissions
                        .as_ref()
                        .map(|p| p.agent_configs_slice().len())
                        .unwrap_or(0),
                ),
                None => return Vec::new(),
            },
            None => return Vec::new(),
        };
        if !can_edit {
            if let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
                modal.error = Some("当前主机不支持配置可启动的 Agent".to_owned());
            }
            return Vec::new();
        }
        if count >= MAX_BOT_AGENT_CONFIGS {
            if let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
                modal.error = Some(format!("最多可添加 {MAX_BOT_AGENT_CONFIGS} 条 Agent 配置"));
            }
            return Vec::new();
        }
        let editor = BotAgentConfigEditor::for_add();
        self.open_bot_agent_config_editor(&workspace_id, &host_id, editor)
    }

    pub fn open_bot_agent_config_edit(&mut self, index: Option<usize>) -> Vec<Action> {
        let Some(workspace_id) = self.selected_bot_workspace().map(str::to_owned) else {
            return Vec::new();
        };
        let (host_id, can_edit, idx, config) = match self.bot_tabs.get(&workspace_id) {
            Some(modal) => match modal.bot.as_ref() {
                Some(bot) => {
                    let can_edit = self.bot_can_edit_agent_configs(&modal.host_id, bot);
                    let idx = index.unwrap_or(modal.selected_agent_config);
                    let config = bot
                        .permissions
                        .as_ref()
                        .and_then(|p| p.agent_configs_slice().get(idx))
                        .cloned();
                    (modal.host_id.clone(), can_edit, idx, config)
                }
                None => return Vec::new(),
            },
            None => return Vec::new(),
        };
        if !can_edit {
            if let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
                modal.error = Some("当前主机不支持编辑可启动的 Agent".to_owned());
            }
            return Vec::new();
        }
        let Some(config) = config else {
            if let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
                modal.error = Some("没有可编辑的 Agent 配置".to_owned());
            }
            return Vec::new();
        };
        if let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
            modal.selected_agent_config = idx;
        }
        let editor = BotAgentConfigEditor::for_edit(idx, &config);
        self.open_bot_agent_config_editor(&workspace_id, &host_id, editor)
    }

    fn open_bot_agent_config_editor(
        &mut self,
        workspace_id: &str,
        host_id: &str,
        mut editor: BotAgentConfigEditor,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        let desired_provider = editor.desired_provider.clone();
        if !desired_provider.is_empty() {
            editor.models_loading = true;
            editor.modes_loading = true;
            actions.push(self.bot_request_action(
                host_id,
                "provider.models.list.request",
                json!({ "provider": desired_provider }),
            ));
            if self.bot_host_supports(host_id, PROVIDER_MODES_LIST_METHOD) {
                actions.push(self.bot_request_action(
                    host_id,
                    PROVIDER_MODES_LIST_METHOD,
                    json!({ "provider": desired_provider }),
                ));
            } else {
                editor.modes_loading = false;
            }
        }
        if let Some(modal) = self.bot_tabs.get_mut(workspace_id) {
            modal.view = BotPane::AgentConfigEdit;
            modal.previous_view = BotPane::Settings;
            modal.error = None;
            modal.agent_config_editor = Some(editor);
        }
        actions.insert(
            0,
            self.bot_request_action(host_id, "provider.available.list.request", json!({})),
        );
        actions
    }

    pub fn remove_bot_agent_config(&mut self, index: Option<usize>) -> Vec<Action> {
        let Some(workspace_id) = self.selected_bot_workspace().map(str::to_owned) else {
            return Vec::new();
        };
        let (host_id, pending, next_permissions) = match self.bot_tabs.get(&workspace_id) {
            Some(modal) => {
                if modal.pending {
                    return Vec::new();
                }
                let Some(bot) = modal.bot.as_ref() else {
                    return Vec::new();
                };
                if !self.bot_can_edit_agent_configs(&modal.host_id, bot) {
                    return Vec::new();
                }
                let Some(permissions) = bot.permissions.as_ref() else {
                    return Vec::new();
                };
                let idx = index.unwrap_or(modal.selected_agent_config);
                let mut configs = permissions.agent_configs_slice().to_vec();
                if idx >= configs.len() {
                    return Vec::new();
                }
                configs.remove(idx);
                (
                    modal.host_id.clone(),
                    modal.pending,
                    permissions.with_agent_configs(configs),
                )
            }
            None => return Vec::new(),
        };
        if pending {
            return Vec::new();
        }
        if let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
            modal.pending = true;
            modal.error = None;
        }
        vec![self.bot_request_action(
            &host_id,
            BOT_PERMISSIONS_UPDATE_METHOD,
            json!({
                "workspaceId": workspace_id,
                "permissions": next_permissions.to_value(),
            }),
        )]
    }

    pub fn clear_bot_legacy_modes(&mut self) -> Vec<Action> {
        let Some(workspace_id) = self.selected_bot_workspace().map(str::to_owned) else {
            return Vec::new();
        };
        let (host_id, next_permissions) = match self.bot_tabs.get(&workspace_id) {
            Some(modal) => {
                if modal.pending {
                    return Vec::new();
                }
                let Some(bot) = modal.bot.as_ref() else {
                    return Vec::new();
                };
                if !self.bot_can_edit_agent_configs(&modal.host_id, bot) {
                    return Vec::new();
                }
                let Some(permissions) = bot.permissions.as_ref() else {
                    return Vec::new();
                };
                if permissions.modes.is_empty() {
                    return Vec::new();
                }
                (
                    modal.host_id.clone(),
                    permissions.with_agent_configs(Vec::new()),
                )
            }
            None => return Vec::new(),
        };
        if let Some(modal) = self.bot_tabs.get_mut(&workspace_id) {
            modal.pending = true;
            modal.error = None;
        }
        vec![self.bot_request_action(
            &host_id,
            BOT_PERMISSIONS_UPDATE_METHOD,
            json!({
                "workspaceId": workspace_id,
                "permissions": next_permissions.to_value(),
            }),
        )]
    }

    pub fn bot_agent_config_close_editor(&mut self) {
        if let Some(modal) = self.active_bot_mut()
            && !modal.pending
        {
            modal.agent_config_editor = None;
            modal.view = BotPane::Settings;
            modal.error = None;
        }
    }

    pub fn bot_agent_config_cycle_field(&mut self, backwards: bool) {
        let Some(modal) = self.active_bot_mut() else {
            return;
        };
        let Some(editor) = modal.agent_config_editor.as_mut() else {
            return;
        };
        let fields = editor.visible_fields();
        if fields.is_empty() {
            return;
        }
        let current = fields.iter().position(|f| *f == editor.field).unwrap_or(0);
        let next = if backwards {
            (current + fields.len() - 1) % fields.len()
        } else {
            (current + 1) % fields.len()
        };
        editor.field = fields[next];
    }

    pub fn bot_agent_config_move_option(&mut self, delta: isize) -> Vec<Action> {
        let Some(workspace_id) = self.selected_bot_workspace().map(str::to_owned) else {
            return Vec::new();
        };
        let (host_id, changed_provider, trigger_features) = {
            let Some(modal) = self.bot_tabs.get_mut(&workspace_id) else {
                return Vec::new();
            };
            if modal.pending {
                return Vec::new();
            }
            let host_id = modal.host_id.clone();
            let Some(editor) = modal.agent_config_editor.as_mut() else {
                return Vec::new();
            };
            editor.error = None;
            match editor.field {
                BotAgentConfigField::Provider => {
                    if editor.providers.is_empty() {
                        return Vec::new();
                    }
                    let len = editor.providers.len() as isize;
                    let next = (editor.provider_idx as isize + delta).clamp(0, len - 1) as usize;
                    if next == editor.provider_idx {
                        return Vec::new();
                    }
                    editor.provider_idx = next;
                    let provider = editor
                        .providers
                        .get(next)
                        .filter(|p| p.available)
                        .map(|p| p.provider.clone());
                    editor.desired_provider = provider.clone().unwrap_or_default();
                    editor.models.clear();
                    editor.model_idx = 0;
                    editor.desired_model.clear();
                    editor.modes.clear();
                    editor.mode_idx = 0;
                    editor.desired_mode_id.clear();
                    editor.thinking_idx = 0;
                    editor.desired_thinking_id = None;
                    editor.feature_values.clear();
                    editor.clear_features();
                    editor.normalize_field();
                    if provider.is_some() {
                        editor.models_loading = true;
                        editor.modes_loading = true;
                    } else {
                        editor.models_loading = false;
                        editor.modes_loading = false;
                    }
                    (host_id, provider, false)
                }
                BotAgentConfigField::Model => {
                    if editor.models.is_empty() {
                        return Vec::new();
                    }
                    let len = editor.models.len() as isize;
                    let next = (editor.model_idx as isize + delta).clamp(0, len - 1) as usize;
                    if next == editor.model_idx {
                        return Vec::new();
                    }
                    editor.model_idx = next;
                    editor.desired_model = editor
                        .models
                        .get(next)
                        .map(|m| m.id.clone())
                        .unwrap_or_default();
                    editor.desired_thinking_id = None;
                    editor.sync_thinking_index();
                    editor.feature_values.clear();
                    editor.clear_features();
                    editor.normalize_field();
                    (host_id, None, true)
                }
                BotAgentConfigField::Thinking => {
                    let len = editor.thinking_options().len() as isize;
                    if len == 0 {
                        return Vec::new();
                    }
                    let next = (editor.thinking_idx as isize + delta).clamp(0, len - 1) as usize;
                    if next == editor.thinking_idx {
                        return Vec::new();
                    }
                    editor.thinking_idx = next;
                    editor.desired_thinking_id = editor.selected_thinking_id();
                    editor.feature_values.clear();
                    editor.clear_features();
                    (host_id, None, true)
                }
                BotAgentConfigField::Mode => {
                    if editor.modes.is_empty() {
                        return Vec::new();
                    }
                    let len = editor.modes.len() as isize;
                    let next = (editor.mode_idx as isize + delta).clamp(0, len - 1) as usize;
                    if next == editor.mode_idx {
                        return Vec::new();
                    }
                    editor.mode_idx = next;
                    editor.desired_mode_id = editor
                        .modes
                        .get(next)
                        .map(|m| m.id.clone())
                        .unwrap_or_default();
                    editor.feature_values.clear();
                    editor.clear_features();
                    (host_id, None, true)
                }
                BotAgentConfigField::Feature(index) => {
                    let Some(feature) = editor.features.get(index).cloned() else {
                        return Vec::new();
                    };
                    match feature.kind {
                        ProviderFeatureKind::Toggle { default } => {
                            let current = match editor.feature_values.get(&feature.id) {
                                Some(BotAgentFeatureValue::Bool(v)) => *v,
                                _ => default,
                            };
                            editor
                                .feature_values
                                .insert(feature.id, BotAgentFeatureValue::Bool(!current));
                        }
                        ProviderFeatureKind::Select { default, options } => {
                            if options.is_empty() {
                                return Vec::new();
                            }
                            let current_id = match editor.feature_values.get(&feature.id) {
                                Some(BotAgentFeatureValue::String(id)) => Some(id.as_str()),
                                _ => default.as_deref(),
                            };
                            let current_idx = current_id
                                .and_then(|id| options.iter().position(|opt| opt.id == id))
                                .unwrap_or(0);
                            let len = options.len() as isize;
                            let next = (current_idx as isize + delta).clamp(0, len - 1) as usize;
                            editor.feature_values.insert(
                                feature.id,
                                BotAgentFeatureValue::String(options[next].id.clone()),
                            );
                        }
                    }
                    (host_id, None, false)
                }
            }
        };

        if let Some(provider) = changed_provider {
            let mut actions = vec![self.bot_request_action(
                &host_id,
                "provider.models.list.request",
                json!({ "provider": provider }),
            )];
            if self.bot_host_supports(&host_id, PROVIDER_MODES_LIST_METHOD) {
                actions.push(self.bot_request_action(
                    &host_id,
                    PROVIDER_MODES_LIST_METHOD,
                    json!({ "provider": provider }),
                ));
            } else if let Some(modal) = self.bot_tabs.get_mut(&workspace_id)
                && let Some(editor) = modal.agent_config_editor.as_mut()
            {
                editor.modes_loading = false;
            }
            return actions;
        }
        if trigger_features {
            return self.maybe_fetch_bot_agent_features(&workspace_id);
        }
        Vec::new()
    }

    pub fn bot_agent_config_enter(&mut self) -> Vec<Action> {
        let Some(modal) = self.active_bot() else {
            return Vec::new();
        };
        if modal.pending {
            return Vec::new();
        }
        let Some(editor) = modal.agent_config_editor.as_ref() else {
            return Vec::new();
        };
        let fields = editor.visible_fields();
        let is_last = fields.last().copied() == Some(editor.field);
        if is_last {
            self.bot_agent_config_submit()
        } else {
            self.bot_agent_config_cycle_field(false);
            Vec::new()
        }
    }

    pub fn bot_agent_config_retry_features(&mut self) -> Vec<Action> {
        let Some(workspace_id) = self.selected_bot_workspace().map(str::to_owned) else {
            return Vec::new();
        };
        if let Some(modal) = self.bot_tabs.get_mut(&workspace_id)
            && let Some(editor) = modal.agent_config_editor.as_mut()
        {
            editor.clear_features();
            editor.error = None;
        }
        self.maybe_fetch_bot_agent_features(&workspace_id)
    }

    pub fn bot_agent_config_submit(&mut self) -> Vec<Action> {
        let Some(workspace_id) = self.selected_bot_workspace().map(str::to_owned) else {
            return Vec::new();
        };
        let (host_id, next_permissions) = {
            let Some(modal) = self.bot_tabs.get_mut(&workspace_id) else {
                return Vec::new();
            };
            if modal.pending {
                return Vec::new();
            }
            let Some(editor) = modal.agent_config_editor.as_mut() else {
                return Vec::new();
            };
            let config = match editor.build_config() {
                Ok(config) => config,
                Err(message) => {
                    editor.error = Some(message.to_owned());
                    return Vec::new();
                }
            };
            let Some(permissions) = modal.bot.as_ref().and_then(|bot| bot.permissions.as_ref())
            else {
                editor.error = Some("当前 Bot 不支持权限配置".to_owned());
                return Vec::new();
            };
            let mut configs = permissions.agent_configs_slice().to_vec();
            let duplicate = configs
                .iter()
                .enumerate()
                .any(|(idx, existing)| Some(idx) != editor.edit_index && existing == &config);
            if duplicate {
                editor.error = Some("已添加相同的配置。".to_owned());
                return Vec::new();
            }
            match editor.edit_index {
                Some(idx) if idx < configs.len() => {
                    configs[idx] = config;
                }
                _ => {
                    if configs.len() >= MAX_BOT_AGENT_CONFIGS {
                        editor.error =
                            Some(format!("最多可添加 {MAX_BOT_AGENT_CONFIGS} 条 Agent 配置"));
                        return Vec::new();
                    }
                    configs.push(config);
                }
            }
            editor.error = None;
            modal.pending = true;
            modal.error = None;
            (
                modal.host_id.clone(),
                permissions.with_agent_configs(configs),
            )
        };
        vec![self.bot_request_action(
            &host_id,
            BOT_PERMISSIONS_UPDATE_METHOD,
            json!({
                "workspaceId": workspace_id,
                "permissions": next_permissions.to_value(),
            }),
        )]
    }

    fn workspace_cwd(&self, workspace_id: &str) -> String {
        self.workspaces
            .iter()
            .find(|ws| ws.id == workspace_id)
            .map(|ws| ws.workspace_directory.trim().to_owned())
            .unwrap_or_default()
    }

    fn maybe_fetch_bot_agent_features(&mut self, workspace_id: &str) -> Vec<Action> {
        let cwd = self.workspace_cwd(workspace_id);
        let Some(host_id) = self
            .bot_tabs
            .get(workspace_id)
            .map(|modal| modal.host_id.clone())
        else {
            return Vec::new();
        };
        let supports_features = self.bot_host_supports(&host_id, PROVIDER_FEATURES_LIST_METHOD);
        let request_params = {
            let Some(modal) = self.bot_tabs.get_mut(workspace_id) else {
                return Vec::new();
            };
            let Some(editor) = modal.agent_config_editor.as_mut() else {
                return Vec::new();
            };
            if !editor.selection_ready() {
                editor.clear_features();
                return Vec::new();
            }
            if !supports_features || cwd.is_empty() {
                editor.features.clear();
                editor.features_loading = false;
                editor.features_loaded = true;
                editor.features_error = None;
                editor.normalize_field();
                return Vec::new();
            }
            let provider = editor
                .selected_provider()
                .map(|p| p.provider.clone())
                .unwrap_or_default();
            let model = editor
                .selected_model()
                .map(|m| m.id.clone())
                .unwrap_or_default();
            let mode_id = editor
                .selected_mode()
                .map(|m| m.id.clone())
                .unwrap_or_default();
            let thinking = editor.selected_thinking_id();
            let mut draft = json!({
                "provider": provider,
                "cwd": cwd,
                "model": model,
                "modeId": mode_id,
            });
            if let Some(thinking_id) = thinking {
                draft["thinkingOptionId"] = json!(thinking_id);
            }
            editor.features_loading = true;
            editor.features_loaded = false;
            editor.features_error = None;
            json!({ "draftConfig": draft })
        };
        vec![self.bot_request_action(&host_id, PROVIDER_FEATURES_LIST_METHOD, request_params)]
    }

    fn bot_agent_config_editor_tab_key(&self, host_id: &str) -> Option<String> {
        self.ordered_bot_tab_keys().into_iter().find(|key| {
            self.bot_tabs.get(key).is_some_and(|modal| {
                modal.host_id == host_id && modal.agent_config_editor.is_some()
            })
        })
    }

    pub(super) fn apply_bot_agent_config_providers(
        &mut self,
        host_id: &str,
        providers: &[ProviderInfo],
    ) -> Vec<Action> {
        let Some(key) = self.bot_agent_config_editor_tab_key(host_id) else {
            return Vec::new();
        };
        let (provider_to_fetch, needs_models, needs_modes) = {
            let Some(modal) = self.bot_tabs.get_mut(&key) else {
                return Vec::new();
            };
            let Some(editor) = modal.agent_config_editor.as_mut() else {
                return Vec::new();
            };
            editor.providers = providers.to_vec();
            editor.providers_loading = false;
            let idx = editor
                .providers
                .iter()
                .position(|p| p.available && p.provider == editor.desired_provider)
                .or_else(|| editor.providers.iter().position(|p| p.available))
                .unwrap_or(0);
            editor.provider_idx = idx;
            let selected = editor
                .providers
                .get(idx)
                .filter(|p| p.available)
                .map(|p| p.provider.clone());
            match selected {
                Some(provider) => {
                    let changed = editor.desired_provider != provider;
                    if changed {
                        editor.desired_provider = provider.clone();
                        editor.models.clear();
                        editor.model_idx = 0;
                        editor.desired_model.clear();
                        editor.modes.clear();
                        editor.mode_idx = 0;
                        editor.desired_mode_id.clear();
                        editor.thinking_idx = 0;
                        editor.desired_thinking_id = None;
                        editor.feature_values.clear();
                        editor.clear_features();
                    }
                    let fetch_models =
                        changed || (editor.models.is_empty() && !editor.models_loading);
                    let fetch_modes = changed || (editor.modes.is_empty() && !editor.modes_loading);
                    if fetch_models {
                        editor.models_loading = true;
                    }
                    if fetch_modes {
                        editor.modes_loading = true;
                    }
                    (Some(provider), fetch_models, fetch_modes)
                }
                None => {
                    editor.models.clear();
                    editor.modes.clear();
                    editor.models_loading = false;
                    editor.modes_loading = false;
                    editor.clear_features();
                    (None, false, false)
                }
            }
        };
        let Some(provider) = provider_to_fetch else {
            return Vec::new();
        };
        let mut actions = Vec::new();
        if needs_models {
            actions.push(self.bot_request_action(
                host_id,
                "provider.models.list.request",
                json!({ "provider": provider }),
            ));
        }
        if needs_modes {
            if self.bot_host_supports(host_id, PROVIDER_MODES_LIST_METHOD) {
                actions.push(self.bot_request_action(
                    host_id,
                    PROVIDER_MODES_LIST_METHOD,
                    json!({ "provider": provider }),
                ));
            } else if let Some(modal) = self.bot_tabs.get_mut(&key)
                && let Some(editor) = modal.agent_config_editor.as_mut()
            {
                editor.modes_loading = false;
            }
        }
        actions
    }

    pub(super) fn apply_bot_agent_config_models(
        &mut self,
        host_id: &str,
        parsed: &ModelsResult,
    ) -> Vec<Action> {
        let Some(key) = self.bot_agent_config_editor_tab_key(host_id) else {
            return Vec::new();
        };
        let should_fetch = {
            let Some(modal) = self.bot_tabs.get_mut(&key) else {
                return Vec::new();
            };
            let Some(editor) = modal.agent_config_editor.as_mut() else {
                return Vec::new();
            };
            let current = editor
                .selected_provider()
                .map(|p| p.provider.as_str())
                .unwrap_or(editor.desired_provider.as_str());
            if current != parsed.provider {
                return Vec::new();
            }
            editor.models_loading = false;
            if let Some(error) = &parsed.error {
                editor.error = Some(error.clone());
                return Vec::new();
            }
            editor.models = parsed.models.clone();
            editor.model_idx = editor
                .models
                .iter()
                .position(|m| m.id == editor.desired_model)
                .unwrap_or(0);
            editor.desired_model = editor
                .models
                .get(editor.model_idx)
                .map(|m| m.id.clone())
                .unwrap_or_default();
            editor.sync_thinking_index();
            editor.normalize_field();
            editor.selection_ready() && !editor.features_loading && !editor.features_loaded
        };
        if should_fetch {
            self.maybe_fetch_bot_agent_features(&key)
        } else {
            Vec::new()
        }
    }

    pub(super) fn apply_bot_agent_config_modes(
        &mut self,
        host_id: &str,
        parsed: &ModesResult,
    ) -> Vec<Action> {
        let Some(key) = self.bot_agent_config_editor_tab_key(host_id) else {
            return Vec::new();
        };
        let should_fetch = {
            let Some(modal) = self.bot_tabs.get_mut(&key) else {
                return Vec::new();
            };
            let Some(editor) = modal.agent_config_editor.as_mut() else {
                return Vec::new();
            };
            let current = editor
                .selected_provider()
                .map(|p| p.provider.as_str())
                .unwrap_or(editor.desired_provider.as_str());
            if current != parsed.provider {
                return Vec::new();
            }
            editor.modes_loading = false;
            if let Some(error) = &parsed.error {
                editor.error = Some(error.clone());
                return Vec::new();
            }
            editor.modes = parsed.modes.clone();
            editor.mode_idx = editor
                .modes
                .iter()
                .position(|m| m.id == editor.desired_mode_id)
                .unwrap_or(0);
            editor.desired_mode_id = editor
                .modes
                .get(editor.mode_idx)
                .map(|m| m.id.clone())
                .unwrap_or_default();
            editor.normalize_field();
            editor.selection_ready() && !editor.features_loading && !editor.features_loaded
        };
        if should_fetch {
            self.maybe_fetch_bot_agent_features(&key)
        } else {
            Vec::new()
        }
    }

    pub(super) fn apply_bot_agent_config_features(
        &mut self,
        host_id: &str,
        parsed: &FeaturesResult,
    ) {
        let Some(key) = self.bot_agent_config_editor_tab_key(host_id) else {
            return;
        };
        let Some(modal) = self.bot_tabs.get_mut(&key) else {
            return;
        };
        let Some(editor) = modal.agent_config_editor.as_mut() else {
            return;
        };
        let current = editor
            .selected_provider()
            .map(|p| p.provider.as_str())
            .unwrap_or(editor.desired_provider.as_str());
        if !parsed.provider.is_empty() && current != parsed.provider {
            return;
        }
        editor.features_loading = false;
        if let Some(error) = &parsed.error {
            editor.features_loaded = false;
            editor.features_error = Some(error.clone());
            return;
        }
        editor.features = parsed.features.clone();
        editor.features_loaded = true;
        editor.features_error = None;
        editor.feature_values = editor.resolved_feature_values();
        editor.normalize_field();
    }

    pub(super) fn handle_bot_agent_config_provider_error(
        &mut self,
        host_id: &str,
        method: &str,
        text: &str,
    ) {
        let Some(key) = self.bot_agent_config_editor_tab_key(host_id) else {
            return;
        };
        let Some(modal) = self.bot_tabs.get_mut(&key) else {
            return;
        };
        let Some(editor) = modal.agent_config_editor.as_mut() else {
            return;
        };
        match method {
            "provider.available.list.request" => {
                editor.providers_loading = false;
                editor.error = Some(text.to_owned());
            }
            "provider.models.list.request" => {
                editor.models_loading = false;
                editor.error = Some(text.to_owned());
            }
            PROVIDER_MODES_LIST_METHOD => {
                editor.modes_loading = false;
                editor.error = Some(text.to_owned());
            }
            PROVIDER_FEATURES_LIST_METHOD => {
                editor.features_loading = false;
                editor.features_loaded = false;
                editor.features_error = Some(text.to_owned());
            }
            _ => {}
        }
    }

    pub(super) fn handle_bot_permissions_update_result(&mut self, key: &str, result: &Value) {
        let bot = result.get("bot").and_then(BotView::from_value);
        if let Some(modal) = self.bot_tabs.get_mut(key) {
            modal.pending = false;
            modal.error = None;
            modal.agent_config_editor = None;
            if let Some(bot) = bot {
                let len = bot
                    .permissions
                    .as_ref()
                    .map(|p| p.agent_configs_slice().len())
                    .unwrap_or(0);
                if len == 0 {
                    modal.selected_agent_config = 0;
                } else if modal.selected_agent_config >= len {
                    modal.selected_agent_config = len - 1;
                }
                modal.bot = Some(bot);
            }
            modal.view = BotPane::Settings;
        }
        self.status_message = "Bot 权限已保存（下一轮对话生效）".to_owned();
    }
}

pub(crate) fn clamp_bot_agent_selection(modal: &mut BotModal) {
    let len = modal
        .bot
        .as_ref()
        .and_then(|bot| bot.permissions.as_ref())
        .map(|p| p.agent_configs_slice().len())
        .unwrap_or(0);
    if len == 0 {
        modal.selected_agent_config = 0;
    } else if modal.selected_agent_config >= len {
        modal.selected_agent_config = len - 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bot::{BOT_CORE_CAPABILITIES, BotExecution, BotPermissions, BotStateKind};
    use crate::client::protocol::Workspace;
    use crate::state::bot_tab_id;

    fn state_with_bot_settings(
        supports_feature: bool,
        supports_update: bool,
        permissions: BotPermissions,
    ) -> AppState {
        let mut state = AppState::new("ws://local".to_owned());
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            name: "alpha".to_owned(),
            workspace_directory: "/tmp/alpha".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("ws-1".to_owned());
        state.server_capabilities = BOT_CORE_CAPABILITIES
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        state
            .server_capabilities
            .push(PROVIDER_MODES_LIST_METHOD.to_owned());
        state
            .server_capabilities
            .push(PROVIDER_FEATURES_LIST_METHOD.to_owned());
        if supports_update {
            state
                .server_capabilities
                .push(BOT_PERMISSIONS_UPDATE_METHOD.to_owned());
        }
        if supports_feature {
            state
                .server_features
                .push(BOT_AGENT_CONFIGS_FEATURE.to_owned());
        }
        let modal = BotModal {
            host_id: LOCAL_HOST_ID.to_owned(),
            workspace_id: "ws-1".to_owned(),
            workspace_title: "alpha".to_owned(),
            supported: true,
            loaded: true,
            view: BotPane::Settings,
            bot: Some(BotView {
                workspace_id: "ws-1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5".to_owned()),
                    ..Default::default()
                },
                builtin_channel_id: "ch-1".to_owned(),
                state: BotStateKind::Active,
                permissions: Some(permissions),
                wake_scope: Some("own".to_owned()),
                created_at: "t".to_owned(),
            }),
            ..Default::default()
        };
        state.bot_tabs.insert("ws-1".to_owned(), modal);
        state.sync_synthetic_agents();
        state.selected_agent = Some(bot_tab_id("ws-1"));
        state
    }

    #[test]
    fn add_agent_config_fetches_catalog_and_clears_legacy_modes_on_save() {
        let legacy = BotPermissions {
            groups: vec!["observe".to_owned(), "create_agents".to_owned()],
            manage_scope: Some("bot".to_owned()),
            modes: vec![("codex".to_owned(), vec!["auto".to_owned()])],
            has_agent_configs: false,
            agent_configs: None,
        };
        let mut state = state_with_bot_settings(true, true, legacy);

        let actions = state.open_bot_agent_config_add();
        assert_eq!(state.active_bot().unwrap().view, BotPane::AgentConfigEdit);
        assert!(actions.iter().any(|a| matches!(
            a,
            Action::Request { method, .. } if method == "provider.available.list.request"
        )));

        let actions = state.on_rpc_result(
            "provider.available.list.request",
            json!({"providers": [{"provider": "codex", "available": true}]}),
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            Action::Request { method, .. } if method == "provider.models.list.request"
        )));
        assert!(actions.iter().any(|a| matches!(
            a,
            Action::Request { method, .. } if method == PROVIDER_MODES_LIST_METHOD
        )));

        let actions = state.on_rpc_result(
            "provider.models.list.request",
            json!({
                "provider": "codex",
                "models": [{
                    "id": "gpt-5.4",
                    "label": "GPT-5.4",
                    "thinkingOptions": [{"id": "high", "label": "High"}]
                }]
            }),
        );
        assert!(actions.is_empty());

        let actions = state.on_rpc_result(
            PROVIDER_MODES_LIST_METHOD,
            json!({
                "provider": "codex",
                "modes": [{"id": "auto", "label": "Auto"}]
            }),
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            Action::Request { method, params }
                if method == PROVIDER_FEATURES_LIST_METHOD
                    && params["draftConfig"]["provider"] == "codex"
                    && params["draftConfig"]["model"] == "gpt-5.4"
                    && params["draftConfig"]["modeId"] == "auto"
                    && params["draftConfig"]["thinkingOptionId"] == "high"
        )));

        state.on_rpc_result(
            PROVIDER_FEATURES_LIST_METHOD,
            json!({
                "provider": "codex",
                "features": [
                    {"id": "fast_mode", "label": "Fast Mode", "type": "toggle", "value": false}
                ]
            }),
        );

        // Move to feature field and toggle it to true.
        state
            .active_bot_mut()
            .unwrap()
            .agent_config_editor
            .as_mut()
            .unwrap()
            .field = BotAgentConfigField::Feature(0);
        state.bot_agent_config_move_option(1);

        let actions = state.bot_agent_config_submit();
        assert_eq!(actions.len(), 1);
        let Action::Request { method, params } = &actions[0] else {
            panic!("expected Request action");
        };
        assert_eq!(method, BOT_PERMISSIONS_UPDATE_METHOD);
        assert_eq!(params["permissions"]["modes"], json!({}));
        assert_eq!(
            params["permissions"]["agentConfigs"],
            json!([{
                "provider": "codex",
                "model": "gpt-5.4",
                "modeId": "auto",
                "thinkingOptionId": "high",
                "featureValues": {"fast_mode": true}
            }])
        );

        // Simulate save failure: keep editor open and surface error.
        state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_PERMISSIONS_UPDATE_METHOD.to_owned(),
            request_id: None,
            code: "invalid_message".to_owned(),
            message: "denied".to_owned(),
        });
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.view, BotPane::AgentConfigEdit);
        assert!(!modal.pending);
        assert!(modal.agent_config_editor.as_ref().unwrap().error.is_some());

        // Retry and succeed: return to Settings with updated bot.
        let actions = state.bot_agent_config_submit();
        assert_eq!(actions.len(), 1);
        state.on_rpc_result(
            BOT_PERMISSIONS_UPDATE_METHOD,
            json!({
                "appliesToNextTurn": true,
                "bot": {
                    "workspaceId": "ws-1",
                    "execution": {"provider": "codex", "model": "gpt-5", "modeId": null, "thinking": null},
                    "builtinChannelId": "ch-1",
                    "state": {"kind": "active"},
                    "permissions": params["permissions"]
                }
            }),
        );
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.view, BotPane::Settings);
        assert!(modal.agent_config_editor.is_none());
        assert_eq!(
            modal
                .bot
                .as_ref()
                .unwrap()
                .permissions
                .as_ref()
                .unwrap()
                .agent_configs_slice()
                .len(),
            1
        );
    }

    #[test]
    fn duplicate_config_is_rejected_and_remove_clears_entry() {
        let existing = BotAgentConfig {
            provider: "codex".to_owned(),
            model: "gpt-5.4".to_owned(),
            mode_id: "auto".to_owned(),
            thinking_option_id: None,
            feature_values: BTreeMap::new(),
        };
        let permissions = BotPermissions {
            groups: vec!["observe".to_owned(), "create_agents".to_owned()],
            manage_scope: Some("bot".to_owned()),
            modes: Vec::new(),
            has_agent_configs: true,
            agent_configs: Some(vec![existing.clone()]),
        };
        let mut state = state_with_bot_settings(true, true, permissions);

        state.open_bot_agent_config_add();
        state.on_rpc_result(
            "provider.available.list.request",
            json!({"providers": [{"provider": "codex", "available": true}]}),
        );
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [{"id": "gpt-5.4", "label": "GPT-5.4"}]}),
        );
        state.on_rpc_result(
            PROVIDER_MODES_LIST_METHOD,
            json!({"provider": "codex", "modes": [{"id": "auto", "label": "Auto"}]}),
        );
        state.on_rpc_result(
            PROVIDER_FEATURES_LIST_METHOD,
            json!({"provider": "codex", "features": []}),
        );

        let actions = state.bot_agent_config_submit();
        assert!(actions.is_empty());
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .error
                .as_deref(),
            Some("已添加相同的配置。")
        );

        // Close editor and remove the existing entry.
        state.bot_agent_config_close_editor();
        let actions = state.remove_bot_agent_config(Some(0));
        assert_eq!(actions.len(), 1);
        let Action::Request { method, params } = &actions[0] else {
            panic!("expected Request");
        };
        assert_eq!(method, BOT_PERMISSIONS_UPDATE_METHOD);
        assert_eq!(params["permissions"]["modes"], json!({}));
        assert_eq!(params["permissions"]["agentConfigs"], json!([]));
    }

    #[test]
    fn unsupported_host_blocks_agent_config_editing() {
        let permissions = BotPermissions {
            groups: vec!["observe".to_owned()],
            manage_scope: None,
            modes: Vec::new(),
            has_agent_configs: false,
            agent_configs: None,
        };
        let mut state = state_with_bot_settings(false, false, permissions);
        let actions = state.open_bot_agent_config_add();
        assert!(actions.is_empty());
        assert_eq!(state.active_bot().unwrap().view, BotPane::Settings);
        assert!(state.active_bot().unwrap().error.is_some());
    }
}
