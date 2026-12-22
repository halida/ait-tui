//! Shared provider/model catalog state, multi-word cross-provider search and
//! list navigation used by NewAgentModal, BotEditor and BotAgentConfigEditor.

use std::collections::HashMap;

use crate::client::protocol::{ModelInfo, ProviderInfo};

use super::scroll::ListState;

/// Models from every available provider whose provider id, model id or label
/// contains every whitespace-separated query token (case-insensitive).
pub(crate) fn filter_global_models(
    providers: &[ProviderInfo],
    models_by_provider: &HashMap<String, Vec<ModelInfo>>,
    query: &str,
) -> Vec<(String, ModelInfo)> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|token| token.to_lowercase())
        .filter(|token| !token.is_empty())
        .collect();
    let mut matches = Vec::new();
    for provider in providers {
        if !provider.available {
            continue;
        }
        let Some(models) = models_by_provider.get(&provider.provider) else {
            continue;
        };
        for model in models {
            let provider_lower = provider.provider.to_lowercase();
            let id_lower = model.id.to_lowercase();
            let label_lower = model.label.to_lowercase();
            let hit = tokens.iter().all(|token| {
                provider_lower.contains(token)
                    || id_lower.contains(token)
                    || label_lower.contains(token)
            });
            if hit {
                matches.push((provider.provider.clone(), model.clone()));
            }
        }
    }
    matches
}

pub(crate) fn move_search_index(current: usize, delta: isize, count: usize) -> usize {
    let mut list = ListState::new(current);
    list.move_wrap(delta, count);
    list.selected
}

pub(crate) fn move_search_page_index(current: usize, delta: isize, count: usize) -> usize {
    let mut list = ListState::new(current);
    list.page(delta, count);
    list.selected
}

/// Outcome of reconciling a received/cached provider list into a selector.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ProviderReconcileOutcome {
    pub selected_provider: Option<String>,
    pub changed: bool,
    pub need_models: Option<String>,
    pub extra_models: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ModelSelectorState {
    pub providers: Vec<ProviderInfo>,
    pub providers_loading: bool,
    pub provider_idx: usize,
    pub desired_provider: String,
    pub models: Vec<ModelInfo>,
    pub model_idx: usize,
    pub models_loading: bool,
    pub desired_model: String,
    pub search_filter: String,
    pub search_idx: usize,
}

impl ModelSelectorState {
    pub fn selected_provider(&self) -> Option<&ProviderInfo> {
        self.providers.get(self.provider_idx)
    }

    pub fn selected_model(&self) -> Option<&ModelInfo> {
        self.models.get(self.model_idx)
    }

    pub fn global_matches(
        &self,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Vec<(String, ModelInfo)> {
        filter_global_models(&self.providers, cache, &self.search_filter)
    }

    pub fn move_search(&mut self, delta: isize, match_count: usize) {
        self.search_idx = move_search_index(self.search_idx, delta, match_count);
    }

    pub fn move_search_page(&mut self, delta: isize, match_count: usize) {
        self.search_idx = move_search_page_index(self.search_idx, delta, match_count);
    }

    pub fn push_search_char(&mut self, ch: char) {
        self.search_filter.push(ch);
        self.search_idx = 0;
    }

    pub fn paste_search(&mut self, text: &str) {
        self.search_filter.push_str(text);
        self.search_idx = 0;
    }

    pub fn backspace_search(&mut self) {
        self.search_filter.pop();
        self.search_idx = 0;
    }

    pub fn clear_search(&mut self) {
        self.search_filter.clear();
        self.search_idx = 0;
    }

    /// Load cached models for the currently selected provider (NewAgent-style
    /// provider switch). Unavailable providers clear the list and stop loading.
    pub fn reload_cached_models_for_selected_provider(
        &mut self,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) {
        let provider = self.selected_provider().cloned();
        let available = provider.as_ref().is_some_and(|p| p.available);
        self.models.clear();
        self.model_idx = 0;
        self.desired_model.clear();
        if available
            && let Some(provider) = provider.as_ref()
            && let Some(models) = cache.get(&provider.provider)
        {
            self.models = models.clone();
            self.desired_model = self
                .models
                .first()
                .map(|model| model.id.clone())
                .unwrap_or_default();
        }
        self.models_loading = available && self.models.is_empty();
    }

    /// Select `index` as the active provider row, loading cached models
    /// immediately. Returns the available provider id, if any.
    pub fn select_provider_index(
        &mut self,
        index: usize,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Option<String> {
        if index >= self.providers.len() {
            return None;
        }
        self.provider_idx = index;
        let provider = self.providers.get(index).cloned();
        let available = provider.as_ref().is_some_and(|p| p.available);
        let name = provider
            .as_ref()
            .filter(|p| p.available)
            .map(|p| p.provider.clone())
            .unwrap_or_default();
        self.desired_provider = name.clone();
        self.models.clear();
        self.model_idx = 0;
        self.desired_model.clear();
        if !available {
            self.models_loading = false;
            return None;
        }
        if let Some(models) = cache.get(&name) {
            self.models = models.clone();
            self.model_idx = 0;
            self.desired_model = self
                .models
                .first()
                .map(|model| model.id.clone())
                .unwrap_or_default();
            self.models_loading = false;
        } else {
            self.models_loading = true;
        }
        Some(name)
    }

    /// Move the provider cursor by `delta` (wrapping or clamped) and load the
    /// selected provider's cached models.
    pub fn move_provider_by(
        &mut self,
        delta: isize,
        wrap: bool,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Option<String> {
        if self.providers.is_empty() {
            return None;
        }
        let len = self.providers.len();
        let mut list = ListState::new(self.provider_idx);
        if wrap {
            list.move_wrap(delta, len);
        } else {
            list.move_clamped(delta, len);
        }
        if list.selected == self.provider_idx.min(len - 1) {
            return None;
        }
        self.select_provider_index(list.selected, cache)
    }

    /// Move the model cursor by `delta` (wrapping or clamped) and update
    /// `desired_model`.
    pub fn move_model_by(&mut self, delta: isize, wrap: bool) -> bool {
        let len = self.models.len();
        if len == 0 {
            return false;
        }
        let before = self.model_idx.min(len - 1);
        let mut list = ListState::new(before);
        if wrap {
            list.move_wrap(delta, len);
        } else {
            list.move_clamped(delta, len);
        }
        self.model_idx = list.selected;
        self.desired_model = self
            .models
            .get(self.model_idx)
            .map(|model| model.id.clone())
            .unwrap_or_default();
        self.model_idx != before
    }

    pub fn select_model_index(&mut self, index: usize) -> bool {
        if index >= self.models.len() {
            return false;
        }
        let changed = index != self.model_idx;
        self.model_idx = index;
        self.desired_model = self
            .models
            .get(index)
            .map(|model| model.id.clone())
            .unwrap_or_default();
        changed
    }

    /// Apply a cross-provider search selection, updating provider/model state
    /// and clearing the search query.
    pub fn choose_global_match(
        &mut self,
        provider: &str,
        model_id: &str,
        models: Vec<ModelInfo>,
    ) -> bool {
        let Some(provider_idx) = self
            .providers
            .iter()
            .position(|p| p.provider == provider && p.available)
        else {
            return false;
        };
        let model_idx = models
            .iter()
            .position(|m| m.id == model_id)
            .unwrap_or(0);
        self.provider_idx = provider_idx;
        self.desired_provider = provider.to_owned();
        self.models = models;
        self.model_idx = model_idx;
        self.desired_model = self
            .models
            .get(model_idx)
            .map(|model| model.id.clone())
            .unwrap_or_else(|| model_id.to_owned());
        self.models_loading = false;
        self.clear_search();
        true
    }

    /// Reconcile a freshly received/cached provider list into the selector,
    /// preserving the desired provider/model when still available. Reports the
    /// selected provider's missing model catalog and other providers to
    /// prefetch for cross-provider search.
    pub(crate) fn reconcile_providers(
        &mut self,
        providers: &[ProviderInfo],
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> ProviderReconcileOutcome {
        self.providers = providers.to_vec();
        self.providers_loading = false;
        let idx = self
            .providers
            .iter()
            .position(|p| p.available && p.provider == self.desired_provider)
            .or_else(|| self.providers.iter().position(|p| p.available))
            .unwrap_or(0);
        self.provider_idx = idx;
        let selected = self
            .providers
            .get(idx)
            .filter(|p| p.available)
            .map(|p| p.provider.clone());
        let mut outcome = ProviderReconcileOutcome {
            selected_provider: selected.clone(),
            ..Default::default()
        };
        let Some(provider) = selected else {
            self.models.clear();
            self.model_idx = 0;
            self.desired_model.clear();
            self.models_loading = false;
            return outcome;
        };
        let changed = self.desired_provider != provider;
        outcome.changed = changed;
        if changed {
            self.desired_provider = provider.clone();
            self.models.clear();
            self.model_idx = 0;
            self.desired_model.clear();
        }
        if changed || self.models.is_empty() {
            if let Some(models) = cache.get(&provider) {
                self.models = models.clone();
                self.model_idx = self
                    .models
                    .iter()
                    .position(|m| m.id == self.desired_model)
                    .unwrap_or(0);
                self.desired_model = self
                    .models
                    .get(self.model_idx)
                    .map(|model| model.id.clone())
                    .unwrap_or_default();
                self.models_loading = false;
            } else if changed || !self.models_loading {
                self.models.clear();
                self.model_idx = 0;
                self.desired_model.clear();
                self.models_loading = true;
                outcome.need_models = Some(provider.clone());
            }
        }
        let selected_in_flight = self.models_loading && outcome.need_models.is_none();
        for item in providers {
            if !item.available || cache.contains_key(&item.provider) {
                continue;
            }
            if outcome.need_models.as_deref() == Some(item.provider.as_str()) {
                continue;
            }
            if item.provider == provider && selected_in_flight {
                continue;
            }
            outcome.extra_models.push(item.provider.clone());
        }
        outcome
    }

    /// NewAgent provider-list reconciliation: prefer the previous provider,
    /// otherwise fall back to the first available row.
    pub fn set_providers_prefer_desired(
        &mut self,
        providers: Vec<ProviderInfo>,
        cache: &HashMap<String, Vec<ModelInfo>>,
    ) -> Option<String> {
        self.providers = providers;
        self.providers_loading = false;
        let desired_idx = if self.desired_provider.is_empty() {
            None
        } else {
            self.providers
                .iter()
                .position(|p| p.provider == self.desired_provider && p.available)
        };
        self.provider_idx = desired_idx
            .or_else(|| self.providers.iter().position(|p| p.available))
            .unwrap_or(0);
        let chosen = self
            .providers
            .get(self.provider_idx)
            .map(|provider| provider.provider.clone())
            .unwrap_or_default();
        if chosen != self.desired_provider {
            self.desired_provider = chosen.clone();
            self.reload_cached_models_for_selected_provider(cache);
        } else if self.models.is_empty()
            && let Some(provider) = self
                .providers
                .get(self.provider_idx)
                .filter(|p| p.available)
            && let Some(models) = cache.get(&provider.provider)
        {
            self.models = models.clone();
            self.model_idx = if self.desired_model.is_empty() {
                0
            } else {
                self.models
                    .iter()
                    .position(|model| model.id == self.desired_model)
                    .unwrap_or(0)
            };
            if let Some(model) = self.models.get(self.model_idx) {
                self.desired_model = model.id.clone();
            }
        }
        if self
            .providers
            .get(self.provider_idx)
            .is_some_and(|p| p.available)
        {
            self.models_loading = self.models.is_empty();
            Some(chosen)
        } else {
            self.models_loading = false;
            None
        }
    }
}
