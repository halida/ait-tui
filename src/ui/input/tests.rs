    use crate::client::LOCAL_HOST_ID;
    use crate::state::SidebarPanel;
    use crate::state::RpcRequest;
    use super::*;
    use crate::state::{NewAgentModal, PickerKind, PickerModal, RenameAgentModal};

    fn state_in_insert() -> AppState {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        state.mode = InputMode::Insert;
        state
    }

    #[test]
    fn passive_mouse_redraws_only_on_hover_change() {
        assert!(!mouse_event_needs_redraw(MouseEventKind::Moved, &[], false));
        assert!(mouse_event_needs_redraw(MouseEventKind::Moved, &[], true));
        assert!(!mouse_event_needs_redraw(
            MouseEventKind::Drag(MouseButton::Left),
            &[],
            false
        ));
        assert!(!mouse_event_needs_redraw(
            MouseEventKind::Up(MouseButton::Left),
            &[],
            false
        ));
        assert!(mouse_event_needs_redraw(
            MouseEventKind::ScrollDown,
            &[],
            false
        ));
        assert!(mouse_event_needs_redraw(
            MouseEventKind::Down(MouseButton::Left),
            &[],
            false
        ));
        assert!(mouse_event_needs_redraw(
            MouseEventKind::Moved,
            &[Action::Quit],
            false
        ));
    }

    #[test]
    fn paste_in_insert_inserts_multiline_without_sending() {
        let mut state = state_in_insert();
        // CRLF and CR normalize to LF; the embedded newlines must not be
        // delivered as Enter key events (which would send the draft).
        let actions = handle_paste(&mut state, "line1\r\nline2\rline3");
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "line1\nline2\nline3");
    }

    #[test]
    fn alt_enter_primary_newline_at_cursor_and_legacy_sequences_without_sending() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        // Alt+Enter is the primary newline binding. Legacy terminals and
        // tmux with extended-keys off deliver ESC CR, while Kitty terminals
        // deliver CSI 13;3u; crossterm parses both as Enter+ALT.
        let mut state = state_in_insert();
        state.composer.set_text_and_cursor("head\ntail", 4);
        let status_before = state.status_message.clone();
        let actions = handle_key(&mut state, KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT));
        assert!(
            actions.is_empty(),
            "Alt+Enter must insert a newline instead of sending: {actions:?}"
        );
        assert_eq!(state.mode, InputMode::Insert);
        assert_eq!(state.composer.text(), "head\n\ntail");
        assert_eq!(state.composer.cursor(), 5);
        assert_eq!(state.status_message, status_before);

        // Typing continues at the inserted newline and preserves later lines.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
        );
        assert_eq!(state.composer.text(), "head\nx\ntail");
        assert_eq!(state.composer.cursor(), 6);

        // Old tmux collapses Alt+Shift+Enter to ESC CR as well, so it arrives
        // as Enter+ALT and must also stay a newline without sending.
        let actions = handle_key(&mut state, KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT));
        assert!(actions.is_empty(), "Alt+Enter must not send: {actions:?}");
        assert_eq!(state.composer.text(), "head\nx\n\ntail");
        assert_eq!(state.composer.cursor(), 7);

        // Shift+Enter stays supported where the terminal/tmux forwards CSI-u
        // (crossterm yields Enter+SHIFT), but is no longer required.
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT),
        );
        assert!(
            actions.is_empty(),
            "Shift+Enter must insert a newline instead of sending: {actions:?}"
        );
        assert_eq!(state.composer.text(), "head\nx\n\n\ntail");

        // Plain Enter still sends the complete multiline draft unchanged.
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(
            matches!(
                actions.as_slice(),
                [Action::Rpc(RpcRequest { method, params, .. })]
                    if method == "agent.message.send.request"
                        && params["agentId"] == "agent-1"
                        && params["text"] == "head\nx\n\n\ntail"
            ),
            "plain Enter must send the multiline draft: {actions:?}"
        );
        assert_eq!(state.composer.text(), "");
    }

    #[test]
    fn shift_enter_newline_composes_with_multiline_paste_and_plain_enter() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = state_in_insert();
        state.composer.set_text("start");
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT),
        );
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "start\n");

        let actions = handle_paste(&mut state, "paste 1\r\npaste 2");
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "start\npaste 1\npaste 2");
        assert_eq!(state.mode, InputMode::Insert);

        // Cursor movement spans the newline and pasted lines.
        let end = state.composer.cursor();
        handle_key(&mut state, KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        let up = state.composer.cursor();
        assert!(up < end);
        handle_key(&mut state, KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(state.composer.cursor(), end);

        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(
            matches!(
                actions.as_slice(),
                [Action::Rpc(RpcRequest { method, params, .. })]
                    if method == "agent.message.send.request"
                        && params["agentId"] == "agent-1"
                        && params["text"] == "start\npaste 1\npaste 2"
            ),
            "plain Enter must send the pasted multiline draft: {actions:?}"
        );

        // Enter on an empty draft still performs no send.
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert_eq!(state.status_message, "Empty message not sent");
    }

    #[test]
    fn composer_insert_line_editing_shortcuts_and_ctrl_b_conflict() {
        let mut state = state_in_insert();
        let ctrl = |code| KeyEvent::new(code, KeyModifiers::CONTROL);

        // Ctrl+B/F move the cursor in Insert Composer without toggling the sidebar.
        state.composer.set_text_and_cursor("abc", 3);
        assert!(state.sidebar_visible);
        let actions = handle_key(&mut state, ctrl(KeyCode::Char('b')));
        assert!(actions.is_empty());
        assert!(state.sidebar_visible);
        assert_eq!(state.composer.cursor(), 2);
        handle_key(&mut state, ctrl(KeyCode::Char('f')));
        assert_eq!(state.composer.cursor(), 3);
        // Boundary keys are no-ops.
        handle_key(&mut state, ctrl(KeyCode::Char('f')));
        assert_eq!(state.composer.cursor(), 3);

        // Ctrl+K kills to end of line in Insert Composer instead of opening Command Center.
        state.composer.set_text_and_cursor("hello world\nnext", 5);
        handle_key(&mut state, ctrl(KeyCode::Char('k')));
        assert!(state.modal.is_none());
        assert_eq!(state.mode, InputMode::Insert);
        assert_eq!(state.composer.text(), "hello\nnext");
        assert_eq!(state.composer.cursor(), 5);

        // Ctrl+D deletes at cursor, Ctrl+H backspaces without toggling History.
        state.composer.set_text_and_cursor("abcd", 1);
        handle_key(&mut state, ctrl(KeyCode::Char('d')));
        assert_eq!(state.composer.text(), "acd");
        assert_eq!(state.composer.cursor(), 1);
        handle_key(&mut state, ctrl(KeyCode::Char('h')));
        assert_eq!(state.composer.text(), "cd");
        assert_eq!(state.composer.cursor(), 0);
        assert!(!state.is_history_open());

        // Multi-line paste followed by line editing still works in Insert mode.
        state.composer.take();
        handle_paste(&mut state, "line1\nline2\nline3");
        handle_key(&mut state, ctrl(KeyCode::Char('a')));
        handle_key(&mut state, ctrl(KeyCode::Char('k')));
        assert_eq!(state.composer.text(), "line1\nline2\n");

        // Ctrl+W keeps its existing close-tab behavior in Insert mode (not word delete).
        state.composer.set_text("do not delete");
        let actions = handle_key(&mut state, ctrl(KeyCode::Char('w')));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.archive.request" && params["agentId"] == "agent-1"
        )));
        assert_eq!(state.composer.text(), "do not delete");

        // Normal mode keeps global Ctrl+B / Ctrl+K / Ctrl+H behavior.
        state.mode = InputMode::Normal;
        state.modal = None;
        state.sidebar_visible = true;
        handle_key(&mut state, ctrl(KeyCode::Char('b')));
        assert!(!state.sidebar_visible);
        handle_key(&mut state, ctrl(KeyCode::Char('k')));
        assert!(matches!(state.modal, Some(Modal::CommandCenter(_))));
        state.modal = None;
        handle_key(&mut state, ctrl(KeyCode::Char('h')));
        assert!(state.is_history_open());
    }

    #[test]
    fn composer_shortcuts_in_bot_chat_and_modal_inputs() {
        let ctrl = |code| KeyEvent::new(code, KeyModifiers::CONTROL);
        let mut state = bot_input_state();
        state.mode = InputMode::Insert;
        state.composer.set_text_and_cursor("abc", 3);
        assert!(state.sidebar_visible);
        handle_key(&mut state, ctrl(KeyCode::Char('b')));
        assert!(state.sidebar_visible);
        assert_eq!(state.composer.cursor(), 2);
        handle_key(&mut state, ctrl(KeyCode::Char('k')));
        assert_eq!(state.composer.text(), "ab");

        // Modal text inputs reuse apply_edit_key for the non-global keys;
        // Ctrl+B keeps toggling the sidebar outside Insert Composer focus.
        use crate::state::RenameAgentModal;
        let mut modal_state = state_in_insert();
        modal_state.mode = InputMode::Normal;
        let mut name = Composer::default();
        name.set_text_and_cursor("hello world", 5);
        modal_state.modal = Some(Modal::RenameAgent(RenameAgentModal {
            name,
            ..Default::default()
        }));
        handle_key(&mut modal_state, ctrl(KeyCode::Char('k')));
        let text = match &modal_state.modal {
            Some(Modal::RenameAgent(modal)) => modal.name.text().to_owned(),
            _ => panic!("rename modal"),
        };
        assert_eq!(text, "hello");
        let before = match &modal_state.modal {
            Some(Modal::RenameAgent(modal)) => modal.name.cursor(),
            _ => panic!("rename modal"),
        };
        let sidebar_before = modal_state.sidebar_visible;
        handle_key(&mut modal_state, ctrl(KeyCode::Char('b')));
        assert_eq!(modal_state.sidebar_visible, !sidebar_before);
        if let Some(Modal::RenameAgent(modal)) = &modal_state.modal {
            assert_eq!(modal.name.cursor(), before);
        }
    }

    #[test]
    fn paste_in_normal_mode_is_ignored_with_hint() {
        let mut state = state_in_insert();
        state.mode = InputMode::Normal;
        let actions = handle_paste(&mut state, "hello");
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "");
        assert_eq!(state.status_message, "按 i 进入输入后粘贴");
    }

    #[test]
    fn new_agent_global_search_typing_filters_and_enter_applies_model() {
        use crate::client::protocol::{ModelInfo, ProviderInfo};

        let mut state = AppState::new("ws://example.invalid".to_owned());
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
                id: "claude-x".to_owned(),
                label: "Claude X".to_owned(),
                thinking_options: vec![],
                default_thinking_option_id: None,
            }],
        );
        state.modal = Some(Modal::NewAgent(NewAgentModal {
            selector: crate::state::ModelSelectorState {
                providers: vec![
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
                ..Default::default()
            },
            focus: ModalFocus::Search,
            ..Default::default()
        }));
        for ch in "claude".chars() {
            input_handle_key(&mut state, KeyCode::Char(ch));
        }
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal expected");
        };
        assert_eq!(modal.search_filter, "claude");
        assert_eq!(modal.global_matches(&state.provider_models_cache).len(), 1);

        // Backspace edits the query; typing again matches, and Enter applies it.
        input_handle_key(&mut state, KeyCode::Backspace);
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal expected");
        };
        assert_eq!(modal.search_filter, "claud");
        input_handle_key(&mut state, KeyCode::Char('e'));
        input_handle_key(&mut state, KeyCode::Enter);
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal expected");
        };
        assert_eq!(modal.focus, ModalFocus::Prompt);
        assert_eq!(modal.desired_provider, "opencode");
        assert_eq!(modal.desired_model, "claude-x");
        assert_eq!(
            modal.models.first().map(|m| m.id.as_str()),
            Some("claude-x")
        );
    }

    fn input_handle_key(state: &mut AppState, code: KeyCode) -> Vec<Action> {
        handle_key(state, KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn bot_agent_config_edit_input_state() -> AppState {
        use crate::bot::{
            BOT_AGENT_CONFIGS_FEATURE, BOT_PERMISSIONS_UPDATE_METHOD, BotPermissions,
            PROVIDER_FEATURES_LIST_METHOD, PROVIDER_MODES_LIST_METHOD,
        };
        use crate::state::BotPane;

        let mut state = bot_input_state();
        state.host_registry.ensure(LOCAL_HOST_ID).features.push(BOT_AGENT_CONFIGS_FEATURE.to_owned());
        state.host_registry.ensure(LOCAL_HOST_ID).capabilities.push(BOT_PERMISSIONS_UPDATE_METHOD.to_owned());
        state.host_registry.ensure(LOCAL_HOST_ID).capabilities.push(PROVIDER_MODES_LIST_METHOD.to_owned());
        state.host_registry.ensure(LOCAL_HOST_ID).capabilities.push(PROVIDER_FEATURES_LIST_METHOD.to_owned());
        let modal = state.active_bot_mut().unwrap();
        modal.view = BotPane::Settings;
        if let Some(bot) = modal.bot.as_mut() {
            bot.permissions = Some(BotPermissions {
                groups: vec!["observe".to_owned(), "create_agents".to_owned()],
                manage_scope: Some("bot".to_owned()),
                modes: Vec::new(),
                has_agent_configs: true,
                agent_configs: Some(Vec::new()),
            });
        }
        state
    }

    #[test]
    fn bot_agent_config_search_typing_slash_paste_clear_enter_and_pgkeys() {
        use crate::state::BotAgentConfigField;

        let mut state = bot_agent_config_edit_input_state();
        let actions = bot_key(&mut state, KeyCode::Char('a'));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, .. }) if method == "provider.available.list.request"
        )));
        let _ = state.on_rpc_result(
            "provider.available.list.request",
            serde_json::json!({"providers": [
                {"provider": "codex", "available": true},
                {"provider": "opencode", "available": true}
            ]}),
        );
        let _ = state.on_rpc_result(
            "provider.models.list.request",
            serde_json::json!({"provider": "codex", "models": [
                {"id": "gpt-5.4", "label": "GPT-5.4"},
                {"id": "gpt-4o", "label": "GPT-4o"}
            ]}),
        );
        let _ = state.on_rpc_result(
            "provider.models.list.request",
            serde_json::json!({"provider": "opencode", "models": [
                {"id": "claude-x", "label": "Claude X"}
            ]}),
        );
        let _ = state.on_rpc_result(
            crate::bot::PROVIDER_MODES_LIST_METHOD,
            serde_json::json!({"provider": "codex", "modes": [{"id": "auto", "label": "Auto"}]}),
        );
        let _ = state.on_rpc_result(
            crate::bot::PROVIDER_FEATURES_LIST_METHOD,
            serde_json::json!({"provider": "codex", "features": []}),
        );

        // Direct typing from a non-Search field enters Search and records text.
        bot_key(&mut state, KeyCode::Char('g'));
        bot_key(&mut state, KeyCode::Char('p'));
        bot_key(&mut state, KeyCode::Char('t'));
        {
            let editor = state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap();
            assert_eq!(editor.field, BotAgentConfigField::Search);
            assert_eq!(editor.search_filter, "gpt");
        }
        bot_key(&mut state, KeyCode::Backspace);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_filter,
            "gp"
        );

        // Ctrl+U clears the query; paste with multi-word query keeps spaces and
        // resets selection; arrows move search results.
        bot_key(&mut state, KeyCode::Char('u'));
        // Ctrl modifier is required for clear; plain 'u' becomes query text.
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_filter,
            "gpu"
        );
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        assert!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_filter
                .is_empty()
        );
        handle_paste(&mut state, "GPT codex\n");
        {
            let editor = state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap();
            assert_eq!(editor.field, BotAgentConfigField::Search);
            assert_eq!(editor.search_filter, "GPT codex");
            assert_eq!(editor.search_idx, 0);
            let models = state.bot_catalog_models_for_host(crate::client::LOCAL_HOST_ID);
            assert_eq!(editor.global_matches(&models).len(), 2);
        }
        bot_key(&mut state, KeyCode::Down);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_idx,
            1
        );
        bot_key(&mut state, KeyCode::Up);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_idx,
            0
        );
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_idx,
            1
        );
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .search_idx,
            0
        );

        // '/' from another field focuses Search without inserting a slash.
        bot_key(&mut state, KeyCode::Tab);
        assert_ne!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .field,
            BotAgentConfigField::Search
        );
        bot_key(&mut state, KeyCode::Char('/'));
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .field,
            BotAgentConfigField::Search
        );

        // Enter applies the matched model and switches provider.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        handle_paste(&mut state, "claude");
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == crate::bot::PROVIDER_MODES_LIST_METHOD
                    && params["provider"] == "opencode"
        )));
        let editor = state
            .active_bot()
            .unwrap()
            .agent_config_editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.desired_provider, "opencode");
        assert_eq!(editor.desired_model, "claude-x");
        assert!(editor.search_filter.is_empty());
        assert_ne!(editor.field, BotAgentConfigField::Search);

        // Paste from a non-Search field also enters Search.
        if let Some(editor) = state
            .active_bot_mut()
            .unwrap()
            .agent_config_editor
            .as_mut()
        {
            editor.field = BotAgentConfigField::Provider;
        }
        handle_paste(&mut state, "gpt");
        let editor = state
            .active_bot()
            .unwrap()
            .agent_config_editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.field, BotAgentConfigField::Search);
        assert_eq!(editor.search_filter, "gpt");
    }

    #[test]
    fn bot_self_model_search_typing_slash_paste_clear_enter_and_pgkeys() {
        use crate::client::protocol::{ModelInfo, ProviderInfo};
        use crate::state::{BotEditor, BotEditorField, BotPane};

        let mut state = bot_input_state();
        let providers = vec![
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
        ];
        let codex_models = vec![
            ModelInfo {
                id: "gpt-5.4".to_owned(),
                label: "GPT-5.4".to_owned(),
                thinking_options: vec![],
                default_thinking_option_id: None,
            },
            ModelInfo {
                id: "gpt-4o".to_owned(),
                label: "GPT-4o".to_owned(),
                thinking_options: vec![],
                default_thinking_option_id: None,
            },
        ];
        let opencode_models = vec![ModelInfo {
            id: "claude-x".to_owned(),
            label: "Claude X".to_owned(),
            thinking_options: vec![],
            default_thinking_option_id: None,
        }];
        let key = state.bot_catalog_cache_key(crate::client::LOCAL_HOST_ID);
        state
            .bot_catalog_cache
            .providers
            .insert(key.clone(), providers.clone());
        {
            let models = state.bot_catalog_cache.models.entry(key).or_default();
            models.insert("codex".to_owned(), codex_models.clone());
            models.insert("opencode".to_owned(), opencode_models.clone());
        }
        let modal = state.active_bot_mut().unwrap();
        modal.view = BotPane::Setup;
        modal.editor = Some(BotEditor {
            selector: crate::state::ModelSelectorState {
                providers: providers.clone(),
                desired_provider: "codex".to_owned(),
                desired_model: "gpt-5.4".to_owned(),
                models: codex_models,
                ..Default::default()
            },
            editing: true,
            field: BotEditorField::Provider,
            ..Default::default()
        });

        // Direct typing from a non-Search field enters Search.
        bot_key(&mut state, KeyCode::Char('g'));
        bot_key(&mut state, KeyCode::Char('p'));
        bot_key(&mut state, KeyCode::Char('t'));
        {
            let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
            assert_eq!(editor.field, BotEditorField::Search);
            assert_eq!(editor.search_filter, "gpt");
            assert_eq!(editor.global_matches(&state.bot_catalog_models_for_host("local")).len(), 2);
        }
        bot_key(&mut state, KeyCode::Backspace);
        assert_eq!(
            state.active_bot().unwrap().editor.as_ref().unwrap().search_filter,
            "gp"
        );
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        assert!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .search_filter
                .is_empty()
        );

        // Paste from a non-Search field also enters Search, preserving spaces;
        // multi-word search is case-insensitive across provider/model/label.
        if let Some(editor) = state.active_bot_mut().unwrap().editor.as_mut() {
            editor.field = BotEditorField::Provider;
        }
        handle_paste(&mut state, "GPT codex\n");
        {
            let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
            assert_eq!(editor.field, BotEditorField::Search);
            assert_eq!(editor.search_filter, "GPT codex");
            assert_eq!(editor.search_idx, 0);
            assert_eq!(editor.global_matches(&state.bot_catalog_models_for_host("local")).len(), 2);
        }

        // Arrow and page keys move through the search results.
        bot_key(&mut state, KeyCode::Down);
        assert_eq!(state.active_bot().unwrap().editor.as_ref().unwrap().search_idx, 1);
        bot_key(&mut state, KeyCode::Up);
        assert_eq!(state.active_bot().unwrap().editor.as_ref().unwrap().search_idx, 0);
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.active_bot().unwrap().editor.as_ref().unwrap().search_idx, 1);
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.active_bot().unwrap().editor.as_ref().unwrap().search_idx, 0);

        // No-match query stays selectable without panicking and cannot apply.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        handle_paste(&mut state, "no-such-model");
        {
            let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
            assert_eq!(editor.global_matches(&state.bot_catalog_models_for_host("local")).len(), 0);
        }
        bot_key(&mut state, KeyCode::Down);
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(actions.is_empty());
        assert_eq!(
            state.active_bot().unwrap().editor.as_ref().unwrap().desired_provider,
            "codex"
        );

        // '/' from another field focuses Search without inserting a slash.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        bot_key(&mut state, KeyCode::Tab);
        assert_eq!(
            state.active_bot().unwrap().editor.as_ref().unwrap().field,
            BotEditorField::Provider
        );
        bot_key(&mut state, KeyCode::Char('/'));
        {
            let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
            assert_eq!(editor.field, BotEditorField::Search);
            assert!(editor.search_filter.is_empty());
        }

        // Case-insensitive query applies a match from another provider without
        // refetching cached catalogs, then Ctrl+S saves the chosen model.
        handle_paste(&mut state, "CLAUDE");
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(actions.is_empty(), "cached selection must not refetch: {actions:?}");
        {
            let editor = state.active_bot().unwrap().editor.as_ref().unwrap();
            assert_eq!(editor.field, BotEditorField::Model);
            assert_eq!(editor.desired_provider, "opencode");
            assert_eq!(editor.desired_model, "claude-x");
            assert!(editor.search_filter.is_empty());
        }
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == crate::bot::BOT_UPDATE_METHOD
                    && params["execution"]["provider"] == "opencode"
                    && params["execution"]["model"] == "claude-x"
        ));
    }

    #[test]
    fn bot_wake_scope_keyboard_navigation_and_submission_in_setup_and_settings() {
        use crate::bot::{BOT_NOTIFICATIONS_LIST_METHOD, BOT_SETUP_METHOD, BOT_UPDATE_METHOD, BotWakeScope};
        use crate::state::{BotEditor, BotEditorField, BotPane};

        // Setup: Tab includes WakeScope only when !editing && host supports notifications.
        let mut state = bot_input_state();
        state
            .host_registry
            .ensure(LOCAL_HOST_ID)
            .capabilities
            .push(BOT_NOTIFICATIONS_LIST_METHOD.to_owned());
        let key = state.bot_catalog_cache_key(LOCAL_HOST_ID);
        state.bot_catalog_cache.providers.insert(
            key.clone(),
            vec![crate::client::protocol::ProviderInfo {
                provider: "codex".to_owned(),
                available: true,
                error: None,
            }],
        );
        state.bot_catalog_cache.models.entry(key).or_default().insert(
            "codex".to_owned(),
            vec![crate::client::protocol::ModelInfo {
                id: "gpt-5".to_owned(),
                label: "GPT-5".to_owned(),
                thinking_options: vec![],
                default_thinking_option_id: None,
            }],
        );
        if let Some(modal) = state.active_bot_mut() {
            modal.view = BotPane::Setup;
            modal.editor = Some(BotEditor {
                selector: crate::state::ModelSelectorState {
                    providers: vec![crate::client::protocol::ProviderInfo {
                        provider: "codex".to_owned(),
                        available: true,
                        error: None,
                    }],
                    models: vec![crate::client::protocol::ModelInfo {
                        id: "gpt-5".to_owned(),
                        label: "GPT-5".to_owned(),
                        thinking_options: vec![],
                        default_thinking_option_id: None,
                    }],
                    desired_provider: "codex".to_owned(),
                    desired_model: "gpt-5".to_owned(),
                    ..Default::default()
                },
                editing: false,
                field: BotEditorField::Search,
                ..Default::default()
            });
        }
        bot_key(&mut state, KeyCode::Tab);
        assert_eq!(
            state.active_bot().unwrap().editor.as_ref().unwrap().field,
            BotEditorField::WakeScope
        );
        bot_key(&mut state, KeyCode::Down);
        assert_eq!(
            state.active_bot().unwrap().editor.as_ref().unwrap().wake_scope,
            BotWakeScope::All
        );
        bot_key(&mut state, KeyCode::Char(' '));
        assert_eq!(
            state.active_bot().unwrap().editor.as_ref().unwrap().wake_scope,
            BotWakeScope::Own
        );
        bot_key(&mut state, KeyCode::Right);
        assert_eq!(
            state.active_bot().unwrap().editor.as_ref().unwrap().wake_scope,
            BotWakeScope::All
        );
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_SETUP_METHOD && params["wakeScope"] == "all"
        ));

        // Settings: w toggles directly; Tab focuses WakeScope for arrow/Space/Enter, Esc blurs first.
        let mut state = bot_input_state();
        state
            .host_registry
            .ensure(LOCAL_HOST_ID)
            .capabilities
            .push(BOT_NOTIFICATIONS_LIST_METHOD.to_owned());
        if let Some(modal) = state.active_bot_mut() {
            modal.view = BotPane::Settings;
            if let Some(bot) = modal.bot.as_mut() {
                bot.wake_scope = Some("own".to_owned());
            }
        }
        let actions = bot_key(&mut state, KeyCode::Char('w'));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_UPDATE_METHOD
                    && params == &serde_json::json!({"workspaceId": "w1", "wakeScope": "all"})
        ));
        state.active_bot_mut().unwrap().wake_scope_pending = None;

        bot_key(&mut state, KeyCode::Tab);
        assert!(state.active_bot().unwrap().wake_scope_focused);
        let actions = bot_key(&mut state, KeyCode::Down);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_UPDATE_METHOD && params["wakeScope"] == "all"
        ));
        state.active_bot_mut().unwrap().wake_scope_pending = None;
        if let Some(bot) = state.active_bot_mut().unwrap().bot.as_mut() {
            bot.wake_scope = Some("all".to_owned());
        }
        let actions = bot_key(&mut state, KeyCode::Char(' '));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_UPDATE_METHOD && params["wakeScope"] == "own"
        ));
        state.active_bot_mut().unwrap().wake_scope_pending = None;
        // First Esc exits focus (remains in Settings), second Esc returns to Chat.
        bot_key(&mut state, KeyCode::Esc);
        assert!(!state.active_bot().unwrap().wake_scope_focused);
        assert_eq!(state.active_bot().unwrap().view, BotPane::Settings);
        bot_key(&mut state, KeyCode::Esc);
        assert_eq!(state.active_bot().unwrap().view, BotPane::Chat);
    }

    #[test]
    fn paste_into_new_agent_prompt_only_when_prompt_focused() {
        let mut state = state_in_insert();
        let modal = NewAgentModal {
            focus: ModalFocus::Provider,
            ..Default::default()
        };
        state.modal = Some(Modal::NewAgent(modal));
        handle_paste(&mut state, "ignored");
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal expected");
        };
        assert_eq!(modal.prompt.text(), "");

        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.focus = ModalFocus::Prompt;
        }
        handle_paste(&mut state, "fix it\nthen test");
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal expected");
        };
        assert_eq!(modal.prompt.text(), "fix it\nthen test");

        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.focus = ModalFocus::Search;
        }
        handle_paste(&mut state, "claude\nx");
        let Some(Modal::NewAgent(modal)) = &state.modal else {
            panic!("new agent modal expected");
        };
        assert_eq!(modal.search_filter, "claudex");
    }

    #[test]
    fn paste_into_single_line_fields_drops_newlines_and_controls() {
        let mut state = state_in_insert();
        let mut modal = RenameAgentModal::default();
        modal.name.set_text("old");
        state.modal = Some(Modal::RenameAgent(modal));
        handle_paste(&mut state, "new\nname\u{1b}[31m");
        let Some(Modal::RenameAgent(modal)) = &state.modal else {
            panic!("rename modal expected");
        };
        // Escape (control) is dropped; the bracketed-paste content stays inert text.
        assert_eq!(modal.name.text(), "oldnewname[31m");
    }

    #[test]
    fn paste_into_picker_extends_filter_and_resets_selection() {
        let mut state = state_in_insert();
        state.modal = Some(Modal::Picker(PickerModal {
            kind: PickerKind::Model,
            agent_id: "agent-1".to_owned(),
            provider: "codex".to_owned(),
            current_id: None,
            title: "Model".to_owned(),
            options: Vec::new(),
            selected_idx: 3,
            loading: false,
            filter: "gp".to_owned(),
            error: None,
        }));
        handle_paste(&mut state, "t-5\n");
        let Some(Modal::Picker(modal)) = &state.modal else {
            panic!("picker modal expected");
        };
        assert_eq!(modal.filter, "gpt-5");
        assert_eq!(modal.selected_idx, 0);
    }

    #[test]
    fn subagent_picker_uses_jk_navigation_while_other_pickers_filter() {
        use crate::client::protocol::SelectOption;
        use crate::state::PickerKind;

        fn picker(kind: PickerKind, title: &str) -> PickerModal {
            PickerModal {
                kind,
                agent_id: "agent-1".to_owned(),
                provider: "codex".to_owned(),
                current_id: None,
                title: title.to_owned(),
                options: (0..15)
                    .map(|index| SelectOption {
                        id: format!("item-{index:02}"),
                        label: format!("item-{index:02}"),
                    })
                    .collect(),
                selected_idx: 0,
                loading: false,
                filter: String::new(),
                error: None,
            }
        }

        let mut state = state_in_insert();
        state.modal = Some(Modal::Picker(picker(
            PickerKind::Subagent {
                parent_agent_id: "parent".to_owned(),
            },
            "Subagents (15)",
        )));

        input_handle_key(&mut state, KeyCode::Char('j'));
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(modal)) if modal.selected_idx == 1 && modal.filter.is_empty()
        ));
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(modal)) if modal.selected_idx == 2 && modal.filter.is_empty()
        ));
        input_handle_key(&mut state, KeyCode::Char('k'));
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(modal)) if modal.selected_idx == 1 && modal.filter.is_empty()
        ));
        // Up/Down and PgUp/PgDn continue to work alongside j/k.
        input_handle_key(&mut state, KeyCode::Down);
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(modal)) if modal.selected_idx == 2
        ));
        input_handle_key(&mut state, KeyCode::Up);
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(modal)) if modal.selected_idx == 1
        ));
        input_handle_key(&mut state, KeyCode::PageDown);
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(modal)) if modal.selected_idx == 11
        ));
        input_handle_key(&mut state, KeyCode::PageUp);
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(modal)) if modal.selected_idx == 1
        ));
        // Other characters still filter and reset the selection.
        input_handle_key(&mut state, KeyCode::Char('x'));
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(modal)) if modal.filter == "x" && modal.selected_idx == 0
        ));

        // Model/Thinking/Mode pickers keep j/k as filter input.
        for kind in [PickerKind::Model, PickerKind::Thinking, PickerKind::Mode] {
            state.modal = Some(Modal::Picker(picker(kind, "Options")));
            input_handle_key(&mut state, KeyCode::Char('j'));
            input_handle_key(&mut state, KeyCode::Char('k'));
            assert!(matches!(
                &state.modal,
                Some(Modal::Picker(modal)) if modal.filter == "jk" && modal.selected_idx == 0
            ));
        }
    }

    fn bot_input_state() -> AppState {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotView};
        use crate::state::{BotModal, BotPane};

        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.workspaces = vec![crate::client::protocol::Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/bot".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.host_registry.set_capabilities(LOCAL_HOST_ID, crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect());
        state.bot_tabs.insert(
            "w1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "w1".to_owned(),
                workspace_title: "bot".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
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
                ..Default::default()
            },
        );
        state.selected_agent = Some(crate::state::bot_tab_id("w1"));
        state.sync_synthetic_agents();
        state.focus = Focus::Timeline;
        state
    }

    fn bot_key(state: &mut AppState, code: KeyCode) -> Vec<Action> {
        handle_key(state, KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn b_opens_current_workspace_bot_and_chat_typing_sends_message() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.workspaces = vec![crate::client::protocol::Workspace {
            id: "w1".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        state.host_registry.set_capabilities(LOCAL_HOST_ID, crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect());
        let actions = bot_key(&mut state, KeyCode::Char('b'));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "w1"
        ));
        assert!(matches!(state.active_bot(), Some(modal) if modal.loading));

        let mut state = bot_input_state();
        bot_key(&mut state, KeyCode::Char('i'));
        assert_eq!(state.mode, InputMode::Insert);
        for ch in "hello".chars() {
            bot_key(&mut state, KeyCode::Char(ch));
        }
        assert_eq!(state.composer.text(), "hello");
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == crate::bot::BOT_MESSAGE_SEND_METHOD
        ));
        // The next Enter is blocked while the send is pending; the shared
        // composer was already cleared when the send started.
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(actions.is_empty());
        let Some(modal) = state.active_bot() else {
            panic!("bot tab");
        };
        assert!(state.composer.is_empty());
        assert!(modal.pending);
        assert_eq!(state.mode, InputMode::Insert);
        // Pasting inserts text through the shared Agent Tab paste path.
        handle_paste(&mut state, " world");
        assert_eq!(state.composer.text(), " world");
        bot_key(&mut state, KeyCode::Esc);
        assert_eq!(state.mode, InputMode::Normal);
        bot_key(&mut state, KeyCode::Esc);
        assert!(
            state.is_bot_tab_active(),
            "Esc in Chat must not close the Bot tab"
        );
    }

    #[test]
    fn bot_settings_controls_trigger_editor_confirm_and_memory_actions() {
        let mut state = bot_input_state();
        // Open settings and enter model editor.
        bot_key(&mut state, KeyCode::Char('s'));
        let actions = bot_key(&mut state, KeyCode::Char('e'));
        assert!(
            actions
                .iter()
                .any(|action| action.rpc_method() == Some("provider.available.list.request"))
        );
        assert!(matches!(
            state.active_bot(),
            Some(modal)
                if modal.view == BotPane::Setup
                    && modal.editor.as_ref().is_some_and(|e| e.editing)
        ));
        // Esc returns to settings without closing.
        bot_key(&mut state, KeyCode::Esc);
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.view == BotPane::Settings
        ));
        // Remove confirmation and cancel/confirm.
        bot_key(&mut state, KeyCode::Char('d'));
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.view == BotPane::ConfirmRemove
        ));
        bot_key(&mut state, KeyCode::Esc);
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.view == BotPane::Settings
        ));
        bot_key(&mut state, KeyCode::Char('d'));
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == crate::bot::BOT_REMOVE_METHOD
        ));
        // Reset confirmation.
        state = bot_input_state();
        bot_key(&mut state, KeyCode::Char('s'));
        bot_key(&mut state, KeyCode::Char('R'));
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.view == BotPane::ConfirmReset
        ));
        bot_key(&mut state, KeyCode::Char('n'));
        // Pause toggles via Space; pending blocks repeat.
        let actions = bot_key(&mut state, KeyCode::Char(' '));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == crate::bot::BOT_PAUSE_METHOD
        ));
        // Memory editing with paste and save.
        if let Some(modal) = state.active_bot_mut() {
            modal.pending = false;
            modal.memory = Some(("old".to_owned(), "rev-1".to_owned()));
        }
        bot_key(&mut state, KeyCode::Char('m'));
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.view == BotPane::MemoryEdit
        ));
        assert!(matches!(
            state.active_bot(),
            Some(modal) if modal.memory_draft.text() == "old"
        ));
        handle_paste(&mut state, "\n+new");
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == crate::bot::BOT_MEMORY_UPDATE_METHOD
                    && params["expected"] == "rev-1"
                    && params["text"] == "old\n+new"
        ));
    }

    #[test]
    fn uppercase_b_opens_global_bot_directory_and_enter_opens_selected_bot() {
        use crate::bot::{BotExecution, BotStateKind, BotView};
        use crate::state::{BotDirectoryEntry, BotDirectoryState};

        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.workspaces = vec![
            crate::client::protocol::Workspace {
                id: "w1".to_owned(),
                workspace_directory: "/tmp/w1".to_owned(),
                ..Default::default()
            },
            crate::client::protocol::Workspace {
                id: "w2".to_owned(),
                workspace_directory: "/tmp/w2".to_owned(),
                ..Default::default()
            },
        ];
        state.host_registry.set_capabilities(LOCAL_HOST_ID, crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect());
        let bot = |workspace_id: &str| BotView {
            workspace_id: workspace_id.to_owned(),
            execution: BotExecution {
                provider: "codex".to_owned(),
                model: Some("gpt-5".to_owned()),
                ..Default::default()
            },
            builtin_channel_id: format!("chan-{workspace_id}"),
            state: BotStateKind::Active,
            ..Default::default()
        };
        state.focus = Focus::Sidebar;
        state.sidebar_panel = SidebarPanel::BotDirectory(BotDirectoryState {
            rows: vec![
                BotDirectoryEntry {
                    host_label: "Local".to_owned(),
                    workspace_id: "w1".to_owned(),
                    workspace_title: "workspace-1".to_owned(),
                    bot: bot("w1"),
                    ..Default::default()
                },
                BotDirectoryEntry {
                    host_label: "Local".to_owned(),
                    workspace_id: "w2".to_owned(),
                    workspace_title: "workspace-2".to_owned(),
                    bot: bot("w2"),
                    ..Default::default()
                },
            ],
            selected: 0,
            loading: false,
            loaded: true,
            ..Default::default()
        });
        bot_key(&mut state, KeyCode::Char('j'));
        let actions = bot_key(&mut state, KeyCode::Enter);
        assert!(matches!(state.active_bot(), Some(modal) if modal.workspace_id == "w2"));
        assert_eq!(state.focus, Focus::Timeline);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "w2"
        )));

        // B again closes the sidebar Bot directory.
        let actions = bot_key(&mut state, KeyCode::Char('B'));
        assert!(actions.is_empty());
        assert!(!state.is_bot_directory_open());

        // B from hidden sidebar opens the directory, reveals sidebar, focuses it, and requests bots.
        state.sidebar_visible = false;
        let actions = bot_key(&mut state, KeyCode::Char('B'));
        assert!(state.modal.is_none());
        assert!(state.is_bot_directory_open());
        assert!(state.sidebar_visible);
        assert_eq!(state.focus, Focus::Sidebar);
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "w1"
        )));

        // r while focused in sidebar Bot directory refreshes it.
        let refresh = bot_key(&mut state, KeyCode::Char('r'));
        assert!(refresh.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "w1"
        )));

        // Esc closes the sidebar Bot directory and restores workspaces.
        bot_key(&mut state, KeyCode::Esc);
        assert!(!state.is_bot_directory_open());
    }

    fn input_agent(id: &str, workspace_id: &str) -> crate::client::protocol::AgentSnapshot {
        crate::client::protocol::AgentSnapshot {
            id: id.to_owned(),
            provider: "codex".to_owned(),
            workspace_id: Some(workspace_id.to_owned()),
            status: "idle".to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn bot_chat_c_opens_subagent_picker_while_settings_c_still_returns_to_chat() {
        let mut state = bot_input_state();
        state.agents = vec![input_agent("a1", "w1")];
        let bot_tab = crate::state::bot_tab_id("w1");
        state.focus = Focus::Timeline;
        {
            let modal = state.active_bot_mut().unwrap();
            let conversation = modal.conversation.as_mut().unwrap();
            conversation.session_agent_id = Some("bot-session".to_owned());
            modal.turns.push(crate::bot::BotTurn {
                id: "turn-1".to_owned(),
                conversation_id: "conv-1".to_owned(),
                sequence: 1,
                generation: 0,
                status: "running".to_owned(),
                created_at: "2026-12-20T10:00:00Z".to_owned(),
                ..Default::default()
            });
        }
        // c works from Timeline focus in Bot Chat and lists the hidden session,
        // which is absent from agent.list (state.agents).
        let actions = bot_key(&mut state, KeyCode::Char('c'));
        assert!(actions.is_empty());
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(matches!(
                    &picker.kind,
                    crate::state::PickerKind::Subagent { parent_agent_id }
                        if *parent_agent_id == bot_tab
                ));
                assert_eq!(picker.options[0].id, "bot-session");
            }
            other => panic!("expected subagent picker, got {other:?}"),
        }
        bot_key(&mut state, KeyCode::Esc);
        assert!(state.modal.is_none());
        assert!(state.is_bot_tab_active());

        // Sidebar focus still routes c to the Bot Chat subagent action.
        state.focus = Focus::Sidebar;
        let actions = bot_key(&mut state, KeyCode::Char('c'));
        assert!(actions.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.options[0].id == "bot-session"
        ));
        bot_key(&mut state, KeyCode::Esc);

        // Typing mode keeps c as a literal character (same as Agent Insert).
        bot_key(&mut state, KeyCode::Char('i'));
        assert_eq!(state.mode, InputMode::Insert);
        bot_key(&mut state, KeyCode::Char('c'));
        assert!(state.modal.is_none());
        assert_eq!(state.composer.text(), "c");
        bot_key(&mut state, KeyCode::Esc);

        // In Settings, c keeps its Bot subview meaning (back to Chat).
        bot_key(&mut state, KeyCode::Char('s'));
        assert_eq!(state.active_bot().unwrap().view, BotPane::Settings);
        bot_key(&mut state, KeyCode::Char('c'));
        assert_eq!(state.active_bot().unwrap().view, BotPane::Chat);
        assert!(state.modal.is_none());
    }

    #[test]
    fn bot_tab_shortcuts_switch_tabs_preserve_state_and_ctrl_w_is_view_only() {
        let mut state = bot_input_state();
        state.agents = vec![input_agent("a1", "w1"), input_agent("a2", "w1")];
        state.focus = Focus::Timeline;
        {
            let modal = state.active_bot_mut().unwrap();
            modal.scroll = 5;
            modal.follow = false;
        }
        state.composer.set_text("keep me");
        state.mode = InputMode::Insert;
        bot_key(&mut state, KeyCode::Esc);
        assert_eq!(state.mode, InputMode::Normal);

        // l from the Bot tab wraps to the first Agent tab; h goes back.
        bot_key(&mut state, KeyCode::Char('l'));
        assert!(!state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        bot_key(&mut state, KeyCode::Char('h'));
        assert!(state.is_bot_tab_active());
        assert_eq!(state.composer.text(), "keep me");

        // 1-9 selects Agent tabs then the Bot tab.
        bot_key(&mut state, KeyCode::Char('1'));
        assert_eq!(state.selected_agent.as_deref(), Some("a1"));
        bot_key(&mut state, KeyCode::Char('2'));
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        bot_key(&mut state, KeyCode::Char('3'));
        assert!(state.is_bot_tab_active());
        let modal = state.active_bot().unwrap();
        assert_eq!(state.composer.text(), "keep me");
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(modal.scroll, 5);
        assert!(!modal.follow);

        // Pressing b again jumps to the existing Bot tab without resetting state.
        bot_key(&mut state, KeyCode::Char('2'));
        assert_eq!(state.selected_agent.as_deref(), Some("a2"));
        let actions = bot_key(&mut state, KeyCode::Char('b'));
        assert!(actions.is_empty());
        assert!(state.is_bot_tab_active());
        assert_eq!(state.composer.text(), "keep me");

        // Ctrl+W closes only the Bot tab view and returns to an Agent tab.
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL),
        );
        assert!(
            !actions.iter().any(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, .. }) if method == crate::bot::BOT_REMOVE_METHOD
            )),
            "Ctrl+W must not remove the Bot: {actions:?}"
        );
        assert!(!state.has_bot_tab("w1"));
        assert!(!state.is_bot_tab_active());
        assert!(state.selected_agent.is_some());
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(state.focus, Focus::Timeline);
    }

    #[test]
    fn bot_typing_and_subviews_own_keys_without_switching_tabs() {
        let mut state = bot_input_state();
        state.agents = vec![input_agent("a1", "w1"), input_agent("a2", "w1")];
        let bot_tab = crate::state::bot_tab_id("w1");
        state.focus = Focus::Timeline;
        state.mode = InputMode::Insert;

        // Insert owns h/l/1-9 as text input.
        bot_key(&mut state, KeyCode::Char('h'));
        bot_key(&mut state, KeyCode::Char('l'));
        bot_key(&mut state, KeyCode::Char('1'));
        assert!(state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        assert_eq!(state.composer.text(), "hl1");
        bot_key(&mut state, KeyCode::Esc);

        // Settings owns keys; l/1 must not switch tabs.
        bot_key(&mut state, KeyCode::Char('s'));
        assert_eq!(state.active_bot().unwrap().view, BotPane::Settings);
        bot_key(&mut state, KeyCode::Char('l'));
        bot_key(&mut state, KeyCode::Char('1'));
        assert!(state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        assert_eq!(state.active_bot().unwrap().view, BotPane::Settings);

        // Model editor (Setup editing) owns keys; digits/letters do not switch.
        let _ = bot_key(&mut state, KeyCode::Char('e'));
        assert_eq!(state.active_bot().unwrap().view, BotPane::Setup);
        assert!(state.active_bot().unwrap().editor.as_ref().unwrap().editing);
        bot_key(&mut state, KeyCode::Char('1'));
        bot_key(&mut state, KeyCode::Char('l'));
        assert!(state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        bot_key(&mut state, KeyCode::Esc);
        assert_eq!(state.active_bot().unwrap().view, BotPane::Settings);

        // Memory editor owns keys as text edits.
        if let Some(modal) = state.active_bot_mut() {
            modal.memory = Some(("old".to_owned(), "rev-1".to_owned()));
        }
        bot_key(&mut state, KeyCode::Char('m'));
        assert_eq!(state.active_bot().unwrap().view, BotPane::MemoryEdit);
        bot_key(&mut state, KeyCode::Char('h'));
        bot_key(&mut state, KeyCode::Char('l'));
        assert!(state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some(bot_tab.as_str()));
        assert_eq!(state.active_bot().unwrap().memory_draft.text(), "oldhl");
    }

    #[test]
    fn bot_chat_with_sidebar_focus_switches_workspace_with_j_and_k() {
        let mut state = bot_input_state();
        state.workspaces.push(crate::client::protocol::Workspace {
            id: "w2".to_owned(),
            workspace_directory: "/tmp/w2".to_owned(),
            ..Default::default()
        });
        state.agents = vec![input_agent("a1", "w1"), input_agent("a2", "w2")];
        state.focus = Focus::Timeline;

        // Tab moves focus to Sidebar; j switches workspace and leaves Bot view.
        bot_key(&mut state, KeyCode::Tab);
        assert_eq!(state.focus, Focus::Sidebar);
        bot_key(&mut state, KeyCode::Char('j'));
        let other_workspace = state.selected_workspace.clone().expect("workspace");
        assert_ne!(other_workspace, "w1");
        assert!(!state.is_bot_tab_active());

        // Open that workspace's Bot tab, focus Sidebar, and k switches back.
        let _ = bot_key(&mut state, KeyCode::Char('b'));
        assert!(state.is_bot_tab_active());
        bot_key(&mut state, KeyCode::Tab);
        assert_eq!(state.focus, Focus::Sidebar);
        bot_key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.selected_workspace.as_deref(), Some("w1"));
        assert!(!state.is_bot_tab_active());
        assert!(state.has_bot_tab("w1"));
    }

    fn state_with_pending_permission() -> AppState {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.workspaces = vec![crate::client::protocol::Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        }];
        state.selected_workspace = Some("w1".to_owned());
        let mut agent = input_agent("a1", "w1");
        agent.pending_permissions = vec![
            crate::client::protocol::PendingPermission::from_value(&serde_json::json!({
                "id": "perm-1", "provider": "codex", "name": "bash", "kind": "tool",
                "actions": [
                    {"id": "deny", "label": "Deny", "behavior": "deny",
                     "variant": "danger", "intent": "dismiss"},
                    {"id": "allow", "label": "Allow once", "behavior": "allow",
                     "variant": "primary"}
                ]
            }))
            .expect("permission"),
        ];
        state.agents = vec![agent];
        state.selected_agent = Some("a1".to_owned());
        state.focus = Focus::Timeline;
        state
    }

    #[test]
    fn agent_tab_y_and_d_resolve_pending_permission_in_normal_mode() {
        let mut state = state_with_pending_permission();
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.permission.resolve.request"
                    && params["response"]["behavior"] == "allow"
                    && params["response"]["selectedActionId"] == "allow"
        ));
        let actions = input_handle_key(&mut state, KeyCode::Char('d'));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.permission.resolve.request"
                    && params["response"]["behavior"] == "deny"
                    && params["response"]["selectedActionId"] == "deny"
        ));

        // Same shortcuts work with focus on the sidebar.
        state.focus = Focus::Sidebar;
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.permission.resolve.request"
                    && params["response"]["behavior"] == "allow"
        ));
    }

    #[test]
    fn agent_tab_y_and_d_do_not_conflict_with_text_input() {
        let mut state = state_with_pending_permission();
        state.mode = InputMode::Insert;
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        let actions = input_handle_key(&mut state, KeyCode::Char('d'));
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "yd");
        assert_eq!(state.total_pending_permissions(), 1);

        // Modal input keeps its own handling; y/d do not resolve behind it.
        state.mode = InputMode::Normal;
        state.modal = Some(Modal::RenameAgent(RenameAgentModal::default()));
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        state.modal = None;

        // y/d do not resolve an Agent Tab permission while the Bot Tab is active.
        state = state_with_pending_permission();
        state.host_registry.set_capabilities(LOCAL_HOST_ID, crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect());
        let _ = bot_key(&mut state, KeyCode::Char('b'));
        assert!(state.is_bot_tab_active());
        let actions = bot_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        let actions = bot_key(&mut state, KeyCode::Char('d'));
        assert!(actions.is_empty());
        assert_eq!(state.total_pending_permissions(), 1);
    }

    fn state_awaiting_confirmation() -> AppState {
        let mut state = state_with_pending_permission();
        state.agents[0].pending_permissions.clear();
        state.agents[0].requires_attention = false;
        state.agents[0].attention_reason = None;
        state.agents[0].status = "idle".to_owned();
        state
    }

    #[test]
    fn agent_tab_y_and_d_quick_reply_when_waiting_for_confirmation() {
        let mut state = state_awaiting_confirmation();
        state.composer.set_text("draft keeps");
        assert!(state.current_agent_awaiting_confirmation());

        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.message.send.request"
                    && params["agentId"] == "a1"
                    && params["text"] == "yes, continue"
                    && params.get("activeTurnBehavior").is_none()
                    && params.get("images").is_none()
                    && params.get("attachments").is_none()
        ));
        assert_eq!(state.composer.text(), "draft keeps");
        assert_eq!(state.status_message, "Sending message…");

        let actions = input_handle_key(&mut state, KeyCode::Char('d'));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.message.send.request"
                    && params["agentId"] == "a1"
                    && params["text"] == "no, deny"
        ));
        assert_eq!(state.composer.text(), "draft keeps");

        // Works with sidebar focus too; running agents do not accept quick replies.
        state.focus = Focus::Sidebar;
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.message.send.request" && params["text"] == "yes, continue"
        ));
        state.agents[0].status = "running".to_owned();
        assert!(!state.current_agent_awaiting_confirmation());
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        assert_eq!(state.status_message, "Agent is still running");
    }

    #[test]
    fn agent_tab_quick_reply_does_not_conflict_with_text_input_or_modals() {
        let mut state = state_awaiting_confirmation();
        state.mode = InputMode::Insert;
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        let actions = input_handle_key(&mut state, KeyCode::Char('d'));
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "yd");

        state.mode = InputMode::Normal;
        state.modal = Some(Modal::RenameAgent(RenameAgentModal::default()));
        let actions = input_handle_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        state.modal = None;

        state.host_registry.set_capabilities(LOCAL_HOST_ID, crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect());
        let _ = bot_key(&mut state, KeyCode::Char('b'));
        assert!(state.is_bot_tab_active());
        let actions = bot_key(&mut state, KeyCode::Char('y'));
        assert!(actions.is_empty());
        let actions = bot_key(&mut state, KeyCode::Char('d'));
        assert!(actions.is_empty());
    }

    #[test]
    fn page_keys_scroll_timeline_with_clamp_and_jk_still_work() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.selected_agent = Some("a1".to_owned());
        state.focus = Focus::Timeline;
        {
            let view = state.view_mut("a1");
            view.height = 11; // page step = height - 1 = 10
            view.total_lines = 100;
            view.scroll = 50;
            view.follow = false;
        }
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.timeline_views["a1"].scroll, 60);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.timeline_views["a1"].scroll, 50);

        for _ in 0..10 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert_eq!(state.timeline_views["a1"].scroll, 89);
        assert!(state.timeline_views["a1"].follow);
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.timeline_views["a1"].scroll, 89);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.timeline_views["a1"].scroll, 79);
        assert!(!state.timeline_views["a1"].follow);

        // j/k still scroll one line.
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.timeline_views["a1"].scroll, 80);
        input_handle_key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.timeline_views["a1"].scroll, 79);

        for _ in 0..20 {
            input_handle_key(&mut state, KeyCode::PageUp);
        }
        assert_eq!(state.timeline_views["a1"].scroll, 0);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.timeline_views["a1"].scroll, 0);
    }

    #[test]
    fn page_keys_move_sidebar_workspace_selection_without_wrapping() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        for index in 0..25 {
            state.workspaces.push(crate::client::protocol::Workspace {
                id: format!("w{index:02}"),
                name: format!("ws-{index:02}"),
                workspace_directory: format!("/tmp/ws-{index:02}"),
                status: "done".to_owned(),
                ..Default::default()
            });
        }
        state.focus = Focus::Sidebar;
        state.mode = InputMode::Normal;
        let ids = state.ordered_workspace_ids();
        assert!(ids.len() >= 25, "ordered ids: {ids:?}");
        let first = ids[0].clone();
        state.selected_workspace = Some(first);
        let expected_at = |state: &AppState, ids: &[String], index: usize| {
            assert_eq!(
                state.selected_workspace.as_deref(),
                Some(ids[index.min(ids.len() - 1)].as_str())
            );
        };

        input_handle_key(&mut state, KeyCode::PageDown);
        expected_at(&state, &ids, 10);
        input_handle_key(&mut state, KeyCode::PageDown);
        expected_at(&state, &ids, 20);
        for _ in 0..5 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        expected_at(&state, &ids, ids.len() - 1);
        input_handle_key(&mut state, KeyCode::PageUp);
        expected_at(&state, &ids, ids.len() - 11);

        let before = state.selected_workspace.clone();
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert_ne!(state.selected_workspace, before, "j still moves selection");
    }

    #[test]
    fn page_keys_scroll_file_tab_help_usage_and_online_modal() {
        use crate::state::{FileTabState, OnlineModal, UsageModal};

        let mut state = AppState::new("ws://example.invalid".to_owned());
        let mut tab = FileTabState::new(
            "w1".to_owned(),
            "local".to_owned(),
            "/tmp".to_owned(),
            "big.txt".to_owned(),
            false,
        );
        tab.max_scroll_y = 200;
        tab.viewport_height = 20; // page step = 18
        let tab_id = tab.id.clone();
        state.file_tabs.insert(tab_id.clone(), tab);
        state.selected_agent = Some(tab_id.clone());
        state.focus = Focus::Timeline;
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 18);
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 36);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 18);
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 19);
        input_handle_key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 18);
        for _ in 0..20 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 200);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.active_file_tab().unwrap().scroll_y, 182);

        // Help modal scrolls by line/page/home/end and clamps at the top.
        state.selected_agent = None;
        state.help_scroll = 0;
        state.help_page_rows = 0;
        state.modal = Some(Modal::Help);
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.help_scroll, PAGE_SCROLL_LINES as u16);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.help_scroll, 0);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.help_scroll, 0);
        input_handle_key(&mut state, KeyCode::Down);
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.help_scroll, 2);
        input_handle_key(&mut state, KeyCode::Up);
        input_handle_key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.help_scroll, 0);
        input_handle_key(&mut state, KeyCode::End);
        assert_eq!(state.help_scroll, u16::MAX);
        input_handle_key(&mut state, KeyCode::Char('g'));
        assert_eq!(state.help_scroll, 0);
        input_handle_key(&mut state, KeyCode::Char('G'));
        assert_eq!(state.help_scroll, u16::MAX);
        input_handle_key(&mut state, KeyCode::Home);
        assert_eq!(state.help_scroll, 0);
        // Short terminals cap PageDown to the visible Help body rows.
        state.help_page_rows = 5;
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.help_scroll, 5);
        input_handle_key(&mut state, KeyCode::Esc);
        assert!(state.modal.is_none());
        assert_eq!(state.help_scroll, 0);
        assert_eq!(state.help_page_rows, 0);

        // Usage modal scrolls by page; PageUp saturates at 0.
        state.modal = Some(Modal::Usage(UsageModal::default()));
        input_handle_key(&mut state, KeyCode::PageDown);
        let scroll = match &state.modal {
            Some(Modal::Usage(modal)) => modal.scroll,
            _ => panic!("usage modal"),
        };
        assert_eq!(scroll, PAGE_SCROLL_LINES as u16);
        input_handle_key(&mut state, KeyCode::PageUp);
        input_handle_key(&mut state, KeyCode::PageUp);
        let scroll = match &state.modal {
            Some(Modal::Usage(modal)) => modal.scroll,
            _ => panic!("usage modal"),
        };
        assert_eq!(scroll, 0);

        // Online modal scrolls its body (e.g. long logged-in host list).
        state.modal = Some(Modal::Online(OnlineModal::default()));
        input_handle_key(&mut state, KeyCode::PageDown);
        let scroll = match &state.modal {
            Some(Modal::Online(modal)) => modal.scroll,
            _ => panic!("online modal"),
        };
        assert_eq!(scroll, PAGE_SCROLL_LINES as u16);
        input_handle_key(&mut state, KeyCode::PageUp);
        let scroll = match &state.modal {
            Some(Modal::Online(modal)) => modal.scroll,
            _ => panic!("online modal"),
        };
        assert_eq!(scroll, 0);
    }

    #[test]
    fn help_modal_wheel_scrolls_and_click_closes() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.modal = Some(Modal::Help);
        state.help_scroll = 0;
        state.help_page_rows = 0;
        let wheel = |kind| MouseEvent {
            kind,
            column: 20,
            row: 5,
            modifiers: KeyModifiers::NONE,
        };
        let _ = handle_mouse(&mut state, wheel(MouseEventKind::ScrollDown));
        assert_eq!(state.help_scroll, 3);
        let _ = handle_mouse(&mut state, wheel(MouseEventKind::ScrollDown));
        assert_eq!(state.help_scroll, 6);
        let _ = handle_mouse(&mut state, wheel(MouseEventKind::ScrollUp));
        assert_eq!(state.help_scroll, 3);
        let _ = handle_mouse(&mut state, wheel(MouseEventKind::ScrollUp));
        let _ = handle_mouse(&mut state, wheel(MouseEventKind::ScrollUp));
        assert_eq!(state.help_scroll, 0);
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 20,
            row: 5,
            modifiers: KeyModifiers::NONE,
        };
        let _ = handle_mouse(&mut state, click);
        assert!(state.modal.is_none());
    }

    #[test]
    fn page_keys_move_history_bot_directory_schedules_and_command_center_and_picker() {
        use crate::client::protocol::{AgentSnapshot, SelectOption};
        use crate::history::HistoryEntry;
        use crate::schedules::ScheduleSummary;
        use crate::state::{
            BotDirectoryEntry, BotDirectoryState, HistoryModal, ScheduleDetailState,
            ScheduleFormState, SchedulesModal, SchedulesView, UsageModal,
        };
        use serde_json::json;

        // History list (left sidebar).
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.sidebar_visible = true;
        state.focus = Focus::Sidebar;
        let entries: Vec<HistoryEntry> = (0..25)
            .map(|index| HistoryEntry {
                host_id: "local".to_owned(),
                agent: AgentSnapshot {
                    id: format!("h{index:02}"),
                    status: "idle".to_owned(),
                    ..Default::default()
                },
                placement: Default::default(),
            })
            .collect();
        state.sidebar_panel = SidebarPanel::History(Box::new(HistoryModal {
            entries,
            ..Default::default()
        }));
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.history_panel().unwrap().selected, 10);
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.history_panel().unwrap().selected, 20);
        for _ in 0..3 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert_eq!(state.history_panel().unwrap().selected, 24);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.history_panel().unwrap().selected, 14);
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.history_panel().unwrap().selected, 15);
        input_handle_key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.history_panel().unwrap().selected, 14);
        state.sidebar_panel = SidebarPanel::Workspaces;

        // Global Bot directory (left sidebar).
        state.sidebar_panel = SidebarPanel::BotDirectory(BotDirectoryState {
            rows: (0..25)
                .map(|index| BotDirectoryEntry {
                    host_label: "Local".to_owned(),
                    workspace_id: format!("w{index:02}"),
                    workspace_title: format!("ws-{index:02}"),
                    bot: Default::default(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.bot_directory().unwrap().selected, 10);
        for _ in 0..3 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert_eq!(state.bot_directory().unwrap().selected, 24);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.bot_directory().unwrap().selected, 14);
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.bot_directory().unwrap().selected, 15);
        state.sidebar_panel = SidebarPanel::Workspaces;

        // Schedules list, detail, and form.
        let schedule_entry = |index: usize| {
            let mut schedule = ScheduleSummary::from_value(&json!({
                "id": format!("s{index:02}"),
                "workspaceId": "w1",
                "name": format!("schedule-{index:02}"),
                "prompt": "run it",
                "cadence": {"type": "cron", "expression": "0 9 * * *"},
                "target": {"type": "new-agent", "config": {"provider": "codex"}},
                "status": "active",
                "createdAt": "2026-12-19T10:00:00Z",
                "updatedAt": "2026-12-19T10:00:00Z",
                "nextRunAt": "2099-12-20T01:00:00Z"
            }))
            .expect("schedule");
            schedule.host_id = "local".to_owned();
            schedule
        };
        state.sidebar_panel = SidebarPanel::Schedules(Box::new(SchedulesModal {
            entries: (0..25).map(schedule_entry).collect(),
            view: SchedulesView::List,
            ..Default::default()
        }));
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.schedules_panel().unwrap().selected, 10);
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.schedules_panel().unwrap().selected, 20);
        for _ in 0..3 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert_eq!(state.schedules_panel().unwrap().selected, 24);
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.schedules_panel().unwrap().selected, 14);

        state.sidebar_panel = SidebarPanel::Schedules(Box::new(SchedulesModal {
            view: SchedulesView::Detail,
            detail: Some(ScheduleDetailState::default()),
            ..Default::default()
        }));
        input_handle_key(&mut state, KeyCode::PageDown);
        assert_eq!(
            state
                .schedules_panel()
                .unwrap()
                .detail
                .as_ref()
                .unwrap()
                .scroll,
            10
        );
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(
            state
                .schedules_panel()
                .unwrap()
                .detail
                .as_ref()
                .unwrap()
                .scroll,
            0
        );

        state.sidebar_panel = SidebarPanel::Schedules(Box::new(SchedulesModal {
            view: SchedulesView::Form,
            form: Some(ScheduleFormState::default()),
            ..Default::default()
        }));
        input_handle_key(&mut state, KeyCode::PageDown);
        {
            let form = state
                .schedules_panel()
                .unwrap()
                .form
                .as_ref()
                .unwrap();
            assert_eq!(form.scroll, 10);
            assert!(form.manual_scroll);
        }
        input_handle_key(&mut state, KeyCode::PageUp);
        assert_eq!(
            state
                .schedules_panel()
                .unwrap()
                .form
                .as_ref()
                .unwrap()
                .scroll,
            0
        );
        input_handle_key(&mut state, KeyCode::Tab);
        assert!(
            !state
                .schedules_panel()
                .unwrap()
                .form
                .as_ref()
                .unwrap()
                .manual_scroll,
            "cycling fields resumes focus-following scroll"
        );
        state.sidebar_panel = SidebarPanel::Workspaces;

        // Command Center result list: PageUp/PageDown clamps without wrapping.
        for index in 0..6 {
            state.workspaces.push(crate::client::protocol::Workspace {
                id: format!("cmd-w{index}"),
                name: format!("cmd-ws-{index}"),
                workspace_directory: format!("/tmp/cmd-ws-{index}"),
                status: "done".to_owned(),
                ..Default::default()
            });
            state.agents.push(input_agent(
                &format!("cmd-a{index}"),
                &format!("cmd-w{index}"),
            ));
        }
        state.modal = Some(Modal::CommandCenter(Box::default()));
        let items_len = state.command_center_flat_items().len();
        assert!(items_len > 10, "items: {items_len}");
        input_handle_key(&mut state, KeyCode::PageDown);
        let selected = state
            .command_center_selected_index(&state.command_center_flat_items())
            .unwrap();
        assert_eq!(selected, 10);
        for _ in 0..10 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        let selected = state
            .command_center_selected_index(&state.command_center_flat_items())
            .unwrap();
        assert_eq!(selected, items_len - 1);
        input_handle_key(&mut state, KeyCode::PageUp);
        let selected = state
            .command_center_selected_index(&state.command_center_flat_items())
            .unwrap();
        assert_eq!(selected, items_len.saturating_sub(11));

        // Picker list: PageUp/PageDown clamps; Up/Down still wrap as before.
        state.modal = Some(Modal::Picker(PickerModal {
            kind: PickerKind::Model,
            agent_id: "a1".to_owned(),
            provider: "codex".to_owned(),
            current_id: None,
            title: "Model".to_owned(),
            options: (0..25)
                .map(|index| SelectOption {
                    id: format!("m{index:02}"),
                    label: format!("model-{index:02}"),
                })
                .collect(),
            selected_idx: 0,
            loading: false,
            filter: String::new(),
            error: None,
        }));
        input_handle_key(&mut state, KeyCode::PageDown);
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.selected_idx == 10
        ));
        for _ in 0..3 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.selected_idx == 24
        ));
        input_handle_key(&mut state, KeyCode::PageUp);
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.selected_idx == 14
        ));
        input_handle_key(&mut state, KeyCode::Down);
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.selected_idx == 15
        ));
        input_handle_key(&mut state, KeyCode::Up);
        assert!(matches!(
            &state.modal,
            Some(Modal::Picker(picker)) if picker.selected_idx == 14
        ));
        // Usage modal page clamp while a modal is open.
        state.modal = Some(Modal::Usage(UsageModal::default()));
        input_handle_key(&mut state, KeyCode::PageDown);
        assert!(matches!(
            &state.modal,
            Some(Modal::Usage(modal)) if modal.scroll == 10
        ));
    }

    #[test]
    fn page_keys_move_new_agent_lists_and_bot_subviews() {
        use crate::client::protocol::{ModelInfo, ProviderInfo};
        use crate::state::{BotEditor, BotEditorField, NewAgentModal};

        let mut state = AppState::new("ws://example.invalid".to_owned());
        let providers: Vec<ProviderInfo> = (0..25)
            .map(|index| ProviderInfo {
                provider: format!("p{index:02}"),
                available: true,
                error: None,
            })
            .collect();
        let models: Vec<ModelInfo> = (0..25)
            .map(|index| ModelInfo {
                id: format!("m{index:02}"),
                label: format!("model-{index:02}"),
                thinking_options: vec![],
                default_thinking_option_id: None,
            })
            .collect();
        for provider in &providers {
            state
                .provider_models_cache
                .insert(provider.provider.clone(), models.clone());
        }
        let mut modal = NewAgentModal {
            selector: crate::state::ModelSelectorState {
                providers: providers.clone(),
                models: models.clone(),
                ..Default::default()
            },
            focus: ModalFocus::Provider,
            ..Default::default()
        };
        modal.desired_provider = providers[0].provider.clone();
        state.modal = Some(Modal::NewAgent(modal));

        // Provider list.
        input_handle_key(&mut state, KeyCode::PageDown);
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.provider_idx == 10
        ));
        for _ in 0..3 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.provider_idx == 24
        ));
        input_handle_key(&mut state, KeyCode::PageUp);
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.provider_idx == 14
        ));
        input_handle_key(&mut state, KeyCode::Char('j'));
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.provider_idx == 15
        ));
        input_handle_key(&mut state, KeyCode::Char('k'));
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.provider_idx == 14
        ));

        // Model list.
        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.focus = ModalFocus::Model;
            modal.models = models.clone();
            modal.model_idx = 0;
        }
        input_handle_key(&mut state, KeyCode::PageDown);
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.model_idx == 10
        ));
        for _ in 0..3 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.model_idx == 24
        ));
        input_handle_key(&mut state, KeyCode::PageUp);
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.model_idx == 14
        ));

        // Global model search results (one provider so there are 25 matches).
        if let Some(Modal::NewAgent(modal)) = &mut state.modal {
            modal.providers = vec![providers[0].clone()];
            modal.focus = ModalFocus::Search;
            modal.search_idx = 0;
            modal.search_filter.clear();
        }
        input_handle_key(&mut state, KeyCode::PageDown);
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.search_idx == 10
        ));
        for _ in 0..10 {
            input_handle_key(&mut state, KeyCode::PageDown);
        }
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.search_idx == 24
        ));
        input_handle_key(&mut state, KeyCode::PageUp);
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.search_idx == 14
        ));

        // Bot Chat / Settings / Setup / MemoryEdit scrolling.
        let mut state = bot_input_state();
        state.focus = Focus::Timeline;
        if let Some(modal) = state.active_bot_mut() {
            modal.scroll = 20;
            modal.follow = false;
        }
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.active_bot().unwrap().scroll, 30);
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.active_bot().unwrap().scroll, 20);
        bot_key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.active_bot().unwrap().scroll, 21);
        bot_key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.active_bot().unwrap().scroll, 20);

        let _ = state.open_bot_settings();
        if let Some(modal) = state.active_bot_mut() {
            modal.scroll = 5;
        }
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.active_bot().unwrap().scroll, 15);
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.active_bot().unwrap().scroll, 5);

        if let Some(modal) = state.active_bot_mut() {
            modal.view = BotPane::Setup;
            modal.editor = Some(BotEditor {
                selector: crate::state::ModelSelectorState {
                    providers: providers.clone(),
                    provider_idx: 0,
                    desired_provider: providers[0].provider.clone(),
                    models: models.clone(),
                    model_idx: 0,
                    ..Default::default()
                },
                field: BotEditorField::Provider,
                ..Default::default()
            });
        }
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .provider_idx,
            10
        );
        for _ in 0..3 {
            bot_key(&mut state, KeyCode::PageDown);
        }
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .provider_idx,
            24
        );
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .provider_idx,
            14
        );
        bot_key(&mut state, KeyCode::Char('j'));
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .provider_idx,
            15
        );
        if let Some(modal) = state.active_bot_mut()
            && let Some(editor) = &mut modal.editor
        {
            editor.field = BotEditorField::Model;
            editor.models = models.clone();
            editor.model_idx = 0;
        }
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .model_idx,
            10
        );
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .model_idx,
            0
        );

        // Memory editor scroll uses the shared bot scroll state.
        if let Some(modal) = state.active_bot_mut() {
            modal.view = BotPane::MemoryEdit;
            modal.scroll = 30;
            modal.follow = false;
        }
        bot_key(&mut state, KeyCode::PageDown);
        assert_eq!(state.active_bot().unwrap().scroll, 40);
        bot_key(&mut state, KeyCode::PageUp);
        assert_eq!(state.active_bot().unwrap().scroll, 30);
    }

    #[test]
    fn context_usage_modal_shortcut_close_and_switch_to_account_usage() {
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        // No agent selected -> status hint, modal stays closed.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.status_message, "No agent selected");

        // Receive agent with lastUsage via agent.update and open with C.
        state.workspaces.push(crate::client::protocol::Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.on_event(
            "agent.update",
            &serde_json::json!({
                "kind": "upsert",
                "agent": {
                    "id": "a1",
                    "provider": "claude",
                    "workspaceId": "w1",
                    "status": "idle",
                    "title": "ctx-agent",
                    "lastUsage": {
                        "contextWindowUsedTokens": 100000,
                        "contextWindowMaxTokens": 200000,
                        "totalCostUsd": 0.25
                    }
                }
            }),
        );
        assert_eq!(
            state
                .current_agent()
                .and_then(|a| a.last_usage.as_ref())
                .and_then(|u| u.context_window_used_tokens),
            Some(100_000)
        );

        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT),
        );
        assert!(matches!(state.modal, Some(Modal::ContextUsage(_))));

        // Esc / C closes modal.
        handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.modal.is_none());

        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT),
        );
        assert!(matches!(state.modal, Some(Modal::ContextUsage(_))));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT),
        );
        assert!(state.modal.is_none());

        // Pressing u inside ContextUsage switches directly to account-level Usage modal.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT),
        );
        assert!(matches!(state.modal, Some(Modal::ContextUsage(_))));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::NONE),
        );
        assert!(matches!(state.modal, Some(Modal::Usage(_))));
    }

    #[test]
    fn context_usage_modal_r_refreshes_and_scroll_keys_update_offset() {
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![crate::client::protocol::AGENT_STATISTICS_GET_METHOD.to_owned()],
        );
        state.workspaces.push(crate::client::protocol::Workspace {
            id: "w1".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        state.on_event(
            "agent.update",
            &serde_json::json!({
                "kind": "upsert",
                "agent": {
                    "id": "a1",
                    "provider": "claude",
                    "workspaceId": "w1",
                    "status": "idle",
                    "title": "ctx-agent"
                }
            }),
        );

        let open_actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT),
        );
        assert!(open_actions.iter().any(|a| {
            a.rpc_method() == Some(crate::client::protocol::AGENT_STATISTICS_GET_METHOD)
        }));

        let refresh_actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE),
        );
        assert!(refresh_actions.iter().any(|a| {
            a.rpc_method() == Some(crate::client::protocol::AGENT_STATISTICS_GET_METHOD)
        }));

        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::ContextUsage(modal)) if modal.scroll == 1
        ));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::ContextUsage(modal)) if modal.scroll == 0
        ));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::ContextUsage(modal)) if modal.scroll == u16::MAX
        ));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::ContextUsage(modal)) if modal.scroll == 0
        ));
    }

    #[test]
    fn composer_autocomplete_keys_esc_tab_enter_and_prompt_suggestion() {
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".into());
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![
            crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned(),
            crate::command_center::DIRECTORY_SUGGESTIONS_METHOD.to_owned(),
        ]);
        state.workspaces.push(crate::client::protocol::Workspace {
            id: "ws-1".into(),
            name: "demo".into(),
            workspace_directory: "/repo".into(),
            host_id: crate::client::LOCAL_HOST_ID.into(),
            ..Default::default()
        });
        state.agents.push(crate::client::protocol::AgentSnapshot {
            id: "agent-1".into(),
            provider: "claude".into(),
            cwd: "/repo".into(),
            workspace_id: Some("ws-1".into()),
            status: "idle".into(),
            host_id: crate::client::LOCAL_HOST_ID.into(),
            prompt_suggestion: Some("Run cargo test".into()),
            ..Default::default()
        });
        state.selected_workspace = Some("ws-1".into());
        state.selected_agent = Some("agent-1".into());
        state.mode = InputMode::Insert;

        // Tab on empty draft accepts prompt suggestion.
        let actions = handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "Run cargo test");

        // Clear with Ctrl+U and type `/` to trigger slash commands.
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        assert!(state.composer.is_empty());
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE),
        );
        assert_eq!(actions.len(), 1);
        assert!(state.composer_autocomplete_visible());

        // Populate response via ClientEvent::RpcResult.
        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            method: crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned(),
            request_id: "req-1".to_owned(),
            result: serde_json::json!({
                "agentId": "agent-1",
                "commands": [
                    { "name": "compact", "description": "Compact", "argumentHint": "" },
                    { "name": "clear", "description": "Clear", "argumentHint": "" }
                ],
                "error": null
            }),
        });

        // Down selects 2nd item, Enter applies without sending.
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        let send_actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(
            send_actions.is_empty(),
            "Enter should apply autocomplete, not send"
        );
        assert_eq!(state.composer.text(), "/clear ");
        assert!(!state.composer_autocomplete_visible());

        // Trigger `@`, press Esc once to dismiss popup while staying in Insert,
        // then Esc again to return to Normal.
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('@'), KeyModifiers::NONE),
        );
        assert!(state.composer_autocomplete_visible());
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!state.composer_autocomplete_visible());
        assert_eq!(state.mode, InputMode::Insert);
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(state.mode, InputMode::Normal);
    }

    #[test]
    fn permission_detail_keys_select_non_primary_action_and_avoid_timeline_enter_conflict() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(crate::client::protocol::AgentSnapshot {
            id: "a1".to_owned(),
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            provider: "claude".to_owned(),
            status: "running".to_owned(),
            title: Some("Worker".to_owned()),
            pending_permissions: vec![
                crate::client::protocol::PendingPermission::from_value(&serde_json::json!({
                    "id": "p1",
                    "provider": "claude",
                    "name": "Bash",
                    "kind": "tool",
                    "detail": {"type": "shell", "command": "cargo test", "cwd": "/repo"},
                    "actions": [
                        {"id": "deny", "label": "Deny", "behavior": "deny", "intent": "dismiss"},
                        {"id": "once", "label": "Allow once", "behavior": "allow", "variant": "primary"},
                        {"id": "session", "label": "Allow session", "behavior": "allow", "variant": "outline"}
                    ]
                }))
                .unwrap(),
                crate::client::protocol::PendingPermission::from_value(&serde_json::json!({
                    "id": "p2",
                    "provider": "codex",
                    "name": "CodexPlanApproval",
                    "kind": "plan",
                    "metadata": {"planText": "# Plan\n\n- step 1"}
                }))
                .unwrap(),
            ],
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        state.focus = Focus::Timeline;
        // Put a tool entry in timeline to test Enter conflict avoidance.
        let tl = state.timelines.entry("a1".to_owned()).or_default();
        let tool_entry = crate::client::protocol::TimelineEntry {
            provider: "claude".to_owned(),
            item: serde_json::json!({
                "type": "tool_call",
                "callId": "call-1",
                "name": "Bash"
            }),
            seq_start: 1,
            seq_end: 1,
            ..Default::default()
        };
        let tool_key = tool_entry.entry_key();
        tl.entries.push(tool_entry);

        // When a timeline entry is explicitly selected, Enter toggles tool instead of opening modal.
        state.view_mut("a1").selected_entry = Some(0);
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(state.modal.is_none());
        assert!(state.view_mut("a1").expanded.contains(&tool_key));

        // Uppercase P always opens PermissionDetail regardless of timeline selection.
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('P'), KeyModifiers::NONE),
        );
        assert!(matches!(state.modal, Some(Modal::PermissionDetail(_))));
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.modal.is_none());

        // Without explicit timeline selection, Enter opens PermissionDetail.
        state.view_mut("a1").selected_entry = None;
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(matches!(state.modal, Some(Modal::PermissionDetail(_))));

        // Cycle to p2 (plan), toggle plan collapse with Space, then cycle back with P.
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if m.permission.id == "p2" && m.plan_expanded
        ));
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if !m.plan_expanded
        ));
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('P'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if m.permission.id == "p1"
        ));

        // Scroll with j/k/PgDn/PgUp.
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if m.scroll == PAGE_STEP as usize
        ));
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if m.scroll == 0
        ));

        // Number key 3 submits non-primary action ("session").
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.permission.resolve.request"
                    && params["requestId"] == "p1"
                    && params["response"]["behavior"] == "allow"
                    && params["response"]["selectedActionId"] == "session"
        ));
    }

    #[test]
    fn permission_detail_mouse_click_bar_actions_plan_toggle_and_outside_close() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(crate::client::protocol::AgentSnapshot {
            id: "a1".to_owned(),
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            provider: "codex".to_owned(),
            status: "running".to_owned(),
            title: Some("Planner".to_owned()),
            pending_permissions: vec![
                crate::client::protocol::PendingPermission::from_value(&serde_json::json!({
                    "id": "p-plan",
                    "provider": "codex",
                    "name": "CodexPlanApproval",
                    "kind": "plan",
                    "metadata": {"planText": "# Plan\n\n- step 1"},
                    "actions": [
                        {"id": "dismiss", "label": "Dismiss", "behavior": "deny", "intent": "dismiss"},
                        {"id": "implement", "label": "Implement", "behavior": "allow", "variant": "primary", "intent": "implement"},
                        {"id": "implement_clean", "label": "Clear & implement", "behavior": "allow", "variant": "outline"}
                    ]
                }))
                .unwrap(),
            ],
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());
        state.focus = Focus::Timeline;

        let backend = ratatui::backend::TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut state))
            .unwrap();

        // Click permission bar top row (details) to open modal.
        let details_rect = state.layout.permission_details.expect("permission_details");
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: details_rect.x + 1,
            row: details_rect.y,
            modifiers: KeyModifiers::NONE,
        };
        let _ = handle_mouse(&mut state, click);
        assert!(matches!(state.modal, Some(Modal::PermissionDetail(_))));

        // Render modal to populate click targets.
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut state))
            .unwrap();
        let modal_layout = state.layout.modal.clone().expect("modal layout");
        let plan_toggle = modal_layout.permission_plan_toggle.expect("plan toggle");
        let _ = handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: plan_toggle.x + 1,
                row: plan_toggle.y,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::PermissionDetail(m)) if !m.plan_expanded
        ));

        // Click the 3rd action chip ("Clear & implement").
        let (btn_rect, idx) = modal_layout.permission_actions[2];
        assert_eq!(idx, 2);
        let actions = handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: btn_rect.x + 1,
                row: btn_rect.y,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.permission.resolve.request"
                    && params["response"]["selectedActionId"] == "implement_clean"
        ));

        // While the decision is submitting, clicking outside must not close it.
        let _ = handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 0,
                row: 0,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert!(matches!(state.modal, Some(Modal::PermissionDetail(_))));
        // After the RPC fails (unlocked), clicking outside closes it.
        let _ = state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            method: "agent.permission.resolve.request".to_owned(),
            request_id: None,
            code: "internal".to_owned(),
            message: "boom".to_owned(),
        });
        let _ = handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 0,
                row: 0,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert!(state.modal.is_none());
    }

    #[test]
    fn git_diff_modal_keyboard_and_mouse_interactions() {
        use crate::client::protocol::Workspace;
        use crate::git_diff::{
            CHECKOUT_DIFF_GET_METHOD, CHECKOUT_STATUS_GET_METHOD, DiffFileStatus, ParsedDiffFile,
        };
        use crate::state::GitDiffFocus;

        let mut state = AppState::new("ws://local".to_owned());
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![
            CHECKOUT_STATUS_GET_METHOD.to_owned(),
            CHECKOUT_DIFF_GET_METHOD.to_owned(),
        ]);
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            name: "ait-tui".to_owned(),
            workspace_directory: "/repo".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("ws-1".to_owned());

        // Normal `D` opens GitDiff modal and triggers status + diff requests.
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('D'), KeyModifiers::SHIFT),
        );
        assert_eq!(actions.len(), 2);
        assert!(matches!(state.modal, Some(Modal::GitDiff(_))));

        if let Some(Modal::GitDiff(modal)) = &mut state.modal {
            modal.diff_loading = false;
            modal.diff_max_scroll_y = 50;
            modal.diff_viewport_height = 20;
            modal.diff_files = (0..15)
                .map(|i| ParsedDiffFile {
                    path: format!("src/file_{i}.rs"),
                    old_path: None,
                    is_new: false,
                    is_deleted: false,
                    additions: 1,
                    deletions: 0,
                    hunks: vec![],
                    status: DiffFileStatus::Ok,
                })
                .collect();
        }

        // Files pane navigation with j/k and PageDown/PageUp.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE),
        );
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        );
        if let Some(Modal::GitDiff(modal)) = &state.modal {
            assert_eq!(modal.selected_file, 11);
            assert_eq!(modal.focus, GitDiffFocus::Files);
        }

        // Tab switches to Diff pane; j/PageDown/W/[/] work in Diff focus.
        handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        );
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('W'), KeyModifiers::SHIFT),
        );
        if let Some(Modal::GitDiff(modal)) = &state.modal {
            assert_eq!(modal.focus, GitDiffFocus::Diff);
            assert!(modal.diff_scroll_y > 0);
            assert!(modal.wrap);
        }

        // `]` advances file even when Diff pane is focused and resets diff scroll.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE),
        );
        if let Some(Modal::GitDiff(modal)) = &state.modal {
            assert_eq!(modal.selected_file, 12);
            assert_eq!(modal.diff_scroll_y, 0);
        }

        // `m` cycles compare mode and emits a diff request.
        let mode_actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE),
        );
        assert_eq!(mode_actions.len(), 1);
        assert!(matches!(
            &mode_actions[0],
            Action::Rpc(RpcRequest { method, params, .. })
                if method == CHECKOUT_DIFF_GET_METHOD && params["compare"]["mode"] == "base"
        ));

        // `r` refreshes both status and diff.
        let refresh_actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE),
        );
        assert_eq!(refresh_actions.len(), 2);

        // Esc closes modal.
        handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.modal.is_none());
    }

    #[test]
    fn bot_memory_edit_cursor_front_multi_line_cjk_stays_open() {
        use crate::bot::BOT_MEMORY_UPDATE_METHOD;

        let mut state = bot_input_state();
        if let Some(modal) = state.active_bot_mut() {
            modal.memory = Some(("old".to_owned(), "rev-1".to_owned()));
        }
        bot_key(&mut state, KeyCode::Char('s'));
        bot_key(&mut state, KeyCode::Char('m'));
        assert_eq!(state.active_bot().unwrap().view, BotPane::MemoryEdit);

        let draft = "第一行你好\nsecond line\n第三行结束";
        if let Some(modal) = state.active_bot_mut() {
            modal.memory_draft.set_text(draft);
        }
        let render = |state: &mut AppState| {
            let backend = ratatui::backend::TestBackend::new(80, 24);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal
                .draw(|frame| crate::ui::draw(frame, state))
                .unwrap();
        };
        let assert_editing = |state: &AppState| {
            assert_eq!(
                state.active_bot().map(|modal| modal.view),
                Some(BotPane::MemoryEdit)
            );
            assert!(state.modal.is_none());
            assert!(!state.should_quit);
        };
        render(&mut state);

        // Moving left across CJK bytes and the newline into the earlier line
        // used to underflow on a later line's `cursor - line_start` in
        // `memory_draft_lines`, aborting the TUI. Every step must stay in the
        // editor and render cleanly.
        let mut steps = 0;
        while state.active_bot().unwrap().memory_draft.cursor() > 0 {
            let actions = bot_key(&mut state, KeyCode::Left);
            assert!(actions.is_empty());
            assert_editing(&state);
            render(&mut state);
            steps += 1;
            assert!(steps <= draft.chars().count());
        }
        assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), 0);
        assert_eq!(state.active_bot().unwrap().memory_draft.text(), draft);

        // Home / Ctrl+A / Backspace at the front are harmless and stay open.
        bot_key(&mut state, KeyCode::Home);
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL),
        );
        bot_key(&mut state, KeyCode::Backspace);
        assert_editing(&state);
        assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), 0);
        assert_eq!(state.active_bot().unwrap().memory_draft.text(), draft);
        render(&mut state);

        // Home moves to the start of line 2; one more Left lands before the
        // newline (end of line 1) where earlier/later line offsets diverge.
        let line2 = "第一行你好\n".len();
        if let Some(modal) = state.active_bot_mut() {
            modal.memory_draft.set_text_and_cursor(draft, line2 + 3);
        }
        render(&mut state);
        bot_key(&mut state, KeyCode::Home);
        assert_editing(&state);
        render(&mut state);
        assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), line2);
        bot_key(&mut state, KeyCode::Left);
        assert_editing(&state);
        render(&mut state);
        assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), line2 - 1);
        bot_key(&mut state, KeyCode::Home);
        assert_editing(&state);
        render(&mut state);
        assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), 0);

        // Ctrl+Home returns to the start of the CJK first line; editing there
        // keeps the rest of the memory intact and stays inside the editor.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Home, KeyModifiers::CONTROL),
        );
        assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), 0);
        render(&mut state);
        bot_key(&mut state, KeyCode::Char('新'));
        assert_eq!(
            state.active_bot().unwrap().memory_draft.text(),
            format!("新{draft}")
        );
        let cursor = state.active_bot().unwrap().memory_draft.cursor();
        assert_eq!(cursor, "新".len());
        assert!(
            state
                .active_bot()
                .unwrap()
                .memory_draft
                .text()
                .is_char_boundary(cursor)
        );
        assert_editing(&state);
        render(&mut state);

        // Saving after moving to the front keeps the edited memory content.
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_MEMORY_UPDATE_METHOD
                    && params["expected"] == "rev-1"
                    && params["text"] == format!("新{draft}")
        ));
        assert_editing(&state);
    }

    #[test]
    fn bot_memory_edit_renders_all_cursor_lines_and_widths() {
        let draft = "你好世界\nsecond line 😀 abcdefghijklmnopqrstuvwxyz\n\n第三行";
        let boundaries: Vec<usize> = draft
            .char_indices()
            .map(|(index, _)| index)
            .chain(std::iter::once(draft.len()))
            .collect();
        for width in [20, 21, 32, 80, 120] {
            let mut state = bot_input_state();
            if let Some(modal) = state.active_bot_mut() {
                modal.memory = Some(("old".to_owned(), "rev-1".to_owned()));
            }
            bot_key(&mut state, KeyCode::Char('s'));
            bot_key(&mut state, KeyCode::Char('m'));
            for &cursor in &boundaries {
                if let Some(modal) = state.active_bot_mut() {
                    modal.memory_draft.set_text_and_cursor(draft, cursor);
                }
                let backend = ratatui::backend::TestBackend::new(width, 24);
                let mut terminal = ratatui::Terminal::new(backend).unwrap();
                terminal
                    .draw(|frame| crate::ui::draw(frame, &mut state))
                    .unwrap();
                assert_eq!(state.active_bot().unwrap().view, BotPane::MemoryEdit);
                assert_eq!(state.active_bot().unwrap().memory_draft.cursor(), cursor);
            }
        }
    }

    #[test]
    fn history_and_schedules_confirmations_take_over_global_keys() {
        use crate::state::{
            HistoryConfirmArchive, HistoryModal, ScheduleConfirmDelete, SchedulesModal,
        };
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.connection = crate::state::ConnectionStatus::Connected {
            version: "1".to_owned(),
        };
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![crate::schedules::SCHEDULE_DELETE_METHOD.to_owned()]);
        state.mode = InputMode::Insert;
        state.focus = Focus::Timeline;
        state.sidebar_panel = SidebarPanel::History(Box::new(HistoryModal {
            confirm_archive: Some(HistoryConfirmArchive {
                host_id: crate::client::LOCAL_HOST_ID.to_owned(),
                agent_id: "a1".to_owned(),
                title: "T".to_owned(),
                host_label: "Local".to_owned(),
            }),
            ..Default::default()
        }));
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.archive.request" && params["agentId"] == "a1"
        ));
        assert!(
            state
                .history_panel()
                .is_some_and(|modal| modal.confirm_archive.is_none())
        );

        state.sidebar_panel = SidebarPanel::Schedules(Box::new(SchedulesModal {
            view: SchedulesView::ConfirmDelete,
            confirm: Some(ScheduleConfirmDelete {
                host_id: crate::client::LOCAL_HOST_ID.to_owned(),
                schedule_id: "s1".to_owned(),
                title: "S".to_owned(),
                from_detail: false,
            }),
            ..Default::default()
        }));
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(
            state.schedules_panel().unwrap().view,
            SchedulesView::List
        );
        state.schedules_panel_mut().unwrap().view = SchedulesView::ConfirmDelete;
        state.schedules_panel_mut().unwrap().confirm = Some(ScheduleConfirmDelete {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            schedule_id: "s1".to_owned(),
            title: "S".to_owned(),
            from_detail: false,
        });
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == crate::schedules::SCHEDULE_DELETE_METHOD
                    && params["scheduleId"] == "s1"
        ));
    }

    #[test]
    fn ctrl_w_in_bot_ticket_reply_keeps_draft_and_tab() {
        let mut state = bot_input_state();
        {
            let modal = state.active_bot_mut().unwrap();
            modal.view = BotPane::TicketDetail;
            modal.tickets.input_mode = Some(crate::state::BotTicketInputMode::Answer);
            modal.tickets.input.set_text("reply draft".to_owned());
        }
        state.focus = Focus::Timeline;
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL),
        );
        assert!(actions.is_empty());
        assert!(state.is_bot_tab_active());
        let modal = state.active_bot().unwrap();
        assert_eq!(modal.view, BotPane::TicketDetail);
        assert_eq!(modal.tickets.input.text(), "reply draft");
    }

    #[test]
    fn hidden_composer_autocomplete_does_not_intercept_enter_tab_esc() {
        use crate::client::protocol::{AgentSnapshot, Workspace};
        let make_state = || {
            let mut state = AppState::new("ws://example.invalid".to_owned());
            state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned()]);
            state.workspaces.push(Workspace {
                id: "w1".to_owned(),
                workspace_directory: "/repo".to_owned(),
                host_id: crate::client::LOCAL_HOST_ID.to_owned(),
                ..Default::default()
            });
            state.agents.push(AgentSnapshot {
                id: "a1".to_owned(),
                provider: "claude".to_owned(),
                cwd: "/repo".to_owned(),
                workspace_id: Some("w1".to_owned()),
                status: "idle".to_owned(),
                host_id: crate::client::LOCAL_HOST_ID.to_owned(),
                prompt_suggestion: Some("hint".to_owned()),
                ..Default::default()
            });
            state.selected_workspace = Some("w1".to_owned());
            state.selected_agent = Some("a1".to_owned());
            state.mode = InputMode::Insert;
            state.composer.set_text("/".to_owned());
            let _ = state.sync_composer_autocomplete();
            let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
                host_id: crate::client::LOCAL_HOST_ID.to_owned(),
                method: crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned(),
                request_id: "cmd-1".to_owned(),
                result: serde_json::json!({
                    "agentId": "a1",
                    "commands": [{"name": "clear", "description": "Clear", "argumentHint": ""}],
                    "error": null
                }),
            });
            state
        };

        // Hidden overlay: Esc exits Insert instead of only dismissing a hidden popup.
        let mut state = make_state();
        assert!(state.composer_autocomplete_visible());
        state.composer_autocomplete_overlay_visible = false;
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(state.mode, InputMode::Normal);

        // Hidden overlay: Tab does not apply the hidden selection.
        let mut state = make_state();
        state.composer_autocomplete_overlay_visible = false;
        let _ = handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(state.composer.text(), "/");

        // Hidden overlay: Enter sends the literal draft.
        let mut state = make_state();
        state.composer_autocomplete_overlay_visible = false;
        let actions = handle_key(&mut state, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "agent.message.send.request" && params["text"] == "/"
        ));
    }

    #[test]
    fn schedules_s_on_right_focus_closes_panel() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.sidebar_visible = true;
        state.focus = Focus::Timeline;
        state.mode = InputMode::Normal;
        state.sidebar_panel = SidebarPanel::Schedules(Box::new(crate::state::SchedulesModal {
            view: SchedulesView::List,
            ..Default::default()
        }));
        let _ = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('S'), KeyModifiers::NONE),
        );
        assert!(state.schedules_panel().is_none());
    }


    #[test]
    fn bot_ctrl_y_copies_session_agent_id_or_reports_not_started() {
        let mut state = bot_input_state();
        {
            let modal = state.active_bot_mut().unwrap();
            modal.conversation.as_mut().unwrap().session_agent_id =
                Some("bot-session-id".to_owned());
            modal.turns.push(crate::bot::BotTurn {
                id: "turn-1".to_owned(),
                conversation_id: "conv-1".to_owned(),
                sequence: 1,
                generation: 0,
                status: "completed".to_owned(),
                ..Default::default()
            });
        }
        state.sync_synthetic_agents();
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == "bot-session-id"
        ), "{actions:?}");
        assert_eq!(
            state.status_message,
            "Bot 会话 ID 已复制到剪贴板: bot-session-id"
        );

        // Session id present but no started turn -> not started yet.
        let mut state = bot_input_state();
        state
            .active_bot_mut()
            .unwrap()
            .conversation
            .as_mut()
            .unwrap()
            .session_agent_id = Some("bot-session-id".to_owned());
        state.sync_synthetic_agents();
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL),
        );
        assert!(actions.is_empty());
        assert_eq!(
            state.status_message,
            "Bot 会话尚未启动，暂无可复制的 Agent ID"
        );
    }

    #[test]
    fn bot_chat_alt_enter_inserts_newline_without_sending_or_queueing() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = bot_input_state();
        state.active_bot_mut().unwrap().turns.push(crate::bot::BotTurn {
            id: "turn-running".to_owned(),
            conversation_id: "conv-1".to_owned(),
            sequence: 1,
            generation: 0,
            status: "running".to_owned(),
            ..Default::default()
        });
        state.sync_synthetic_agents();
        state.mode = InputMode::Insert;
        state.composer.set_text_and_cursor("head\ntail", 4);
        let status_before = state.status_message.clone();
        let actions = handle_key(&mut state, KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT));
        assert!(
            actions.is_empty(),
            "Alt+Enter must not send/queue: {actions:?}"
        );
        assert_eq!(state.composer.text(), "head\n\ntail");
        assert_eq!(state.composer.cursor(), 5);
        assert_eq!(state.mode, InputMode::Insert);
        assert_eq!(state.status_message, status_before);
    }

    #[test]
    fn bot_ctrl_j_reports_message_queued_and_keeps_queued_turn_status() {
        let mut state = bot_input_state();
        state.active_bot_mut().unwrap().turns.push(crate::bot::BotTurn {
            id: "turn-running".to_owned(),
            conversation_id: "conv-1".to_owned(),
            sequence: 1,
            generation: 0,
            status: "running".to_owned(),
            ..Default::default()
        });
        state.sync_synthetic_agents();
        state.mode = InputMode::Insert;
        state.composer.set_text("queued text");
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == crate::bot::BOT_MESSAGE_SEND_METHOD
                    && params["text"] == "queued text"
        ), "{actions:?}");
        assert_eq!(state.status_message, "Message queued");
        assert!(state.composer.is_empty());
        let _ = state.on_rpc_result(
            crate::bot::BOT_MESSAGE_SEND_METHOD,
            serde_json::json!({
                "accepted": true,
                "turn": {
                    "id": "turn-queued", "conversationId": "conv-1",
                    "sequence": 2, "generation": 0, "status": "queued",
                    "text": "queued text"
                }
            }),
        );
        assert_eq!(state.status_message, "Message queued");
    }

    #[test]
    fn bot_f_share_file_hints_to_use_at_mention_without_opening_modal() {
        let mut state = bot_input_state();
        state.mode = InputMode::Normal;
        state.focus = Focus::Timeline;
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert!(state.modal.is_none());
        assert_eq!(
            state.status_message,
            "Bot 协议暂不支持文件附件，请在输入框使用 @ 引用工作区文件"
        );
    }

    #[test]
    fn workspace_shortcut_is_normal_only_and_does_not_conflict_with_insert_or_modal() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.sidebar_panel = SidebarPanel::TaskBoard(Box::default());
        state.mode = InputMode::Insert;
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('W'), KeyModifiers::SHIFT),
        );
        assert!(actions.is_empty());
        assert_eq!(state.composer.text(), "W");
        assert!(state.is_task_board_open());

        // Modal (Settings) keeps W ignored instead of switching sidebar panels.
        state.mode = InputMode::Normal;
        let _ = state.open_settings_modal();
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('W'), KeyModifiers::SHIFT),
        );
        assert!(actions.is_empty());
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
        assert!(state.is_task_board_open());

        // Normal W returns to the Workspace list from any panel/focus and
        // reveals the sidebar even if it was hidden.
        state.modal = None;
        state.focus = Focus::Timeline;
        state.sidebar_visible = false;
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('W'), KeyModifiers::SHIFT),
        );
        assert!(actions.is_empty());
        assert_eq!(state.active_sidebar_panel(), SidebarPanelKind::Workspaces);
        assert!(state.sidebar_visible);
        assert_eq!(state.focus, Focus::Sidebar);
        assert_eq!(state.mode, InputMode::Normal);
    }

    #[test]
    fn queued_messages_modal_keys_and_paste_into_editor() {
        use crate::client::protocol::{AGENT_QUEUE_UPDATE_METHOD, AgentSnapshot};

        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state
            .host_registry
            .set_capabilities(LOCAL_HOST_ID, vec![AGENT_QUEUE_UPDATE_METHOD.to_owned()]);
        state.agents.push(
            AgentSnapshot::from_value(&serde_json::json!({
                "id": "a1",
                "provider": "codex",
                "status": "running",
                "title": "q",
                "inputQueue": {
                    "nextTurn": [
                        { "messageId": "m1", "text": "one" },
                        { "messageId": "m2", "text": "two" }
                    ],
                    "nextStep": []
                }
            }))
            .unwrap(),
        );
        state.selected_agent = Some("a1".to_owned());
        let _ = state.open_queued_messages_modal();

        // `j`/`k`/`Up`/`Down` select items in manageable mode; `]`/`1` also work.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.selected_idx == 1 && m.follow_selection
        ));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.selected_idx == 0 && m.follow_selection
        ));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.selected_idx == 1
        ));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.selected_idx == 0
        ));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.selected_idx == 1
        ));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.selected_idx == 0
        ));

        // Read-only host (missing capability) keeps j/k/Up/Down scrolling viewport.
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![]);
        if let Some(Modal::QueuedMessages(m)) = &mut state.modal {
            m.max_scroll = 10;
            m.scroll = 0;
            m.selected_idx = 0;
            m.follow_selection = false;
        }
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.scroll == 1 && m.selected_idx == 0 && !m.follow_selection
        ));
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.scroll == 0 && m.selected_idx == 0
        ));
        state
            .host_registry
            .set_capabilities(LOCAL_HOST_ID, vec![AGENT_QUEUE_UPDATE_METHOD.to_owned()]);

        // `e` enters editor; paste inserts text; Alt+Enter inserts newline; Ctrl+S submits.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE),
        );
        let _ = handle_paste(&mut state, " + pasted");
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT),
        );
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
        );
        let actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == AGENT_QUEUE_UPDATE_METHOD
                    && params["action"] == "edit"
                    && params["messageId"] == "m1"
                    && params["text"] == "one + pasted\nx"
        ));
    }

    #[test]
    fn side_questions_modal_keys_compose_paste_cancel_and_copy() {
        use crate::client::protocol::AgentSnapshot;
        use crate::side_questions::{
            SIDE_QUESTION_ASK_METHOD, SIDE_QUESTION_CANCEL_METHOD, SIDE_QUESTION_HISTORY_METHOD,
        };

        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                SIDE_QUESTION_ASK_METHOD.to_owned(),
                SIDE_QUESTION_CANCEL_METHOD.to_owned(),
                SIDE_QUESTION_HISTORY_METHOD.to_owned(),
            ],
        );
        state.agents.push(
            AgentSnapshot::from_value(&serde_json::json!({
                "id": "a1",
                "provider": "antigravity",
                "status": "idle",
                "title": "side",
                "providerUi": {
                    "sideQuestions": {
                        "available": true,
                        "records": [
                            { "id": "t1", "question": "q1", "answer": "a1", "status": "complete" },
                            { "id": "t2", "question": "q2", "answer": "", "status": "running" }
                        ]
                    }
                }
            }))
            .unwrap(),
        );
        state.selected_agent = Some("a1".to_owned());
        let _ = state.open_side_questions_modal();

        // `j` moves to t2; `Tab` switches focus to detail.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::SideQuestions(m)) if m.selected_idx == 1
        ));
        handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert!(matches!(
            &state.modal,
            Some(Modal::SideQuestions(m)) if m.focus_detail
        ));

        // `x` cancels running side question t2.
        let cancel_actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
        );
        assert!(matches!(
            cancel_actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == SIDE_QUESTION_CANCEL_METHOD && params["recordId"] == "t2"
        ));

        // `Y` copies selected topic markdown.
        let copy_actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::SHIFT),
        );
        assert!(matches!(
            copy_actions.as_slice(),
            [Action::CopyText { text }] if text.contains("Q: q2")
        ));

        // `n` opens compose box, paste inserts text, Ctrl+S submits ask RPC.
        handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE),
        );
        let _ = handle_paste(&mut state, "new side question");
        let ask_actions = handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            ask_actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == SIDE_QUESTION_ASK_METHOD && params["question"] == "new side question"
        ));

        // `Esc` closes modal when not composing.
        handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.modal.is_none());
    }
