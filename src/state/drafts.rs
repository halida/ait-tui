use super::*;

/// One file attached to the current composer draft. Images are sent inline
/// as base64; other files upload first and reference the daemon-side path.
#[derive(Debug, Clone)]
pub struct DraftAttachment {
    pub path: PathBuf,
    pub file_name: String,
    pub mime_type: String,
    pub size: u64,
}

impl DraftAttachment {
    pub fn is_image(&self) -> bool {
        matches!(
            self.mime_type.as_str(),
            "image/png" | "image/jpeg" | "image/gif" | "image/webp"
        )
    }
}

/// Unsent composer text and attachments owned by one agent. Switching tabs
/// stashes the active draft under the old agent and restores the new one.
#[derive(Debug, Clone, Default)]
pub struct AgentDraft {
    pub composer: Composer,
    pub attachments: Vec<DraftAttachment>,
}

impl AgentDraft {
    fn is_empty(&self) -> bool {
        self.composer.is_empty() && self.attachments.is_empty()
    }
}

fn remove_attachment_files(attachments: &[DraftAttachment]) {
    for attachment in attachments {
        let _ = std::fs::remove_file(&attachment.path);
    }
}

/// MIME type by file extension; unknown types upload as octet-stream.
pub fn mime_for_path(path: &std::path::Path) -> String {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "txt" => "text/plain",
        "md" => "text/markdown",
        "json" => "application/json",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
    .to_owned()
}

pub fn format_file_size(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    if bytes >= MIB {
        format!("{:.1} MiB", bytes as f64 / MIB as f64)
    } else if bytes >= KIB {
        format!("{:.1} KiB", bytes as f64 / KIB as f64)
    } else {
        format!("{bytes} B")
    }
}

/// A composer send waiting for file uploads to finish before the message
/// request goes out. On failure the taken text becomes the draft again.
#[derive(Debug, Clone)]
pub struct PendingSend {
    pub agent_id: String,
    pub text: String,
    pub active_turn_behavior: Option<String>,
    pub images: Vec<Value>,
    pub files: Vec<DraftAttachment>,
    pub uploaded: Vec<Value>,
    pub original: Vec<DraftAttachment>,
}

impl AppState {
    /// Moves the live composer/attachments into `agent_drafts` under the
    /// currently selected agent, dropping empty drafts.
    pub(crate) fn stash_active_draft(&mut self) {
        let Some(agent_id) = self.selected_agent.clone() else {
            self.reset_active_draft();
            return;
        };
        let draft = AgentDraft {
            composer: std::mem::take(&mut self.composer),
            attachments: std::mem::take(&mut self.draft_attachments),
        };
        if draft.is_empty() {
            if let Some(old) = self.agent_drafts.remove(&agent_id) {
                remove_attachment_files(&old.attachments);
            }
        } else if let Some(old) = self.agent_drafts.insert(agent_id, draft) {
            remove_attachment_files(&old.attachments);
        }
    }

    /// Loads the saved draft for `agent_id` into the live composer fields.
    pub(crate) fn restore_agent_draft(&mut self, agent_id: &str) {
        if let Some(draft) = self.agent_drafts.remove(agent_id) {
            self.composer = draft.composer;
            self.draft_attachments = draft.attachments;
        } else {
            self.reset_active_draft();
        }
    }

    /// Clears the live draft and removes its staged attachment files.
    pub(crate) fn reset_active_draft(&mut self) {
        self.composer = Composer::default();
        self.reset_composer_autocomplete_ui();
        remove_attachment_files(&std::mem::take(&mut self.draft_attachments));
    }

    /// Drops an agent's draft, live or saved, including attachment files.
    pub(crate) fn discard_agent_draft(&mut self, agent_id: &str) {
        self.pending_fork_contexts.remove(agent_id);
        self.clear_autocomplete_cache_for_agent(agent_id);
        if self.selected_agent.as_deref() == Some(agent_id) {
            self.reset_active_draft();
        }
        if let Some(draft) = self.agent_drafts.remove(agent_id) {
            remove_attachment_files(&draft.attachments);
        }
    }

    /// Restores a failed upload to the draft of the agent that started it,
    /// even when another tab is currently active.
    pub(crate) fn restore_pending_draft(
        &mut self,
        agent_id: &str,
        text: String,
        attachments: Vec<DraftAttachment>,
    ) {
        if self.selected_agent.as_deref() == Some(agent_id) {
            self.composer.set_text(text);
            remove_attachment_files(&std::mem::replace(&mut self.draft_attachments, attachments));
        } else {
            let mut composer = Composer::default();
            composer.set_text(text);
            if let Some(old) = self.agent_drafts.insert(
                agent_id.to_owned(),
                AgentDraft {
                    composer,
                    attachments,
                },
            ) {
                remove_attachment_files(&old.attachments);
            }
        }
    }

}

impl AppState {
    /// Open the share-file window: prepare a one-shot drop directory on this
    /// host and hand the user a command to run in their local terminal.
    /// The command is also returned as `CopyText` for OSC 52 delivery.
    pub fn open_share_file_modal(&mut self) -> Vec<Action> {
        if self.is_bot_tab_active() {
            self.status_message =
                "Bot 协议暂不支持文件附件，请在输入框使用 @ 引用工作区文件".to_owned();
            return Vec::new();
        }
        if self
            .selected_agent
            .as_deref()
            .is_some_and(is_pending_agent_tab_id)
        {
            self.status_message = "Agent 正在启动中，请等待创建完成…".to_owned();
            return Vec::new();
        }
        if matches!(self.modal, Some(Modal::ShareFile(_))) {
            return Vec::new();
        }
        let short_id = &uuid::Uuid::new_v4().simple().to_string()[..8];
        let drop_dir = std::env::temp_dir().join("ait-tui-share").join(short_id);
        if let Err(error) = std::fs::create_dir_all(&drop_dir) {
            self.status_message = format!("Failed to prepare share folder: {error}");
            return Vec::new();
        }
        let user = std::env::var("USER").unwrap_or_else(|_| "user".to_owned());
        let host = std::fs::read_to_string("/proc/sys/kernel/hostname")
            .ok()
            .and_then(|text| {
                let host = text.trim().to_owned();
                (!host.is_empty()).then_some(host)
            })
            .or_else(|| std::env::var("HOSTNAME").ok())
            .unwrap_or_else(|| "HOST".to_owned());
        let target = format!("{user}@{host}:{}", drop_dir.display());
        let generic_command = format!("scp '<local file path>' {target}");
        let command = format!(
            "f=$(wl-paste 2>/dev/null|head -1);test -z \"$f\"&&f=$(pbpaste 2>/dev/null);f=$(echo \"$f\"|sed 's|^file://||;s/%20/ /g');scp \"$f\" {target}/\"$(basename \"$f\")\""
        );
        self.modal = Some(Modal::ShareFile(ShareFileModal {
            drop_dir,
            command: command.clone(),
            generic_command,
            received: None,
            candidate: None,
            error: None,
        }));
        self.status_message =
            "Share command copied to clipboard; run it in your local terminal".to_owned();
        vec![Action::CopyText { text: command }]
    }

    /// Close the share window and delete its drop directory.
    pub fn close_share_file_modal(&mut self) -> Vec<Action> {
        if let Some(Modal::ShareFile(modal)) = self.modal.take() {
            let _ = std::fs::remove_dir_all(&modal.drop_dir);
        }
        Vec::new()
    }

    /// Called on every UI tick while the share window is open: a file in the
    /// drop directory counts as received once its size stops changing.
    /// Returns true when the visible modal state changed.
    pub fn poll_share_file(&mut self) -> bool {
        let Some(Modal::ShareFile(modal)) = &mut self.modal else {
            return false;
        };
        if modal.received.is_some() {
            return false;
        }
        let mut found: Option<(PathBuf, u64)> = None;
        if let Ok(entries) = std::fs::read_dir(&modal.drop_dir) {
            let mut paths: Vec<PathBuf> = entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.is_file())
                .collect();
            paths.sort();
            if let Some(path) = paths.into_iter().next() {
                let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                found = Some((path, size));
            }
        }
        match found {
            Some((path, size)) if modal.candidate.as_ref() == Some(&(path.clone(), size)) => {
                modal.received = Some(DraftAttachment {
                    file_name: path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "file".to_owned()),
                    mime_type: mime_for_path(&path),
                    path,
                    size,
                });
                modal.error = None;
                true
            }
            other => {
                let changed = modal.candidate != other;
                modal.candidate = other;
                changed
            }
        }
    }

    /// Attach the received file to the current draft and close the window.
    pub fn confirm_share_file_modal(&mut self) -> Vec<Action> {
        let Some(Modal::ShareFile(modal)) = &self.modal else {
            return Vec::new();
        };
        let Some(received) = modal.received.clone() else {
            if let Some(Modal::ShareFile(modal)) = &mut self.modal {
                modal.error = Some(
                    "No file received yet — run the command in your local terminal first"
                        .to_owned(),
                );
            }
            return Vec::new();
        };
        let error = if received.size > MAX_ATTACHMENT_BYTES {
            Some(format!(
                "File too large: {} (max 256 MiB)",
                format_file_size(received.size)
            ))
        } else if received.is_image() && received.size > MAX_IMAGE_ATTACHMENT_BYTES {
            Some(format!(
                "Image too large: {} (max 24 MiB)",
                format_file_size(received.size)
            ))
        } else if !received.is_image() && !self.supports_file_upload() {
            Some(
                "This host does not support file upload — update the host to share files"
                    .to_owned(),
            )
        } else if self.draft_attachments.len() >= MAX_DRAFT_ATTACHMENTS {
            Some(format!(
                "At most {MAX_DRAFT_ATTACHMENTS} attachments per message"
            ))
        } else {
            None
        };
        if let Some(error) = error {
            if let Some(Modal::ShareFile(modal)) = &mut self.modal {
                modal.error = Some(error);
            }
            return Vec::new();
        }
        let name = received.file_name.clone();
        let size = received.size;
        // Move the file out of the drop dir first: closing the modal deletes
        // the drop dir. Same-filesystem rename, copy as fallback.
        let store_dir = std::env::temp_dir()
            .join("ait-tui-drafts")
            .join(&uuid::Uuid::new_v4().simple().to_string()[..8]);
        let mut received = received;
        let dest = store_dir.join(&received.file_name);
        let stored = std::fs::create_dir_all(&store_dir)
            .and_then(|()| std::fs::rename(&received.path, &dest))
            .or_else(|_| std::fs::copy(&received.path, &dest).map(|_| ()));
        if let Err(error) = stored {
            if let Some(Modal::ShareFile(modal)) = &mut self.modal {
                modal.error = Some(format!("Failed to keep the received file: {error}"));
            }
            return Vec::new();
        }
        received.path = dest;
        self.draft_attachments.push(received);
        self.close_share_file_modal();
        self.status_message = format!(
            "Attached {name} ({}) — it is sent with your next message",
            format_file_size(size)
        );
        Vec::new()
    }

    pub fn remove_last_draft_attachment(&mut self) {
        match self.draft_attachments.pop() {
            Some(removed) => {
                let _ = std::fs::remove_file(&removed.path);
                self.status_message = format!("Removed attachment {}", removed.file_name);
            }
            None => {
                self.status_message = "No attachment to remove".to_owned();
            }
        }
    }

    pub fn clear_draft_attachments(&mut self) {
        remove_attachment_files(&std::mem::take(&mut self.draft_attachments));
    }

}

impl AppState {
    pub fn can_rewind_agent(&self, agent: &AgentSnapshot) -> bool {
        !is_bot_tab_id(&agent.id)
            && !is_file_tab_id(&agent.id)
            && self.host_supports_method(&agent.host_id, crate::rewind::AGENT_REWIND_METHOD)
            && agent.rewind.any()
    }

    pub fn open_rewind_modal(&mut self) -> Vec<Action> {
        let Some(agent) = self.current_agent().cloned() else {
            return Vec::new();
        };
        if is_bot_tab_id(&agent.id) || is_file_tab_id(&agent.id) {
            return Vec::new();
        }
        if !self.can_rewind_agent(&agent) {
            self.status_message = "当前 Agent 或主机不支持 Rewind".to_owned();
            return Vec::new();
        }
        let selected = self
            .timeline_views
            .get(&agent.id)
            .and_then(|view| view.selected_entry);
        let Some(index) = selected else {
            self.status_message = "请先用 [ / ] 或点击选中一条用户消息".to_owned();
            return Vec::new();
        };
        self.open_rewind_modal_for_entry(index)
    }

    pub fn open_rewind_modal_for_entry(&mut self, index: usize) -> Vec<Action> {
        let Some(agent) = self.current_agent().cloned() else {
            return Vec::new();
        };
        if !self.can_rewind_agent(&agent) {
            self.status_message = "当前 Agent 或主机不支持 Rewind".to_owned();
            return Vec::new();
        }
        let Some(entry) = self
            .timelines
            .get(&agent.id)
            .and_then(|tl| tl.entries.get(index))
            .cloned()
        else {
            self.status_message = "请先用 [ / ] 或点击选中一条用户消息".to_owned();
            return Vec::new();
        };
        if entry.item_type() != "user_message" {
            self.status_message = "只能回退到用户消息（You）".to_owned();
            return Vec::new();
        }
        let Some(message_id) = entry.message_id().map(str::to_owned) else {
            self.status_message = "该消息缺少 messageId，无法回退".to_owned();
            return Vec::new();
        };
        let options = agent.rewind.available_modes();
        if options.is_empty() {
            self.status_message = "当前 Agent 或主机不支持 Rewind".to_owned();
            return Vec::new();
        }
        let rewound_text = timeline::item_text(&entry.item);
        let host_id = self.host_for_agent(&agent.id);
        self.modal = Some(Modal::Rewind(crate::rewind::RewindModal::new(
            agent.id,
            host_id,
            message_id,
            rewound_text,
            options,
        )));
        Vec::new()
    }

    pub fn rewind_enter_confirm(&mut self) {
        if let Some(Modal::Rewind(modal)) = &mut self.modal
            && !modal.pending
            && modal.selected_mode().is_some()
        {
            modal.step = crate::rewind::RewindStep::Confirm;
            modal.error = None;
        }
    }

    pub fn rewind_back_to_select(&mut self) {
        if let Some(Modal::Rewind(modal)) = &mut self.modal
            && !modal.pending
        {
            modal.step = crate::rewind::RewindStep::SelectMode;
            modal.error = None;
        }
    }

    pub fn reconcile_rewind_modal(&mut self) {
        if let Some(Modal::Rewind(modal)) = &self.modal
            && self.agent_by_id(&modal.agent_id).is_none()
        {
            self.modal = None;
        }
    }

    pub fn submit_rewind_modal(&mut self) -> Vec<Action> {
        let Some(Modal::Rewind(modal)) = &self.modal else {
            return Vec::new();
        };
        if modal.pending || modal.step != crate::rewind::RewindStep::Confirm {
            return Vec::new();
        }
        let Some(mode) = modal.selected_mode() else {
            return Vec::new();
        };
        let agent_id = modal.agent_id.clone();
        let host_id = modal.host_id.clone();
        let message_id = modal.message_id.clone();
        if let Some(Modal::Rewind(modal)) = &mut self.modal {
            modal.pending = true;
            modal.error = None;
        }
        self.status_message = format!("正在{}…", mode.label());
        let params = crate::rewind::build_rewind_params(&agent_id, &message_id, mode);
        let kind = RequestKind::Rewind {
            agent_id: agent_id.clone(),
        };
        vec![self.issue_host_rpc(
            &host_id,
            crate::rewind::AGENT_REWIND_METHOD,
            params,
            kind,
        )]
    }

    pub(crate) fn restore_rewound_draft_if_empty(&mut self, agent_id: &str, rewound_text: &str) -> bool {
        if self.selected_agent.as_deref() == Some(agent_id) {
            if let Some(next) =
                crate::rewind::restore_composer_text_if_empty(self.composer.text(), rewound_text)
            {
                self.composer.set_text(next);
                return true;
            }
            return false;
        }
        let current = self
            .agent_drafts
            .get(agent_id)
            .map(|draft| draft.composer.text())
            .unwrap_or("");
        let Some(next) = crate::rewind::restore_composer_text_if_empty(current, rewound_text)
        else {
            return false;
        };
        let entry = self.agent_drafts.entry(agent_id.to_owned()).or_default();
        entry.composer.set_text(next);
        true
    }

    pub fn can_fork_agent(&self, agent: &AgentSnapshot) -> bool {
        !is_bot_tab_id(&agent.id)
            && !is_file_tab_id(&agent.id)
            && self.host_supports_method(&agent.host_id, crate::fork::AGENT_FORK_CONTEXT_METHOD)
    }

    pub fn current_fork_context(&self) -> Option<&crate::fork::PendingForkContext> {
        self.selected_agent
            .as_deref()
            .and_then(|id| self.pending_fork_contexts.get(id))
    }

    pub fn open_fork_modal(&mut self) -> Vec<Action> {
        if self.pending_fork.is_some() {
            self.status_message = "正在分叉创建 Agent，请稍候…".to_owned();
            return Vec::new();
        }
        let Some(agent) = self.current_agent().cloned() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if is_bot_tab_id(&agent.id) || is_file_tab_id(&agent.id) {
            self.status_message = "当前 Tab 不支持 Fork".to_owned();
            return Vec::new();
        }
        if !self.can_fork_agent(&agent) {
            self.status_message = "当前 Agent 或主机不支持 Fork 消息".to_owned();
            return Vec::new();
        }
        let selected = self
            .timeline_views
            .get(&agent.id)
            .and_then(|view| view.selected_entry);
        let Some(index) = selected else {
            self.status_message = "请先用 [ / ] 或点击选中一条 Assistant 消息".to_owned();
            return Vec::new();
        };
        self.open_fork_modal_for_entry(index)
    }

    pub fn open_fork_modal_for_entry(&mut self, index: usize) -> Vec<Action> {
        if self.pending_fork.is_some() {
            self.status_message = "正在分叉创建 Agent，请稍候…".to_owned();
            return Vec::new();
        }
        let Some(agent) = self.current_agent().cloned() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if is_bot_tab_id(&agent.id) || is_file_tab_id(&agent.id) {
            self.status_message = "当前 Tab 不支持 Fork".to_owned();
            return Vec::new();
        }
        if !self.can_fork_agent(&agent) {
            self.status_message = "当前 Agent 或主机不支持 Fork 消息".to_owned();
            return Vec::new();
        }
        if agent.provider.trim().is_empty() || agent.cwd.trim().is_empty() {
            self.status_message = "当前 Agent 缺少 provider 或工作目录，无法分叉".to_owned();
            return Vec::new();
        }
        let Some(entry) = self
            .timelines
            .get(&agent.id)
            .and_then(|timeline| timeline.entries.get(index))
            .cloned()
        else {
            self.status_message = "请先用 [ / ] 或点击选中一条 Assistant 消息".to_owned();
            return Vec::new();
        };
        if entry.item_type() != "assistant_message" {
            self.status_message = "只能分叉 Assistant 消息".to_owned();
            return Vec::new();
        }
        let Some(message_id) = entry.message_id().map(str::to_owned) else {
            self.status_message = "该消息缺少 messageId，无法分叉".to_owned();
            return Vec::new();
        };
        let host_id = self.host_for_agent(&agent.id);
        let preview = crate::fork::compact_preview(&timeline::item_text(&entry.item), 120);
        let workspace_id = agent
            .workspace_id
            .clone()
            .or_else(|| self.selected_workspace.clone())
            .unwrap_or_else(|| self.agent_workspace_id(&agent));
        let mut fork_agents: Vec<crate::fork::ForkTargetAgent> = self
            .agents_in_workspace(&workspace_id)
            .into_iter()
            .filter(|other| {
                other.archived_at.is_none()
                    && !other.bot_dispatched
                    && !is_bot_tab_id(&other.id)
                    && !is_file_tab_id(&other.id)
                    && !other.provider.trim().is_empty()
                    && !other.cwd.trim().is_empty()
            })
            .map(crate::fork::ForkTargetAgent::from_agent)
            .collect();
        if let Some(pos) = fork_agents.iter().position(|target| target.id == agent.id) {
            let source = fork_agents.remove(pos);
            fork_agents.insert(0, source);
        } else {
            fork_agents.insert(0, crate::fork::ForkTargetAgent::from_agent(&agent));
        }
        let draft = crate::fork::ForkDraft::new(
            &agent,
            host_id.clone(),
            message_id,
            preview,
        );
        let cache = self.fork_models_cache_for_host(&host_id);
        let can_models = self.supports_method_for_host(&host_id, "provider.models.list.request");
        let mut modal = NewAgentModal {
            fork: Some(draft),
            fork_agents,
            fork_agent_idx: 0,
            focus: ModalFocus::Search,
            ..Default::default()
        };
        let selected = modal.select_fork_agent(0, &cache);
        if !can_models {
            modal.selector.models_loading = false;
        }
        self.modal = Some(Modal::NewAgent(modal));
        if !can_models {
            return Vec::new();
        }
        selected
            .map(|(provider, cwd)| vec![self.fork_fetch_models_action(&host_id, &provider, &cwd)])
            .unwrap_or_default()
    }

    fn fork_models_cache_for_host(&self, host_id: &str) -> HashMap<String, Vec<ModelInfo>> {
        let mut cache = HashMap::new();
        let cache_key = self.bot_catalog_cache_key(host_id);
        if let Some(models) = self.bot_catalog_cache.models.get(&cache_key) {
            cache.extend(models.iter().map(|(key, value)| (key.clone(), value.clone())));
        }
        if effective_host_id(host_id) == LOCAL_HOST_ID {
            cache.extend(
                self.provider_models_cache
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
        }
        cache
    }

    fn fork_fetch_models_action(&mut self, host_id: &str, provider: &str, cwd: &str) -> Action {
        let mut params = json!({ "provider": provider });
        if !cwd.trim().is_empty() {
            params["cwd"] = json!(cwd);
        }
        self.issue_host_rpc(
            host_id,
            "provider.models.list.request",
            params,
            RequestKind::ForkModels {
                provider: provider.to_owned(),
            },
        )
    }

    fn after_fork_agent_change(
        &mut self,
        host_id: &str,
        selected: Option<(String, String)>,
    ) -> Vec<Action> {
        let Some((provider, cwd)) = selected else {
            return Vec::new();
        };
        if !self.supports_method_for_host(host_id, "provider.models.list.request") {
            if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                modal.selector.models_loading = false;
            }
            return Vec::new();
        }
        vec![self.fork_fetch_models_action(host_id, &provider, &cwd)]
    }

    pub(crate) fn new_agent_fork_move_agent(
        &mut self,
        delta: isize,
        page: bool,
    ) -> Vec<Action> {
        let host_id = match &self.modal {
            Some(Modal::NewAgent(modal)) if modal.fork.is_some() => {
                modal.fork.as_ref().map(|fork| fork.host_id.clone())
            }
            _ => None,
        };
        let Some(host_id) = host_id else {
            return Vec::new();
        };
        let cache = self.fork_models_cache_for_host(&host_id);
        let selected = match &mut self.modal {
            Some(Modal::NewAgent(modal)) if modal.fork.is_some() => {
                let len = modal.fork_agents.len();
                if len == 0 {
                    return Vec::new();
                }
                let current = modal.fork_agent_idx.min(len - 1) as isize;
                let next = if page {
                    (current + delta).clamp(0, len as isize - 1)
                } else {
                    (current + delta).rem_euclid(len as isize)
                } as usize;
                modal.focus = ModalFocus::Provider;
                modal.select_fork_agent(next, &cache)
            }
            _ => None,
        };
        self.after_fork_agent_change(&host_id, selected)
    }

    pub(crate) fn new_agent_fork_select_agent(&mut self, index: usize) -> Vec<Action> {
        let host_id = match &self.modal {
            Some(Modal::NewAgent(modal)) if modal.fork.is_some() => {
                modal.fork.as_ref().map(|fork| fork.host_id.clone())
            }
            _ => None,
        };
        let Some(host_id) = host_id else {
            return Vec::new();
        };
        let cache = self.fork_models_cache_for_host(&host_id);
        let selected = match &mut self.modal {
            Some(Modal::NewAgent(modal)) if modal.fork.is_some() => {
                let selected = modal.select_fork_agent(index, &cache);
                if selected.is_some() {
                    modal.focus = ModalFocus::Provider;
                }
                selected
            }
            _ => None,
        };
        self.after_fork_agent_change(&host_id, selected)
    }

    pub(crate) fn submit_fork_new_agent_modal(&mut self) -> Vec<Action> {
        let Some(Modal::NewAgent(modal)) = &self.modal else {
            return Vec::new();
        };
        let Some(draft) = modal.fork.clone() else {
            return Vec::new();
        };
        let Some(target) = modal.selected_fork_agent().cloned() else {
            if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                modal.error = Some("请选择目标 Agent".to_owned());
            }
            self.status_message = "请选择目标 Agent".to_owned();
            return Vec::new();
        };
        let model = modal
            .selected_model()
            .map(|model| model.id.clone())
            .or_else(|| {
                let desired = modal.desired_model.trim();
                (!desired.is_empty()).then(|| desired.to_owned())
            });
        let models = modal.models.clone();
        let validation_error = if target.provider.trim().is_empty() {
            Some("目标 Agent 缺少 provider".to_owned())
        } else if target.cwd.trim().is_empty() {
            Some("目标 Agent 缺少工作目录".to_owned())
        } else if let Some(model_id) = model.as_deref()
            && !models.is_empty()
            && !models.iter().any(|item| item.id == model_id)
        {
            Some(format!("所选模型不可用：{model_id}"))
        } else {
            None
        };
        if let Some(error) = validation_error {
            if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                modal.error = Some(error.clone());
            }
            self.status_message = error;
            return Vec::new();
        }
        if self.pending_fork.is_some() {
            let error = "已有分叉任务进行中，请稍候".to_owned();
            if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                modal.error = Some(error.clone());
            }
            self.status_message = error;
            return Vec::new();
        }
        let host_id = draft.host_id.clone();
        if !self.host_supports_method(&host_id, crate::fork::AGENT_FORK_CONTEXT_METHOD) {
            let error = "当前 Agent 或主机不支持 Fork 消息".to_owned();
            if let Some(Modal::NewAgent(modal)) = &mut self.modal {
                modal.error = Some(error.clone());
            }
            self.status_message = error;
            return Vec::new();
        }
        let mut pending = crate::fork::PendingFork::new(draft.clone(), &target, model);
        if pending.workspace_id.is_none() {
            pending.workspace_id = self.selected_workspace.clone();
        }
        let placeholder = PendingNewAgent {
            tab_id: pending.tab_id.clone(),
            host_id: effective_host_id(&pending.draft.host_id).to_owned(),
            workspace_id: pending.workspace_id.clone(),
            provider: pending.provider.clone(),
            model: pending.model.clone(),
            cwd: pending.cwd.clone(),
        };
        let params = crate::fork::build_fork_context_params(
            &draft.source_agent_id,
            &draft.boundary_message_id,
        );
        self.last_agent_selection = Some((target.provider.clone(), pending.model.clone()));
        self.modal = None;
        self.mode = InputMode::Normal;
        let pending_tab_id = self.add_pending_new_agent(placeholder);
        let mut actions = self.select_agent(pending_tab_id);
        self.focus = Focus::Timeline;
        self.pending_fork = Some(pending);
        self.status_message = crate::fork::ForkStage::RequestingContext.label().to_owned();
        actions.push(self.issue_host_rpc(
            &host_id,
            crate::fork::AGENT_FORK_CONTEXT_METHOD,
            params,
            RequestKind::ForkContext,
        ));
        actions
    }

    pub(crate) fn handle_fork_context_result(&mut self, _host_id: &str, result: &Value) -> Vec<Action> {
        let Some(pending) = self.pending_fork.as_ref() else {
            return Vec::new();
        };
        if pending.stage != crate::fork::ForkStage::RequestingContext {
            return Vec::new();
        }
        match crate::fork::parse_fork_context_response(result) {
            Err(error) => {
                let tab_id = self.pending_fork.take().map(|pending| pending.tab_id);
                let actions = tab_id
                    .map(|tab_id| self.remove_pending_agent_tab(&tab_id, true))
                    .unwrap_or_default();
                self.status_message = error;
                actions
            }
            Ok(payload) => {
                let (host_id, params) = {
                    let Some(pending) = self.pending_fork.as_mut() else {
                        return Vec::new();
                    };
                    pending.attachment = Some(payload.attachment);
                    pending.item_count = payload.item_count;
                    pending.stage = crate::fork::ForkStage::CreatingAgent;
                    (
                        pending.draft.host_id.clone(),
                        crate::fork::build_fork_create_params(pending),
                    )
                };
                self.status_message = crate::fork::ForkStage::CreatingAgent.label().to_owned();
                vec![self.issue_host_rpc(
                    &host_id,
                    crate::fork::AGENT_CREATE_METHOD,
                    params,
                    RequestKind::ForkCreate,
                )]
            }
        }
    }

    pub(crate) fn handle_fork_create_result(&mut self, host_id: &str, result: &Value) -> Vec<Action> {
        let Some(pending) = self.pending_fork.clone() else {
            return Vec::new();
        };
        match crate::fork::parse_create_agent_response(result) {
            Err(error) => {
                self.pending_fork = None;
                let actions = self.remove_pending_agent_tab(&pending.tab_id, true);
                self.status_message = error;
                actions
            }
            Ok(created) => {
                let Some(attachment) = pending.attachment.clone() else {
                    self.pending_fork = None;
                    let actions = self.remove_pending_agent_tab(&pending.tab_id, true);
                    self.status_message = "分叉失败：缺少对话上下文附件".to_owned();
                    return actions;
                };
                let agent_id = created.agent_id.clone();
                let actions = self.handle_new_agent_create_result(host_id, result, &pending.tab_id);
                if let Some(agent) = self.agents.iter_mut().find(|agent| agent.id == agent_id) {
                    if agent.provider.trim().is_empty() {
                        agent.provider = pending.provider.clone();
                    }
                    if agent.model.is_none() {
                        agent.model = pending.model.clone();
                    }
                    if agent.cwd.trim().is_empty() {
                        agent.cwd = pending.cwd.clone();
                    }
                    if agent.workspace_id.is_none() {
                        agent.workspace_id = pending.workspace_id.clone();
                    }
                    if agent.mode_id.is_none() {
                        agent.mode_id = pending.mode_id.clone();
                    }
                    if agent.mode.is_none() {
                        agent.mode = pending.mode_id.clone();
                    }
                    if agent.thinking.is_none() {
                        agent.thinking = pending.thinking_option_id.clone();
                    }
                    let title_missing = agent
                        .title
                        .as_deref()
                        .map(str::trim)
                        .unwrap_or("")
                        .is_empty()
                        || agent
                            .title
                            .as_deref()
                            .is_some_and(|title| title.starts_with("启动中"));
                    if title_missing {
                        agent.title = Some(pending.draft.new_title.clone());
                    }
                }
                self.pending_fork_contexts.insert(
                    agent_id.clone(),
                    crate::fork::PendingForkContext {
                        attachment,
                        item_count: pending.item_count,
                        source_agent_id: pending.draft.source_agent_id.clone(),
                    },
                );
                self.pending_fork = None;
                self.mode = InputMode::Normal;
                self.status_message = format!(
                    "已分叉到新 Tab（{} 条上下文将在下一条消息附带）",
                    pending.item_count
                );
                actions
            }
        }
    }

}

impl AppState {
    /// Whether the current Agent Tab is waiting for the user's confirmation
    /// (a finished turn with no pending permission review).
    pub fn current_agent_awaiting_confirmation(&self) -> bool {
        if self.is_file_tab_active() {
            return false;
        }
        let Some(agent) = self.current_agent() else {
            return false;
        };
        if agent.has_pending_permission() {
            return false;
        }
        !matches!(
            agent.status.as_str(),
            "running" | "initializing" | "error" | "failed" | "closed"
        )
    }

    /// Quick reply from the Agent Tab Normal mode: `y` sends "yes, continue"
    /// and `d` sends "no, deny" without entering Insert mode.
    pub fn quick_reply_current(&mut self, affirmative: bool) -> Vec<Action> {
        let Some(agent_id) = self.selected_agent.clone() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        let Some(agent) = self.agent_by_id(&agent_id) else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if agent.has_pending_permission() {
            return self.resolve_current_permission(affirmative);
        }
        if matches!(agent.status.as_str(), "running" | "initializing") {
            self.status_message = "Agent is still running".to_owned();
            return Vec::new();
        }
        if matches!(agent.status.as_str(), "error" | "failed" | "closed") {
            self.status_message = "Agent is not waiting for confirmation".to_owned();
            return Vec::new();
        }
        let text = if affirmative {
            "yes, continue"
        } else {
            "no, deny"
        };
        if self.is_bot_tab_active() {
            return self.send_bot_text(text.to_owned());
        }
        if self.pending_send.is_some() {
            self.status_message = "Waiting for the previous upload to finish…".to_owned();
            return Vec::new();
        }
        let attachments = self
            .pending_fork_contexts
            .get(&agent_id)
            .map(|context| vec![context.attachment.clone()])
            .unwrap_or_default();
        self.status_message = "Sending message…".to_owned();
        vec![self.send_message_action(
            agent_id,
            text.to_owned(),
            None,
            Vec::new(),
            attachments,
        )]
    }

    pub fn resolve_current_permission(&mut self, allow: bool) -> Vec<Action> {
        let Some((agent, permission)) = self.current_permission() else {
            self.status_message = "No pending permission on current agent".to_owned();
            return Vec::new();
        };
        if permission.question_form().is_some() {
            if allow {
                self.open_question_modal();
            } else {
                self.status_message =
                    "Question requires form — press y to answer or dismiss inside".to_owned();
            }
            return Vec::new();
        }
        let agent_id = permission.action_agent_id(&agent.id).to_owned();
        let host_id = effective_host_id(&agent.host_id).to_owned();
        let request_id = permission.id.clone();
        let requesting_agent_id = permission.requesting_agent_id.clone();
        let behavior = if allow { "allow" } else { "deny" };
        let selected_action_id = permission.preferred_action(allow).map(|action| action.id);
        self.status_message = format!(
            "{} permission {}",
            if allow { "Allowing" } else { "Denying" },
            short_id(&request_id)
        );
        vec![self.resolve_permission_action(PermissionResolve {
            agent_id,
            host_id,
            request_id,
            behavior: behavior.to_owned(),
            selected_action_id,
            requesting_agent_id,
            updated_input: None,
            message: None,
        })]
    }

    pub fn send_current_composer(&mut self) -> Vec<Action> {
        let behavior = (self.current_agent_running() && !self.is_bot_tab_active())
            .then(|| self.settings.general.send_behavior.as_str().to_owned());
        self.send_composer_with_behavior(behavior)
    }

    /// Ctrl+J: queue behind the active turn; when the saved default behavior
    /// is `queue`, reverse the shortcut to steer immediately instead.
    pub fn queue_current_composer(&mut self) -> Vec<Action> {
        let behavior = self.current_agent_running().then(|| {
            if self.settings.general.send_behavior == crate::settings::SendBehavior::Queue {
                "steer"
            } else {
                "queue"
            }
            .to_owned()
        });
        self.send_composer_with_behavior(behavior)
    }

    pub(crate) fn send_composer_with_behavior(&mut self, active_turn_behavior: Option<String>) -> Vec<Action> {
        if self.is_bot_tab_active() {
            let queued = active_turn_behavior.as_deref() == Some("queue")
                || self
                    .active_bot()
                    .is_some_and(|modal| modal.turns.iter().any(|turn| turn.is_pending()));
            if queued {
                return self.send_bot_message_with_behavior(true);
            }
            return self.send_bot_message();
        }
        let Some(agent_id) = self.selected_agent.clone() else {
            self.status_message = "No agent selected".to_owned();
            return Vec::new();
        };
        if is_pending_agent_tab_id(&agent_id) {
            self.status_message = "Agent 正在启动中，请等待创建完成…".to_owned();
            return Vec::new();
        }
        if self.pending_send.is_some() {
            self.status_message = "Waiting for the previous upload to finish…".to_owned();
            return Vec::new();
        }
        let text = self.composer.text().to_owned();
        if let Some(question) = crate::side_questions::parse_btw_command(&text) {
            let host_id = self.host_for_agent(&agent_id);
            if self.host_supports_side_questions(&host_id)
                && !self.provider_declares_btw_command(&agent_id)
            {
                if !self.draft_attachments.is_empty() {
                    self.status_message = "侧边追问不支持附件，请先移除附件".to_owned();
                    return Vec::new();
                }
                let question = question.to_owned();
                let _ = self.composer.take();
                self.reset_composer_autocomplete_ui();
                return if question.is_empty() {
                    self.open_side_questions_modal()
                } else {
                    self.open_side_questions_with_question(question)
                };
            }
        }
        if text.trim().is_empty() && self.draft_attachments.is_empty() {
            self.status_message = "Empty message not sent".to_owned();
            return Vec::new();
        }
        // Images go inline as base64; other files upload first and the
        // returned `uploaded_file` attachments ride along with the message.
        let mut images: Vec<Value> = Vec::new();
        let mut files: Vec<DraftAttachment> = Vec::new();
        for attachment in &self.draft_attachments {
            if attachment.is_image() {
                match std::fs::read(&attachment.path) {
                    Ok(bytes) => images.push(json!({
                        "data": BASE64.encode(bytes),
                        "mimeType": attachment.mime_type,
                    })),
                    Err(error) => {
                        self.status_message = format!(
                            "Cannot read attached file {}: {error}",
                            attachment.file_name
                        );
                        return Vec::new();
                    }
                }
            } else {
                files.push(attachment.clone());
            }
        }
        if !files.is_empty() && self.host_for_agent(&agent_id) != LOCAL_HOST_ID {
            // Uploaded files land on the local daemon; a remote-host agent
            // could not read them back by path. Images (inline) still work.
            self.status_message =
                "File attachments only work with local agents; remove the file or pick a local agent"
                    .to_owned();
            return Vec::new();
        }
        let original = self.draft_attachments.clone();
        let text = self.composer.take();
        self.reset_composer_autocomplete_ui();
        let queued = active_turn_behavior.as_deref() == Some("queue");
        let verb = if queued {
            "Message queued"
        } else {
            "Sending message…"
        };
        if files.is_empty() {
            self.clear_draft_attachments();
            self.status_message = verb.to_owned();
            let attachments = self
                .pending_fork_contexts
                .get(&agent_id)
                .map(|context| vec![context.attachment.clone()])
                .unwrap_or_default();
            return vec![self.send_message_action(
                agent_id,
                text,
                active_turn_behavior,
                images,
                attachments,
            )];
        }
        self.draft_attachments.clear();
        self.pending_send = Some(PendingSend {
            agent_id,
            text,
            active_turn_behavior,
            images,
            files,
            uploaded: Vec::new(),
            original,
        });
        self.status_message = "Uploading attachment…".to_owned();
        self.next_upload_action().into_iter().collect()
    }

    pub(crate) fn next_upload_action(&mut self) -> Option<Action> {
        let pending = self.pending_send.as_mut()?;
        let file = pending.files.first()?.clone();
        let request_id = uuid::Uuid::new_v4().to_string();
        let agent_id = pending.agent_id.clone();
        self.pending_requests.insert(
            request_id.clone(),
            PendingRequest {
                request_id: request_id.clone(),
                host_id: LOCAL_HOST_ID.to_owned(),
                method: FILE_UPLOAD_METHOD.to_owned(),
                workspace_id: None,
                agent_id: Some(agent_id),
                kind: RequestKind::Generic,
            },
        );
        let action = Action::UploadFile {
            request_id,
            params: json!({
                "fileName": file.file_name,
                "mimeType": file.mime_type,
                "size": file.size,
                "modifiedAt": chrono::Utc::now().to_rfc3339(),
            }),
            path: file.path.clone(),
        };
        if let Some(pending) = self.pending_send.as_mut() {
            pending.files.remove(0);
        }
        Some(action)
    }

    pub(crate) fn finalize_pending_send(&mut self) -> Vec<Action> {
        let Some(pending) = self.pending_send.take() else {
            return Vec::new();
        };
        for attachment in &pending.original {
            let _ = std::fs::remove_file(&attachment.path);
        }
        let queued = pending.active_turn_behavior.as_deref() == Some("queue");
        self.status_message = if queued {
            "Message queued".to_owned()
        } else {
            "Sending message…".to_owned()
        };
        let mut attachments = pending.uploaded;
        if let Some(context) = self.pending_fork_contexts.get(&pending.agent_id) {
            attachments.push(context.attachment.clone());
        }
        vec![self.send_message_action(
            pending.agent_id,
            pending.text,
            pending.active_turn_behavior,
            pending.images,
            attachments,
        )]
    }

    pub(crate) fn fail_pending_send(&mut self, message: String) {
        let Some(pending) = self.pending_send.take() else {
            return;
        };
        self.restore_pending_draft(&pending.agent_id, pending.text, pending.original);
        self.status_message = message;
    }

}

