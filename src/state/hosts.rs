//! Per-host state registry: local daemon and remote hosts are peers keyed by
//! normalized `host_id`, each owning its abilities, loaded flags and active
//! subscriptions.

use std::collections::HashMap;

use super::effective_host_id;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostState {
    pub features: Vec<String>,
    pub capabilities: Vec<String>,
    pub agents_loaded: bool,
    pub workspace_subscription_id: Option<String>,
    pub agent_subscription_id: Option<String>,
    pub timeline_subscription_id: Option<String>,
    pub timeline_subscription_agent: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct HostRegistry {
    hosts: HashMap<String, HostState>,
}

impl HostRegistry {
    pub fn get(&self, host_id: &str) -> Option<&HostState> {
        self.hosts.get(effective_host_id(host_id))
    }

    pub fn ensure(&mut self, host_id: &str) -> &mut HostState {
        self.hosts
            .entry(effective_host_id(host_id).to_owned())
            .or_default()
    }

    pub fn remove(&mut self, host_id: &str) {
        self.hosts.remove(effective_host_id(host_id));
    }

    pub fn capabilities(&self, host_id: &str) -> &[String] {
        self.get(host_id)
            .map(|state| state.capabilities.as_slice())
            .unwrap_or(&[])
    }

    pub fn features(&self, host_id: &str) -> &[String] {
        self.get(host_id)
            .map(|state| state.features.as_slice())
            .unwrap_or(&[])
    }

    pub fn set_capabilities(&mut self, host_id: &str, capabilities: Vec<String>) {
        self.ensure(host_id).capabilities = capabilities;
    }

    pub fn set_features(&mut self, host_id: &str, features: Vec<String>) {
        self.ensure(host_id).features = features;
    }

    pub fn agents_loaded(&self, host_id: &str) -> bool {
        self.get(host_id).is_some_and(|state| state.agents_loaded)
    }

    pub fn mark_agents_loaded(&mut self, host_id: &str) {
        self.ensure(host_id).agents_loaded = true;
    }

    pub fn clear_agents_loaded(&mut self, host_id: &str) {
        if let Some(state) = self.hosts.get_mut(effective_host_id(host_id)) {
            state.agents_loaded = false;
        }
    }

    /// Host whose active timeline subscription is currently stored, used as a
    /// safe fallback when callers no longer know the previous agent's host.
    pub fn timeline_subscription_host(&self) -> Option<String> {
        self.hosts
            .iter()
            .find(|(_, state)| state.timeline_subscription_id.is_some())
            .map(|(host_id, _)| host_id.clone())
    }
}
