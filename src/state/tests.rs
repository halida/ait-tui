    use super::*;
    use serde_json::json;

    #[test]
    fn agent_list_and_events_update_pending_permissions() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        let actions = state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "codex", "status": "running",
                              "title": "fix bug", "pendingPermissions": []}
                }]
            }),
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.timeline.get.request"
                    && params["agentId"] == "a1"
                    && params.get("allowCached").is_none()
        )));

        let actions = state.on_event(
            "agent_stream",
            &json!({
                "agentId": "a1",
                "event": {"type": "permission_requested", "request": {
                    "id": "perm-1", "provider": "codex", "name": "bash", "kind": "tool",
                    "detail": {"type": "shell", "command": "cargo test"}
                }}
            }),
        );
        assert!(actions.is_empty());
        assert_eq!(state.total_pending_permissions(), 1);
        let resolve = state.resolve_current_permission(true);
        assert!(matches!(
            resolve.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.permission.resolve.request"
                    && params["requestId"] == "perm-1"
                    && params["response"]["behavior"] == "allow"
        ));

        state.on_event(
            "agent_stream",
            &json!({"agentId":"a1","event":{"type":"permission_resolved","requestId":"perm-1"}}),
        );
        assert_eq!(state.total_pending_permissions(), 0);
        assert!(state.current_permission().is_none());
    }

    #[test]
    fn resolve_permission_selects_allow_and_deny_review_actions() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "codex", "status": "running",
                              "title": "plan", "pendingPermissions": []}
                }]
            }),
        );
        state.selected_agent = Some("a1".to_owned());
        state.on_event(
            "agent_stream",
            &json!({
                "agentId": "a1",
                "event": {"type": "permission_requested", "request": {
                    "id": "perm-plan", "provider": "codex", "name": "CodexPlanApproval",
                    "kind": "plan",
                    "actions": [
                        {"id": "dismiss", "label": "Dismiss", "behavior": "deny",
                         "variant": "danger", "intent": "dismiss"},
                        {"id": "implement", "label": "Implement", "behavior": "allow",
                         "variant": "primary", "intent": "implement"}
                    ]
                }}
            }),
        );
        let allow = state.resolve_current_permission(true);
        assert!(matches!(
            allow.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.permission.resolve.request"
                    && params["response"]["behavior"] == "allow"
                    && params["response"]["selectedActionId"] == "implement"
        ));
        let deny = state.resolve_current_permission(false);
        assert!(matches!(
            deny.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.permission.resolve.request"
                    && params["response"]["behavior"] == "deny"
                    && params["response"]["selectedActionId"] == "dismiss"
        ));
    }

    #[test]
    fn quick_reply_sends_yes_continue_and_no_deny_without_touching_draft() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        let mut agent = AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            status: "idle".to_owned(),
            ..Default::default()
        };
        state.agents.push(agent.clone());
        state.selected_agent = Some("a1".to_owned());
        state.composer.set_text("unsent draft");
        assert!(state.current_agent_awaiting_confirmation());

        let yes = state.quick_reply_current(true);
        assert!(matches!(
            yes.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.message.send.request"
                    && params["agentId"] == "a1"
                    && params["text"] == "yes, continue"
        ));
        let no = state.quick_reply_current(false);
        assert!(matches!(
            no.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.message.send.request"
                    && params["agentId"] == "a1"
                    && params["text"] == "no, deny"
        ));
        assert_eq!(state.composer.text(), "unsent draft");

        // Pending permission review still takes precedence in quick_reply_current.
        agent.pending_permissions.push(
            PendingPermission::from_value(&json!({
                "id": "perm-1", "provider": "codex", "name": "bash", "kind": "tool",
                "actions": [{"id": "allow", "label": "Allow", "behavior": "allow",
                             "variant": "primary"}]
            }))
            .expect("permission"),
        );
        state.agents[0] = agent;
        assert!(!state.current_agent_awaiting_confirmation());
        let review = state.quick_reply_current(true);
        assert!(matches!(
            review.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.permission.resolve.request"
                    && params["requestId"] == "perm-1"
                    && params["response"]["behavior"] == "allow"
        ));

        // Running agents are not waiting for confirmation.
        state.agents[0].pending_permissions.clear();
        state.agents[0].status = "running".to_owned();
        assert!(!state.current_agent_awaiting_confirmation());
        let running = state.quick_reply_current(true);
        assert!(running.is_empty());
        assert_eq!(state.status_message, "Agent is still running");
    }

    #[test]
    fn cached_timeline_page_is_shown_then_revalidated() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "0.3.21",
                "features": ["agent-timeline-cached-reads-v1"]
            }),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: Vec::new(),
        });
        assert!(state.supports_cached_timeline());

        let actions = state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "opencode", "status": "idle",
                              "title": "cached", "pendingPermissions": []}
                }]
            }),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.timeline.get.request"
                    && params["agentId"] == "a1"
                    && params["allowCached"] == true
        )));

        let actions = state.on_rpc_result(
            "agent.timeline.get.request",
            json!({
                "agentId": "a1",
                "epoch": "e1",
                "historyNeedsRefresh": true,
                "entries": [{
                    "provider": "opencode", "timestamp": "t1",
                    "seqStart": 1, "seqEnd": 1,
                    "item": {"type": "user_message", "text": "history"}
                }]
            }),
        );
        assert_eq!(state.current_timeline().unwrap().entries.len(), 1);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.timeline.get.request"
                    && params["agentId"] == "a1"
                    && params.get("allowCached").is_none()
        ));

        let actions = state.on_rpc_result(
            "agent.timeline.get.request",
            json!({
                "agentId": "a1",
                "epoch": "e1",
                "entries": [{
                    "provider": "opencode", "timestamp": "t1",
                    "seqStart": 1, "seqEnd": 1,
                    "item": {"type": "user_message", "text": "history"}
                }]
            }),
        );
        assert!(actions.is_empty());
        assert_eq!(state.current_timeline().unwrap().entries.len(), 1);
    }

    #[test]
    fn online_modal_selects_entry_and_handles_custom_url() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.open_online_modal();
        assert!(matches!(state.modal, Some(Modal::Online(_))));
        // Keep the assertion deterministic across local/SSH test environments.
        if let Some(Modal::Online(modal)) = &mut state.modal {
            modal.manual = false;
        }
        state.move_online_choice(2);
        let actions = state.confirm_online_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::OnlineLogin {
                entry: OnlineEntry::Global,
                manual: false
            }]
        ));
        assert!(state.online_active);
        assert_eq!(state.online.phase, OnlinePhase::SigningIn);
        let actions = state.online_logout();
        assert!(matches!(actions.as_slice(), [Action::OnlineLogout]));
        assert!(!state.online_active);

        state.open_online_modal();
        if let Some(Modal::Online(modal)) = &mut state.modal {
            modal.choice = 3;
            modal.editing_custom = false;
            modal.custom_url = Composer::default();
            modal.error = None;
            modal.manual = false;
        }
        assert!(state.confirm_online_modal().is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::Online(modal)) if modal.editing_custom
        ));
        for ch in "https://example.org/api".chars() {
            if let Some(Modal::Online(modal)) = &mut state.modal {
                modal.custom_url.insert_char(ch);
            }
        }
        let actions = state.confirm_online_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::OnlineLogin { entry: OnlineEntry::Custom(center), manual: false }]
                if center == "https://example.org/api"
        ));

        state.online_logout();
        state.apply_online_snapshot(OnlineSnapshot {
            center: "https://aitapp.cn/api".to_owned(),
            name: "User".to_owned(),
            phase: OnlinePhase::Online,
            ..Default::default()
        });
        assert!(state.online_active);
        assert_eq!(state.online.name, "User");
        state.apply_online_snapshot(OnlineSnapshot::default());
        assert!(!state.online_active);
    }

    #[test]
    fn new_agent_defaults_to_last_selected_agent_and_keeps_selection_after_lists_load() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "opencode", "model": "m2",
                              "cwd": "/tmp/w", "status": "idle",
                              "title": "current", "pendingPermissions": []}
                }]
            }),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        state.provider_models_cache.insert(
            "opencode".to_owned(),
            vec![
                ModelInfo {
                    id: "m1".to_owned(),
                    label: "M1".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                },
                ModelInfo {
                    id: "m2".to_owned(),
                    label: "M2".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                },
            ],
        );

        let actions = state.open_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == "provider.available.list.request"
        ));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.focus, ModalFocus::Search);
        assert_eq!(modal.desired_provider, "opencode");
        assert_eq!(modal.desired_model, "m2");
        assert_eq!(modal.model_idx, 1);
        assert_eq!(modal.models.len(), 2);

        // providers 到达后仍定位到上次的 provider，并为全部可用 provider
        // 拉取模型（未缓存的 codex + 当前选中的 opencode 刷新）。
        let actions = state.on_rpc_result(
            "provider.available.list.request",
            json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true}
            ]}),
        );
        assert!(matches!(
            actions.as_slice(),
            [
                Action::Rpc(RpcRequest { method: first_method, params: first_params, .. }),
                Action::Rpc(RpcRequest { method: second_method, params: second_params, .. }),
            ] if first_method == "provider.models.list.request"
                && second_method == "provider.models.list.request"
                && first_params["provider"] == "codex"
                && second_params["provider"] == "opencode"
        ));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.provider_idx, 1);
        assert_eq!(modal.desired_model, "m2");
        assert_eq!(modal.focus, ModalFocus::Search);

        // 最新模型列表返回后按 id 保持上次模型选中。
        state.on_rpc_result(
            "provider.models.list.request",
            json!({
                "provider": "opencode",
                "models": [
                    {"id": "m0", "label": "M0"},
                    {"id": "m1", "label": "M1"},
                    {"id": "m2", "label": "M2"}
                ]
            }),
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.model_idx, 2);
        assert_eq!(modal.desired_model, "m2");
    }

    #[test]
    fn new_agent_global_model_search_matches_across_providers_and_applies_selection() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "opencode", "model": "m1",
                              "cwd": "/tmp/w", "status": "idle",
                              "title": "current", "pendingPermissions": []}
                }]
            }),
        );
        state.provider_models_cache.insert(
            "codex".to_owned(),
            vec![ModelInfo {
                id: "gpt-5".to_owned(),
                label: "GPT-5".to_owned(),
                thinking_options: vec![],
                default_thinking_option_id: None,
            }],
        );
        state.provider_models_cache.insert(
            "opencode".to_owned(),
            vec![ModelInfo {
                id: "m1".to_owned(),
                label: "Model One".to_owned(),
                thinking_options: vec![],
                default_thinking_option_id: None,
            }],
        );
        state.open_new_agent_modal();
        state.on_rpc_result(
            "provider.available.list.request",
            json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true}
            ]}),
        );
        // 其他 provider 的模型响应不应覆盖当前选中 provider 的模型列表。
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [{"id": "gpt-5", "label": "GPT-5"}]}),
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.models.first().map(|m| m.id.as_str()), Some("m1"));
        let all = modal.global_matches(&state.provider_models_cache);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].0, "codex");
        assert_eq!(all[1].0, "opencode");

        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.focus = ModalFocus::Search;
            modal.search_filter = "gpt".to_owned();
        }
        state.move_new_agent_search(1);
        assert!(state.choose_new_agent_search_match());
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.focus, ModalFocus::Prompt);
        assert_eq!(modal.desired_provider, "codex");
        assert_eq!(modal.desired_model, "gpt-5");
        assert_eq!(modal.models.first().map(|m| m.id.as_str()), Some("gpt-5"));
        assert!(modal.search_filter.is_empty());

        let actions = state.submit_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.create.request"
                    && params["config"]["provider"] == "codex"
                    && params["config"]["model"] == "gpt-5"
        ));
        assert!(
            state.modal.is_none(),
            "submit must close the modal immediately"
        );
    }

    #[test]
    fn new_agent_submit_closes_modal_immediately_enters_placeholder_and_binds_on_result() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces.push(Workspace {
            id: "w1".to_owned(),
            name: "w1".to_owned(),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.focus = Focus::Sidebar;
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "codex", "model": "gpt-5",
                              "cwd": "/tmp/w", "workspaceId": "w1", "status": "idle",
                              "title": "current", "pendingPermissions": []}
                }]
            }),
        );
        state.open_new_agent_modal();
        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.prompt.set_text("fix login");
        }
        let actions = state.submit_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.create.request"
                    && params["config"]["provider"] == "codex"
                    && params["initialPrompt"] == "fix login"
        ));
        let create_req_id = actions[0].rpc_request_id().expect("request id").to_owned();
        assert!(state.modal.is_none(), "modal closes before create response");
        assert_eq!(state.focus, Focus::Timeline);
        assert_eq!(state.status_message, "Creating agent with codex…");
        let placeholder_id = state
            .selected_agent
            .clone()
            .expect("placeholder tab selected immediately");
        assert!(is_pending_agent_tab_id(&placeholder_id));
        assert_eq!(state.pending_new_agents.len(), 1);
        assert!(
            state
                .tab_agents_in_workspace("w1")
                .iter()
                .any(|agent| agent.id == placeholder_id
                    && agent.status == "initializing"
                    && agent.provider == "codex"
                    && agent.model.as_deref() == Some("gpt-5"))
        );

        // Actions that need a real daemon agent are safely blocked on the
        // placeholder tab without issuing RPCs, while drafting is preserved.
        assert!(state.open_model_picker().is_empty());
        assert!(state.modal.is_none());
        assert!(state.open_rename_agent_modal().is_empty());
        assert!(state.modal.is_none());
        assert!(state.copy_current_agent_id().is_empty());
        state.composer.set_text("follow-up draft");
        assert!(state.send_current_composer().is_empty());
        assert_eq!(state.composer.text(), "follow-up draft");

        let actions = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.create.request".to_owned(),
            request_id: create_req_id,
            result: json!({
                "agentId": "a2",
                "agent": {"id": "a2", "provider": "codex", "cwd": "/tmp/w",
                          "workspaceId": "w1", "status": "idle", "title": "new",
                          "pendingPermissions": []},
                "error": null
            }),
        });
        assert!(state.pending_new_agents.is_empty());
        assert!(state.agent_by_id(&placeholder_id).is_none());
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        assert_eq!(
            state.workspace_active_agent.get("w1").map(String::as_str),
            Some("a2")
        );
        assert_eq!(state.composer.text(), "follow-up draft");
        assert_eq!(state.status_message, "Created agent a2");
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.timeline.get.request" && params["agentId"] == "a2"
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.timeline.set_subscription.request"
                    && params["agentIds"][0] == "a2"
        )));

        // Failure cleans up the placeholder, restores neighbor selection,
        // reports through the status line, and leaves a reopened modal alone.
        state.open_new_agent_modal();
        let fail_actions = state.submit_new_agent_modal();
        let fail_req_id = fail_actions[0]
            .rpc_request_id()
            .expect("fail request id")
            .to_owned();
        let fail_placeholder = state.selected_agent.clone().expect("second placeholder");
        assert!(is_pending_agent_tab_id(&fail_placeholder));
        assert!(state.modal.is_none());
        state.open_new_agent_modal();
        state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.create.request".to_owned(),
            request_id: fail_req_id,
            result: json!({"error": "boom"}),
        });
        assert!(state.pending_new_agents.is_empty());
        assert!(state.agent_by_id(&fail_placeholder).is_none());
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        assert_eq!(state.status_message, "Create agent failed: boom");
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("reopened modal must stay open");
        };
        assert!(modal.error.is_none());
    }

    #[test]
    fn new_agent_placeholder_blocks_pickers_share_and_slash_autocomplete() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces.push(Workspace {
            id: "w1".to_owned(),
            name: "w1".to_owned(),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned(),
                crate::command_center::DIRECTORY_SUGGESTIONS_METHOD.to_owned(),
            ],
        );
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "codex", "model": "gpt-5",
                              "cwd": "/tmp/w", "workspaceId": "w1", "status": "idle",
                              "title": "current", "pendingPermissions": []}
                }]
            }),
        );
        state.open_new_agent_modal();
        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.prompt.set_text("kickoff");
        }
        let create = state.submit_new_agent_modal();
        assert!(create
            .iter()
            .any(|action| action.rpc_method() == Some("agent.create.request")));
        let placeholder = state
            .selected_agent
            .clone()
            .expect("placeholder tab selected");
        assert!(is_pending_agent_tab_id(&placeholder));

        state.composer.set_text("keep this draft");
        for actions in [
            state.open_thinking_picker(),
            state.open_mode_picker(),
            state.open_share_file_modal(),
        ] {
            assert!(actions.is_empty());
            assert!(state.modal.is_none());
            assert!(
                state.status_message.contains("启动中"),
                "unexpected status: {}",
                state.status_message
            );
        }
        assert!(state.copy_current_agent_id().is_empty());
        assert!(
            state.status_message.contains("暂无可复制"),
            "{}",
            state.status_message
        );

        // Slash-command completion must not send an empty agentId request (or
        // any request) while the Agent is still starting; the draft stays intact.
        state.mode = InputMode::Insert;
        state.composer.set_text("/");
        let autocomplete = state.sync_composer_autocomplete();
        assert!(autocomplete.is_empty(), "{autocomplete:?}");
        assert!(!state.composer_autocomplete_visible());
        assert_eq!(state.composer.text(), "/");
        assert_eq!(state.selected_agent.as_deref(), Some(placeholder.as_str()));
    }

    #[test]
    fn new_agent_switch_away_and_close_placeholder_and_failure_edges() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![
            Workspace {
                id: "w1".to_owned(),
                name: "w1".to_owned(),
                workspace_directory: "/tmp/w1".to_owned(),
                ..Default::default()
            },
            Workspace {
                id: "w2".to_owned(),
                name: "w2".to_owned(),
                workspace_directory: "/tmp/w2".to_owned(),
                ..Default::default()
            },
        ];
        state.selected_workspace = Some("w1".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [
                    {
                        "agent": {"id": "a1", "provider": "codex", "model": "gpt-5",
                                  "cwd": "/tmp/w1", "workspaceId": "w1", "status": "idle",
                                  "title": "one", "pendingPermissions": []}
                    },
                    {
                        "agent": {"id": "b1", "provider": "codex", "model": "gpt-5",
                                  "cwd": "/tmp/w2", "workspaceId": "w2", "status": "idle",
                                  "title": "two", "pendingPermissions": []}
                    }
                ]
            }),
        );

        // 1. Switch to another workspace while placeholder is pending: completion
        // binds in w1 and remaps workspace_active_agent without stealing focus.
        state.open_new_agent_modal();
        let act1 = state.submit_new_agent_modal();
        let req1 = act1[0].rpc_request_id().expect("req1").to_owned();
        let p1 = state.selected_agent.clone().expect("p1");
        assert!(is_pending_agent_tab_id(&p1));
        assert_eq!(
            state.workspace_active_agent.get("w1").map(String::as_str),
            Some(p1.as_str())
        );

        let _ = state.select_workspace("w2".to_owned());
        assert_eq!(state.selected_agent.as_deref(), Some("b1"));
        let res1 = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.create.request".to_owned(),
            request_id: req1,
            result: json!({
                "agentId": "a2",
                "agent": {"id": "a2", "provider": "codex", "cwd": "/tmp/w1",
                          "workspaceId": "w1", "status": "idle", "title": "created",
                          "pendingPermissions": []}
            }),
        });
        assert!(res1.is_empty());
        assert_eq!(state.selected_workspace.as_deref(), Some("w2"));
        assert_eq!(state.selected_agent.as_deref(), Some("b1"));
        assert_eq!(
            state.workspace_active_agent.get("w1").map(String::as_str),
            Some("a2")
        );

        // 2. Rapid consecutive creates + RpcError + Disconnect + closing placeholder.
        let _ = state.select_workspace("w1".to_owned());
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));

        state.open_new_agent_modal();
        let act2 = state.submit_new_agent_modal();
        let req2 = act2[0].rpc_request_id().expect("req2").to_owned();
        let p2 = state.selected_agent.clone().expect("p2");

        state.open_new_agent_modal();
        let act3 = state.submit_new_agent_modal();
        let req3 = act3[0].rpc_request_id().expect("req3").to_owned();
        let p3 = state.selected_agent.clone().expect("p3");
        assert_ne!(p2, p3);
        assert_eq!(state.pending_new_agents.len(), 2);

        // Close p3 manually: no archive RPC issued, reselects neighbor in w1.
        let close_actions = state.close_agent_tab(p3.clone());
        assert!(!close_actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == "agent.archive.request"
        )));
        assert!(state.agent_by_id(&p3).is_none());
        assert_ne!(state.selected_agent.as_deref(), Some(p3.as_str()));

        // Late completion for closed p3 stores agent without stealing focus.
        let prev_selected = state.selected_agent.clone();
        state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.create.request".to_owned(),
            request_id: req3,
            result: json!({
                "agentId": "a3",
                "agent": {"id": "a3", "provider": "codex", "cwd": "/tmp/w1",
                          "workspaceId": "w1", "status": "idle", "title": "late",
                          "pendingPermissions": []}
            }),
        });
        assert!(state.agent_by_id("a3").is_some());
        assert_eq!(state.selected_agent, prev_selected);

        // Switch onto p2, then fail req2 via RpcError: p2 cleaned up & neighbor selected.
        let _ = state.select_agent(p2.clone());
        assert_eq!(state.selected_agent.as_deref(), Some(p2.as_str()));
        state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.create.request".to_owned(),
            request_id: Some(req2),
            code: "create_failed".to_owned(),
            message: "quota".to_owned(),
        });
        assert!(state.pending_new_agents.is_empty());
        assert!(state.agent_by_id(&p2).is_none());
        assert!(state.status_message.starts_with("Create agent failed:"));
        assert!(state.selected_agent.as_deref().is_some_and(|id| !is_pending_agent_tab_id(id)));

        // Disconnected cleans up any in-flight placeholder cleanly.
        state.open_new_agent_modal();
        let _ = state.submit_new_agent_modal();
        assert_eq!(state.pending_new_agents.len(), 1);
        state.on_client_event(ClientEvent::Disconnected {
            host_id: LOCAL_HOST_ID.to_owned(),
            reason: "ws closed".to_owned(),
        });
        assert!(state.pending_new_agents.is_empty());
        assert!(
            state
                .selected_agent
                .as_deref()
                .is_none_or(|id| !is_pending_agent_tab_id(id))
        );
    }

    #[test]
    fn new_agent_can_submit_with_last_agent_before_provider_lists_load() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "codex", "model": "gpt-5",
                              "cwd": "/tmp/w", "status": "idle",
                              "title": "current", "pendingPermissions": []}
                }]
            }),
        );
        state.open_new_agent_modal();
        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.prompt.set_text("fix login");
        }
        // providers/models 列表都还没返回，直接提交也应使用上次 Agent 的配置。
        let actions = state.submit_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.create.request"
                    && params["config"]["provider"] == "codex"
                    && params["config"]["model"] == "gpt-5"
                    && params["initialPrompt"] == "fix login"
        ));
        assert_eq!(
            state.last_agent_selection,
            Some(("codex".to_owned(), Some("gpt-5".to_owned())))
        );
        assert!(
            state.modal.is_none(),
            "submit must close the modal immediately"
        );
    }

    fn subagent_test_state() -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![
            Workspace {
                id: "w1".to_owned(),
                workspace_directory: "/tmp/w1".to_owned(),
                ..Default::default()
            },
            Workspace {
                id: "w2".to_owned(),
                workspace_directory: "/tmp/w2".to_owned(),
                ..Default::default()
            },
        ];
        state.agents = vec![
            AgentSnapshot {
                id: "parent".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w1".to_owned()),
                status: "idle".to_owned(),
                title: Some("parent".to_owned()),
                updated_at: Some("2026-12-20T10:00:00Z".to_owned()),
                ..Default::default()
            },
            AgentSnapshot {
                id: "child".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w1".to_owned()),
                parent_agent_id: Some("parent".to_owned()),
                status: "running".to_owned(),
                title: Some("child-task".to_owned()),
                updated_at: Some("2026-12-20T10:01:00Z".to_owned()),
                ..Default::default()
            },
        ];
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("parent".to_owned());
        state
    }

    #[test]
    fn subagent_parsing_fallbacks_and_tab_visibility() {
        // Same-workspace subagent stays out of tabs but still drives sidebar status.
        let mut state = subagent_test_state();
        let tab_ids = |state: &AppState| -> Vec<String> {
            state
                .current_workspace_tabs()
                .into_iter()
                .map(|agent| agent.id.clone())
                .collect()
        };
        assert_eq!(tab_ids(&state), ["parent"]);
        let item = state
            .sidebar_groups()
            .into_iter()
            .flat_map(|group| group.items)
            .find(|item| item.workspace_id == "w1")
            .expect("w1 sidebar item");
        assert_eq!(item.bucket, StatusBucket::Running);
        assert_eq!(item.agent_count, 2);

        // Pending permission on the hidden child still surfaces needs-input.
        if let Some(child) = state.agents.iter_mut().find(|agent| agent.id == "child") {
            child.requires_attention = true;
            child.attention_reason = Some("permission".to_owned());
        }
        let item = state
            .sidebar_groups()
            .into_iter()
            .flat_map(|group| group.items)
            .find(|item| item.workspace_id == "w1")
            .expect("w1 sidebar item");
        assert_eq!(item.bucket, StatusBucket::NeedsInput);
        assert_eq!(item.pending_count, 1);
        assert_eq!(tab_ids(&state), ["parent"]);

        // Cross-workspace, orphan, and workspace-unresolved children are all
        // still subagents: none auto-opens a tab in any workspace.
        state.agents.push(AgentSnapshot {
            id: "cross".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w2".to_owned()),
            parent_agent_id: Some("parent".to_owned()),
            status: "idle".to_owned(),
            title: Some("cross-ws".to_owned()),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "orphan".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            parent_agent_id: Some("missing-parent".to_owned()),
            status: "idle".to_owned(),
            title: Some("orphan".to_owned()),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "worktree-child".to_owned(),
            provider: "codex".to_owned(),
            cwd: "/tmp/child-worktree".to_owned(),
            parent_agent_id: Some("parent".to_owned()),
            status: "idle".to_owned(),
            title: Some("worktree-child".to_owned()),
            ..Default::default()
        });
        assert!(
            state.tab_agents_in_workspace(OTHER_WORKSPACE_ID).is_empty(),
            "unresolved child workspace must not create an orphan tab"
        );
        state.select_workspace("w1".to_owned());
        assert_eq!(tab_ids(&state), ["parent"]);
        state.select_workspace("w2".to_owned());
        assert!(tab_ids(&state).is_empty());
        assert!(!state.is_workspace_root_agent(&state.agent_by_id("orphan").unwrap().clone()));
        assert!(!state.is_workspace_root_agent(&state.agent_by_id("cross").unwrap().clone()));
        assert!(
            !state.is_workspace_root_agent(&state.agent_by_id("worktree-child").unwrap().clone())
        );
    }

    #[test]
    fn new_subagent_update_does_not_auto_select_or_open_tab() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": "parent", "provider": "codex", "workspaceId": "w1",
                    "status": "idle", "title": "parent"
                }
            }),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("parent"));

        // A root agent arriving while nothing is selected still gets selected.
        let mut fresh = AppState::new("ws://test/v1/ws".to_owned());
        fresh.workspaces = state.workspaces.clone();
        fresh.selected_workspace = Some("w1".to_owned());
        fresh.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": "sub", "provider": "codex", "workspaceId": "w1",
                    "parentAgentId": "parent", "status": "running", "title": "sub"
                }
            }),
        );
        assert_eq!(fresh.selected_agent, None);
        assert!(fresh.current_workspace_tabs().is_empty());
        fresh.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": "root", "provider": "codex", "workspaceId": "w1",
                    "status": "idle", "title": "root"
                }
            }),
        );
        assert_eq!(fresh.selected_agent.as_deref(), Some("root"));
        let tabs: Vec<String> = fresh
            .current_workspace_tabs()
            .into_iter()
            .map(|agent| agent.id)
            .collect();
        assert_eq!(tabs, ["root"]);
    }

    #[test]
    fn subagents_picker_opens_selected_child_as_tab() {
        let mut state = subagent_test_state();
        let actions = state.open_subagents_picker();
        assert!(actions.is_empty());
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(matches!(
                    &picker.kind,
                    PickerKind::Subagent { parent_agent_id } if parent_agent_id == "parent"
                ));
                assert_eq!(picker.title, "Subagents (1)");
                assert_eq!(picker.options[0].id, "child");
                assert!(picker.options[0].label.contains("child-task"));
                assert!(picker.options[0].label.contains("[running · codex]"));
                assert!(!picker.options[0].label.contains("[open]"));
            }
            other => panic!("expected subagent picker, got {other:?}"),
        }
        state.confirm_picker_selection();
        assert!(state.open_subagent_tabs.contains("child"));
        assert_eq!(state.selected_agent.as_deref(), Some("child"));
        assert_eq!(state.focus, Focus::Timeline);
        let tabs: Vec<String> = state
            .current_workspace_tabs()
            .into_iter()
            .map(|agent| agent.id.clone())
            .collect();
        assert_eq!(tabs.len(), 2);
        assert!(tabs.contains(&"parent".to_owned()));
        assert!(tabs.contains(&"child".to_owned()));

        // Selecting the parent again marks the already-open child as [open].
        state.select_agent("parent".to_owned());
        state.open_subagents_picker();
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(picker.options[0].label.contains("[open]"));
            }
            other => panic!("expected subagent picker, got {other:?}"),
        }
        state.modal = None;

        // A child without subagents only sets a status hint.
        state.select_agent("child".to_owned());
        assert!(state.open_subagents_picker().is_empty());
        assert_eq!(state.status_message, "No subagents for current agent");
    }

    #[test]
    fn pending_jump_to_subagent_opens_its_tab() {
        let mut state = subagent_test_state();
        if let Some(child) = state.agents.iter_mut().find(|agent| agent.id == "child") {
            child.requires_attention = true;
            child.attention_reason = Some("permission".to_owned());
        }
        assert_eq!(state.selected_agent.as_deref(), Some("parent"));
        state.select_next_pending();
        assert_eq!(state.selected_agent.as_deref(), Some("child"));
        assert!(state.open_subagent_tabs.contains("child"));
        let tabs: Vec<String> = state
            .current_workspace_tabs()
            .into_iter()
            .map(|agent| agent.id.clone())
            .collect();
        assert_eq!(tabs.len(), 2);
        assert!(tabs.contains(&"parent".to_owned()));
        assert!(tabs.contains(&"child".to_owned()));
    }

    #[test]
    fn closing_subagent_tab_is_layout_only_while_root_tab_archives() {
        let mut state = subagent_test_state();
        state.open_subagent_tabs.insert("child".to_owned());
        state.select_agent("child".to_owned());

        // Root-close entry (Ctrl+W) on a subagent only removes the tab view.
        let actions = state.archive_current();
        assert!(
            !actions
                .iter()
                .any(|action| matches!(
                    action,
                    Action::Rpc(RpcRequest { method, .. }) if method == "agent.archive.request"
                )),
            "closing a subagent tab must not archive: {actions:?}"
        );
        assert!(!state.open_subagent_tabs.contains("child"));
        assert_eq!(state.selected_agent.as_deref(), Some("parent"));
        assert_eq!(
            state.status_message,
            format!("Closed subagent tab {}", short_id("child"))
        );

        // Tab close button / middle click path behaves the same.
        state.open_subagent_tabs.insert("child".to_owned());
        state.select_agent("child".to_owned());
        let actions = state.close_agent_tab("child".to_owned());
        assert!(
            !actions
                .iter()
                .any(|action| matches!(
                    action,
                    Action::Rpc(RpcRequest { method, .. }) if method == "agent.archive.request"
                )),
            "closing a subagent tab must not archive: {actions:?}"
        );
        assert!(!state.open_subagent_tabs.contains("child"));
        assert_eq!(state.selected_agent.as_deref(), Some("parent"));

        // Root agent tabs still emit ArchiveAgent.
        let actions = state.close_agent_tab("parent".to_owned());
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.archive.request" && params["agentId"] == "parent"
        ));
    }

    #[test]
    fn cross_workspace_subagent_stays_hidden_until_opened_and_closes_layout_only() {
        let mut state = subagent_test_state();
        state.workspaces.push(Workspace {
            id: "w3".to_owned(),
            workspace_directory: "/tmp/w3".to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "w3-root".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w3".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "w3-child".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w3".to_owned()),
            parent_agent_id: Some("parent".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        });
        let ids: Vec<String> = state
            .tab_agents_in_workspace("w3")
            .into_iter()
            .map(|agent| agent.id.clone())
            .collect();
        assert_eq!(ids, ["w3-root"]);

        // The parent's picker opens the cross-workspace child on demand only.
        state.open_subagents_picker();
        let cross_idx = match &state.modal {
            Some(Modal::Picker(picker)) => picker
                .options
                .iter()
                .position(|option| option.id == "w3-child")
                .unwrap(),
            other => panic!("expected subagent picker, got {other:?}"),
        };
        if let Some(Modal::Picker(picker)) = &mut state.modal {
            picker.selected_idx = cross_idx;
        }
        state.confirm_picker_selection();
        assert_eq!(state.selected_workspace.as_deref(), Some("w3"));
        assert_eq!(state.selected_agent.as_deref(), Some("w3-child"));
        assert!(state.open_subagent_tabs.contains("w3-child"));

        // Closing a subagent tab is layout-only; it returns to a sibling tab.
        let actions = state.close_agent_tab("w3-child".to_owned());
        assert!(
            !actions
                .iter()
                .any(|action| matches!(
                    action,
                    Action::Rpc(RpcRequest { method, .. }) if method == "agent.archive.request"
                )),
            "closing a subagent tab must not archive: {actions:?}"
        );
        assert!(!state.open_subagent_tabs.contains("w3-child"));
        assert_eq!(state.selected_agent.as_deref(), Some("w3-root"));
    }

    #[test]
    fn move_current_tab_reorders_tabs_and_keeps_explicit_order() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        }];
        let agent = |id: &str, updated_at: &str| AgentSnapshot {
            id: id.to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            updated_at: Some(updated_at.to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        };
        state.agents = vec![
            agent("a1", "2026-12-19T10:00:03Z"),
            agent("a2", "2026-12-19T10:00:02Z"),
            agent("a3", "2026-12-19T10:00:01Z"),
        ];
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("a1".to_owned());

        let ids = |state: &AppState| -> Vec<String> {
            state
                .agents_in_workspace("w1")
                .into_iter()
                .map(|agent| agent.id.clone())
                .collect()
        };
        assert_eq!(ids(&state), ["a1", "a2", "a3"]);

        // 向右移动 a1 一位，再右移一次到末尾。
        state.move_current_tab(1);
        assert_eq!(ids(&state), ["a2", "a1", "a3"]);
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        state.move_current_tab(1);
        assert_eq!(ids(&state), ["a2", "a3", "a1"]);

        // 到边界后保持顺序并提示。
        state.move_current_tab(1);
        assert_eq!(ids(&state), ["a2", "a3", "a1"]);
        assert_eq!(state.status_message, "Tab is already last");

        // 向左移动。
        state.move_current_tab(-1);
        assert_eq!(ids(&state), ["a2", "a1", "a3"]);
        state.move_current_tab(-1);
        assert_eq!(ids(&state), ["a1", "a2", "a3"]);
        state.move_current_tab(-1);
        assert_eq!(ids(&state), ["a1", "a2", "a3"]);
        assert_eq!(state.status_message, "Tab is already first");

        // 某个 Agent 的 updated_at 变新也不会打乱用户排序。
        state.move_current_tab(1);
        if let Some(agent) = state.agents.iter_mut().find(|agent| agent.id == "a3") {
            agent.updated_at = Some("2026-12-19T11:00:00Z".to_owned());
        }
        assert_eq!(ids(&state), ["a2", "a1", "a3"]);
    }

    #[test]
    fn rename_agent_modal_submits_update_and_applies_result() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        }];
        state.agents = vec![AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            title: Some("old title".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("a1".to_owned());

        state.open_rename_agent_modal();
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameAgent(modal)) if modal.name.text() == "old title"
        ));
        if let Some(Modal::RenameAgent(modal)) = &mut state.modal {
            modal.name.set_text("new title");
        }
        let actions = state.submit_rename_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.update.request"
                    && params["agentId"] == "a1"
                    && params["name"] == "new title"
        ));
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameAgent(modal)) if modal.pending
        ));
        // pending 期间重复提交无效果。
        assert!(state.submit_rename_agent_modal().is_empty());

        state.on_rpc_result(
            "agent.update.request",
            json!({"agentId": "a1", "accepted": true}),
        );
        assert!(state.modal.is_none());
        assert_eq!(
            state.agent_by_id("a1").unwrap().title.as_deref(),
            Some("new title")
        );
        assert_eq!(state.status_message, "Tab renamed");
    }

    #[test]
    fn rename_agent_modal_rejects_empty_name_and_shows_failure() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        }];
        state.agents = vec![AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            title: Some("old".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("a1".to_owned());

        state.open_rename_agent_modal();
        if let Some(Modal::RenameAgent(modal)) = &mut state.modal {
            modal.name.set_text("   ");
        }
        assert!(state.submit_rename_agent_modal().is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameAgent(modal))
                if modal.error.as_deref() == Some("Tab name cannot be empty")
        ));

        if let Some(Modal::RenameAgent(modal)) = &mut state.modal {
            modal.name.set_text("new");
        }
        state.submit_rename_agent_modal();
        state.on_rpc_result(
            "agent.update.request",
            json!({"agentId": "a1", "accepted": false, "error": "Agent not found"}),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameAgent(modal))
                if !modal.pending && modal.error.as_deref() == Some("Agent not found")
        ));
        assert_eq!(
            state.agent_by_id("a1").unwrap().title.as_deref(),
            Some("old")
        );
    }

    #[test]
    fn rename_workspace_modal_submits_title_and_applies_result() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            name: "old".to_owned(),
            title: Some("old".to_owned()),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());

        state.open_rename_workspace_modal();
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameWorkspace(modal)) if modal.name.text() == "old"
        ));
        if let Some(Modal::RenameWorkspace(modal)) = &mut state.modal {
            modal.name.set_text("new workspace");
        }
        let actions = state.submit_rename_workspace_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { host_id, method, params, .. })]
                if host_id == "local"
                    && method == "workspace.title.set.request"
                    && params["workspaceId"] == "w1"
                    && params["title"] == "new workspace"
        ));
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameWorkspace(modal)) if modal.pending
        ));
        assert!(state.submit_rename_workspace_modal().is_empty());

        state.on_rpc_result(
            "workspace.title.set.request",
            json!({"workspaceId": "w1", "accepted": true, "title": "new workspace"}),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.workspaces[0].title.as_deref(), Some("new workspace"));
        assert_eq!(state.workspaces[0].display_name(), "new workspace");
        assert_eq!(state.status_message, "Workspace renamed");
    }

    #[test]
    fn rename_workspace_modal_rejects_empty_name_and_shows_failure() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            name: "old".to_owned(),
            title: Some("old".to_owned()),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());

        state.open_rename_workspace_modal();
        if let Some(Modal::RenameWorkspace(modal)) = &mut state.modal {
            modal.name.set_text("   ");
        }
        assert!(state.submit_rename_workspace_modal().is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameWorkspace(modal))
                if modal.error.as_deref() == Some("Workspace name cannot be empty")
        ));

        if let Some(Modal::RenameWorkspace(modal)) = &mut state.modal {
            modal.name.set_text("new");
        }
        state.submit_rename_workspace_modal();
        state.on_rpc_result(
            "workspace.title.set.request",
            json!({"workspaceId": "w1", "accepted": false, "error": "Workspace not found"}),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameWorkspace(modal))
                if !modal.pending && modal.error.as_deref() == Some("Workspace not found")
        ));
        assert_eq!(state.workspaces[0].title.as_deref(), Some("old"));
    }

    #[test]
    fn online_modal_restores_saved_custom_service_entry() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.online_saved = crate::online::SavedEntry {
            mode: "custom".to_owned(),
            center: Some("https://ait.example.com/api".to_owned()),
        };
        state.open_online_modal();
        let Some(Modal::Online(modal)) = &state.modal else {
            panic!("online modal");
        };
        assert_eq!(modal.choice, 3);
        assert_eq!(modal.custom_url.text(), "https://ait.example.com/api");
        let actions = state.confirm_online_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::OnlineLogin { entry: OnlineEntry::Custom(center), .. }]
                if center == "https://ait.example.com/api"
        ));
        state.online_logout();
        state.online_saved = crate::online::SavedEntry::default();
        state.open_online_modal();
        state.edit_online_custom();
        assert!(matches!(
            &state.modal,
            Some(Modal::Online(modal)) if modal.editing_custom && modal.choice == 3
        ));
    }

    #[test]
    fn online_manual_mode_pastes_callback_and_copies_url() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.open_online_modal();
        if let Some(Modal::Online(modal)) = &mut state.modal {
            modal.manual = false;
        }
        state.online_toggle_manual();
        assert!(matches!(
            &state.modal,
            Some(Modal::Online(modal)) if modal.manual
        ));
        let actions = state.confirm_online_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::OnlineLogin {
                entry: OnlineEntry::Auto,
                manual: true
            }]
        ));
        state.apply_online_snapshot(OnlineSnapshot {
            center: "https://aitapp.cn/api".to_owned(),
            phase: OnlinePhase::SigningIn,
            browser_url: Some("https://aitapp.cn/api/v1/auth/authorize?x=1".to_owned()),
            manual_callback: true,
            awaiting_callback: true,
            ..Default::default()
        });
        let actions = state.copy_online_url();
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text.contains("/v1/auth/authorize")
        ));
        for ch in "https://aitapp.cn/dash?code=abc&state=s".chars() {
            if let Some(Modal::Online(modal)) = &mut state.modal {
                modal.callback_url.insert_char(ch);
            }
        }
        let actions = state.submit_online_callback();
        assert!(matches!(
            actions.as_slice(),
            [Action::OnlineCallback { url }] if url.contains("code=abc")
        ));
    }

    #[test]
    fn cancel_current_stops_running_agent_and_applies_response() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(
            AgentSnapshot::from_value(&json!({
                "id": "a1",
                "provider": "opencode",
                "status": "running",
                "title": "working",
                "pendingPermissions": []
            }))
            .unwrap(),
        );
        state.selected_agent = Some("a1".to_owned());

        let actions = state.cancel_current();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.cancel.request" && params["agentId"] == "a1"
        ));
        assert_eq!(state.status_message, "Cancelling agent…");

        state.on_rpc_result(
            "agent.cancel.request",
            json!({
                "agentId": "a1",
                "error": null,
                "agent": {
                    "id": "a1",
                    "provider": "opencode",
                    "status": "idle",
                    "title": "working",
                    "pendingPermissions": []
                }
            }),
        );
        assert_eq!(state.current_agent().unwrap().status, "idle");
        assert_eq!(state.status_message, "Agent stopped");
        assert!(state.cancel_current().is_empty());
        assert_eq!(state.status_message, "Agent is idle; nothing to cancel");
    }

    #[test]
    fn usage_modal_requests_quota_and_ledger_and_handles_results() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        let connected = state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "0.3.21",
                "features": [],
                "implemented_capabilities": [
                    "provider.usage.list.request",
                    "provider.usage.ledger.request"
                ]
            }),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: vec![],
        });
        assert!(state.supports_usage_list());
        assert!(state.supports_usage_ledger());
        // Connect seeds the shared quota snapshot for the status badge.
        assert!(connected.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "provider.usage.list.request" && params == &json!({})
        )));
        assert!(state.usage.list_inflight);
        assert!(state.usage.list_loading);
        // Concurrent badge/modal requests share the in-flight list fetch;
        // explicit force refresh still goes out.
        assert!(state.request_usage_list(false).is_none());
        assert!(matches!(
            state.request_usage_list(true),
            Some(Action::Rpc(RpcRequest { method, params, .. }))
                if method == "provider.usage.list.request"
                    && params == json!({ "forceRefresh": true })
        ));
        assert!(state.poll_usage().is_empty());
        state.on_rpc_result(
            "provider.usage.list.request",
            json!({
                "fetchedAt": "2026-12-19T11:34:42Z",
                "providers": [{
                    "providerId": "minimax-code",
                    "displayName": "MiniMax Code",
                    "status": "available",
                    "planLabel": "Go",
                    "windows": [{
                        "id": "five_hour", "label": "5 hours", "shortLabel": "5h",
                        "usedPct": 27.7
                    }]
                }]
            }),
        );
        assert!(!state.usage.list_loading);
        assert_eq!(state.usage.list.as_ref().unwrap().reports.len(), 1);

        let actions = state.open_usage_modal();
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "provider.usage.list.request" && params == &json!({})
        ));
        assert!(matches!(
            &actions[1],
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "provider.usage.ledger.request"
                    && params["groupBy"] == json!(["provider", "model", "day"])
                    && params["from"].as_i64().unwrap() < params["to"].as_i64().unwrap()
        ));

        state.on_rpc_result(
            "provider.usage.list.request",
            json!({
                "fetchedAt": "2026-12-19T11:34:42Z",
                "providers": [{
                    "providerId": "minimax-code",
                    "displayName": "MiniMax Code",
                    "status": "available",
                    "planLabel": "Go",
                    "windows": [{
                        "id": "five_hour", "label": "5 hours", "shortLabel": "5h",
                        "usedPct": 27.7
                    }]
                }, {
                    "providerId": "hidden",
                    "displayName": "Hidden",
                    "status": "unavailable"
                }]
            }),
        );
        assert!(!state.usage.list_loading);
        assert_eq!(state.usage.list.as_ref().unwrap().reports.len(), 1);
        let Some(Modal::Usage(modal)) = &state.modal else {
            panic!("usage modal closed");
        };
        assert!(modal.ledger_loading);

        // Switching range while the default request is still in flight is deferred: no second
        // request goes out until the in-flight one is answered.
        let deferred = state.set_usage_range(UsageRange::Hours24);
        assert!(deferred.is_empty());
        // The in-flight request for the previous range is answered first: its result is dropped
        // and a fresh request for the newly selected range is issued.
        let refetch = state.on_rpc_result(
            "provider.usage.ledger.request",
            json!({
                "rows": [{
                    "key": {"provider": "codex", "model": "gpt-5", "day": "2026-12-18"},
                    "calls": 1, "requests": 1, "inputTokens": 10, "outputTokens": 5
                }],
                "since": 1_700_000_000_000i64
            }),
        );
        assert!(matches!(
            refetch.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "provider.usage.ledger.request"
                    && params["to"].as_i64().unwrap() - params["from"].as_i64().unwrap()
                        == UsageRange::Hours24.duration_ms()
        ));
        state.on_rpc_result(
            "provider.usage.ledger.request",
            json!({
                "rows": [{
                    "key": {"provider": "codex", "model": "gpt-5", "day": "2026-12-18"},
                    "calls": 1, "requests": 1, "inputTokens": 10, "outputTokens": 5
                }],
                "since": 1_700_000_000_000i64
            }),
        );
        let Some(Modal::Usage(modal)) = &state.modal else {
            panic!("usage modal closed");
        };
        assert!(!modal.ledger_loading);
        let history = modal.ledger.as_ref().unwrap().history();
        assert_eq!(history.totals.total_tokens(), 15);
        assert_eq!(history.by_model.len(), 1);
    }

    #[test]
    fn usage_modal_requires_host_usage_capability() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "0.3.21",
                "features": [],
                "implemented_capabilities": ["workspace.list.request"]
            }),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: vec![],
        });
        assert!(state.open_usage_modal().is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::Usage(modal)) if !modal.supports_list
        ));
        assert!(state.refresh_usage_modal().is_empty());
        assert!(state.set_usage_range(UsageRange::Days30).is_empty());
    }

    #[test]
    fn usage_badge_refreshes_on_tick_without_duplicate_requests() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        let connected = state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "0.3.21",
                "implemented_capabilities": ["provider.usage.list.request"]
            }),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: vec![],
        });
        assert_eq!(
            connected
                .iter()
                .filter(|action| matches!(
                    action,
                    Action::Rpc(RpcRequest { method, .. }) if method == "provider.usage.list.request"
                ))
                .count(),
            1
        );
        state.on_rpc_result(
            "provider.usage.list.request",
            json!({
                "fetchedAt": "2026-12-19T11:34:42Z",
                "providers": [{
                    "providerId": "codex", "displayName": "Codex", "status": "available",
                    "windows": [{"id": "5h", "label": "5h", "shortLabel": "5h", "usedPct": 10.0}]
                }]
            }),
        );
        assert!(!state.usage.list_inflight);

        state.animation_tick = 499;
        assert!(state.poll_usage().is_empty());
        state.animation_tick = 500;
        let actions = state.poll_usage();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "provider.usage.list.request" && params == &json!({})
        ));
        assert!(
            state.poll_usage().is_empty(),
            "no duplicate while in flight"
        );

        // A failed refresh keeps the last good snapshot for the indicator.
        state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "provider.usage.list.request".to_owned(),
            request_id: Some("req-1".to_owned()),
            code: "unavailable".to_owned(),
            message: "offline".to_owned(),
        });
        assert!(!state.usage.list_inflight);
        assert!(state.usage.list_error.is_some());
        assert_eq!(state.usage.list.as_ref().unwrap().reports.len(), 1);
    }

    #[test]
    fn usage_pin_selection_space_toggles_and_feeds_badge_order() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "0.3.21",
                "implemented_capabilities": ["provider.usage.list.request"]
            }),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: vec![],
        });
        state.on_rpc_result(
            "provider.usage.list.request",
            json!({
                "fetchedAt": "2026-12-19T11:34:42Z",
                "providers": [{
                    "providerId": "codex", "displayName": "Codex", "status": "available",
                    "windows": [
                        {"id": "5h", "label": "5-hour", "shortLabel": "5h", "usedPct": 27.7},
                        {"id": "weekly", "label": "Weekly", "shortLabel": "wk",
                         "usedPct": 43.0, "summary": true}
                    ]
                }]
            }),
        );
        state.open_usage_modal();
        let five_hour = UsagePin {
            provider_id: "codex".to_owned(),
            window_id: "5h".to_owned(),
        };
        let weekly = UsagePin {
            provider_id: "codex".to_owned(),
            window_id: "weekly".to_owned(),
        };
        assert_eq!(state.usage.selected_window.as_ref(), Some(&five_hour));
        assert!(state.usage.pins.is_none());
        let default_badges = usage::resolve_usage_badges(
            state.usage.list.as_ref().unwrap(),
            state.usage.display_as,
            state.usage.pins.as_deref(),
        );
        assert_eq!(default_badges.len(), 1);
        assert_eq!(default_badges[0].percent, 43.0);

        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char('j')));
        assert_eq!(state.usage.selected_window.as_ref(), Some(&weekly));
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char('k')));
        assert_eq!(state.usage.selected_window.as_ref(), Some(&five_hour));
        crate::ui::input::handle_key(&mut state, key(KeyCode::Up));
        assert_eq!(state.usage.selected_window.as_ref(), Some(&five_hour));
        crate::ui::input::handle_key(&mut state, key(KeyCode::Down));
        assert_eq!(state.usage.selected_window.as_ref(), Some(&weekly));

        // First toggle snapshots the default pin and removes the selected one.
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char(' ')));
        assert_eq!(state.usage.pins, Some(vec![]));
        assert!(
            usage::resolve_usage_badges(
                state.usage.list.as_ref().unwrap(),
                state.usage.display_as,
                state.usage.pins.as_deref(),
            )
            .is_empty()
        );

        // Toggling again pins it explicitly; pinning 5h keeps selection order.
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char(' ')));
        assert_eq!(state.usage.pins, Some(vec![weekly.clone()]));
        crate::ui::input::handle_key(&mut state, key(KeyCode::Up));
        crate::ui::input::handle_key(&mut state, key(KeyCode::Char(' ')));
        assert_eq!(
            state.usage.pins,
            Some(vec![weekly.clone(), five_hour.clone()])
        );
        let badges = usage::resolve_usage_badges(
            state.usage.list.as_ref().unwrap(),
            state.usage.display_as,
            state.usage.pins.as_deref(),
        );
        assert_eq!(
            badges
                .iter()
                .map(|badge| (badge.percent, badge.period.as_deref()))
                .collect::<Vec<_>>(),
            vec![(43.0, Some("wk")), (27.7, Some("5h"))]
        );

        // Closing/reopening the modal keeps the explicit pins and selection.
        state.modal = None;
        state.open_usage_modal();
        assert_eq!(state.usage.pins, Some(vec![weekly, five_hour.clone()]));
        assert_eq!(state.usage.selected_window.as_ref(), Some(&five_hour));
    }

    #[test]
    fn remote_host_lists_merge_and_group_by_host() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "workspace.list.request",
            json!({"entries": [{
                "id": "wks-local", "name": "local-proj",
                "workspaceDirectory": "/tmp/local", "status": "done"
            }]}),
        );
        let status_before = state.status_message.clone();
        let actions = state.on_client_event(ClientEvent::Connected {
            host_id: "node-1".to_owned(),
            url: "t14".to_owned(),
            server_info: json!({"version": "0.3.21"}),
            connection_id: "conn-remote".to_owned(),
            negotiated_capabilities: Vec::new(),
        });
        // Remote bootstrap is routed to that host and leaves local status alone.
        assert_eq!(state.status_message, status_before);
        assert_eq!(actions.len(), 2);
        assert!(actions.iter().all(|action| matches!(
            action,
            Action::Rpc(RpcRequest { host_id, .. }) if host_id == "node-1"
        )));

        state.on_rpc_result_for_host(
            "workspace.list.request",
            json!({"entries": [{
                "id": "wks-remote", "name": "remote-proj",
                "workspaceDirectory": "/tmp/remote", "status": "done"
            }]}),
            "node-1",
        );
        assert_eq!(
            state.workspaces.len(),
            2,
            "local entries survive remote list"
        );
        let remote = state
            .workspaces
            .iter()
            .find(|workspace| workspace.id == "wks-remote")
            .expect("remote workspace");
        assert_eq!(remote.host_id, "node-1");

        // Status grouping tags each row with its host name for the sidebar.
        state.sidebar_group_mode = SidebarGroupMode::Status;
        let status_groups = state.sidebar_groups();
        let status_rows: Vec<(String, String)> = status_groups
            .iter()
            .flat_map(|group| group.items.iter())
            .map(|item| (item.workspace_id.clone(), item.host_label.clone()))
            .collect();
        assert!(status_rows.contains(&("wks-local".to_owned(), "Local".to_owned())));
        assert!(status_rows.contains(&("wks-remote".to_owned(), "t14".to_owned())));

        state.sidebar_group_mode = SidebarGroupMode::Host;
        let groups = state.sidebar_groups();
        let labels: Vec<&str> = groups.iter().map(|group| group.label.as_str()).collect();
        assert_eq!(labels, ["Local", "t14"]);
        assert_eq!(groups[0].items[0].workspace_id, "wks-local");
        assert_eq!(groups[1].items[0].workspace_id, "wks-remote");
        // Host grouping's header already names the host; rows stay clean.
        assert!(groups[1].items[0].host_label.is_empty());
        assert_eq!(SidebarGroupMode::Project.toggle(), SidebarGroupMode::Host);
        assert_eq!(SidebarGroupMode::Host.toggle(), SidebarGroupMode::Status);
    }

    #[test]
    fn local_daemon_online_twin_is_deduped_by_server_id() {
        use crate::online::{Host as OnlineHost, Snapshot as OnlineSnapshot};

        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({"version": "0.3.21", "server_id": "srv-local"}),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: Vec::new(),
        });
        let mk_host = |name: &str, node: &str, server: &str| OnlineHost {
            host_id: format!("host-{name}"),
            name: name.to_owned(),
            node_id: Some(node.to_owned()),
            server_id: Some(server.to_owned()),
            instance_id: Some("inst".to_owned()),
            state: "online".to_owned(),
            ..Default::default()
        };
        state.apply_online_snapshot(OnlineSnapshot {
            phase: crate::online::Phase::Online,
            own_node: Some("node-tui".to_owned()),
            hosts: vec![
                mk_host("t14-daemon", "node-dup", "srv-local"),
                mk_host("e490", "node-1", "srv-remote"),
            ],
            ..Default::default()
        });
        let ids: Vec<&str> = state.hosts.iter().map(|host| host.id.as_str()).collect();
        assert_eq!(ids, ["local", "node-1"], "local twin node-dup excluded");

        // Even if a duplicate session slips through, its lists are dropped.
        state.hosts.push(HostInfo {
            id: "node-dup".to_owned(),
            label: "t14-daemon".to_owned(),
            server_id: "srv-local".to_owned(),
            version: None,
        });
        assert!(state.is_local_duplicate_host("node-dup"));
        state.on_rpc_result_for_host(
            "workspace.list.request",
            json!({"entries": [{
                "id": "wks-dup", "name": "dup-proj",
                "workspaceDirectory": "/tmp/dup", "status": "done"
            }]}),
            "node-dup",
        );
        assert!(
            !state.workspaces.iter().any(|w| w.id == "wks-dup"),
            "duplicate host list must not enter the sidebar"
        );

        // Teardown of a remote task drops its records (abort path).
        state.on_rpc_result_for_host(
            "workspace.list.request",
            json!({"entries": [{
                "id": "wks-remote", "name": "remote-proj",
                "workspaceDirectory": "/tmp/remote", "status": "done"
            }]}),
            "node-1",
        );
        assert!(state.workspaces.iter().any(|w| w.id == "wks-remote"));
        state.remove_host_records("node-1");
        assert!(!state.workspaces.iter().any(|w| w.id == "wks-remote"));
    }

    #[test]
    fn send_with_image_attachment_inlines_base64() {
        use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

        let dir =
            std::env::temp_dir().join(format!("ait-tui-attach-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shot.png");
        std::fs::write(&path, b"\x89PNGdata").unwrap();

        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        state.agents.push(
            AgentSnapshot::from_value(&json!({
                "id": "agent-1", "provider": "codex", "status": "idle", "title": "t"
            }))
            .unwrap(),
        );
        state.draft_attachments.push(DraftAttachment {
            path: path.clone(),
            file_name: "shot.png".to_owned(),
            mime_type: "image/png".to_owned(),
            size: 8,
        });
        state.composer.set_text("看图");

        let actions = state.send_current_composer();
        assert_eq!(actions.len(), 1);
        match &actions[0] {
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.message.send.request" =>
            {
                assert_eq!(params["text"], "看图");
                let images = params["images"].as_array().expect("images");
                assert_eq!(images.len(), 1);
                assert_eq!(images[0]["mimeType"], "image/png");
                assert_eq!(images[0]["data"], BASE64.encode(b"\x89PNGdata"));
                assert!(params.get("attachments").is_none());
            }
            other => panic!("expected SendMessage, got {other:?}"),
        }
        assert!(state.draft_attachments.is_empty());
        assert!(state.pending_send.is_none());
        assert!(!path.exists(), "attachment file cleaned after send");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn send_with_file_attachment_uploads_then_sends_and_restores_on_failure() {
        let dir =
            std::env::temp_dir().join(format!("ait-tui-attach-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("log.txt");
        std::fs::write(&path, b"hello log").unwrap();

        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        state.agents.push(
            AgentSnapshot::from_value(&json!({
                "id": "agent-1", "provider": "codex", "status": "idle", "title": "t"
            }))
            .unwrap(),
        );
        state.draft_attachments.push(DraftAttachment {
            path: path.clone(),
            file_name: "log.txt".to_owned(),
            mime_type: "text/plain".to_owned(),
            size: 9,
        });
        state.composer.set_text("看日志");

        // First send only starts the upload; the message waits.
        let actions = state.send_current_composer();
        assert!(matches!(
            actions.as_slice(),
            [Action::UploadFile { params, path: upload_path, .. }]
                if params["fileName"] == "log.txt" && params["mimeType"] == "text/plain"
                    && params["size"] == 9 && upload_path == &path
        ));
        assert!(state.pending_send.is_some());
        assert!(state.draft_attachments.is_empty());
        assert!(state.composer.is_empty());

        // Upload failure restores text and attachments.
        let actions = state.on_rpc_result_for_host(
            FILE_UPLOAD_METHOD,
            json!({"file": null, "error": "boom"}),
            LOCAL_HOST_ID,
        );
        assert!(actions.is_empty());
        assert!(state.pending_send.is_none());
        assert_eq!(state.composer.text(), "看日志");
        assert_eq!(state.draft_attachments.len(), 1);
        assert!(state.status_message.contains("boom"));

        // Retry: upload again, then success finalizes into SendMessage.
        let actions = state.send_current_composer();
        assert!(matches!(actions.as_slice(), [Action::UploadFile { .. }]));
        let actions = state.on_rpc_result_for_host(
            FILE_UPLOAD_METHOD,
            json!({
                "file": {
                    "type": "uploaded_file", "id": "f1", "fileName": "log.txt",
                    "mimeType": "text/plain", "size": 9, "path": "/tmp/uploaded/log.txt"
                },
                "error": null
            }),
            LOCAL_HOST_ID,
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.message.send.request"
                    && params["text"] == "看日志"
                    && params["attachments"].as_array().is_some_and(|attachments| attachments.len() == 1
                        && attachments[0]["type"] == "uploaded_file"
                        && attachments[0]["path"] == "/tmp/uploaded/log.txt")
        ));
        assert!(state.pending_send.is_none());
        assert!(!path.exists(), "attachment file cleaned after send");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn bot_test_state() -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            name: "bot-workspace".to_owned(),
            workspace_directory: "/tmp/bot".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.host_registry.set_capabilities(LOCAL_HOST_ID, crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .chain(
                [
                    crate::bot::BOT_CONVERSATION_LIST_METHOD,
                    crate::bot::BOT_CONVERSATION_RESET_METHOD,
                    crate::bot::BOT_CONTEXT_RESET_METHOD,
                    crate::bot::BOT_MEMORY_GET_METHOD,
                    crate::bot::BOT_MEMORY_UPDATE_METHOD,
                    crate::bot::BOT_CHANNEL_LIST_METHOD,
                ]
                .into_iter()
                .map(str::to_owned),
            )
            .collect());
        state
    }

    fn bot_view_json(state: &str) -> Value {
        json!({
            "workspaceId": "w1",
            "execution": {"provider": "codex", "model": "gpt-5", "modeId": "auto", "thinking": "high"},
            "builtinChannelId": "chan-1",
            "state": {"kind": state},
            "permissions": {
                "groups": ["observe", "create_agents", "manage_agents", "stop", "schedules"],
                "modes": {}
            },
            "wakeScope": "own",
            "createdAt": "t"
        })
    }

    fn bot_conversation_json(next_sequence: u64) -> Value {
        json!({
            "conversation": {
                "id": "conv-1", "channelId": "chan-1", "peer": "owner",
                "sender": "owner", "generation": 0, "nextSequence": next_sequence
            }
        })
    }

    fn bot_turns_json(conversation_id: &str, first: u64, last: u64) -> Value {
        let turns: Vec<Value> = (first..=last)
            .map(|sequence| {
                json!({
                    "id": format!("turn-{sequence}"),
                    "conversationId": conversation_id,
                    "messageId": format!("m-{sequence}"),
                    "sequence": sequence,
                    "generation": 0,
                    "text": format!("message {sequence}"),
                    "reply": format!("reply {sequence}"),
                    "status": "completed",
                    "delivery": "delivered",
                    "createdAt": "t"
                })
            })
            .collect();
        json!({"turns": turns, "nextSequence": last})
    }

    fn history_request_after(actions: &[Action]) -> Option<u64> {
        actions.iter().find_map(|action| match action {
            Action::Rpc(RpcRequest { method, params, .. }) if method == BOT_HISTORY_GET_METHOD => {
                params["afterSequence"].as_u64()
            }
            _ => None,
        })
    }

    #[test]
    fn bot_modal_requires_host_support_and_setup_creates_active_bot() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/bot".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        assert!(state.open_bot_tab().is_empty());
        assert!(matches!(
            state.active_bot(),
            Some(modal) if !modal.supported
        ));

        let mut state = bot_test_state();
        let actions = state.open_bot_tab();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_GET_METHOD && params["workspaceId"] == "w1"
        ));
        assert!(matches!(state.active_bot(), Some(modal) if modal.loading));

        // No Bot yet: bot.get returns null and opens the setup editor.
        let actions = state.on_rpc_result(BOT_GET_METHOD, json!({"bot": null}));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == "provider.available.list.request"
        ));
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert_eq!(modal.view, BotPane::Setup);
        assert_eq!(modal.editor.as_ref().map(|e| e.editing), Some(false));

        let actions = state.on_rpc_result(
            "provider.available.list.request",
            json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true}
            ]}),
        );
        assert!(matches!(
            actions.as_slice(),
            [
                Action::Rpc(RpcRequest { method: first_method, params: first_params, .. }),
                Action::Rpc(RpcRequest { method: second_method, params: second_params, .. }),
            ] if first_method == "provider.models.list.request"
                && second_method == "provider.models.list.request"
                && first_params["provider"] == "codex"
                && second_params["provider"] == "opencode"
        ), "expected selected + cross-provider prefetch, got {actions:?}");
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [
                {"id": "gpt-5", "label": "GPT-5"},
                {"id": "gpt-4", "label": "GPT-4"}
            ]}),
        );
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert_eq!(modal.editor.as_ref().map(|e| e.models.len()), Some(2));

        // Switch to Model field and submit setup.
        state.bot_editor_cycle_field(false);
        let actions = state.bot_editor_submit();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_SETUP_METHOD
                    && params["workspaceId"] == "w1"
                    && params["execution"]["provider"] == "codex"
                    && params["execution"]["model"] == "gpt-5"
                    && params["execution"]["modeId"].is_null()
        ));

        let actions = state.on_rpc_result(
            BOT_SETUP_METHOD,
            json!({"bot": bot_view_json("active"), "created": true}),
        );
        assert_eq!(state.status_message, "Bot 已创建");
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == BOT_CONVERSATION_OPEN_METHOD
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == BOT_CHANNEL_LIST_METHOD
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == BOT_MEMORY_GET_METHOD
        )));
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert_eq!(modal.view, BotPane::Chat);
        assert!(modal.bot.as_ref().is_some_and(|bot| bot.state.is_active()));
        assert!(!modal.pending);
    }

    #[test]
    fn bot_chat_history_send_poll_save_memory_reset_and_remove() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions = state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "peer": "owner",
                "sender": "owner", "generation": 0, "nextSequence": 1
            }}),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_HISTORY_GET_METHOD && params["conversationId"] == "conv-1"
        ));
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [{
                "id": "turn-1", "conversationId": "conv-1", "messageId": "m1",
                "sequence": 1, "generation": 0, "text": "hi", "reply": "hello",
                "status": "completed", "delivery": "delivered", "createdAt": "t"
            }], "nextSequence": 1}),
        );
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert_eq!(modal.turns.len(), 1);
        assert_eq!(modal.turns[0].reply.as_deref(), Some("hello"));
        assert!(modal.history_loaded);

        // Type and send a message; retry identity is kept until accepted.
        state.composer.set_text("next task");
        state.mode = InputMode::Insert;
        let actions = state.send_bot_message();
        let message_id = match actions.as_slice() {
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_MESSAGE_SEND_METHOD
                    && params["workspaceId"] == "w1"
                    && params["conversationId"] == "conv-1"
                    && params["text"] == "next task" =>
            {
                params["messageId"].as_str().unwrap().to_owned()
            }
            other => panic!("unexpected send action: {other:?}"),
        };
        assert!(
            state.send_bot_message().is_empty(),
            "pending send blocks retry click"
        );
        state.on_rpc_result(
            BOT_MESSAGE_SEND_METHOD,
            json!({"accepted": true, "duplicate": false, "turn": {
                "id": "turn-2", "conversationId": "conv-1", "messageId": message_id,
                "sequence": 2, "generation": 0, "text": "next task",
                "status": "queued", "delivery": "pending", "createdAt": "t"
            }}),
        );
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert!(state.composer.is_empty());
        assert!(modal.message_id.is_none());
        assert_eq!(modal.turns.len(), 2);
        assert!(modal.turns[1].is_pending());

        // Polling asks for the pending turn and only newer history.
        state.animation_tick = 8;
        let actions = state.poll_bot();
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_TURN_GET_METHOD && params["turnId"] == "turn-2"
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_HISTORY_GET_METHOD && params["afterSequence"] == 2
        )));
        state.on_rpc_result(
            BOT_TURN_GET_METHOD,
            json!({"turn": {
                "id": "turn-2", "conversationId": "conv-1", "messageId": "m2",
                "sequence": 2, "generation": 0, "text": "next task",
                "messages": [{"id": "a1", "text": "done", "status": "completed"}],
                "status": "completed", "delivery": "delivered", "createdAt": "t"
            }}),
        );
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert!(!modal.turns[1].is_pending());
        assert_eq!(modal.turns[1].visible_messages()[0].text, "done");

        // Settings loads channels and memory; memory edits use revision conflict protection.
        let actions = state.open_bot_settings();
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == BOT_MEMORY_GET_METHOD
        )));
        state.on_rpc_result(
            BOT_MEMORY_GET_METHOD,
            json!({"text": "old memory", "revision": "rev-1"}),
        );
        state.on_rpc_result(
            BOT_CHANNEL_LIST_METHOD,
            json!({"channels": [
                {"id": "chan-1", "config": {"kind": "builtin"}, "enabled": true},
                {"id": "chan-2", "config": {"kind": "telegram"}, "enabled": true, "access": "observe"}
            ]}),
        );
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert_eq!(modal.channels.len(), 2);
        assert_eq!(modal.channels[1].access_label(), "只查看");
        state.open_bot_memory_edit();
        if let Some(modal) = state.active_bot_mut() {
            modal.memory_draft.set_text("new memory");
        }
        let actions = state.save_bot_memory();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_MEMORY_UPDATE_METHOD
                    && params["expected"] == "rev-1"
                    && params["text"] == "new memory"
        ));
        state.on_rpc_result(BOT_MEMORY_UPDATE_METHOD, json!({"revision": "rev-2"}));
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert_eq!(modal.view, BotPane::Settings);
        assert_eq!(
            modal
                .memory
                .as_ref()
                .map(|(text, rev)| (text.as_str(), rev.as_str())),
            Some(("new memory", "rev-2"))
        );

        // Pause / resume and context reset.
        let actions = state.toggle_bot_pause();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == BOT_PAUSE_METHOD
        ));
        state.on_rpc_result(BOT_PAUSE_METHOD, json!({"bot": bot_view_json("paused")}));
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.bot.as_ref().is_some_and(|b| b.state.is_paused())
        ));
        let actions = state.toggle_bot_pause();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == BOT_RESUME_METHOD
        ));
        let actions =
            state.on_rpc_result(BOT_RESUME_METHOD, json!({"bot": bot_view_json("active")}));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == BOT_CONVERSATION_OPEN_METHOD
        )));

        state.open_bot_confirm_reset();
        let actions = state.confirm_bot_reset();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_CONTEXT_RESET_METHOD && params["workspaceId"] == "w1"
        ));
        let actions = state.on_rpc_result(
            BOT_CONTEXT_RESET_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 1, "nextSequence": 1
            }}),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == BOT_HISTORY_GET_METHOD
        ));
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.turns.is_empty() && modal.view == BotPane::Chat
        ));

        // Remove flow confirms and clears the Bot.
        state.open_bot_settings();
        state.open_bot_confirm_remove();
        let actions = state.confirm_bot_remove();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == BOT_REMOVE_METHOD
        ));
        state.on_rpc_result(BOT_REMOVE_METHOD, json!({"removed": true}));
        let Some(modal) = state.active_bot() else {
            panic!("bot modal");
        };
        assert!(modal.bot.is_none());
        assert_eq!(state.status_message, "Bot 已移除");
    }

    #[test]
    fn bot_pause_toggle_gates_capability_pending_and_reverts_on_error() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));

        // Old daemons without bot.pause/resume keep the current state and report why.
        state
            .host_registry
            .set_capabilities(LOCAL_HOST_ID, vec![BOT_GET_METHOD.to_owned()]);
        assert!(state.toggle_bot_pause().is_empty());
        let modal = state.active_bot().expect("bot modal");
        assert!(modal.bot.as_ref().is_some_and(|bot| bot.state.is_active()));
        assert!(
            modal.error.as_deref().is_some_and(|error| error.contains("不支持")),
            "unexpected error: {:?}",
            modal.error
        );
        assert!(!modal.pending);

        // Pending blocks repeat toggles until the RPC settles.
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            crate::bot::BOT_CORE_CAPABILITIES
                .iter()
                .map(|method| (*method).to_owned())
                .collect(),
        );
        let actions = state.toggle_bot_pause();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == BOT_PAUSE_METHOD
        ));
        assert!(state.active_bot().is_some_and(|modal| modal.pending));
        assert!(state.toggle_bot_pause().is_empty());

        // Failure unlocks, keeps the Bot active (checked switch) and reports the error.
        state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_PAUSE_METHOD.to_owned(),
            request_id: None,
            code: "permission_denied".to_owned(),
            message: "pause denied".to_owned(),
        });
        let modal = state.active_bot().expect("bot modal");
        assert!(!modal.pending);
        assert!(modal.bot.as_ref().is_some_and(|bot| bot.state.is_active()));
        assert!(
            modal
                .error
                .as_deref()
                .is_some_and(|error| error.contains("pause denied"))
        );
        assert!(
            state.status_message.contains("pause denied"),
            "missing status feedback: {}",
            state.status_message
        );

        // Pause succeeds, then a failed resume (e.g. missing directory) stays paused.
        let actions = state.toggle_bot_pause();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == BOT_PAUSE_METHOD
        ));
        state.on_rpc_result(
            BOT_PAUSE_METHOD,
            json!({"bot": {
                "workspaceId": "w1",
                "execution": {"provider": "codex", "model": "gpt-5"},
                "builtinChannelId": "chan-1",
                "state": {"kind": "paused", "reason": "directory_missing"},
                "createdAt": "t"
            }}),
        );
        let actions = state.toggle_bot_pause();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == BOT_RESUME_METHOD
        ));
        state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_RESUME_METHOD.to_owned(),
            request_id: None,
            code: "workspace_not_found".to_owned(),
            message: "WorkspaceNotFound".to_owned(),
        });
        let modal = state.active_bot().expect("bot modal");
        assert!(!modal.pending);
        assert!(
            modal
                .bot
                .as_ref()
                .is_some_and(|bot| bot.state.is_paused())
        );
        assert!(
            modal
                .error
                .as_deref()
                .is_some_and(|error| error.contains("WorkspaceNotFound"))
        );
    }

    #[test]
    fn bot_model_editor_updates_existing_bot_and_preserves_mode_for_same_provider() {
        let mut state = bot_test_state();
        let cache_key = state.bot_catalog_cache_key(LOCAL_HOST_ID);
        state.bot_catalog_cache.providers.insert(
            cache_key.clone(),
            vec![ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            }],
        );
        state.bot_catalog_cache.models.entry(cache_key).or_default().insert(
            "codex".to_owned(),
            vec![ModelInfo {
                id: "gpt-5-mini".to_owned(),
                label: "GPT-5 mini".to_owned(),
                thinking_options: vec![],
                default_thinking_option_id: None,
            }],
        );
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions = state.open_bot_model_editor();
        assert!(
            !actions.iter().any(|action| matches!(
                action.rpc_method(),
                Some("provider.available.list.request" | "provider.models.list.request")
            )),
            "cached self-model editor must not refetch catalogs: {actions:?}"
        );
        let editor = state
            .active_bot()
            .unwrap()
            .editor
            .as_ref()
            .expect("editor");
        assert!(!editor.providers_loading);
        assert!(!editor.models_loading);
        assert_eq!(editor.providers.len(), 1);
        assert_eq!(editor.models.len(), 1);
        assert_eq!(editor.desired_model, "gpt-5-mini");
        let actions = state.bot_editor_submit();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_UPDATE_METHOD
                    && params["execution"]["provider"] == "codex"
                    && params["execution"]["model"] == "gpt-5-mini"
                    && params["execution"]["modeId"] == "auto"
                    && params["execution"]["thinking"] == "high"
        ));
        state.on_rpc_result(
            BOT_UPDATE_METHOD,
            json!({"bot": {
                "workspaceId": "w1",
                "execution": {"provider": "codex", "model": "gpt-5-mini", "modeId": "auto", "thinking": "high"},
                "builtinChannelId": "chan-1",
                "state": {"kind": "active"},
                "createdAt": "t"
            }}),
        );
        assert!(matches!(
            state.active_bot(),
            Some(modal)
                if modal.view == BotPane::Settings
                    && modal.bot.as_ref().unwrap().execution.model.as_deref() == Some("gpt-5-mini")
        ));
    }

    #[test]
    fn bot_self_model_editor_reuses_shared_catalog_cache() {
        let mut state = bot_test_state();
        let actions = state.open_bot_tab();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == BOT_GET_METHOD
        ));
        let actions = state.on_rpc_result(BOT_GET_METHOD, json!({"bot": null}));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == "provider.available.list.request"
        ));

        // Fresh open fetches providers, then selected + cross-provider models.
        let actions = state.on_rpc_result(
            "provider.available.list.request",
            json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true}
            ]}),
        );
        assert!(matches!(
            actions.as_slice(),
            [
                Action::Rpc(RpcRequest { method: first_method, params: first_params, .. }),
                Action::Rpc(RpcRequest { method: second_method, params: second_params, .. }),
            ] if first_method == "provider.models.list.request"
                && second_method == "provider.models.list.request"
                && first_params["provider"] == "codex"
                && second_params["provider"] == "opencode"
        ), "expected selected + prefetch, got {actions:?}");
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [
                {"id": "gpt-5.4", "label": "GPT-5.4"},
                {"id": "gpt-4o", "label": "GPT-4o"}
            ]}),
        );
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "opencode", "models": [
                {"id": "claude-x", "label": "Claude X"}
            ]}),
        );
        let cache_key = state.bot_catalog_cache_key(LOCAL_HOST_ID);
        assert_eq!(
            state.bot_catalog_cache.providers.get(&cache_key).map(Vec::len),
            Some(2)
        );
        let cached_models = state.bot_catalog_cache.models.get(&cache_key).unwrap();
        assert_eq!(cached_models["codex"].len(), 2);
        assert_eq!(cached_models["opencode"][0].id, "claude-x");

        // Reopening hits the shared catalog cache and sends no duplicate fetch.
        let actions = state.open_bot_model_editor();
        assert!(actions.is_empty(), "cache hit must not refetch: {actions:?}");
        let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
        assert!(!editor.providers_loading);
        assert!(!editor.models_loading);
        assert_eq!(editor.providers.len(), 2);
        assert_eq!(editor.desired_provider, "codex");
        assert_eq!(editor.models.len(), 2);
    }

    #[test]
    fn bot_self_model_search_applies_match_and_keeps_editor_on_save_failure() {
        let mut state = bot_test_state();
        let key = state.bot_catalog_cache_key(LOCAL_HOST_ID);
        state.bot_catalog_cache.providers.insert(
            key.clone(),
            vec![
                ProviderInfo {
                    provider: "codex".to_owned(),
                    available: true,
                    error: None,
                },
                ProviderInfo {
                    provider: "opencode".to_owned(),
                    available: true,
                    error: None,
                },
            ],
        );
        {
            let models = state.bot_catalog_cache.models.entry(key).or_default();
            models.insert(
                "codex".to_owned(),
                vec![ModelInfo {
                    id: "gpt-5.4".to_owned(),
                    label: "GPT-5.4".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                }],
            );
            models.insert(
                "opencode".to_owned(),
                vec![ModelInfo {
                    id: "claude-x".to_owned(),
                    label: "Claude X".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                }],
            );
        }
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions = state.open_bot_model_editor();
        assert!(actions.is_empty(), "cache hit: {actions:?}");

        // Search selects the matching provider/model from cache.
        state.bot_editor_focus_search();
        state.bot_editor_search_paste("CLAUDE");
        let actions = state.bot_editor_choose_search_match();
        assert!(actions.is_empty());
        let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
        assert_eq!(editor.field, BotEditorField::Model);
        assert_eq!(editor.desired_provider, "opencode");
        assert_eq!(editor.desired_model, "claude-x");
        assert!(editor.search_filter.is_empty());
        assert_eq!(editor.models[0].id, "claude-x");

        // Save failure keeps the editor open with its edited selection.
        let actions = state.bot_editor_submit();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == BOT_UPDATE_METHOD
        ));
        state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_UPDATE_METHOD.to_owned(),
            request_id: None,
            code: "invalid_message".to_owned(),
            message: "denied".to_owned(),
        });
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.view, BotPane::Setup);
        assert!(!modal.pending);
        assert!(modal.error.is_some());
        let editor = modal.editor.as_ref().expect("editor kept");
        assert_eq!(editor.desired_provider, "opencode");
        assert_eq!(editor.desired_model, "claude-x");

        // Retry succeeds and returns to Settings with the new model.
        let actions = state.bot_editor_submit();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_UPDATE_METHOD
                    && params["execution"]["provider"] == "opencode"
                    && params["execution"]["model"] == "claude-x"
        ));
        state.on_rpc_result(
            BOT_UPDATE_METHOD,
            json!({"bot": {
                "workspaceId": "w1",
                "execution": {"provider": "opencode", "model": "claude-x", "modeId": null, "thinking": null},
                "builtinChannelId": "chan-1",
                "state": {"kind": "active"},
                "createdAt": "t"
            }}),
        );
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.view, BotPane::Settings);
        assert_eq!(
            modal.bot.as_ref().unwrap().execution.model.as_deref(),
            Some("claude-x")
        );
    }

    #[test]
    fn bot_wake_scope_setup_and_settings_update_gate_payload_and_revert_on_error() {
        use crate::bot::{BOT_NOTIFICATIONS_LIST_METHOD, BotWakeScope};

        // 1. Setup on host WITHOUT bot.notifications.list.request omits wakeScope.
        let mut unsupported_state = bot_test_state();
        let cache_key = unsupported_state.bot_catalog_cache_key(LOCAL_HOST_ID);
        unsupported_state.bot_catalog_cache.providers.insert(
            cache_key.clone(),
            vec![ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            }],
        );
        unsupported_state
            .bot_catalog_cache
            .models
            .entry(cache_key)
            .or_default()
            .insert(
                "codex".to_owned(),
                vec![ModelInfo {
                    id: "gpt-5".to_owned(),
                    label: "GPT-5".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                }],
            );
        unsupported_state.open_bot_tab();
        unsupported_state.on_rpc_result(BOT_GET_METHOD, json!({"bot": null}));
        assert!(!unsupported_state.bot_supports_notifications(LOCAL_HOST_ID));
        let actions = unsupported_state.bot_editor_submit();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_SETUP_METHOD && params.get("wakeScope").is_none()
        ));

        // 2. Setup on host WITH bot.notifications.list.request includes wakeScope.
        let mut state = bot_test_state();
        state
            .host_registry
            .ensure(LOCAL_HOST_ID)
            .capabilities
            .push(BOT_NOTIFICATIONS_LIST_METHOD.to_owned());
        let cache_key = state.bot_catalog_cache_key(LOCAL_HOST_ID);
        state.bot_catalog_cache.providers.insert(
            cache_key.clone(),
            vec![ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            }],
        );
        state
            .bot_catalog_cache
            .models
            .entry(cache_key)
            .or_default()
            .insert(
                "codex".to_owned(),
                vec![ModelInfo {
                    id: "gpt-5".to_owned(),
                    label: "GPT-5".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                }],
            );
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": null}));
        assert!(state.bot_supports_notifications(LOCAL_HOST_ID));
        state.bot_editor_set_wake_scope(BotWakeScope::All);
        let actions = state.bot_editor_submit();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_SETUP_METHOD
                    && params["workspaceId"] == "w1"
                    && params["wakeScope"] == "all"
        ));

        // 3. Settings update sends ONLY { workspaceId, wakeScope } (omitting execution),
        // blocks duplicate requests while pending, and reverts on failure.
        state.on_rpc_result(BOT_SETUP_METHOD, json!({"bot": bot_view_json("active"), "created": true}));
        state.open_bot_settings();
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .bot
                .as_ref()
                .unwrap()
                .wake_scope
                .as_deref(),
            Some("own")
        );

        // Selecting the already active option ("own") is a no-op.
        assert!(state.set_bot_wake_scope(BotWakeScope::Own).is_empty());

        // Switching to "all" emits bot.update.request without execution.
        let actions = state.set_bot_wake_scope(BotWakeScope::All);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_UPDATE_METHOD
                    && params == &json!({"workspaceId": "w1", "wakeScope": "all"})
                    && params.get("execution").is_none()
        ));
        assert_eq!(
            state.active_bot().unwrap().wake_scope_pending,
            Some(BotWakeScope::All)
        );
        // Concurrent toggle while pending is ignored.
        assert!(state.set_bot_wake_scope(BotWakeScope::Own).is_empty());

        // Failure reverts wake_scope_pending back to host value ("own") and records error.
        let req_id = match &actions[0] {
            Action::Rpc(req) => req.request_id.clone(),
            _ => unreachable!(),
        };
        state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_UPDATE_METHOD.to_owned(),
            request_id: Some(req_id),
            code: "internal".to_owned(),
            message: "disk full".to_owned(),
        });
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.wake_scope_pending, None);
        assert_eq!(
            modal.bot.as_ref().unwrap().wake_scope.as_deref(),
            Some("own")
        );
        assert!(
            modal
                .wake_scope_error
                .as_deref()
                .is_some_and(|e| e.contains("disk full") && e.contains("已恢复原设置"))
        );

        // Retry succeeds and updates wake_scope while staying in Settings.
        let actions = state.set_bot_wake_scope(BotWakeScope::All);
        assert_eq!(actions.len(), 1);
        let req_id = match &actions[0] {
            Action::Rpc(req) => req.request_id.clone(),
            _ => unreachable!(),
        };
        let mut updated = bot_view_json("active");
        updated["wakeScope"] = json!("all");
        state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_UPDATE_METHOD.to_owned(),
            request_id: req_id,
            result: json!({"bot": updated}),
        });
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.view, BotPane::Settings);
        assert_eq!(modal.wake_scope_pending, None);
        assert_eq!(modal.wake_scope_error, None);
        assert_eq!(
            modal.bot.as_ref().unwrap().wake_scope.as_deref(),
            Some("all")
        );

        // 4. Gating: missing wakeScope on bot or missing capability blocks updates.
        if let Some(bot) = state.active_bot_mut().unwrap().bot.as_mut() {
            bot.wake_scope = None;
        }
        assert!(state.toggle_bot_wake_scope().is_empty());
        assert!(
            state
                .active_bot()
                .unwrap()
                .wake_scope_error
                .as_deref()
                .is_some_and(|e| e.contains("未返回通知唤醒范围"))
        );

        if let Some(bot) = state.active_bot_mut().unwrap().bot.as_mut() {
            bot.wake_scope = Some("own".to_owned());
        }
        state
            .host_registry
            .ensure(LOCAL_HOST_ID)
            .capabilities
            .retain(|m| m != BOT_NOTIFICATIONS_LIST_METHOD);
        assert!(state.set_bot_wake_scope(BotWakeScope::All).is_empty());
        assert!(
            state
                .active_bot()
                .unwrap()
                .wake_scope_error
                .as_deref()
                .is_some_and(|e| e.contains("不支持修改通知唤醒范围"))
        );
    }

    #[test]
    fn bot_directory_queries_all_hosts_lists_bots_and_opens_selected() {
        let mut state = bot_test_state();
        state.workspaces.push(Workspace {
            id: "w2".to_owned(),
            name: "remote-workspace".to_owned(),
            host_id: "node-1".to_owned(),
            workspace_directory: "/tmp/remote".to_owned(),
            ..Default::default()
        });
        state.workspaces.push(Workspace {
            id: "w3".to_owned(),
            name: "empty-workspace".to_owned(),
            workspace_directory: "/tmp/empty".to_owned(),
            ..Default::default()
        });
        state.hosts.push(HostInfo {
            id: "node-1".to_owned(),
            label: "Remote".to_owned(),
            server_id: "srv-remote".to_owned(),
            version: None,
        });
        state.host_registry.set_capabilities("node-1", crate::bot::BOT_CORE_CAPABILITIES
                .iter()
                .map(|method| (*method).to_owned())
                .collect());

        let actions = state.open_bot_directory();
        assert_eq!(
            actions.len(),
            2,
            "one in-flight request per host: {actions:?}"
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_GET_METHOD && params["workspaceId"] == "w1"
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { host_id, method, params, .. })
                if host_id == "node-1" && method == BOT_GET_METHOD && params["workspaceId"] == "w2"
        )));
        assert!(
            state.modal.is_none(),
            "bot directory lives in sidebar, not modal"
        );
        assert!(matches!(state.bot_directory(), Some(dir) if dir.loading));
        assert!(state.sidebar_visible);
        assert_eq!(state.focus, Focus::Sidebar);

        // Local active bot response queues the next local workspace and the
        // supported activity lookup (this host declares conversation list only).
        let actions = state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_GET_METHOD && params["workspaceId"] == "w3"
        )));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_CONVERSATION_LIST_METHOD && params["workspaceId"] == "w1"
        )));
        assert!(!actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == BOT_TICKET_LIST_METHOD
        )));
        let conversation_request_id = actions
            .iter()
            .find(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, params, .. })
                    if method == BOT_CONVERSATION_LIST_METHOD && params["workspaceId"] == "w1"
            ))
            .and_then(|action| action.rpc_request_id())
            .expect("conversation activity request id")
            .to_owned();
        // Remote paused bot response (core capabilities only: no activity RPC).
        let actions = state.on_rpc_result_for_host(
            BOT_GET_METHOD,
            json!({"bot": {
                "workspaceId": "w2",
                "execution": {"provider": "opencode", "model": "m1", "modeId": null, "thinking": null},
                "builtinChannelId": "chan-2",
                "state": {"kind": "paused", "reason": "user"},
                "createdAt": "t"
            }}),
            "node-1",
        );
        assert!(actions.is_empty());
        // Empty workspace response still waits for the local activity lookup.
        let actions = state.on_rpc_result(BOT_GET_METHOD, json!({"bot": null}));
        assert!(actions.is_empty());
        assert!(matches!(state.bot_directory(), Some(dir) if dir.loading && !dir.loaded));
        let _ = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_CONVERSATION_LIST_METHOD.to_owned(),
            request_id: conversation_request_id,
            result: json!({"conversations": [{
                "id": "conv-1",
                "lastActivityAt": "2026-12-22T10:00:00Z"
            }]}),
        });
        let Some(dir) = state.bot_directory() else {
            panic!("directory state");
        };
        assert!(dir.loaded && !dir.loading);
        assert_eq!(dir.rows.len(), 2);
        assert_eq!(dir.rows[0].workspace_id, "w1");
        assert_eq!(dir.rows[0].host_label, "Local");
        assert_eq!(
            dir.rows[0].activity_at.as_deref(),
            Some("2026-12-22T10:00:00Z")
        );
        assert_eq!(dir.rows[1].workspace_id, "w2");
        assert_eq!(dir.rows[1].host_label, "Remote");
        assert_eq!(dir.rows[1].workspace_title, "remote-workspace");
        assert_eq!(dir.rows[1].activity_at, None);
        assert!(dir.rows[1].bot.state.is_paused());

        state.move_bot_directory_selection(1);
        let actions = state.open_selected_bot_directory_entry();
        assert!(
            state.is_bot_directory_open(),
            "opening a bot keeps the left directory open"
        );
        assert!(matches!(state.active_bot(), Some(modal) if modal.workspace_id == "w2"));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { host_id, method, params, .. })
                if host_id == "node-1" && method == BOT_GET_METHOD && params["workspaceId"] == "w2"
        )));

        // Bot Tab RPC responses still reach the active Bot tab while the sidebar directory is open.
        let _ = state.on_rpc_result_for_host(
            BOT_GET_METHOD,
            json!({"bot": {
                "workspaceId": "w2",
                "execution": {"provider": "opencode", "model": "m1", "modeId": null, "thinking": null},
                "builtinChannelId": "chan-2",
                "state": {"kind": "paused", "reason": "user"},
                "createdAt": "t"
            }}),
            "node-1",
        );
        assert!(matches!(state.active_bot(), Some(modal) if modal.loaded && modal.bot.is_some()));

        // Toggle closes the directory and restores workspaces sidebar.
        assert!(state.toggle_bot_directory().is_empty());
        assert!(!state.is_bot_directory_open());
    }
    fn bot_directory_activity_state(with_activity_caps: bool) -> AppState {
        let mut state = bot_test_state();
        state.workspaces = vec![
            Workspace {
                id: "w1".to_owned(),
                name: "alpha".to_owned(),
                workspace_directory: "/tmp/w1".to_owned(),
                ..Default::default()
            },
            Workspace {
                id: "w2".to_owned(),
                name: "beta".to_owned(),
                workspace_directory: "/tmp/w2".to_owned(),
                ..Default::default()
            },
            Workspace {
                id: "w3".to_owned(),
                name: "gamma".to_owned(),
                workspace_directory: "/tmp/w3".to_owned(),
                ..Default::default()
            },
        ];
        let mut caps: Vec<String> = crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect();
        if with_activity_caps {
            caps.push(BOT_CONVERSATION_LIST_METHOD.to_owned());
            caps.push(BOT_TICKET_LIST_METHOD.to_owned());
        }
        state.host_registry.set_capabilities(LOCAL_HOST_ID, caps);
        state
    }

    fn bot_directory_bot_json(workspace_id: &str, kind: &str) -> serde_json::Value {
        json!({
            "workspaceId": workspace_id,
            "execution": {"provider": "codex", "model": "gpt-5", "modeId": null, "thinking": null},
            "builtinChannelId": format!("chan-{workspace_id}"),
            "state": {"kind": kind},
            "createdAt": "t"
        })
    }

    fn deliver_bot_rpc_result(
        state: &mut AppState,
        action: &Action,
        result: serde_json::Value,
    ) -> Vec<Action> {
        let (host_id, method, request_id) = match action {
            Action::Rpc(RpcRequest {
                host_id,
                method,
                request_id,
                ..
            }) => (host_id.clone(), method.clone(), request_id.clone()),
            _ => panic!("not an RPC action"),
        };
        state.on_client_event(ClientEvent::RpcResult {
            host_id,
            method,
            request_id,
            result,
        })
    }

    fn take_directory_rpc(
        actions: Vec<Action>,
        method: &str,
        workspace_id: &str,
    ) -> (Action, Vec<Action>) {
        let mut found = None;
        let mut rest = Vec::new();
        for action in actions {
            let matches = matches!(
                &action,
                Action::Rpc(RpcRequest { method: m, params, .. })
                    if m == method && params["workspaceId"] == workspace_id
            );
            if matches && found.is_none() {
                found = Some(action);
            } else {
                rest.push(action);
            }
        }
        (
            found.unwrap_or_else(|| panic!("missing {method} for {workspace_id}")),
            rest,
        )
    }

    #[test]
    fn bot_directory_sorts_by_latest_conversation_or_ticket_activity_and_tracks_selection() {
        let mut state = bot_directory_activity_state(true);
        let actions = state.open_bot_directory();
        let get_w1 = actions[0].clone();
        let actions = deliver_bot_rpc_result(
            &mut state,
            &get_w1,
            json!({"bot": bot_directory_bot_json("w1", "active")}),
        );
        let (conv_w1, rest) =
            take_directory_rpc(actions, BOT_CONVERSATION_LIST_METHOD, "w1");
        let (ticket_w1, rest) = take_directory_rpc(rest, BOT_TICKET_LIST_METHOD, "w1");
        assert_eq!(
            ticket_w1
                .rpc_params()
                .and_then(|params| params.get("includeClosed")),
            Some(&json!(true))
        );
        let get_w2 = rest
            .into_iter()
            .find(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, params, .. })
                    if method == BOT_GET_METHOD && params["workspaceId"] == "w2"
            ))
            .expect("w2 bot.get");
        assert_eq!(state.bot_directory().unwrap().rows[0].activity_pending, 2);
        assert!(state.bot_directory().unwrap().loading);

        let actions = deliver_bot_rpc_result(
            &mut state,
            &get_w2,
            json!({"bot": bot_directory_bot_json("w2", "paused")}),
        );
        let (conv_w2, rest) =
            take_directory_rpc(actions, BOT_CONVERSATION_LIST_METHOD, "w2");
        let (ticket_w2, rest) = take_directory_rpc(rest, BOT_TICKET_LIST_METHOD, "w2");
        let get_w3 = rest
            .into_iter()
            .find(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, params, .. })
                    if method == BOT_GET_METHOD && params["workspaceId"] == "w3"
            ))
            .expect("w3 bot.get");
        let actions = deliver_bot_rpc_result(
            &mut state,
            &get_w3,
            json!({"bot": bot_directory_bot_json("w3", "active")}),
        );
        let (conv_w3, rest) =
            take_directory_rpc(actions, BOT_CONVERSATION_LIST_METHOD, "w3");
        let (ticket_w3, _) = take_directory_rpc(rest, BOT_TICKET_LIST_METHOD, "w3");
        let ids: Vec<String> = state
            .bot_directory()
            .unwrap()
            .rows
            .iter()
            .map(|entry| entry.workspace_id.clone())
            .collect();
        assert_eq!(ids, ["w1", "w3", "w2"]);

        // w1 is selected by default; it must stay selected as rows reorder.
        deliver_bot_rpc_result(
            &mut state,
            &conv_w3,
            json!({"conversations": [{
                "id": "c3", "lastActivityAt": "2026-12-22T05:00:00Z"
            }]}),
        );
        deliver_bot_rpc_result(
            &mut state,
            &ticket_w3,
            json!({"tickets": [{
                "id": "t3", "title": "T", "status": "open",
                "createdAt": "2026-12-22T01:00:00Z", "updatedAt": "2026-12-22T04:00:00Z"
            }]}),
        );
        deliver_bot_rpc_result(
            &mut state,
            &conv_w2,
            json!({"conversations": [
                {"id": "c2a", "lastActivityAt": "2026-12-22T01:00:00Z"},
                {"id": "c2b", "lastActivityAt": "2026-12-22T11:30:00+08:00"}
            ]}),
        );
        deliver_bot_rpc_result(&mut state, &ticket_w2, json!({"tickets": []}));
        deliver_bot_rpc_result(
            &mut state,
            &conv_w1,
            json!({"conversations": [{
                "id": "c1", "lastActivityAt": "2026-12-22T02:00:00Z"
            }]}),
        );
        deliver_bot_rpc_result(
            &mut state,
            &ticket_w1,
            json!({"tickets": [{
                "id": "t1", "title": "T", "status": "open",
                "createdAt": "2026-12-22T01:00:00Z", "updatedAt": "2026-12-22T03:00:00Z"
            }]}),
        );
        let dir = state.bot_directory().expect("directory");
        assert!(dir.loaded && !dir.loading);
        let ids: Vec<&str> = dir
            .rows
            .iter()
            .map(|entry| entry.workspace_id.as_str())
            .collect();
        // w3=05:00Z (conversation), w2=03:30Z (offset conversation, paused
        // beats active w1=03:00Z from ticket updatedAt, max of both sources).
        assert_eq!(ids, ["w3", "w2", "w1"]);
        assert_eq!(dir.selected, 2, "selection follows w1 after reordering");
        assert_eq!(
            crate::schedules::parse_iso_ms(dir.rows[1].activity_at.as_deref().unwrap()),
            crate::schedules::parse_iso_ms("2026-12-22T03:30:00Z")
        );
        let actions = state.select_bot_directory_entry(1);
        assert!(matches!(state.active_bot(), Some(modal) if modal.workspace_id == "w2"));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == BOT_GET_METHOD && params["workspaceId"] == "w2"
        )));
    }

    #[test]
    fn bot_directory_activity_missing_capabilities_survive_and_fall_back_stably() {
        // Old daemon: core Bot capabilities only -> no activity RPCs, stable
        // fallback order (active first, then host/title/id).
        let mut state = bot_directory_activity_state(false);
        let actions = state.open_bot_directory();
        let mut action = actions[0].clone();
        for (workspace_id, kind) in [("w1", "active"), ("w2", "paused"), ("w3", "active")] {
            let next = deliver_bot_rpc_result(
                &mut state,
                &action,
                json!({"bot": bot_directory_bot_json(workspace_id, kind)}),
            );
            assert!(
                !next.iter().any(|action| matches!(
                    action,
                    Action::Rpc(RpcRequest { method, .. })
                        if method == BOT_CONVERSATION_LIST_METHOD
                            || method == BOT_TICKET_LIST_METHOD
                )),
                "unsupported activity methods must not be requested"
            );
            if let Some(next_get) = next.into_iter().find(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, .. }) if method == BOT_GET_METHOD
            )) {
                action = next_get;
            }
        }
        let dir = state.bot_directory().expect("directory");
        assert!(dir.loaded && !dir.loading);
        let ids: Vec<&str> = dir
            .rows
            .iter()
            .map(|entry| entry.workspace_id.as_str())
            .collect();
        assert_eq!(ids, ["w1", "w3", "w2"]);

        // Activity-capable host: equal timestamps tie-break by existing order,
        // missing fields stay missing, and failed lookups are silent.
        let mut state = bot_directory_activity_state(true);
        state.status_message = "keep me".to_owned();
        let actions = state.open_bot_directory();
        let mut next_get = Some(actions[0].clone());
        let mut activity = Vec::new();
        for (workspace_id, kind) in [("w1", "active"), ("w2", "paused"), ("w3", "active")] {
            let get = next_get.take().expect("next bot.get");
            let actions = deliver_bot_rpc_result(
                &mut state,
                &get,
                json!({"bot": bot_directory_bot_json(workspace_id, kind)}),
            );
            next_get = actions
                .iter()
                .find(|action| matches!(
                    action,
                    Action::Rpc(RpcRequest { method, .. }) if method == BOT_GET_METHOD
                ))
                .cloned();
            activity.extend(actions.into_iter().filter(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, .. })
                    if method == BOT_CONVERSATION_LIST_METHOD || method == BOT_TICKET_LIST_METHOD
            )));
        }
        assert!(next_get.is_none());
        let (conv_w1, rest) =
            take_directory_rpc(activity, BOT_CONVERSATION_LIST_METHOD, "w1");
        let (ticket_w1, rest) = take_directory_rpc(rest, BOT_TICKET_LIST_METHOD, "w1");
        let (conv_w2, rest) =
            take_directory_rpc(rest, BOT_CONVERSATION_LIST_METHOD, "w2");
        let (ticket_w2, rest) = take_directory_rpc(rest, BOT_TICKET_LIST_METHOD, "w2");
        let (conv_w3, rest) =
            take_directory_rpc(rest, BOT_CONVERSATION_LIST_METHOD, "w3");
        let (ticket_w3, _) = take_directory_rpc(rest, BOT_TICKET_LIST_METHOD, "w3");

        deliver_bot_rpc_result(
            &mut state,
            &conv_w1,
            json!({"conversations": [{"id": "c1", "lastActivityAt": "2026-12-22T09:00:00Z"}]}),
        );
        deliver_bot_rpc_result(&mut state, &ticket_w1, json!({"tickets": []}));
        deliver_bot_rpc_result(
            &mut state,
            &conv_w3,
            json!({"conversations": [{"id": "c3", "lastActivityAt": "2026-12-22T09:00:00Z"}]}),
        );
        deliver_bot_rpc_result(&mut state, &ticket_w3, json!({"tickets": []}));
        let conv_w2_id = conv_w2.rpc_request_id().expect("conv w2 id").to_owned();
        let _ = state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_CONVERSATION_LIST_METHOD.to_owned(),
            request_id: Some(conv_w2_id),
            code: "Unavailable".to_owned(),
            message: "boom".to_owned(),
        });
        deliver_bot_rpc_result(
            &mut state,
            &ticket_w2,
            json!({"tickets": [{"id": "t2", "title": "T", "status": "open",
                "createdAt": "2026-12-22T01:00:00Z", "updatedAt": ""}]}),
        );
        let dir = state.bot_directory().expect("directory");
        assert!(dir.loaded && !dir.loading);
        assert!(dir.errors.is_empty(), "activity errors stay silent");
        assert_eq!(state.status_message, "keep me");
        let ids: Vec<&str> = dir
            .rows
            .iter()
            .map(|entry| entry.workspace_id.as_str())
            .collect();
        assert_eq!(ids, ["w1", "w3", "w2"]);
        assert_eq!(dir.rows[2].activity_at, None);
    }

    #[test]
    fn bot_directory_refresh_reloads_activity_and_resorts() {
        let mut state = bot_directory_activity_state(true);
        let mut action = state.open_bot_directory()[0].clone();
        let mut activity = Vec::new();
        for (workspace_id, kind) in [("w1", "active"), ("w2", "active"), ("w3", "active")] {
            let actions = deliver_bot_rpc_result(
                &mut state,
                &action,
                json!({"bot": bot_directory_bot_json(workspace_id, kind)}),
            );
            if let Some(get) = actions.iter().find(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, .. }) if method == BOT_GET_METHOD
            )) {
                action = get.clone();
            }
            activity.extend(actions.into_iter().filter(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, .. })
                    if method == BOT_CONVERSATION_LIST_METHOD || method == BOT_TICKET_LIST_METHOD
            )));
        }
        for action in &activity {
            let is_w1 = matches!(
                action,
                Action::Rpc(RpcRequest { method, params, .. })
                    if method == BOT_CONVERSATION_LIST_METHOD && params["workspaceId"] == "w1"
            );
            let is_ticket = matches!(
                action,
                Action::Rpc(RpcRequest { method, .. }) if method == BOT_TICKET_LIST_METHOD
            );
            let result = if is_w1 {
                json!({"conversations": [{"id": "c1", "lastActivityAt": "2026-12-23T10:00:00Z"}]})
            } else if is_ticket {
                json!({"tickets": []})
            } else {
                json!({"conversations": []})
            };
            deliver_bot_rpc_result(&mut state, action, result);
        }
        let dir = state.bot_directory().expect("directory");
        assert_eq!(dir.rows[0].workspace_id, "w1");
        assert!(dir.loaded && !dir.loading);

        // Refresh starts a fresh pull and re-sorts with the new activity.
        let actions = state.refresh_bot_directory();
        assert_eq!(actions.len(), 1);
        let mut action = actions[0].clone();
        let mut activity = Vec::new();
        for (workspace_id, kind) in [("w1", "active"), ("w2", "active"), ("w3", "active")] {
            let actions = deliver_bot_rpc_result(
                &mut state,
                &action,
                json!({"bot": bot_directory_bot_json(workspace_id, kind)}),
            );
            if let Some(get) = actions.iter().find(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, .. }) if method == BOT_GET_METHOD
            )) {
                action = get.clone();
            }
            activity.extend(actions.into_iter().filter(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, .. })
                    if method == BOT_CONVERSATION_LIST_METHOD || method == BOT_TICKET_LIST_METHOD
            )));
        }
        for action in &activity {
            let workspace_id = action
                .rpc_params()
                .and_then(|params| params.get("workspaceId"))
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            let method = action.rpc_method().unwrap_or_default();
            let result = if workspace_id == "w3" && method == BOT_CONVERSATION_LIST_METHOD {
                json!({"conversations": [{"id": "c3", "lastActivityAt": "2026-12-23T12:00:00Z"}]})
            } else if method == BOT_TICKET_LIST_METHOD {
                json!({"tickets": []})
            } else {
                json!({"conversations": []})
            };
            deliver_bot_rpc_result(&mut state, action, result);
        }
        let dir = state.bot_directory().expect("directory");
        assert!(dir.loaded && !dir.loading);
        assert_eq!(dir.rows[0].workspace_id, "w3");
        assert_eq!(
            dir.rows[0].activity_at.as_deref(),
            Some("2026-12-23T12:00:00Z")
        );
        assert_eq!(dir.rows[1].activity_at, None);
    }

    #[test]
    fn bot_directory_refresh_ignores_stale_generation_responses() {
        let mut state = bot_directory_activity_state(true);
        let stale_get_w1 = state.open_bot_directory()[0].clone();
        let actions = deliver_bot_rpc_result(
            &mut state,
            &stale_get_w1,
            json!({"bot": bot_directory_bot_json("w1", "active")}),
        );
        let stale_get_w2 = actions
            .iter()
            .find(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, params, .. })
                    if method == BOT_GET_METHOD && params["workspaceId"] == "w2"
            ))
            .expect("stale w2 bot.get")
            .clone();
        let stale_conv_w1 = actions
            .iter()
            .find(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, params, .. })
                    if method == BOT_CONVERSATION_LIST_METHOD && params["workspaceId"] == "w1"
            ))
            .expect("stale w1 conversation")
            .clone();

        // Refresh while the first generation still has responses in flight.
        let actions = state.refresh_bot_directory();
        assert_eq!(actions.len(), 1);
        let fresh_get_w1 = actions[0].clone();
        let _ = deliver_bot_rpc_result(
            &mut state,
            &stale_get_w2,
            json!({"bot": bot_directory_bot_json("w2", "active")}),
        );
        assert!(
            state.bot_directory().unwrap().rows.is_empty(),
            "stale get must not create a row"
        );
        let _ = deliver_bot_rpc_result(
            &mut state,
            &stale_conv_w1,
            json!({"conversations": [{"id": "old", "lastActivityAt": "2026-12-23T23:00:00Z"}]}),
        );
        let _ = deliver_bot_rpc_result(
            &mut state,
            &fresh_get_w1,
            json!({"bot": bot_directory_bot_json("w1", "active")}),
        );
        let dir = state.bot_directory().expect("directory");
        assert_eq!(dir.rows.len(), 1);
        assert_eq!(dir.rows[0].workspace_id, "w1");
        assert_eq!(dir.rows[0].activity_at, None);
        assert_eq!(dir.rows[0].activity_pending, 2);
    }

    #[test]
    fn bot_tab_is_preserved_per_workspace_and_routes_responses_after_switching() {
        let mut state = bot_test_state();
        state.workspaces.push(Workspace {
            id: "w2".to_owned(),
            workspace_directory: "/tmp/w2".to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());

        let actions = state.open_bot_tab();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_GET_METHOD && params["workspaceId"] == "w1"
        ));
        assert!(state.is_bot_tab_active());
        assert!(state.has_bot_tab("w1"));
        assert_eq!(state.focus, Focus::Timeline);
        assert_eq!(state.mode, InputMode::Normal);

        // Switch workspace while the GET is in flight: the response still lands
        // in w1's Bot tab instead of being dropped.
        state.select_workspace("w2".to_owned());
        assert!(!state.is_bot_tab_active());
        assert!(state.has_bot_tab("w1"));
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        assert!(state.active_bot().is_none());
        let w1 = state.bot_tabs.get("w1").expect("w1 bot tab");
        assert!(w1.loaded);
        assert!(w1.bot.is_some());
        state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "peer": "owner",
                "sender": "owner", "generation": 0, "nextSequence": 1
            }}),
        );
        assert_eq!(
            state
                .bot_tabs
                .get("w1")
                .and_then(|modal| modal.conversation.as_ref())
                .map(|conversation| conversation.id.as_str()),
            Some("conv-1")
        );

        // Mutate local Bot tab state, leave, and reopen with `b`: the tab is
        // reused (singleton) and chat/scroll/draft state is preserved.
        state.select_workspace("w1".to_owned());
        let actions = state.open_bot_tab();
        assert!(
            actions.is_empty(),
            "already loaded Bot tab should just activate"
        );
        assert!(state.is_bot_tab_active());
        {
            let modal = state.bot_tabs.get_mut("w1").unwrap();
            modal.scroll = 7;
            modal.follow = false;
        }
        state.composer.set_text("draft message");
        state.mode = InputMode::Insert;
        state.select_workspace("w2".to_owned());
        assert!(!state.is_bot_tab_active());
        state.select_workspace("w1".to_owned());
        assert!(!state.is_bot_tab_active());
        let actions = state.open_bot_tab();
        assert!(
            actions.is_empty(),
            "already loaded Bot tab should just activate"
        );
        assert!(state.is_bot_tab_active());
        let modal = state.active_bot().expect("active bot");
        assert_eq!(state.composer.text(), "draft message");
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(modal.scroll, 7);
        assert!(!modal.follow);
        assert_eq!(state.bot_tabs.len(), 1);
        assert!(state.open_bot_tab().is_empty());
        assert_eq!(state.bot_tabs.len(), 1);
    }

    #[test]
    fn bot_tab_navigation_includes_bot_tab_and_close_is_view_only() {
        let mut state = bot_test_state();
        for id in ["a1", "a2"] {
            state.agents.push(AgentSnapshot {
                id: id.to_owned(),
                workspace_id: Some("w1".to_owned()),
                status: "idle".to_owned(),
                ..Default::default()
            });
        }
        state.select_agent("a1".to_owned());
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        assert!(state.is_bot_tab_active());

        // From Bot (last tab), l wraps to the first Agent tab; h wraps back.
        state.move_agent_tab(1);
        assert!(!state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        state.move_agent_tab(-1);
        assert!(state.is_bot_tab_active());

        // Numeric selection covers Agent tabs then the Bot tab.
        state.select_agent_tab_index(0);
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        assert!(!state.is_bot_tab_active());
        state.select_agent_tab_index(1);
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        state.select_agent_tab_index(2);
        assert!(state.is_bot_tab_active());

        // Closing the Bot tab returns to a workspace Agent tab and never
        // sends bot.remove.request.
        let actions = state.close_bot_tab();
        assert!(
            !actions.iter().any(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, .. })
                    | Action::Rpc(RpcRequest { method, .. })
                    if method == BOT_REMOVE_METHOD
            )),
            "closing Bot tab must not remove the Bot itself: {actions:?}"
        );
        assert!(!state.has_bot_tab("w1"));
        assert!(!state.is_bot_tab_active());
        assert!(state.selected_agent.is_some());
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(state.focus, Focus::Timeline);

        // Workspace switch clears the active Bot view, but the Bot tab remains
        // available in the target workspace's tab bar.
        state.open_bot_tab();
        assert!(state.is_bot_tab_active());
        state.select_agent("a2".to_owned());
        assert!(!state.is_bot_tab_active());
        assert!(state.has_bot_tab("w1"));
        state.open_bot_tab();
        assert!(state.is_bot_tab_active());
        state.select_workspace("w1".to_owned());
        assert!(!state.is_bot_tab_active());
        assert!(state.has_bot_tab("w1"));
    }

    fn bot_turn_json(generation: u64, status: &str) -> Value {
        json!({
            "id": "turn-1",
            "conversationId": "conv-1",
            "sequence": 1,
            "generation": generation,
            "status": status,
            "createdAt": "2026-12-20T10:00:00Z"
        })
    }

    #[test]
    fn bot_tab_lists_hidden_session_as_subagent_and_opens_it_without_archive() {
        let mut state = bot_test_state();
        state.agents.push(AgentSnapshot {
            id: "root".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            title: Some("root".to_owned()),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "root-child".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            parent_agent_id: Some("root".to_owned()),
            status: "idle".to_owned(),
            title: Some("root-child-task".to_owned()),
            ..Default::default()
        });
        state.select_agent("root".to_owned());
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        let actions = state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "peer": "owner",
                "sender": "owner", "generation": 0, "nextSequence": 1,
                "sessionAgentId": "bot-session"
            }}),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == BOT_HISTORY_GET_METHOD
        ));
        assert_eq!(
            state
                .bot_tabs
                .get("w1")
                .and_then(|modal| modal.conversation.as_ref())
                .and_then(|conversation| conversation.session_agent_id.as_deref()),
            Some("bot-session")
        );
        let bot_tab = bot_tab_id("w1");
        assert_eq!(
            state.subagent_parent_id().as_deref(),
            Some(bot_tab.as_str())
        );

        // The daemon excludes the hidden Bot session from agent.list.request,
        // and before a started turn it has no snapshot or subagent row yet.
        let tab_ids = |state: &AppState| -> Vec<String> {
            state
                .current_workspace_tabs()
                .into_iter()
                .map(|agent| agent.id.clone())
                .collect()
        };
        assert_eq!(tab_ids(&state), ["root", bot_tab.as_str()]);
        assert!(state.current_subagents().is_empty());
        assert!(state.open_subagents_picker().is_empty());
        assert_eq!(state.status_message, "No subagents for current agent");

        // History for the current generation proves the hidden session exists.
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [bot_turn_json(0, "running")]}),
        );
        let current: Vec<String> = state
            .current_subagents()
            .into_iter()
            .map(|agent| agent.id.clone())
            .collect();
        assert_eq!(current, ["bot-session"]);
        let snapshot = state.synthetic_agents.get("bot-session").unwrap();
        assert_eq!(snapshot.status, "running");
        assert_eq!(snapshot.provider, "codex");
        assert_eq!(snapshot.display_title(), "Bot session");
        assert_eq!(snapshot.parent_agent_id.as_deref(), Some(bot_tab.as_str()));
        assert_eq!(tab_ids(&state), ["root", bot_tab.as_str()]);

        // Same picker as an Agent Tab, listing the hidden session itself.
        assert!(state.open_subagents_picker().is_empty());
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(matches!(
                    &picker.kind,
                    PickerKind::Subagent { parent_agent_id } if *parent_agent_id == bot_tab
                ));
                assert_eq!(picker.title, "Subagents (1)");
                assert_eq!(picker.options[0].id, "bot-session");
                assert!(picker.options[0].label.contains("Bot session"));
                assert!(picker.options[0].label.contains("[running · codex]"));
            }
            other => panic!("expected subagent picker, got {other:?}"),
        }
        state.confirm_picker_selection();
        assert!(state.open_subagent_tabs.contains("bot-session"));
        assert_eq!(state.selected_agent.as_deref(), Some("bot-session"));
        assert!(!state.is_bot_tab_active());
        assert_eq!(state.focus, Focus::Timeline);
        assert!(tab_ids(&state).contains(&"bot-session".to_owned()));
        assert!(tab_ids(&state).contains(&bot_tab));

        // Directory refresh excludes the hidden session, but the opened tab and
        // selection survive because the snapshot is tracked separately.
        state.on_rpc_result(
            "agent.list.request",
            json!({"entries": [
                {"agent": {"id": "root", "provider": "codex", "workspaceId": "w1", "status": "idle"}},
                {"agent": {"id": "root-child", "provider": "codex", "workspaceId": "w1",
                    "parentAgentId": "root", "status": "idle"}}
            ]}),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("bot-session"));
        assert!(state.open_subagent_tabs.contains("bot-session"));
        assert!(!state.agents.iter().any(|agent| agent.id == "bot-session"));

        // Timeline responses carrying the hidden snapshot must not inject it into
        // the public Agent list.
        state.on_rpc_result(
            "agent.timeline.get.request",
            json!({
                "agentId": "bot-session",
                "agent": {"id": "bot-session", "provider": "codex", "workspaceId": "w1", "status": "running"},
                "entries": []
            }),
        );
        assert!(!state.agents.iter().any(|agent| agent.id == "bot-session"));

        // Closing the hidden session tab is layout-only and returns to the Bot Tab.
        let actions = state.close_agent_tab("bot-session".to_owned());
        assert!(
            !actions
                .iter()
                .any(|action| matches!(
                    action,
                    Action::Rpc(RpcRequest { method, .. }) if method == "agent.archive.request"
                ))
        );
        assert!(!state.open_subagent_tabs.contains("bot-session"));
        assert!(state.is_bot_tab_active());
        assert_eq!(state.selected_workspace.as_deref(), Some("w1"));

        // Switching back to a normal Agent Tab uses that Agent as the subagent parent.
        state.select_agent("root".to_owned());
        assert_eq!(state.subagent_parent_id().as_deref(), Some("root"));
        state.open_subagents_picker();
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(matches!(
                    &picker.kind,
                    PickerKind::Subagent { parent_agent_id } if parent_agent_id == "root"
                ));
                assert_eq!(picker.options[0].id, "root-child");
            }
            other => panic!("expected root subagent picker, got {other:?}"),
        }
        state.modal = None;
    }

    #[test]
    fn bot_session_subagent_waits_for_started_turn_of_current_generation() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 0,
                "sessionAgentId": "bot-session"
            }}),
        );
        // A queued receipt has not created/started the hidden session yet.
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [bot_turn_json(0, "queued")]}),
        );
        assert!(state.current_subagents().is_empty());
        assert!(!state.synthetic_agents.contains_key("bot-session"));

        // Once the turn starts running the row appears and reports running.
        state.on_rpc_result(
            BOT_TURN_GET_METHOD,
            json!({"turn": {
                "id": "turn-1", "conversationId": "conv-1", "sequence": 1,
                "generation": 0, "status": "running", "createdAt": "2026-12-20T10:00:00Z"
            }}),
        );
        let snapshot = state
            .synthetic_agents
            .get("bot-session")
            .expect("running snapshot");
        assert_eq!(snapshot.status, "running");
        assert_eq!(state.current_subagents().len(), 1);

        // Completing the turn keeps the row visible but idle.
        state.on_rpc_result(
            BOT_TURN_GET_METHOD,
            json!({"turn": {
                "id": "turn-1", "conversationId": "conv-1", "sequence": 1,
                "generation": 0, "status": "completed", "createdAt": "2026-12-20T10:00:00Z"
            }}),
        );
        assert_eq!(
            state.synthetic_agents.get("bot-session").unwrap().status,
            "idle"
        );
        // A turn from another generation does not prove the new session exists.
        state.on_rpc_result(
            BOT_CONVERSATION_RESET_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 1,
                "sessionAgentId": "session-new"
            }}),
        );
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [
                {"id": "turn-old", "generation": 0, "status": "completed"},
                {"id": "turn-new", "generation": 1, "status": "queued"}
            ]}),
        );
        assert!(state.current_subagents().is_empty());
        assert!(!state.synthetic_agents.contains_key("session-new"));
    }

    #[test]
    fn bot_session_change_retires_old_subagent_tabs_and_tracks_new_session() {
        let mut state = bot_test_state();
        state.agents.push(AgentSnapshot {
            id: "root".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            title: Some("root".to_owned()),
            ..Default::default()
        });
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 0,
                "sessionAgentId": "session-old"
            }}),
        );
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [bot_turn_json(0, "completed")]}),
        );
        state.open_subagents_picker();
        state.confirm_picker_selection();
        assert!(state.open_subagent_tabs.contains("session-old"));
        assert_eq!(state.selected_agent.as_deref(), Some("session-old"));
        state.select_bot_tab();

        // Reset rotates the hidden session: the old session tab is retired and
        // the picker follows the new session only after its first started turn.
        state.open_bot_confirm_reset();
        state.confirm_bot_reset();
        state.on_rpc_result(
            BOT_CONTEXT_RESET_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 1,
                "sessionAgentId": "session-new"
            }}),
        );
        assert!(!state.open_subagent_tabs.contains("session-old"));
        assert!(!state.synthetic_agents.contains_key("session-old"));
        assert!(!state.synthetic_agents.contains_key("session-new"));
        let bot_tab = bot_tab_id("w1");
        assert_eq!(
            state.subagent_parent_id().as_deref(),
            Some(bot_tab.as_str())
        );
        state.open_subagents_picker();
        assert!(!matches!(state.modal, Some(Modal::Picker(_))));
        assert_eq!(state.status_message, "No subagents for current agent");

        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [{
                "id": "turn-2", "conversationId": "conv-1", "sequence": 1,
                "generation": 1, "status": "idle", "createdAt": "2026-12-20T11:00:00Z"
            }]}),
        );
        state.open_subagents_picker();
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert_eq!(picker.title, "Subagents (1)");
                assert_eq!(picker.options[0].id, "session-new");
            }
            other => panic!("expected new session subagent picker, got {other:?}"),
        }
    }

    #[test]
    fn bot_created_subagent_stays_hidden_until_picked_but_opens_on_demand() {
        let mut state = bot_test_state();
        state.agents.push(AgentSnapshot {
            id: "root".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            title: Some("root".to_owned()),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "bot-child".to_owned(),
            provider: "codex".to_owned(),
            cwd: "/tmp/bot-child-worktree".to_owned(),
            parent_agent_id: Some("bot-session".to_owned()),
            status: "running".to_owned(),
            title: Some("bot-child-task".to_owned()),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "bot-same-child".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            parent_agent_id: Some("bot-session".to_owned()),
            status: "idle".to_owned(),
            title: Some("bot-same-child".to_owned()),
            ..Default::default()
        });
        state.select_agent("root".to_owned());
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 0,
                "sessionAgentId": "bot-session"
            }}),
        );
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [bot_turn_json(0, "running")]}),
        );
        let bot_tab = bot_tab_id("w1");
        let tab_ids = |state: &AppState| -> Vec<String> {
            state
                .current_workspace_tabs()
                .into_iter()
                .map(|agent| agent.id.clone())
                .collect()
        };
        assert_eq!(tab_ids(&state), ["root", bot_tab.as_str()]);
        assert!(
            state.tab_agents_in_workspace(OTHER_WORKSPACE_ID).is_empty(),
            "Bot-created subagent in an unresolved workspace must not create a tab"
        );

        // Picking the hidden Bot session opens its tab on demand.
        state.open_subagents_picker();
        state.confirm_picker_selection();
        assert!(state.open_subagent_tabs.contains("bot-session"));
        assert_eq!(state.selected_agent.as_deref(), Some("bot-session"));
        assert_eq!(state.subagent_parent_id().as_deref(), Some("bot-session"));

        // Its native Bot-created children are listed and open only on demand.
        state.open_subagents_picker();
        let bot_child_idx = match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert_eq!(picker.title, "Subagents (2)");
                picker
                    .options
                    .iter()
                    .position(|option| option.id == "bot-child")
                    .expect("bot-child in picker")
            }
            other => panic!("expected Bot session subagent picker, got {other:?}"),
        };
        if let Some(Modal::Picker(picker)) = &mut state.modal {
            picker.selected_idx = bot_child_idx;
        }
        state.confirm_picker_selection();
        assert!(state.open_subagent_tabs.contains("bot-child"));
        assert_eq!(state.selected_agent.as_deref(), Some("bot-child"));
        let child_workspace = state.selected_workspace.clone().unwrap();
        let child_tabs: Vec<String> = state
            .tab_agents_in_workspace(&child_workspace)
            .into_iter()
            .map(|agent| agent.id.clone())
            .collect();
        assert_eq!(child_tabs, ["bot-child"]);
    }

    #[test]
    fn bot_dispatched_tasks_do_not_auto_open_tabs_and_open_on_demand() {
        let mut state = bot_test_state();
        state.workspaces.push(Workspace {
            id: "w2".to_owned(),
            name: "worktree-2".to_owned(),
            workspace_directory: "/tmp/w2".to_owned(),
            status: "done".to_owned(),
            ..Default::default()
        });
        let tab_ids = |state: &AppState, ws_id: &str| -> Vec<String> {
            state
                .tab_agents_in_workspace(ws_id)
                .into_iter()
                .map(|agent| agent.id)
                .collect()
        };

        // 1. Initial agent.list containing ONLY Bot-dispatched tasks (real payload:
        // no parentAgentId, daemon-reserved ait.bot.* labels) must not auto-open or
        // auto-select any tab.
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [
                    {
                        "id": "bot-task-1",
                        "title": "Bot dispatched task 1",
                        "provider": "antigravity",
                        "cwd": "/tmp/w1",
                        "workspaceId": "w1",
                        "status": "running",
                        "labels": {
                            "ait.bot.scope": "w1",
                            "ait.bot.conversation": "conv-1",
                            "ait.bot.ticket": "ticket-1"
                        },
                        "updatedAt": "2026-12-21T06:13:10Z"
                    },
                    {
                        "id": "bot-task-wt",
                        "title": "Bot worktree task",
                        "provider": "antigravity",
                        "cwd": "/tmp/w2",
                        "workspaceId": "w2",
                        "status": "idle",
                        "labels": {
                            "ait.bot.scope": "w1",
                            "ait.bot.conversation": "conv-1",
                            "ait.bot.ticket": "ticket-2"
                        },
                        "updatedAt": "2026-12-21T06:12:00Z"
                    }
                ]
            }),
        );
        assert!(tab_ids(&state, "w1").is_empty());
        assert!(tab_ids(&state, "w2").is_empty());
        assert_eq!(state.selected_agent, None);
        state.select_workspace("w1".to_owned());
        assert_eq!(state.selected_agent, None);

        // 2. Subsequent agent.update for a new Bot-dispatched task must also stay
        // hidden and not auto-select, even when selected_agent is None.
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": "bot-task-2",
                    "title": "Bot dispatched task 2",
                    "provider": "codex",
                    "cwd": "/tmp/w1",
                    "workspaceId": "w1",
                    "status": "running",
                    "labels": {
                        "ait.bot.scope": "w1",
                        "ait.bot.ticket": "ticket-3"
                    },
                    "pendingPermissions": [{
                        "id": "perm-bot-2",
                        "provider": "codex",
                        "name": "bash",
                        "kind": "tool"
                    }],
                    "updatedAt": "2026-12-21T06:14:00Z"
                }
            }),
        );
        assert!(tab_ids(&state, "w1").is_empty());
        assert_eq!(state.selected_agent, None);

        // 3. Normal user-created agent arriving via agent.update still opens and selects.
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": "user-root",
                    "title": "User root agent",
                    "provider": "antigravity",
                    "cwd": "/tmp/w1",
                    "workspaceId": "w1",
                    "status": "idle",
                    "labels": {},
                    "updatedAt": "2026-12-21T06:10:00Z"
                }
            }),
        );
        assert_eq!(tab_ids(&state, "w1"), ["user-root"]);
        assert_eq!(state.selected_agent.as_deref(), Some("user-root"));

        // 4. Bot Tab lists Bot-dispatched tasks in its Subagents picker (c key),
        // and explicitly opening one shows its tab and survives agent.list refreshes.
        state.open_bot_tab();
        let bot_tab = bot_tab_id("w1");
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        state.open_subagents_picker();
        let task1_idx = match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert_eq!(picker.title, "Subagents (3)");
                picker
                    .options
                    .iter()
                    .position(|option| option.id == "bot-task-1")
                    .expect("bot-task-1 in Bot picker")
            }
            other => panic!("expected Bot subagent picker, got {other:?}"),
        };
        if let Some(Modal::Picker(picker)) = &mut state.modal {
            picker.selected_idx = task1_idx;
        }
        state.confirm_picker_selection();
        assert!(state.open_subagent_tabs.contains("bot-task-1"));
        assert_eq!(state.selected_agent.as_deref(), Some("bot-task-1"));
        assert!(tab_ids(&state, "w1").contains(&"bot-task-1".to_owned()));

        // Refreshing agent.list keeps the explicitly opened Bot task tab and keeps
        // unopened Bot tasks hidden.
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [
                    {
                        "id": "user-root",
                        "title": "User root agent",
                        "provider": "antigravity",
                        "cwd": "/tmp/w1",
                        "workspaceId": "w1",
                        "status": "idle",
                        "labels": {}
                    },
                    {
                        "id": "bot-task-1",
                        "title": "Bot dispatched task 1",
                        "provider": "antigravity",
                        "cwd": "/tmp/w1",
                        "workspaceId": "w1",
                        "status": "running",
                        "labels": {
                            "ait.bot.scope": "w1",
                            "ait.bot.ticket": "ticket-1"
                        }
                    },
                    {
                        "id": "bot-task-2",
                        "title": "Bot dispatched task 2",
                        "provider": "codex",
                        "cwd": "/tmp/w1",
                        "workspaceId": "w1",
                        "status": "running",
                        "labels": {
                            "ait.bot.scope": "w1",
                            "ait.bot.ticket": "ticket-3"
                        },
                        "pendingPermissions": [{
                            "id": "perm-bot-2",
                            "provider": "codex",
                            "name": "bash",
                            "kind": "tool"
                        }]
                    }
                ]
            }),
        );
        let tabs_after_refresh = tab_ids(&state, "w1");
        assert!(tabs_after_refresh.contains(&"user-root".to_owned()));
        assert!(tabs_after_refresh.contains(&"bot-task-1".to_owned()));
        assert!(tabs_after_refresh.contains(&bot_tab));
        assert!(!tabs_after_refresh.contains(&"bot-task-2".to_owned()));
        assert_eq!(state.selected_agent.as_deref(), Some("bot-task-1"));

        // 5. Closing an explicitly opened Bot task tab only closes the view (no
        // ArchiveAgent) and returns focus to its Bot tab.
        let close_actions = state.close_agent_tab("bot-task-1".to_owned());
        assert!(
            !close_actions
                .iter()
                .any(|action| matches!(
                    action,
                    Action::Rpc(RpcRequest { method, .. }) if method == "agent.archive.request"
                )),
            "closing a Bot task tab must not archive the agent"
        );
        assert!(!state.open_subagent_tabs.contains("bot-task-1"));
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));

        // 6. Explicit pending-approval jump opens a hidden Bot task tab on demand.
        state.select_next_pending();
        assert_eq!(state.selected_agent.as_deref(), Some("bot-task-2"));
        assert!(state.open_subagent_tabs.contains("bot-task-2"));
        assert!(tab_ids(&state, "w1").contains(&"bot-task-2".to_owned()));
    }

    #[test]
    fn bot_tab_shares_agent_tab_selection_composer_and_quick_reply() {
        let mut state = bot_test_state();
        state.agents.push(AgentSnapshot {
            id: "root".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            title: Some("root".to_owned()),
            ..Default::default()
        });
        state.select_agent("root".to_owned());
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 0,
                "sessionAgentId": "bot-session"
            }}),
        );
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [bot_turn_json(0, "completed")]}),
        );

        // The Bot tab is a normal selected AgentSnapshot-backed tab.
        let bot_tab = bot_tab_id("w1");
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        let tabs: Vec<String> = state
            .current_workspace_tabs()
            .into_iter()
            .map(|agent| agent.id)
            .collect();
        assert_eq!(tabs, ["root", bot_tab.as_str()]);
        let current = state.current_agent().expect("synthetic Bot agent");
        assert_eq!(current.id, bot_tab);
        assert_eq!(current.provider, "codex");
        assert_eq!(current.model.as_deref(), Some("gpt-5"));
        assert_eq!(current.status, "idle");
        assert_eq!(
            state
                .current_subagents()
                .into_iter()
                .map(|agent| agent.id.as_str())
                .collect::<Vec<_>>(),
            ["bot-session"]
        );

        // y / d use the unified quick-reply path and send Bot messages without
        // touching the shared composer draft.
        state.composer.set_text("draft keeps");
        let actions = state.quick_reply_current(true);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_MESSAGE_SEND_METHOD
                    && params["workspaceId"] == "w1"
                    && params["conversationId"] == "conv-1"
                    && params["text"] == "yes, continue"
        ));
        assert_eq!(state.composer.text(), "draft keeps");
        state.on_rpc_result(BOT_MESSAGE_SEND_METHOD, json!({"accepted": true}));
        let actions = state.quick_reply_current(false);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_MESSAGE_SEND_METHOD && params["text"] == "no, deny"
        ));
        assert_eq!(state.composer.text(), "draft keeps");
        state.on_rpc_result(BOT_MESSAGE_SEND_METHOD, json!({"accepted": true}));

        // Sending uses the same live composer/draft storage as Agent tabs.
        state.composer.set_text("next task");
        let actions = state.send_current_composer();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_MESSAGE_SEND_METHOD && params["text"] == "next task"
        ));
        assert!(state.composer.is_empty());

        // Tab reordering includes the Bot tab through the shared operation.
        state.move_current_tab(-1);
        let tabs: Vec<String> = state
            .current_workspace_tabs()
            .into_iter()
            .map(|agent| agent.id)
            .collect();
        assert_eq!(tabs, [bot_tab.as_str(), "root"]);
    }

    #[test]
    fn archive_or_host_removal_cleans_up_bot_tabs() {
        let mut state = bot_test_state();
        state.workspaces.push(Workspace {
            id: "w2".to_owned(),
            name: "remote".to_owned(),
            host_id: "node-1".to_owned(),
            workspace_directory: "/tmp/remote".to_owned(),
            ..Default::default()
        });
        state.host_registry.set_capabilities("node-1", crate::bot::BOT_CORE_CAPABILITIES
                .iter()
                .map(|method| (*method).to_owned())
                .collect());
        state.open_bot_tab();
        assert!(state.has_bot_tab("w1"));
        state.remove_host_records("node-1");
        assert!(state.has_bot_tab("w1"));
        assert!(state.is_bot_tab_active());

        state.select_workspace("w1".to_owned());
        state.open_bot_tab();
        let actions = state.remove_workspace_and_reselect("w1");
        assert!(!state.has_bot_tab("w1"));
        assert!(!state.is_bot_tab_active());
        assert!(actions.is_empty() || !state.is_bot_tab_active());
    }

    fn draft_test_state() -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![
            Workspace {
                id: "w1".to_owned(),
                workspace_directory: "/tmp/w1".to_owned(),
                ..Default::default()
            },
            Workspace {
                id: "w2".to_owned(),
                workspace_directory: "/tmp/w2".to_owned(),
                ..Default::default()
            },
        ];
        state.agents = vec![
            AgentSnapshot {
                id: "a1".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w1".to_owned()),
                status: "idle".to_owned(),
                ..Default::default()
            },
            AgentSnapshot {
                id: "a2".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w1".to_owned()),
                status: "idle".to_owned(),
                ..Default::default()
            },
            AgentSnapshot {
                id: "a3".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w2".to_owned()),
                status: "idle".to_owned(),
                ..Default::default()
            },
        ];
        state
    }

    #[test]
    fn unsent_drafts_are_kept_per_agent_across_tabs() {
        let mut state = draft_test_state();
        state.select_agent("a1".to_owned());
        state.composer.set_text("draft for a1");

        // 切到另一个 Tab 不应看到 a1 的草稿。
        state.move_agent_tab(1);
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        assert!(state.composer.is_empty());
        state.composer.set_text("draft for a2");

        // 切回来各自恢复，互不串台。
        state.select_agent("a1".to_owned());
        assert_eq!(state.composer.text(), "draft for a1");
        state.select_agent("a2".to_owned());
        assert_eq!(state.composer.text(), "draft for a2");

        // 跨 Workspace 切换也保持各自的草稿。
        state.select_workspace("w2".to_owned());
        assert_eq!(state.selected_agent.as_deref(), Some("a3"));
        assert!(state.composer.is_empty());
        state.composer.set_text("draft for a3");
        state.select_workspace("w1".to_owned());
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        assert_eq!(state.composer.text(), "draft for a2");
        state.select_agent("a1".to_owned());
        assert_eq!(state.composer.text(), "draft for a1");
        state.select_agent("a3".to_owned());
        assert_eq!(state.composer.text(), "draft for a3");
    }

    #[test]
    fn draft_attachments_follow_agent_and_are_removed_with_agent() {
        let dir = std::env::temp_dir().join(format!("ait-tui-draft-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("note.txt");
        std::fs::write(&path, b"note").unwrap();

        let mut state = draft_test_state();
        state.select_agent("a1".to_owned());
        state.composer.set_text("with file");
        state.draft_attachments.push(DraftAttachment {
            path: path.clone(),
            file_name: "note.txt".to_owned(),
            mime_type: "text/plain".to_owned(),
            size: 4,
        });

        state.select_agent("a2".to_owned());
        assert!(state.draft_attachments.is_empty());
        assert!(path.exists());
        state.select_agent("a1".to_owned());
        assert_eq!(state.draft_attachments.len(), 1);
        assert_eq!(state.composer.text(), "with file");

        // 归档当前 Agent：草稿附件文件也随之清理，不会恢复到别人身上。
        state.select_agent("a2".to_owned());
        state.on_event("agent.update", &json!({"kind": "remove", "agentId": "a1"}));
        assert!(!path.exists(), "attachment removed with its agent draft");
        assert!(!state.agent_drafts.contains_key("a1"));
        assert!(!state.agents.iter().any(|agent| agent.id == "a1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_upload_restores_draft_to_original_agent_after_tab_switch() {
        let dir = std::env::temp_dir().join(format!("ait-tui-draft-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("log.txt");
        std::fs::write(&path, b"hello log").unwrap();

        let mut state = draft_test_state();
        state.select_agent("a1".to_owned());
        state.composer.set_text("看日志");
        state.draft_attachments.push(DraftAttachment {
            path: path.clone(),
            file_name: "log.txt".to_owned(),
            mime_type: "text/plain".to_owned(),
            size: 9,
        });

        let actions = state.send_current_composer();
        assert!(matches!(actions.as_slice(), [Action::UploadFile { .. }]));
        assert!(state.pending_send.is_some());

        // 上传期间切到另一个 Tab 并输入新草稿。
        state.select_agent("a2".to_owned());
        state.composer.set_text("draft for a2");

        state.on_rpc_result_for_host(
            FILE_UPLOAD_METHOD,
            json!({"file": null, "error": "boom"}),
            LOCAL_HOST_ID,
        );
        assert_eq!(state.composer.text(), "draft for a2");
        assert!(state.draft_attachments.is_empty());

        // 回到 a1：恢复失败的消息和附件。
        state.select_agent("a1".to_owned());
        assert_eq!(state.composer.text(), "看日志");
        assert_eq!(state.draft_attachments.len(), 1);
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_agent_provider_and_model_lists_cache_and_background_refresh() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {"id": "a1", "provider": "codex", "model": "gpt-5",
                              "cwd": "/tmp/w", "status": "idle",
                              "title": "current", "pendingPermissions": []}
                }]
            }),
        );

        // 首次打开：无缓存，先进入加载态并请求 provider 列表。
        let actions = state.open_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == "provider.available.list.request"
        ));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert!(modal.providers_loading);
        assert!(modal.providers.is_empty());
        assert!(modal.models.is_empty());
        assert!(modal.models_loading);

        // provider 响应写入缓存，并为全部可用 provider 后台刷新模型。
        let actions = state.on_rpc_result(
            "provider.available.list.request",
            json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true}
            ]}),
        );
        assert!(matches!(
            actions.as_slice(),
            [
                Action::Rpc(RpcRequest { method: first_method, params: first_params, .. }),
                Action::Rpc(RpcRequest { method: second_method, params: second_params, .. }),
            ] if first_method == "provider.models.list.request"
                && second_method == "provider.models.list.request"
                && first_params["provider"] == "codex"
                && second_params["provider"] == "opencode"
        ));
        assert_eq!(
            state
                .provider_list_cache
                .as_ref()
                .map(|providers| providers.len()),
            Some(2)
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert!(!modal.providers_loading);
        assert_eq!(modal.providers.len(), 2);

        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [
                {"id": "gpt-5", "label": "GPT-5"},
                {"id": "gpt-4", "label": "GPT-4"}
            ]}),
        );
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "opencode", "models": [{"id": "m1", "label": "M1"}]}),
        );
        assert_eq!(
            state
                .provider_models_cache
                .get("codex")
                .map(|models| models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>()),
            Some(vec!["gpt-5", "gpt-4"])
        );

        // 再次打开：先用缓存立即展示，不等后台刷新。
        state.modal = None;
        let actions = state.open_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == "provider.available.list.request"
        ));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert!(!modal.providers_loading);
        assert_eq!(modal.providers.len(), 2);
        assert!(!modal.models_loading);
        assert_eq!(modal.models.len(), 2);
        assert_eq!(modal.desired_model, "gpt-5");

        // 后台 provider 刷新返回前，缓存保持旧数据。
        assert_eq!(state.provider_list_cache.as_ref().map(|p| p.len()), Some(2));
        let actions = state.on_rpc_result(
            "provider.available.list.request",
            json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true},
                {"provider": "claude", "available": true}
            ]}),
        );
        assert_eq!(
            state.provider_list_cache.as_ref().map(|p| p.len()),
            Some(3),
            "provider cache replaced after refresh response"
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "provider.models.list.request" && params["provider"] == "claude"
        )));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.providers.len(), 3);
        assert_eq!(modal.desired_provider, "codex");
        assert_eq!(
            modal.models.len(),
            2,
            "old model list still shown before refresh"
        );
        assert_eq!(
            state
                .provider_models_cache
                .get("codex")
                .and_then(|models| models.first())
                .map(|model| model.id.as_str()),
            Some("gpt-5")
        );

        // 后台模型刷新返回后替换缓存与当前列表，并按 id 保持选中的模型。
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [
                {"id": "gpt-6", "label": "GPT-6"},
                {"id": "gpt-5", "label": "GPT-5"}
            ]}),
        );
        assert_eq!(
            state
                .provider_models_cache
                .get("codex")
                .map(|models| models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>()),
            Some(vec!["gpt-6", "gpt-5"])
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(
            modal
                .models
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["gpt-6", "gpt-5"]
        );
        assert_eq!(modal.model_idx, 1);
        assert_eq!(modal.desired_model, "gpt-5");

        // 后台刷新失败时保留缓存列表，不被空错误结果覆盖。
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [], "error": "boom"}),
        );
        assert_eq!(
            state
                .provider_models_cache
                .get("codex")
                .map(|models| models.len()),
            Some(2)
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.models.len(), 2);
        assert!(modal.models_error.is_none());
    }

    #[test]
    fn new_agent_switching_provider_uses_cached_models_immediately() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.last_agent_selection = Some(("codex".to_owned(), Some("gpt-5".to_owned())));
        state.provider_list_cache = Some(vec![
            ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            },
            ProviderInfo {
                provider: "opencode".to_owned(),
                available: true,
                error: None,
            },
        ]);
        state.provider_models_cache.insert(
            "codex".to_owned(),
            vec![ModelInfo {
                id: "gpt-5".to_owned(),
                label: "GPT-5".to_owned(),
                thinking_options: vec![],
                default_thinking_option_id: None,
            }],
        );
        state.provider_models_cache.insert(
            "opencode".to_owned(),
            vec![
                ModelInfo {
                    id: "m1".to_owned(),
                    label: "M1".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                },
                ModelInfo {
                    id: "m2".to_owned(),
                    label: "M2".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                },
            ],
        );

        let _ = state.open_new_agent_modal();
        {
            let Some(Modal::NewAgent(modal)) = &state.modal else {
                panic!("new agent modal");
            };
            assert!(!modal.providers_loading);
            assert!(!modal.models_loading);
            assert_eq!(modal.models.len(), 1);
            assert_eq!(modal.desired_model, "gpt-5");
        }

        // 切换 provider：立刻显示缓存的模型列表，同时后台刷新该 provider。
        let actions = state.new_agent_move_provider(1);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "provider.models.list.request" && params["provider"] == "opencode"
        ));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(modal.desired_provider, "opencode");
        assert_eq!(
            modal
                .models
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["m1", "m2"]
        );
        assert!(!modal.models_loading);
        assert_eq!(modal.desired_model, "m1");

        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.move_model(1);
        }
        state.on_rpc_result(
            "provider.models.list.request",
            json!({"provider": "opencode", "models": [
                {"id": "m0", "label": "M0"},
                {"id": "m2", "label": "M2"},
                {"id": "m3", "label": "M3"}
            ]}),
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal");
        };
        assert_eq!(
            modal
                .models
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["m0", "m2", "m3"]
        );
        assert_eq!(modal.desired_model, "m2");
        assert_eq!(modal.model_idx, 1);
    }

    #[test]
    fn rewind_state_flow_capabilities_confirm_response_and_draft_restore() {
        use crate::client::protocol::{TimelineEntry, Workspace};
        use crate::rewind::{AGENT_REWIND_METHOD, RewindCapabilities, RewindMode, RewindStep};

        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            title: Some("Repo".to_owned()),
            workspace_directory: "/repo".to_owned(),
            ..Default::default()
        });
        let mut agent = AgentSnapshot {
            id: "a1".to_owned(),
            provider: "claude".to_owned(),
            cwd: "/repo".to_owned(),
            workspace_id: Some("ws-1".to_owned()),
            status: "idle".to_owned(),
            rewind: RewindCapabilities {
                conversation: true,
                files: true,
                both: true,
            },
            ..Default::default()
        };
        let agent2 = AgentSnapshot {
            id: "a2".to_owned(),
            provider: "claude".to_owned(),
            cwd: "/repo".to_owned(),
            workspace_id: Some("ws-1".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        };
        state.agents = vec![agent.clone(), agent2];
        state.selected_workspace = Some("ws-1".to_owned());
        state.selected_agent = Some("a1".to_owned());
        state.timelines.insert(
            "a1".to_owned(),
            Timeline {
                epoch: Some("ep-1".to_owned()),
                entries: vec![
                    TimelineEntry::from_item(
                        "claude".to_owned(),
                        json!({"type": "user_message", "text": "fix bug", "messageId": "m-1"}),
                        String::new(),
                        None,
                        1,
                    ),
                    TimelineEntry::from_item(
                        "claude".to_owned(),
                        json!({"type": "assistant_message", "text": "done"}),
                        String::new(),
                        None,
                        2,
                    ),
                    TimelineEntry::from_item(
                        "claude".to_owned(),
                        json!({"type": "user_message", "text": "no id"}),
                        String::new(),
                        None,
                        3,
                    ),
                ],
                ..Default::default()
            },
        );
        let view = TimelineView {
            selected_entry: Some(0),
            ..Default::default()
        };
        state.timeline_views.insert("a1".to_owned(), view);

        // 1) 旧 daemon 无 agent.rewind.request 能力时隐藏且不弹窗。
        assert!(!state.can_rewind_agent(&agent));
        let _ = state.open_rewind_modal();
        assert!(state.modal.is_none());

        // 2) 开启能力后，选中非 user_message 或缺 messageId 的消息均拒绝打开。
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![AGENT_REWIND_METHOD.to_owned()]);
        assert!(state.can_rewind_agent(&agent));
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(1);
        let _ = state.open_rewind_modal();
        assert!(state.modal.is_none());
        assert!(state.status_message.contains("用户消息"));

        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(2);
        let _ = state.open_rewind_modal();
        assert!(state.modal.is_none());
        assert!(state.status_message.contains("messageId"));

        // 3) 选中合法 user_message 打开 RewindModal，进入二次确认并提交。
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(0);
        let _ = state.open_rewind_modal();
        let Some(Modal::Rewind(modal)) = &mut state.modal else {
            panic!("expected rewind modal");
        };
        assert_eq!(modal.step, RewindStep::SelectMode);
        assert_eq!(
            modal.options,
            vec![
                RewindMode::Conversation,
                RewindMode::Files,
                RewindMode::Both
            ]
        );
        // 选择 Both (index 2)
        modal.select_index(2);
        state.rewind_enter_confirm();
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if m.step == RewindStep::Confirm && m.selected_mode() == Some(RewindMode::Both)
        ));

        let actions = state.submit_rewind_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == AGENT_REWIND_METHOD
                    && params["agentId"] == "a1"
                    && params["messageId"] == "m-1"
                    && params["mode"] == RewindMode::Both.as_str()
        ));
        assert!(matches!(&state.modal, Some(Modal::Rewind(m)) if m.pending));
        // pending 期间重复提交被忽略。
        assert!(state.submit_rewind_modal().is_empty());

        // 4) 失败响应解除 pending 并保留弹窗显示错误。
        let _ = state.on_rpc_result(
            AGENT_REWIND_METHOD,
            json!({"agentId": "a1", "ok": false, "error": "cannot rewind files"}),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if !m.pending && m.error.as_deref() == Some("cannot rewind files")
        ));

        // 5) 重新提交并成功（Both）：关闭弹窗、清空旧 timeline、刷新 tail、恢复原消息到空草稿。
        let _ = state.submit_rewind_modal();
        let actions = state.on_rpc_result(
            AGENT_REWIND_METHOD,
            json!({"agentId": "a1", "ok": true, "error": null}),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.composer.text(), "fix bug");
        assert!(state.timelines.get("a1").unwrap().entries.is_empty());
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.timeline.get.request"
                    && params["agentId"] == "a1"
                    && params.get("allowCached").is_none()
        ));

        // 6) 若当前草稿非空，conversation 回退不覆盖现有草稿；files 回退也不修改草稿。
        state.composer.set_text("in-progress draft".to_owned());
        state
            .timelines
            .get_mut("a1")
            .unwrap()
            .entries
            .push(TimelineEntry::from_item(
                "claude".to_owned(),
                json!({"type": "user_message", "text": "earlier", "messageId": "m-0"}),
                String::new(),
                None,
                1,
            ));
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(0);
        let _ = state.open_rewind_modal();
        state.rewind_enter_confirm();
        let _ = state.submit_rewind_modal();
        let _ = state.on_rpc_result(
            AGENT_REWIND_METHOD,
            json!({"agentId": "a1", "ok": true, "error": null}),
        );
        assert_eq!(state.composer.text(), "in-progress draft");

        // 7) 切到别的 Tab 后，rewind 成功仍按 Tab 隔离恢复到原 Agent 草稿。
        state.composer.set_text(String::new());
        state
            .timelines
            .get_mut("a1")
            .unwrap()
            .entries
            .push(TimelineEntry::from_item(
                "claude".to_owned(),
                json!({"type": "user_message", "text": "isolated prompt", "messageId": "m-9"}),
                String::new(),
                None,
                1,
            ));
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(0);
        let _ = state.open_rewind_modal();
        state.rewind_enter_confirm();
        let _ = state.submit_rewind_modal();
        let _ = state.select_agent("a2".to_owned());
        let _ = state.on_rpc_result(
            AGENT_REWIND_METHOD,
            json!({"agentId": "a1", "ok": true, "error": null}),
        );
        assert_eq!(state.composer.text(), "");
        assert_eq!(
            state.agent_drafts.get("a1").map(|d| d.composer.text()),
            Some("isolated prompt")
        );

        // 8) Agent 无 rewind 能力时 can_rewind_agent 为 false。
        agent.rewind = RewindCapabilities::default();
        assert!(!state.can_rewind_agent(&agent));
    }

    #[test]
    fn fork_via_new_agent_modal_selects_workspace_agent_and_model_creates_and_attaches_context() {
        use crate::client::protocol::{AgentSnapshot, TimelineEntry, Workspace};
        use crate::fork::{
            AGENT_CREATE_METHOD, AGENT_FORK_CONTEXT_METHOD, ForkStage, PendingForkContext,
        };

        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            title: Some("Repo".to_owned()),
            workspace_directory: "/repo".to_owned(),
            ..Default::default()
        });
        state.agents = vec![
            AgentSnapshot {
                id: "a1".to_owned(),
                provider: "claude".to_owned(),
                cwd: "/repo".to_owned(),
                workspace_id: Some("ws-1".to_owned()),
                model: Some("sonnet".to_owned()),
                thinking: Some("high".to_owned()),
                mode_id: Some("plan".to_owned()),
                mode: Some("Plan".to_owned()),
                status: "idle".to_owned(),
                title: Some("Fix login".to_owned()),
                ..Default::default()
            },
            AgentSnapshot {
                id: "a-guru".to_owned(),
                provider: "opencode".to_owned(),
                cwd: "/repo".to_owned(),
                workspace_id: Some("ws-1".to_owned()),
                model: Some("gemini-4-neon".to_owned()),
                thinking: Some("medium".to_owned()),
                mode_id: Some("build".to_owned()),
                mode: Some("Build".to_owned()),
                status: "idle".to_owned(),
                title: Some("guru".to_owned()),
                ..Default::default()
            },
        ];
        state.selected_workspace = Some("ws-1".to_owned());
        state.selected_agent = Some("a1".to_owned());
        state.timelines.insert(
            "a1".to_owned(),
            Timeline {
                epoch: Some("ep-1".to_owned()),
                entries: vec![
                    TimelineEntry::from_item(
                        "claude".to_owned(),
                        json!({"type": "assistant_message", "text": "no id"}),
                        String::new(),
                        None,
                        1,
                    ),
                    TimelineEntry::from_item(
                        "claude".to_owned(),
                        json!({"type": "user_message", "text": "hello", "messageId": "u-1"}),
                        String::new(),
                        None,
                        2,
                    ),
                    TimelineEntry::from_item(
                        "claude".to_owned(),
                        json!({"type": "assistant_message", "text": "done analyzing login", "messageId": "msg-a1"}),
                        String::new(),
                        None,
                        3,
                    ),
                ],
                ..Default::default()
            },
        );
        state.timeline_views.insert(
            "a1".to_owned(),
            TimelineView {
                selected_entry: Some(2),
                ..Default::default()
            },
        );

        // 1) Old daemon without agent.fork_context.request hides/rejects the action.
        assert!(!state.can_fork_agent(&state.agents[0]));
        let _ = state.open_fork_modal();
        assert!(state.modal.is_none());
        assert!(state.status_message.contains("不支持 Fork"));

        // 2) Capability enabled: only assistant messages with messageId can be forked.
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                AGENT_FORK_CONTEXT_METHOD.to_owned(),
                "provider.models.list.request".to_owned(),
            ],
        );
        assert!(state.can_fork_agent(&state.agents[0]));
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(0);
        let _ = state.open_fork_modal();
        assert!(state.modal.is_none());
        assert!(state.status_message.contains("messageId"));
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(1);
        let _ = state.open_fork_modal();
        assert!(state.modal.is_none());
        assert!(state.status_message.contains("Assistant"));

        // 3) Valid assistant message opens the reused New Agent modal in fork mode.
        state.timeline_views.get_mut("a1").unwrap().selected_entry = Some(2);
        let open_actions = state.open_fork_modal();
        assert!(matches!(
            open_actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "provider.models.list.request"
                    && params["provider"] == "claude"
                    && params["cwd"] == "/repo"
        ), "{open_actions:?}");
        match &state.modal {
            Some(Modal::NewAgent(modal)) => {
                assert_eq!(modal.focus, ModalFocus::Search);
                let fork = modal.fork.as_ref().expect("fork draft");
                assert_eq!(fork.source_agent_id, "a1");
                assert_eq!(fork.host_id, LOCAL_HOST_ID);
                assert_eq!(fork.boundary_message_id, "msg-a1");
                assert_eq!(fork.source_title, "Fix login");
                assert_eq!(fork.boundary_preview, "done analyzing login");
                assert_eq!(fork.new_title, "Fork · Fix login");
                assert_eq!(modal.fork_agents.len(), 2);
                assert_eq!(modal.fork_agents[0].id, "a1");
                assert_eq!(modal.fork_agents[1].id, "a-guru");
                assert_eq!(modal.fork_agents[1].display_name(), "guru");
                assert_eq!(modal.fork_agent_idx, 0);
                assert_eq!(modal.desired_provider, "claude");
                assert_eq!(modal.desired_model, "sonnet");
                assert!(modal.models_loading);
            }
            other => panic!("expected new agent modal, got {other:?}"),
        }

        // Source provider model catalog arrives and is cached.
        let actions = state.on_rpc_result(
            "provider.models.list.request",
            json!({
                "provider": "claude",
                "models": [{
                    "id": "sonnet", "label": "Sonnet",
                    "thinkingOptions": [{"id": "high", "label": "High"}]
                }],
                "error": null
            }),
        );
        assert!(actions.is_empty());

        // Selecting workspace Ait Agent "guru" switches provider/cwd/mode and
        // requests that provider's model catalog.
        let actions = state.new_agent_move_provider(1);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "provider.models.list.request"
                    && params["provider"] == "opencode"
                    && params["cwd"] == "/repo"
        ), "{actions:?}");
        match &state.modal {
            Some(Modal::NewAgent(modal)) => {
                assert_eq!(modal.fork_agent_idx, 1);
                assert_eq!(modal.selected_fork_agent().map(|a| a.id.as_str()), Some("a-guru"));
                assert_eq!(modal.desired_provider, "opencode");
                assert_eq!(modal.desired_model, "gemini-4-neon");
                assert!(modal.models_loading);
            }
            other => panic!("expected new agent modal, got {other:?}"),
        }
        let actions = state.on_rpc_result(
            "provider.models.list.request",
            json!({
                "provider": "opencode",
                "models": [
                    {
                        "id": "gemini-4-neon", "label": "Gemini 4 Neon",
                        "thinkingOptions": [{"id": "medium", "label": "Medium"}]
                    },
                    {
                        "id": "gemini-pro", "label": "Gemini Pro",
                        "thinkingOptions": [{"id": "high", "label": "High"}]
                    }
                ],
                "error": null
            }),
        );
        assert!(actions.is_empty());
        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.focus = ModalFocus::Search;
            modal.clear_search();
            for ch in "gemini-pro".chars() {
                modal.push_search_char(ch);
            }
            assert_eq!(modal.global_matches(&state.provider_models_cache).len(), 1);
        } else {
            panic!("new agent modal disappeared");
        }
        assert!(state.choose_new_agent_search_match());
        match &state.modal {
            Some(Modal::NewAgent(modal)) => {
                assert_eq!(modal.desired_model, "gemini-pro");
                assert_eq!(modal.focus, ModalFocus::Model);
            }
            other => panic!("expected new agent modal, got {other:?}"),
        }

        // 4) Ctrl+S-style submit closes the modal immediately, selects the
        // fork placeholder tab, and requests the fork context first; the Agent
        // is created only after context succeeds.
        let actions = state.submit_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { host_id, method, params, .. })]
                if host_id == LOCAL_HOST_ID
                    && method == AGENT_FORK_CONTEXT_METHOD
                    && params == &json!({"agentId": "a1", "boundaryMessageId": "msg-a1"})
        ));
        assert!(state.modal.is_none());
        let placeholder_id = state
            .selected_agent
            .clone()
            .expect("fork placeholder tab selected immediately");
        assert!(is_pending_agent_tab_id(&placeholder_id));
        assert_eq!(state.pending_new_agents.len(), 1);
        let expected_key = match state.pending_fork.as_ref() {
            Some(pending) => {
                assert_eq!(pending.stage, ForkStage::RequestingContext);
                assert_eq!(pending.provider, "opencode");
                assert_eq!(pending.model.as_deref(), Some("gemini-pro"));
                assert_eq!(pending.cwd, "/repo");
                assert_eq!(pending.workspace_id.as_deref(), Some("ws-1"));
                assert_eq!(pending.mode_id.as_deref(), Some("build"));
                assert_eq!(pending.thinking_option_id.as_deref(), Some("medium"));
                pending.idempotency_key.clone()
            }
            None => panic!("pending fork missing"),
        };
        // While a fork is in-flight, opening another fork is rejected.
        assert!(state.open_fork_modal().is_empty());
        assert!(state.status_message.contains("正在分叉"));

        // 5) Context success immediately issues agent.create.request with the
        // selected workspace Agent config + model override.
        let attachment = json!({
            "type": "text",
            "mimeType": "text/plain",
            "contextKind": "chat_history",
            "title": "Chat history",
            "text": "<chat-history-summary>done analyzing login</chat-history-summary>"
        });
        let actions = state.on_rpc_result(
            AGENT_FORK_CONTEXT_METHOD,
            json!({
                "requestId": "r1",
                "agentId": "a1",
                "attachment": attachment,
                "itemCount": 2,
                "boundaryMessageId": "msg-a1",
                "error": null
            }),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { host_id, method, params, .. })]
                if host_id == LOCAL_HOST_ID
                    && method == AGENT_CREATE_METHOD
                    && params["config"]["provider"] == "opencode"
                    && params["config"]["cwd"] == "/repo"
                    && params["config"]["model"] == "gemini-pro"
                    && params["config"]["modeId"] == "build"
                    && params["config"]["thinkingOptionId"] == "medium"
                    && params["config"]["title"] == "Fork · Fix login"
                    && params["workspaceId"] == "ws-1"
                    && params["idempotencyKey"] == expected_key
                    && params.get("initialPrompt").is_none()
                    && params.get("attachments").is_none()
        ), "{actions:?}");
        assert!(state.pending_fork.as_ref().is_some_and(
            |pending| pending.stage == ForkStage::CreatingAgent
        ));
        assert_eq!(state.selected_agent.as_deref(), Some(placeholder_id.as_str()));

        // 6) Create success binds the placeholder to the new Agent and holds
        // the context attachment.
        let actions = state.on_rpc_result(
            AGENT_CREATE_METHOD,
            json!({
                "agentId": "a2",
                "agent": {
                    "id": "a2",
                    "provider": "opencode",
                    "cwd": "/repo",
                    "workspaceId": "ws-1",
                    "model": "gemini-pro",
                    "status": "idle",
                    "title": "Fork · Fix login"
                },
                "error": null
            }),
        );
        assert!(state.modal.is_none());
        assert!(state.pending_fork.is_none());
        assert!(state.pending_new_agents.is_empty());
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        assert_eq!(state.selected_workspace.as_deref(), Some("ws-1"));
        assert!(state.agents.iter().any(|agent| agent.id == "a2"));
        assert!(actions.iter().any(
            |action| matches!(
                action,
                Action::Rpc(RpcRequest { method, params, .. })
                    if method == "agent.timeline.get.request" && params["agentId"] == "a2"
            )
        ));
        assert!(matches!(
            state.pending_fork_contexts.get("a2"),
            Some(PendingForkContext { attachment: stored, item_count: 2, source_agent_id })
                if stored == &attachment && source_agent_id == "a1"
        ));
        assert_eq!(
            state
                .current_fork_context()
                .map(|context| context.item_count),
            Some(2)
        );

        // 7) The first message of the forked Agent sends the chat_history attachment once.
        state.composer.set_text("continue from here".to_owned());
        let actions = state.send_current_composer();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.message.send.request"
                    && params["agentId"] == "a2"
                    && params["text"] == "continue from here"
                    && params["attachments"].as_array().is_some_and(|attachments| attachments.len() == 1
                        && attachments[0]["contextKind"] == "chat_history")
        ));
        // Attachment stays pending until the host accepts the send.
        assert!(state.pending_fork_contexts.contains_key("a2"));
        let _ = state.on_rpc_result(
            "agent.message.send.request",
            json!({"agentId": "a2", "accepted": true, "error": null}),
        );
        assert!(!state.pending_fork_contexts.contains_key("a2"));
        let actions = state.send_current_composer();
        assert!(actions.is_empty());
        assert!(state.pending_fork_contexts.is_empty());
    }

    #[test]
    fn fork_via_new_agent_modal_validation_errors_and_cache() {
        use crate::client::protocol::{AgentSnapshot, ModelInfo, SelectOption, TimelineEntry, Workspace};
        use crate::fork::{AGENT_CREATE_METHOD, AGENT_FORK_CONTEXT_METHOD};

        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                AGENT_FORK_CONTEXT_METHOD.to_owned(),
                "provider.models.list.request".to_owned(),
            ],
        );
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            workspace_directory: "/repo".to_owned(),
            ..Default::default()
        });
        state.provider_models_cache.insert(
            "claude".to_owned(),
            vec![ModelInfo {
                id: "sonnet".to_owned(),
                label: "Sonnet".to_owned(),
                thinking_options: vec![SelectOption {
                    id: "high".to_owned(),
                    label: "High".to_owned(),
                }],
                default_thinking_option_id: None,
            }],
        );
        state.agents = vec![AgentSnapshot {
            id: "a1".to_owned(),
            provider: "claude".to_owned(),
            cwd: "/repo".to_owned(),
            workspace_id: Some("ws-1".to_owned()),
            model: Some("sonnet".to_owned()),
            thinking: Some("high".to_owned()),
            mode_id: Some("plan".to_owned()),
            status: "idle".to_owned(),
            title: Some("Fix login".to_owned()),
            ..Default::default()
        }];
        state.selected_workspace = Some("ws-1".to_owned());
        state.selected_agent = Some("a1".to_owned());
        state.timelines.insert(
            "a1".to_owned(),
            Timeline {
                entries: vec![TimelineEntry::from_item(
                    "claude".to_owned(),
                    json!({"type": "assistant_message", "text": "done", "messageId": "msg-a1"}),
                    String::new(),
                    None,
                    1,
                )],
                ..Default::default()
            },
        );
        state.timeline_views.insert(
            "a1".to_owned(),
            TimelineView {
                selected_entry: Some(0),
                ..Default::default()
            },
        );

        // Cache hit shows models immediately while still refreshing in background.
        let open_actions = state.open_fork_modal();
        assert!(matches!(
            open_actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == "provider.models.list.request"
        ));
        match &state.modal {
            Some(Modal::NewAgent(modal)) => {
                assert_eq!(modal.models.len(), 1);
                assert!(!modal.models_loading);
                assert_eq!(modal.models_error, None);
            }
            other => panic!("expected new agent modal, got {other:?}"),
        }

        // Invalid target Agent config blocks submit and keeps the modal open.
        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.fork_agents[0].provider.clear();
        }
        assert!(state.submit_new_agent_modal().is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal))
                if modal
                    .error
                    .as_deref()
                    .is_some_and(|e| e.contains("缺少 provider"))
        ));
        assert!(state.pending_fork.is_none());

        // Model catalog error surfaces inline.
        let request_id = open_actions[0]
            .rpc_request_id()
            .expect("models request id")
            .to_owned();
        let _ = state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "provider.models.list.request".to_owned(),
            request_id: Some(request_id),
            code: "busy".to_owned(),
            message: "models unavailable".to_owned(),
        });
        if let Some(Modal::NewAgent(modal)) = &state.modal {
            assert!(!modal.models_loading);
            assert!(
                modal
                    .models_error
                    .as_deref()
                    .is_some_and(|e| e.contains("models unavailable"))
            );
        } else {
            panic!("new agent modal disappeared");
        }

        // Restore valid target and retry.
        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.fork_agents[0].provider = "claude".to_owned();
            modal.error = None;
            modal.models_error = None;
        }
        let actions = state.submit_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == AGENT_FORK_CONTEXT_METHOD
        ));
        assert!(state.pending_fork.is_some());
        assert_eq!(state.pending_new_agents.len(), 1);
        assert!(
            state
                .selected_agent
                .as_deref()
                .is_some_and(is_pending_agent_tab_id)
        );

        // Context error cleans up the placeholder and pending state, and reports the error.
        let _ = state.on_rpc_result(
            AGENT_FORK_CONTEXT_METHOD,
            json!({"attachment": null, "error": "boundary not found"}),
        );
        assert!(state.pending_fork.is_none());
        assert!(state.pending_new_agents.is_empty());
        assert!(state.status_message.contains("boundary not found"));

        // Fresh fork: context success then create error surfaces provider error.
        let _ = state.open_fork_modal();
        let actions = state.submit_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == AGENT_FORK_CONTEXT_METHOD
        ));
        let actions = state.on_rpc_result(
            AGENT_FORK_CONTEXT_METHOD,
            json!({
                "attachment": {"type":"text","mimeType":"text/plain","text":"ctx"},
                "itemCount": 1,
                "error": null
            }),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == AGENT_CREATE_METHOD
        ));
        let _ = state.on_rpc_result(
            AGENT_CREATE_METHOD,
            json!({"agent": null, "error": "provider busy"}),
        );
        assert!(state.pending_fork.is_none());
        assert!(state.pending_new_agents.is_empty());
        assert!(state.status_message.contains("provider busy"));
        assert!(state.pending_fork_contexts.is_empty());
    }

    #[test]
    fn fork_routes_remote_host_and_removing_agent_clears_pending_context() {
        use crate::client::protocol::TimelineEntry;
        use crate::fork::{AGENT_CREATE_METHOD, AGENT_FORK_CONTEXT_METHOD};
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        let host = "node-remote";
        state.host_registry.set_capabilities(host, vec![AGENT_FORK_CONTEXT_METHOD.to_owned()]);
        state.agents = vec![AgentSnapshot {
            id: "remote-a1".to_owned(),
            provider: "claude".to_owned(),
            cwd: "/repo".to_owned(),
            status: "idle".to_owned(),
            host_id: host.to_owned(),
            ..Default::default()
        }];
        state.selected_agent = Some("remote-a1".to_owned());
        state.timelines.insert(
            "remote-a1".to_owned(),
            Timeline {
                entries: vec![TimelineEntry::from_item(
                    "claude".to_owned(),
                    json!({"type":"assistant_message","text":"hi","messageId":"m1"}),
                    String::new(),
                    None,
                    1,
                )],
                ..Default::default()
            },
        );
        state.timeline_views.insert(
            "remote-a1".to_owned(),
            TimelineView {
                selected_entry: Some(0),
                ..Default::default()
            },
        );
        assert!(state.can_fork_agent(&state.agents[0]));
        let _ = state.open_fork_modal();
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.fork.is_some()
        ));
        let actions = state.submit_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { host_id, method, .. })]
                if host_id == host && method == AGENT_FORK_CONTEXT_METHOD
        ));
        let actions = state.on_rpc_result_for_host(
            AGENT_FORK_CONTEXT_METHOD,
            json!({
                "attachment": {"type":"text","mimeType":"text/plain","text":"ctx"},
                "itemCount": 1,
                "error": null
            }),
            host,
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { host_id, method, .. })]
                if host_id == host && method == AGENT_CREATE_METHOD
        ));
        let _ = state.on_rpc_result_for_host(
            AGENT_CREATE_METHOD,
            json!({
                "agent": {"id":"remote-a2","provider":"claude","cwd":"/repo","status":"idle"},
                "error": null
            }),
            host,
        );
        assert_eq!(
            state.agent_by_id("remote-a2").map(|a| a.host_id.as_str()),
            Some(host)
        );
        assert!(state.pending_fork_contexts.contains_key("remote-a2"));
        // Removing the Agent drops its pending context attachment.
        let _ = state.remove_agent_and_reselect("remote-a2");
        assert!(!state.pending_fork_contexts.contains_key("remote-a2"));
    }

    #[test]
    fn rpc_context_routes_bot_get_and_tickets_by_workspace() {
        let mut state = bot_test_state();
        state.workspaces.push(Workspace {
            id: "w2".to_owned(),
            name: "two".to_owned(),
            workspace_directory: "/tmp/two".to_owned(),
            ..Default::default()
        });
        for ws in ["w1", "w2"] {
            state.bot_tabs.insert(
                ws.to_owned(),
                BotModal {
                    host_id: LOCAL_HOST_ID.to_owned(),
                    workspace_id: ws.to_owned(),
                    supported: true,
                    loading: true,
                    ..Default::default()
                },
            );
        }
        let params = json!({ "workspaceId": "w2" });
        let bot_get = state.issue_rpc(
            LOCAL_HOST_ID,
            BOT_GET_METHOD,
            params,
            RequestKind::BotTab {
                workspace_id: "w2".to_owned(),
            },
        );
        let bot_get_id = bot_get.rpc_request_id().expect("bot get id").to_owned();
        let _ = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_GET_METHOD.to_owned(),
            request_id: bot_get_id,
            result: json!({"workspaceId": "w2", "bot": bot_view_json("active")}),
        });
        assert!(!state.bot_tabs["w2"].loading);
        assert!(state.bot_tabs["w2"].loaded);
        assert!(
            state.bot_tabs["w1"].loading,
            "other workspace tab must not be touched"
        );

        // Ticket responses route to the exact workspace tab as well.
        for ws in ["w1", "w2"] {
            if let Some(modal) = state.bot_tabs.get_mut(ws) {
                modal.loaded = true;
                modal.loading = false;
                modal.view = BotPane::TicketDetail;
                modal.tickets.detail_loading = true;
                modal.tickets.detail_ticket_id = Some("t1".to_owned());
            }
        }
        let ticket_params = json!({ "workspaceId": "w2", "ticketId": "t1" });
        let ticket_get = state.issue_rpc(
            LOCAL_HOST_ID,
            BOT_TICKET_GET_METHOD,
            ticket_params,
            RequestKind::Generic,
        );
        let ticket_get_id = ticket_get.rpc_request_id().expect("ticket id").to_owned();
        let _ = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_TICKET_GET_METHOD.to_owned(),
            request_id: ticket_get_id,
            result: json!({"ticket": {"id": "t1", "title": "T", "status": "open", "request": "x"}}),
        });
        assert!(!state.bot_tabs["w2"].tickets.detail_loading);
        assert!(state.bot_tabs["w2"].tickets.detail.is_some());
        assert!(state.bot_tabs["w1"].tickets.detail_loading);
        assert!(state.bot_tabs["w1"].tickets.detail.is_none());
    }

    #[test]
    fn local_disconnect_clears_bot_loading_and_directory_queues() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        if let Some(modal) = state.active_bot_mut() {
            modal.loading = true;
            modal.pending = true;
            modal.tickets.action_pending = true;
            modal.tickets.detail_loading = true;
        }
        let mut dir = BotDirectoryState {
            loading: true,
            ..Default::default()
        };
        dir.pending
            .push_back((LOCAL_HOST_ID.to_owned(), "w1".to_owned()));
        dir.inflight
            .insert(LOCAL_HOST_ID.to_owned(), "w1".to_owned());
        state.sidebar_panel = SidebarPanel::BotDirectory(dir);
        let _ = state.on_client_event(ClientEvent::Disconnected {
            host_id: LOCAL_HOST_ID.to_owned(),
            reason: "closed".to_owned(),
        });
        let modal = state.bot_tabs.get("w1").expect("bot tab");
        assert!(!modal.loading);
        assert!(!modal.pending);
        assert!(!modal.tickets.action_pending);
        assert!(!modal.tickets.detail_loading);
        let dir = state.bot_directory().expect("directory");
        assert!(dir.pending.is_empty());
        assert!(dir.inflight.is_empty());
        assert!(!dir.loading);
    }

    #[test]
    fn remote_bot_editor_fetches_providers_and_models_from_remote_host() {
        let mut state = bot_test_state();
        let host = "node-remote";
        state.hosts.push(HostInfo {
            id: host.to_owned(),
            label: "Remote".to_owned(),
            server_id: "srv-remote".to_owned(),
            version: None,
        });
        state.host_registry.set_capabilities(host, vec![
                BOT_UPDATE_METHOD.to_owned(),
                "provider.available.list.request".to_owned(),
                "provider.models.list.request".to_owned(),
            ]);
        state.workspaces.push(Workspace {
            id: "wr".to_owned(),
            name: "remote-ws".to_owned(),
            workspace_directory: "/tmp/remote".to_owned(),
            host_id: host.to_owned(),
            ..Default::default()
        });
        // A local cached model must not suppress the remote model fetch.
        state.provider_models_cache.insert(
            "codex".to_owned(),
            vec![ModelInfo {
                id: "local-model".to_owned(),
                label: "Local".to_owned(),
                thinking_options: vec![],
                default_thinking_option_id: None,
            }],
        );
        let mut bot = BotView::from_value(&bot_view_json("active")).expect("bot");
        bot.workspace_id = "wr".to_owned();
        bot.execution.provider = "codex".to_owned();
        bot.execution.model = Some("remote-model".to_owned());
        state.bot_tabs.insert(
            "wr".to_owned(),
            BotModal {
                host_id: host.to_owned(),
                workspace_id: "wr".to_owned(),
                workspace_title: "remote-ws".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Settings,
                bot: Some(bot),
                ..Default::default()
            },
        );
        state.selected_workspace = Some("wr".to_owned());
        state.selected_agent = Some(bot_tab_id("wr"));
        let actions = state.open_bot_model_editor();
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::Rpc(RpcRequest { host_id, method, .. })
                    if host_id == host && method == "provider.available.list.request"
            )),
            "expected remote provider fetch, got {actions:?}"
        );
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::Rpc(RpcRequest { host_id, method, params, .. })
                    if host_id == host
                        && method == "provider.models.list.request"
                        && params["provider"] == "codex"
            )),
            "expected remote model fetch, got {actions:?}"
        );
        let actions = state.on_rpc_result_for_host(
            "provider.available.list.request",
            json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true}
            ]}),
            host,
        );
        // The selected remote provider is already in flight from open; only the
        // other available provider needs an extra prefetch for cross-provider search.
        assert!(
            !actions.iter().any(|action| matches!(
                action,
                Action::Rpc(RpcRequest { host_id, method, params, .. })
                    if host_id == host
                        && method == "provider.models.list.request"
                        && params["provider"] == "codex"
            )),
            "in-flight selected provider must not be fetched twice: {actions:?}"
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { host_id, method, params, .. })
                if host_id == host
                    && method == "provider.models.list.request"
                    && params["provider"] == "opencode"
        )));
        state.on_rpc_result_for_host(
            "provider.models.list.request",
            json!({"provider": "codex", "models": [{"id": "remote-model", "label": "Remote"}]}),
            host,
        );
        state.on_rpc_result_for_host(
            "provider.models.list.request",
            json!({"provider": "opencode", "models": [{"id": "claude-x", "label": "Claude X"}]}),
            host,
        );
        let editor = state.bot_tabs["wr"].editor.as_ref().expect("editor");
        assert!(!editor.models_loading);
        assert_eq!(editor.models.len(), 1);
        assert_eq!(editor.models[0].id, "remote-model");
        let cache_key = state.bot_catalog_cache_key(host);
        let cached_models = state
            .bot_catalog_cache
            .models
            .get(&cache_key)
            .expect("remote model cache");
        assert_eq!(cached_models["opencode"][0].id, "claude-x");
    }

    #[test]
    fn quick_reply_attaches_pending_fork_context_once_accepted() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            status: "idle".to_owned(),
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        state.pending_fork_contexts.insert(
            "a1".to_owned(),
            crate::fork::PendingForkContext {
                attachment: json!({"type": "text", "contextKind": "chat_history", "text": "ctx"}),
                item_count: 1,
                source_agent_id: "src".to_owned(),
            },
        );
        let actions = state.quick_reply_current(true);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.message.send.request"
                    && params["attachments"].as_array().is_some_and(|attachments| attachments.len() == 1
                        && attachments[0]["contextKind"] == "chat_history")
        ));
        assert!(state.pending_fork_contexts.contains_key("a1"));
        let _ = state.on_rpc_result(
            "agent.message.send.request",
            json!({"agentId": "a1", "accepted": true, "error": null}),
        );
        assert!(!state.pending_fork_contexts.contains_key("a1"));
    }

    #[test]
    fn bot_settings_refresh_remove_memory_pending_and_send_failure_state() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        state.open_bot_settings();
        assert_eq!(state.active_bot().unwrap().view, BotPane::Settings);

        // Refreshing bot.get from Settings must update data without jumping to Chat.
        let _ = state.refresh_bot_modal();
        let _ = state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.view, BotPane::Settings);
        assert!(modal.bot.as_ref().is_some_and(|bot| bot.state.is_active()));

        // Opening the memory editor must not clear an in-flight pending flag.
        state.active_bot_mut().unwrap().pending = true;
        let _ = state.open_bot_memory_edit();
        assert!(state.active_bot().unwrap().pending);

        // Failed Bot message send restores the draft instead of losing it.
        state.active_bot_mut().unwrap().pending = false;
        state.open_bot_chat();
        {
            let modal = state.active_bot_mut().unwrap();
            modal.conversation = Some(crate::bot::BotConversation {
                id: "conv-1".to_owned(),
                channel_id: "chan-1".to_owned(),
                ..Default::default()
            });
        }
        state.composer.set_text("unsent bot text".to_owned());
        let actions = state.send_bot_message();
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == BOT_MESSAGE_SEND_METHOD
        )));
        assert!(state.composer.is_empty());
        let _ = state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_MESSAGE_SEND_METHOD.to_owned(),
            request_id: None,
            code: "internal".to_owned(),
            message: "boom".to_owned(),
        });
        assert!(!state.active_bot().unwrap().pending);
        assert_eq!(state.composer.text(), "unsent bot text");

        // Removing the Bot clears ticket state and message retry bookkeeping.
        state.open_bot_settings();
        {
            let modal = state.active_bot_mut().unwrap();
            modal.tickets.include_closed = true;
            modal.tickets.selected = 3;
            modal.tickets.detail_ticket_id = Some("t1".to_owned());
        }
        let actions = state.confirm_bot_remove();
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == BOT_REMOVE_METHOD
        )));
        let _ = state.on_rpc_result(BOT_REMOVE_METHOD, json!({"removed": true}));
        let modal = state.active_bot().unwrap();
        assert!(!modal.tickets.include_closed);
        assert_eq!(modal.tickets.selected, 0);
        assert!(modal.tickets.detail_ticket_id.is_none());
        assert!(modal.message_id.is_none());
    }


    #[test]
    fn bot_history_first_load_fetches_latest_page_and_poll_is_incremental() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions =
            state.on_rpc_result(BOT_CONVERSATION_OPEN_METHOD, bot_conversation_json(151));
        assert_eq!(
            history_request_after(&actions),
            Some(100),
            "nextSequence 151 must fetch newest page 101..150, not oldest: {actions:?}"
        );
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            bot_turns_json("conv-1", 101, 150),
        );
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.turns.len(), 50);
        assert_eq!(modal.turns.first().unwrap().sequence, 101);
        assert_eq!(modal.turns.last().unwrap().sequence, 150);
        assert!(modal.follow);
        assert!(modal.history_loaded);

        // Polling after the newest page only asks for new turns; repeated empty
        // responses leave the loaded page and follow state untouched.
        state.animation_tick = 25;
        let actions = state.poll_bot();
        assert_eq!(history_request_after(&actions), Some(150));
        state.on_rpc_result(BOT_HISTORY_GET_METHOD, json!({"turns": []}));
        state.animation_tick = 50;
        let actions = state.poll_bot();
        assert_eq!(history_request_after(&actions), Some(150));
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.turns.len(), 50);
        assert_eq!(modal.turns.first().unwrap().sequence, 101);
        assert!(modal.follow);

        // A genuinely new turn still arrives live and stays followed.
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            bot_turns_json("conv-1", 151, 151),
        );
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.turns.len(), 51);
        assert_eq!(modal.turns.last().unwrap().sequence, 151);
        assert!(modal.follow);
    }

    #[test]
    fn bot_history_paused_bot_first_load_fetches_latest_page_without_polling() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        let actions =
            state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("paused")}));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == BOT_CONVERSATION_LIST_METHOD
        )));
        let actions = state.on_rpc_result(
            BOT_CONVERSATION_LIST_METHOD,
            json!({"conversations": [{
                "id": "conv-1", "channelId": "chan-1", "peer": "owner",
                "generation": 0, "nextSequence": 101
            }]}),
        );
        assert_eq!(history_request_after(&actions), Some(50));
        state.on_rpc_result(BOT_HISTORY_GET_METHOD, bot_turns_json("conv-1", 51, 100));
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.turns.len(), 50);
        assert_eq!(modal.turns.first().unwrap().sequence, 51);
        assert_eq!(modal.turns.last().unwrap().sequence, 100);
        assert!(
            modal
                .bot
                .as_ref()
                .is_some_and(|bot| bot.state.is_paused())
        );

        state.animation_tick = 100;
        let actions = state.poll_bot();
        assert!(history_request_after(&actions).is_none());
    }

    #[test]
    fn bot_history_empty_turns_poll_uses_latest_cursor_not_oldest() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions =
            state.on_rpc_result(BOT_CONVERSATION_OPEN_METHOD, bot_conversation_json(101));
        assert_eq!(history_request_after(&actions), Some(50));
        // Before the initial history response lands there are no turns yet; poll
        // must use the latest-page cursor instead of 0 (the oldest page).
        state.animation_tick = 25;
        let actions = state.poll_bot();
        assert_eq!(history_request_after(&actions), Some(50));

        // An actually empty conversation starts at nextSequence 1 and polls from 0.
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions =
            state.on_rpc_result(BOT_CONVERSATION_OPEN_METHOD, bot_conversation_json(1));
        assert_eq!(history_request_after(&actions), Some(0));
        state.on_rpc_result(BOT_HISTORY_GET_METHOD, json!({"turns": []}));
        state.animation_tick = 25;
        let actions = state.poll_bot();
        assert_eq!(history_request_after(&actions), Some(0));
        assert!(state.active_bot().unwrap().turns.is_empty());
    }

    #[test]
    fn bot_history_switch_and_reopen_do_not_backfill_old_pages() {
        let mut state = bot_test_state();
        state.workspaces.push(Workspace {
            id: "w2".to_owned(),
            workspace_directory: "/tmp/w2".to_owned(),
            ..Default::default()
        });
        state.open_bot_tab();
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        state.on_rpc_result(BOT_CONVERSATION_OPEN_METHOD, bot_conversation_json(151));
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            bot_turns_json("conv-1", 101, 150),
        );
        {
            let modal = state.bot_tabs.get_mut("w1").unwrap();
            modal.scroll = 0;
            modal.follow = false;
        }

        // Switching away and back reuses the tab without refetching history or
        // resetting the user's scroll position.
        state.select_workspace("w2".to_owned());
        state.select_workspace("w1".to_owned());
        let actions = state.select_bot_tab();
        assert!(!actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == BOT_HISTORY_GET_METHOD
        )));
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.turns.len(), 50);
        assert_eq!(modal.turns.first().unwrap().sequence, 101);
        assert_eq!(modal.scroll, 0);
        assert!(!modal.follow);

        // Closing and reopening the Bot tab starts a fresh view at the latest
        // page, never at the oldest page.
        state.close_bot_tab();
        let actions = state.open_bot_tab();
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == BOT_GET_METHOD
        )));
        state.on_rpc_result(BOT_GET_METHOD, json!({"bot": bot_view_json("active")}));
        let actions =
            state.on_rpc_result(BOT_CONVERSATION_OPEN_METHOD, bot_conversation_json(151));
        assert_eq!(history_request_after(&actions), Some(100));
    }


    #[test]
    fn bot_thinking_picker_opens_from_cache_and_updates_execution_across_hosts() {
        use crate::client::protocol::{ModelInfo, SelectOption};

        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        let actions = state.open_mode_picker();
        assert!(actions.is_empty());
        assert_eq!(
            state.status_message,
            "Bot 权限由 Bot 设置管理，不支持切换 provider Mode"
        );

        // Cached host catalog builds the picker immediately (default + options).
        let key = state.bot_catalog_cache_key(LOCAL_HOST_ID);
        state.bot_catalog_cache.models.insert(
            key,
            HashMap::from([(
                "codex".to_owned(),
                vec![ModelInfo {
                    id: "gpt-5".to_owned(),
                    label: "GPT-5".to_owned(),
                    thinking_options: vec![
                        SelectOption {
                            id: "low".to_owned(),
                            label: "Low".to_owned(),
                        },
                        SelectOption {
                            id: "high".to_owned(),
                            label: "High".to_owned(),
                        },
                    ],
                    default_thinking_option_id: None,
                }],
            )]),
        );
        let actions = state.open_thinking_picker();
        assert!(actions.is_empty());
        match &mut state.modal {
            Some(Modal::Picker(picker)) => {
                assert_eq!(picker.kind, PickerKind::Thinking);
                assert_eq!(picker.agent_id, bot_tab_id("w1"));
                assert_eq!(picker.provider, "codex");
                assert_eq!(picker.current_id.as_deref(), Some("high"));
                let ids: Vec<&str> = picker.options.iter().map(|o| o.id.as_str()).collect();
                assert_eq!(ids, ["__default__", "low", "high"]);
                let low = picker
                    .options
                    .iter()
                    .position(|o| o.id == "low")
                    .unwrap();
                picker.selected_idx = low;
            }
            other => panic!("expected picker, got {other:?}"),
        }
        let actions = state.confirm_picker_selection();
        assert!(state.modal.is_none());
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { host_id, method, params, .. })]
                if host_id == LOCAL_HOST_ID
                    && method == BOT_UPDATE_METHOD
                    && params["workspaceId"] == "w1"
                    && params["execution"]["provider"] == "codex"
                    && params["execution"]["model"] == "gpt-5"
                    && params["execution"]["modeId"] == "auto"
                    && params["execution"]["thinking"] == "low"
        ), "{actions:?}");
        assert_eq!(
            state.active_bot().unwrap().bot.as_ref().unwrap().execution.thinking.as_deref(),
            Some("low")
        );
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("low")
        );

        // __default__ maps back to None.
        let _ = state.open_thinking_picker();
        if let Some(Modal::Picker(picker)) = &mut state.modal {
            picker.selected_idx = picker
                .options
                .iter()
                .position(|o| o.id == "__default__")
                .unwrap();
        }
        let actions = state.confirm_picker_selection();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_UPDATE_METHOD && params["execution"]["thinking"].is_null()
        ), "{actions:?}");
        assert!(state.active_bot().unwrap().bot.as_ref().unwrap().execution.thinking.is_none());

        // Remote host: models request and bot.update are routed to the Bot host,
        // and the returned models fill the still-open Bot Thinking picker.
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        {
            let modal = state.active_bot_mut().unwrap();
            modal.host_id = "node-1".to_owned();
            let bot = modal.bot.as_mut().unwrap();
            bot.execution.mode_id = Some("plan".to_owned());
            bot.execution.thinking = None;
        }
        let actions = state.open_thinking_picker();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { host_id, method, params, .. })]
                if host_id == "node-1"
                    && method == "provider.models.list.request"
                    && params["provider"] == "codex"
        ), "{actions:?}");
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.kind == PickerKind::Thinking && picker.loading
        ));
        let _ = state.on_rpc_result_for_host(
            "provider.models.list.request",
            json!({
                "provider": "codex",
                "models": [{"id": "gpt-5", "thinkingOptions": [{"id": "low", "label": "Low"}]}]
            }),
            "node-1",
        );
        match &mut state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(!picker.loading);
                let ids: Vec<&str> = picker.options.iter().map(|o| o.id.as_str()).collect();
                assert_eq!(ids, ["__default__", "low"]);
                picker.selected_idx = picker
                    .options
                    .iter()
                    .position(|o| o.id == "low")
                    .unwrap();
            }
            other => panic!("expected picker, got {other:?}"),
        }
        let actions = state.confirm_picker_selection();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { host_id, method, params, .. })]
                if host_id == "node-1"
                    && method == BOT_UPDATE_METHOD
                    && params["workspaceId"] == "w1"
                    && params["execution"]["modeId"] == "plan"
                    && params["execution"]["thinking"] == "low"
        ), "{actions:?}");
    }

    #[test]
    fn bot_session_snapshot_syncs_usage_suggestion_and_permissions_without_public_agent() {
        let mut state = bot_test_state();
        let mut caps = state.host_registry.capabilities(LOCAL_HOST_ID).to_vec();
        caps.push("agent.get.request".to_owned());
        state.host_registry.set_capabilities(LOCAL_HOST_ID, caps);
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 0,
                "nextSequence": 2, "sessionAgentId": "bot-session"
            }}),
        );
        let actions = state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [{
                "id": "turn-1", "conversationId": "conv-1", "sequence": 1,
                "generation": 0, "status": "completed",
                "createdAt": "2026-12-22T10:00:00Z"
            }]}),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { host_id, method, params, .. })
                if host_id == LOCAL_HOST_ID
                    && method == "agent.get.request"
                    && params["agentId"] == "bot-session"
        )), "{actions:?}");

        let _ = state.on_rpc_result(
            "agent.get.request",
            json!({"agent": {
                "id": "bot-session",
                "provider": "codex",
                "status": "needs_input",
                "lastUsage": {
                    "contextWindowMaxTokens": 1000,
                    "contextWindowUsedTokens": 420,
                    "totalCostUsd": 0.12
                },
                "runtimeInfo": {"extra": {"promptSuggestion": "Run cargo test"}},
                "pendingPermissions": [{
                    "id": "p1", "provider": "codex", "name": "bash",
                    "kind": "tool", "title": "Run"
                }]
            }}),
        );
        // Hidden session never enters the public agents list.
        assert!(state.agents.iter().all(|agent| agent.id != "bot-session"));
        let modal = state.bot_tabs.get("w1").unwrap();
        assert_eq!(
            modal.session_usage.as_ref().unwrap().context_window_used_tokens,
            Some(420)
        );
        assert_eq!(
            modal.session_prompt_suggestion.as_deref(),
            Some("Run cargo test")
        );
        assert_eq!(modal.session_pending_permissions.len(), 1);
        let snapshot = state.agent_by_id(&bot_tab_id("w1")).cloned().unwrap();
        assert_eq!(snapshot.last_usage.as_ref().unwrap().total_cost_usd, Some(0.12));
        assert_eq!(snapshot.prompt_suggestion.as_deref(), Some("Run cargo test"));
        assert_eq!(snapshot.pending_permissions.len(), 1);
        assert_eq!(
            snapshot.pending_permissions[0].owner_agent_id.as_deref(),
            Some("bot-session")
        );
        assert_eq!(state.total_pending_permissions(), 1);
        assert_eq!(state.pending_agent_ids(), vec![bot_tab_id("w1")]);

        // Snapshot RPC errors stay silent and do not overwrite the status line.
        let before = state.status_message.clone();
        let action = state
            .bot_session_snapshot_action("w1")
            .expect("snapshot action");
        let request_id = action.rpc_request_id().unwrap().to_owned();
        let _ = state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.get.request".to_owned(),
            request_id: Some(request_id),
            code: "offline".to_owned(),
            message: "temporary failure".to_owned(),
        });
        assert_eq!(state.status_message, before);

        // Resetting the conversation clears the cached snapshot fields.
        let _ = state.on_rpc_result(
            BOT_CONVERSATION_RESET_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 1,
                "nextSequence": 0, "sessionAgentId": "bot-session-2"
            }}),
        );
        let modal = state.bot_tabs.get("w1").unwrap();
        assert!(modal.session_usage.is_none());
        assert!(modal.session_prompt_suggestion.is_none());
        assert!(modal.session_pending_permissions.is_empty());

        // Local disconnect clears the cached snapshot fields too.
        let _ = state.on_client_event(ClientEvent::Disconnected {
            host_id: LOCAL_HOST_ID.to_owned(),
            reason: "test".to_owned(),
        });
        let modal = state.bot_tabs.get("w1").unwrap();
        assert!(modal.session_usage.is_none());
        assert!(modal.session_prompt_suggestion.is_none());
        assert!(modal.session_pending_permissions.is_empty());
    }

    #[test]
    fn bot_chat_page_and_scroll_follow_use_rendered_viewport_height() {
        let mut state = bot_test_state();
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        {
            let modal = state.active_bot_mut().unwrap();
            modal.view = BotPane::Chat;
            modal.viewport_height = 6;
            modal.total_lines = 20;
            modal.scroll = 0;
            modal.follow = false;
        }
        state.page_down_current();
        assert_eq!(state.active_bot().unwrap().scroll, 5);
        assert!(!state.active_bot().unwrap().follow);
        state.page_down_current();
        assert_eq!(state.active_bot().unwrap().scroll, 10);
        state.bot_scroll(2);
        assert_eq!(state.active_bot().unwrap().scroll, 12);
        state.bot_scroll(10);
        assert_eq!(state.active_bot().unwrap().scroll, 14);
        assert!(
            state.active_bot().unwrap().follow,
            "scrolling to the bottom restores follow"
        );
        state.page_up_current();
        assert_eq!(state.active_bot().unwrap().scroll, 9);
        assert!(!state.active_bot().unwrap().follow);

        // Bot non-Chat subviews keep the fixed 10-line page step.
        {
            let modal = state.active_bot_mut().unwrap();
            modal.view = BotPane::Settings;
            modal.viewport_height = 6;
            modal.total_lines = 20;
            modal.scroll = 0;
            modal.follow = false;
        }
        state.page_down_current();
        assert_eq!(state.active_bot().unwrap().scroll, 10);
    }

    #[test]
    fn bot_permission_resolve_clears_bot_pending_permissions_and_closes_modals() {
        use crate::client::protocol::PendingPermission;

        let mut state = bot_test_state();
        let mut caps = state.host_registry.capabilities(LOCAL_HOST_ID).to_vec();
        caps.push("agent.get.request".to_owned());
        state.host_registry.set_capabilities(LOCAL_HOST_ID, caps);
        state.open_bot_tab();
        state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"bot": bot_view_json("active"), "workspaceId": "w1"}),
        );
        state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 0,
                "nextSequence": 2, "sessionAgentId": "bot-session"
            }}),
        );
        state.on_rpc_result(
            BOT_HISTORY_GET_METHOD,
            json!({"turns": [{
                "id": "turn-1", "conversationId": "conv-1", "sequence": 1,
                "generation": 0, "status": "needs_approval",
                "pendingPermissions": [{
                    "id": "p-tool", "provider": "codex", "name": "bash",
                    "kind": "tool", "title": "Run command"
                }]
            }]}),
        );
        {
            let modal = state.active_bot_mut().unwrap();
            modal.session_pending_permissions.push(
                PendingPermission::from_value(&json!({
                    "id": "p-question",
                    "provider": "codex",
                    "name": "AskUserQuestion",
                    "kind": "question",
                    "title": "Question",
                    "input": {"questions": [{
                        "header": "H1",
                        "question": "Continue?",
                        "options": [{"label": "Yes"}]
                    }]}
                }))
                .expect("question permission"),
            );
        }
        state.sync_synthetic_agents();
        assert_eq!(state.total_pending_permissions(), 2);
        assert_eq!(state.pending_agent_ids(), vec![bot_tab_id("w1")]);
        state.open_permission_detail_modal();
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(modal))
                if modal.target_agent_id == "bot-session"
                    && modal.permission.id == "p-tool"
        ));

        // Resolve the tool permission: Bot turn/session snapshots clear
        // immediately and the open PermissionDetail modal closes right away.
        let _ = state.on_rpc_result(
            "agent.permission.resolve.request",
            json!({"agentId": "bot-session", "requestId": "p-tool"}),
        );
        let modal = state.active_bot().unwrap();
        assert!(modal.turns[0].pending_permissions.is_empty());
        assert_eq!(modal.session_pending_permissions.len(), 1);
        assert_eq!(modal.session_pending_permissions[0].id, "p-question");
        assert_eq!(state.total_pending_permissions(), 1);
        assert!(state.modal.is_none(), "PermissionDetail should close immediately");

        // The remaining question permission opens Modal::Question and also
        // closes immediately once its resolve response arrives.
        state.open_permission_detail_modal();
        assert!(matches!(
            &state.modal,
            Some(Modal::Question(modal))
                if modal.target_agent_id == "bot-session"
                    && modal.request_id == "p-question"
        ));
        let _ = state.on_rpc_result(
            "agent.permission.resolve.request",
            json!({"agentId": "bot-session", "requestId": "p-question"}),
        );
        let modal = state.active_bot().unwrap();
        assert!(modal.session_pending_permissions.is_empty());
        assert!(state.total_pending_permissions() == 0);
        assert!(state.pending_agent_ids().is_empty());
        assert!(state.modal.is_none(), "Question modal should close immediately");
        assert!(state.pending_permission_offsets.is_empty());
    }

    #[test]
    fn new_agent_async_completion_does_not_steal_tab_after_user_activity() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        }];
        let agent = |id: &str, title: &str| AgentSnapshot {
            id: id.to_owned(),
            provider: "codex".to_owned(),
            model: Some("gpt-5".to_owned()),
            cwd: "/tmp/w".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            title: Some(title.to_owned()),
            ..Default::default()
        };
        state.agents = vec![agent("a1", "one"), agent("a2", "two")];
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("a1".to_owned());
        state.focus = Focus::Timeline;
        let created = |id: &str| {
            json!({
                "agentId": id,
                "agent": {
                    "id": id, "provider": "codex", "cwd": "/tmp/w",
                    "workspaceId": "w1", "status": "idle", "title": id
                },
                "error": null
            })
        };
        let deliver = |state: &mut AppState, action: &Action, id: &str| {
            let request_id = action.rpc_request_id().expect("create request id").to_owned();
            state.on_client_event(ClientEvent::RpcResult {
                host_id: LOCAL_HOST_ID.to_owned(),
                method: "agent.create.request".to_owned(),
                request_id,
                result: created(id),
            })
        };

        // 1. No user action since submit: keep the existing behavior of
        // focusing the newly created tab.
        state.open_new_agent_modal();
        let submit = state.submit_new_agent_modal();
        let actions = deliver(&mut state, &submit[0], "a3");
        assert_eq!(state.selected_agent.as_deref(), Some("a3"));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.timeline.get.request" && params["agentId"] == "a3"
        )));

        // 2. User switched to another tab before the response: keep that tab.
        state.select_agent("a1".to_owned());
        state.focus = Focus::Timeline;
        state.mode = InputMode::Normal;
        state.open_new_agent_modal();
        let submit = state.submit_new_agent_modal();
        state.select_agent("a2".to_owned());
        state.focus = Focus::Sidebar;
        let actions = deliver(&mut state, &submit[0], "a4");
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        assert_eq!(state.selected_workspace.as_deref(), Some("w1"));
        assert_eq!(state.focus, Focus::Sidebar);
        assert!(state.agent_by_id("a4").is_some());
        assert!(!actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.timeline.get.request" && params["agentId"] == "a4"
        )));

        // 3a. User stayed on the placeholder tab and started typing: binding
        // keeps Insert mode and focus in place.
        state.select_agent("a1".to_owned());
        state.focus = Focus::Timeline;
        state.mode = InputMode::Normal;
        state.open_new_agent_modal();
        let submit = state.submit_new_agent_modal();
        assert!(state.selected_agent.as_deref().is_some_and(is_pending_agent_tab_id));
        crate::ui::input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('i'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        assert_eq!(state.mode, InputMode::Insert);
        deliver(&mut state, &submit[0], "a5");
        assert_eq!(state.selected_agent.as_deref(), Some("a5"));
        assert_eq!(state.mode, InputMode::Insert);
        assert_eq!(state.focus, Focus::Timeline);

        // 3b. User switched back to "a1" and started typing: completion
        // updates "a5b" in place without stealing focus from "a1".
        state.mode = InputMode::Normal;
        state.select_agent("a1".to_owned());
        state.focus = Focus::Timeline;
        state.open_new_agent_modal();
        let submit = state.submit_new_agent_modal();
        state.select_agent("a1".to_owned());
        crate::ui::input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('i'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        assert_eq!(state.mode, InputMode::Insert);
        deliver(&mut state, &submit[0], "a5b");
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        assert_eq!(state.mode, InputMode::Insert);
        assert_eq!(state.focus, Focus::Timeline);

        // 4. Context-less legacy test path still uses the submit origin.
        state.mode = InputMode::Normal;
        state.focus = Focus::Timeline;
        state.select_agent("a1".to_owned());
        state.open_new_agent_modal();
        let _ = state.submit_new_agent_modal();
        state.select_agent("a2".to_owned());
        state.on_rpc_result("agent.create.request", created("a6"));
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
    }

    #[test]
    fn agent_list_refresh_preserves_active_file_and_bot_tabs() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                crate::file_tab::FS_EXPLORER_METHOD.to_owned(),
                crate::file_tab::FS_FILE_SUBSCRIBE_METHOD.to_owned(),
            ],
        );
        state.workspaces = vec![Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w".to_owned(),
            ..Default::default()
        }];
        state.agents = vec![AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some("a1".to_owned());
        state.focus = Focus::Timeline;

        let _ = state.open_file_tab(
            "w1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/tmp/w".to_owned(),
            "README.md".to_owned(),
        );
        let file_tab = file_tab_id("w1", "README.md");
        assert_eq!(state.selected_agent.as_deref(), Some(file_tab.as_str()));
        state.focus = Focus::Sidebar;
        state.mode = InputMode::Normal;
        let _ = state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [
                    {"agent": {"id": "a1", "provider": "codex", "workspaceId": "w1", "status": "idle"}},
                    {"agent": {"id": "a2", "provider": "codex", "workspaceId": "w1", "status": "idle"}}
                ]
            }),
        );
        assert_eq!(state.selected_agent.as_deref(), Some(file_tab.as_str()));
        assert_eq!(state.selected_workspace.as_deref(), Some("w1"));
        assert_eq!(state.focus, Focus::Sidebar);
        assert_eq!(state.mode, InputMode::Normal);

        let _ = state.open_bot_tab();
        let bot_tab = bot_tab_id("w1");
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        state.focus = Focus::Timeline;
        let _ = state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [
                    {"agent": {"id": "a1", "provider": "codex", "workspaceId": "w1", "status": "idle"}}
                ]
            }),
        );
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        assert_eq!(state.selected_workspace.as_deref(), Some("w1"));
        assert!(state.bot_tabs.contains_key("w1"));
    }

    #[test]
    fn removing_active_tab_selects_neighbor_and_removing_other_keeps_selection() {
        let make_state = || {
            let mut state = AppState::new("ws://test/v1/ws".to_owned());
            state.workspaces = vec![Workspace {
                id: "w1".to_owned(),
                workspace_directory: "/tmp/w".to_owned(),
                ..Default::default()
            }];
            let agent = |id: &str, updated_at: &str| AgentSnapshot {
                id: id.to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w1".to_owned()),
                status: "idle".to_owned(),
                updated_at: Some(updated_at.to_owned()),
                ..Default::default()
            };
            state.agents = vec![
                agent("a1", "2026-12-22T03:00:00Z"),
                agent("a2", "2026-12-22T02:00:00Z"),
                agent("a3", "2026-12-22T01:00:00Z"),
            ];
            state.selected_workspace = Some("w1".to_owned());
            state.select_agent("a2".to_owned());
            state
        };

        // RPC refresh where the active agent disappeared picks the right neighbor.
        let mut state = make_state();
        let _ = state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [
                    {"agent": {"id": "a1", "provider": "codex", "workspaceId": "w1", "status": "idle", "updatedAt": "2026-12-22T03:00:00Z"}},
                    {"agent": {"id": "a3", "provider": "codex", "workspaceId": "w1", "status": "idle", "updatedAt": "2026-12-22T01:00:00Z"}}
                ]
            }),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("a3"));

        // agent.update remove of the active agent also picks the neighbor.
        let mut state = make_state();
        let _ = state.on_event(
            "agent.update",
            &json!({"kind": "remove", "agentId": "a2"}),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("a3"));

        // A background removal of another tab must not change the active tab.
        let mut state = make_state();
        state.select_agent("a1".to_owned());
        state.focus = Focus::Timeline;
        let _ = state.on_event(
            "agent.update",
            &json!({"kind": "remove", "agentId": "a3"}),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        assert_eq!(state.focus, Focus::Timeline);
    }

    #[test]
    fn remote_disconnect_does_not_steal_local_active_tab() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces = vec![
            Workspace {
                id: "w1".to_owned(),
                workspace_directory: "/tmp/w1".to_owned(),
                ..Default::default()
            },
            Workspace {
                id: "w2".to_owned(),
                workspace_directory: "/tmp/w2".to_owned(),
                ..Default::default()
            },
            Workspace {
                id: "w-remote".to_owned(),
                host_id: "node-remote".to_owned(),
                workspace_directory: "/remote".to_owned(),
                ..Default::default()
            },
        ];
        state.agents = vec![
            AgentSnapshot {
                id: "a1".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w1".to_owned()),
                status: "idle".to_owned(),
                updated_at: Some("2026-12-22T03:00:00Z".to_owned()),
                ..Default::default()
            },
            AgentSnapshot {
                id: "a2".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w2".to_owned()),
                status: "idle".to_owned(),
                updated_at: Some("2026-12-22T01:00:00Z".to_owned()),
                ..Default::default()
            },
            AgentSnapshot {
                id: "a-remote".to_owned(),
                provider: "codex".to_owned(),
                workspace_id: Some("w-remote".to_owned()),
                host_id: "node-remote".to_owned(),
                status: "idle".to_owned(),
                ..Default::default()
            },
        ];
        state.hosts.push(HostInfo {
            id: "node-remote".to_owned(),
            label: "Remote".to_owned(),
            server_id: "srv-remote".to_owned(),
            version: None,
        });
        state.select_agent("a2".to_owned());
        state.focus = Focus::Timeline;
        state.mode = InputMode::Normal;
        assert_eq!(state.selected_workspace.as_deref(), Some("w2"));
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));

        let actions = state.on_client_event(ClientEvent::Disconnected {
            host_id: "node-remote".to_owned(),
            reason: "network gone".to_owned(),
        });
        assert_eq!(state.selected_workspace.as_deref(), Some("w2"));
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        assert_eq!(state.focus, Focus::Timeline);
        assert_eq!(state.mode, InputMode::Normal);
        assert!(!state.agents.iter().any(|agent| agent.id == "a-remote"));
        assert!(actions.is_empty());
    }

    #[test]
    fn bot_rpc_and_events_do_not_steal_current_agent_tab() {
        let mut state = bot_test_state();
        state.agents.push(AgentSnapshot {
            id: "root".to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some("w1".to_owned()),
            status: "idle".to_owned(),
            title: Some("root".to_owned()),
            ..Default::default()
        });
        let _ = state.open_bot_tab();
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab_id("w1").as_str()));
        let _ = state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"workspaceId": "w1", "bot": bot_view_json("active")}),
        );
        let _ = state.on_rpc_result(
            BOT_CONVERSATION_OPEN_METHOD,
            json!({"conversation": {
                "id": "conv-1", "channelId": "chan-1", "generation": 0,
                "nextSequence": 0, "sessionAgentId": "bot-session"
            }}),
        );

        // User switches back to a regular Agent tab while Bot work continues.
        state.select_agent("root".to_owned());
        state.focus = Focus::Timeline;
        state.mode = InputMode::Normal;
        let _ = state.poll_bot();
        let _ = state.on_rpc_result(
            BOT_GET_METHOD,
            json!({"workspaceId": "w1", "bot": bot_view_json("active")}),
        );
        let _ = state.on_rpc_result(BOT_HISTORY_GET_METHOD, json!({"turns": []}));
        let _ = state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": "bot-task", "provider": "codex", "workspaceId": "w1",
                    "status": "running", "title": "Bot task",
                    "labels": {"ait.bot.scope": "w1", "ait.bot.ticket": "t1"}
                }
            }),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("root"));
        assert_eq!(state.selected_workspace.as_deref(), Some("w1"));
        assert_eq!(state.focus, Focus::Timeline);
        assert_eq!(state.mode, InputMode::Normal);
        assert!(
            state
                .current_workspace_tabs()
                .iter()
                .all(|tab| tab.id != "bot-task")
        );
    }

    #[test]
    fn header_process_counts_summarize_live_and_working_agents_across_hosts() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.25".to_owned(),
        };
        assert_eq!(state.header_process_counts(), None);
        state.host_registry.mark_agents_loaded(LOCAL_HOST_ID);
        assert_eq!(state.header_process_counts(), Some((0, 0)));

        let snapshot = |id: &str, status: &str, host_id: &str| AgentSnapshot {
            id: id.to_owned(),
            provider: "codex".to_owned(),
            status: status.to_owned(),
            host_id: host_id.to_owned(),
            ..Default::default()
        };
        let mut idle_with_turn = snapshot("idle-turn", "idle", "node-remote");
        idle_with_turn.active_turn = Some(json!({"turnId": "t1"}));
        state.agents = vec![
            snapshot("local-running", "running", LOCAL_HOST_ID),
            snapshot("local-idle", "idle", LOCAL_HOST_ID),
            snapshot("local-closed", "closed", LOCAL_HOST_ID),
            snapshot("local-error", "error", LOCAL_HOST_ID),
            snapshot("remote-idle", "idle", "node-remote"),
            snapshot("remote-initializing", "initializing", "node-remote"),
            idle_with_turn,
            snapshot("remote-closed", "closed", "node-remote"),
        ];
        assert_eq!(state.live_agent_process_count(), 5);
        assert_eq!(state.working_agent_process_count(), 2);
        assert_eq!(state.header_process_counts(), Some((5, 2)));

        state.connection = ConnectionStatus::Connecting;
        assert_eq!(state.header_process_counts(), None);
        state.connection = ConnectionStatus::Disconnected {
            reason: "bye".to_owned(),
        };
        assert_eq!(state.header_process_counts(), None);
    }

    #[test]
    fn queued_messages_agent_snapshot_and_live_queue_updates() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": {
                        "id": "a1", "provider": "codex", "status": "running",
                        "title": "Queued Agent", "workspaceId": "w1",
                        "inputQueue": {
                            "nextTurn": [
                                {"messageId": "m1", "text": "first queued", "imageCount": 1, "attachmentCount": 2,
                                 "createdAt": "2026-12-23T10:00:00+08:00"},
                                {"messageId": "m2", "text": "second queued", "createdAt": null}
                            ],
                            "nextStep": [
                                {"messageId": "s1", "text": "steer queued"}
                            ]
                        }
                    }
                }]
            }),
        );
        state.selected_agent = Some("a1".to_owned());
        let target = QueuedMessagesTarget::Agent("a1".to_owned());
        let view = state.queued_messages_view(&target).expect("agent queue view");
        assert_eq!(view.target_kind, "Agent");
        assert_eq!(view.target_title, "Queued Agent");
        assert_eq!(view.target_id, "a1");
        assert_eq!(view.host_id, LOCAL_HOST_ID);
        assert!(view.snapshot_supported);
        assert_eq!(view.items.len(), 3);
        assert_eq!(view.items[0].kind, QueuedMessageKind::NextTurn);
        assert_eq!(view.items[0].message_id, "m1");
        assert_eq!(view.items[0].text, "first queued");
        assert_eq!(view.items[0].image_count, 1);
        assert_eq!(view.items[0].attachment_count, 2);
        assert_eq!(view.items[0].position_label, "下一轮 · 第 1/2 位");
        assert_eq!(view.items[1].kind, QueuedMessageKind::NextTurn);
        assert_eq!(view.items[1].position_label, "下一轮 · 第 2/2 位");
        assert_eq!(view.items[2].kind, QueuedMessageKind::NextStep);
        assert_eq!(view.items[2].text, "steer queued");
        assert_eq!(view.items[2].position_label, "当前回合下一步 · 第 1/1 位");

        // Live `queue_updated` replaces the daemon projection in place.
        state.on_event(
            "agent_stream",
            &json!({
                "agentId": "a1",
                "event": {
                    "type": "queue_updated",
                    "provider": "codex",
                    "queue": {
                        "nextTurn": [{"messageId": "m3", "text": "live applied"}],
                        "nextStep": []
                    }
                }
            }),
        );
        let view = state.queued_messages_view(&target).unwrap();
        assert_eq!(view.items.len(), 1);
        assert_eq!(view.items[0].message_id, "m3");
        assert_eq!(view.items[0].text, "live applied");
        assert_eq!(view.items[0].kind, QueuedMessageKind::NextTurn);

        // Empty daemon queue is a valid empty state (not hidden).
        state.on_event(
            "agent_stream",
            &json!({
                "agentId": "a1",
                "event": {"type": "queue_updated", "provider": "codex",
                          "queue": {"nextTurn": [], "nextStep": []}}
            }),
        );
        let view = state.queued_messages_view(&target).unwrap();
        assert!(view.snapshot_supported);
        assert!(view.items.is_empty());
    }

    #[test]
    fn local_queued_send_reconciles_with_daemon_queue_timeline_and_failures() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{"agent": {
                    "id": "a1", "provider": "codex", "status": "running",
                    "title": "Runner", "workspaceId": "w1"
                }}]
            }),
        );
        state.selected_agent = Some("a1".to_owned());
        state.selected_workspace = Some("w1".to_owned());
        let target = QueuedMessagesTarget::Agent("a1".to_owned());

        state.composer.set_text("queued locally");
        let actions = state.queue_current_composer();
        assert_eq!(actions.len(), 1);
        let request_id = actions[0].rpc_request_id().unwrap().to_owned();
        let message_id = actions[0].rpc_params().unwrap()["messageId"]
            .as_str()
            .unwrap()
            .to_owned();
        let view = state.queued_messages_view(&target).unwrap();
        assert!(!view.snapshot_supported);
        assert_eq!(view.items.len(), 1);
        assert_eq!(view.items[0].kind, QueuedMessageKind::LocalPending);
        assert_eq!(view.items[0].text, "queued locally");
        assert!(view.items[0].created_at.is_some());

        let _ = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.message.send.request".to_owned(),
            request_id,
            result: json!({"accepted": true, "messageId": message_id, "placement": "queued"}),
        });
        let view = state.queued_messages_view(&target).unwrap();
        assert_eq!(view.items.len(), 1);
        assert_eq!(view.items[0].kind, QueuedMessageKind::LocalQueued);

        // Daemon queue snapshot takes over and drops the local duplicate.
        state.on_event(
            "agent_stream",
            &json!({
                "agentId": "a1",
                "event": {"type": "queue_updated", "provider": "codex",
                          "queue": {"nextTurn": [{
                              "messageId": message_id, "text": "queued locally"
                          }], "nextStep": []}}
            }),
        );
        assert!(state.local_queued_sends.is_empty());
        let view = state.queued_messages_view(&target).unwrap();
        assert!(view.snapshot_supported);
        assert_eq!(view.items.len(), 1);
        assert_eq!(view.items[0].kind, QueuedMessageKind::NextTurn);
        assert_eq!(view.items[0].message_id, message_id);

        // Rejected queued send removes the optimistic entry immediately.
        state.composer.set_text("rejected queued");
        let actions = state.queue_current_composer();
        let rejected_request = actions[0].rpc_request_id().unwrap().to_owned();
        let _ = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.message.send.request".to_owned(),
            request_id: rejected_request,
            result: json!({"accepted": false, "error": "busy"}),
        });
        assert!(state.local_queued_sends.is_empty());

        // Timeline user_message carrying the client message id also retires it.
        state.agents[0].input_queue = None;
        state.composer.set_text("starts next turn");
        let actions = state.queue_current_composer();
        let request_id = actions[0].rpc_request_id().unwrap().to_owned();
        let message_id = actions[0].rpc_params().unwrap()["messageId"]
            .as_str()
            .unwrap()
            .to_owned();
        let _ = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.message.send.request".to_owned(),
            request_id,
            result: json!({"accepted": true, "placement": "queued"}),
        });
        assert_eq!(state.local_queued_sends.len(), 1);
        state.on_event(
            "agent_stream",
            &json!({
                "agentId": "a1",
                "seq": 9,
                "event": {
                    "type": "timeline",
                    "provider": "codex",
                    "item": {
                        "type": "user_message",
                        "text": "starts next turn",
                        "clientMessageId": message_id
                    }
                }
            }),
        );
        assert!(state.local_queued_sends.is_empty());

        // RPC failure also drops the optimistic queue entry.
        state.composer.set_text("will fail");
        let actions = state.queue_current_composer();
        let failed_request = actions[0].rpc_request_id().unwrap().to_owned();
        state.on_request_send_failed(&failed_request);
        assert!(state.local_queued_sends.is_empty());
    }

    #[test]
    fn queued_messages_modal_reconciles_on_remove_disconnect_and_no_agent() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{"agent": {
                    "id": "a1", "provider": "codex", "status": "running",
                    "title": "Runner", "workspaceId": "w1",
                    "inputQueue": {"nextTurn": [{"messageId": "m1", "text": "queued"}], "nextStep": []}
                }}]
            }),
        );
        state.selected_agent = Some("a1".to_owned());
        let _ = state.open_queued_messages_modal();
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(modal))
                if modal.target == QueuedMessagesTarget::Agent("a1".to_owned())
        ));

        // Removing the target closes the read-only modal.
        state.on_event(
            "agent.update",
            &json!({"kind": "remove", "agentId": "a1"}),
        );
        assert!(state.modal.is_none());

        // Disconnect clears local queue state / agent queue snapshot and closes modal.
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{"agent": {
                    "id": "a1", "provider": "codex", "status": "running",
                    "title": "Runner", "workspaceId": "w1",
                    "inputQueue": {"nextTurn": [{"messageId": "m1", "text": "queued"}], "nextStep": []}
                }}]
            }),
        );
        state.selected_agent = Some("a1".to_owned());
        let _ = state.open_queued_messages_modal();
        assert!(matches!(state.modal, Some(Modal::QueuedMessages(_))));
        let _ = state.on_client_event(ClientEvent::Disconnected {
            host_id: LOCAL_HOST_ID.to_owned(),
            reason: "bye".to_owned(),
        });
        assert!(state.modal.is_none());
        assert!(state.local_queued_sends.is_empty());
        assert!(state.agents.iter().all(|agent| agent.input_queue.is_none()));

        let mut empty = AppState::new("ws://test/v1/ws".to_owned());
        let _ = empty.open_queued_messages_modal();
        assert!(empty.modal.is_none());
        assert_eq!(empty.status_message, "No agent selected");
    }

    #[test]
    fn queued_messages_bot_view_tracks_turns_pending_and_removal() {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotTurn, BotView};

        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces.push(Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/repo".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.selected_agent = Some(bot_tab_id("w1"));
        state.bot_tabs.insert(
            "w1".to_owned(),
            BotModal {
                host_id: LOCAL_HOST_ID.to_owned(),
                workspace_id: "w1".to_owned(),
                workspace_title: "repo bot".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                bot: Some(BotView {
                    workspace_id: "w1".to_owned(),
                    execution: BotExecution {
                        provider: "codex".to_owned(),
                        model: Some("gpt-5".to_owned()),
                        ..Default::default()
                    },
                    builtin_channel_id: "chan-1".to_owned(),
                    state: BotStateKind::Active,
                    ..Default::default()
                }),
                conversation: Some(BotConversation {
                    id: "conv-1".to_owned(),
                    channel_id: "chan-1".to_owned(),
                    ..Default::default()
                }),
                turns: vec![
                    BotTurn {
                        id: "t1".to_owned(),
                        sequence: 1,
                        status: "queued".to_owned(),
                        message_id: "b-m1".to_owned(),
                        text: "first bot queued".to_owned(),
                        created_at: "2026-12-23T10:00:00+08:00".to_owned(),
                        ..Default::default()
                    },
                    BotTurn {
                        id: "t2".to_owned(),
                        sequence: 2,
                        status: "running".to_owned(),
                        text: "running turn".to_owned(),
                        ..Default::default()
                    },
                    BotTurn {
                        id: "t3".to_owned(),
                        sequence: 3,
                        status: "queued".to_owned(),
                        message_id: "b-m2".to_owned(),
                        text: "second bot queued".to_owned(),
                        ..Default::default()
                    },
                ],
                pending: true,
                message_id: Some("b-pending".to_owned()),
                pending_send_text: Some("pending bot".to_owned()),
                pending_send_at: Some("2026-12-23T10:05:00+08:00".to_owned()),
                pending_send_queued: true,
                ..Default::default()
            },
        );
        let _ = state.open_queued_messages_modal();
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(modal))
                if modal.target == QueuedMessagesTarget::Bot("w1".to_owned())
        ));
        let target = QueuedMessagesTarget::Bot("w1".to_owned());
        let view = state.queued_messages_view(&target).unwrap();
        assert_eq!(view.target_kind, "Bot");
        assert_eq!(view.target_title, "repo bot");
        assert_eq!(view.target_id, "w1");
        assert_eq!(view.items.len(), 3);
        assert_eq!(view.items[0].kind, QueuedMessageKind::BotQueued);
        assert_eq!(view.items[0].text, "first bot queued");
        assert_eq!(view.items[1].text, "second bot queued");
        assert_eq!(view.items[2].kind, QueuedMessageKind::BotPending);
        assert_eq!(view.items[2].text, "pending bot");
        assert_eq!(view.items[2].position_label, "Bot 提交中 · 第 3/3 位");

        // Dequeued/running turns leave the queue and pending clears after response.
        {
            let modal = state.bot_tabs.get_mut("w1").unwrap();
            modal.pending = false;
            modal.pending_send_text = None;
            modal.turns[0].status = "completed".to_owned();
        }
        let view = state.queued_messages_view(&target).unwrap();
        assert_eq!(view.items.len(), 1);
        assert_eq!(view.items[0].text, "second bot queued");
        assert_eq!(view.items[0].position_label, "Bot 排队中 · 第 1/1 位");

        {
            let modal = state.bot_tabs.get_mut("w1").unwrap();
            modal.turns[2].status = "running".to_owned();
        }
        assert!(state.queued_messages_view(&target).unwrap().items.is_empty());

        // Removing the Bot closes an open queued-messages modal.
        state.bot_tabs.get_mut("w1").unwrap().bot = None;
        state.reconcile_queued_messages_modal();
        assert!(state.modal.is_none());
    }

    fn thinking_test_state(provider: &str, model: &str, thinking: &str) -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces.push(Workspace {
            id: "w1".to_owned(),
            name: "w1".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": thinking_test_agent_json(provider, model, thinking, thinking, thinking)
                }]
            }),
        );
        let options = vec![
            crate::client::protocol::SelectOption {
                id: "low".to_owned(),
                label: "Low".to_owned(),
            },
            crate::client::protocol::SelectOption {
                id: "medium".to_owned(),
                label: "Medium".to_owned(),
            },
            crate::client::protocol::SelectOption {
                id: "high".to_owned(),
                label: "High".to_owned(),
            },
        ];
        state.provider_models_cache.insert(
            provider.to_owned(),
            vec![crate::client::protocol::ModelInfo {
                id: model.to_owned(),
                label: model.to_owned(),
                thinking_options: options,
                default_thinking_option_id: None,
            }],
        );
        state
    }

    fn thinking_test_agent_json(
        provider: &str,
        model: &str,
        configured: &str,
        effective: &str,
        runtime: &str,
    ) -> Value {
        json!({
            "id": "a1",
            "provider": provider,
            "model": model,
            "cwd": "/tmp/w1",
            "workspaceId": "w1",
            "status": "idle",
            "title": "thinking test",
            "thinkingOptionId": configured,
            "effectiveThinkingOptionId": effective,
            "runtimeInfo": {"provider": provider, "thinkingOptionId": runtime},
            "pendingPermissions": []
        })
    }

    fn select_thinking(state: &mut AppState, target: &str) -> (String, String) {
        let actions = state.open_thinking_picker();
        assert!(actions.is_empty(), "{actions:?}");
        let picker = match &mut state.modal {
            Some(Modal::Picker(picker)) => picker,
            other => panic!("expected thinking picker, got {other:?}"),
        };
        picker.selected_idx = picker
            .options
            .iter()
            .position(|option| option.id == target)
            .expect("thinking option");
        let actions = state.confirm_picker_selection();
        assert!(state.modal.is_none());
        match actions.as_slice() {
            [Action::Rpc(request)] => {
                assert_eq!(request.method, "agent.thinking.set.request");
                assert_eq!(request.params["agentId"], "a1");
                assert_eq!(request.params["thinkingOptionId"], target);
                (request.host_id.clone(), request.request_id.clone())
            }
            other => panic!("expected thinking set rpc, got {other:?}"),
        }
    }

    #[test]
    fn agent_snapshot_prefers_configured_thinking_with_effective_and_runtime_fallbacks() {
        let thinking = |value: Value| {
            AgentSnapshot::from_value(&value)
                .expect("agent snapshot")
                .thinking
        };

        // New daemon: configured next-turn selection wins over a stale runtime value.
        assert_eq!(
            thinking(json!({
                "id": "a1", "provider": "antigravity",
                "thinkingOptionId": "high", "effectiveThinkingOptionId": "low",
                "runtimeInfo": {"thinkingOptionId": "low"}
            })),
            Some("high".to_owned())
        );
        // Provider-default config (configured is null) still shows the effective value.
        assert_eq!(
            thinking(json!({
                "id": "a1", "provider": "antigravity",
                "thinkingOptionId": null, "effectiveThinkingOptionId": "medium"
            })),
            Some("medium".to_owned())
        );
        // Older daemons that omit the configured field fall back to effective/runtimeInfo.
        assert_eq!(
            thinking(json!({
                "id": "a1", "provider": "codex", "effectiveThinkingOptionId": "low"
            })),
            Some("low".to_owned())
        );
        assert_eq!(
            thinking(json!({
                "id": "a1", "provider": "codex",
                "runtimeInfo": {"thinkingOptionId": "high"}
            })),
            Some("high".to_owned())
        );
        // Blank configured values fall through instead of hiding a valid value.
        assert_eq!(
            thinking(json!({
                "id": "a1", "provider": "codex",
                "thinkingOptionId": "  ", "effectiveThinkingOptionId": "high"
            })),
            Some("high".to_owned())
        );
    }

    #[test]
    fn thinking_switch_stays_selected_across_stale_updates_and_confirmation() {
        let mut state = thinking_test_state("antigravity", "gemini-4-neon", "low");
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("low")
        );

        let (host_id, request_id) = select_thinking(&mut state, "high");
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("high")
        );

        // A stale directory snapshot emitted before the daemon persisted the change
        // must not revert the optimistic choice.
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": thinking_test_agent_json(
                    "antigravity", "gemini-4-neon", "low", "low", "low"
                )
            }),
        );
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("high")
        );

        // Full list refresh during the pending request keeps the overlay too.
        state.on_rpc_result(
            "agent.list.request",
            json!({
                "entries": [{
                    "agent": thinking_test_agent_json(
                        "antigravity", "gemini-4-neon", "low", "low", "low"
                    )
                }]
            }),
        );
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("high")
        );

        // Once persisted, the daemon sends the new configured value while the
        // Antigravity runtime report (ACP thought_level) is still the old one.
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": thinking_test_agent_json(
                    "antigravity", "gemini-4-neon", "high", "low", "low"
                )
            }),
        );
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("high")
        );

        let actions = state.on_client_event(ClientEvent::RpcResult {
            host_id,
            method: "agent.thinking.set.request".to_owned(),
            request_id,
            result: json!({
                "agentId": "a1", "accepted": true, "appliesTo": "next_turn", "error": null
            }),
        });
        assert!(actions.is_empty());
        assert_eq!(state.status_message, "Thinking updated");
        assert!(state.pending_thinking.is_empty());
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("high")
        );

        // Later snapshots with the configured value and the old effective runtime value
        // keep showing the configured selection.
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": thinking_test_agent_json(
                    "antigravity", "gemini-4-neon", "high", "low", "low"
                )
            }),
        );
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("high")
        );

        // Other providers use the same configured-first rule.
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": thinking_test_agent_json(
                    "codex", "gpt-5", "medium", "low", "low"
                )
            }),
        );
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("medium")
        );
    }

    #[test]
    fn thinking_switch_rejection_and_rpc_failure_roll_back_to_previous_selection() {
        let mut state = thinking_test_state("antigravity", "gemini-4-neon", "low");

        // Daemon answers accepted:false (for example an unsupported option).
        let (host_id, request_id) = select_thinking(&mut state, "high");
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("high")
        );
        state.on_client_event(ClientEvent::RpcResult {
            host_id,
            method: "agent.thinking.set.request".to_owned(),
            request_id,
            result: json!({
                "agentId": "a1", "accepted": false, "error": "Invalid thinking option"
            }),
        });
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("low")
        );
        assert_eq!(state.status_message, "Invalid thinking option");
        assert!(state.pending_thinking.is_empty());

        // Transport/RPC error rolls back and surfaces the error.
        let (_, request_id) = select_thinking(&mut state, "medium");
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("medium")
        );
        state.on_client_event(ClientEvent::RpcError {
            host_id: "local".to_owned(),
            method: "agent.thinking.set.request".to_owned(),
            request_id: Some(request_id),
            code: "invalid_message".to_owned(),
            message: "rejected".to_owned(),
        });
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("low")
        );
        assert!(
            state
                .status_message
                .contains("agent.thinking.set.request failed"),
            "{}",
            state.status_message
        );
        assert!(state.pending_thinking.is_empty());

        // A rejected update does not leave a pending overlay behind.
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": thinking_test_agent_json(
                    "antigravity", "gemini-4-neon", "low", "low", "low"
                )
            }),
        );
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("low")
        );
    }

    fn model_switch_test_state(caps: &[&str]) -> AppState {
        use crate::client::protocol::{ModelInfo, SelectOption};

        let mut state = thinking_test_state("antigravity", "gemini-4-neon", "xhigh");
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            caps.iter().map(|s| (*s).to_owned()).collect(),
        );
        let opt = |id: &str| SelectOption {
            id: id.to_owned(),
            label: id.to_owned(),
        };
        state.provider_models_cache.insert(
            "antigravity".to_owned(),
            vec![
                ModelInfo {
                    id: "gemini-4-neon".to_owned(),
                    label: "Gemini 4 Neon".to_owned(),
                    thinking_options: vec![opt("low"), opt("medium"), opt("high"), opt("xhigh")],
                    default_thinking_option_id: Some("medium".to_owned()),
                },
                ModelInfo {
                    id: "claude-opus-5-5".to_owned(),
                    label: "Claude Opus 5.5".to_owned(),
                    thinking_options: vec![opt("low"), opt("medium"), opt("high")],
                    default_thinking_option_id: Some("low".to_owned()),
                },
                ModelInfo {
                    id: "orchestrator".to_owned(),
                    label: "Orchestrator".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                },
                ModelInfo {
                    id: "bad-default".to_owned(),
                    label: "Bad Default".to_owned(),
                    thinking_options: vec![opt("low"), opt("high")],
                    default_thinking_option_id: Some("invalid".to_owned()),
                },
                ModelInfo {
                    id: "compat-model".to_owned(),
                    label: "Compat".to_owned(),
                    thinking_options: vec![opt("low"), opt("xhigh")],
                    default_thinking_option_id: Some("low".to_owned()),
                },
            ],
        );
        state
    }

    fn select_model(state: &mut AppState, target: &str) -> RpcRequest {
        let _ = state.open_model_picker();
        let picker = match &mut state.modal {
            Some(Modal::Picker(picker)) => picker,
            other => panic!("expected model picker, got {other:?}"),
        };
        picker.selected_idx = picker
            .options
            .iter()
            .position(|option| option.id == target)
            .expect("target model option");
        let actions = state.confirm_picker_selection();
        assert!(state.modal.is_none());
        match actions.into_iter().next() {
            Some(Action::Rpc(request)) => request,
            other => panic!("expected rpc action, got {other:?}"),
        }
    }

    #[test]
    fn model_switch_applies_default_or_null_thinking_when_incompatible_and_keeps_model_set_when_compatible()
    {
        use crate::client::protocol::AGENT_CONFIG_APPLY_METHOD;

        // Incompatible target with valid defaultThinkingOptionId -> resets to default ("low").
        let mut state = model_switch_test_state(&[AGENT_CONFIG_APPLY_METHOD]);
        let req = select_model(&mut state, "claude-opus-5-5");
        assert_eq!(req.method, AGENT_CONFIG_APPLY_METHOD);
        assert_eq!(
            req.params,
            json!({
                "agentId": "a1",
                "config": { "modelId": "claude-opus-5-5", "thinkingOptionId": "low" }
            })
        );
        assert_eq!(
            state.current_agent().unwrap().model.as_deref(),
            Some("claude-opus-5-5")
        );
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("low")
        );

        // Target with empty thinkingOptions -> resets to null.
        let mut state = model_switch_test_state(&[AGENT_CONFIG_APPLY_METHOD]);
        let req = select_model(&mut state, "orchestrator");
        assert_eq!(req.method, AGENT_CONFIG_APPLY_METHOD);
        assert_eq!(
            req.params,
            json!({
                "agentId": "a1",
                "config": { "modelId": "orchestrator", "thinkingOptionId": null }
            })
        );
        assert_eq!(state.current_agent().unwrap().thinking, None);

        // Target whose defaultThinkingOptionId is not in thinkingOptions -> resets to null.
        let mut state = model_switch_test_state(&[AGENT_CONFIG_APPLY_METHOD]);
        let req = select_model(&mut state, "bad-default");
        assert_eq!(req.method, AGENT_CONFIG_APPLY_METHOD);
        assert_eq!(req.params["config"]["thinkingOptionId"], Value::Null);
        assert_eq!(state.current_agent().unwrap().thinking, None);

        // Compatible target -> keeps agent.model.set.request and preserves thinking.
        let mut state = model_switch_test_state(&[AGENT_CONFIG_APPLY_METHOD]);
        let req = select_model(&mut state, "compat-model");
        assert_eq!(req.method, "agent.model.set.request");
        assert_eq!(
            req.params,
            json!({ "agentId": "a1", "modelId": "compat-model" })
        );
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("xhigh")
        );
    }

    #[test]
    fn model_switch_falls_back_to_model_set_without_config_apply_capability() {
        let mut state = model_switch_test_state(&[]);
        let req = select_model(&mut state, "claude-opus-5-5");
        assert_eq!(req.method, "agent.model.set.request");
        assert_eq!(
            req.params,
            json!({ "agentId": "a1", "modelId": "claude-opus-5-5" })
        );
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("xhigh")
        );
        assert!(state.pending_thinking.is_empty());
    }

    #[test]
    fn model_switch_config_apply_protects_pending_thinking_and_rolls_back_on_reject_or_error() {
        use crate::client::protocol::AGENT_CONFIG_APPLY_METHOD;

        // Pending overlay survives stale agent.update, then settles on accepted:true.
        let mut state = model_switch_test_state(&[AGENT_CONFIG_APPLY_METHOD]);
        let req = select_model(&mut state, "claude-opus-5-5");
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": thinking_test_agent_json(
                    "antigravity", "gemini-4-neon", "xhigh", "xhigh", "xhigh"
                )
            }),
        );
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("low")
        );
        state.on_client_event(ClientEvent::RpcResult {
            host_id: req.host_id,
            method: AGENT_CONFIG_APPLY_METHOD.to_owned(),
            request_id: req.request_id,
            result: json!({ "agentId": "a1", "accepted": true, "error": null }),
        });
        assert_eq!(state.status_message, "Model updated");
        assert!(state.pending_thinking.is_empty());
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("low")
        );

        // accepted:false rolls back thinking and surfaces error.
        let mut state = model_switch_test_state(&[AGENT_CONFIG_APPLY_METHOD]);
        let req = select_model(&mut state, "orchestrator");
        assert_eq!(state.current_agent().unwrap().thinking, None);
        state.on_client_event(ClientEvent::RpcResult {
            host_id: req.host_id,
            method: AGENT_CONFIG_APPLY_METHOD.to_owned(),
            request_id: req.request_id,
            result: json!({ "agentId": "a1", "accepted": false, "error": "Unsupported config" }),
        });
        assert_eq!(state.status_message, "Unsupported config");
        assert!(state.pending_thinking.is_empty());
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("xhigh")
        );

        // RPC error rolls back thinking and clears pending_thinking.
        let mut state = model_switch_test_state(&[AGENT_CONFIG_APPLY_METHOD]);
        let req = select_model(&mut state, "claude-opus-5-5");
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("low")
        );
        state.on_client_event(ClientEvent::RpcError {
            host_id: req.host_id,
            method: AGENT_CONFIG_APPLY_METHOD.to_owned(),
            request_id: Some(req.request_id),
            code: "invalid_message".to_owned(),
            message: "apply failed".to_owned(),
        });
        assert!(state.pending_thinking.is_empty());
        assert_eq!(
            state.current_agent().unwrap().thinking.as_deref(),
            Some("xhigh")
        );
        assert!(
            state
                .status_message
                .contains("agent.config.apply.request failed"),
            "{}",
            state.status_message
        );
    }

    fn temp_catalog_cache_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir()
            .join(format!(
                "ait-tui-state-catalog-{name}-{}-{}",
                std::process::id(),
                uuid::Uuid::new_v4()
            ))
            .join("model-catalog-cache.json")
    }

    fn seed_catalog_cache_file(
        path: &std::path::Path,
        providers: Vec<crate::client::protocol::ProviderInfo>,
        models: Vec<(&str, Vec<crate::client::protocol::ModelInfo>)>,
    ) {
        let mut map = HashMap::new();
        for (provider, list) in models {
            map.insert(provider.to_owned(), list);
        }
        let cache = crate::model_catalog_cache::ModelCatalogCache {
            version: crate::model_catalog_cache::MODEL_CATALOG_CACHE_VERSION,
            providers,
            models: map,
        };
        crate::model_catalog_cache::save_model_catalog_cache_atomic(path, &cache)
            .expect("seed cache");
    }

    fn catalog_test_state(cache_path: std::path::PathBuf) -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.workspaces.push(Workspace {
            id: "w1".to_owned(),
            name: "w1".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.init_model_catalog_cache(cache_path);
        state
    }

    #[test]
    fn model_catalog_cache_cold_start_opens_immediately_and_persists_refresh() {
        use crate::client::protocol::{ModelInfo, ProviderInfo};

        let path = temp_catalog_cache_path("cold-start");
        seed_catalog_cache_file(
            &path,
            vec![ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            }],
            vec![(
                "codex",
                vec![ModelInfo {
                    id: "gpt-cached".to_owned(),
                    label: "GPT Cached".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                }],
            )],
        );
        let mut state = catalog_test_state(path.clone());
        let actions = state.open_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == "provider.available.list.request"
        ));
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("expected new agent modal");
        };
        assert!(!modal.providers_loading);
        assert!(modal.providers_refreshing);
        assert!(!modal.models_loading);
        assert!(modal.models_refreshing);
        assert_eq!(modal.providers.len(), 1);
        assert_eq!(modal.models[0].id, "gpt-cached");
        assert!(!state.catalog_providers_fresh);
        assert!(!state.catalog_models_fresh.contains("codex"));

        // Refresh returns updated provider & model lists and persists them to disk.
        let model_actions = state.on_rpc_result(
            "provider.available.list.request",
            json!({ "providers": [
                { "provider": "codex", "available": true },
                { "provider": "claude", "available": true }
            ]}),
        );
        assert!(model_actions.iter().any(|a| a.rpc_method() == Some("provider.models.list.request")));
        state.on_rpc_result(
            "provider.models.list.request",
            json!({ "provider": "codex", "models": [
                { "id": "gpt-fresh", "label": "GPT Fresh" }
            ]}),
        );
        let reloaded = crate::model_catalog_cache::load_model_catalog_cache(&path)
            .expect("persisted cache");
        assert_eq!(reloaded.providers.len(), 2);
        assert_eq!(reloaded.models["codex"][0].id, "gpt-fresh");

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn connected_prefetches_provider_and_model_catalog_without_modal() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        let connected = state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "0.3.21",
                "implemented_capabilities": [
                    "provider.available.list.request",
                    "provider.models.list.request"
                ]
            }),
            connection_id: "conn-1".to_owned(),
            negotiated_capabilities: vec![],
        });
        let providers_req = connected
            .iter()
            .find_map(|action| match action {
                Action::Rpc(req) if req.method == "provider.available.list.request" => Some(req),
                _ => None,
            })
            .expect("connected should prefetch providers");
        assert!(state.modal.is_none());

        let follow_up = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "provider.available.list.request".to_owned(),
            request_id: providers_req.request_id.clone(),
            result: json!({ "providers": [
                { "provider": "codex", "available": true },
                { "provider": "antigravity", "available": true },
                { "provider": "disabled", "available": false }
            ]}),
        });
        let requested_providers: Vec<&str> = follow_up
            .iter()
            .filter_map(|action| match action {
                Action::Rpc(req) if req.method == "provider.models.list.request" => {
                    req.params["provider"].as_str()
                }
                _ => None,
            })
            .collect();
        assert_eq!(requested_providers, vec!["codex", "antigravity"]);

        state.on_rpc_result(
            "provider.models.list.request",
            json!({ "provider": "codex", "models": [{ "id": "gpt-5", "label": "GPT-5" }] }),
        );
        assert!(state.catalog_providers_fresh);
        assert!(state.catalog_models_fresh.contains("codex"));
        assert_eq!(state.provider_models_cache["codex"][0].id, "gpt-5");
    }

    #[test]
    fn post_submit_cached_model_check_warns_when_missing_and_stays_quiet_when_present() {
        use crate::client::protocol::{ModelInfo, ProviderInfo};

        let make_state = |name: &str| {
            let path = temp_catalog_cache_path(name);
            seed_catalog_cache_file(
                &path,
                vec![ProviderInfo {
                    provider: "codex".to_owned(),
                    available: true,
                    error: None,
                }],
                vec![(
                    "codex",
                    vec![ModelInfo {
                        id: "gpt-old".to_owned(),
                        label: "GPT Old".to_owned(),
                        thinking_options: vec![],
                        default_thinking_option_id: None,
                    }],
                )],
            );
            (path.clone(), catalog_test_state(path))
        };

        // Missing model warns after refresh completes.
        let (path1, mut state) = make_state("missing-model");
        let open_actions = state.open_new_agent_modal();
        let providers_req_id = open_actions[0].rpc_request_id().unwrap().to_owned();
        let submit_actions = state.submit_new_agent_modal();
        assert!(state.modal.is_none());
        assert!(submit_actions.iter().any(|a| a.rpc_method() == Some("agent.create.request")));
        assert_eq!(state.pending_cached_model_checks.len(), 1);

        let model_actions = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "provider.available.list.request".to_owned(),
            request_id: providers_req_id,
            result: json!({ "providers": [{ "provider": "codex", "available": true }] }),
        });
        assert!(
            model_actions
                .iter()
                .any(|a| a.rpc_method() == Some("provider.models.list.request"))
        );
        state.on_rpc_result(
            "provider.models.list.request",
            json!({ "provider": "codex", "models": [{ "id": "gpt-new", "label": "GPT New" }] }),
        );
        assert!(state.pending_cached_model_checks.is_empty());
        assert!(
            state.status_message.contains("codex/gpt-old")
                && state.status_message.contains("缺失"),
            "{}",
            state.status_message
        );
        assert_eq!(state.provider_models_cache["codex"][0].id, "gpt-new");
        let _ = std::fs::remove_dir_all(path1.parent().unwrap());

        // Present model stays quiet without false warning.
        let (path2, mut state) = make_state("present-model");
        let open_actions = state.open_new_agent_modal();
        let providers_req_id = open_actions[0].rpc_request_id().unwrap().to_owned();
        let _ = state.submit_new_agent_modal();
        state.status_message = "Creating agent with codex…".to_owned();
        let _ = state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "provider.available.list.request".to_owned(),
            request_id: providers_req_id,
            result: json!({ "providers": [{ "provider": "codex", "available": true }] }),
        });
        state.on_rpc_result(
            "provider.models.list.request",
            json!({ "provider": "codex", "models": [{ "id": "gpt-old", "label": "GPT Old" }] }),
        );
        assert!(state.pending_cached_model_checks.is_empty());
        assert_eq!(state.status_message, "Creating agent with codex…");
        let _ = std::fs::remove_dir_all(path2.parent().unwrap());
    }

    #[test]
    fn post_submit_cached_provider_check_warns_when_provider_missing_or_unavailable() {
        use crate::client::protocol::{ModelInfo, ProviderInfo};

        let path = temp_catalog_cache_path("missing-provider");
        seed_catalog_cache_file(
            &path,
            vec![ProviderInfo {
                provider: "antigravity".to_owned(),
                available: true,
                error: None,
            }],
            vec![(
                "antigravity",
                vec![ModelInfo {
                    id: "gemini-4-neon".to_owned(),
                    label: "Gemini 4 Neon".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                }],
            )],
        );
        let mut state = catalog_test_state(path.clone());
        let _ = state.open_new_agent_modal();
        let _ = state.submit_new_agent_modal();
        assert!(state.modal.is_none());
        assert_eq!(state.pending_cached_model_checks.len(), 1);

        state.on_rpc_result(
            "provider.available.list.request",
            json!({ "providers": [{ "provider": "antigravity", "available": false }] }),
        );
        assert!(state.pending_cached_model_checks.is_empty());
        assert!(
            state.status_message.contains("antigravity")
                && state.status_message.contains("缺失或不可用"),
            "{}",
            state.status_message
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn open_new_agent_modal_warns_and_updates_when_selected_cached_model_disappears() {
        use crate::client::protocol::{ModelInfo, ProviderInfo};

        let path = temp_catalog_cache_path("modal-open-missing");
        seed_catalog_cache_file(
            &path,
            vec![ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            }],
            vec![(
                "codex",
                vec![ModelInfo {
                    id: "gpt-removed".to_owned(),
                    label: "GPT Removed".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                }],
            )],
        );
        let mut state = catalog_test_state(path.clone());
        let _ = state.open_new_agent_modal();
        state.on_rpc_result(
            "provider.available.list.request",
            json!({ "providers": [{ "provider": "codex", "available": true }] }),
        );
        state.on_rpc_result(
            "provider.models.list.request",
            json!({ "provider": "codex", "models": [{ "id": "gpt-latest", "label": "GPT Latest" }] }),
        );
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("expected modal to stay open");
        };
        assert!(!modal.models_refreshing);
        assert!(!modal.providers_refreshing);
        assert_eq!(modal.models.len(), 1);
        assert_eq!(modal.models[0].id, "gpt-latest");
        assert!(
            modal
                .models_error
                .as_deref()
                .is_some_and(|e| e.contains("gpt-removed")),
            "{:?}",
            modal.models_error
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn context_usage_modal_fetches_statistics_refreshes_drops_stale_and_degrades() {
        use crate::bot::{BotConversation, BotExecution, BotView};
        use crate::client::protocol::AGENT_STATISTICS_GET_METHOD;

        let mut state = thinking_test_state("claude", "sonnet", "low");
        state
            .host_registry
            .set_capabilities(LOCAL_HOST_ID, vec![AGENT_STATISTICS_GET_METHOD.to_owned()]);

        // 1. Supported regular agent opens modal and issues agent.statistics.get.request.
        let actions = state.open_context_usage_modal();
        let req_id = match actions.as_slice() {
            [Action::Rpc(req)] => {
                assert_eq!(req.method, AGENT_STATISTICS_GET_METHOD);
                assert_eq!(req.params, json!({ "agentId": "a1" }));
                req.request_id.clone()
            }
            other => panic!("expected statistics rpc, got {other:?}"),
        };
        assert!(matches!(
            &state.modal,
            Some(Modal::ContextUsage(modal)) if modal.supported && modal.loading
        ));

        // 2. Response populates modal data and clears loading.
        state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: AGENT_STATISTICS_GET_METHOD.to_owned(),
            request_id: req_id,
            result: json!({
                "calls": 3,
                "running": false,
                "partial": false,
                "inputTokens": 1000,
                "cacheReadTokens": 4000,
                "cacheWriteTokens": 0
            }),
        });
        match &state.modal {
            Some(Modal::ContextUsage(modal)) => {
                assert!(!modal.loading);
                assert!(modal.error.is_none());
                assert_eq!(modal.data.as_ref().unwrap().calls, 3);
            }
            other => panic!("expected ContextUsage modal, got {other:?}"),
        }

        // 3. Refresh with r issues another request; error surfaces and clears loading.
        let refresh = state.refresh_context_usage_modal();
        let refresh_id = refresh[0].rpc_request_id().unwrap().to_owned();
        state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: AGENT_STATISTICS_GET_METHOD.to_owned(),
            request_id: Some(refresh_id),
            code: "internal".to_owned(),
            message: "stats failed".to_owned(),
        });
        match &state.modal {
            Some(Modal::ContextUsage(modal)) => {
                assert!(!modal.loading);
                assert!(modal.error.as_deref().is_some_and(|e| e.contains("stats failed")));
            }
            other => panic!("expected ContextUsage modal, got {other:?}"),
        }

        // 4. Bot tab uses conversation.session_agent_id; mismatched response is ignored.
        state.bot_tabs.insert(
            "w1".to_owned(),
            BotModal {
                host_id: LOCAL_HOST_ID.to_owned(),
                workspace_id: "w1".to_owned(),
                workspace_title: "w1".to_owned(),
                supported: true,
                view: BotPane::Chat,
                loaded: true,
                bot: Some(BotView {
                    execution: BotExecution {
                        provider: "claude".to_owned(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                conversation: Some(BotConversation {
                    id: "conv-1".to_owned(),
                    session_agent_id: Some("bot-sess-9".to_owned()),
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        state.selected_agent = Some(bot_tab_id("w1"));
        state.sync_synthetic_agents();
        let bot_actions = state.open_context_usage_modal();
        let bot_req_id = match bot_actions.as_slice() {
            [Action::Rpc(req)] => {
                assert_eq!(req.method, AGENT_STATISTICS_GET_METHOD);
                assert_eq!(req.params, json!({ "agentId": "bot-sess-9" }));
                req.request_id.clone()
            }
            other => panic!("expected bot statistics rpc, got {other:?}"),
        };
        // Inject a stale response registered for another agent id -> ignored.
        state.pending_requests.insert(
            "stale-req".to_owned(),
            PendingRequest {
                request_id: "stale-req".to_owned(),
                host_id: LOCAL_HOST_ID.to_owned(),
                method: AGENT_STATISTICS_GET_METHOD.to_owned(),
                workspace_id: None,
                agent_id: None,
                kind: RequestKind::AgentStatistics {
                    host_id: LOCAL_HOST_ID.to_owned(),
                    agent_id: "other-agent".to_owned(),
                },
            },
        );
        state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: AGENT_STATISTICS_GET_METHOD.to_owned(),
            request_id: "stale-req".to_owned(),
            result: json!({ "calls": 99 }),
        });
        match &state.modal {
            Some(Modal::ContextUsage(modal)) => {
                assert!(modal.loading);
                assert!(modal.data.is_none());
            }
            other => panic!("expected ContextUsage modal, got {other:?}"),
        }
        state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: AGENT_STATISTICS_GET_METHOD.to_owned(),
            request_id: bot_req_id,
            result: json!({ "calls": 7 }),
        });
        match &state.modal {
            Some(Modal::ContextUsage(modal)) => {
                assert!(!modal.loading);
                assert_eq!(modal.data.as_ref().unwrap().calls, 7);
            }
            other => panic!("expected ContextUsage modal, got {other:?}"),
        }

        // 5. Legacy host without capability degrades silently without RPC.
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![]);
        state.selected_agent = Some("a1".to_owned());
        let legacy_actions = state.open_context_usage_modal();
        assert!(legacy_actions.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::ContextUsage(modal)) if !modal.supported && !modal.loading
        ));
    }

    fn queue_manage_test_state(caps: &[&str]) -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            caps.iter().map(|s| (*s).to_owned()).collect(),
        );
        state.workspaces.push(Workspace {
            id: "w1".to_owned(),
            name: "w1".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.agents.push(
            AgentSnapshot::from_value(&json!({
                "id": "a1",
                "provider": "codex",
                "status": "running",
                "title": "q-agent",
                "workspaceId": "w1",
                "inputQueue": {
                    "nextTurn": [
                        { "messageId": "m1", "text": "first queued" },
                        { "messageId": "m2", "text": "second queued" }
                    ],
                    "nextStep": [
                        { "messageId": "s1", "text": "already steering" }
                    ]
                }
            }))
            .unwrap(),
        );
        state.selected_agent = Some("a1".to_owned());
        state
    }

    #[test]
    fn cancel_current_sends_keep_queue_only_when_supported() {
        use crate::client::protocol::AGENT_QUEUE_UPDATE_METHOD;

        let mut supported = queue_manage_test_state(&[AGENT_QUEUE_UPDATE_METHOD]);
        let actions = supported.cancel_current();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.cancel.request"
                    && params["agentId"] == "a1"
                    && params["keepQueue"] == true
        ));
        assert!(
            supported.status_message.contains("queued messages kept"),
            "{}",
            supported.status_message
        );

        let mut legacy = queue_manage_test_state(&[]);
        let actions = legacy.cancel_current();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.cancel.request"
                    && params["agentId"] == "a1"
                    && params.get("keepQueue").is_none()
        ));
        assert_eq!(legacy.status_message, "Cancelling agent…");
    }

    #[test]
    fn queued_messages_modal_supports_edit_steer_remove_errors_and_readonly_guards() {
        use crate::bot::{BotExecution, BotView};
        use crate::client::protocol::AGENT_QUEUE_UPDATE_METHOD;

        let mut state = queue_manage_test_state(&[AGENT_QUEUE_UPDATE_METHOD]);
        let _ = state.open_queued_messages_modal();
        let target = QueuedMessagesTarget::Agent("a1".to_owned());
        assert!(state.queued_messages_view(&target).unwrap().can_manage);

        // Select second item (m2), edit with empty text -> rejected locally.
        state.select_queued_message_delta(1);
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.selected_idx == 1
        ));
        state.start_edit_queued_message();
        if let Some(Modal::QueuedMessages(m)) = &mut state.modal {
            m.editing.as_mut().unwrap().set_text("   ");
        }
        assert!(state.submit_edit_queued_message().is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.error.is_some() && m.editing.is_some()
        ));

        // Valid edit sends RPC, updates agent.input_queue on response.
        if let Some(Modal::QueuedMessages(m)) = &mut state.modal {
            m.editing.as_mut().unwrap().set_text("updated second");
        }
        let edit_actions = state.submit_edit_queued_message();
        let edit_id = match edit_actions.as_slice() {
            [Action::Rpc(req)] => {
                assert_eq!(req.method, AGENT_QUEUE_UPDATE_METHOD);
                assert_eq!(
                    req.params,
                    json!({
                        "agentId": "a1",
                        "messageId": "m2",
                        "action": "edit",
                        "text": "updated second"
                    })
                );
                req.request_id.clone()
            }
            other => panic!("expected edit rpc, got {other:?}"),
        };
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.pending_action.as_deref() == Some("edit") && m.editing.is_none()
        ));
        state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: AGENT_QUEUE_UPDATE_METHOD.to_owned(),
            request_id: edit_id,
            result: json!({
                "agentId": "a1",
                "accepted": true,
                "queue": {
                    "nextTurn": [
                        { "messageId": "m1", "text": "first queued" },
                        { "messageId": "m2", "text": "updated second" }
                    ],
                    "nextStep": [
                        { "messageId": "s1", "text": "already steering" }
                    ]
                }
            }),
        });
        assert_eq!(state.status_message, "已更新排队消息");
        assert_eq!(
            state.current_agent().unwrap().input_queue.as_ref().unwrap().next_turn[1].text,
            "updated second"
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.pending_action.is_none() && m.error.is_none()
        ));

        // Selecting NextStep item (index 2) blocks steer locally with hint.
        state.select_queued_message_index(2);
        assert!(state.steer_selected_queued_message().is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m))
                if m.error.as_deref().is_some_and(|e| e.contains("steer"))
        ));

        // Steer failure with code `steer-unavailable` maps friendly Chinese message.
        state.select_queued_message_index(0);
        let steer_actions = state.steer_selected_queued_message();
        let steer_id = steer_actions[0].rpc_request_id().unwrap().to_owned();
        state.on_client_event(ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: AGENT_QUEUE_UPDATE_METHOD.to_owned(),
            request_id: steer_id,
            result: json!({
                "agentId": "a1",
                "accepted": false,
                "code": "steer-unavailable",
                "error": "raw error"
            }),
        });
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m))
                if m.pending_action.is_none()
                    && m.error.as_deref() == Some("当前 Agent 不支持中途引导（steer）")
        ));

        // Remove RPC error clears pending_action lock and surfaces error.
        let remove_actions = state.remove_selected_queued_message();
        let remove_id = remove_actions[0].rpc_request_id().unwrap().to_owned();
        state.on_client_event(ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: AGENT_QUEUE_UPDATE_METHOD.to_owned(),
            request_id: Some(remove_id),
            code: "internal".to_owned(),
            message: "transport failed".to_owned(),
        });
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m))
                if m.pending_action.is_none()
                    && m.error.as_deref().is_some_and(|e| e.contains("transport failed"))
        ));

        // Legacy host without capability is read-only.
        let mut legacy = queue_manage_test_state(&[]);
        let _ = legacy.open_queued_messages_modal();
        assert!(!legacy.queued_messages_view(&target).unwrap().can_manage);
        assert!(legacy.remove_selected_queued_message().is_empty());
        assert!(legacy.steer_selected_queued_message().is_empty());

        // Bot tab stays read-only even when host supports agent.queue.update.request.
        state.bot_tabs.insert(
            "w1".to_owned(),
            BotModal {
                host_id: LOCAL_HOST_ID.to_owned(),
                workspace_id: "w1".to_owned(),
                workspace_title: "w1".to_owned(),
                supported: true,
                view: BotPane::Chat,
                loaded: true,
                bot: Some(BotView {
                    execution: BotExecution {
                        provider: "claude".to_owned(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        state.selected_agent = Some(bot_tab_id("w1"));
        state.sync_synthetic_agents();
        let _ = state.open_queued_messages_modal();
        let bot_target = QueuedMessagesTarget::Bot("w1".to_owned());
        assert!(!state.queued_messages_view(&bot_target).unwrap().can_manage);
        assert!(state.remove_selected_queued_message().is_empty());
    }

    #[test]
    fn connected_prefers_negotiated_capabilities_and_falls_back_when_empty() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());

        // Local host: negotiated wins over extra implemented capabilities.
        let _ = state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "1.0.0",
                "server_id": "local-srv",
                "implemented_capabilities": [
                    "workspace.list.request",
                    "agent.statistics.get.request"
                ]
            }),
            connection_id: "conn-local".to_owned(),
            negotiated_capabilities: vec!["workspace.list.request".to_owned()],
        });
        assert!(state.supports_method_for_host(LOCAL_HOST_ID, "workspace.list.request"));
        assert!(!state.supports_method_for_host(LOCAL_HOST_ID, "agent.statistics.get.request"));

        // Remote host: negotiated wins over extra implemented capabilities.
        let _ = state.on_client_event(ClientEvent::Connected {
            host_id: "node-remote".to_owned(),
            url: "ws://remote/v1/ws".to_owned(),
            server_info: json!({
                "version": "1.0.0",
                "server_id": "remote-srv",
                "implemented_capabilities": [
                    "workspace.list.request",
                    "agent.queue.update.request"
                ]
            }),
            connection_id: "conn-remote".to_owned(),
            negotiated_capabilities: vec!["workspace.list.request".to_owned()],
        });
        assert!(state.supports_method_for_host("node-remote", "workspace.list.request"));
        assert!(!state.supports_method_for_host("node-remote", "agent.queue.update.request"));

        // Empty negotiated_capabilities falls back to implemented_capabilities.
        let _ = state.on_client_event(ClientEvent::Connected {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test/v1/ws".to_owned(),
            server_info: json!({
                "version": "1.0.0",
                "server_id": "local-srv",
                "implemented_capabilities": ["agent.statistics.get.request"]
            }),
            connection_id: "conn-local-2".to_owned(),
            negotiated_capabilities: vec![],
        });
        assert!(state.supports_method_for_host(LOCAL_HOST_ID, "agent.statistics.get.request"));

        let _ = state.on_client_event(ClientEvent::Connected {
            host_id: "node-legacy".to_owned(),
            url: "ws://legacy/v1/ws".to_owned(),
            server_info: json!({
                "version": "0.9.0",
                "server_id": "legacy-srv",
                "implemented_capabilities": ["agent.queue.update.request"]
            }),
            connection_id: "conn-legacy".to_owned(),
            negotiated_capabilities: vec![],
        });
        assert!(state.supports_method_for_host("node-legacy", "agent.queue.update.request"));
    }

    fn side_questions_test_state(caps: &[&str]) -> AppState {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            caps.iter().map(|s| (*s).to_owned()).collect(),
        );
        state.workspaces.push(Workspace {
            id: "w1".to_owned(),
            name: "w1".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.agents.push(
            AgentSnapshot::from_value(&json!({
                "id": "a1",
                "provider": "antigravity",
                "status": "idle",
                "title": "side-agent",
                "workspaceId": "w1"
            }))
            .unwrap(),
        );
        state.selected_agent = Some("a1".to_owned());
        state
    }

    #[test]
    fn composer_btw_intercepts_opens_modal_checks_attachments_and_falls_back() {
        use crate::side_questions::{SIDE_QUESTION_ASK_METHOD, SIDE_QUESTION_HISTORY_METHOD};

        let mut state =
            side_questions_test_state(&[SIDE_QUESTION_ASK_METHOD, SIDE_QUESTION_HISTORY_METHOD]);

        // 1. Bare `/btw` clears composer, opens modal, fetches history.
        state.composer.set_text("/btw");
        let actions = state.send_current_composer();
        assert!(state.composer.is_empty());
        assert!(matches!(state.modal, Some(Modal::SideQuestions(_))));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == SIDE_QUESTION_HISTORY_METHOD && params["agentId"] == "a1"
        ));

        // 2. `/btw <question>` sends ask RPC directly and opens modal.
        state.modal = None;
        state.composer.set_text("/btw 解释一下这段代码");
        let actions = state.send_current_composer();
        assert!(state.composer.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::SideQuestions(m)) if m.submitting
        ));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == SIDE_QUESTION_ASK_METHOD
                    && params["agentId"] == "a1"
                    && params["question"] == "解释一下这段代码"
                    && params["requestId"].is_string()
        ));

        // 3. Attachments block `/btw`.
        state.modal = None;
        state.draft_attachments.push(DraftAttachment {
            path: "/tmp/a.txt".into(),
            file_name: "a.txt".to_owned(),
            mime_type: "text/plain".to_owned(),
            size: 12,
        });
        state.composer.set_text("/btw hello");
        assert!(state.send_current_composer().is_empty());
        assert!(state.modal.is_none());
        assert!(state.status_message.contains("附件"));

        // 4. Legacy host without capability sends as ordinary message.
        let mut legacy = side_questions_test_state(&[]);
        legacy.composer.set_text("/btw hello");
        let actions = legacy.send_current_composer();
        assert!(legacy.modal.is_none());
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == "agent.message.send.request"
        ));
    }

    #[test]
    fn side_questions_rpc_receipts_cancel_history_and_realtime_updates() {
        use crate::side_questions::{
            SIDE_QUESTION_ASK_METHOD, SIDE_QUESTION_CANCEL_METHOD, SIDE_QUESTION_HISTORY_METHOD,
        };

        let mut state = side_questions_test_state(&[
            SIDE_QUESTION_ASK_METHOD,
            SIDE_QUESTION_CANCEL_METHOD,
            SIDE_QUESTION_HISTORY_METHOD,
        ]);
        let _ = state.open_side_questions_with_question("why?".to_owned());

        // Accepted receipt refreshes history and sets pending_reveal.
        state.on_rpc_result(
            SIDE_QUESTION_ASK_METHOD,
            json!({ "receipt": "accepted", "recordId": "t1", "strategy": "native" }),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::SideQuestions(m)) if !m.submitting && m.loading && m.pending_reveal.as_deref() == Some("t1")
        ));

        // History response populates records and reveals t1.
        state.on_rpc_result(
            SIDE_QUESTION_HISTORY_METHOD,
            json!({
                "available": true,
                "reveal": "t1",
                "records": [{
                    "id": "t1",
                    "question": "why?",
                    "answer": "",
                    "status": "running"
                }]
            }),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::SideQuestions(m)) if !m.loading && m.selected_idx == 0
        ));

        // Cancel running side question.
        let cancel_actions = state.cancel_running_side_question();
        assert!(matches!(
            cancel_actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == SIDE_QUESTION_CANCEL_METHOD && params["recordId"] == "t1"
        ));
        state.on_rpc_result(SIDE_QUESTION_CANCEL_METHOD, json!({ "cancelled": true }));
        assert_eq!(state.status_message, "已取消侧边追问");

        // Rejected receipt surfaces Chinese error.
        state.on_rpc_result(
            SIDE_QUESTION_ASK_METHOD,
            json!({ "receipt": "rejected", "reason": "busy" }),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::SideQuestions(m)) if m.error.as_deref().is_some_and(|e| e.contains("正在运行"))
        ));

        // Uncertain receipt warns against retry.
        state.on_rpc_result(
            SIDE_QUESTION_ASK_METHOD,
            json!({ "receipt": "uncertain", "reason": "timeout" }),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::SideQuestions(m)) if m.error.as_deref().is_some_and(|e| e.contains("请勿重复提交"))
        ));

        // Realtime agent.update with providerUi.sideQuestions reveals new topic.
        state.on_event(
            "agent.update",
            &json!({
                "kind": "upsert",
                "agent": {
                    "id": "a1",
                    "provider": "antigravity",
                    "status": "idle",
                    "workspaceId": "w1",
                    "providerUi": {
                        "sideQuestions": {
                            "available": true,
                            "reveal": "t2",
                            "records": [
                                { "id": "t1", "question": "why?", "answer": "done", "status": "complete" },
                                { "id": "t2", "question": "live q", "answer": "live a", "status": "running" }
                            ]
                        }
                    }
                }
            }),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::SideQuestions(m)) if m.selected_idx == 1
        ));
    }
