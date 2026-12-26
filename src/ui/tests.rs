    use crate::client::LOCAL_HOST_ID;
    use crate::state::SidebarPanel;
    use crate::state::RpcRequest;
    use super::*;
    use crate::client::protocol::{AgentSnapshot, PendingPermission, TimelineEntry, Workspace};
    use crate::state::Modal;
    use crate::state::timeline::Timeline;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use serde_json::json;

    fn sample_state() -> AppState {
        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connected {
            version: "0.3.21".to_owned(),
        };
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
        state.workspaces.push(Workspace {
            id: "wks_2".to_owned(),
            project_id: "prj_1".to_owned(),
            name: "ait-docs".to_owned(),
            title: Some("ait-docs".to_owned()),
            project_display_name: "ait".to_owned(),
            workspace_directory: "/tmp/ait-docs".to_owned(),
            status: "done".to_owned(),
            labels: vec![],
            ..Default::default()
        });
        state.agents = vec![
            AgentSnapshot {
                id: "agent-1".to_owned(),
                provider: "codex".to_owned(),
                cwd: "/tmp/ait".to_owned(),
                workspace_id: Some("wks_1".to_owned()),
                model: Some("gpt-5".to_owned()),
                thinking: Some("high".to_owned()),
                mode: Some("Auto".to_owned()),
                mode_id: Some("auto".to_owned()),
                available_modes: vec![
                    crate::client::protocol::SelectOption {
                        id: "auto".to_owned(),
                        label: "Auto".to_owned(),
                    },
                    crate::client::protocol::SelectOption {
                        id: "plan".to_owned(),
                        label: "Plan".to_owned(),
                    },
                ],
                status: "running".to_owned(),
                title: Some("fix-login-bug".to_owned()),
                pending_permissions: vec![PendingPermission {
                    id: "perm-1".to_owned(),
                    provider: "codex".to_owned(),
                    name: "bash".to_owned(),
                    kind: "tool".to_owned(),
                    title: None,
                    description: None,
                    detail: Some(json!({"type":"shell","command":"cargo test"})),
                    owner_agent_id: None,
                    requesting_agent_id: None,
                    question_form: None,
                    raw: json!({}),
                }],
                requires_attention: true,
                attention_reason: Some("permission".to_owned()),
                updated_at: Some("2026-12-18T12:00:00Z".to_owned()),
                last_error: None,
                active_turn: None,
                host_id: String::new(),
                parent_agent_id: None,
                bot_scope: None,
                bot_dispatched: false,
                archived_at: None,
                input_queue: None,
                last_usage: None,
                prompt_suggestion: None,
                quota_failure: None,
                rewind: Default::default(),
                side_questions: None,
            },
            AgentSnapshot {
                id: "agent-2".to_owned(),
                provider: "antigravity".to_owned(),
                cwd: "/tmp/ait".to_owned(),
                workspace_id: Some("wks_1".to_owned()),
                model: None,
                thinking: None,
                mode: None,
                mode_id: None,
                available_modes: vec![],
                status: "idle".to_owned(),
                title: Some("summarize-doc".to_owned()),
                pending_permissions: vec![],
                requires_attention: false,
                attention_reason: None,
                updated_at: Some("2026-12-18T11:00:00Z".to_owned()),
                last_error: None,
                active_turn: None,
                host_id: String::new(),
                parent_agent_id: None,
                bot_scope: None,
                bot_dispatched: false,
                archived_at: None,
                input_queue: None,
                last_usage: None,
                prompt_suggestion: None,
                quota_failure: None,
                rewind: Default::default(),
                side_questions: None,
            },
            AgentSnapshot {
                id: "agent-3".to_owned(),
                provider: "opencode".to_owned(),
                cwd: "/tmp/ait-docs".to_owned(),
                workspace_id: Some("wks_2".to_owned()),
                model: None,
                thinking: None,
                mode: None,
                mode_id: None,
                available_modes: vec![],
                status: "idle".to_owned(),
                title: Some("update-readme".to_owned()),
                pending_permissions: vec![],
                requires_attention: false,
                attention_reason: None,
                updated_at: Some("2026-12-18T10:00:00Z".to_owned()),
                last_error: None,
                active_turn: None,
                host_id: String::new(),
                parent_agent_id: None,
                bot_scope: None,
                bot_dispatched: false,
                archived_at: None,
                input_queue: None,
                last_usage: None,
                prompt_suggestion: None,
                quota_failure: None,
                rewind: Default::default(),
                side_questions: None,
            },
        ];
        state.selected_workspace = Some("wks_1".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        let timeline = Timeline {
            entries: vec![
                TimelineEntry {
                    provider: "codex".to_owned(),
                    item: json!({"type":"user_message","text":"请帮我检查登录超时问题"}),
                    timestamp: "t1".to_owned(),
                    turn_id: Some("turn-1".to_owned()),
                    seq_start: 1,
                    seq_end: 1,
                },
                TimelineEntry {
                    provider: "codex".to_owned(),
                    item: json!({"type":"assistant_message","text":"我先读取认证模块代码并分析超时配置，然后给出修复建议。"}),
                    timestamp: "t2".to_owned(),
                    turn_id: Some("turn-1".to_owned()),
                    seq_start: 2,
                    seq_end: 2,
                },
                TimelineEntry {
                    provider: "codex".to_owned(),
                    item: json!({"type":"reasoning","text":"Checking auth timeout configuration in detail."}),
                    timestamp: "t3".to_owned(),
                    turn_id: Some("turn-1".to_owned()),
                    seq_start: 3,
                    seq_end: 3,
                },
                TimelineEntry {
                    provider: "codex".to_owned(),
                    item: json!({"type":"tool_call","callId":"call-1","name":"bash","status":"completed",
                    "detail":{"type":"shell","command":"cargo test","output":"test result: ok"}}),
                    timestamp: "t4".to_owned(),
                    turn_id: Some("turn-1".to_owned()),
                    seq_start: 4,
                    seq_end: 4,
                },
                TimelineEntry {
                    provider: "codex".to_owned(),
                    item: json!({"type":"mystery","payload":"unknown item"}),
                    timestamp: "t5".to_owned(),
                    turn_id: None,
                    seq_start: 5,
                    seq_end: 5,
                },
            ],
            ..Default::default()
        };
        state.timelines.insert("agent-1".to_owned(), timeline);
        state.composer.set_text("输入消息…");
        state.status_message = "Connected to server 0.3.21".to_owned();
        state
    }

    fn render(state: &mut AppState, width: u16, height: u16) {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, state)).unwrap();
    }

    fn render_text(state: &mut AppState, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, state)).unwrap();
        let buffer = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..height {
            for x in 0..width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn renders_main_layout_at_common_terminal_sizes() {
        for (width, height) in [(120, 36), (80, 24)] {
            let mut state = sample_state();
            state.focus = Focus::Timeline;
            render(&mut state, width, height);
            // Expanded tool call also renders without panic.
            state
                .timeline_views
                .entry("agent-1".to_owned())
                .or_default()
                .expanded
                .insert("tool:call-1".to_owned());
            render(&mut state, width, height);
            // Sidebar collapsed.
            state.sidebar_visible = false;
            render(&mut state, width, height);
        }
    }

    #[test]
    fn online_service_row_at_top_only_when_signed_in() {
        fn first_lines(state: &mut AppState) -> Vec<String> {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            (0..3)
                .map(|y| {
                    (0..120)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect::<String>()
                })
                .collect()
        }

        use crate::online::{Host, Snapshot as OnlineSnapshot};

        // Wide chars occupy two cells; squash whitespace like the help test.
        fn squash(text: &str) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }
        // Signed out: single header row, no online hint, no daemon WS URL,
        // and the normal Connected state shows only the version.
        let mut state = sample_state();
        let lines = first_lines(&mut state);
        assert!(lines[0].contains("Ait TUI"), "first line: {}", lines[0]);
        assert!(
            lines[0].contains("v0.3.21"),
            "version should be shown: {}",
            lines[0]
        );
        let top_squashed = squash(&lines[0]);
        assert!(
            !top_squashed.contains("Connected"),
            "local Connected word should be omitted: {}",
            lines[0]
        );
        assert!(
            !top_squashed.contains("在线"),
            "first line: {}",
            lines[0]
        );
        assert!(
            !top_squashed.contains("ws://127.0.0.1:7316/v1/ws"),
            "ws url must not be shown: {}",
            lines[0]
        );

        // Mid sign-in (browser callback still pending): still no online hint.
        state.online_active = true;
        state.online = OnlineSnapshot {
            phase: crate::online::Phase::SigningIn,
            ..Default::default()
        };
        let lines = first_lines(&mut state);
        assert!(lines[0].contains("Ait TUI"), "first line: {}", lines[0]);

        // Signed in and connected: the online hint is compressed into the
        // same single top row (no extra row, no service URL).
        state.online = OnlineSnapshot {
            phase: crate::online::Phase::Online,
            name: "Li Hua".to_owned(),
            center: "https://aitapp.cn".to_owned(),
            hosts: vec![Host::default(), Host::default()],
            ..Default::default()
        };
        let lines = first_lines(&mut state);
        let top = squash(&lines[0]);
        assert!(top.contains("AitTUI"), "top line: {}", lines[0]);
        assert!(
            top.contains("在线LiHua"),
            "online hint should be compressed to 在线 <name>: {}",
            lines[0]
        );
        assert!(
            !top.contains("在线服务"),
            "在线服务 should be shortened to 在线: {}",
            lines[0]
        );
        assert!(
            !top.contains("Connected"),
            "Connected word should be omitted: {}",
            lines[0]
        );
        assert!(top.contains("主机2"), "top line: {}", lines[0]);
        assert!(
            !top.contains("https://aitapp.cn"),
            "service url must not be shown: {}",
            lines[0]
        );
        assert!(lines[1].contains("┌"), "second line is body: {}", lines[1]);
    }

    #[test]
    fn online_login_modal_shows_full_url_and_file_fallback() {
        use crate::online::Snapshot as OnlineSnapshot;
        use crate::state::OnlineModal;

        let url = "https://ait.llj.click/api/v1/auth/authorize?redirect_uri=https%3A%2F%2Fait.llj.click%2Fdash&state=Ab3dEf7hIjKlMnOpQrStUv&code_challenge=abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ";
        let mut state = sample_state();
        state.apply_online_snapshot(OnlineSnapshot {
            phase: crate::online::Phase::SigningIn,
            browser_url: Some(url.to_owned()),
            manual_callback: true,
            awaiting_callback: true,
            ..Default::default()
        });
        state.modal = Some(Modal::Online(OnlineModal::default()));
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..36 {
            for x in 0..120 {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        // Drop whitespace and the modal's side borders so wrapped URL chunks
        // on consecutive lines reassemble into one contiguous string.
        let squashed: String = out
            .chars()
            .filter(|ch| !ch.is_whitespace() && *ch != '│')
            .collect();
        // Wrapped display chunks reassemble into the complete URL.
        assert!(squashed.contains(url), "modal missing full URL:\n{out}");
        assert!(
            squashed.contains("~/.config/ait-tui/login-url.txt"),
            "modal missing login-url file path:\n{out}"
        );
        assert!(
            squashed.contains("ssh<host>'cat~/.config/ait-tui/login-url.txt'|pbcopy"),
            "modal missing ssh retrieve command:\n{out}"
        );
    }

    #[test]
    fn clicking_header_status_or_online_row_opens_online_service_modal() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        fn squash(text: &str) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }

        fn frame_text(state: &mut AppState) -> String {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            squash(&out)
        }

        use crate::online::{Host, Snapshot as OnlineSnapshot};

        // Signed out: clicking `[v…]`/connection status still opens the modal
        // (which then shows the sign-in entry choices).
        let mut state = sample_state();
        render(&mut state, 120, 36);
        let status_rect = state.layout.header_status.expect("header status rect");
        input::handle_mouse(&mut state, left_click(status_rect.x + 1, status_rect.y));
        assert!(matches!(state.modal, Some(Modal::Online(_))));

        // Signed in: the top online row is clickable too, and the modal
        // carries the ait-app online service fields.
        state.modal = None;
        state.online_active = true;
        state.online = OnlineSnapshot {
            phase: crate::online::Phase::Online,
            name: "Li Hua".to_owned(),
            center: "https://aitapp.cn".to_owned(),
            hosts: vec![
                Host {
                    name: "t14".to_owned(),
                    state: "online".to_owned(),
                    node_id: Some("node-1".to_owned()),
                    server_id: Some("srv-1".to_owned()),
                    instance_id: Some("inst-1".to_owned()),
                    ..Default::default()
                },
                Host::default(),
            ],
            ..Default::default()
        };
        render(&mut state, 120, 36);
        let row = state.layout.online_header.expect("online header row");
        assert_eq!(row.y, 0);
        input::handle_mouse(&mut state, left_click(row.x + 2, row.y));
        assert!(matches!(state.modal, Some(Modal::Online(_))));
        let text = frame_text(&mut state);
        for expected in [
            "登录名:LiHua",
            "服务入口:",
            "当前连接地址:https://aitapp.cn",
            "账号到期时间:永不过期",
            "已登录在线服务",
            "1台在线·共2台",
        ] {
            assert!(text.contains(expected), "modal missing {expected}:\n{text}");
        }
    }

    #[test]
    fn new_agent_modal_defaults_to_last_agent_and_focuses_search() {
        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.selected_workspace = Some("wks_1".to_owned());
        let actions = state.open_new_agent_modal();
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, .. })]
                if method == "provider.available.list.request"
        ));
        assert!(matches!(
            state.modal,
            Some(Modal::NewAgent(ref modal)) if modal.focus == crate::state::ModalFocus::Search
        ));
        render(&mut state, 120, 36);

        // 默认聚焦 Search：Tab 进入 Prompt 输入，再 Ctrl+S 用上次 Agent 的 provider/model 创建。
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
        );
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE),
        );
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE),
        );
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == "agent.create.request"
                    && params["config"]["provider"] == "codex"
                    && params["config"]["model"] == "gpt-5"
                    && params["initialPrompt"] == "hi"
        ));
        assert!(
            state.modal.is_none(),
            "Ctrl+S must close the New Agent modal immediately"
        );
        assert_eq!(state.status_message, "Creating agent with codex…");
        let placeholder_id = state
            .selected_agent
            .clone()
            .expect("placeholder tab selected immediately");
        assert!(crate::state::is_pending_agent_tab_id(&placeholder_id));
        let text = render_text(&mut state, 120, 36);
        let squashed = squash_ui(&text);
        assert!(
            text.contains("Creating agent with codex"),
            "status line missing creating hint:\n{text}"
        );
        assert!(
            squashed.contains("启动中·codex"),
            "tab bar missing placeholder tab title:\n{text}"
        );
        assert!(
            squashed.contains("正在启动Agent…等待创建完成"),
            "timeline missing waiting body:\n{text}"
        );
        assert!(
            text.contains("Provider: codex · Model: gpt-5"),
            "timeline missing provider/model info:\n{text}"
        );
        assert!(
            state.layout.agent_id_button.is_none(),
            "placeholder tab must not show fake agent id copy button"
        );

        // Switch away to agent-2 and back to placeholder tab, then bind real agent.
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("agent-2"));
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE),
        );
        assert_eq!(state.selected_agent.as_deref(), Some(placeholder_id.as_str()));

        let req_id = actions[0].rpc_request_id().expect("create request id").to_owned();
        state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.create.request".to_owned(),
            request_id: req_id,
            result: json!({
                "agentId": "agent-new",
                "agent": {
                    "id": "agent-new",
                    "provider": "codex",
                    "model": "gpt-5",
                    "cwd": "/tmp/ait",
                    "workspaceId": "wks_1",
                    "status": "idle",
                    "title": "ready-agent",
                    "pendingPermissions": []
                }
            }),
        });
        assert_eq!(state.selected_agent.as_deref(), Some("agent-new"));
        let bound_text = render_text(&mut state, 120, 36);
        assert!(bound_text.contains("ready-agent"), "{bound_text}");
        assert!(bound_text.contains("[agent-new]"), "{bound_text}");
        assert!(state.layout.agent_id_button.is_some());
    }

    #[test]
    fn share_file_modal_flow_attaches_received_file() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec!["file.upload.request".to_owned()]);

        // f 打开分享窗口：建投递目录、命令含 scp 与目录、并回复制到剪贴板。
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::CopyText { text }]
                if text.contains("scp") && text.contains("ait-tui-share")
        ));
        let drop_dir = match &state.modal {
            Some(Modal::ShareFile(modal)) => {
                assert!(modal.command.contains("wl-paste"));
                assert!(modal.command.contains("pbpaste"));
                assert!(modal.command.contains("basename"));
                assert!(modal.command.contains("scp"));
                assert!(modal.generic_command.contains("scp '<local file path>'"));
                assert!(modal.received.is_none());
                modal.drop_dir.clone()
            }
            other => panic!("share modal expected, got {other:?}"),
        };
        assert!(drop_dir.is_dir());
        render(&mut state, 120, 36);
        // 分享窗口占整页宽，命令尽量保持单行。
        assert_eq!(
            state.layout.modal.as_ref().map(|layout| layout.rect.width),
            Some(120)
        );
        render(&mut state, 80, 24);

        // 尚未收到文件时 Enter 只提示，不关闭、不附加。
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert!(matches!(state.modal, Some(Modal::ShareFile(_))));
        assert!(state.draft_attachments.is_empty());

        // 模拟本地把文件传到投递目录；两次 poll 后（大小稳定）才算收到。
        std::fs::write(drop_dir.join("note.txt"), b"hello").unwrap();
        state.poll_share_file();
        assert!(matches!(&state.modal, Some(Modal::ShareFile(modal)) if modal.received.is_none()));
        state.poll_share_file();
        assert!(matches!(
            &state.modal,
            Some(Modal::ShareFile(modal))
                if modal.received.as_ref().is_some_and(|file| file.file_name == "note.txt" && file.size == 5)
        ));
        render(&mut state, 120, 36);

        // Enter 确认：文件移入草稿存储、附加到草稿、关闭窗口、清理投递目录。
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert!(state.modal.is_none());
        assert_eq!(state.draft_attachments.len(), 1);
        assert_eq!(state.draft_attachments[0].file_name, "note.txt");
        assert_eq!(state.draft_attachments[0].mime_type, "text/plain");
        assert!(state.draft_attachments[0].path.is_file(), "stored attachment must exist");
        assert!(!drop_dir.exists(), "drop dir must be cleaned up");
        assert!(state.status_message.contains("note.txt"));
    }

    #[test]
    fn share_file_modal_esc_cleans_up_drop_dir() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE),
        );
        let drop_dir = match &state.modal {
            Some(Modal::ShareFile(modal)) => modal.drop_dir.clone(),
            other => panic!("share modal expected, got {other:?}"),
        };
        assert!(drop_dir.is_dir());
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert!(state.modal.is_none());
        assert!(!drop_dir.exists());
        assert!(state.draft_attachments.is_empty());
    }

    #[test]
    fn archive_workspace_opens_confirm_and_removes_workspace_on_success() {
        use crate::state::OTHER_WORKSPACE_ID;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.selected_agent = Some("agent-1".to_owned());

        // A 打开确认弹窗，预填当前 Workspace 与其 Agent 数。
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('A'), KeyModifiers::SHIFT),
        );
        assert!(actions.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::ArchiveWorkspace(modal))
                if modal.workspace_id == "wks_1"
                    && modal.title == "ait"
                    && modal.agent_count == 2
                    && !modal.pending
        ));
        render(&mut state, 120, 36);
        render(&mut state, 80, 24);

        // Esc 取消，不产生 Action。
        let actions = input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(actions.is_empty());
        assert!(state.modal.is_none());

        // 重新打开后 Enter 确认：发出 ArchiveWorkspace 且进入 pending。
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('A'), KeyModifiers::SHIFT),
        );
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == "workspace.archive.request" && params["workspaceId"] == "wks_1"
        ));
        assert!(matches!(
            state.modal,
            Some(Modal::ArchiveWorkspace(ref modal)) if modal.pending
        ));

        // 失败结果：弹窗保留、清除 pending 并显示错误。
        state.on_rpc_result(
            "workspace.archive.request",
            json!({"workspaceId": "wks_1", "archivedAt": null, "error": "Workspace not found: wks_1"}),
        );
        assert!(matches!(
            state.modal,
            Some(Modal::ArchiveWorkspace(ref modal))
                if !modal.pending
                    && modal.error.as_deref() == Some("Workspace not found: wks_1")
        ));
        assert!(state.workspaces.iter().any(|ws| ws.id == "wks_1"));

        // 成功结果：Workspace 与其 Agents 一并移除、弹窗关闭、自动选中邻位 Workspace。
        let actions = state.on_rpc_result(
            "workspace.archive.request",
            json!({"workspaceId": "wks_1", "archivedAt": "2026-12-19T12:00:00Z", "error": null}),
        );
        let _ = actions;
        assert!(state.modal.is_none());
        assert!(!state.workspaces.iter().any(|ws| ws.id == "wks_1"));
        assert!(!state.agents.iter().any(|agent| agent.id == "agent-1" || agent.id == "agent-2"));
        assert_eq!(state.selected_workspace.as_deref(), Some("wks_2"));
        assert_eq!(state.status_message, "Workspace archived");

        // 选中 __other__ 时不打开弹窗，只提示。
        let mut other = sample_state();
        other.selected_workspace = Some(OTHER_WORKSPACE_ID.to_owned());
        other.selected_agent = Some("agent-3".to_owned());
        let actions = other.open_archive_workspace_modal();
        assert!(actions.is_empty());
        assert!(other.modal.is_none());
        assert_eq!(other.status_message, "No workspace selected to archive");
    }

    #[test]
    fn new_workspace_modal_creates_directory_and_worktree_requests() {
        use crate::state::{Modal as StateModal, WorkspaceField, WorkspaceKind, WorktreeAction};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('N'), KeyModifiers::SHIFT),
        );
        assert!(actions.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::NewWorkspace(modal))
                if modal.kind == WorkspaceKind::Directory
                    && modal.field == WorkspaceField::Path
                    && modal.path.text() == "/tmp/ait"
        ));
        render(&mut state, 120, 36);
        render(&mut state, 80, 24);

        // Shift+Tab 切到 Kind，→ 切到 Worktree，再 Tab 回 Path。
        input::handle_key(&mut state, KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        assert!(matches!(
            state.modal,
            Some(Modal::NewWorkspace(ref modal)) if modal.field == WorkspaceField::Kind
        ));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        assert!(matches!(
            state.modal,
            Some(Modal::NewWorkspace(ref modal))
                if modal.kind == WorkspaceKind::Worktree
                    && modal.action == WorktreeAction::BranchOff
        ));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert!(matches!(
            state.modal,
            Some(Modal::NewWorkspace(ref modal)) if modal.field == WorkspaceField::Path
        ));

        // 空路径校验。
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
        );
        assert!(actions.is_empty());
        assert!(matches!(
            state.modal,
            Some(Modal::NewWorkspace(ref modal))
                if modal.error.as_deref() == Some("Enter a repository path")
        ));

        // Worktree branch-off 请求。
        if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
            modal.kind = WorkspaceKind::Worktree;
            modal.path.set_text("/tmp/repo");
            modal.branch.set_text("feat/new");
            modal.base_branch.set_text("main");
            modal.title.set_text("New Worktree");
        }
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == "workspace.create.request"
                    && params["source"]["kind"] == "worktree"
                    && params["source"]["cwd"] == "/tmp/repo"
                    && params["source"]["action"] == "branch-off"
                    && params["source"]["branchName"] == "feat/new"
                    && params["source"]["baseBranch"] == "main"
                    && params["title"] == "New Worktree"
                    && params["idempotencyKey"].as_str().is_some_and(|key| !key.is_empty())
        ));
        assert!(matches!(
            state.modal,
            Some(Modal::NewWorkspace(ref modal)) if modal.pending
        ));

        // 创建失败：保留弹窗并显示错误，同时换新的幂等键。
        let key_before = match &state.modal {
            Some(Modal::NewWorkspace(modal)) => modal.idempotency_key.clone(),
            _ => unreachable!(),
        };
        state.on_rpc_result(
            "workspace.create.request",
            json!({"workspace": null, "error": "Directory does not exist"}),
        );
        assert!(matches!(
            state.modal,
            Some(Modal::NewWorkspace(ref modal))
                if !modal.pending
                    && modal.error.as_deref() == Some("Directory does not exist")
                    && modal.idempotency_key != key_before
        ));

        // 成功：加入列表、关闭弹窗并选中新 Workspace。
        let actions = state.on_rpc_result(
            "workspace.create.request",
            json!({
                "workspace": {
                    "id": "wks_new",
                    "projectId": "prj_1",
                    "projectDisplayName": "repo",
                    "name": "new-worktree",
                    "title": "New Worktree",
                    "workspaceDirectory": "/tmp/new-worktree",
                    "status": "done",
                    "labels": []
                },
                "error": null
            }),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.selected_workspace.as_deref(), Some("wks_new"));
        assert!(state.workspaces.iter().any(|ws| ws.id == "wks_new"));
        assert_eq!(state.status_message, "Created workspace New Worktree");
        let _ = actions;

        // Directory kind 请求。
        let mut directory_modal = crate::state::NewWorkspaceModal {
            idempotency_key: "dir-key".to_owned(),
            ..Default::default()
        };
        directory_modal.path.set_text("/tmp/plain-dir");
        directory_modal.title.set_text("Plain Dir");
        state.modal = Some(StateModal::NewWorkspace(directory_modal));
        let actions = state.submit_new_workspace_modal();
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == "workspace.create.request"
                    && params["source"]["kind"] == "directory"
                    && params["source"]["path"] == "/tmp/plain-dir"
                    && params["title"] == "Plain Dir"
                    && params["idempotencyKey"] == "dir-key"
        ));
    }

    #[test]
    fn new_workspace_modal_routes_creation_to_selected_host() {
        use crate::state::{HostInfo, Modal as StateModal, WorkspaceField};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.hosts.push(HostInfo {
            id: "node-1".to_owned(),
            label: "t14".to_owned(),
            server_id: "srv-remote".to_owned(),
            version: None,
        });
        state.open_new_workspace_modal();
        // Default host is the current workspace's host (local here).
        assert!(matches!(
            &state.modal,
            Some(StateModal::NewWorkspace(modal))
                if modal.selected_host_id() == "local"
        ));
        render(&mut state, 120, 36);

        // Tab backwards from Path lands on Kind, then Host; → picks t14.
        input::handle_key(&mut state, KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        assert!(matches!(
            &state.modal,
            Some(StateModal::NewWorkspace(modal)) if modal.field == WorkspaceField::Host
        ));
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        assert!(matches!(
            &state.modal,
            Some(StateModal::NewWorkspace(modal)) if modal.selected_host_id() == "node-1"
        ));
        // Paste while a toggle field is focused must not leak into Path.
        let path_before = match &state.modal {
            Some(StateModal::NewWorkspace(modal)) => modal.path.text().to_owned(),
            _ => unreachable!(),
        };
        input::handle_paste(&mut state, "/evil");
        assert!(matches!(
            &state.modal,
            Some(StateModal::NewWorkspace(modal)) if modal.path.text() == path_before
        ));

        if let Some(StateModal::NewWorkspace(modal)) = &mut state.modal {
            modal.path.set_text("/tmp/remote-proj");
        }
        let actions = state.submit_new_workspace_modal();
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { host_id, method, params, .. })]
                if host_id == "node-1"
                    && method == "workspace.create.request"
                    && params["source"]["kind"] == "directory"
                    && params["source"]["path"] == "/tmp/remote-proj"
        ));

        // The created workspace is tagged with the routed host on success.
        state.on_rpc_result_for_host(
            "workspace.create.request",
            json!({
                "workspace": {
                    "id": "wks_remote_new",
                    "projectId": "prj_9",
                    "projectDisplayName": "remote-proj",
                    "name": "remote-proj",
                    "workspaceDirectory": "/tmp/remote-proj",
                    "status": "done",
                    "labels": []
                },
                "error": null
            }),
            "node-1",
        );
        let created = state
            .workspaces
            .iter()
            .find(|workspace| workspace.id == "wks_remote_new")
            .expect("created remote workspace");
        assert_eq!(created.host_id, "node-1");
        assert_eq!(state.selected_workspace.as_deref(), Some("wks_remote_new"));
    }

    #[test]
    fn new_workspace_directory_suggestions_render_hover_click_scroll_and_narrow() {
        use crate::client::ClientEvent;
        use crate::state::{Action, Modal};
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };

        fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![crate::command_center::DIRECTORY_SUGGESTIONS_METHOD.to_owned()],
        );
        state.open_new_workspace_modal();
        if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
            modal.path.set_text("/home/proj");
        }
        state.sync_new_workspace_directory_suggestions();
        let request = (0..5)
            .find_map(|_| {
                state
                    .poll_new_workspace_directory_suggestions()
                    .into_iter()
                    .next()
            })
            .expect("suggestions request");
        let (request_id, host_id, method, params) = match &request {
            Action::Rpc(crate::state::RpcRequest {
                request_id,
                host_id,
                method,
                params,
            }) => (request_id.clone(), host_id.clone(), method.clone(), params.clone()),
            other => panic!("expected RPC, got {other:?}"),
        };
        assert_eq!(params["cwd"], "/home/");
        assert_eq!(params["query"], "proj");
        state.on_client_event(ClientEvent::RpcResult {
            host_id,
            method,
            request_id,
            result: json!({
                "entries": [
                    {"path": "projects", "kind": "directory"},
                    {"path": "notes.txt", "kind": "file"},
                    {"path": "prompts", "kind": "directory"}
                ],
                "directories": ["projects", "prompts"],
                "error": null,
                "requestId": "req-1"
            }),
        });

        let text = render_text(&mut state, 120, 36);
        assert!(text.contains("projects/"), "row missing:\n{text}");
        assert!(text.contains("/home/projects/"), "full path missing:\n{text}");
        assert!(!text.contains("notes.txt"), "files must not be listed:\n{text}");
        let modal_layout = state.layout.modal.clone().expect("modal layout");
        assert_eq!(modal_layout.new_workspace_dir_rows.len(), 2);
        let (row_y, index) = modal_layout.new_workspace_dir_rows[0];
        assert_eq!(index, 0);
        assert!(modal_layout.rect.x + 2 < modal_layout.rect.right());
        assert!(row_y >= modal_layout.rect.y && row_y < modal_layout.rect.bottom());

        // Hover highlights the suggestion row and exposes its Enter shortcut.
        let hover_x = modal_layout.rect.x + 2;
        let _ = input::handle_mouse(&mut state, mouse(MouseEventKind::Moved, hover_x, row_y));
        render(&mut state, 120, 36);
        assert_eq!(
            state.hover_target,
            Some(crate::state::ClickKind::NewWorkspaceDirectorySuggestion(0))
        );
        assert_eq!(
            crate::state::ClickKind::NewWorkspaceDirectorySuggestion(0).shortcut_hint(),
            Some("Enter")
        );

        // Clicking applies the directory (with trailing slash), never submits.
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), hover_x, row_y),
        );
        assert!(actions.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::NewWorkspace(modal))
                if modal.path.text() == "/home/projects/"
                    && modal.path.cursor() == "/home/projects/".len()
                    && !modal.pending
                    && modal.dir_entries.is_empty()
        ));
        let child = (0..5)
            .find_map(|_| {
                state
                    .poll_new_workspace_directory_suggestions()
                    .into_iter()
                    .next()
            })
            .expect("children request after click");
        let (child_id, child_host, child_method, child_params) = match &child {
            Action::Rpc(crate::state::RpcRequest {
                request_id,
                host_id,
                method,
                params,
            }) => (request_id.clone(), host_id.clone(), method.clone(), params.clone()),
            other => panic!("expected RPC, got {other:?}"),
        };
        assert_eq!(child_params["cwd"], "/home/projects/");
        assert_eq!(child_params["query"], "");
        state.on_client_event(ClientEvent::RpcResult {
            host_id: child_host,
            method: child_method,
            request_id: child_id,
            result: json!({
                "entries": [
                    {"path": "a", "kind": "directory"},
                    {"path": "b", "kind": "directory"},
                    {"path": "c", "kind": "directory"},
                    {"path": "d", "kind": "directory"},
                    {"path": "e", "kind": "directory"},
                    {"path": "f", "kind": "directory"},
                    {"path": "g", "kind": "directory"},
                    {"path": "h", "kind": "directory"},
                    {"path": "i", "kind": "directory"},
                    {"path": "j", "kind": "directory"}
                ],
                "error": null
            }),
        });
        render(&mut state, 120, 36);
        // Wheel scroll moves suggestion selection on the open modal.
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::ScrollDown, hover_x, row_y),
        );
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::ScrollDown, hover_x, row_y),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::NewWorkspace(modal)) if modal.dir_selected == 2
        ));
        // Keyboard navigation keeps selection visible in narrow/short terminals.
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL),
        );
        for (width, height) in [(80, 24), (40, 12), (32, 10)] {
            render(&mut state, width, height);
            let modal_layout = state.layout.modal.clone().expect("modal layout");
            assert!(modal_layout.rect.right() <= width);
            assert!(modal_layout.rect.bottom() <= height);
            if width >= 40 && height >= 12 {
                assert!(
                    modal_layout
                        .new_workspace_dir_rows
                        .iter()
                        .any(|(_, index)| *index == 3),
                    "selected row must stay visible at {width}x{height}: {:?}",
                    modal_layout.new_workspace_dir_rows
                );
                let text = render_text(&mut state, width, height);
                assert!(text.contains("d/"), "row missing at {width}x{height}:\n{text}");
            }
        }

        // Old daemon (no capability) degrades to plain input with a notice.
        let mut old = sample_state();
        old.open_new_workspace_modal();
        if let Some(Modal::NewWorkspace(modal)) = &mut old.modal {
            modal.path.set_text("/home/legacy");
        }
        old.sync_new_workspace_directory_suggestions();
        assert!(old.poll_new_workspace_directory_suggestions().is_empty());
        let text = render_text(&mut old, 80, 24);
        let compact: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(compact.contains("不支持目录建议"), "{text}");
        let _ = input::handle_key(
            &mut old,
            KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &old.modal,
            Some(Modal::NewWorkspace(modal)) if modal.path.text() == "/home/legacyx"
        ));
    }

    #[test]
    fn ctrl_enter_sends_without_queueing_running_agent_message() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.mode = InputMode::Insert;
        state.composer.set_text("follow up after this turn");
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
        );
        assert!(
            matches!(
                actions.as_slice(),
                [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                    if method == "agent.message.send.request"
                        && params["agentId"] == "agent-1"
                        && params["text"] == "follow up after this turn"
                        && params["activeTurnBehavior"] == "steer"
            ),
            "空闲 Agent 下 Ctrl+J 等同普通发送: {actions:?}"
        );
        assert_eq!(state.status_message, "Sending message…");
        assert!(state.composer.is_empty());

        state.on_rpc_result("agent.message.send.request", json!({ "accepted": true }));
        assert_eq!(state.status_message, "Message sent");
    }

    #[test]
    fn composer_insert_title_and_status_show_alt_enter_without_tmux_config() {
        let compact = |text: &str| {
            text.chars()
                .filter(|ch| !ch.is_whitespace())
                .collect::<String>()
        };
        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.mode = InputMode::Insert;
        for (width, height) in [(160, 40), (80, 24)] {
            let rendered = render_text(&mut state, width, height);
            let flat = compact(&rendered);
            assert!(
                !flat.contains("Shift/Alt+Enter") && !flat.contains("extended-keys"),
                "Composer UI at {width}x{height} must not require Shift+Enter/tmux config:\n{rendered}"
            );
            assert!(
                flat.contains("Alt+Enter"),
                "Composer UI at {width}x{height} should show Alt+Enter newline hint:\n{rendered}"
            );
        }
        let wide = render_text(&mut state, 160, 40);
        let wide_flat = compact(&wide);
        assert!(
            wide_flat.contains(&compact(
                "Composer · Insert (Enter 发送 · Ctrl+J 暂存 · Alt+Enter 换行 · Esc 返回)"
            )),
            "Composer Insert title should promote Alt+Enter:\n{wide}"
        );
        assert!(
            wide_flat.contains(&compact("[Alt+Enter]换行")),
            "running Insert status bar should show Alt+Enter:\n{wide}"
        );
        state.agents[0].status = "idle".to_owned();
        let idle = render_text(&mut state, 160, 40);
        assert!(
            compact(&idle).contains(&compact("[Alt+Enter]换行")),
            "idle Insert status bar should show Alt+Enter:\n{idle}"
        );
    }

    #[test]
    fn ctrl_j_queues_running_agent_message_and_shows_hint_when_running() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.mode = InputMode::Insert;

        // 运行态 Insert 底部提示也应包含暂存快捷键提示（只有 Ctrl+J）。
        let rendered = render_text(&mut state, 140, 36);
        assert!(
            rendered.contains("[Ctrl+J]") && rendered.contains("Ctrl+J 暂"),
            "running insert status bar and composer title should show queue hint:\n{rendered}"
        );
        assert!(
            !rendered.contains("Ctrl+Enter/J") && !rendered.contains("Ctrl+Enter/Ctrl+J"),
            "running insert hint should not mention Ctrl+Enter:\n{rendered}"
        );

        state.composer.set_text("queued via ctrl+j");
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == "agent.message.send.request"
                    && params["agentId"] == "agent-1"
                    && params["text"] == "queued via ctrl+j"
                    && params["activeTurnBehavior"] == "queue"
        ));
        let queued_id = actions[0]
            .rpc_request_id()
            .expect("queued request id")
            .to_owned();
        assert_eq!(state.status_message, "Message queued");
        assert!(state.composer.is_empty());

        state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            method: "agent.message.send.request".to_owned(),
            request_id: queued_id,
            result: json!({ "accepted": true }),
        });
        assert_eq!(state.status_message, "Message queued");

        // 空闲 Agent：Ctrl+J 等同普通发送。
        state.selected_agent = Some("agent-2".to_owned());
        state.composer.set_text("send via ctrl+j");
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == "agent.message.send.request"
                    && params["agentId"] == "agent-2"
                    && params["text"] == "send via ctrl+j"
                    && params.get("activeTurnBehavior").is_none()
        ));
        assert_eq!(state.status_message, "Sending message…");
        state.on_rpc_result("agent.message.send.request", json!({ "accepted": true }));
        assert_eq!(state.status_message, "Message sent");
    }

    #[test]
    fn alt_h_l_moves_current_tab_in_tab_bar() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        render(&mut state, 120, 36);
        let before: Vec<String> = state
            .layout
            .tab_items
            .iter()
            .map(|(_, id)| id.clone())
            .collect();
        assert_eq!(before.len(), 2);
        state.selected_agent = Some(before[0].clone());

        // Alt+L 向右移动当前 Tab。
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('l'), KeyModifiers::ALT),
        );
        render(&mut state, 120, 36);
        let after: Vec<String> = state
            .layout
            .tab_items
            .iter()
            .map(|(_, id)| id.clone())
            .collect();
        assert_eq!(after, [before[1].clone(), before[0].clone()]);

        // Alt+H 移回原位。
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('h'), KeyModifiers::ALT),
        );
        render(&mut state, 120, 36);
        let restored: Vec<String> = state
            .layout
            .tab_items
            .iter()
            .map(|(_, id)| id.clone())
            .collect();
        assert_eq!(restored, before);
        assert_eq!(state.selected_agent.as_deref(), Some(before[0].as_str()));
    }

    #[test]
    fn lowercase_h_l_switches_tabs_and_upper_r_renames_current_tab() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        render(&mut state, 120, 36);
        let tabs: Vec<String> = state
            .layout
            .tab_items
            .iter()
            .map(|(_, id)| id.clone())
            .collect();
        assert_eq!(tabs.len(), 2);
        state.selected_agent = Some(tabs[0].clone());

        // 小写 h / l 切换 Tab。
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE),
        );
        assert_eq!(state.selected_agent.as_deref(), Some(tabs[1].as_str()));
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE),
        );
        assert_eq!(state.selected_agent.as_deref(), Some(tabs[0].as_str()));

        // 主区焦点下 R 打开重命名 Agent Tab 弹窗并预填标题；Ctrl+U 清空后输入新名并 Enter 提交。
        state.focus = crate::state::Focus::Timeline;
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('R'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameAgent(modal)) if !modal.name.text().is_empty()
        ));
        render(&mut state, 120, 36);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        for ch in "renamed".chars() {
            input::handle_key(
                &mut state,
                KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
            );
        }
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == "agent.update.request"
                    && params["agentId"] == tabs[0].as_str()
                    && params["name"] == "renamed"
        ));
        // 等待响应期间 Esc 不关闭弹窗。
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(matches!(state.modal, Some(Modal::RenameAgent(_))));

        state.on_rpc_result(
            "agent.update.request",
            json!({"agentId": tabs[0], "accepted": true}),
        );
        assert!(state.modal.is_none());
        assert_eq!(
            state.agent_by_id(&tabs[0]).unwrap().title.as_deref(),
            Some("renamed")
        );
    }

    #[test]
    fn upper_r_in_sidebar_renames_current_workspace() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        assert_eq!(state.focus, crate::state::Focus::Sidebar);

        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('R'), KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert!(matches!(
            &state.modal,
            Some(Modal::RenameWorkspace(modal))
                if modal.workspace_id == "wks_1" && modal.name.text() == "ait"
        ));
        render(&mut state, 120, 36);
        render(&mut state, 80, 24);

        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        for ch in "renamed-ws".chars() {
            input::handle_key(
                &mut state,
                KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
            );
        }
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { host_id, method, params, .. })]
                if host_id == "local"
                    && method == "workspace.title.set.request"
                    && params["workspaceId"] == "wks_1"
                    && params["title"] == "renamed-ws"
        ));
        // 等待响应期间 Esc 不关闭弹窗。
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(matches!(state.modal, Some(Modal::RenameWorkspace(_))));

        state.on_rpc_result(
            "workspace.title.set.request",
            json!({"workspaceId": "wks_1", "accepted": true, "title": "renamed-ws"}),
        );
        assert!(state.modal.is_none());
        assert_eq!(
            state
                .workspaces
                .iter()
                .find(|workspace| workspace.id == "wks_1")
                .unwrap()
                .display_name(),
            "renamed-ws"
        );
        assert_eq!(state.status_message, "Workspace renamed");
    }

    #[test]
    fn renders_permission_bar_composer_and_modals() {
        let mut state = sample_state();
        render(&mut state, 120, 36);

        state.modal = Some(Modal::NewAgent(crate::state::NewAgentModal {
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
                ..Default::default()
            },
            ..Default::default()
        }));
        render(&mut state, 120, 36);
        render(&mut state, 80, 24);

        // NewAgent global model search results render at 80x24 without panic.
        state.provider_models_cache.insert(
            "codex".to_owned(),
            vec![crate::client::protocol::ModelInfo {
                id: "gpt-5".to_owned(),
                label: "GPT-5".to_owned(),
                thinking_options: vec![],
                default_thinking_option_id: None,
            }],
        );
        state.modal = Some(Modal::NewAgent(crate::state::NewAgentModal {
            selector: crate::state::ModelSelectorState {
                providers: vec![crate::client::protocol::ProviderInfo {
                    provider: "codex".to_owned(),
                    available: true,
                    error: None,
                }],
                search_filter: "gpt".to_owned(),
                ..Default::default()
            },
            focus: crate::state::ModalFocus::Search,
            ..Default::default()
        }));
        render(&mut state, 80, 24);
        render(&mut state, 120, 36);

        state.modal = Some(Modal::Help);
        render(&mut state, 120, 36);

        // Only another agent has a pending approval.
        state.modal = None;
        state.selected_agent = Some("agent-2".to_owned());
        render(&mut state, 120, 36);

        // Tiny terminal fallback.
        render(&mut state, 16, 6);
    }

    fn frame_text_of(state: &mut AppState, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, state)).unwrap();
        let buffer = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..height {
            for x in 0..width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn render_help_text(width: u16, height: u16) -> String {
        let mut state = sample_state();
        state.modal = Some(Modal::Help);
        frame_text_of(&mut state, width, height)
    }

    fn collect_help_text(width: u16, height: u16) -> String {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut state = sample_state();
        state.modal = Some(Modal::Help);
        state.help_scroll = 0;
        state.help_page_rows = 0;
        let mut all = String::new();
        let mut last_scroll = None;
        loop {
            let frame = frame_text_of(&mut state, width, height);
            let scroll = state.help_scroll;
            if last_scroll == Some(scroll) {
                break;
            }
            // 逐页拼接时去掉模态框首尾边框/标题/翻页提示，避免跨页标题或条目被边框文本打断。
            let lines: Vec<&str> = frame.lines().collect();
            if lines.len() > 2 {
                for line in &lines[1..lines.len() - 1] {
                    all.push_str(line);
                    all.push('\n');
                }
            } else {
                all.push_str(&frame);
            }
            last_scroll = Some(scroll);
            input::handle_key(
                &mut state,
                KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
            );
        }
        all
    }

    fn flatten_help(text: &str) -> String {
        text.chars()
            .filter(|ch| {
                !ch.is_whitespace()
                    && !matches!(
                        ch,
                        '┌' | '┐'
                            | '└'
                            | '┘'
                            | '│'
                            | '─'
                            | '┏'
                            | '┓'
                            | '┗'
                            | '┛'
                            | '┃'
                            | '━'
                            | '▍'
                    )
            })
            .collect()
    }

    #[test]
    fn settings_modal_size_matrix_real_catalog_navigation_search_and_controls() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let compact = |text: &str| -> String {
            text.chars()
                .filter(|ch| !ch.is_whitespace() && !matches!(ch, '│' | '┃' | '┏' | '┓' | '┗' | '┛' | '━' | '─'))
                .collect()
        };
        for (width, height, narrow) in
            [(120, 36, false), (80, 24, false), (60, 20, true), (80, 14, true)]
        {
            let mut state = sample_state();
            let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
            let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Char(',')));
            let text = frame_text_of(&mut state, width, height);
            let flat = compact(&text);
            let Some(Modal::Settings(modal)) = &state.modal else {
                panic!("settings modal should stay open at {width}x{height}");
            };
            assert_eq!(modal.narrow, narrow, "{width}x{height}");
            let layout = state.layout.modal.as_ref().expect("settings layout");
            assert!(layout.rect.x + layout.rect.width <= width);
            assert!(layout.rect.y + layout.rect.height <= height);
            if narrow {
                assert!(layout.settings_nav_area.is_some());
                assert!(layout.settings_detail_area.is_none());
                assert!(flat.contains("通用") && flat.contains("外观"), "{width}x{height}\n{text}");
                assert!(!flat.contains("默认发送行为"), "{width}x{height}\n{text}");
            } else {
                let nav = layout.settings_nav_area.expect("wide nav area");
                let detail = layout.settings_detail_area.expect("wide detail area");
                assert!(nav.x + nav.width <= detail.x, "{width}x{height}");
                assert!(flat.contains("应用") && flat.contains("通用"), "{width}x{height}\n{text}");
                assert!(flat.contains("默认发送行为"), "{width}x{height}\n{text}");
            }
            assert!(flat.contains("通知"), "P1 notifications section should be visible");

            // Enter narrow detail / keep wide detail and cycle the first enum.
            let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Enter));
            let _ = frame_text_of(&mut state, width, height);
            let Some(Modal::Settings(modal)) = &state.modal else {
                panic!("settings modal should stay open");
            };
            if narrow {
                assert_eq!(modal.narrow_view, crate::state::SettingsNarrowView::Detail);
            }
            assert_eq!(modal.focus, crate::state::SettingsPaneFocus::Detail);
            let detail_text = frame_text_of(&mut state, width, height);
            assert!(compact(&detail_text).contains("默认发送行为"), "{width}x{height}\n{detail_text}");
            let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Char(' ')));
            assert_eq!(
                state.settings.general.send_behavior,
                crate::settings::SendBehavior::Interrupt,
                "{width}x{height}"
            );

            // Cross-section search result renders and jumps to the target row.
            let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Char('/')));
            for ch in "外部编辑器".chars() {
                let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Char(ch)));
            }
            let search_text = frame_text_of(&mut state, width, height);
            let search_flat = compact(&search_text);
            assert!(
                search_flat.contains("编辑器与查看器") && search_flat.contains("外部编辑"),
                "{width}x{height}\n{search_text}"
            );
            let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Enter));
            let jumped = frame_text_of(&mut state, width, height);
            assert!(compact(&jumped).contains("外部编辑器命令"), "{width}x{height}\n{jumped}");
            assert!(matches!(
                &state.modal,
                Some(Modal::Settings(modal))
                    if modal.section == crate::settings::SettingsSectionId::Editor
                        && modal.focus == crate::state::SettingsPaneFocus::Detail
                        && modal.detail_selected == 0
            ));
        }
    }

    #[test]
    fn settings_diagnostics_and_about_render_real_local_and_remote_hosts() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let compact = |text: &str| -> String {
            text.chars()
                .filter(|ch| !ch.is_whitespace() && !matches!(ch, '│' | '┃' | '┏' | '┓' | '┗' | '┛' | '━' | '─'))
                .collect()
        };
        let mut state = sample_state();
        state.settings_path = Some("/tmp/ait-tui-settings-p0-test/settings.json".into());
        state.hosts.push(crate::state::HostInfo {
            id: "node-remote".to_owned(),
            label: "Remote".to_owned(),
            server_id: "srv-remote".to_owned(),
            version: Some("0.3.20".to_owned()),
        });
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Char(',')));
        // `g` then seven `j` reach About in the app group (notifications precede Online; host sections follow About).
        let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Char('g')));
        for _ in 0..7 {
            let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Char('j')));
        }
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal)) if modal.section == crate::settings::SettingsSectionId::About
        ));
        let about = compact(&frame_text_of(&mut state, 120, 36));
        assert!(about.contains("关于"), "{about}");
        assert!(about.contains("ait-tuiv"), "{about}");
        assert!(about.contains("0.3.21") && about.contains("0.3.20"), "{about}");
        assert!(about.contains("Remote"), "{about}");
        assert!(about.contains("版本不一致"), "{about}");

        // `g` returns to General, then six `j` reach Diagnostics.
        let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Char('g')));
        for _ in 0..6 {
            let _ = crate::ui::input::handle_key(&mut state, key(KeyCode::Char('j')));
        }
        assert!(matches!(
            &state.modal,
            Some(Modal::Settings(modal)) if modal.section == crate::settings::SettingsSectionId::Diagnostics
        ));
        let diagnostics = compact(&frame_text_of(&mut state, 120, 36));
        assert!(diagnostics.contains("本机客户端环境信息"), "{diagnostics}");
        assert!(diagnostics.contains("settings.json"), "{diagnostics}");
        assert!(diagnostics.contains("ws://127.0.0.1:7316/v1/ws"), "{diagnostics}");
        assert!(diagnostics.contains("已连接"), "{diagnostics}");
        assert!(diagnostics.contains("已协商"), "{diagnostics}");
        assert!(diagnostics.contains("TERM"), "{diagnostics}");
    }

    #[test]
    fn help_modal_groups_by_ui_region_and_fits_80x24() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        // 80x24：单栏顺序展示左右两栏全部内容并支持滚动，底部固定颜色图例。
        let top = render_help_text(80, 24);
        let top_flat = flatten_help(&top);
        assert!(
            top_flat.contains(&flatten_help("全局（任意位置）")),
            "help should start with global section:\n{top}"
        );
        assert!(
            top.contains("1-19/")
                && top_flat.contains(&flatten_help("j/k ↑↓ PgUp/PgDn g/G 滚动")),
            "missing scroll position/hint:\n{top}"
        );
        assert!(
            top_flat.contains(&flatten_help("Esc / ? / q / Enter 关闭")),
            "missing close hint:\n{top}"
        );
        // PageDown 10 行后位置提示更新并显示后续内容。
        let mut state = sample_state();
        state.modal = Some(Modal::Help);
        let _ = frame_text_of(&mut state, 80, 24);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        );
        let scrolled = frame_text_of(&mut state, 80, 24);
        assert!(
            scrolled.contains("11-29/"),
            "missing updated scroll position:\n{scrolled}"
        );

        let flat = flatten_help(&collect_help_text(80, 24));
        for heading in [
            "全局（任意位置）",
            "Normal 功能键",
            "顶部 Tab 栏",
            "左侧 Sidebar",
            "History（历史）",
            "Schedules（计划）",
            "任务看板（Task Board）",
            "权限审批条（Timeline 下方）",
            "文件预览 Tab",
            "Picker",
            "新建 Agent",
            "重命名 Tab",
            "新建 Workspace",
            "归档 Workspace",
            "分享文件",
            "主区 Timeline",
            "底部 Composer",
            "Bot Tab",
            "命令面板",
            "Usage",
            "Context Usage",
            "Git Changes",
            "帮助",
            "Question",
            "Permission Details",
            "Rewind",
            "Online Service",
            "弹窗：设置（, / Ctrl+,）",
            "颜色图例",
        ] {
            assert!(
                flat.contains(&flatten_help(heading)),
                "help missing heading {heading}"
            );
        }
        for entry in [
            "Ctrl+Q / Ctrl+C",
            "Ctrl+K / /",
            "Ctrl+H",
            "历史面板（Normal；Insert Composer 中 Backspace）",
            "Ctrl+Y / 右上角 ID",
            "复制当前 Agent 完整 ID 到剪贴板",
            "Y / [复制]",
            "复制选中的 Assistant / Bot 回复原始 Markdown 内容",
            "开启·关闭 Bot",
            "h / l",
            "Alt+h / l",
            "重命名当前 Tab",
            "1-9",
            "Ctrl+W",
            "PgUp / PgDn",
            "Enter / Alt+Enter",
            "Ctrl+J",
            "暂存消息到下一轮",
            "新建 Workspace",
            "归档当前 Workspace",
            "分享",
            "历史",
            "计划",
            "Ctrl+S",
            "Tab / Shift+Tab",
            "y / d",
            "o/u/D/f",
            "S/B/b/K",
            "全局 Bot 目录",
            "任务看板",
            "直接跳转对应 Agent Tab（无详情页）",
            "清除 attention / 归档确认",
            "聚焦搜索 / 应用搜索 / 清除搜索",
            "取消归档并打开 / 刷新",
            "切换字段 Host/Kind/Path/Action/Branch/Base/Title",
            "文件到达后确认附加到当前草稿",
            "回退选中 user_message（Rewind，两步确认）",
            "斜杠命令补全（行首/空白后）/ 文件与目录引用补全",
            "运行中暂存消息到下一轮（空闲时发送）",
            "Ctrl+←/→ · Alt+B/F",
            "仅关闭 Bot Tab 视图并回到 Agent Tab",
            "回答阻塞问题 / 刷新 / 返回列表",
            "确认移除或重置 / 返回设置",
            "选中文件向 Composer 插入 @路径 并进入 Insert",
            "点击底栏用度角标",
            "关闭并切换到账号级 Usage 额度弹窗",
            "比较模式 / 忽略空白 / 软换行 / 刷新",
            "滚轮滚动 3 行 / 任意点击关闭",
            "Dismiss / Skip",
            "检查状态（uncertain 时刷新）",
            "提交 agent.rewind.request（pending 锁定）",
            "复制登录 URL 到剪贴板（生成时自动复制）",
            "! pending",
            "● running",
            "○ idle",
            "空闲/未知",
            "◌ initializing",
            "✕ error",
            "· closed",
            "选中 Tab：青底黑字",
            "未选中 Tab：深色底 + 状态色",
            "Esc / Ctrl+A/E/U",
        ] {
            assert!(
                flat.contains(&flatten_help(entry)),
                "help missing entry {entry}"
            );
        }
        for stale in [
            "Ctrl+Enter 暂存",
            "Ctrl+Enter 发送",
            "Ctrl+Enter/J",
            "Shift+Enter",
            "Shift/Alt+Enter",
            "extended-keys on + csi-u",
        ] {
            assert!(
                !flat.contains(&flatten_help(stale)),
                "help still advertises removed Composer shortcut {stale}"
            );
        }

        // 120x36 宽屏双栏：顶部同时可见左右两栏，滚动可到达底部与颜色图例。
        let wide_top = flatten_help(&render_help_text(120, 36));
        assert!(wide_top.contains(&flatten_help("全局（任意位置）")));
        assert!(wide_top.contains(&flatten_help("主区 Timeline")));
        let wide_all = flatten_help(&collect_help_text(120, 36));
        for heading in [
            "顶部 Tab 栏",
            "左侧 Sidebar",
            "History（历史）",
            "Schedules（计划）",
            "任务看板（Task Board）",
            "权限审批条（Timeline 下方）",
            "文件预览 Tab",
            "主区 Timeline",
            "底部 Composer",
            "Bot Tab",
            "命令面板",
            "Usage",
            "Context Usage",
            "Git Changes",
            "帮助",
            "Question",
            "Permission Details",
            "Rewind",
            "Online Service",
            "弹窗：设置（, / Ctrl+,）",
            "颜色图例",
        ] {
            assert!(
                wide_all.contains(&flatten_help(heading)),
                "wide help missing heading {heading}"
            );
        }

        // 窄屏 / 矮屏不丢右栏与图例，PageDown 按可见行数滚动不跳行。
        for (width, height) in [(40, 12), (24, 10)] {
            let narrow = flatten_help(&collect_help_text(width, height));
            assert!(
                narrow.contains(&flatten_help("主区 Timeline")),
                "{width}x{height} dropped right column"
            );
            assert!(
                narrow.contains(&flatten_help("Online Service")),
                "{width}x{height} dropped lower sections"
            );
            assert!(
                narrow.contains(&flatten_help("颜色图例")),
                "{width}x{height} dropped legend"
            );
        }
        // 低于应用最小尺寸时走全局 too-small 提示且不 panic。
        let _ = render_help_text(16, 6);
    }

    #[test]
    fn help_modal_uses_available_width_on_wide_terminals() {
        let mut state = sample_state();
        state.modal = Some(Modal::Help);
        let _ = frame_text_of(&mut state, 200, 50);
        let rect = state.layout.modal.as_ref().expect("help modal layout").rect;
        assert_eq!(
            rect.width, 198,
            "help modal should use terminal width minus 2-col margin"
        );
        // Wider columns fit long descriptions on one line instead of wrapping tightly.
        let wide = flatten_help(&frame_text_of(&mut state, 200, 50));
        assert!(
            wide.contains(&flatten_help("退出 / 取消当前运行（无运行时退出）")),
            "wide help should show full descriptions"
        );
    }

    #[test]
    fn usage_modal_renders_quotas_history_and_keys() {
        use crate::state::UsageModal;
        use crate::usage::{UsageLedgerSummary, UsageListResult, UsageRange};

        fn frame_text(state: &mut AppState, width: u16, height: u16) -> String {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..height {
                for x in 0..width {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        }

        let mut state = sample_state();
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![
            "provider.usage.list.request".to_owned(),
            "provider.usage.ledger.request".to_owned(),
        ]);
        let actions = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('u'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        assert_eq!(actions.len(), 2);
        assert!(matches!(state.modal, Some(Modal::Usage(_))));
        state.usage.list = Some(UsageListResult::from_value(&json!({
            "fetchedAt": "2026-12-19T11:34:42Z",
            "providers": [{
                "providerId": "antigravity",
                "displayName": "Antigravity",
                "status": "available",
                "planLabel": "Pro",
                "accountLabel": "me@example.test",
                "sourceLabel": "Antigravity CLI /usage",
                "windows": [{
                    "id": "gemini-5h", "label": "Gemini Models · 5 hours",
                    "shortLabel": "5h", "usedPct": 27.7, "remainingPct": 72.3,
                    "resetsAt": "2099-12-19T12:06:36Z", "tone": "ok"
                }],
                "balances": [{
                    "id": "credits", "label": "Credits", "remaining": 400, "unit": "credits"
                }],
                "details": [{
                    "id": "api", "label": "API", "value": "Balance available"
                }]
            }]
        })));
        state.modal = Some(Modal::Usage(UsageModal {
            supports_list: true,
            supports_ledger: true,
            ledger: Some(UsageLedgerSummary::from_value(
                &json!({
                    "rows": [{
                        "key": {"provider": "codex", "model": "gpt-5", "day": "2026-12-18"},
                        "calls": 2, "failedCalls": 1, "requests": 2,
                        "inputTokens": 100, "outputTokens": 20,
                        "cacheReadTokens": 30, "cacheWriteTokens": 40,
                        "reportedCostUsd": 0.25, "costReportedRequests": 2
                    }],
                    "since": 1_700_000_000_000i64
                }),
                1_690_000_000_000i64,
            )),
            range: UsageRange::Days7,
            ledger_loading: false,
            ..Default::default()
        }));

        let text = frame_text(&mut state, 120, 40);
        assert!(text.contains("Plan Usage"), "{text}");
        assert!(text.contains("Antigravity"));
        assert!(text.contains("28% used"), "{text}");
        assert!(text.contains("Credits"));
        assert!(text.contains("Usage History"));
        assert!(text.contains("By Provider"));
        assert!(text.contains("Reported cost $0.25"));
        assert!(text.contains("7d"));

        // `t` switches percentages to remaining, `r` forces a refresh.
        input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('t'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        let text = frame_text(&mut state, 120, 40);
        assert!(text.contains("72% left"));

        let actions = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('r'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == "provider.usage.list.request"
                    && params == &json!({"forceRefresh": true})
        ));

        // `r` issued a fresh ledger request for 7d; answer it before switching range.
        state.on_rpc_result(
            "provider.usage.ledger.request",
            json!({ "rows": [], "since": 1_700_000_000_000i64 }),
        );

        // `1` switches the history range to 24h.
        let actions = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('1'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == "provider.usage.ledger.request"
                    && params["to"].as_i64().unwrap() - params["from"].as_i64().unwrap()
                        == UsageRange::Hours24.duration_ms()
        ));

        // PgDn scrolls the content; j/k now move the usage-window selection.
        let before = match &state.modal {
            Some(Modal::Usage(modal)) => modal.scroll,
            _ => 0,
        };
        input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::PageDown,
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        let after = match &state.modal {
            Some(Modal::Usage(modal)) => modal.scroll,
            _ => 0,
        };
        assert!(after > before);

        // Narrow terminal also renders without panic; Esc closes.
        let _ = frame_text(&mut state, 80, 24);
        input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Esc,
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        assert!(state.modal.is_none());
    }

    #[test]
    fn running_current_agent_shows_animated_working_indicator() {
        fn frame_text(state: &mut AppState) -> String {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
            }
            out.chars().filter(|ch| !ch.is_whitespace()).collect()
        }

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.animation_tick = 0;
        assert!(frame_text(&mut state).contains("⠋正在工作…"));
        assert!(frame_text(&mut state).contains("x/Ctrl+C停止"));
        state.animation_tick = 1;
        assert!(frame_text(&mut state).contains("⠙正在工作…"));

        // 非运行中的当前 Agent 不显示工作提示。
        state.selected_agent = Some("agent-2".to_owned());
        state.animation_tick = 0;
        assert!(!frame_text(&mut state).contains("正在工作"));
    }

    #[test]
    fn status_bar_usage_badge_renders_compactly_and_degrades_by_width() {
        fn footer(state: &mut AppState, width: u16) -> String {
            let backend = TestBackend::new(width, 24);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            (0..width)
                .map(|x| buffer[(x, 23)].symbol())
                .collect::<String>()
        }
        fn state_with_usage() -> AppState {
            let mut state = sample_state();
            state.host_registry.set_capabilities(LOCAL_HOST_ID, vec!["provider.usage.list.request".to_owned()]);
            state.usage.list = Some(crate::usage::UsageListResult::from_value(&json!({
                "fetchedAt": "2026-12-19T11:34:42Z",
                "providers": [{
                    "providerId": "codex", "displayName": "Codex", "status": "available",
                    "windows": [
                        {"id": "5h", "label": "5-hour", "shortLabel": "5h", "usedPct": 27.7},
                        {"id": "wk", "label": "Weekly", "shortLabel": "wk", "usedPct": 80.0}
                    ]
                }]
            })));
            state
        }

        let squash = |text: &str| -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        };

        // Wide: account tag + one-cell braille percentage + period, right-aligned.
        let mut state = state_with_usage();
        let wide = footer(&mut state, 120);
        let wide_flat = squash(&wide);
        assert!(wide_flat.contains("[i]输入"), "hints missing: {wide}");
        assert!(wide_flat.contains("[q]退出"), "hints truncated by badge: {wide}");
        assert!(wide.trim_end().ends_with("CO ⠃ 5h"), "badge: {wide:?}");
        assert!(!wide.contains('%'), "percent text should be one glyph: {wide:?}");

        // Medium: drops the period to save space.
        let compact = footer(&mut state, 80);
        assert!(squash(&compact).contains("[i]输入"), "hints missing: {compact}");
        assert!(compact.trim_end().ends_with("CO ⠃"), "badge: {compact:?}");
        assert!(!compact.contains("⠃ 5h"));

        // Remaining preference mirrors ait's `t` toggle.
        state.usage.display_as = crate::usage::UsageDisplayAs::Remaining;
        let remaining = footer(&mut state, 120);
        assert!(remaining.trim_end().ends_with("CO ⠿ 5h"), "badge: {remaining:?}");
        state.usage.display_as = crate::usage::UsageDisplayAs::Used;

        // Different accounts keep distinct short abbreviations.
        let mut multi_account = state_with_usage();
        multi_account.usage.list = Some(crate::usage::UsageListResult::from_value(&json!({
            "fetchedAt": "2026-12-19T11:34:42Z",
            "providers": [{
                "providerId": "codex", "displayName": "Codex", "status": "available",
                "windows": [{"id": "5h", "label": "5h", "shortLabel": "5h", "usedPct": 27.7}]
            }, {
                "providerId": "deepseek-harness", "displayName": "DeepSeek Harness",
                "status": "available",
                "windows": [{"id": "5h", "label": "5h", "shortLabel": "5h", "usedPct": 43.0}]
            }]
        })));
        let accounts = footer(&mut multi_account, 120);
        assert!(
            accounts.trim_end().ends_with("CO ⠃ 5h  DH ⠇ 5h"),
            "multi-account badge: {accounts:?}"
        );

        // Narrow terminal hides the badge so the hint row is not covered.
        let narrow = footer(&mut state, 60);
        assert!(squash(&narrow).contains("[i]输入"), "hints missing: {narrow}");
        assert!(!narrow.contains('⠃') && !narrow.contains("CO "), "badge visible: {narrow:?}");

        // No data, unsupported capability, error-only report, or disconnected: hidden.
        let mut empty = sample_state();
        empty.host_registry.set_capabilities(LOCAL_HOST_ID, vec!["provider.usage.list.request".to_owned()]);
        let row = footer(&mut empty, 120);
        assert!(!row.contains('⠃') && !row.contains("CO "), "badge visible: {row:?}");

        let mut unsupported = state_with_usage();
        unsupported.host_registry.ensure(LOCAL_HOST_ID).capabilities.clear();
        let row = footer(&mut unsupported, 120);
        assert!(!row.contains('⠃') && !row.contains("CO "), "badge visible: {row:?}");

        let mut errored = state_with_usage();
        errored.usage.list = Some(crate::usage::UsageListResult::from_value(&json!({
            "providers": [{
                "providerId": "codex", "displayName": "Codex", "status": "error",
                "error": "offline",
                "lastSuccessful": {
                    "fetchedAt": "2026-12-19T10:00:00Z",
                    "report": {
                        "status": "available",
                        "windows": [{"id": "5h", "label": "5h", "shortLabel": "5h", "usedPct": 27.7}]
                    }
                }
            }]
        })));
        let row = footer(&mut errored, 120);
        assert!(!row.contains('⠃') && !row.contains("CO "), "retained error badge shown: {row:?}");

        let mut disconnected = state_with_usage();
        disconnected.connection = ConnectionStatus::Disconnected {
            reason: "gone".to_owned(),
        };
        let row = footer(&mut disconnected, 120);
        assert!(!row.contains('⠃') && !row.contains("CO "), "disconnected badge shown: {row:?}");
    }

    #[test]
    fn clicking_status_usage_badge_opens_usage_modal() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec!["provider.usage.list.request".to_owned()]);
        state.usage.list = Some(crate::usage::UsageListResult::from_value(&json!({
            "fetchedAt": "2026-12-19T11:34:42Z",
            "providers": [{
                "providerId": "codex", "displayName": "Codex", "status": "available",
                "windows": [{"id": "5h", "label": "5h", "shortLabel": "5h", "usedPct": 27.7}]
            }]
        })));
        render(&mut state, 120, 36);
        let rect = state
            .layout
            .status_usage_badge
            .expect("clickable usage badge rect");
        assert_eq!(rect.y, 35);
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x + 1,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        };
        let actions = input::handle_mouse(&mut state, click);
        assert!(matches!(state.modal, Some(Modal::Usage(_))));
        assert!(!actions.is_empty(), "opening usage should kick off requests");
    }

    #[test]
    fn usage_modal_pin_selection_space_toggles_markers_and_badge() {
        fn render_buffers(
            state: &mut AppState,
        ) -> (String, String, ratatui::buffer::Buffer) {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer().clone();
            let modal_text: String = (1..35)
                .flat_map(|y| (1..119).map(move |x| (x, y)))
                .map(|(x, y)| buffer[(x, y)].symbol())
                .collect();
            let footer: String = (0..120).map(|x| buffer[(x, 35)].symbol()).collect();
            (modal_text, footer, buffer)
        }

        let mut state = sample_state();
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![
            "provider.usage.list.request".to_owned(),
            "provider.usage.ledger.request".to_owned(),
        ]);
        state.usage.list = Some(crate::usage::UsageListResult::from_value(&json!({
            "fetchedAt": "2026-12-19T11:34:42Z",
            "providers": [{
                "providerId": "codex", "displayName": "Codex", "status": "available",
                "windows": [
                    {"id": "5h", "label": "5-hour", "shortLabel": "5h", "usedPct": 27.7},
                    {"id": "weekly", "label": "Weekly", "shortLabel": "wk",
                     "usedPct": 43.0, "summary": true}
                ]
            }]
        })));
        input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('u'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        let key = |code| {
            crossterm::event::KeyEvent::new(code, crossterm::event::KeyModifiers::NONE)
        };

        // Default pin follows summary=true (weekly), first window is selected.
        let (text, footer, buffer) = render_buffers(&mut state);
        assert_eq!(text.matches('★').count(), 1, "pin marker: {text}");
        assert_eq!(text.matches('❯').count(), 1, "selection marker: {text}");
        let cursor_cell = buffer
            .content()
            .iter()
            .find(|cell| cell.symbol() == "❯")
            .expect("selected cursor cell");
        assert_eq!(
            cursor_cell.bg,
            crate::ui::theme::Theme::default().selected_bg,
            "selected row should have a clear highlight"
        );
        assert!(text.contains("Space pin"), "pin hint missing: {text}");
        assert!(footer.trim_end().ends_with("CO ⠇ wk"), "badge: {footer:?}");

        // Move selection to weekly, unpin it: explicit empty pins hide the badge.
        input::handle_key(&mut state, key(crossterm::event::KeyCode::Down));
        input::handle_key(&mut state, key(crossterm::event::KeyCode::Char(' ')));
        let (text, footer, buffer) = render_buffers(&mut state);
        assert_eq!(text.matches('★').count(), 0, "pin marker: {text}");
        let cursor_cell = buffer
            .content()
            .iter()
            .find(|cell| cell.symbol() == "❯")
            .expect("selected cursor cell");
        assert_eq!(
            cursor_cell.bg,
            crate::ui::theme::Theme::default().selected_bg
        );
        let footer_flat: String = footer.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(footer_flat.contains("[q]退出"), "hints: {footer:?}");
        assert!(!footer.contains('⠇') && !footer.contains("CO "), "badge: {footer:?}");

        // Pin weekly again, then add 5h: both indicators appear in pin order.
        input::handle_key(&mut state, key(crossterm::event::KeyCode::Char(' ')));
        input::handle_key(&mut state, key(crossterm::event::KeyCode::Up));
        input::handle_key(&mut state, key(crossterm::event::KeyCode::Char(' ')));
        let (text, footer, _) = render_buffers(&mut state);
        assert_eq!(text.matches('★').count(), 2, "pin markers: {text}");
        assert!(
            footer
                .trim_end()
                .ends_with("CO ⠇ wk  CO ⠃ 5h"),
            "multi-pin badge: {footer:?}"
        );
    }

    #[test]
    fn status_message_renders_left_of_timeline_bottom_border_above_composer() {
        fn render_buffer(state: &mut AppState, width: u16, height: u16) -> ratatui::buffer::Buffer {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            terminal.backend().buffer().clone()
        }
        fn row_text(buffer: &ratatui::buffer::Buffer, y: u16, width: u16) -> String {
            (0..width).map(|x| buffer[(x, y)].symbol()).collect()
        }
        fn squash(text: &str) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.status_message = "消息已发送".to_owned();
        let buffer = render_buffer(&mut state, 120, 36);
        let timeline = state.layout.timeline.expect("timeline area");
        let bottom_border_y = timeline.y + timeline.height - 1;
        let row = row_text(&buffer, bottom_border_y, 120);
        let flat = squash(&row);
        assert!(flat.contains("消息已发送"), "status missing from timeline footer: {row:?}");
        assert!(flat.contains("正在工作"), "working hint missing: {row:?}");
        let status_pos = flat.find("消息已发送").unwrap();
        let working_pos = flat.find("正在工作").unwrap();
        assert!(status_pos < working_pos, "status should stay left of working hint: {row:?}");
        let status_x = (timeline.x..timeline.x + timeline.width)
            .find(|x| buffer[(*x, bottom_border_y)].symbol() == "消")
            .expect("status start column");
        assert!(
            status_x <= timeline.x + 2,
            "status should be left-aligned on the timeline border, got x={status_x}, timeline x={}",
            timeline.x
        );

        // The global bottom status row keeps only the key hints.
        let footer = squash(&row_text(&buffer, 35, 120));
        assert!(!footer.contains("消息已发送"), "footer repeats status: {footer}");
        assert!(footer.contains("[i]输入"), "footer hints missing: {footer}");
    }

    #[test]
    fn status_message_truncates_on_narrow_timeline_and_keeps_working_hint() {
        fn row_text(state: &mut AppState, width: u16, height: u16) -> (String, u16) {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let timeline = state.layout.timeline.expect("timeline area");
            let y = timeline.y + timeline.height - 1;
            let row: String = (timeline.x..timeline.x + timeline.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            (row, y)
        }
        fn squash(text: &str) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }

        let long_status = "这是一条非常长的状态提示用于验证窄宽度截断";
        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.status_message = long_status.to_owned();
        let (row, _) = row_text(&mut state, 80, 24);
        let flat = squash(&row);
        assert!(flat.contains("正在工作"), "working hint missing: {row:?}");
        assert!(flat.contains("x/Ctrl+C停止"), "working hint should stay intact: {row:?}");
        assert!(flat.contains("这是一条"), "status should remain visible truncated: {row:?}");
        assert!(!flat.contains(long_status), "status should be truncated: {row:?}");
        assert!(flat.contains('…'), "truncated status should end with ellipsis: {row:?}");
        assert!(
            flat.find("这是一条").unwrap() < flat.find("正在工作").unwrap(),
            "status should not overwrite working hint: {row:?}"
        );

        // Ultra-narrow timeline drops the status instead of covering the spinner.
        let (row, _) = row_text(&mut state, 40, 24);
        let flat = squash(&row);
        assert!(flat.contains("正在工作"), "working hint missing at narrow width: {row:?}");
    }

    #[test]
    fn long_idle_prompt_does_not_hide_status_message() {
        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.agents[0].status = "idle".to_owned();
        state.agents[0].pending_permissions.clear();
        state.agents[0].requires_attention = false;
        state.agents[0].attention_reason = None;
        if let Some(timeline) = state.timelines.get_mut("agent-1") {
            timeline.entries[0].item = json!({
                "type": "user_message",
                "text": "请帮我检查登录超时问题并顺便看一下所有认证模块里还有没有其他边界条件和潜在的超时配置问题以及相关测试"
            });
        }
        state.status_message = "消息已发送".to_owned();
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        let timeline = state.layout.timeline.expect("timeline area");
        let y = timeline.y + timeline.height - 1;
        let row: String = (timeline.x..timeline.x + timeline.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect();
        let flat: String = row.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("消息已发送"), "long prompt hid status: {row:?}");
        assert!(flat.contains("You:"), "prompt hint should remain: {row:?}");
        assert!(
            flat.find("消息已发送").unwrap() < flat.find("You:").unwrap(),
            "status should stay left of the prompt: {row:?}"
        );
    }

    #[test]
    fn bot_subview_shows_status_on_its_bottom_border() {
        use crate::bot::{BotExecution, BotStateKind, BotView};
        use crate::state::{BotModal, BotPane};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Settings,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
                    execution: BotExecution {
                        provider: "codex".to_owned(),
                        model: Some("gpt-5".to_owned()),
                        ..Default::default()
                    },
                    builtin_channel_id: "chan-1".to_owned(),
                    state: BotStateKind::Active,
                    ..Default::default()
                }),
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();
        state.status_message = "Bot 设置已保存".to_owned();
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        let row_text = |y: u16| -> String { (0..120).map(|x| buffer[(x, y)].symbol()).collect() };
        let squash = |text: &str| -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        };
        let border = squash(&row_text(34));
        assert!(border.contains("Bot设置已保存"), "subview status missing: {border}");
        let bottom = squash(&row_text(35));
        assert!(!bottom.contains("Bot设置已保存"), "bottom bar repeats status: {bottom}");
    }

    #[test]
    fn status_message_does_not_shift_layout_when_permission_bar_appears() {
        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.status_message = "消息已发送".to_owned();
        let pending = state.agents[0].pending_permissions.clone();
        let attention = (
            state.agents[0].requires_attention,
            state.agents[0].attention_reason.clone(),
        );

        state.agents[0].pending_permissions.clear();
        state.agents[0].requires_attention = false;
        state.agents[0].attention_reason = None;
        render(&mut state, 120, 36);
        assert!(state.layout.permission_bar.is_none());
        let composer_without = state.layout.composer.expect("composer");
        let timeline_without = state.layout.timeline.expect("timeline");

        state.agents[0].pending_permissions = pending;
        state.agents[0].requires_attention = attention.0;
        state.agents[0].attention_reason = attention.1;
        render(&mut state, 120, 36);
        let permission = state.layout.permission_bar.expect("permission bar");
        let composer_with = state.layout.composer.expect("composer");
        let timeline_with = state.layout.timeline.expect("timeline");
        assert_eq!(composer_without, composer_with, "composer layout must stay fixed");
        assert_eq!(
            timeline_without.y + timeline_without.height - 1 - permission.height,
            timeline_with.y + timeline_with.height - 1,
            "only the permission bar should sit between timeline footer and composer"
        );
    }

    #[test]
    fn bot_tab_shows_status_on_chat_bottom_border_above_composer() {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotView};
        use crate::state::{BotModal, BotPane};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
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
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();
        state.status_message = "消息已发送".to_owned();
        render(&mut state, 120, 36);
        let timeline = state.layout.timeline.expect("bot chat area");
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        let row_text = |y: u16| -> String {
            (0..120).map(|x| buffer[(x, y)].symbol()).collect()
        };
        let squash = |text: &str| -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        };
        let chat_footer = squash(&row_text(timeline.y + timeline.height - 1));
        assert!(chat_footer.contains("消息已发送"), "bot status missing: {chat_footer}");
        let bottom = squash(&row_text(35));
        assert!(!bottom.contains("消息已发送"), "bottom bar repeats status: {bottom}");
    }

    #[test]
    fn role_headers_are_prominent_and_completed_agent_shows_last_prompt() {
        fn render_frame(state: &mut AppState) -> (String, ratatui::buffer::Buffer) {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer().clone();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
            }
            let squashed = out.chars().filter(|ch| !ch.is_whitespace()).collect();
            (squashed, buffer)
        }

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        let (text, buffer) = render_frame(&mut state);
        assert!(buffer.content().iter().any(|cell| {
            cell.symbol() == "Y"
                && cell.bg == Color::Cyan
                && cell.fg == Color::Black
                && cell.modifier.contains(Modifier::BOLD)
        }));
        assert!(buffer.content().iter().any(|cell| {
            cell.symbol() == "A"
                && cell.bg == Color::Green
                && cell.fg == Color::Black
                && cell.modifier.contains(Modifier::BOLD)
        }));
        assert!(!text.contains("You:请帮我检查登录超时问题"));

        // 当前 Agent 完成（不再 running）后，底部边框保留最近一次用户输入。
        state.agents[0].status = "idle".to_owned();
        let (text, _) = render_frame(&mut state);
        assert!(text.contains("You:请帮我检查登录超时问题"));
    }

    #[test]
    fn mouse_clicks_navigate_sidebar_timeline_composer_permissions_and_modals() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        render(&mut state, 120, 36);

        // 1. Click tool_call row in timeline -> toggles expansion & focuses timeline.
        let timeline_rect = state.layout.timeline.expect("timeline rect");
        let (tool_y, _, _) = state
            .layout
            .timeline_rows
            .iter()
            .copied()
            .find(|(_, _, is_tool)| *is_tool)
            .expect("tool call row");
        input::handle_mouse(&mut state, left_click(timeline_rect.x + 2, tool_y));
        assert_eq!(state.focus, Focus::Timeline);
        assert!(
            state
                .timeline_views
                .get("agent-1")
                .is_some_and(|v| v.expanded.contains("tool:call-1"))
        );

        // 2. Click composer -> enters Insert mode.
        let composer_rect = state.layout.composer.expect("composer rect");
        input::handle_mouse(
            &mut state,
            left_click(composer_rect.x + 2, composer_rect.y + 1),
        );
        assert_eq!(state.mode, InputMode::Insert);

        // 3. Click agent-2 tab in top tab bar -> exits Insert, focuses Timeline, selects agent-2.
        let (tab2_rect, _) = state
            .layout
            .tab_items
            .iter()
            .find(|(_, id)| id == "agent-2")
            .cloned()
            .expect("agent-2 tab");
        let actions = input::handle_mouse(&mut state, left_click(tab2_rect.x + 1, tab2_rect.y));
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(state.focus, Focus::Timeline);
        assert_eq!(state.selected_agent.as_deref(), Some("agent-2"));
        assert!(!actions.is_empty());

        // 4. Click wks_2 in sidebar -> switches workspace & selects agent-3.
        let sidebar_rect = state.layout.sidebar.expect("sidebar rect");
        let (wks2_y, _) = state
            .layout
            .sidebar_rows
            .iter()
            .find(|(_, id)| id == "wks_2")
            .cloned()
            .expect("wks_2 row");
        input::handle_mouse(&mut state, left_click(sidebar_rect.x + 2, wks2_y));
        assert_eq!(state.focus, Focus::Sidebar);
        assert_eq!(state.selected_workspace.as_deref(), Some("wks_2"));
        assert_eq!(state.selected_agent.as_deref(), Some("agent-3"));

        // 5. Re-render on wks_2, then click pending badge -> jumps back to wks_1 / agent-1.
        render(&mut state, 120, 36);
        let badge = state.layout.pending_badge.expect("pending badge");
        input::handle_mouse(&mut state, left_click(badge.x + 1, badge.y));
        assert_eq!(state.selected_workspace.as_deref(), Some("wks_1"));
        assert_eq!(state.selected_agent.as_deref(), Some("agent-1"));

        // 6. Click [+] button in tab bar -> opens NewAgent modal.
        render(&mut state, 120, 36);
        let new_btn = state.layout.tab_new_button.expect("new tab button");
        input::handle_mouse(&mut state, left_click(new_btn.x + 1, new_btn.y));
        assert!(matches!(state.modal, Some(Modal::NewAgent(_))));
        state.modal = None;

        // 6b. Ctrl+W & click × -> emits ArchiveAgent and reselects neighbor on rpc result.
        let actions = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('w'),
                KeyModifiers::CONTROL,
            ),
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == "agent.archive.request" && params["agentId"] == "agent-1"
        )));
        let (close2_rect, _) = state
            .layout
            .tab_close_buttons
            .iter()
            .find(|(_, id)| id == "agent-2")
            .cloned()
            .expect("agent-2 close button");
        let actions = input::handle_mouse(&mut state, left_click(close2_rect.x, close2_rect.y));
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == "agent.archive.request" && params["agentId"] == "agent-2"
        )));

        // 7. Re-render on agent-1, click Allow button -> emits ResolvePermission(allow).
        render(&mut state, 120, 36);
        let allow_btn = state.layout.permission_allow.expect("allow button");
        let actions = input::handle_mouse(&mut state, left_click(allow_btn.x + 1, allow_btn.y));
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == "agent.permission.resolve.request"
                    && params["response"]["behavior"] == "allow"
        )));

        // 6. NewAgent modal: click provider, model, prompt, and outside to close.
        state.modal = Some(Modal::NewAgent(crate::state::NewAgentModal {
            selector: crate::state::ModelSelectorState {
                providers: vec![
                    crate::client::protocol::ProviderInfo {
                        provider: "codex".to_owned(),
                        available: true,
                        error: None,
                    },
                    crate::client::protocol::ProviderInfo {
                        provider: "opencode".to_owned(),
                        available: true,
                        error: None,
                    },
                ],
                models: vec![
                    crate::client::protocol::ModelInfo {
                        id: "m1".to_owned(),
                        label: "Model 1".to_owned(),
                        thinking_options: vec![],
                        default_thinking_option_id: None,
                    },
                    crate::client::protocol::ModelInfo {
                        id: "m2".to_owned(),
                        label: "Model 2".to_owned(),
                        thinking_options: vec![],
                        default_thinking_option_id: None,
                    },
                ],
                ..Default::default()
            },
            ..Default::default()
        }));
        render(&mut state, 120, 36);
        let modal_layout = state.layout.modal.clone().expect("modal layout");
        let (p1_y, _) = modal_layout.provider_rows[1];
        let actions = input::handle_mouse(&mut state, left_click(modal_layout.rect.x + 2, p1_y));
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == "provider.models.list.request" && params["provider"] == "opencode"
        )));
        let prompt_area = modal_layout.prompt_area.expect("prompt area");
        input::handle_mouse(&mut state, left_click(prompt_area.x + 2, prompt_area.y));
        assert!(matches!(
            state.modal,
            Some(Modal::NewAgent(ref m)) if m.focus == crate::state::ModalFocus::Prompt
        ));
        // Click outside modal -> closes it.
        input::handle_mouse(&mut state, left_click(0, 0));
        assert!(state.modal.is_none());
    }

    #[test]
    fn sidebar_grouping_matches_ait_status_and_project_modes_with_collapse() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        // Default Status mode groups WORKSPACES: wks_1 (Needs input), wks_2 (Done).
        let groups = state.sidebar_groups();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].label, "Needs input");
        assert_eq!(groups[0].items[0].workspace_id, "wks_1");
        assert_eq!(groups[0].items[0].agent_count, 2);
        assert_eq!(groups[1].label, "Done");
        assert_eq!(groups[1].items[0].workspace_id, "wks_2");

        // Render and click group header -> collapses Needs input group.
        render(&mut state, 120, 36);
        let (group_y, group_key) = state.layout.sidebar_group_rows[0].clone();
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        input::handle_mouse(&mut state, left_click(sidebar.x + 2, group_y));
        assert!(state.collapsed_groups.contains(&group_key));
        // Collapsed group workspaces are skipped in ordered_workspace_ids.
        assert_eq!(state.ordered_workspace_ids(), vec!["wks_2".to_owned()]);

        // Click sidebar header -> switches to Project mode (both workspaces under project "ait").
        let header = state.layout.sidebar_header.expect("sidebar header");
        input::handle_mouse(&mut state, left_click(header.x + 2, header.y));
        assert_eq!(
            state.sidebar_group_mode,
            crate::state::SidebarGroupMode::Project
        );
        let project_groups = state.sidebar_groups();
        assert_eq!(project_groups.len(), 1);
        assert_eq!(project_groups[0].label, "ait");
        assert_eq!(project_groups[0].items.len(), 2);
    }

    #[test]
    fn composer_subagents_control_renders_hover_and_click_opens_picker() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn moved(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn frame_buffer(state: &mut AppState) -> ratatui::buffer::Buffer {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            terminal.backend().buffer().clone()
        }

        let mut state = sample_state();
        state.agents.push(AgentSnapshot {
            id: "agent-child".to_owned(),
            provider: "codex".to_owned(),
            cwd: "/tmp/ait".to_owned(),
            workspace_id: Some("wks_1".to_owned()),
            status: "running".to_owned(),
            title: Some("child-task".to_owned()),
            parent_agent_id: Some("agent-1".to_owned()),
            updated_at: Some("2026-12-20T09:00:00Z".to_owned()),
            ..Default::default()
        });
        state.selected_agent = Some("agent-1".to_owned());
        render(&mut state, 120, 36);
        let rect = state
            .layout
            .composer_subagents
            .expect("subagents control rect");
        let buffer = frame_buffer(&mut state);
        let mut row_text = String::new();
        for x in rect.x..rect.x + rect.width {
            row_text.push_str(buffer[(x, rect.y)].symbol());
        }
        assert!(
            row_text.contains("Subagents: 1 (1 running) ▾"),
            "unexpected subagents control text: {row_text:?}"
        );

        // Hovering underlines the control.
        input::handle_mouse(&mut state, moved(rect.x + 1, rect.y));
        assert_eq!(state.hover_target, Some(ClickKind::ComposerSubagents));
        let buffer = frame_buffer(&mut state);
        let underlined: String = (rect.x..rect.x + rect.width)
            .filter(|x| buffer[(*x, rect.y)].modifier.contains(Modifier::UNDERLINED))
            .map(|x| buffer[(x, rect.y)].symbol())
            .collect();
        assert!(underlined.contains("Subagents"), "{underlined:?}");

        // Clicking opens the subagent picker and Enter opens the child tab.
        let actions = input::handle_mouse(&mut state, left_click(rect.x + 1, rect.y));
        assert!(actions.is_empty());
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(matches!(
                    &picker.kind,
                    crate::state::PickerKind::Subagent { parent_agent_id }
                        if parent_agent_id == "agent-1"
                ));
                assert_eq!(picker.options[0].id, "agent-child");
            }
            other => panic!("expected subagent picker, got {other:?}"),
        }
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == "agent.timeline.set_subscription.request"
                    && params["agentIds"][0] == "agent-child"
        )));
        assert_eq!(state.selected_agent.as_deref(), Some("agent-child"));
        assert!(state.open_subagent_tabs.contains("agent-child"));

        render(&mut state, 120, 36);
        assert!(
            state
                .layout
                .tab_items
                .iter()
                .any(|(_, id)| id == "agent-child"),
            "opened subagent should appear in the tab bar"
        );
        let buffer = frame_buffer(&mut state);
        let mut frame_text = String::new();
        for y in 0..36 {
            for x in 0..120 {
                frame_text.push_str(buffer[(x, y)].symbol());
            }
        }
        assert!(frame_text.contains("↳ child-task"), "{frame_text}");

        // Closing the subagent tab via × only closes the view and returns to parent.
        let (close_rect, _) = state
            .layout
            .tab_close_buttons
            .iter()
            .find(|(_, id)| id == "agent-child")
            .cloned()
            .expect("subagent close button");
        let actions = input::handle_mouse(&mut state, left_click(close_rect.x, close_rect.y));
        assert!(!actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, .. })
                if method == "agent.archive.request"
        )));
        assert!(!state.open_subagent_tabs.contains("agent-child"));
        assert_eq!(state.selected_agent.as_deref(), Some("agent-1"));
    }

    #[test]
    fn picker_hint_mentions_jk_only_for_subagent_list() {
        use crate::state::{PickerKind, PickerModal};

        let mut state = sample_state();
        state.modal = Some(Modal::Picker(PickerModal {
            kind: PickerKind::Subagent {
                parent_agent_id: "agent-1".to_owned(),
            },
            agent_id: "agent-1".to_owned(),
            provider: "codex".to_owned(),
            current_id: None,
            title: "Subagents (1)".to_owned(),
            options: vec![crate::client::protocol::SelectOption {
                id: "agent-child".to_owned(),
                label: "child-task".to_owned(),
            }],
            selected_idx: 0,
            loading: false,
            filter: String::new(),
            error: None,
        }));
        let subagent_text = render_text(&mut state, 120, 36);
        assert!(
            squash_text(&subagent_text).contains(&squash_text("↑/↓ j/k PgUp/PgDn 选择")),
            "subagent picker hint should include j/k:\n{subagent_text}"
        );

        state.modal = Some(Modal::Picker(PickerModal {
            kind: PickerKind::Model,
            agent_id: "agent-1".to_owned(),
            provider: "codex".to_owned(),
            current_id: None,
            title: "Model".to_owned(),
            options: vec![crate::client::protocol::SelectOption {
                id: "gpt-5".to_owned(),
                label: "gpt-5".to_owned(),
            }],
            selected_idx: 0,
            loading: false,
            filter: String::new(),
            error: None,
        }));
        let model_text = squash_text(&render_text(&mut state, 120, 36));
        assert!(
            model_text.contains(&squash_text("↑/↓ PgUp/PgDn 选择")),
            "model picker hint should stay without j/k:\n{model_text}"
        );
        assert!(!model_text.contains(&squash_text("↑/↓ j/k PgUp/PgDn 选择")));
    }

    #[test]
    fn bot_tab_subagents_control_renders_hover_and_click_opens_shared_picker() {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotTurn, BotView};
        use crate::state::{BotModal, BotPane};
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };

        fn moved(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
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
                    session_agent_id: Some("bot-session".to_owned()),
                    ..Default::default()
                }),
                turns: vec![BotTurn {
                    id: "turn-1".to_owned(),
                    conversation_id: "conv-1".to_owned(),
                    sequence: 1,
                    generation: 0,
                    status: "running".to_owned(),
                    created_at: "2026-12-20T10:00:00Z".to_owned(),
                    ..Default::default()
                }],
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();
        let bot_tab = crate::state::bot_tab_id("wks_1");

        render(&mut state, 120, 36);
        let rect = state
            .layout
            .composer_subagents
            .expect("bot subagents control rect");
        let buffer = {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            terminal.backend().buffer().clone()
        };
        let mut row_text = String::new();
        for x in rect.x..rect.x + rect.width {
            row_text.push_str(buffer[(x, rect.y)].symbol());
        }
        assert!(
            row_text.contains("Subagents: 1 (1 running) ▾"),
            "unexpected bot subagents control text: {row_text:?}"
        );

        input::handle_mouse(&mut state, moved(rect.x + 1, rect.y));
        assert_eq!(state.hover_target, Some(ClickKind::ComposerSubagents));
        let buffer = {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            terminal.backend().buffer().clone()
        };
        let underlined: String = (rect.x..rect.x + rect.width)
            .filter(|x| buffer[(*x, rect.y)].modifier.contains(Modifier::UNDERLINED))
            .map(|x| buffer[(x, rect.y)].symbol())
            .collect();
        assert!(underlined.contains("Subagents"), "{underlined:?}");

        // Clicking opens the shared subagent picker scoped to the Bot session.
        let actions = input::handle_mouse(&mut state, left_click(rect.x + 1, rect.y));
        assert!(actions.is_empty());
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert!(matches!(
                    &picker.kind,
                    crate::state::PickerKind::Subagent { parent_agent_id }
                        if *parent_agent_id == bot_tab
                ));
                assert_eq!(picker.options[0].id, "bot-session");
                assert!(picker.options[0].label.contains("Bot session"));
            }
            other => panic!("expected bot subagent picker, got {other:?}"),
        }
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == "agent.timeline.set_subscription.request"
                    && params["agentIds"][0] == "bot-session"
        )));
        assert_eq!(state.selected_agent.as_deref(), Some("bot-session"));
        assert!(!state.is_bot_tab_active());
        assert!(state.open_subagent_tabs.contains("bot-session"));

        // The opened hidden session renders as a subagent tab (↳ prefix) and
        // closing it is layout-only, returning to the Bot Tab.
        render(&mut state, 120, 36);
        let buffer = {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            terminal.backend().buffer().clone()
        };
        let mut frame_text = String::new();
        for y in 0..36 {
            for x in 0..120 {
                frame_text.push_str(buffer[(x, y)].symbol());
            }
            frame_text.push('\n');
        }
        assert!(frame_text.contains("↳ Bot session"), "{frame_text}");
        let (close_rect, _) = state
            .layout
            .tab_close_buttons
            .iter()
            .find(|(_, id)| id == "bot-session")
            .cloned()
            .expect("hidden session close button");
        let actions = input::handle_mouse(&mut state, left_click(close_rect.x, close_rect.y));
        assert!(
            !actions
                .iter()
                .any(|action| matches!(
                    action,
                    crate::state::Action::Rpc(crate::state::RpcRequest { method, .. })
                        if method == "agent.archive.request"
                ))
        );
        assert!(!state.open_subagent_tabs.contains("bot-session"));
        assert!(state.is_bot_tab_active());
    }

    #[test]
    fn bot_chat_renders_shared_composer_controls_and_quick_reply_hint() {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotView};
        use crate::state::{BotModal, BotPane};
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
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
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();
        render(&mut state, 120, 36);
        assert!(state.layout.composer.is_some());
        let model_rect = state
            .layout
            .composer_model
            .expect("Bot chat uses the shared composer model control");
        let text = {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        };
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("codex·gpt-5"), "{text}");
        assert!(flat.contains("y同意/继续"), "{text}");

        // Clicking Model uses the Bot adapter to open its model editor through
        // the same click target as Agent tabs.
        let actions = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: model_rect.x + 1,
                row: model_rect.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert!(
            actions
                .iter()
                .any(|action| {
                    action.rpc_method() == Some("provider.available.list.request")
                })
        );
        assert!(matches!(
            state.active_bot(),
            Some(modal)
                if modal.view == BotPane::Setup
                    && modal.editor.as_ref().is_some_and(|editor| editor.editing)
        ));
    }

    #[test]
    fn composer_bottom_controls_click_opens_picker_and_switches_agent_config() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        state.provider_models_cache.insert(
            "codex".to_owned(),
            vec![
                crate::client::protocol::ModelInfo {
                    id: "gpt-5".to_owned(),
                    label: "GPT-5".to_owned(),
                    thinking_options: vec![
                        crate::client::protocol::SelectOption {
                            id: "low".to_owned(),
                            label: "Low".to_owned(),
                        },
                        crate::client::protocol::SelectOption {
                            id: "high".to_owned(),
                            label: "High".to_owned(),
                        },
                    ],
                    default_thinking_option_id: None,
                },
                crate::client::protocol::ModelInfo {
                    id: "gpt-5-mini".to_owned(),
                    label: "GPT-5 Mini".to_owned(),
                    thinking_options: vec![],
                    default_thinking_option_id: None,
                },
            ],
        );

        render(&mut state, 120, 36);
        // 1. Click Model on bottom border -> opens model picker -> click second model.
        let model_rect = state.layout.composer_model.expect("model control rect");
        input::handle_mouse(&mut state, left_click(model_rect.x + 1, model_rect.y));
        assert!(matches!(state.modal, Some(Modal::Picker(_))));
        render(&mut state, 120, 36);
        let modal_layout = state.layout.modal.clone().expect("picker layout");
        let (row1_y, _) = modal_layout.picker_rows[1];
        let actions = input::handle_mouse(&mut state, left_click(modal_layout.rect.x + 2, row1_y));
        assert!(state.modal.is_none());
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == "agent.model.set.request" && params["modelId"] == "gpt-5-mini"
        )));

        // 2. Click Thinking on bottom border -> opens thinking picker -> click first option ("low").
        render(&mut state, 120, 36);
        let thinking_rect = state
            .layout
            .composer_thinking
            .expect("thinking control rect");
        input::handle_mouse(&mut state, left_click(thinking_rect.x + 1, thinking_rect.y));
        assert!(matches!(state.modal, Some(Modal::Picker(_))));
        render(&mut state, 120, 36);
        let modal_layout = state.layout.modal.clone().expect("picker layout");
        let (row0_y, _) = modal_layout.picker_rows[0];
        let actions = input::handle_mouse(&mut state, left_click(modal_layout.rect.x + 2, row0_y));
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == "agent.thinking.set.request"
                    && params["thinkingOptionId"] == "low"
        )));

        // 3. Click Mode on bottom border -> opens mode picker -> click second option ("plan").
        render(&mut state, 120, 36);
        let mode_rect = state.layout.composer_mode.expect("mode control rect");
        input::handle_mouse(&mut state, left_click(mode_rect.x + 1, mode_rect.y));
        assert!(matches!(state.modal, Some(Modal::Picker(_))));
        render(&mut state, 120, 36);
        let modal_layout = state.layout.modal.clone().expect("picker layout");
        let (row1_y, _) = modal_layout.picker_rows[1];
        let actions = input::handle_mouse(&mut state, left_click(modal_layout.rect.x + 2, row1_y));
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == "agent.mode.set.request" && params["modeId"] == "plan"
        )));
    }

    #[test]
    fn online_modal_renders_login_choices_and_connected_hosts() {
        let mut state = sample_state();
        let key =
            |code| crossterm::event::KeyEvent::new(code, crossterm::event::KeyModifiers::NONE);
        let actions = input::handle_key(&mut state, key(crossterm::event::KeyCode::Char('o')));
        assert!(actions.is_empty());
        render(&mut state, 100, 32);
        assert!(matches!(state.modal, Some(Modal::Online(_))));
        let layout = state.layout.modal.clone().expect("online modal layout");
        assert_eq!(layout.provider_rows.len(), 4);
        let actions = input::handle_key(&mut state, key(crossterm::event::KeyCode::Enter));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::OnlineLogin {
                entry: crate::online::Entry::Auto,
                ..
            }]
        ));

        state.apply_online_snapshot(crate::online::Snapshot {
            center: "https://aitapp.cn/api".to_owned(),
            name: "User".to_owned(),
            phase: crate::online::Phase::Online,
            hosts: vec![crate::online::Host {
                host_id: "host".to_owned(),
                name: "Workstation".to_owned(),
                platform: Some("linux".to_owned()),
                node_id: Some("node".to_owned()),
                server_id: Some("server".to_owned()),
                instance_id: Some("instance".to_owned()),
                app_version: Some("0.3.21".to_owned()),
                state: "online".to_owned(),
                features: Vec::new(),
            }],
            ..Default::default()
        });
        render(&mut state, 100, 32);
        let actions = input::handle_key(&mut state, key(crossterm::event::KeyCode::Char('x')));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::OnlineLogout]
        ));
        assert!(!state.online_active);

        state.apply_online_snapshot(crate::online::Snapshot {
            center: "https://aitapp.cn/api".to_owned(),
            phase: crate::online::Phase::SigningIn,
            browser_url: Some("https://aitapp.cn/api/v1/auth/authorize?x=1".to_owned()),
            manual_callback: true,
            awaiting_callback: true,
            ..Default::default()
        });
        render(&mut state, 100, 32);
        let layout = state.layout.modal.clone().expect("online modal layout");
        assert_eq!(layout.rect.width, 100);
        let actions = input::handle_paste(&mut state, "https://aitapp.cn/dash?code=a&state=s");
        assert!(actions.is_empty());
        let actions = input::handle_key(&mut state, key(crossterm::event::KeyCode::Enter));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::OnlineCallback { url }] if url.contains("code=a")
        ));
    }

    #[test]
    fn conversation_view_toggles_folds_and_expands_process_segment() {
        fn frame_text(state: &mut AppState) -> String {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
            }
            out.chars().filter(|ch| !ch.is_whitespace()).collect()
        }
        let key =
            |code| crossterm::event::KeyEvent::new(code, crossterm::event::KeyModifiers::NONE);

        let mut state = sample_state();
        state.focus = Focus::Timeline;
        let text = frame_text(&mut state);
        assert!(text.contains("全部"), "{text}");
        assert!(
            state
                .layout
                .timeline_rows
                .iter()
                .any(|(_, idx, _)| *idx == 3),
            "all mode should render tool call row"
        );

        input::handle_key(&mut state, key(crossterm::event::KeyCode::Char('v')));
        assert_eq!(
            state.timeline_mode,
            crate::state::timeline::TimelineMode::Conversation
        );
        let text = frame_text(&mut state);
        assert!(text.contains("对话"), "{text}");
        assert!(text.contains("1个工具调用"), "{text}");
        assert!(text.contains("1段思考"), "{text}");
        assert!(text.contains("运行中:处理中"), "{text}");
        assert!(
            state
                .layout
                .timeline_collapsed_rows
                .iter()
                .any(|(_, start, end)| *start == 2 && *end == 5),
            "process entries 2..5 should fold into one row"
        );
        assert!(
            state
                .layout
                .timeline_rows
                .iter()
                .all(|(_, idx, _)| *idx < 2),
            "folded process entries should be hidden"
        );

        // Enter on a selected folded segment expands it in place, and again collapses it.
        state
            .timeline_views
            .entry("agent-1".to_owned())
            .or_default()
            .selected_entry = Some(2);
        input::handle_key(&mut state, key(crossterm::event::KeyCode::Enter));
        let expanded_key = "process:seq:3".to_owned();
        assert!(
            state
                .timeline_views
                .get("agent-1")
                .is_some_and(|view| view.expanded.contains(&expanded_key))
        );
        let text = frame_text(&mut state);
        assert!(text.contains("收起"), "{text}");
        assert!(text.contains("[Tool]"), "{text}");
        assert!(
            state
                .layout
                .timeline_rows
                .iter()
                .any(|(_, idx, _)| *idx == 3),
            "expanded segment should render process entries"
        );

        input::handle_key(&mut state, key(crossterm::event::KeyCode::Enter));
        assert!(
            state
                .timeline_views
                .get("agent-1")
                .is_some_and(|view| !view.expanded.contains(&expanded_key))
        );
        frame_text(&mut state);
        assert!(
            state
                .layout
                .timeline_rows
                .iter()
                .all(|(_, idx, _)| *idx < 2),
            "collapsed again hides process entries"
        );

        input::handle_key(&mut state, key(crossterm::event::KeyCode::Char('v')));
        assert_eq!(
            state.timeline_mode,
            crate::state::timeline::TimelineMode::All
        );
        let text = frame_text(&mut state);
        assert!(text.contains("全部"), "{text}");
    }

    fn squash_ui(text: &str) -> String {
        text.chars().filter(|ch| !ch.is_whitespace()).collect()
    }

    fn schedule_ui_state() -> AppState {
        let mut state = sample_state();
        state.host_registry.set_capabilities(LOCAL_HOST_ID, crate::schedules::SCHEDULE_METHODS
            .iter()
            .map(|method| (*method).to_owned())
            .chain([
                "provider.available.list.request".to_owned(),
                "provider.models.list.request".to_owned(),
            ])
            .collect());
        state.host_registry.set_capabilities("local", state.host_registry.capabilities(LOCAL_HOST_ID).to_vec());
        state
    }

    fn schedule_ui_json(id: &str, extra: serde_json::Value) -> serde_json::Value {
        let mut value = json!({
            "id": id,
            "workspaceId": "wks_1",
            "name": "每日报告",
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
    fn schedules_modal_opens_empty_pauses_and_confirms_delete() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let frame_text = |state: &mut AppState, width: u16, height: u16| -> String {
            render(state, width, height);
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..height {
                for x in 0..width {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        };

        let mut state = schedule_ui_state();
        let actions = input::handle_key(&mut state, key(KeyCode::Char('S')));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, .. })]
                if method == crate::schedules::SCHEDULE_LIST_METHOD
        ));
        assert!(state.is_schedules_open());
        assert!(state.modal.is_none());
        state.on_rpc_result(
            crate::schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [], "error": null}),
        );
        let text = frame_text(&mut state, 80, 24);
        let flat = squash_ui(&text);
        assert!(flat.contains("计划"), "{text}");
        assert!(flat.contains("进行中(0)"), "{text}");
        assert!(flat.contains("已结束(0)"), "{text}");
        assert!(flat.contains("暂无计划"), "{text}");
        // Right pane stays visible while Schedules is open in the left sidebar.
        assert!(flat.contains("Composer"), "{text}");

        state.on_rpc_result(
            crate::schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [schedule_ui_json("s1", json!({}))], "error": null}),
        );
        let text = frame_text(&mut state, 120, 36);
        let flat = squash_ui(&text);
        assert!(flat.contains("每日报告"), "{text}");
        assert!(text.contains("claude"), "{text}");
        assert!(text.contains("[active]"), "{text}");

        let actions = input::handle_key(&mut state, key(KeyCode::Char(' ')));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == crate::schedules::SCHEDULE_PAUSE_METHOD
                    && params["scheduleId"] == "s1"
        ));
        state.on_rpc_result(
            crate::schedules::SCHEDULE_PAUSE_METHOD,
            json!({
                "schedule": schedule_ui_json("s1", json!({"status": "paused"})),
                "error": null
            }),
        );
        let text = frame_text(&mut state, 100, 30);
        assert!(text.contains("[paused]"), "{text}");

        input::handle_key(&mut state, key(KeyCode::Char('d')));
        let text = frame_text(&mut state, 100, 30);
        let flat = squash_ui(&text);
        assert!(flat.contains("删除计划"), "{text}");
        assert!(flat.contains("每日报告"), "{text}");
        let actions = input::handle_key(&mut state, key(KeyCode::Char('y')));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == crate::schedules::SCHEDULE_DELETE_METHOD
                    && params["scheduleId"] == "s1"
        ));
        state.on_rpc_result(
            crate::schedules::SCHEDULE_DELETE_METHOD,
            json!({"scheduleId": "s1", "error": null}),
        );
        let text = frame_text(&mut state, 80, 24);
        assert!(squash_ui(&text).contains("暂无计划"), "{text}");
    }

    #[test]
    fn schedule_detail_opens_run_agent_and_form_renders() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let frame_text = |state: &mut AppState, width: u16, height: u16| -> String {
            render(state, width, height);
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..height {
                for x in 0..width {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        };

        let mut state = schedule_ui_state();
        input::handle_key(&mut state, key(KeyCode::Char('S')));
        state.on_rpc_result(
            crate::schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [schedule_ui_json("s1", json!({
                "name": "检查任务",
                "prompt": "检查登录问题",
                "target": {"type": "agent", "agentId": "agent-1"}
            }))], "error": null}),
        );
        let actions = input::handle_key(&mut state, key(KeyCode::Enter));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == crate::schedules::SCHEDULE_INSPECT_METHOD
                    && params["scheduleId"] == "s1"
        ));
        state.on_rpc_result(
            crate::schedules::SCHEDULE_INSPECT_METHOD,
            json!({
                "schedule": schedule_ui_json("s1", json!({
                    "name": "检查任务",
                    "prompt": "检查登录问题",
                    "target": {"type": "agent", "agentId": "agent-1"},
                    "runs": [{
                        "id": "r1", "scheduledFor": "2026-12-19T10:00:00Z",
                        "startedAt": "2026-12-19T10:00:00Z",
                        "endedAt": "2026-12-19T10:00:05Z",
                        "status": "succeeded", "agentId": "agent-1",
                        "output": "done", "error": null
                    }]
                })),
                "error": null
            }),
        );
        let text = frame_text(&mut state, 100, 40);
        let flat = squash_ui(&text);
        assert!(flat.contains("检查任务"), "{text}");
        assert!(flat.contains("检查登录问题"), "{text}");
        assert!(flat.contains("运行记录(1)"), "{text}");
        assert!(text.contains("[succeeded]"), "{text}");
        assert!(flat.contains("agentagent-1"), "{text}");

        input::handle_key(&mut state, key(KeyCode::Enter));
        assert!(state.modal.is_none());
        assert_eq!(state.selected_agent.as_deref(), Some("agent-1"));
        assert_eq!(state.focus, Focus::Timeline);

        // Return to list and open the create form from the schedules list.
        state.close_schedules_panel();
        input::handle_key(&mut state, key(KeyCode::Char('S')));
        state.on_rpc_result(
            crate::schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [schedule_ui_json("s2", json!({}))], "error": null}),
        );
        input::handle_key(&mut state, key(KeyCode::Char('n')));
        assert!(matches!(
            state.schedules_panel(),
            Some(modal) if modal.view == crate::state::SchedulesView::Form
        ));
        let text = frame_text(&mut state, 120, 40);
        let flat = squash_ui(&text);
        assert!(flat.contains("新建"), "{text}");
        assert!(flat.contains("工作区"), "{text}");
        assert!(flat.contains("提示词"), "{text}");
        assert!(flat.contains("触发方式"), "{text}");
        assert!(flat.contains("Cron表达式"), "{text}");
        assert!(flat.contains("^S提交"), "{text}");
        assert!(flat.contains("Composer"), "{text}");
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(matches!(
            state.schedules_panel(),
            Some(modal) if modal.view == crate::state::SchedulesView::List
        ));
    }

    #[test]
    fn bot_modal_renders_chat_settings_editor_and_confirms() {
        use crate::bot::{
            BotChannel, BotConversation, BotExecution, BotPermissions, BotStateKind, BotTurn,
            BotTurnMessage, BotView,
        };
        use crate::state::{BotEditor, BotModal, BotPane};

        fn frame_text(state: &mut AppState, width: u16, height: u16) -> String {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..height {
                for x in 0..width {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        }
        fn squash_ui(text: &str) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }

        let mut state = sample_state();
        let modal = BotModal {
            host_id: "local".to_owned(),
            workspace_id: "wks_1".to_owned(),
            workspace_title: "bot-workspace".to_owned(),
            supported: true,
            loaded: true,
            view: BotPane::Chat,
            follow: true,
            bot: Some(BotView {
                workspace_id: "wks_1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5".to_owned()),
                    mode_id: Some("auto".to_owned()),
                    thinking: Some("high".to_owned()),
                },
                builtin_channel_id: "chan-1".to_owned(),
                state: BotStateKind::Active,
                permissions: Some(BotPermissions {
                    groups: vec![
                        "observe".to_owned(),
                        "create_agents".to_owned(),
                        "manage_agents".to_owned(),
                        "stop".to_owned(),
                        "schedules".to_owned(),
                    ],
                    manage_scope: Some("bot".to_owned()),
                    modes: vec![("codex".to_owned(), vec!["auto".to_owned()])],
                    has_agent_configs: false,
                    agent_configs: None,
                }),
                wake_scope: Some("own".to_owned()),
                created_at: "t".to_owned(),
            }),
            conversation: Some(BotConversation {
                id: "conv-1".to_owned(),
                channel_id: "chan-1".to_owned(),
                ..Default::default()
            }),
            turns: vec![BotTurn {
                id: "t1".to_owned(),
                conversation_id: "conv-1".to_owned(),
                text: "帮我看看状态".to_owned(),
                messages: vec![BotTurnMessage {
                    id: "m1".to_owned(),
                    text: "一切正常".to_owned(),
                    status: "completed".to_owned(),
                }],
                status: "completed".to_owned(),
                ..Default::default()
            }],
            history_loaded: true,
            channels: vec![BotChannel {
                id: "chan-2".to_owned(),
                kind: "telegram".to_owned(),
                enabled: true,
                access: Some("observe".to_owned()),
            }],
            memory: Some(("remember this".to_owned(), "rev".to_owned())),
            ..Default::default()
        };
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert("wks_1".to_owned(), modal);
        state.select_bot_tab();
        state.composer.set_text("下一件事");
        let bot_tab = crate::state::bot_tab_id("wks_1");
        for (width, height) in [(120, 36), (80, 24)] {
            let text = frame_text(&mut state, width, height);
            let flat = squash_ui(&text);
            assert!(flat.contains("帮我看看状态"), "{text}");
            assert!(flat.contains("一切正常"), "{text}");
            assert!(flat.contains("已启用"), "{text}");
            assert!(flat.contains("下一件事"), "{text}");
            // The Bot pane replaces the right side only; the sidebar remains visible.
            assert!(flat.contains("ait"), "sidebar missing:\n{text}");
            let tab_bar = state.layout.tab_bar.expect("tab bar layout");
            assert!(
                tab_bar.x > 0 && tab_bar.width < width,
                "tab bar should stay on the right side"
            );
            assert!(
                state.layout.tab_items.iter().any(|(_, id)| id == &bot_tab),
                "Bot tab should be visible in tab bar"
            );
        }

        // Settings view shows permissions, memory and channels.
        if let Some(modal) = state.bot_tabs.get_mut("wks_1") {
            modal.view = BotPane::Settings;
        }
        let text = frame_text(&mut state, 100, 40);
        let flat = squash_ui(&text);
        assert!(flat.contains("助手"), "{text}");
        assert!(flat.contains("rememberthis"), "{text}");
        assert!(flat.contains("Telegram"), "{text}");

        // Setup editor shows provider/model selectors.
        if let Some(modal) = state.bot_tabs.get_mut("wks_1") {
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
                    ..Default::default()
                },
                ..Default::default()
            });
        }
        let text = frame_text(&mut state, 100, 40);
        let flat = squash_ui(&text);
        assert!(flat.contains("Provider"), "{text}");
        assert!(flat.contains("gpt-5"), "{text}");

        // Confirm, memory edit and tiny terminal render without panic.
        for view in [
            BotPane::ConfirmRemove,
            BotPane::ConfirmReset,
            BotPane::MemoryEdit,
            BotPane::Chat,
        ] {
            if let Some(modal) = state.bot_tabs.get_mut("wks_1") {
                modal.view = view;
            }
            render(&mut state, 80, 24);
            render(&mut state, 120, 36);
        }
    }

    #[test]
    fn sidebar_menu_row_opens_schedules_and_bot_by_click() {
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

        fn left_click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: crossterm::event::KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        state.host_registry.set_capabilities(LOCAL_HOST_ID, crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .chain(["agent.history.get.request".to_owned()])
            .collect());
        render(&mut state, 120, 36);
        let history = state
            .layout
            .sidebar_history
            .expect("sidebar history menu rect");
        let schedules = state
            .layout
            .sidebar_schedules
            .expect("sidebar schedules menu rect");
        let bot = state.layout.sidebar_bot.expect("sidebar bot menu rect");
        assert!(
            history.y == schedules.y && schedules.y == bot.y,
            "menu items share one row"
        );
        assert!(history.x < schedules.x && schedules.x < bot.x);

        // Click History -> toggles History panel in the left sidebar (not a modal).
        let actions = input::handle_mouse(&mut state, left_click(history.x + 1, history.y));
        assert!(state.modal.is_none());
        assert!(state.is_history_open());
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == "agent.history.get.request"
                    && params["sort"][0]["key"] == "updated_at"
        )));
        // Clicking History again restores the Workspace sidebar.
        let actions = input::handle_mouse(&mut state, left_click(history.x + 1, history.y));
        assert!(actions.is_empty());
        assert!(!state.is_history_open());

        // Click Bot -> toggles global Bot directory in the left sidebar (not a modal).
        let actions = input::handle_mouse(&mut state, left_click(bot.x + 1, bot.y));
        assert!(state.modal.is_none());
        assert!(state.is_bot_directory_open());
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "wks_1"
        )));
        // Clicking Bot again restores the Workspace sidebar.
        let actions = input::handle_mouse(&mut state, left_click(bot.x + 1, bot.y));
        assert!(actions.is_empty());
        assert!(!state.is_bot_directory_open());

        // Workspace Bot pane (b) keeps the sidebar; clicking Schedules switches to left Schedules panel.
        input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('b'),
                crossterm::event::KeyModifiers::NONE,
            ),
        );
        render(&mut state, 120, 36);
        assert!(state.layout.sidebar_bot.is_some());
        let schedules = state
            .layout
            .sidebar_schedules
            .expect("sidebar schedules menu rect");
        input::handle_mouse(&mut state, left_click(schedules.x + 1, schedules.y));
        assert!(state.modal.is_none());
        assert!(state.is_schedules_open());

        state.close_schedules_panel();
        render(&mut state, 120, 36);
        let text: String = {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        };
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("历史"), "{text}");
        assert!(flat.contains("计划"), "{text}");
        assert!(flat.contains("Bot"), "{text}");
    }

    #[test]
    fn sidebar_workspace_button_returns_to_default_panel_highlights_hovers_and_truncates_narrow() {
        use crate::state::SidebarPanelKind;
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };

        fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn left_click(column: u16, row: u16) -> MouseEvent {
            mouse(MouseEventKind::Down(MouseButton::Left), column, row)
        }
        fn moved(column: u16, row: u16) -> MouseEvent {
            mouse(MouseEventKind::Moved, column, row)
        }
        fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
            KeyEvent::new(code, modifiers)
        }
        fn draw_buffer(state: &mut AppState, width: u16, height: u16) -> ratatui::buffer::Buffer {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            terminal.backend().buffer().clone()
        }
        fn compact_text(state: &mut AppState) -> String {
            render_text(state, 120, 36)
                .chars()
                .filter(|ch| !ch.is_whitespace())
                .collect()
        }

        let mut state = sample_state();
        render(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        let ws = state
            .layout
            .sidebar_workspaces
            .expect("workspaces menu button");
        let tasks = state.layout.sidebar_tasks.expect("tasks menu button");
        let search = state.layout.sidebar_search.expect("search menu button");
        let history = state.layout.sidebar_history.expect("history menu button");
        let schedules = state
            .layout
            .sidebar_schedules
            .expect("schedules menu button");
        let bot = state.layout.sidebar_bot.expect("bot menu button");
        assert_eq!(ws.x, sidebar.x + 1, "workspace button is leftmost");
        assert_eq!(ws.width, 6, "工作区 renders in full");
        assert!(
            ws.x < tasks.x
                && tasks.x < search.x
                && search.x < history.x
                && history.x < schedules.x
                && schedules.x < bot.x,
            "top menu order: {ws:?} {tasks:?} {search:?} {history:?} {schedules:?} {bot:?}"
        );
        assert_eq!(ws.y, tasks.y);
        assert_eq!(tasks.y, search.y);
        assert_eq!(search.y, history.y);
        assert_eq!(history.y, schedules.y);
        assert_eq!(schedules.y, bot.y);
        let text = compact_text(&mut state);
        assert!(text.contains("工作区"), "{text}");

        // The default Workspace view highlights the 工作区 button.
        let buffer = draw_buffer(&mut state, 120, 36);
        assert_eq!(buffer[(ws.x, ws.y)].bg, Color::Cyan);
        assert_eq!(buffer[(ws.x, ws.y)].fg, Color::Black);
        assert_ne!(buffer[(tasks.x, tasks.y)].bg, Color::Cyan);

        // Hovering 工作区 shows its W shortcut badge.
        input::handle_mouse(&mut state, moved(ws.x + 1, ws.y));
        assert_eq!(state.hover_target, Some(ClickKind::SidebarWorkspaces));
        assert_eq!(ClickKind::SidebarWorkspaces.shortcut_hint(), Some("W"));
        let text = compact_text(&mut state);
        assert!(text.contains("[W]"), "workspace hover badge missing: {text}");
        input::handle_mouse(&mut state, moved(0, 35));

        // Clicking another panel highlights it; clicking 工作区 returns and
        // highlights Workspaces again for every mutually-exclusive panel.
        for name in ["tasks", "history", "schedules", "bot"] {
            render(&mut state, 120, 36);
            let panel_btn = match name {
                "tasks" => state.layout.sidebar_tasks,
                "history" => state.layout.sidebar_history,
                "schedules" => state.layout.sidebar_schedules,
                _ => state.layout.sidebar_bot,
            }
            .expect("panel menu button");
            input::handle_mouse(
                &mut state,
                left_click(panel_btn.x + 1, panel_btn.y),
            );
            assert_ne!(
                state.active_sidebar_panel(),
                SidebarPanelKind::Workspaces,
                "clicking {name} should switch panel"
            );
            state.hover_pos = None;
            state.hover_target = None;
            let buffer = draw_buffer(&mut state, 120, 36);
            let active = match name {
                "tasks" => state.layout.sidebar_tasks.unwrap(),
                "history" => state.layout.sidebar_history.unwrap(),
                "schedules" => state.layout.sidebar_schedules.unwrap(),
                _ => state.layout.sidebar_bot.unwrap(),
            };
            assert_eq!(
                buffer[(active.x, active.y)].bg,
                Color::Cyan,
                "{name} button should be highlighted"
            );
            let ws = state.layout.sidebar_workspaces.unwrap();
            assert_ne!(
                buffer[(ws.x, ws.y)].bg,
                Color::Cyan,
                "workspace button should not stay highlighted in {name}"
            );
            input::handle_mouse(&mut state, left_click(ws.x + 1, ws.y));
            assert_eq!(
                state.active_sidebar_panel(),
                SidebarPanelKind::Workspaces,
                "clicking 工作区 should return from {name}"
            );
            assert_eq!(state.focus, Focus::Sidebar);
            assert_eq!(state.mode, InputMode::Normal);
            state.hover_pos = None;
            state.hover_target = None;
            let buffer = draw_buffer(&mut state, 120, 36);
            let ws = state.layout.sidebar_workspaces.unwrap();
            assert_eq!(buffer[(ws.x, ws.y)].bg, Color::Cyan);
        }

        // Search still opens Command Center; closing it leaves the Workspace view intact.
        render(&mut state, 120, 36);
        let search = state.layout.sidebar_search.unwrap();
        input::handle_mouse(&mut state, left_click(search.x + 1, search.y));
        assert!(matches!(state.modal, Some(Modal::CommandCenter(_))));
        input::handle_key(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.modal.is_none());
        assert_eq!(
            state.active_sidebar_panel(),
            SidebarPanelKind::Workspaces
        );

        // Settings entry remains rendered and clickable after switching back.
        render(&mut state, 120, 36);
        let settings = state
            .layout
            .sidebar_settings
            .expect("sidebar settings button");
        input::handle_mouse(&mut state, left_click(settings.x + 1, settings.y));
        assert!(matches!(state.modal, Some(Modal::Settings(_))));
        input::handle_key(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.modal.is_none());
        assert_eq!(
            state.active_sidebar_panel(),
            SidebarPanelKind::Workspaces
        );

        // W returns to Workspaces from every panel even when Sidebar focus is
        // owned by that panel's handler.
        for (code, modifiers) in [
            (KeyCode::Char('K'), KeyModifiers::NONE),
            (KeyCode::Char('h'), KeyModifiers::CONTROL),
            (KeyCode::Char('S'), KeyModifiers::NONE),
            (KeyCode::Char('B'), KeyModifiers::NONE),
        ] {
            state.focus = Focus::Timeline;
            state.mode = InputMode::Normal;
            input::handle_key(&mut state, key(code, modifiers));
            assert_ne!(
                state.active_sidebar_panel(),
                SidebarPanelKind::Workspaces,
                "{code:?} should open a panel"
            );
            let actions =
                input::handle_key(&mut state, key(KeyCode::Char('W'), KeyModifiers::NONE));
            assert!(actions.is_empty());
            assert_eq!(
                state.active_sidebar_panel(),
                SidebarPanelKind::Workspaces,
                "W should restore Workspaces from {code:?}"
            );
            assert!(state.sidebar_visible);
            assert_eq!(state.focus, Focus::Sidebar);
            assert_eq!(state.mode, InputMode::Normal);
        }

        // Standard narrow terminal keeps all six menu buttons usable and on one row.
        render(&mut state, 80, 24);
        let ws80 = state.layout.sidebar_workspaces.expect("80x24 workspaces");
        let tasks80 = state.layout.sidebar_tasks.expect("80x24 tasks");
        let search80 = state.layout.sidebar_search.expect("80x24 search");
        let history80 = state.layout.sidebar_history.expect("80x24 history");
        let schedules80 = state
            .layout
            .sidebar_schedules
            .expect("80x24 schedules");
        let bot80 = state.layout.sidebar_bot.expect("80x24 bot");
        assert!(
            ws80.x < tasks80.x
                && tasks80.x < search80.x
                && search80.x < history80.x
                && history80.x < schedules80.x
                && schedules80.x < bot80.x
        );
        assert!(ws80.y == tasks80.y && tasks80.y == bot80.y);

        // Ultra-narrow sidebar truncates trailing menus without losing 工作区.
        render(&mut state, 42, 16);
        let narrow_sidebar = state.layout.sidebar.expect("narrow sidebar");
        let ws_narrow = state
            .layout
            .sidebar_workspaces
            .expect("narrow workspaces button");
        let tasks_narrow = state.layout.sidebar_tasks.expect("narrow tasks button");
        assert_eq!(ws_narrow.x, narrow_sidebar.x + 1);
        assert_eq!(ws_narrow.width, 6);
        assert_eq!(tasks_narrow.x, ws_narrow.x + ws_narrow.width);
        assert_eq!(tasks_narrow.width, 4);
        assert!(
            tasks_narrow.x + tasks_narrow.width
                <= narrow_sidebar.x + narrow_sidebar.width
        );
        assert!(state.layout.sidebar_search.is_none());
        assert!(state.layout.sidebar_history.is_none());
        assert!(state.layout.sidebar_schedules.is_none());
        assert!(state.layout.sidebar_bot.is_none());
        input::handle_mouse(
            &mut state,
            left_click(tasks_narrow.x + 1, tasks_narrow.y),
        );
        assert!(state.is_task_board_open());
        render(&mut state, 42, 16);
        let ws_narrow = state
            .layout
            .sidebar_workspaces
            .expect("narrow task-board workspaces button");
        input::handle_mouse(&mut state, left_click(ws_narrow.x + 1, ws_narrow.y));
        assert_eq!(
            state.active_sidebar_panel(),
            SidebarPanelKind::Workspaces
        );
    }

    #[test]
    fn history_modal_renders_search_groups_and_archive_controls() {
        use chrono::{Duration, Local};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn key(code: KeyCode) -> KeyEvent {
            KeyEvent::new(code, KeyModifiers::NONE)
        }
        fn entry(id: &str, title: &str, updated: &str, archived: bool) -> serde_json::Value {
            json!({
                "agent": {
                    "id": id,
                    "provider": "codex",
                    "status": if archived { "closed" } else { "idle" },
                    "title": title,
                    "cwd": "/tmp/ait",
                    "workspaceId": "wks_1",
                    "updatedAt": updated,
                    "archivedAt": if archived { json!("2026-12-19T09:00:00Z") } else { serde_json::Value::Null }
                },
                "project": {
                    "projectKey": "/tmp/ait",
                    "projectName": "ait",
                    "workspaceName": "ait",
                    "checkout": {"cwd": "/tmp/ait", "currentBranch": "main"}
                }
            })
        }

        let mut state = sample_state();
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![
            "agent.history.get.request".to_owned(),
            "agent.archive.request".to_owned(),
            "agent.refresh.request".to_owned(),
        ]);
        state.host_registry.set_capabilities(crate::client::LOCAL_HOST_ID, state.host_registry.capabilities(LOCAL_HOST_ID).to_vec());
        render(&mut state, 120, 40);
        let history_rect = state.layout.sidebar_history.expect("history menu rect");
        input::handle_mouse(&mut state, click(history_rect.x + 1, history_rect.y));
        assert!(state.is_history_open());
        assert!(state.modal.is_none());
        render(&mut state, 80, 24);
        let now = Local::now();
        let today = now.to_rfc3339();
        let yesterday = (now - Duration::days(1)).to_rfc3339();
        state.on_rpc_result(
            "agent.history.get.request",
            json!({
                "entries": [
                    entry("agent-1", "fix-login", &today, false),
                    entry("agent-old", "archived-task", &yesterday, true)
                ],
                "pageInfo": {"nextCursor": "cursor-2", "hasMore": true}
            }),
        );
        let text = {
            let backend = TestBackend::new(120, 40);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..40 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        };
        let flat = squash_ui(&text);
        for expected in [
            "历史",
            "搜索",
            "今天",
            "昨天",
            "fix-login",
            "archived-task",
            "[已归档]",
            "归档",
            "加载更多",
            "Composer",
        ] {
            assert!(flat.contains(&squash_ui(expected)), "missing {expected}:\n{text}");
        }
        assert!(!state.layout.sidebar_history_rows.is_empty());

        // Clicking the search field focuses search; typing and Enter queries the daemon.
        let search_rect = state.layout.sidebar_history_search.unwrap();
        input::handle_mouse(&mut state, click(search_rect.x + 2, search_rect.y));
        assert!(matches!(
            state.history_panel(),
            Some(modal) if modal.focus == crate::state::HistoryFocus::Search
        ));
        input::handle_key(&mut state, key(KeyCode::Char('f')));
        input::handle_key(&mut state, key(KeyCode::Char('i')));
        let actions = input::handle_key(&mut state, key(KeyCode::Enter));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == "agent.history.get.request" && params["search"] == "fi"
        ));
        let actions = input::handle_key(&mut state, key(KeyCode::Char('x')));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { params, .. })]
                if params.get("search").is_none()
        ));

        // Archiving a running row opens inline confirmation in the sidebar, then y sends archive.
        state.on_rpc_result(
            "agent.history.get.request",
            json!({
                "entries": [{
                    "agent": {
                        "id": "agent-running",
                        "provider": "codex",
                        "status": "running",
                        "title": "running-task",
                        "cwd": "/tmp/ait",
                        "workspaceId": "wks_1",
                        "updatedAt": Local::now().to_rfc3339()
                    },
                    "project": {"projectKey": "/tmp/ait", "projectName": "ait", "workspaceName": "ait", "checkout": {"cwd": "/tmp/ait"}}
                }],
                "pageInfo": {"hasMore": false, "nextCursor": null}
            }),
        );
        render(&mut state, 120, 40);
        assert!(!state.layout.sidebar_history_rows.is_empty());
        let actions = input::handle_key(&mut state, key(KeyCode::Char('a')));
        assert!(actions.is_empty());
        assert!(matches!(
            state.history_panel(),
            Some(modal) if modal.confirm_archive.is_some()
        ));
        render(&mut state, 120, 40);
        let actions = input::handle_key(&mut state, key(KeyCode::Char('y')));
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == "agent.archive.request" && params["agentId"] == "agent-running"
        ));
        state.on_rpc_result(
            "agent.archive.request",
            json!({"agentId": "agent-running", "archivedAt": "2026-12-20T10:00:00Z"}),
        );
        let text = {
            let backend = TestBackend::new(120, 40);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..40 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        };
        assert!(squash_ui(&text).contains(&squash_ui("已归档")));
        // Esc closes the history sidebar panel.
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(!state.is_history_open());
        assert!(state.modal.is_none());
    }

    #[test]
    fn bot_tab_renders_in_tab_bar_and_mouse_switches_and_closes_without_remove() {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotView};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn click(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        let bot_tab = crate::state::bot_tab_id("wks_1");
        state.host_registry.set_capabilities(LOCAL_HOST_ID, crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect());

        // b opens the current workspace's Bot tab without hiding Agent tabs.
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "wks_1"
        )));
        {
            let modal = state.active_bot_mut().expect("bot tab active");
            modal.loaded = true;
            modal.loading = false;
            modal.view = crate::state::BotPane::Chat;
            modal.bot = Some(BotView {
                workspace_id: "wks_1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5".to_owned()),
                    ..Default::default()
                },
                builtin_channel_id: "chan-1".to_owned(),
                state: BotStateKind::Active,
                ..Default::default()
            });
            modal.conversation = Some(BotConversation {
                id: "conv-1".to_owned(),
                channel_id: "chan-1".to_owned(),
                ..Default::default()
            });
            modal.history_loaded = true;
        }
        render(&mut state, 120, 36);
        assert_eq!(
            state.layout.tab_items.len(),
            3,
            "Agent tabs and Bot tab share the tab bar"
        );
        assert!(state.layout.tab_items.iter().any(|(_, id)| id == "agent-1"));
        assert!(state.layout.tab_items.iter().any(|(_, id)| id == "agent-2"));
        let bot_item_rect = |state: &AppState| {
            state
                .layout
                .tab_items
                .iter()
                .find(|(_, id)| id == &bot_tab)
                .map(|(rect, _)| *rect)
                .expect("Bot tab item")
        };
        let bot_close_rect = |state: &AppState| {
            state
                .layout
                .tab_close_buttons
                .iter()
                .find(|(_, id)| id == &bot_tab)
                .map(|(rect, _)| *rect)
                .expect("Bot tab close button")
        };
        let bot_item = bot_item_rect(&state);
        let _ = bot_close_rect(&state);
        assert!(
            state.layout.timeline.is_some(),
            "Bot chat uses the shared Agent Tab layout"
        );
        assert!(state.layout.tab_bar.is_some());
        let text = {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..36 {
                for x in 0..120 {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        };
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("fix-login-bug"), "{text}");
        assert!(flat.contains("summarize-doc"), "{text}");
        assert!(flat.contains("Bot"), "{text}");
        assert!(flat.contains("Tab(s)"), "{text}");

        // Click the Bot tab -> active; click an Agent tab -> back to Agent view.
        input::handle_mouse(
            &mut state,
            click(MouseEventKind::Down(MouseButton::Left), bot_item.x + 2, bot_item.y),
        );
        assert!(state.is_bot_tab_active());
        assert_eq!(state.focus, Focus::Timeline);
        render(&mut state, 120, 36);
        let (agent2_rect, _) = state
            .layout
            .tab_items
            .iter()
            .find(|(_, id)| id == "agent-2")
            .cloned()
            .expect("agent-2 tab");
        input::handle_mouse(
            &mut state,
            click(
                MouseEventKind::Down(MouseButton::Left),
                agent2_rect.x + 1,
                agent2_rect.y,
            ),
        );
        assert!(!state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some("agent-2"));

        // Click the Bot tab then its × -> only the view closes, no bot.remove.
        render(&mut state, 120, 36);
        let bot_item = bot_item_rect(&state);
        input::handle_mouse(
            &mut state,
            click(MouseEventKind::Down(MouseButton::Left), bot_item.x + 2, bot_item.y),
        );
        assert!(state.is_bot_tab_active());
        render(&mut state, 120, 36);
        let bot_close = bot_close_rect(&state);
        let actions = input::handle_mouse(
            &mut state,
            click(
                MouseEventKind::Down(MouseButton::Left),
                bot_close.x,
                bot_close.y,
            ),
        );
        assert!(
            !actions.iter().any(|action| match action {
                crate::state::Action::Rpc(crate::state::RpcRequest { method, .. }) => {
                    method == "agent.archive.request" || method == crate::bot::BOT_REMOVE_METHOD
                }
                _ => false,
            }),
            "closing Bot tab is view-only: {actions:?}"
        );
        assert!(!state.has_bot_tab("wks_1"));
        assert!(!state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some("agent-2"));
        render(&mut state, 120, 36);
        assert!(state.layout.timeline.is_some(), "Agent timeline returns");

        // Middle click the Bot tab item also closes only the Bot tab view.
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE),
        );
        render(&mut state, 120, 36);
        let bot_item = bot_item_rect(&state);
        let actions = input::handle_mouse(
            &mut state,
            click(
                MouseEventKind::Down(MouseButton::Middle),
                bot_item.x + 2,
                bot_item.y,
            ),
        );
        assert!(
            !actions
                .iter()
                .any(|action| matches!(
                    action,
                    crate::state::Action::Rpc(crate::state::RpcRequest { method, .. })
                        if method == "agent.archive.request"
                )),
            "closing Bot tab is view-only: {actions:?}"
        );
        assert!(!state.has_bot_tab("wks_1"));
        assert!(!state.is_bot_tab_active());
        assert_eq!(state.selected_agent.as_deref(), Some("agent-2"));
    }

    #[test]
    fn global_bot_directory_renders_in_left_sidebar_without_covering_right_pane() {
        use crate::bot::{BotExecution, BotStateKind, BotView};
        use crate::state::{BotDirectoryEntry, BotDirectoryState};
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.host_registry.set_capabilities(LOCAL_HOST_ID, crate::bot::BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect());
        let entry = |workspace_id: &str, title: &str, host: &str, active: bool| BotDirectoryEntry {
            host_label: host.to_owned(),
            workspace_id: workspace_id.to_owned(),
            workspace_title: title.to_owned(),
            bot: BotView {
                workspace_id: workspace_id.to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5".to_owned()),
                    ..Default::default()
                },
                builtin_channel_id: format!("chan-{workspace_id}"),
                state: if active {
                    BotStateKind::Active
                } else {
                    BotStateKind::Paused {
                        reason: "user".to_owned(),
                    }
                },
                ..Default::default()
            },
            ..Default::default()
        };
        state.sidebar_panel = SidebarPanel::BotDirectory(BotDirectoryState {
            rows: vec![
                entry("wks_1", "ait", "Local", true),
                entry("wks_2", "ait-docs", "Remote", false),
            ],
            selected: 1,
            loading: false,
            loaded: true,
            ..Default::default()
        });
        for (width, height) in [(120, 36), (80, 24)] {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut state)).unwrap();
            assert!(state.layout.modal.is_none(), "no fullscreen modal");
            let sidebar = state.layout.sidebar.expect("sidebar rect");
            let timeline = state.layout.timeline.expect("timeline rect");
            let composer = state.layout.composer.expect("composer rect");
            assert!(sidebar.x + sidebar.width <= timeline.x);
            assert!(sidebar.x + sidebar.width <= composer.x);

            let buffer = terminal.backend().buffer();
            let mut left_text = String::new();
            let mut right_text = String::new();
            for y in sidebar.y..sidebar.y + sidebar.height {
                for x in sidebar.x..sidebar.x + sidebar.width {
                    left_text.push_str(buffer[(x, y)].symbol());
                }
                left_text.push('\n');
                for x in timeline.x..width {
                    right_text.push_str(buffer[(x, y)].symbol());
                }
                right_text.push('\n');
            }
            let flat_left: String = left_text.chars().filter(|ch| !ch.is_whitespace()).collect();
            assert!(flat_left.contains("Bots(2)"), "{left_text}");
            assert!(flat_left.contains("ait-docs"), "{left_text}");
            assert!(flat_left.contains("codex·gpt-5"), "{left_text}");
            assert!(
                right_text.contains("Composer"),
                "right pane Composer stays visible:\n{right_text}"
            );
        }

        // Clicking a Bot entry in the sidebar opens that workspace's Bot tab.
        let (row_y, _) = state
            .layout
            .sidebar_bot_rows
            .iter()
            .find(|(_, idx)| *idx == 0)
            .copied()
            .expect("bot row 0 click target");
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: sidebar.x + 2,
            row: row_y,
            modifiers: KeyModifiers::NONE,
        };
        let actions = input::handle_mouse(&mut state, click);
        assert!(matches!(state.active_bot(), Some(modal) if modal.workspace_id == "wks_1"));
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == crate::bot::BOT_GET_METHOD && params["workspaceId"] == "wks_1"
        )));

        // Mouse scroll over sidebar moves Bot directory selection.
        let scroll_down = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: sidebar.x + 2,
            row: row_y,
            modifiers: KeyModifiers::NONE,
        };
        input::handle_mouse(&mut state, scroll_down);
        assert_eq!(state.bot_directory().unwrap().selected, 1);

        // Hovering a Bot entry highlights it via ClickKind::SidebarBotEntry.
        let moved = MouseEvent {
            kind: MouseEventKind::Moved,
            column: sidebar.x + 2,
            row: row_y,
            modifiers: KeyModifiers::NONE,
        };
        input::handle_mouse(&mut state, moved);
        assert_eq!(state.hover_target, Some(ClickKind::SidebarBotEntry(0)));
    }

    #[test]
    fn hover_highlights_rows_and_underlines_text_controls() {
        use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

        fn moved(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        fn frame_buffer(state: &mut AppState) -> ratatui::buffer::Buffer {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            terminal.backend().buffer().clone()
        }

        fn hover_bg_cells(buffer: &ratatui::buffer::Buffer) -> Vec<(u16, u16)> {
            let area = buffer.area;
            let mut cells = Vec::new();
            for y in area.y..area.y + area.height {
                for x in area.x..area.x + area.width {
                    if buffer[(x, y)].bg == crate::ui::theme::Theme::default().hover_bg {
                        cells.push((x, y));
                    }
                }
            }
            cells
        }

        fn underlined_cells(buffer: &ratatui::buffer::Buffer) -> Vec<(u16, u16)> {
            let area = buffer.area;
            let mut cells = Vec::new();
            for y in area.y..area.y + area.height {
                for x in area.x..area.x + area.width {
                    if buffer[(x, y)].modifier.contains(Modifier::UNDERLINED) {
                        cells.push((x, y));
                    }
                }
            }
            cells
        }

        fn assert_bg_only_in(buffer: &ratatui::buffer::Buffer, rect: Rect, expected: &str) {
            let cells = hover_bg_cells(buffer);
            assert!(!cells.is_empty(), "hovered region must be highlighted");
            for (x, y) in &cells {
                assert!(
                    rect.contains(ratatui::layout::Position::new(*x, *y)),
                    "unexpected hover background at ({x},{y}) outside {rect:?}"
                );
            }
            let text: String = cells
                .iter()
                .map(|(x, y)| buffer[(*x, *y)].symbol())
                .collect();
            assert!(
                text.contains(expected),
                "highlighted text {text:?} should contain {expected:?}"
            );
        }

        fn assert_underlined_only_in(
            buffer: &ratatui::buffer::Buffer,
            rect: Rect,
            expected: &str,
        ) {
            let cells = underlined_cells(buffer);
            assert!(!cells.is_empty(), "hovered region must be underlined");
            for (x, y) in &cells {
                assert!(
                    rect.contains(ratatui::layout::Position::new(*x, *y)),
                    "unexpected underline at ({x},{y}) outside {rect:?}"
                );
            }
            let text: String = cells
                .iter()
                .map(|(x, y)| buffer[(*x, *y)].symbol())
                .collect();
            assert!(
                text.contains(expected),
                "underlined text {text:?} should contain {expected:?}"
            );
        }

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        render(&mut state, 120, 36);

        // Tab hover highlights the whole tab with a background.
        let tab = state
            .layout
            .tab_items
            .iter()
            .find(|(_, id)| id == "agent-1")
            .expect("selected tab rect")
            .0;
        input::handle_mouse(&mut state, moved(tab.x + 2, tab.y));
        let buffer = frame_buffer(&mut state);
        assert_bg_only_in(&buffer, tab, "fix-login-bug");
        assert!(underlined_cells(&buffer).is_empty());

        // Hovering the close button highlights only the close glyph.
        let close = state
            .layout
            .tab_close_buttons
            .iter()
            .find(|(_, id)| id == "agent-1")
            .expect("selected tab close rect")
            .0;
        input::handle_mouse(&mut state, moved(close.x, close.y));
        let buffer = frame_buffer(&mut state);
        assert_bg_only_in(&buffer, close, "×");
        assert_ne!(buffer[(tab.x + 2, tab.y)].bg, crate::ui::theme::Theme::default().hover_bg);

        // Workspace row hover fills the whole row with the hover background.
        render(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        let (row_y, _) = state
            .layout
            .sidebar_rows
            .iter()
            .find(|(_, id)| id == "wks_2")
            .expect("workspace row")
            .clone();
        let row_rect = inner_row_rect(sidebar, row_y);
        input::handle_mouse(&mut state, moved(row_rect.x + 2, row_y));
        let buffer = frame_buffer(&mut state);
        assert_bg_only_in(&buffer, row_rect, "ait-docs");
        assert_eq!(buffer[(row_rect.x, row_y)].bg, crate::ui::theme::Theme::default().hover_bg);

        // Composer control hover underlines the control label instead.
        let model_rect = state.layout.composer_model.expect("model control rect");
        input::handle_mouse(&mut state, moved(model_rect.x + 1, model_rect.y));
        let buffer = frame_buffer(&mut state);
        assert_underlined_only_in(&buffer, model_rect, "codex");
        assert!(hover_bg_cells(&buffer).is_empty());

        // Hovering the composer body underlines its clickable title.
        render(&mut state, 120, 36);
        let composer_rect = state.layout.composer.expect("composer rect");
        let title_row = Rect::new(
            composer_rect.x,
            composer_rect.y,
            composer_rect.width,
            1,
        );
        input::handle_mouse(&mut state, moved(composer_rect.x + 2, composer_rect.y + 1));
        let buffer = frame_buffer(&mut state);
        assert_underlined_only_in(&buffer, title_row, "Composer");

        // Non-clickable area: no hover decoration.
        input::handle_mouse(&mut state, moved(0, 35));
        let buffer = frame_buffer(&mut state);
        assert!(underlined_cells(&buffer).is_empty());
        assert!(hover_bg_cells(&buffer).is_empty());

        // Modal selectable rows get the hover background; the sidebar behind
        // stops being interactive while the modal is open.
        state.open_online_modal();
        render(&mut state, 120, 36);
        let modal_layout = state.layout.modal.clone().expect("online modal layout");
        let (row_y, _) = modal_layout
            .provider_rows
            .first()
            .copied()
            .expect("online choice row");
        let row_rect = modal_row_rect(&modal_layout, row_y);
        input::handle_mouse(&mut state, moved(row_rect.x + 2, row_y));
        let buffer = frame_buffer(&mut state);
        assert_bg_only_in(&buffer, row_rect, "自动");

        render(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        let (workspace_y, _) = state
            .layout
            .sidebar_rows
            .first()
            .cloned()
            .expect("workspace row behind modal");
        input::handle_mouse(&mut state, moved(sidebar.x + 2, workspace_y));
        let buffer = frame_buffer(&mut state);
        assert!(hover_bg_cells(&buffer).is_empty());
        assert!(underlined_cells(&buffer).is_empty());
    }

    #[test]
    fn hover_shortcut_badge_shows_key_for_hovered_clickable_item() {
        use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

        fn moved(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn compact_text(state: &mut AppState) -> String {
            render_text(state, 120, 36)
                .chars()
                .filter(|ch| !ch.is_whitespace())
                .collect()
        }

        let mut state = sample_state();
        render(&mut state, 120, 36);
        assert!(!compact_text(&mut state).contains("[K]"));

        let tasks = state.layout.sidebar_tasks.expect("tasks menu button");
        input::handle_mouse(&mut state, moved(tasks.x + 1, tasks.y));
        assert_eq!(state.hover_target, Some(ClickKind::SidebarTasks));
        let text = compact_text(&mut state);
        assert!(text.contains("[K]"), "tasks badge missing: {text}");

        render(&mut state, 120, 36);
        let model = state.layout.composer_model.expect("model control");
        input::handle_mouse(&mut state, moved(model.x + 1, model.y));
        assert_eq!(state.hover_target, Some(ClickKind::ComposerModel));
        let text = compact_text(&mut state);
        assert!(text.contains("[m]"), "model badge missing: {text}");
        assert!(!text.contains("[K]"), "stale badge kept: {text}");

        // History now has a shortcut badge.
        render(&mut state, 120, 36);
        let history = state.layout.sidebar_history.expect("history menu button");
        input::handle_mouse(&mut state, moved(history.x + 1, history.y));
        assert_eq!(state.hover_target, Some(ClickKind::SidebarHistory));
        let text = compact_text(&mut state);
        assert!(text.contains("[Ctrl+H]"), "history badge missing: {text}");

        // Directional navigation keys (j/k, h/l, etc.) are not shown as badges.
        assert!(ClickKind::SidebarWorkspace("wks_1".to_owned()).shortcut_hint().is_none());
        assert_eq!(
            ClickKind::TabSelect("agent-1".to_owned()).shortcut_hint(),
            Some("1-9")
        );
        assert_eq!(ClickKind::GitDiffContent.shortcut_hint(), Some("Tab"));
        render(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        let (workspace_y, workspace_id) =
            state.layout.sidebar_rows.first().expect("workspace row").clone();
        input::handle_mouse(&mut state, moved(sidebar.x + 2, workspace_y));
        assert_eq!(
            state.hover_target,
            Some(ClickKind::SidebarWorkspace(workspace_id))
        );

        // Moving away clears both hover and badge.
        input::handle_mouse(&mut state, moved(0, 35));
        assert_eq!(state.hover_target, None);
        let text = compact_text(&mut state);
        assert!(!text.contains("[Ctrl+H]") && !text.contains("[K]"));

        // Ctrl+H toggles the History panel in Normal mode.
        let actions = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('h'),
                crossterm::event::KeyModifiers::CONTROL,
            ),
        );
        assert!(actions.is_empty());
        assert!(state.is_history_open());
        let _ = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('h'),
                crossterm::event::KeyModifiers::CONTROL,
            ),
        );
        assert!(!state.is_history_open());
    }

    #[test]
    fn hover_shortcut_badge_position_stays_inside_terminal() {
        let area = Rect::new(0, 0, 60, 20);
        let near_right = hover_shortcut_rect(area, Rect::new(50, 3, 10, 1), 14);
        assert!(near_right.right() <= area.right());
        assert_eq!(near_right.y, 4);

        let bottom = hover_shortcut_rect(area, Rect::new(4, 19, 20, 1), 14);
        assert_eq!(bottom.y, 18);
        assert_eq!(bottom.x, 4);

        let top = hover_shortcut_rect(area, Rect::new(2, 0, 8, 1), 14);
        assert_eq!(top.y, 1);
        assert_eq!(top.x, 2);
    }

    #[test]
    fn composer_hover_shows_no_shortcut_badge_but_keeps_hover_underline() {
        use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

        fn render_state(state: &mut AppState) -> (String, Vec<(u16, u16)>) {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut text = String::new();
            let mut underlined = Vec::new();
            for y in 0..36 {
                for x in 0..120 {
                    let cell = &buffer[(x, y)];
                    text.push_str(cell.symbol());
                    if cell.modifier.contains(Modifier::UNDERLINED) {
                        underlined.push((x, y));
                    }
                }
                text.push('\n');
            }
            (text, underlined)
        }

        assert!(
            ClickKind::Composer.shortcut_hint().is_none(),
            "Composer must not produce a hover shortcut badge"
        );
        assert!(ClickKind::Composer.hover_tip().is_none());
        // Other clickable items keep their hover shortcut hints.
        assert_eq!(ClickKind::ComposerModel.shortcut_hint(), Some("m"));
        assert_eq!(ClickKind::SidebarTasks.shortcut_hint(), Some("K"));

        let mut state = sample_state();
        let (before_text, before_underlined) = render_state(&mut state);
        let composer = state.layout.composer.expect("composer rect");

        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Moved,
                column: composer.x + 2,
                row: composer.y + 2,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert_eq!(state.hover_target, Some(ClickKind::Composer));

        let (after_text, after_underlined) = render_state(&mut state);
        assert_eq!(
            after_text, before_text,
            "hovering Composer must not draw a badge that covers its text"
        );
        let title_underlined = |cells: &[(u16, u16)]| {
            cells
                .iter()
                .any(|&(x, y)| y == composer.y && x >= composer.x && x < composer.right())
        };
        assert!(
            !title_underlined(&before_underlined),
            "Composer title should not be underlined before hover"
        );
        assert!(
            title_underlined(&after_underlined),
            "hovering Composer keeps its title underline highlight"
        );
    }

    #[test]
    fn timeline_plain_message_has_no_hover_highlight_but_click_selects() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        render(&mut state, 120, 36);
        let timeline_rect = state.layout.timeline.expect("timeline rect");
        let (plain_y, plain_idx, _) = state
            .layout
            .timeline_rows
            .iter()
            .copied()
            .find(|(_, _, is_tool)| !*is_tool)
            .expect("plain timeline row");

        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, timeline_rect.x + 2, plain_y),
        );
        assert_eq!(
            state.hover_target, None,
            "plain message must not become a hover target"
        );
        render(&mut state, 120, 36);
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        assert!(
            !buffer.content().iter().any(|cell| cell.bg == crate::ui::theme::Theme::default().hover_bg),
            "plain message hover must not paint a hover background"
        );

        // Clicking the plain message still selects/focuses it.
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), timeline_rect.x + 2, plain_y),
        );
        assert_eq!(state.focus, Focus::Timeline);
        assert_eq!(
            state
                .timeline_views
                .get("agent-1")
                .and_then(|view| view.selected_entry),
            Some(plain_idx)
        );

        // Tool entries remain hover-highlighted.
        render(&mut state, 120, 36);
        let timeline_rect = state.layout.timeline.expect("timeline rect");
        let (tool_y, tool_idx, _) = state
            .layout
            .timeline_rows
            .iter()
            .copied()
            .find(|(_, _, is_tool)| *is_tool)
            .expect("tool timeline row");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, timeline_rect.x + 2, tool_y),
        );
        assert_eq!(
            state.hover_target,
            Some(ClickKind::TimelineEntry {
                index: tool_idx,
                is_tool: true,
            })
        );
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        assert!(buffer.content().iter().any(|cell| cell.bg == crate::ui::theme::Theme::default().hover_bg));

        // Moving away clears hover without leaving stale background on cached lines.
        input::handle_mouse(&mut state, mouse(MouseEventKind::Moved, 0, 35));
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        assert!(!buffer.content().iter().any(|cell| cell.bg == crate::ui::theme::Theme::default().hover_bg));
    }

    #[test]
    fn timeline_file_link_click_opens_file_tab_with_line_jump() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![crate::file_tab::FS_EXPLORER_METHOD.to_owned()]);
        state
            .timelines
            .get_mut("agent-1")
            .unwrap()
            .entries
            .push(TimelineEntry {
                provider: "codex".to_owned(),
                item: json!({"type":"assistant_message","text":"见 [auth.rs](src/auth.rs:12)"}),
                timestamp: "t6".to_owned(),
                turn_id: None,
                seq_start: 6,
                seq_end: 6,
            });
        render(&mut state, 120, 36);
        let (rect, _) = state
            .layout
            .file_links
            .iter()
            .find(|(_, target)| target.path == "src/auth.rs" && target.line == Some(12))
            .cloned()
            .expect("file link rect");

        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, rect.x + 1, rect.y),
        );
        assert!(matches!(state.hover_target, Some(ClickKind::FileLink(_))));

        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                rect.x + 1,
                rect.y,
            ),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == crate::file_tab::FS_EXPLORER_METHOD
                    && params["path"] == "src/auth.rs"
        )));
        let tab_id = crate::state::file_tab_id("wks_1", "src/auth.rs");
        assert_eq!(state.selected_agent.as_deref(), Some(tab_id.as_str()));
        let tab = state.file_tabs.get(&tab_id).expect("file tab");
        assert_eq!(tab.pending_jump_line, Some(12));
    }

    #[test]
    fn timeline_external_file_links_click_with_target_daemon_scope() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = sample_state();
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                crate::file_tab::FS_EXPLORER_METHOD.to_owned(),
                crate::file_tab::FS_FILE_SUBSCRIBE_METHOD.to_owned(),
            ],
        );
        state
            .timelines
            .get_mut("agent-1")
            .unwrap()
            .entries
            .push(TimelineEntry {
                provider: "codex".to_owned(),
                item: json!({
                    "type": "assistant_message",
                    "text": "新增 `~/Dropbox/projects/my_agents/doc/cloudflare-pages.md` 和 [notes](/tmp/external/notes.md:9)"
                }),
                timestamp: "t6".to_owned(),
                turn_id: None,
                seq_start: 6,
                seq_end: 6,
            });
        render(&mut state, 140, 40);

        let tilde_path = "~/Dropbox/projects/my_agents/doc/cloudflare-pages.md";
        let (rect, _) = state
            .layout
            .file_links
            .iter()
            .find(|(_, target)| target.path == tilde_path)
            .cloned()
            .expect("tilde file link rect");
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), rect.x + 1, rect.y),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == crate::file_tab::FS_EXPLORER_METHOD
                    && params["cwd"] == "~"
                    && params["path"] == "Dropbox/projects/my_agents/doc/cloudflare-pages.md"
        )));
        let tilde_tab = crate::state::file_tab_id("wks_1", tilde_path);
        assert_eq!(state.selected_agent.as_deref(), Some(tilde_tab.as_str()));
        assert_eq!(state.file_tabs.get(&tilde_tab).unwrap().request_cwd, "~");

        // Back to the timeline and click the external absolute Markdown link.
        state.selected_agent = Some("agent-1".to_owned());
        state.focus = crate::state::Focus::Timeline;
        render(&mut state, 140, 40);
        let (rect, target) = state
            .layout
            .file_links
            .iter()
            .find(|(_, target)| target.path == "/tmp/external/notes.md")
            .cloned()
            .expect("external absolute file link rect");
        assert_eq!(target.line, Some(9));
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), rect.x + 1, rect.y),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == crate::file_tab::FS_EXPLORER_METHOD
                    && params["cwd"] == "/"
                    && params["path"] == "tmp/external/notes.md"
        )));
        let abs_tab = crate::state::file_tab_id("wks_1", "/tmp/external/notes.md");
        assert_eq!(state.selected_agent.as_deref(), Some(abs_tab.as_str()));
        assert_eq!(
            state.file_tabs.get(&abs_tab).unwrap().pending_jump_line,
            Some(9)
        );
    }

    #[test]
    fn timeline_line_cache_hits_across_hover_scroll_tick_and_invalidates_on_layout_changes() {
        let generation = |state: &AppState| {
            state
                .timeline_views
                .get("agent-1")
                .and_then(|view| view.lines_cache.as_ref().map(|cache| cache.generation))
        };

        let mut state = sample_state();
        render(&mut state, 120, 36);
        assert_eq!(generation(&state), Some(1));

        // Hover, scroll and animation tick reuse cached wrapped lines.
        state.hover_target = Some(ClickKind::TimelineEntry {
            index: 3,
            is_tool: true,
        });
        render(&mut state, 120, 36);
        assert_eq!(generation(&state), Some(1));
        state
            .timeline_views
            .get_mut("agent-1")
            .unwrap()
            .scroll_up(1);
        state.animation_tick += 7;
        render(&mut state, 120, 36);
        assert_eq!(generation(&state), Some(1));

        // Expanded, selection, width, mode, running and timeline content changes invalidate.
        state
            .timeline_views
            .get_mut("agent-1")
            .unwrap()
            .expanded
            .insert("tool:call-1".to_owned());
        render(&mut state, 120, 36);
        assert_eq!(generation(&state), Some(2));

        state
            .timeline_views
            .get_mut("agent-1")
            .unwrap()
            .selected_entry = Some(1);
        render(&mut state, 120, 36);
        assert_eq!(generation(&state), Some(3));

        render(&mut state, 100, 36);
        assert_eq!(generation(&state), Some(4));

        state.timeline_mode = crate::state::timeline::TimelineMode::Conversation;
        render(&mut state, 100, 36);
        assert_eq!(generation(&state), Some(5));

        state.timelines.get_mut("agent-1").unwrap().append_live(
            TimelineEntry {
                provider: "codex".to_owned(),
                item: json!({"type":"user_message","text":"new message"}),
                timestamp: "t6".to_owned(),
                turn_id: None,
                seq_start: 6,
                seq_end: 6,
            },
            None,
        );
        render(&mut state, 100, 36);
        assert_eq!(generation(&state), Some(6));

        state.agents[0].status = "idle".to_owned();
        render(&mut state, 100, 36);
        assert_eq!(generation(&state), Some(7));
    }

    #[test]
    fn timeline_markdown_formats_messages_and_reuses_parse_cache() {
        let mut state = sample_state();
        {
            let timeline = state.timelines.get_mut("agent-1").unwrap();
            timeline.entries[1].item = json!({
                "type": "assistant_message",
                "text": "## 小结\n\n**重点** 与 `code`\n\n- 第一项\n- 第二项\n\n```rust\nlet x = 1;\n```"
            });
            timeline.revision = timeline.revision.wrapping_add(1);
        }
        let text = render_text(&mut state, 120, 40);
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("小结"), "{text}");
        assert!(!flat.contains("##小结"), "{text}");
        assert!(flat.contains("重点"), "{text}");
        assert!(!flat.contains("**重点**"), "{text}");
        assert!(flat.contains("-第一项"), "{text}");
        assert!(flat.contains("-第二项"), "{text}");
        assert!(flat.contains("letx=1;"), "{text}");
        assert!(!flat.contains("```"), "{text}");

        let markdown_stats = |state: &AppState| {
            let cache = &state
                .timeline_views
                .get("agent-1")
                .unwrap()
                .lines_cache
                .as_ref()
                .unwrap()
                .markdown_cache;
            (cache.hits(), cache.misses())
        };
        let (hits, misses) = markdown_stats(&state);
        assert!(misses >= 2, "initial markdown renders should miss");

        // Selection change rebuilds layout lines but reuses parsed Markdown.
        state
            .timeline_views
            .get_mut("agent-1")
            .unwrap()
            .selected_entry = Some(0);
        render(&mut state, 120, 40);
        let (next_hits, next_misses) = markdown_stats(&state);
        assert!(next_hits > hits, "unchanged markdown should hit cache");
        assert_eq!(next_misses, misses, "selection rebuild must not reparse");

        // Streaming/edit update reparses only the changed message.
        {
            let timeline = state.timelines.get_mut("agent-1").unwrap();
            timeline.entries[1].item = json!({
                "type": "assistant_message",
                "text": "## 更新\n\n新的**内容**"
            });
            timeline.revision = timeline.revision.wrapping_add(1);
        }
        let text = render_text(&mut state, 120, 40);
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("更新"), "{text}");
        assert!(!flat.contains("**内容**"), "{text}");
        let (_, updated_misses) = markdown_stats(&state);
        assert_eq!(
            updated_misses,
            next_misses + 1,
            "only changed message should parse again"
        );
    }

    #[test]
    fn bot_chat_markdown_uses_shared_renderer_and_cache() {
        use crate::bot::{BotExecution, BotStateKind, BotTurn, BotTurnMessage, BotView};
        use crate::state::{BotModal, BotPane};

        let mut state = sample_state();
        let modal = BotModal {
            host_id: "local".to_owned(),
            workspace_id: "wks_1".to_owned(),
            workspace_title: "bot-workspace".to_owned(),
            supported: true,
            loaded: true,
            view: BotPane::Chat,
            follow: true,
            bot: Some(BotView {
                workspace_id: "wks_1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    ..Default::default()
                },
                builtin_channel_id: "chan-1".to_owned(),
                state: BotStateKind::Active,
                permissions: None,
                wake_scope: None,
                created_at: "t".to_owned(),
            }),
            turns: vec![BotTurn {
                id: "t1".to_owned(),
                conversation_id: "conv-1".to_owned(),
                text: "**提问**".to_owned(),
                messages: vec![BotTurnMessage {
                    id: "m1".to_owned(),
                    text: "## 回复\n\n- `a`\n- **b**".to_owned(),
                    status: "completed".to_owned(),
                }],
                status: "completed".to_owned(),
                ..Default::default()
            }],
            history_loaded: true,
            ..Default::default()
        };
        state.bot_tabs.insert("wks_1".to_owned(), modal);
        state.select_bot_tab();
        let text = render_text(&mut state, 120, 36);
        let timeline = state.layout.timeline.expect("bot chat area");
        // Check rendered message body inside the conversation frame (excluding
        // the shared bottom border's `You: <raw last prompt>` summary).
        let body_lines: Vec<&str> = text
            .lines()
            .skip((timeline.y + 1) as usize)
            .take(timeline.height.saturating_sub(2) as usize)
            .collect();
        let body_flat: String = body_lines
            .join("\n")
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(body_flat.contains("提问"), "{text}");
        assert!(!body_flat.contains("**提问**"), "{text}");
        assert!(body_flat.contains("回复"), "{text}");
        assert!(!body_flat.contains("##回复"), "{text}");
        assert!(body_flat.contains("-a"), "{text}");
        assert!(body_flat.contains("-b"), "{text}");
        assert!(!body_flat.contains("**b**"), "{text}");
        assert!(!body_flat.contains("`a`"), "{text}");

        let stats = |state: &AppState| {
            let cache = &state.active_bot().unwrap().markdown_cache;
            (cache.hits(), cache.misses())
        };
        let (hits, misses) = stats(&state);
        render(&mut state, 120, 36);
        let (next_hits, next_misses) = stats(&state);
        assert!(next_hits > hits, "Bot Chat should reuse markdown cache");
        assert_eq!(next_misses, misses);
    }

    #[test]
    fn bot_chat_file_link_click_opens_file_tab() {
        use crate::bot::{BotExecution, BotStateKind, BotTurn, BotTurnMessage, BotView};
        use crate::state::{BotModal, BotPane};
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![crate::file_tab::FS_EXPLORER_METHOD.to_owned()]);
        let modal = BotModal {
            host_id: "local".to_owned(),
            workspace_id: "wks_1".to_owned(),
            workspace_title: "bot-workspace".to_owned(),
            supported: true,
            loaded: true,
            view: BotPane::Chat,
            follow: true,
            bot: Some(BotView {
                workspace_id: "wks_1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    ..Default::default()
                },
                builtin_channel_id: "chan-1".to_owned(),
                state: BotStateKind::Active,
                permissions: None,
                wake_scope: None,
                created_at: "t".to_owned(),
            }),
            turns: vec![BotTurn {
                id: "t1".to_owned(),
                conversation_id: "conv-1".to_owned(),
                text: "问题".to_owned(),
                messages: vec![
                    BotTurnMessage {
                        id: "m1".to_owned(),
                        text: "修改 [auth.rs](src/auth.rs:7)".to_owned(),
                        status: "completed".to_owned(),
                    },
                    BotTurnMessage {
                        id: "m2".to_owned(),
                        text: "外部 `~/Dropbox/projects/my_agents/doc/cloudflare-pages.md`".to_owned(),
                        status: "completed".to_owned(),
                    },
                ],
                status: "completed".to_owned(),
                ..Default::default()
            }],
            history_loaded: true,
            ..Default::default()
        };
        state.bot_tabs.insert("wks_1".to_owned(), modal);
        state.select_bot_tab();
        render(&mut state, 120, 36);
        let (rect, _) = state
            .layout
            .file_links
            .iter()
            .find(|(_, target)| target.path == "src/auth.rs" && target.line == Some(7))
            .cloned()
            .expect("bot chat file link rect");

        let actions = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: rect.x + 1,
                row: rect.y,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == crate::file_tab::FS_EXPLORER_METHOD
                    && params["path"] == "src/auth.rs"
        )));
        let tab_id = crate::state::file_tab_id("wks_1", "src/auth.rs");
        assert_eq!(state.selected_agent.as_deref(), Some(tab_id.as_str()));
        assert_eq!(
            state.file_tabs.get(&tab_id).unwrap().pending_jump_line,
            Some(7)
        );

        // Bot Chat external tilde link also opens with target-daemon scope.
        state.select_bot_tab();
        render(&mut state, 140, 40);
        let tilde_path = "~/Dropbox/projects/my_agents/doc/cloudflare-pages.md";
        let (rect, _) = state
            .layout
            .file_links
            .iter()
            .find(|(_, target)| target.path == tilde_path)
            .cloned()
            .expect("bot chat external file link rect");
        let actions = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: rect.x + 1,
                row: rect.y,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == crate::file_tab::FS_EXPLORER_METHOD
                    && params["cwd"] == "~"
                    && params["path"] == "Dropbox/projects/my_agents/doc/cloudflare-pages.md"
        )));
        let tilde_tab = crate::state::file_tab_id("wks_1", tilde_path);
        assert_eq!(state.selected_agent.as_deref(), Some(tilde_tab.as_str()));
        assert_eq!(state.file_tabs.get(&tilde_tab).unwrap().request_cwd, "~");
    }

    fn cursor_cell(state: &mut AppState, width: u16, height: u16, area: Rect) -> (u16, u16) {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, state)).unwrap();
        let buffer = terminal.backend().buffer();
        let mut hits = Vec::new();
        for y in area.y..area.y.saturating_add(area.height) {
            for x in area.x..area.x.saturating_add(area.width) {
                let cell = &buffer[(x, y)];
                if cell.bg == Color::Cyan && cell.fg == Color::Black {
                    hits.push((x, y));
                }
            }
        }
        assert_eq!(hits.len(), 1, "expected one cursor cell, got {hits:?}");
        hits[0]
    }

    #[test]
    fn composer_cursor_position_updates_when_moving_left_right() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut state = sample_state();
        state.mode = InputMode::Insert;
        state.composer.set_text("abc");
        render(&mut state, 120, 36);
        let area = state.layout.composer.expect("composer rect");
        let end = cursor_cell(&mut state, 120, 36, area);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        );
        let left = cursor_cell(&mut state, 120, 36, area);
        assert_eq!(left.1, end.1);
        assert_eq!(left.0 + 1, end.0);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Right, KeyModifiers::NONE),
        );
        let right = cursor_cell(&mut state, 120, 36, area);
        assert_eq!(right, end);
    }

    #[test]
    fn bot_chat_and_memory_inputs_track_cursor_movement() {
        use crate::state::{BotModal, BotPane};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "bot".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                bot: Some(crate::bot::BotView::default()),
                ..Default::default()
            },
        );
        state.select_bot_tab();
        state.mode = InputMode::Insert;
        state.composer.set_text("abc");
        render(&mut state, 120, 36);
        let tab = state.layout.tab_bar.expect("tab bar");
        let area = Rect::new(0, tab.y + tab.height, 120, 36 - tab.y - tab.height - 1);
        let end = cursor_cell(&mut state, 120, 36, area);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        );
        let left = cursor_cell(&mut state, 120, 36, area);
        assert_eq!(left.1, end.1);
        assert_eq!(left.0 + 1, end.0);

        // Multi-line memory draft follows cursor across logical lines too.
        let mut draft = crate::ui::composer::Composer::default();
        draft.set_text("ab\ncd");
        if let Some(modal) = state.bot_tabs.get_mut("wks_1") {
            modal.view = BotPane::MemoryEdit;
            modal.memory_draft = draft;
        }
        let end = cursor_cell(&mut state, 120, 36, area);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        );
        let left = cursor_cell(&mut state, 120, 36, area);
        assert_eq!(left.1, end.1);
        assert_eq!(left.0 + 1, end.0);
    }

    #[test]
    fn modal_composer_inputs_track_cursor_movement() {
        use crate::state::{ModalFocus, NewAgentModal, RenameAgentModal};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut name = crate::ui::composer::Composer::default();
        name.set_text("abc");
        let mut state = sample_state();
        state.modal = Some(Modal::RenameAgent(RenameAgentModal {
            name,
            ..Default::default()
        }));
        render(&mut state, 120, 36);
        let area = state.layout.modal.as_ref().expect("modal").rect;
        let end = cursor_cell(&mut state, 120, 36, area);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        );
        let left = cursor_cell(&mut state, 120, 36, area);
        assert_eq!(left.1, end.1);
        assert_eq!(left.0 + 1, end.0);

        let mut prompt = crate::ui::composer::Composer::default();
        prompt.set_text("ab\ncd");
        let mut state = sample_state();
        state.modal = Some(Modal::NewAgent(NewAgentModal {
            focus: ModalFocus::Prompt,
            prompt,
            ..Default::default()
        }));
        render(&mut state, 120, 36);
        let area = state.layout.modal.as_ref().expect("modal").rect;
        let end = cursor_cell(&mut state, 120, 36, area);
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        );
        let left = cursor_cell(&mut state, 120, 36, area);
        assert_eq!(left.1, end.1);
        assert_eq!(left.0 + 1, end.0);
    }

    #[test]
    fn command_center_keyboard_toggle_filter_scope_and_narrow_render() {
        use crate::state::CommandCenterScope;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = sample_state();
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![crate::command_center::DIRECTORY_SUGGESTIONS_METHOD.to_owned()]);

        // Ctrl+K in Insert mode edits the Composer (kill to line end) instead of opening Command Center.
        state.mode = InputMode::Insert;
        state.composer.set_text_and_cursor("draft text", 5);
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(state.modal.is_none());
        assert_eq!(state.mode, InputMode::Insert);
        assert_eq!(state.composer.text(), "draft");
        state.composer.set_text("");
        // Normal Ctrl+K opens Command Center.
        state.mode = InputMode::Normal;
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(matches!(state.modal, Some(Modal::CommandCenter(_))));
        // Ctrl+K again closes it and preserves Insert mode.
        state.mode = InputMode::Insert;

        let text = render_text(&mut state, 110, 32);
        let squashed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(squashed.contains("搜索/命令面板"), "{text}");
        assert!(squashed.contains("[全部]"), "{text}");
        assert!(squashed.contains("动作"), "{text}");

        // Narrow terminal renders safely without panicking.
        let narrow = render_text(&mut state, 48, 16);
        let narrow_squashed: String = narrow.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(narrow_squashed.contains("搜索"), "{narrow}");

        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(state.modal.is_none());
        assert_eq!(state.mode, InputMode::Insert);

        // Normal `/` opens Command Center; Tab switches to Files scope; Backspace on empty returns to All.
        state.mode = InputMode::Normal;
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
        assert!(matches!(state.modal, Some(Modal::CommandCenter(_))));

        let actions = input::handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert!(matches!(
            state.modal,
            Some(Modal::CommandCenter(ref m)) if m.scope == CommandCenterScope::Files
        ));
        assert!(
            actions.iter().any(|a| matches!(
                a,
                crate::state::Action::Rpc(crate::state::RpcRequest { method, .. })
                    if method == crate::command_center::DIRECTORY_SUGGESTIONS_METHOD
            )),
            "expected immediate file search request on Files scope: {actions:?}"
        );
        let files_loading = render_text(&mut state, 100, 28);
        let files_squashed: String = files_loading
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert!(files_squashed.contains("搜索·文件"), "{files_loading}");

        // Backspace on empty query in Files scope returns to All.
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert!(matches!(
            state.modal,
            Some(Modal::CommandCenter(ref m)) if m.scope == CommandCenterScope::All
        ));

        // Alt+j moves selection down; Esc closes modal.
        let before = match &state.modal {
            Some(Modal::CommandCenter(m)) => m.selected_id.clone(),
            _ => None,
        };
        input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('j'), KeyModifiers::ALT));
        let after = match &state.modal {
            Some(Modal::CommandCenter(m)) => m.selected_id.clone(),
            _ => None,
        };
        assert_ne!(before, after);

        input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.modal.is_none());
    }

    #[test]
    fn command_center_sidebar_click_scope_click_row_click_and_outside_close() {
        use crate::state::CommandCenterScope;
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        render(&mut state, 120, 34);
        let search_btn = state.layout.sidebar_search.expect("sidebar search button");

        // Click sidebar Search menu button opens Command Center.
        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: search_btn.x,
                row: search_btn.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert!(matches!(state.modal, Some(Modal::CommandCenter(_))));

        render(&mut state, 120, 34);
        let modal_layout = state.layout.modal.clone().expect("modal layout");
        let scope_rect = modal_layout.command_center_scope.expect("scope badge rect");
        assert!(!modal_layout.command_center_rows.is_empty());

        // Hover over first row sets CommandCenterRow hover target.
        let (row_y, row_idx) = modal_layout.command_center_rows[0];
        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Moved,
                column: modal_layout.rect.x + 2,
                row: row_y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert_eq!(state.hover_target, Some(ClickKind::CommandCenterRow(row_idx)));

        // Click scope badge switches to Files scope (unsupported host shows hint).
        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: scope_rect.x,
                row: scope_rect.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert!(matches!(
            state.modal,
            Some(Modal::CommandCenter(ref m)) if m.scope == CommandCenterScope::Files
        ));
        let unsupported_text = render_text(&mut state, 120, 34);
        let unsupported_squashed: String = unsupported_text
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert!(
            unsupported_squashed.contains("当前主机不支持文件搜索"),
            "{unsupported_text}"
        );

        // Clicking outside modal closes it.
        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 0,
                row: 0,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert!(state.modal.is_none());
    }

    #[test]
    fn bot_chat_reuses_conversation_frame_focus_border_role_rules_and_bottom_hints() {
        use crate::bot::{
            BotConversation, BotExecution, BotNotification, BotStateKind, BotTurn, BotTurnMessage,
            BotView,
        };
        use crate::state::{BotModal, BotPane};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.focus = Focus::Timeline;
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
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
                        id: "t-wake".to_owned(),
                        conversation_id: "conv-1".to_owned(),
                        wake: vec![BotNotification {
                            id: "n1".to_owned(),
                            kind: "agent.done".to_owned(),
                            title: "Build finished".to_owned(),
                            summary: Some("All green".to_owned()),
                        }],
                        status: "completed".to_owned(),
                        ..Default::default()
                    },
                    BotTurn {
                        id: "t-user".to_owned(),
                        conversation_id: "conv-1".to_owned(),
                        text: "检查构建状态".to_owned(),
                        messages: vec![BotTurnMessage {
                            id: "m1".to_owned(),
                            text: "构建已通过".to_owned(),
                            status: "completed".to_owned(),
                        }],
                        status: "completed".to_owned(),
                        ..Default::default()
                    },
                ],
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();

        let draw_buf = |state: &mut AppState| -> ratatui::buffer::Buffer {
            let backend = TestBackend::new(120, 36);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            terminal.backend().buffer().clone()
        };

        let buf_focused = draw_buf(&mut state);
        let timeline = state.layout.timeline.expect("bot chat area");
        assert_eq!(buf_focused[(timeline.x, timeline.y)].fg, Color::LightCyan);
        assert_eq!(
            buf_focused[(timeline.x, timeline.y)].symbol(),
            "┏",
            "focused Bot Chat uses thick frame"
        );
        let text: String = (0..36)
            .map(|y| {
                (0..120)
                    .map(|x| buf_focused[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        // Shared role headers with horizontal rules, plus Bot-specific wake event.
        assert!(text.contains("You ──"), "missing shared You rule:\n{text}");
        assert!(text.contains("Bot ──"), "missing shared Bot rule:\n{text}");
        assert!(flat.contains("事件") && flat.contains("Buildfinished"), "{text}");
        // Shared bottom trailing hint shows latest user prompt when idle.
        let footer: String = (timeline.x..timeline.x + timeline.width)
            .map(|x| buf_focused[(x, timeline.y + timeline.height - 1)].symbol())
            .collect();
        let footer_flat: String = footer.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(
            footer_flat.contains("You:检查构建状态"),
            "missing latest prompt hint: {footer}"
        );

        // Unfocused border turns DarkGray just like ordinary Agent timeline.
        state.focus = Focus::Sidebar;
        let buf_unfocused = draw_buf(&mut state);
        assert_eq!(buf_unfocused[(timeline.x, timeline.y)].fg, Color::DarkGray);

        // Pending Bot turn displays the shared working spinner on bottom border.
        if let Some(modal) = state.active_bot_mut() {
            modal.turns[1].status = "running".to_owned();
        }
        let buf_running = draw_buf(&mut state);
        let footer_running: String = (timeline.x..timeline.x + timeline.width)
            .map(|x| buf_running[(x, timeline.y + timeline.height - 1)].symbol())
            .collect();
        let footer_running_flat: String = footer_running
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(
            footer_running_flat.contains("正在工作…"),
            "missing running spinner on bot footer: {footer_running}"
        );
    }

    #[test]
    fn bot_chat_top_right_settings_button_renders_hovers_and_opens_settings() {
        use crate::bot::{
            BOT_CHANNEL_LIST_METHOD, BOT_MEMORY_GET_METHOD, BotConversation, BotExecution,
            BotStateKind, BotView,
        };
        use crate::state::{Action, BotModal, BotPane};
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.host_registry.ensure(LOCAL_HOST_ID).capabilities.extend([
            BOT_CHANNEL_LIST_METHOD.to_owned(),
            BOT_MEMORY_GET_METHOD.to_owned(),
        ]);
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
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
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();

        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let timeline = state.layout.timeline.expect("bot chat area");
        let btn_rect = state
            .layout
            .bot_settings_button
            .expect("top-right settings button rect");
        assert_eq!(btn_rect.y, timeline.y);
        assert_eq!(btn_rect.x + btn_rect.width, timeline.x + timeline.width - 1);
        let rendered_btn: String = (btn_rect.x..btn_rect.x + btn_rect.width)
            .map(|x| terminal.backend().buffer()[(x, btn_rect.y)].symbol())
            .collect();
        let rendered_btn_flat: String = rendered_btn
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert_eq!(rendered_btn_flat, "[设置]", "button rect mismatch: {rendered_btn:?}");

        // Hover highlights the settings button with crate::ui::theme::Theme::default().hover_bg.
        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Moved,
                column: btn_rect.x + 1,
                row: btn_rect.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert_eq!(state.hover_target, Some(ClickKind::BotSettingsButton));
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        assert_eq!(
            terminal.backend().buffer()[(btn_rect.x + 1, btn_rect.y)].bg,
            crate::ui::theme::Theme::default().hover_bg
        );

        // Clicking the button (even from Insert mode) exits Insert and opens
        // BotPane::Settings through the shared `open_bot_settings` action.
        state.mode = InputMode::Insert;
        let actions = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: btn_rect.x + 1,
                row: btn_rect.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert_eq!(state.mode, InputMode::Normal);
        assert_eq!(
            state.active_bot().map(|modal| modal.view),
            Some(BotPane::Settings)
        );
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, .. }) | Action::Rpc(RpcRequest { method, .. })
                    if method == BOT_CHANNEL_LIST_METHOD
            )),
            "expected shared open_bot_settings channel request: {actions:?}"
        );
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::Rpc(RpcRequest { method, .. }) | Action::Rpc(RpcRequest { method, .. })
                    if method == BOT_MEMORY_GET_METHOD
            )),
            "expected shared open_bot_settings memory request: {actions:?}"
        );

        // Subviews (Settings / Setup / MemoryEdit) must not render or expose the button.
        for subview in [BotPane::Settings, BotPane::Setup, BotPane::MemoryEdit] {
            if let Some(modal) = state.active_bot_mut() {
                modal.view = subview;
            }
            render(&mut state, 120, 36);
            assert!(
                state.layout.bot_settings_button.is_none(),
                "settings button must not appear in {subview:?}"
            );
        }
    }

    #[test]
    fn bot_settings_button_hidden_for_ordinary_agent_unsupported_host_and_narrow_width_safe() {
        use crate::bot::{BotExecution, BotStateKind, BotView};
        use crate::state::{BotModal, BotPane};

        // Ordinary Agent Tab must not show the Bot settings button.
        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        let text = render_text(&mut state, 120, 36);
        assert!(state.layout.bot_settings_button.is_none());
        assert!(!text.contains("[设置]"));

        // Unsupported host in Bot Chat must not show the button.
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: "local".to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "very-long-workspace-name-for-narrow-test".to_owned(),
                supported: false,
                loaded: true,
                view: BotPane::Chat,
                ..Default::default()
            },
        );
        state.select_bot_tab();
        render(&mut state, 120, 36);
        assert!(state.layout.bot_settings_button.is_none());

        // Supported Bot on a narrow terminal truncates the title without overlapping `[设置]`.
        if let Some(modal) = state.active_bot_mut() {
            modal.supported = true;
            modal.bot = Some(BotView {
                workspace_id: "wks_1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5".to_owned()),
                    ..Default::default()
                },
                builtin_channel_id: "chan-1".to_owned(),
                state: BotStateKind::Active,
                ..Default::default()
            });
        }
        let backend = TestBackend::new(56, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let btn_rect = state
            .layout
            .bot_settings_button
            .expect("settings button still fits on narrow terminal");
        let rendered_btn: String = (btn_rect.x..btn_rect.x + btn_rect.width)
            .map(|x| terminal.backend().buffer()[(x, btn_rect.y)].symbol())
            .collect();
        let rendered_btn_flat: String = rendered_btn
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert_eq!(rendered_btn_flat, "[设置]");
    }

    #[test]
    fn history_and_schedules_render_in_left_sidebar_at_120x36_and_80x24_without_covering_right_pane() {
        use chrono::Local;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        fn click(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn key(code: KeyCode) -> KeyEvent {
            KeyEvent::new(code, KeyModifiers::NONE)
        }
        fn draw_buffer(state: &mut AppState, width: u16, height: u16) -> ratatui::buffer::Buffer {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            terminal.backend().buffer().clone()
        }
        fn buffer_text(buffer: &ratatui::buffer::Buffer, width: u16, height: u16) -> String {
            let mut out = String::new();
            for y in 0..height {
                for x in 0..width {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        }

        let mut state = schedule_ui_state();
        state.host_registry.ensure(LOCAL_HOST_ID).capabilities.push("agent.history.get.request".to_owned());
        state.host_registry.set_capabilities(crate::client::LOCAL_HOST_ID, state.host_registry.capabilities(LOCAL_HOST_ID).to_vec());

        // Open History via top menu: replaces left sidebar, right pane remains visible.
        render(&mut state, 120, 36);
        let history_btn = state.layout.sidebar_history.expect("history button");
        input::handle_mouse(&mut state, click(history_btn.x + 1, history_btn.y));
        assert!(state.is_history_open());
        assert!(state.modal.is_none());
        state.on_rpc_result(
            "agent.history.get.request",
            json!({
                "entries": [{
                    "agent": {
                        "id": "agent-1",
                        "provider": "codex",
                        "status": "idle",
                        "title": "Left History Item",
                        "cwd": "/tmp/ait",
                        "workspaceId": "wks_1",
                        "updatedAt": Local::now().to_rfc3339()
                    },
                    "project": {"projectKey": "/tmp/ait", "projectName": "ait", "workspaceName": "ait", "checkout": {"cwd": "/tmp/ait"}}
                }],
                "pageInfo": {"hasMore": false, "nextCursor": null}
            }),
        );

        for (w, h) in [(120u16, 36u16), (80u16, 24u16)] {
            state.hover_pos = None;
            state.hover_target = None;
            let buf = draw_buffer(&mut state, w, h);
            let text = buffer_text(&buf, w, h);
            let flat = squash_ui(&text);
            assert!(flat.contains("Composer"), "right composer missing at {w}x{h}:\n{text}");
            let sidebar = state.layout.sidebar.expect("sidebar rect");
            let timeline = state.layout.timeline.expect("timeline rect");
            assert!(sidebar.x + sidebar.width <= timeline.x, "sidebar overlaps timeline at {w}x{h}");
            // Active menu button ("历史") is highlighted with Cyan bg.
            let h_btn = state.layout.sidebar_history.expect("history btn");
            assert_eq!(buf[(h_btn.x, h_btn.y)].bg, Color::Cyan);
        }

        // Switch directly from History to Schedules: mutually exclusive.
        let schedules_btn = state.layout.sidebar_schedules.expect("schedules btn");
        input::handle_mouse(&mut state, click(schedules_btn.x + 1, schedules_btn.y));
        assert!(state.is_schedules_open());
        assert!(!state.is_history_open());
        assert!(state.modal.is_none());
        state.on_rpc_result(
            crate::schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [schedule_ui_json("s1", json!({"name": "每日汇总"}))], "error": null}),
        );

        for (w, h) in [(120u16, 36u16), (80u16, 24u16)] {
            state.hover_pos = None;
            state.hover_target = None;
            let buf = draw_buffer(&mut state, w, h);
            let text = buffer_text(&buf, w, h);
            let flat = squash_ui(&text);
            let expected_name = if w >= 100 { "每日汇总" } else { "每日汇" };
            assert!(flat.contains(expected_name), "schedule missing at {w}x{h}:\n{text}");
            assert!(text.contains("[active]"), "schedule badge missing at {w}x{h}:\n{text}");
            assert!(flat.contains("Composer"), "composer missing at {w}x{h}:\n{text}");
            let s_btn = state.layout.sidebar_schedules.expect("schedules btn");
            assert_eq!(buf[(s_btn.x, s_btn.y)].bg, Color::Cyan);
            let sidebar = state.layout.sidebar.expect("sidebar rect");
            let timeline = state.layout.timeline.expect("timeline rect");
            assert!(sidebar.x + sidebar.width <= timeline.x);
        }

        // Entering Schedule Form widens sidebar moderately without becoming fullscreen.
        input::handle_key(&mut state, key(KeyCode::Char('n')));
        assert!(matches!(
            state.schedules_panel(),
            Some(modal) if modal.view == crate::state::SchedulesView::Form
        ));
        for (w, h) in [(120u16, 36u16), (80u16, 24u16)] {
            let buf = draw_buffer(&mut state, w, h);
            let text = buffer_text(&buf, w, h);
            assert!(squash_ui(&text).contains("Composer"), "composer covered in form at {w}x{h}:\n{text}");
            let sidebar = state.layout.sidebar.expect("sidebar rect");
            let timeline = state.layout.timeline.expect("timeline rect");
            assert!(sidebar.x + sidebar.width <= timeline.x);
            assert!(timeline.width >= 20);
        }

        // Esc exits form -> list, second Esc restores Workspaces sidebar.
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(state.is_schedules_open());
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(!state.is_schedules_open());
        assert_eq!(state.active_sidebar_panel(), crate::state::SidebarPanelKind::Workspaces);
    }

    #[test]
    fn left_sidebar_history_and_schedules_support_click_hover_and_independent_scroll() {
        use chrono::{Duration, Local};
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind, KeyModifiers};

        fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }

        let mut state = schedule_ui_state();
        state.host_registry.ensure(LOCAL_HOST_ID).capabilities.push("agent.history.get.request".to_owned());
        state.host_registry.set_capabilities(crate::client::LOCAL_HOST_ID, state.host_registry.capabilities(LOCAL_HOST_ID).to_vec());

        // History scroll & click row -> opens in right pane and focuses Timeline.
        state.open_history_modal();
        let now = Local::now();
        state.on_rpc_result(
            "agent.history.get.request",
            json!({
                "entries": [
                    {
                        "agent": {"id": "agent-1", "provider": "codex", "status": "idle", "title": "First", "cwd": "/tmp/ait", "workspaceId": "wks_1", "updatedAt": now.to_rfc3339()},
                        "project": {"projectKey": "/tmp/ait", "projectName": "ait", "workspaceName": "ait", "checkout": {"cwd": "/tmp/ait"}}
                    },
                    {
                        "agent": {"id": "agent-2", "provider": "codex", "status": "idle", "title": "Second", "cwd": "/tmp/ait", "workspaceId": "wks_1", "updatedAt": (now - Duration::hours(1)).to_rfc3339()},
                        "project": {"projectKey": "/tmp/ait", "projectName": "ait", "workspaceName": "ait", "checkout": {"cwd": "/tmp/ait"}}
                    }
                ],
                "pageInfo": {"hasMore": false, "nextCursor": null}
            }),
        );
        render(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar rect");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::ScrollDown, sidebar.x + 2, sidebar.y + 4),
        );
        assert_eq!(state.history_panel().unwrap().selected, 1);

        let second_row_y = state
            .layout
            .sidebar_history_rows
            .iter()
            .find(|(_, idx)| *idx == 1)
            .map(|(y, _)| *y)
            .expect("second history row");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, sidebar.x + 2, second_row_y),
        );
        assert_eq!(state.hover_target, Some(ClickKind::HistoryRow(1)));
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), sidebar.x + 2, second_row_y),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("agent-2"));
        assert_eq!(state.focus, Focus::Timeline);
        assert!(state.is_history_open());

        // Clicking Composer on the right enters Insert mode while left History stays visible.
        let composer = state.layout.composer.expect("composer rect");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), composer.x + 2, composer.y + 1),
        );
        assert_eq!(state.mode, InputMode::Insert);
        assert!(state.is_history_open());

        // Switch to Schedules: hover & click a schedule row opens Detail; click run opens agent.
        state.open_schedules_modal();
        state.on_rpc_result(
            crate::schedules::SCHEDULE_LIST_METHOD,
            json!({"schedules": [
                schedule_ui_json("s1", json!({"name": "计划A"})),
                schedule_ui_json("s2", json!({"name": "计划B"}))
            ], "error": null}),
        );
        render(&mut state, 120, 36);
        let sched_row_y = state
            .layout
            .sidebar_schedule_rows
            .iter()
            .find(|(_, idx)| *idx == 1)
            .map(|(y, _)| *y)
            .expect("second schedule row");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, sidebar.x + 2, sched_row_y),
        );
        assert_eq!(state.hover_target, Some(ClickKind::ScheduleRow(1)));
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), sidebar.x + 2, sched_row_y),
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, .. })
                if method == crate::schedules::SCHEDULE_INSPECT_METHOD
        )));
        assert_eq!(
            state.schedules_panel().unwrap().view,
            crate::state::SchedulesView::Detail
        );

        state.on_rpc_result(
            crate::schedules::SCHEDULE_INSPECT_METHOD,
            json!({
                "schedule": schedule_ui_json("s2", json!({
                    "name": "计划B",
                    "runs": [{
                        "id": "r1",
                        "scheduledFor": "2026-12-19T10:00:00Z",
                        "startedAt": "2026-12-19T10:00:00Z",
                        "endedAt": "2026-12-19T10:00:05Z",
                        "status": "succeeded",
                        "agentId": "agent-1",
                        "output": "ok",
                        "error": null
                    }]
                })),
                "error": null
            }),
        );
        render(&mut state, 120, 36);
        let run_y = state
            .layout
            .sidebar_schedule_run_rows
            .first()
            .map(|(y, _)| *y)
            .expect("schedule run row");
        let detail_sidebar = state.layout.sidebar.expect("detail sidebar rect");
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, detail_sidebar.x + 2, run_y),
        );
        assert_eq!(state.hover_target, Some(ClickKind::ScheduleRunRow(0)));
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), detail_sidebar.x + 2, run_y),
        );
        assert_eq!(state.selected_agent.as_deref(), Some("agent-1"));
        assert_eq!(state.focus, Focus::Timeline);
    }

    #[test]
    fn help_and_online_modal_page_keys_scroll_and_clamp_after_render() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        fn frame_text(state: &mut AppState, width: u16, height: u16) -> String {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, state)).unwrap();
            let buffer = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..height {
                for x in 0..width {
                    out.push_str(buffer[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        }
        fn squash(text: &str) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);

        let mut state = sample_state();
        state.modal = Some(Modal::Help);
        let top_raw = frame_text(&mut state, 80, 24);
        assert!(top_raw.contains("1-19/"), "{top_raw}");
        let top = squash(&top_raw);
        assert!(!top.contains(&squash("点击底栏用度角标")), "{top}");
        let mut scrolled = String::new();
        for _ in 0..30 {
            input::handle_key(&mut state, key(KeyCode::PageDown));
            scrolled = squash(&frame_text(&mut state, 80, 24));
            if scrolled.contains(&squash("点击底栏用度角标")) {
                break;
            }
        }
        assert!(
            scrolled.contains(&squash("点击底栏用度角标")),
            "help PageDown should reveal lower entries: {scrolled}"
        );
        // Repeated PageDown clamps at the end instead of scrolling past it.
        for _ in 0..40 {
            input::handle_key(&mut state, key(KeyCode::PageDown));
        }
        let _ = frame_text(&mut state, 80, 24);
        let end_scroll = state.help_scroll;
        input::handle_key(&mut state, key(KeyCode::PageDown));
        let _ = frame_text(&mut state, 80, 24);
        assert_eq!(state.help_scroll, end_scroll);
        input::handle_key(&mut state, key(KeyCode::PageUp));
        assert!(state.help_scroll < end_scroll);
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(state.modal.is_none());
        assert_eq!(state.help_scroll, 0);
        assert_eq!(state.help_page_rows, 0);

        // Online modal: long logged-in host list scrolls and clamps at the end.
        state.apply_online_snapshot(crate::online::Snapshot {
            phase: crate::online::Phase::Online,
            name: "User".to_owned(),
            hosts: (0..30)
                .map(|index| crate::online::Host {
                    host_id: format!("node-{index:02}"),
                    name: format!("host-{index:02}"),
                    node_id: Some(format!("node-{index:02}")),
                    server_id: Some(format!("server-{index:02}")),
                    instance_id: Some(format!("instance-{index:02}")),
                    state: "online".to_owned(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
        state.modal = Some(Modal::Online(Default::default()));
        let top = squash(&frame_text(&mut state, 100, 20));
        assert!(!top.contains(&squash("host-29")), "{top}");
        input::handle_key(&mut state, key(KeyCode::PageDown));
        let scrolled = squash(&frame_text(&mut state, 100, 20));
        assert_ne!(scrolled, top, "online PageDown should scroll the host list");
        for _ in 0..5 {
            input::handle_key(&mut state, key(KeyCode::PageDown));
        }
        let bottom = squash(&frame_text(&mut state, 100, 20));
        assert!(bottom.contains(&squash("host-29")), "{bottom}");
        for _ in 0..10 {
            input::handle_key(&mut state, key(KeyCode::PageDown));
        }
        let _ = frame_text(&mut state, 100, 20);
        let end_scroll = match &state.modal {
            Some(Modal::Online(modal)) => modal.scroll,
            _ => panic!("online modal"),
        };
        input::handle_key(&mut state, key(KeyCode::PageDown));
        let _ = frame_text(&mut state, 100, 20);
        let after = match &state.modal {
            Some(Modal::Online(modal)) => modal.scroll,
            _ => panic!("online modal"),
        };
        assert_eq!(after, end_scroll);
    }

    #[test]
    fn bot_settings_renders_launchable_agents_empty_unsupported_populated_and_scrolls() {
        use crate::bot::{
            BOT_AGENT_CONFIGS_FEATURE, BOT_CORE_CAPABILITIES, BOT_PERMISSIONS_UPDATE_METHOD,
            BotAgentConfig, BotAgentFeatureValue, BotExecution, BotPermissions, BotStateKind,
            BotView,
        };
        use crate::state::{BotModal, BotPane};
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        use std::collections::BTreeMap;

        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        let make_state =
            |supports_feature: bool, supports_update: bool, permissions: BotPermissions| {
                let mut state = AppState::new("ws://local".to_owned());
                state.workspaces.push(Workspace {
                    id: "ws-1".to_owned(),
                    name: "alpha".to_owned(),
                    workspace_directory: "/tmp/alpha".to_owned(),
                    ..Default::default()
                });
                state.selected_workspace = Some("ws-1".to_owned());
                state.host_registry.set_capabilities(LOCAL_HOST_ID, BOT_CORE_CAPABILITIES
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect());
                if supports_update {
                    state.host_registry.ensure(LOCAL_HOST_ID).capabilities.push(BOT_PERMISSIONS_UPDATE_METHOD.to_owned());
                }
                if supports_feature {
                    state.host_registry.ensure(LOCAL_HOST_ID).features.push(BOT_AGENT_CONFIGS_FEATURE.to_owned());
                }
                let modal = BotModal {
                    host_id: "local".to_owned(),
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
                state.selected_agent = Some(crate::state::bot_tab_id("ws-1"));
                state
            };

        // 1. Unsupported host shows upgrade hint and no add button.
        let mut unsupported = make_state(
            false,
            false,
            BotPermissions {
                groups: vec!["observe".to_owned()],
                manage_scope: None,
                modes: Vec::new(),
                has_agent_configs: false,
                agent_configs: None,
            },
        );
        let text = render_text(&mut unsupported, 120, 36);
        let compact = text.replace(' ', "");
        assert!(compact.contains("Bot可启动的Agent"));
        assert!(compact.contains("请升级Host后逐项配置Agent。"));
        assert!(unsupported.layout.bot_agent_config_add.is_none());

        // 2. Empty supported list shows empty guidance and clickable add button.
        let mut empty = make_state(
            true,
            true,
            BotPermissions {
                groups: vec!["observe".to_owned(), "create_agents".to_owned()],
                manage_scope: Some("bot".to_owned()),
                modes: Vec::new(),
                has_agent_configs: true,
                agent_configs: Some(Vec::new()),
            },
        );
        let text = render_text(&mut empty, 120, 36);
        assert!(
            text.replace(' ', "")
                .contains("列表为空，Bot不能启动Agent。")
        );
        let add_rect = empty.layout.bot_agent_config_add.expect("add button rect");
        let actions = input::handle_mouse(
            &mut empty,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                add_rect.x + 2,
                add_rect.y,
            ),
        );
        assert_eq!(empty.active_bot().unwrap().view, BotPane::AgentConfigEdit);
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, .. }) if method == "provider.available.list.request"
        )));

        // 3. Populated long list renders entries, supports click edit/remove, and scrolls.
        let configs: Vec<BotAgentConfig> = (0..8)
            .map(|i| {
                let mut features = BTreeMap::new();
                features.insert(
                    "fast_mode".to_owned(),
                    BotAgentFeatureValue::Bool(i % 2 == 0),
                );
                BotAgentConfig {
                    provider: "codex".to_owned(),
                    model: format!("gpt-5-long-model-name-{i}"),
                    mode_id: "auto".to_owned(),
                    thinking_option_id: Some("high".to_owned()),
                    feature_values: features,
                }
            })
            .collect();
        let mut populated = make_state(
            true,
            true,
            BotPermissions {
                groups: vec!["observe".to_owned(), "create_agents".to_owned()],
                manage_scope: Some("bot".to_owned()),
                modes: Vec::new(),
                has_agent_configs: true,
                agent_configs: Some(configs),
            },
        );
        let text = render_text(&mut populated, 100, 26);
        assert!(text.contains("codex / gpt-5-long-model-name-0"));
        assert!(text.contains("auto · high · fast_mode = true"));
        let edit_btn = populated
            .layout
            .bot_agent_config_edit_btns
            .first()
            .map(|(rect, _)| *rect)
            .expect("edit button rect");
        let remove_btn = populated
            .layout
            .bot_agent_config_remove_btns
            .first()
            .map(|(rect, _)| *rect)
            .expect("remove button rect");

        // Scroll down on compact viewport.
        populated.bot_scroll(10);
        let scrolled = render_text(&mut populated, 100, 26);
        assert!(scrolled.contains("gpt-5-long-model-name-7"));

        // Reset scroll and click edit button.
        populated.bot_scroll_home();
        render(&mut populated, 100, 26);
        let _ = input::handle_mouse(
            &mut populated,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                edit_btn.x + 1,
                edit_btn.y,
            ),
        );
        assert_eq!(
            populated.active_bot().unwrap().view,
            BotPane::AgentConfigEdit
        );
        assert_eq!(
            populated
                .active_bot()
                .unwrap()
                .agent_config_editor
                .as_ref()
                .unwrap()
                .edit_index,
            Some(0)
        );
        // Esc returns to Settings, then click remove triggers permissions update.
        input::handle_key(
            &mut populated,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );
        assert_eq!(populated.active_bot().unwrap().view, BotPane::Settings);
        render(&mut populated, 100, 26);
        let actions = input::handle_mouse(
            &mut populated,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                remove_btn.x + 1,
                remove_btn.y,
            ),
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == BOT_PERMISSIONS_UPDATE_METHOD
                    && params["permissions"]["modes"] == serde_json::json!({})
                    && params["permissions"]["agentConfigs"].as_array().unwrap().len() == 7
        )));
    }

    #[test]
    fn bot_agent_config_editor_renders_search_and_supports_mouse_selection() {
        use crate::bot::{
            BOT_AGENT_CONFIGS_FEATURE, BOT_CORE_CAPABILITIES, BOT_PERMISSIONS_UPDATE_METHOD,
            BotExecution, BotPermissions, BotStateKind, BotView, PROVIDER_FEATURES_LIST_METHOD,
            PROVIDER_MODES_LIST_METHOD,
        };
        use crate::client::protocol::{
            ModelInfo, ProviderInfo, ProviderModeInfo, SelectOption, Workspace,
        };
        use crate::state::{
            BotAgentConfigEditor, BotAgentConfigField, BotModal, BotPane, bot_tab_id,
        };
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        let mut state = AppState::new("ws://local".to_owned());
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            name: "alpha".to_owned(),
            workspace_directory: "/tmp/alpha".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("ws-1".to_owned());
        state.host_registry.set_capabilities(LOCAL_HOST_ID, BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect());
        state.host_registry.ensure(LOCAL_HOST_ID).capabilities.push(BOT_PERMISSIONS_UPDATE_METHOD.to_owned());
        state.host_registry.ensure(LOCAL_HOST_ID).capabilities.push(PROVIDER_MODES_LIST_METHOD.to_owned());
        state.host_registry.ensure(LOCAL_HOST_ID).capabilities.push(PROVIDER_FEATURES_LIST_METHOD.to_owned());
        state.host_registry.ensure(LOCAL_HOST_ID).features.push(BOT_AGENT_CONFIGS_FEATURE.to_owned());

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
                thinking_options: vec![SelectOption {
                    id: "high".to_owned(),
                    label: "High".to_owned(),
                }],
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
        let modes = vec![ProviderModeInfo {
            id: "auto".to_owned(),
            label: "Auto".to_owned(),
            description: None,
        }];
        let key = state.bot_catalog_cache_key(crate::client::LOCAL_HOST_ID);
        state
            .bot_catalog_cache
            .providers
            .insert(key.clone(), providers.clone());
        state
            .bot_catalog_cache
            .models
            .entry(key.clone())
            .or_default()
            .insert("codex".to_owned(), codex_models.clone());
        state
            .bot_catalog_cache
            .models
            .entry(key.clone())
            .or_default()
            .insert("opencode".to_owned(), opencode_models.clone());
        state
            .bot_catalog_cache
            .modes
            .entry(key.clone())
            .or_default()
            .insert("codex".to_owned(), modes.clone());
        state
            .bot_catalog_cache
            .modes
            .entry(key)
            .or_default()
            .insert("opencode".to_owned(), modes.clone());

        let mut editor = BotAgentConfigEditor::for_add();
        editor.providers = providers;
        editor.providers_loading = false;
        editor.desired_provider = "codex".to_owned();
        editor.models = codex_models;
        editor.desired_model = "gpt-5.4".to_owned();
        editor.models_loading = false;
        editor.modes = modes;
        editor.desired_mode_id = "auto".to_owned();
        editor.modes_loading = false;
        editor.features_loaded = true;
        editor.field = BotAgentConfigField::Provider;

        let modal = BotModal {
            host_id: "local".to_owned(),
            workspace_id: "ws-1".to_owned(),
            workspace_title: "alpha".to_owned(),
            supported: true,
            loaded: true,
            view: BotPane::AgentConfigEdit,
            bot: Some(BotView {
                workspace_id: "ws-1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5.4".to_owned()),
                    ..Default::default()
                },
                builtin_channel_id: "ch-1".to_owned(),
                state: BotStateKind::Active,
                permissions: Some(BotPermissions {
                    groups: vec!["observe".to_owned(), "create_agents".to_owned()],
                    manage_scope: Some("bot".to_owned()),
                    modes: Vec::new(),
                    has_agent_configs: true,
                    agent_configs: Some(Vec::new()),
                }),
                wake_scope: Some("own".to_owned()),
                created_at: "t".to_owned(),
            }),
            agent_config_editor: Some(editor),
            ..Default::default()
        };
        state.bot_tabs.insert("ws-1".to_owned(), modal);
        state.sync_synthetic_agents();
        state.selected_agent = Some(bot_tab_id("ws-1"));

        let text = render_text(&mut state, 120, 36);
        assert!(
            text.replace(' ', "").contains("搜索模型"),
            "search row missing:\n{text}"
        );
        let search_area = state
            .layout
            .bot_agent_config_search_area
            .expect("search click target");
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                search_area.x + 2,
                search_area.y,
            ),
        );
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

        // Search results render across providers; no-match renders an empty hint.
        state.bot_agent_config_search_paste("claude");
        let text = render_text(&mut state, 120, 36);
        assert!(text.contains("Claude X"), "search match missing:\n{text}");
        assert!(text.contains("[opencode]"), "provider label missing:\n{text}");
        assert_eq!(state.layout.bot_agent_config_search_rows.len(), 1);
        state.bot_agent_config_search_clear();
        state.bot_agent_config_search_paste("no-such-model");
        let text = render_text(&mut state, 120, 36);
        assert!(
            text.replace(' ', "").contains("无匹配模型"),
            "empty search state missing:\n{text}"
        );

        // Clicking a search result applies provider/model from cache.
        state.bot_agent_config_search_clear();
        state.bot_agent_config_search_paste("claude");
        let _ = render_text(&mut state, 120, 36);
        let row = state.layout.bot_agent_config_search_rows[0].0;
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), row.x + 1, row.y),
        );
        assert!(
            !actions.iter().any(|action| matches!(
                action,
                crate::state::Action::Rpc(crate::state::RpcRequest { method, .. })
                    if method == "provider.models.list.request"
                        || method == PROVIDER_MODES_LIST_METHOD
            )),
            "cached search selection must not refetch catalogs: {actions:?}"
        );
        let editor = state
            .active_bot()
            .unwrap()
            .agent_config_editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.desired_provider, "opencode");
        assert_eq!(editor.desired_model, "claude-x");
        assert!(editor.search_filter.is_empty());

        // Clicking provider/model rows selects from cache.
        let _ = render_text(&mut state, 120, 36);
        let provider_row = state.layout.bot_agent_config_provider_rows[0].0;
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                provider_row.x + 1,
                provider_row.y,
            ),
        );
        let editor = state
            .active_bot()
            .unwrap()
            .agent_config_editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.desired_provider, "codex");
        assert_eq!(editor.models.len(), 2);

        let _ = render_text(&mut state, 120, 36);
        assert_eq!(state.layout.bot_agent_config_model_rows.len(), 2);
        let model_row = state.layout.bot_agent_config_model_rows[1].0;
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                model_row.x + 1,
                model_row.y,
            ),
        );
        let editor = state
            .active_bot()
            .unwrap()
            .agent_config_editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.field, BotAgentConfigField::Model);
        assert_eq!(editor.model_idx, 1);
        assert_eq!(editor.desired_model, "gpt-4o");
    }

    #[test]
    fn bot_self_model_editor_renders_search_and_supports_mouse_selection() {
        use crate::bot::{
            BOT_CORE_CAPABILITIES, BotExecution, BotStateKind, BotView,
        };
        use crate::client::protocol::{ModelInfo, ProviderInfo, Workspace};
        use crate::state::{BotEditor, BotEditorField, BotModal, BotPane, bot_tab_id};
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        let mut state = AppState::new("ws://local".to_owned());
        state.workspaces.push(Workspace {
            id: "ws-1".to_owned(),
            name: "alpha".to_owned(),
            workspace_directory: "/tmp/alpha".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("ws-1".to_owned());
        state.host_registry.set_capabilities(LOCAL_HOST_ID, BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect());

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

        let editor = BotEditor {
            selector: crate::state::ModelSelectorState {
                providers,
                provider_idx: 0,
                desired_provider: "codex".to_owned(),
                desired_model: "gpt-5.4".to_owned(),
                models: codex_models,
                ..Default::default()
            },
            editing: true,
            field: BotEditorField::Provider,
            ..Default::default()
        };
        let modal = BotModal {
            host_id: "local".to_owned(),
            workspace_id: "ws-1".to_owned(),
            workspace_title: "alpha".to_owned(),
            supported: true,
            loaded: true,
            view: BotPane::Setup,
            bot: Some(BotView {
                workspace_id: "ws-1".to_owned(),
                execution: BotExecution {
                    provider: "codex".to_owned(),
                    model: Some("gpt-5.4".to_owned()),
                    ..Default::default()
                },
                builtin_channel_id: "ch-1".to_owned(),
                state: BotStateKind::Active,
                ..Default::default()
            }),
            editor: Some(editor),
            ..Default::default()
        };
        state.bot_tabs.insert("ws-1".to_owned(), modal);
        state.sync_synthetic_agents();
        state.selected_agent = Some(bot_tab_id("ws-1"));

        let text = render_text(&mut state, 120, 36);
        assert!(
            text.replace(' ', "").contains("搜索模型"),
            "search row missing:\n{text}"
        );
        let search_area = state
            .layout
            .bot_self_model_search_area
            .expect("search click target");
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, search_area.x + 2, search_area.y),
        );
        assert_eq!(
            state.hover_target,
            Some(crate::state::ClickKind::BotSelfModelSearchArea)
        );
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                search_area.x + 2,
                search_area.y,
            ),
        );
        assert_eq!(
            state
                .active_bot()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .field,
            BotEditorField::Search
        );

        // Search results render across providers; empty/no-match/error states render.
        state.bot_editor_search_paste("claude");
        let text = render_text(&mut state, 120, 36);
        assert!(text.contains("Claude X"), "search match missing:\n{text}");
        assert!(text.contains("[opencode]"), "provider label missing:\n{text}");
        assert_eq!(state.layout.bot_self_model_search_rows.len(), 1);
        state.bot_editor_search_clear();
        state.bot_editor_search_paste("loading-query");
        state.active_bot_mut().unwrap().editor.as_mut().unwrap().providers_loading = true;
        let text = render_text(&mut state, 120, 36);
        assert!(
            text.replace(' ', "").contains("加载中"),
            "loading search state missing:\n{text}"
        );
        state.active_bot_mut().unwrap().editor.as_mut().unwrap().providers_loading = false;
        state.bot_editor_search_clear();
        state.bot_editor_search_paste("no-such-model");
        let text = render_text(&mut state, 120, 36);
        assert!(
            text.replace(' ', "").contains("无匹配模型"),
            "empty search state missing:\n{text}"
        );
        state.active_bot_mut().unwrap().editor.as_mut().unwrap().error =
            Some("模型目录加载失败".to_owned());
        let text = render_text(&mut state, 120, 36);
        assert!(
            text.replace(' ', "").contains("模型目录加载失败"),
            "error state missing:\n{text}"
        );
        state.active_bot_mut().unwrap().editor.as_mut().unwrap().error = None;

        // Clicking a search result applies provider/model from cache.
        state.bot_editor_search_clear();
        state.bot_editor_search_paste("claude");
        let _ = render_text(&mut state, 120, 36);
        let row = state.layout.bot_self_model_search_rows[0].0;
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), row.x + 1, row.y),
        );
        assert!(
            !actions.iter().any(|action| matches!(
                action.rpc_method(),
                Some("provider.models.list.request" | "provider.available.list.request")
            )),
            "cached search selection must not refetch catalogs: {actions:?}"
        );
        let editor = state
            .active_bot()
            .unwrap()
            .editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.field, BotEditorField::Model);
        assert_eq!(editor.desired_provider, "opencode");
        assert_eq!(editor.desired_model, "claude-x");
        assert!(editor.search_filter.is_empty());

        // Clicking provider/model rows selects from cache.
        let _ = render_text(&mut state, 120, 36);
        let provider_row = state.layout.bot_self_model_provider_rows[0].0;
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                provider_row.x + 1,
                provider_row.y,
            ),
        );
        let editor = state
            .active_bot()
            .unwrap()
            .editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.desired_provider, "codex");
        assert_eq!(editor.models.len(), 2);

        let _ = render_text(&mut state, 120, 36);
        assert_eq!(state.layout.bot_self_model_model_rows.len(), 2);
        let model_row = state.layout.bot_self_model_model_rows[1].0;
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                model_row.x + 1,
                model_row.y,
            ),
        );
        let editor = state
            .active_bot()
            .unwrap()
            .editor
            .as_ref()
            .unwrap();
        assert_eq!(editor.field, BotEditorField::Model);
        assert_eq!(editor.model_idx, 1);
        assert_eq!(editor.desired_model, "gpt-4o");
    }

    #[test]
    fn bot_wake_scope_renders_gating_hover_click_saving_and_failure_revert() {
        use crate::bot::{
            BOT_CORE_CAPABILITIES, BOT_NOTIFICATIONS_LIST_METHOD, BOT_SETUP_METHOD,
            BOT_UPDATE_METHOD, BotExecution, BotStateKind, BotView, BotWakeScope,
        };
        use crate::client::protocol::{ModelInfo, ProviderInfo, Workspace};
        use crate::state::{Action, BotEditor, BotModal, BotPane, ClickKind, RpcRequest, bot_tab_id};
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        let base_state = |with_capability: bool, wake_scope: Option<&str>| {
            let mut state = AppState::new("ws://local".to_owned());
            state.workspaces.push(Workspace {
                id: "ws-1".to_owned(),
                name: "alpha".to_owned(),
                workspace_directory: "/tmp/alpha".to_owned(),
                ..Default::default()
            });
            state.selected_workspace = Some("ws-1".to_owned());
            let mut caps: Vec<String> = BOT_CORE_CAPABILITIES
                .iter()
                .map(|m| (*m).to_owned())
                .collect();
            if with_capability {
                caps.push(BOT_NOTIFICATIONS_LIST_METHOD.to_owned());
            }
            state.host_registry.set_capabilities(LOCAL_HOST_ID, caps);
            state.bot_tabs.insert(
                "ws-1".to_owned(),
                BotModal {
                    host_id: "local".to_owned(),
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
                        wake_scope: wake_scope.map(str::to_owned),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            );
            state.sync_synthetic_agents();
            state.selected_agent = Some(bot_tab_id("ws-1"));
            state
        };

        let squash = |s: &str| s.chars().filter(|ch| !ch.is_whitespace()).collect::<String>();

        // 1. Missing wake_scope hides the notification section and registers no rows.
        let mut hidden = base_state(true, None);
        let text = render_text(&mut hidden, 120, 36);
        assert!(!squash(&text).contains("通知唤醒范围"), "{text}");
        assert!(hidden.layout.bot_wake_scope_rows.is_empty());

        // 2. Host lacking capability renders read-only hint and registers no interactive rows.
        let mut readonly = base_state(false, Some("own"));
        let text = render_text(&mut readonly, 120, 36);
        let flat = squash(&text);
        assert!(flat.contains("通知唤醒范围"), "{text}");
        assert!(flat.contains("仅自己的工作（默认）"), "{text}");
        assert!(flat.contains("此主机不支持修改"), "{text}");
        assert!(readonly.layout.bot_wake_scope_rows.is_empty());

        // 3. Supported host renders editable options, hover highlight + [w] badge, click saves & reverts on failure.
        let mut state = base_state(true, Some("own"));
        let text = render_text(&mut state, 120, 36);
        let flat = squash(&text);
        assert!(flat.contains("通知唤醒范围"), "{text}");
        assert!(flat.contains("仅自己的工作（默认）"), "{text}");
        assert!(flat.contains("此Workspace中的全部通知"), "{text}");
        assert!(flat.contains("全部通知会增加模型调用"), "{text}");
        assert_eq!(state.layout.bot_wake_scope_rows.len(), 2);

        let all_row = state
            .layout
            .bot_wake_scope_rows
            .iter()
            .find(|(_, scope)| *scope == BotWakeScope::All)
            .map(|(rect, _)| *rect)
            .expect("all option rect");
        let own_row = state
            .layout
            .bot_wake_scope_rows
            .iter()
            .find(|(_, scope)| *scope == BotWakeScope::Own)
            .map(|(rect, _)| *rect)
            .expect("own option rect");

        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, all_row.x + 2, all_row.y),
        );
        assert_eq!(
            state.hover_target,
            Some(ClickKind::BotWakeScopeOption(BotWakeScope::All))
        );
        let hovered_buf = render_buffer(&mut state, 120, 36);
        assert_eq!(
            hovered_buf[(all_row.x + 2, all_row.y)].bg,
            crate::ui::theme::Theme::default().hover_bg
        );
        assert!(buffer_text(&hovered_buf).contains("[w]"));

        // Clicking current "own" option sends no request.
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), own_row.x + 2, own_row.y),
        );
        assert!(actions.is_empty());

        // Clicking "all" sends bot.update.request with only workspaceId + wakeScope.
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), all_row.x + 2, all_row.y),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_UPDATE_METHOD
                    && params == &serde_json::json!({"workspaceId": "ws-1", "wakeScope": "all"})
        ));
        let saving_text = render_text(&mut state, 120, 36);
        let saving_flat = squash(&saving_text);
        assert!(saving_flat.contains("正在保存通知唤醒范围"), "{saving_text}");
        assert!(saving_flat.contains("●此Workspace中的全部通知"), "{saving_text}");

        // Failure reverts visual selection back to "own" and shows error.
        let req_id = match &actions[0] {
            Action::Rpc(req) => req.request_id.clone(),
            _ => unreachable!(),
        };
        state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_UPDATE_METHOD.to_owned(),
            request_id: Some(req_id),
            code: "internal".to_owned(),
            message: "save failed".to_owned(),
        });
        let reverted_text = render_text(&mut state, 120, 36);
        let reverted_flat = squash(&reverted_text);
        assert!(reverted_flat.contains("●仅自己的工作（默认）"), "{reverted_text}");
        assert!(reverted_text.contains("save failed"), "{reverted_text}");

        // 4. Setup renders wake scope on supported host (even at 80x24) and click selects it.
        let mut setup = base_state(true, None);
        if let Some(modal) = setup.active_bot_mut() {
            modal.bot = None;
            modal.view = BotPane::Setup;
            modal.editor = Some(BotEditor {
                selector: crate::state::ModelSelectorState {
                    providers: vec![ProviderInfo {
                        provider: "codex".to_owned(),
                        available: true,
                        error: None,
                    }],
                    models: vec![ModelInfo {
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
                ..Default::default()
            });
        }
        let setup_text_compact = render_text(&mut setup, 80, 24);
        let setup_flat = squash(&setup_text_compact);
        assert!(setup_flat.contains("通知唤醒范围"), "{setup_text_compact}");
        assert!(
            setup_flat.contains("此Workspace中的全部通知"),
            "{setup_text_compact}"
        );
        assert_eq!(setup.layout.bot_setup_wake_scope_rows.len(), 2);
        let setup_all = setup
            .layout
            .bot_setup_wake_scope_rows
            .iter()
            .find(|(_, scope)| *scope == BotWakeScope::All)
            .map(|(rect, _)| *rect)
            .expect("setup all rect");
        let _ = input::handle_mouse(
            &mut setup,
            mouse(MouseEventKind::Moved, setup_all.x + 2, setup_all.y),
        );
        assert_eq!(
            setup.hover_target,
            Some(ClickKind::BotSetupWakeScope(BotWakeScope::All))
        );
        let _ = input::handle_mouse(
            &mut setup,
            mouse(MouseEventKind::Down(MouseButton::Left), setup_all.x + 2, setup_all.y),
        );
        let actions = setup.bot_editor_submit();
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == BOT_SETUP_METHOD && params["wakeScope"] == "all"
        ));
    }

    #[test]
    fn bot_pause_toggle_renders_clicks_gates_pending_and_keeps_state_on_error() {
        use crate::bot::{
            BOT_CORE_CAPABILITIES, BOT_PAUSE_METHOD, BOT_RESUME_METHOD, BotExecution,
            BotStateKind, BotView,
        };
        use crate::client::protocol::Workspace;
        use crate::state::{Action, BotModal, BotPane, ClickKind, RpcRequest, bot_tab_id};
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        let state_for = |state_kind: BotStateKind, caps: Vec<String>| {
            let mut state = AppState::new("ws://local".to_owned());
            state.workspaces.push(Workspace {
                id: "ws-1".to_owned(),
                name: "alpha".to_owned(),
                workspace_directory: "/tmp/alpha".to_owned(),
                ..Default::default()
            });
            state.selected_workspace = Some("ws-1".to_owned());
            state
                .host_registry
                .set_capabilities(LOCAL_HOST_ID, caps);
            state.bot_tabs.insert(
                "ws-1".to_owned(),
                BotModal {
                    host_id: "local".to_owned(),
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
                        state: state_kind,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            );
            state.sync_synthetic_agents();
            state.selected_agent = Some(bot_tab_id("ws-1"));
            state
        };
        let caps: Vec<String> = BOT_CORE_CAPABILITIES
            .iter()
            .map(|method| (*method).to_owned())
            .collect();
        let squash = |text: &str| {
            text.chars()
                .filter(|ch| !ch.is_whitespace())
                .collect::<String>()
        };

        // 1. Active Bot renders a checked switch, hover badge and click sends pause.
        let mut state = state_for(BotStateKind::Active, caps.clone());
        let text = render_text(&mut state, 120, 36);
        assert!(squash(&text).contains("[✓]开启Bot"), "{text}");
        assert!(squash(&text).contains("已启用"), "{text}");
        let toggle = state.layout.bot_pause_toggle.expect("switch rect");
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, toggle.x + 2, toggle.y),
        );
        assert_eq!(state.hover_target, Some(ClickKind::BotPauseToggle));
        let hovered = render_text(&mut state, 120, 36);
        assert!(squash(&hovered).contains("[Space]"), "{hovered}");
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), toggle.x + 2, toggle.y),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == BOT_PAUSE_METHOD
        ));
        assert!(state.active_bot().is_some_and(|modal| modal.pending));

        // 2. Pending shows progress, disables the switch hit target and blocks repeats.
        let pending_text = render_text(&mut state, 120, 36);
        assert!(squash(&pending_text).contains("提交中…"), "{pending_text}");
        assert!(state.layout.bot_pause_toggle.is_none());
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), toggle.x + 2, toggle.y),
        );
        assert!(actions.is_empty(), "pending switch must not refire: {actions:?}");
        let key_actions = input::handle_key(
            &mut state,
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char(' '),
                KeyModifiers::NONE,
            ),
        );
        assert!(key_actions.is_empty(), "pending Space must not refire");

        // 3. Failure keeps the checked switch and shows the RPC error inline.
        state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_PAUSE_METHOD.to_owned(),
            request_id: None,
            code: "internal".to_owned(),
            message: "pause failed".to_owned(),
        });
        let failed = render_text(&mut state, 120, 36);
        let failed_flat = squash(&failed);
        assert!(failed_flat.contains("[✓]开启Bot"), "{failed}");
        assert!(failed_flat.contains("pausefailed"), "{failed}");
        assert!(failed_flat.contains("bot.pause.requestfailed"), "{failed}");

        // 4. Paused (directory_missing) shows the hint and clicking sends resume;
        //    a failed resume keeps the switch off and reports why.
        let mut state = state_for(
            BotStateKind::Paused {
                reason: "directory_missing".to_owned(),
            },
            caps,
        );
        let text = render_text(&mut state, 120, 36);
        let flat = squash(&text);
        assert!(flat.contains("[]开启Bot"), "{text}");
        assert!(flat.contains("Workspace目录缺失"), "{text}");
        let toggle = state.layout.bot_pause_toggle.expect("switch rect");
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), toggle.x + 2, toggle.y),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, .. })] if method == BOT_RESUME_METHOD
        ));
        state.on_client_event(crate::client::ClientEvent::RpcError {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: BOT_RESUME_METHOD.to_owned(),
            request_id: None,
            code: "workspace_not_found".to_owned(),
            message: "WorkspaceNotFound".to_owned(),
        });
        let failed = render_text(&mut state, 120, 36);
        let failed_flat = squash(&failed);
        assert!(failed_flat.contains("[]开启Bot"), "{failed}");
        assert!(failed_flat.contains("WorkspaceNotFound"), "{failed}");

        // 5. Hosts without pause/resume capabilities get a read-only row and no click target.
        let mut legacy = state_for(BotStateKind::Active, vec!["bot.get.request".to_owned()]);
        let text = render_text(&mut legacy, 120, 36);
        assert!(squash(&text).contains("不支持开启/关闭Bot"), "{text}");
        assert!(legacy.layout.bot_pause_toggle.is_none());
    }

    #[test]
    fn composer_context_usage_indicator_thresholds_breakpoints_hover_and_modal() {
        use crate::client::protocol::AgentUsage;
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        // 1. Missing lastUsage: indicator hidden and no click target.
        let mut state = sample_state();
        let text = render_text(&mut state, 120, 30);
        assert!(state.layout.composer_context_usage.is_none());
        assert!(!text.contains("$0.18"));

        // 2. Wide terminal with full lastUsage: shows percentage + cost on Composer footer.
        state.agents[0].last_usage = Some(AgentUsage {
            input_tokens: Some(48_000),
            cached_input_tokens: Some(30_000),
            output_tokens: Some(4_200),
            total_cost_usd: Some(0.18),
            context_window_max_tokens: Some(200_000),
            context_window_used_tokens: Some(84_000),
        });
        let wide = render_text(&mut state, 120, 30);
        let rect = state
            .layout
            .composer_context_usage
            .expect("wide terminal should render context indicator");
        assert!(wide.contains("42% · $0.18"), "wide output:\n{wide}");
        // Must not overlap existing Model/Thinking/Mode controls.
        if let Some(mode_rect) = state.layout.composer_mode {
            assert!(rect.x >= mode_rect.x + mode_rect.width);
        }

        // 3. Threshold colors: Normal=Gray, High (>=70%)=Yellow, Critical (>90%)=Red.
        let check_color = |used: u64, expected: Color| {
            let mut s = sample_state();
            s.agents[0].last_usage = Some(AgentUsage {
                context_window_used_tokens: Some(used),
                context_window_max_tokens: Some(200_000),
                ..Default::default()
            });
            let backend = TestBackend::new(120, 30);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut s)).unwrap();
            let r = s.layout.composer_context_usage.expect("indicator rect");
            let cell = &terminal.backend().buffer()[(r.x + 1, r.y)];
            assert_eq!(cell.fg, expected, "used={used} expected {expected:?}");
        };
        check_color(84_000, Color::Gray);
        check_color(150_000, Color::Yellow);
        check_color(190_000, Color::Red);

        // 4. Medium width drops cost and keeps compact percentage; narrow width hides it.
        // At total width 90 with sidebar (28%), composer inner width is ~63: left controls
        // (~50 cols) leave room for compact ` ⠇ 42% ` (7 cols) but not ` ⠇ 42% · $0.18 ` (15 cols).
        let medium = render_text(&mut state, 90, 26);
        assert!(state.layout.composer_context_usage.is_some());
        assert!(medium.contains("42%"), "medium output:\n{medium}");
        assert!(
            !medium.contains("42% · $0.18"),
            "medium width should drop cost:\n{medium}"
        );

        let narrow = render_text(&mut state, 52, 24);
        assert!(
            state.layout.composer_context_usage.is_none(),
            "narrow width should hide context indicator:\n{narrow}"
        );

        // 5. Hover underlines indicator; click opens ContextUsage modal with full breakdown.
        render(&mut state, 120, 30);
        let rect = state.layout.composer_context_usage.unwrap();
        let _ = input::handle_mouse(&mut state, mouse(MouseEventKind::Moved, rect.x + 1, rect.y));
        assert_eq!(state.hover_target, Some(ClickKind::ComposerContextUsage));
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), rect.x + 1, rect.y),
        );
        assert!(matches!(state.modal, Some(Modal::ContextUsage(_))));
        let squash = |text: &str| -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        };
        let modal_text = render_text(&mut state, 120, 30);
        let modal_flat = squash(&modal_text);
        assert!(modal_text.contains("Context Window"), "modal:\n{modal_text}");
        assert!(modal_text.contains("42%"), "modal:\n{modal_text}");
        assert!(modal_text.contains("84K / 200K"), "modal:\n{modal_text}");
        assert!(modal_text.contains("$0.18"), "modal:\n{modal_text}");
        assert!(modal_text.contains("Cached:"), "modal:\n{modal_text}");
        assert!(modal_text.contains("63%"), "modal:\n{modal_text}");
        assert!(modal_flat.contains("账号额度"), "modal:\n{modal_text}");

        // 6. Modal with missing lastUsage degrades gracefully.
        state.agents[0].last_usage = None;
        let empty_modal = render_text(&mut state, 120, 30);
        assert!(
            squash(&empty_modal).contains("尚未上报上下文与费用数据"),
            "empty modal:\n{empty_modal}"
        );
    }

    #[test]
    fn renders_composer_autocomplete_overlay_click_and_prompt_suggestion_ghost() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![
            crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned(),
            crate::command_center::DIRECTORY_SUGGESTIONS_METHOD.to_owned(),
        ]);
        // Make current agent idle with a prompt suggestion and empty composer.
        state.composer.take();
        state.agents[0].status = "idle".to_owned();
        state.agents[0].pending_permissions.clear();
        state.agents[0].requires_attention = false;
        state.agents[0].prompt_suggestion = Some("Explain the diff".to_owned());
        state.mode = InputMode::Insert;

        let ghost_frame = render_text(&mut state, 100, 28);
        assert!(
            ghost_frame.contains("Explain the diff") && ghost_frame.contains("[Tab]"),
            "empty idle composer should render prompt suggestion ghost text:\n{ghost_frame}"
        );

        // Type `/` and feed slash command response; render overlay and click 2nd row.
        state.composer.set_text("/");
        let _ = state.sync_composer_autocomplete();
        let _ = state.on_client_event(crate::client::ClientEvent::RpcResult {
            host_id: crate::client::LOCAL_HOST_ID.to_owned(),
            method: crate::autocomplete::AGENT_COMMANDS_LIST_METHOD.to_owned(),
            request_id: "req-1".to_owned(),
            result: json!({
                "agentId": "agent-1",
                "commands": [
                    { "name": "compact", "description": "Compact context", "argumentHint": "[note]" },
                    { "name": "review", "description": "Review changes", "argumentHint": "" }
                ],
                "error": null
            }),
        });
        let ac_frame = render_text(&mut state, 100, 28);
        assert!(
            ac_frame.contains("Slash Commands")
                && ac_frame.contains("/compact")
                && ac_frame.contains("/review"),
            "slash command overlay should render above composer:\n{ac_frame}"
        );
        assert_eq!(state.layout.composer_autocomplete_rows.len(), 2);
        let ac_rect = state.layout.composer_autocomplete_rect.expect("overlay rect");
        let (row_y, row_idx) = state.layout.composer_autocomplete_rows[1];
        assert_eq!(row_idx, 1);

        let _ = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: ac_rect.x + 2,
                row: row_y,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert_eq!(state.composer.text(), "/review ");
        assert_eq!(state.mode, InputMode::Insert);
        assert!(!state.composer_autocomplete_visible());
    }

    #[test]
    fn permission_bar_shows_plan_badge_extra_action_count_and_details_hotspot() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            provider: "codex".to_owned(),
            status: "running".to_owned(),
            title: Some("Planner".to_owned()),
            pending_permissions: vec![
                PendingPermission::from_value(&serde_json::json!({
                    "id": "p-plan",
                    "provider": "codex",
                    "name": "CodexPlanApproval",
                    "kind": "plan",
                    "metadata": {"planText": "# Plan"},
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

        let backend = TestBackend::new(110, 26);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buf = terminal.backend().buffer();
        let mut text = String::new();
        for y in 0..26 {
            for x in 0..110 {
                text.push_str(buf[(x, y)].symbol());
            }
            text.push('\n');
        }
        assert!(text.contains("PLAN APPROVAL"), "{text}");
        assert!(text.contains("[y] Implement"), "{text}");
        assert!(text.contains("[d] Dismiss"), "{text}");
        assert!(text.contains("[Enter] Details (+1)"), "{text}");
        assert!(state.layout.permission_allow.is_some());
        assert!(state.layout.permission_deny.is_some());
        assert!(state.layout.permission_details.is_some());
        assert!(state.layout.permission_next.is_some());
    }

    #[test]
    fn bot_tickets_chat_button_list_detail_answer_and_confirm_cancel() {
        use crate::bot::{
            BOT_CORE_CAPABILITIES, BOT_TICKET_ANSWER_METHOD, BOT_TICKET_CAPABILITIES,
            BOT_TICKET_GET_METHOD, BOT_TICKET_LIST_METHOD, BOT_TICKET_UPDATE_METHOD,
            BotExecution, BotStateKind, BotTicket, BotTicketSummary, BotView,
        };
        use crate::client::LOCAL_HOST_ID;
        use crate::state::{BotModal, BotPane, BotTicketInputMode};
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        use serde_json::json;

        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        let mut state = AppState::new("ws://local".to_owned());
        let mut caps: Vec<String> = BOT_CORE_CAPABILITIES
            .iter()
            .map(|m| (*m).to_owned())
            .collect();
        caps.extend(BOT_TICKET_CAPABILITIES.iter().map(|m| (*m).to_owned()));
        caps.push(BOT_TICKET_ANSWER_METHOD.to_owned());
        state.host_registry.set_capabilities(LOCAL_HOST_ID, caps);
        state.workspaces.push(Workspace {
            id: "w1".to_owned(),
            host_id: LOCAL_HOST_ID.to_owned(),
            name: "Main".to_owned(),
            workspace_directory: "/tmp/w1".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("w1".to_owned());
        let mut modal = BotModal {
            host_id: LOCAL_HOST_ID.to_owned(),
            workspace_id: "w1".to_owned(),
            workspace_title: "Main".to_owned(),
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
                state: BotStateKind::Active,
                ..Default::default()
            }),
            ..Default::default()
        };
        modal.tickets.loaded = true;
        modal.tickets.summaries = vec![
            BotTicketSummary::from_value(&json!({
                "id": "t-wait",
                "title": "Need API key decision",
                "status": "waiting",
                "waiting": {
                    "reason": "blocked",
                    "agentId": "w-agent",
                    "since": "2026-12-21T02:00:00Z",
                    "question": "Use env var or config file?"
                },
                "assignments": [{"agentId": "w-agent", "workspaceId": "w1", "assignedAt": "2026-12-21T01:00:00Z"}]
            }))
            .unwrap(),
            BotTicketSummary::from_value(&json!({
                "id": "t-open",
                "title": "Add docs",
                "status": "open"
            }))
            .unwrap(),
        ];
        state.bot_tabs.insert("w1".to_owned(), modal);
        state.selected_agent = Some(crate::state::bot_tab_id("w1"));

        // Bot Chat shows both [任务 1待答·2] and [设置].
        let chat_text = render_text(&mut state, 110, 28);
        let chat_compact = chat_text.replace(' ', "");
        assert!(chat_compact.contains("[任务1待答·2]"), "chat: {chat_text}");
        assert!(chat_compact.contains("[设置]"), "chat: {chat_text}");
        let tickets_btn = state
            .layout
            .bot_tickets_button
            .expect("tickets button rect");

        // Clicking [任务] opens BotPane::Tickets and requests list.
        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                tickets_btn.x + 1,
                tickets_btn.y,
            ),
        );
        assert_eq!(state.active_bot().unwrap().view, BotPane::Tickets);
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, .. }) if method == BOT_TICKET_LIST_METHOD
        )));

        let list_text = render_text(&mut state, 110, 28);
        let list_compact = list_text.replace(' ', "");
        assert!(list_text.contains("Need API key decision"), "list: {list_text}");
        assert!(list_compact.contains("等待回答问题"), "list: {list_text}");
        assert!(list_compact.contains("[显示已关闭任务]"), "list: {list_text}");

        // Enter opens detail and requests bot.ticket.get.request.
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert_eq!(state.active_bot().unwrap().view, BotPane::TicketDetail);
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == BOT_TICKET_GET_METHOD && params["ticketId"] == "t-wait"
        )));

        // Populate detail with question, PR, and Markdown report history.
        state.active_bot_mut().unwrap().tickets.detail_loading = false;
        state.active_bot_mut().unwrap().tickets.detail = BotTicket::from_value(&json!({
            "id": "t-wait",
            "title": "Need API key decision",
            "status": "waiting",
            "request": "Wire **auth** config",
            "waiting": {
                "reason": "blocked",
                "agentId": "w-agent",
                "since": "2026-12-21T02:00:00Z",
                "question": "Use env var or config file?"
            },
            "assignments": [{"agentId": "w-agent", "workspaceId": "w1", "assignedAt": "2026-12-21T01:00:00Z"}],
            "pulls": [{
                "number": 99,
                "url": "https://github.com/org/repo/pull/99",
                "title": "feat: auth",
                "boundBy": "agent",
                "boundAt": "2026-12-21T01:30:00Z",
                "state": "open",
                "checks": {"failing": 1, "pending": 0, "total": 2}
            }],
            "reports": [{
                "sequence": 1,
                "at": "2026-12-21T02:00:00Z",
                "source": "agent",
                "kind": "blocked",
                "agentId": "w-agent",
                "text": "Waiting for **owner** decision",
                "status": "waiting"
            }]
        }));
        let detail_text = render_text(&mut state, 110, 32);
        let detail_compact = detail_text.replace(' ', "");
        assert!(detail_compact.contains("等待回答的问题"), "detail: {detail_text}");
        assert!(detail_text.contains("Use env var or config file?"), "detail: {detail_text}");
        assert!(detail_text.contains("#99 feat: auth"), "detail: {detail_text}");
        assert!(detail_compact.contains("1项检查失败"), "detail: {detail_text}");
        assert!(detail_text.contains("Waiting for owner decision"), "detail: {detail_text}");

        // Press 'w', paste answer, press Enter -> bot.ticket.answer.request.
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('w'), KeyModifiers::NONE),
        );
        assert_eq!(
            state.active_bot().unwrap().tickets.input_mode,
            Some(BotTicketInputMode::Answer)
        );
        input::handle_paste(&mut state, "Use env var");
        let answer_render = render_text(&mut state, 110, 32);
        assert!(answer_render.contains("Use env var"), "answer: {answer_render}");
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == BOT_TICKET_ANSWER_METHOD
                    && params["agentId"] == "w-agent"
                    && params["answer"] == "Use env var"
        )));

        // Reset pending, press 'x' -> outcome -> Enter -> confirm -> 'y' -> bot.ticket.update.request.
        state.active_bot_mut().unwrap().tickets.action_pending = false;
        state.active_bot_mut().unwrap().tickets.clear_input();
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
        );
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        let confirm_render = render_text(&mut state, 110, 32);
        assert!(
            confirm_render.replace(' ', "").contains("确认取消此任务"),
            "confirm: {confirm_render}"
        );
        let cancel_actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE),
        );
        assert!(cancel_actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == BOT_TICKET_UPDATE_METHOD && params["status"] == "cancelled"
        )));
    }

    #[test]
    fn agent_id_header_button_copies_full_id_click_and_ctrl_y() {
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };

        let mut state = sample_state();
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();

        let timeline = state.layout.timeline.expect("agent conversation area");
        let btn_rect = state
            .layout
            .agent_id_button
            .expect("top-right agent id button rect");
        assert_eq!(btn_rect.y, timeline.y);
        assert_eq!(btn_rect.x + btn_rect.width, timeline.x + timeline.width - 1);
        let rendered_btn: String = (btn_rect.x..btn_rect.x + btn_rect.width)
            .map(|x| terminal.backend().buffer()[(x, btn_rect.y)].symbol())
            .collect();
        let rendered_btn_flat: String = rendered_btn
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert_eq!(
            rendered_btn_flat, "[agent-1]",
            "button rect mismatch: {rendered_btn:?}"
        );

        let moved = MouseEvent {
            kind: MouseEventKind::Moved,
            column: btn_rect.x + 1,
            row: btn_rect.y,
            modifiers: KeyModifiers::NONE,
        };
        input::handle_mouse(&mut state, moved);
        assert_eq!(
            state.hover_target,
            Some(ClickKind::AgentIdCopy("agent-1".to_owned()))
        );
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        assert_eq!(
            terminal.backend().buffer()[(btn_rect.x + 1, btn_rect.y)].bg,
            crate::ui::theme::Theme::default().hover_bg
        );

        state.mode = InputMode::Insert;
        let actions = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: btn_rect.x + 1,
                row: btn_rect.y,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert_eq!(state.mode, InputMode::Normal);
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::CopyText { text }] if text == "agent-1"
        ));
        assert!(
            state.status_message.contains("复制"),
            "{}",
            state.status_message
        );

        let mut state = sample_state();
        state.focus = Focus::Timeline;
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::CopyText { text }] if text == "agent-1"
        ));
    }

    #[test]
    fn rewind_timeline_button_modal_render_keyboard_mouse_and_pgup_pgdn() {
        use crate::rewind::{AGENT_REWIND_METHOD, RewindCapabilities, RewindMode, RewindStep};
        use crate::state::TimelineView;
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        let mut state = sample_state();
        state.focus = Focus::Timeline;
        state.agents[0].rewind = RewindCapabilities {
            conversation: true,
            files: true,
            both: true,
        };
        state.timelines.get_mut("agent-1").unwrap().entries[0].item["messageId"] =
            json!("msg-user-1");
        let view = TimelineView {
            selected_entry: Some(0),
            follow: false,
            ..Default::default()
        };
        state.timeline_views.insert("agent-1".to_owned(), view);

        // 1) 无 daemon 能力时隐藏 [z 回退] 入口。
        let without_cap = render_text(&mut state, 100, 26);
        assert!(!without_cap.contains("[z "));
        assert!(state.layout.timeline_rewind_button.is_none());

        // 2) 开启能力后显示 [z 回退] 且可点击打开 Rewind 弹窗。
        state.host_registry.set_capabilities(LOCAL_HOST_ID, vec![AGENT_REWIND_METHOD.to_owned()]);
        let with_cap = render_text(&mut state, 100, 26);
        assert!(with_cap.contains("[z ") && with_cap.contains("回"));
        let (btn_rect, btn_idx) = state
            .layout
            .timeline_rewind_button
            .expect("rewind button rect");
        assert_eq!(btn_idx, 0);

        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                btn_rect.x + 1,
                btn_rect.y,
            ),
        );
        assert!(matches!(state.modal, Some(Modal::Rewind(_))));

        // 3) 渲染选择模式弹窗，验证 PgDn/PgUp/滚轮与点击选项进入二次确认。
        let select_text = render_text(&mut state, 100, 26);
        assert!(select_text.contains("(Rewind)"));
        assert!(select_text.contains("(conversation)"));
        assert!(select_text.contains("(files)"));
        assert!(select_text.contains("(both)"));

        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if m.selected_idx == 2
        ));
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if m.selected_idx == 0
        ));
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::ScrollDown, 50, 12),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if m.selected_idx == 1
        ));

        // 键盘 Enter 进入二次确认，渲染确认弹窗，Backspace 返回，数字键 3 直达 Both 确认。
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        let confirm_text = render_text(&mut state, 100, 26);
        assert!(confirm_text.contains("(files)"));
        assert!(confirm_text.contains("(Enter/y)"));

        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if m.step == RewindStep::SelectMode
        ));

        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::Rewind(m)) if m.step == RewindStep::Confirm && m.selected_mode() == Some(RewindMode::Both)
        ));

        // 渲染后点击确认按钮触发 Action::RewindAgent 且进入 pending，pending 下点击弹窗外不关闭。
        render(&mut state, 100, 26);
        let confirm_rect = state
            .layout
            .modal
            .as_ref()
            .and_then(|m| m.rewind_confirm)
            .expect("confirm button rect");
        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                confirm_rect.x + 1,
                confirm_rect.y,
            ),
        );
        assert!(matches!(
            actions.as_slice(),
            [crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })]
                if method == crate::rewind::AGENT_REWIND_METHOD
                    && params["agentId"] == "agent-1"
                    && params["messageId"] == "msg-user-1"
                    && params["mode"] == RewindMode::Both.as_str()
        ));
        let pending_text = render_text(&mut state, 100, 26);
        assert!(pending_text.contains("…"));

        // pending 期间点击弹窗外不会关闭弹窗。
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), 0, 0),
        );
        assert!(matches!(state.modal, Some(Modal::Rewind(_))));

        // Normal 键 z 可打开，Esc 可取消。
        state.modal = None;
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE),
        );
        assert!(matches!(state.modal, Some(Modal::Rewind(_))));
        input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );
        assert!(state.modal.is_none());
    }
    #[test]
    fn timeline_end_time_and_fork_opens_new_agent_modal_with_workspace_agent_selection() {
        use crate::client::protocol::{ModelInfo, SelectOption};
        use crate::fork::{AGENT_CREATE_METHOD, AGENT_FORK_CONTEXT_METHOD};
        use crate::state::{Action, ModalFocus, TimelineView};
        use chrono::TimeZone;
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        let key = |code: KeyCode| KeyEvent::new(code, KeyModifiers::NONE);
        let local_ts = |hour: u32, minute: u32, second: u32| {
            chrono::Local
                .with_ymd_and_hms(2026, 12, 21, hour, minute, second)
                .single()
                .expect("local time")
                .to_rfc3339()
        };
        let squash = |text: &str| text.chars().filter(|ch| !ch.is_whitespace()).collect::<String>();

        let mut state = sample_state();
        state.focus = Focus::Timeline;
        state.agents[0].status = "idle".to_owned();
        state.agents[1] = AgentSnapshot {
            id: "agent-guru".to_owned(),
            provider: "codex".to_owned(),
            cwd: "/tmp/ait".to_owned(),
            workspace_id: Some("wks_1".to_owned()),
            model: Some("gpt-guru".to_owned()),
            thinking: Some("low".to_owned()),
            mode: Some("Auto".to_owned()),
            mode_id: Some("auto".to_owned()),
            status: "idle".to_owned(),
            title: Some("guru".to_owned()),
            ..Default::default()
        };
        state.provider_models_cache.insert(
            "codex".to_owned(),
            vec![
                ModelInfo {
                    id: "gpt-5".to_owned(),
                    label: "GPT-5".to_owned(),
                    thinking_options: vec![SelectOption {
                        id: "high".to_owned(),
                        label: "High".to_owned(),
                    }],
                    default_thinking_option_id: None,
                },
                ModelInfo {
                    id: "gpt-guru".to_owned(),
                    label: "GPT Guru".to_owned(),
                    thinking_options: vec![SelectOption {
                        id: "low".to_owned(),
                        label: "Low".to_owned(),
                    }],
                    default_thinking_option_id: None,
                },
            ],
        );
        state.timelines.insert(
            "agent-1".to_owned(),
            Timeline {
                entries: vec![
                    TimelineEntry {
                        provider: "codex".to_owned(),
                        item: json!({"type":"user_message","text":"修复登录"}),
                        timestamp: local_ts(10, 0, 0),
                        turn_id: Some("turn-1".to_owned()),
                        seq_start: 1,
                        seq_end: 1,
                    },
                    TimelineEntry {
                        provider: "codex".to_owned(),
                        item: json!({"type":"assistant_message","text":"修复完成","messageId":"msg-a1"}),
                        timestamp: local_ts(10, 0, 7),
                        turn_id: Some("turn-1".to_owned()),
                        seq_start: 2,
                        seq_end: 2,
                    },
                ],
                ..Default::default()
            },
        );
        state.timeline_views.insert(
            "agent-1".to_owned(),
            TimelineView {
                selected_entry: Some(1),
                follow: false,
                ..Default::default()
            },
        );

        // Missing capability: the end time still renders, but the fork entry is hidden.
        let text = render_text(&mut state, 120, 36);
        assert!(text.contains("7s · 10:00"), "end time missing:\n{text}");
        assert!(!text.contains("[F "), "fork badge should be hidden:\n{text}");
        assert!(state.layout.timeline_fork_button.is_none());

        // With capability: selected assistant header shows end time + clickable fork badge.
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                AGENT_FORK_CONTEXT_METHOD.to_owned(),
                "provider.models.list.request".to_owned(),
            ],
        );
        let text = render_text(&mut state, 120, 36);
        assert!(text.contains("7s · 10:00"), "end time missing:\n{text}");
        let (btn_rect, btn_idx) = state
            .layout
            .timeline_fork_button
            .expect("fork badge rect");
        assert_eq!(btn_idx, 1);
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, btn_rect.x + 1, btn_rect.y),
        );
        assert_eq!(state.hover_target, Some(ClickKind::TimelineFork(1)));

        // Clicking the badge opens the reused New Agent modal in fork mode.
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                btn_rect.x + 1,
                btn_rect.y,
            ),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.fork.is_some()
        ));
        let modal_text = render_text(&mut state, 120, 36);
        let squashed = squash(&modal_text);
        assert!(squashed.contains(&squash("New Agent · Fork")), "{modal_text}");
        assert!(squashed.contains(&squash("分叉来源")), "{modal_text}");
        assert!(squashed.contains(&squash("目标 Agent")), "{modal_text}");
        assert!(squashed.contains(&squash("修复完成")), "{modal_text}");

        // Esc cancels before submitting; Normal F opens it again.
        input::handle_key(&mut state, key(KeyCode::Esc));
        assert!(state.modal.is_none());
        input::handle_key(&mut state, key(KeyCode::Char('F')));
        assert!(matches!(
            &state.modal,
            Some(Modal::NewAgent(modal)) if modal.fork.is_some()
        ));

        // Tab from Search -> target Ait Agent list; j selects workspace Agent guru.
        input::handle_key(&mut state, key(KeyCode::Tab));
        match &state.modal {
            Some(Modal::NewAgent(modal)) => {
                assert_eq!(modal.focus, ModalFocus::Provider);
                assert_eq!(modal.fork_agent_idx, 0);
            }
            other => panic!("expected new agent modal, got {other:?}"),
        }
        let actions = input::handle_key(&mut state, key(KeyCode::Char('j')));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "provider.models.list.request" && params["provider"] == "codex"
        ), "{actions:?}");
        match &state.modal {
            Some(Modal::NewAgent(modal)) => {
                assert_eq!(modal.fork_agent_idx, 1);
                assert_eq!(
                    modal.selected_fork_agent().map(|a| a.display_name()),
                    Some("guru".to_owned())
                );
                assert_eq!(modal.desired_model, "gpt-guru");
            }
            other => panic!("expected new agent modal, got {other:?}"),
        }

        // Ctrl+S submits: modal closes immediately and fork_context is requested
        // before agent.create; selected guru config drives the created Agent.
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == AGENT_FORK_CONTEXT_METHOD
                    && params["agentId"] == "agent-1"
                    && params["boundaryMessageId"] == "msg-a1"
        ), "{actions:?}");
        assert!(state.modal.is_none());
        assert!(matches!(
            &state.pending_fork,
            Some(pending) if pending.provider == "codex"
                && pending.model.as_deref() == Some("gpt-guru")
                && pending.mode_id.as_deref() == Some("auto")
        ));

        let attachment = json!({
            "type": "text",
            "mimeType": "text/plain",
            "contextKind": "chat_history",
            "title": "Chat history",
            "text": "<chat-history-summary>修复完成</chat-history-summary>"
        });
        let actions = state.on_rpc_result(
            AGENT_FORK_CONTEXT_METHOD,
            json!({
                "agentId": "agent-1",
                "attachment": attachment,
                "itemCount": 2,
                "boundaryMessageId": "msg-a1",
                "error": null
            }),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == AGENT_CREATE_METHOD
                    && params["config"]["provider"] == "codex"
                    && params["config"]["model"] == "gpt-guru"
                    && params["config"]["modeId"] == "auto"
                    && params["config"]["thinkingOptionId"] == "low"
                    && params["config"]["title"] == "Fork · fix-login-bug"
        ), "{actions:?}");

        // Create success selects the new Agent Tab and shows the pending context indicator.
        let actions = state.on_rpc_result(
            AGENT_CREATE_METHOD,
            json!({
                "agentId": "agent-fork",
                "agent": {
                    "id": "agent-fork",
                    "provider": "codex",
                    "cwd": "/tmp/ait",
                    "workspaceId": "wks_1",
                    "model": "gpt-guru",
                    "status": "idle",
                    "title": "Fork · fix-login-bug"
                },
                "error": null
            }),
        );
        assert!(state.modal.is_none());
        assert!(state.pending_fork.is_none());
        assert_eq!(state.selected_agent.as_deref(), Some("agent-fork"));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.timeline.get.request" && params["agentId"] == "agent-fork"
        )));
        let after = render_text(&mut state, 120, 36);
        assert!(
            squash(&after).contains(&squash("Fork 上下文: 2 条")),
            "fork context indicator missing:\n{after}"
        );
    }

    #[test]
    fn permission_bar_shows_real_shell_command_and_cwd_instead_of_generic_title() {
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
        let mut state = AppState::new("ws://local".to_owned());
        state.agents.push(AgentSnapshot {
            id: "a1".to_owned(),
            provider: "claude".to_owned(),
            status: "running".to_owned(),
            title: Some("Worker".to_owned()),
            pending_permissions: vec![
                PendingPermission::from_value(&json!({
                    "id": "p-bash",
                    "provider": "claude",
                    "name": "Bash",
                    "kind": "tool",
                    "title": "Run Bash command on host",
                    "description": "Review carefully before approving",
                    "detail": {
                        "type": "shell",
                        "command": "git push origin master --force-with-lease && rm -rf /tmp/staging-build-cache",
                        "cwd": "/repo/project"
                    }
                }))
                .unwrap(),
            ],
            ..Default::default()
        });
        state.selected_agent = Some("a1".to_owned());

        let text = frame_text_of(&mut state, 80, 24);
        assert!(
            text.contains("git push origin master --force-with-lease"),
            "permission bar must display actual shell command:\n{text}"
        );
        assert!(
            text.contains("/repo/project"),
            "permission bar must display cwd:\n{text}"
        );
        assert!(
            !text.contains("Run Bash command on host"),
            "generic title must not hide actual shell command:\n{text}"
        );
        // Wrapped 2-line summary still places [y] Allow hotspot accurately.
        let allow_rect = state.layout.permission_allow.expect("allow hotspot");
        let actions = input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: allow_rect.x + 1,
                row: allow_rect.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            crate::state::Action::Rpc(crate::state::RpcRequest { method, params, .. })
                if method == "agent.permission.resolve.request"
                    && params["requestId"] == "p-bash"
                    && params["response"]["behavior"] == "allow"
        )));
    }

    #[test]
    fn wide_short_help_still_scrolls_to_color_legend() {
        let flat = flatten_help(&collect_help_text(120, 10));
        assert!(
            flat.contains(&flatten_help("颜色图例")),
            "wide but short two-column help dropped color legend"
        );
        assert!(flat.contains(&flatten_help("选中 Tab：青底黑字")));
    }


fn modal_row_rect(modal: &crate::state::ModalLayout, y: u16) -> Rect {
    inner_row_rect(modal.rect, y)
}

    fn render_buffer(state: &mut AppState, width: u16, height: u16) -> ratatui::buffer::Buffer {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, state)).unwrap();
        terminal.backend().buffer().clone()
    }

    fn buffer_text(buffer: &ratatui::buffer::Buffer) -> String {
        let area = buffer.area();
        let mut out = String::new();
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn squash_text(text: &str) -> String {
        text.chars().filter(|ch| !ch.is_whitespace()).collect()
    }

    fn find_row_containing(buffer: &ratatui::buffer::Buffer, needle: &str) -> Option<u16> {
        let area = buffer.area();
        let needle = squash_text(needle);
        for y in area.y..area.y + area.height {
            let row: String = (area.x..area.x + area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            if squash_text(&row).contains(&needle) {
                return Some(y);
            }
        }
        None
    }

    #[test]
    fn focus_frames_use_thick_bright_border_and_inverted_titles() {
        let mut state = sample_state();
        state.mode = InputMode::Normal;
        state.focus = Focus::Sidebar;
        let buf = render_buffer(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar");
        let timeline = state.layout.timeline.expect("timeline");
        // Focused sidebar: thick bright-cyan bold frame + inverted title.
        assert_eq!(buf[(sidebar.x, sidebar.y)].symbol(), "┏");
        assert_eq!(buf[(sidebar.x, sidebar.y)].fg, Color::LightCyan);
        assert!(buf[(sidebar.x, sidebar.y)].modifier.contains(Modifier::BOLD));
        assert_eq!(buf[(sidebar.x + 1, sidebar.y)].bg, Color::Cyan);
        assert_eq!(buf[(sidebar.x + 1, sidebar.y)].fg, Color::Black);
        assert!(
            buf[(sidebar.x + 1, sidebar.y)]
                .modifier
                .contains(Modifier::BOLD)
        );
        // Unfocused timeline: plain dark-gray frame + muted gray title.
        assert_eq!(buf[(timeline.x, timeline.y)].symbol(), "┌");
        assert_eq!(buf[(timeline.x, timeline.y)].fg, Color::DarkGray);
        assert!(!buf[(timeline.x, timeline.y)].modifier.contains(Modifier::BOLD));
        assert_eq!(buf[(timeline.x + 1, timeline.y)].fg, Color::Gray);
        assert_ne!(buf[(timeline.x + 1, timeline.y)].bg, Color::Cyan);
        assert_eq!(buf[(timeline.x + 1, timeline.y)].bg, Color::Reset);

        // Focused timeline: thick bright-cyan + inverted title, sidebar muted.
        state.focus = Focus::Timeline;
        let buf = render_buffer(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar");
        let timeline = state.layout.timeline.expect("timeline");
        assert_eq!(buf[(timeline.x, timeline.y)].symbol(), "┏");
        assert_eq!(buf[(timeline.x, timeline.y)].fg, Color::LightCyan);
        assert!(buf[(timeline.x, timeline.y)].modifier.contains(Modifier::BOLD));
        assert_eq!(buf[(timeline.x + 1, timeline.y)].bg, Color::Cyan);
        assert_eq!(buf[(timeline.x + 1, timeline.y)].fg, Color::Black);
        assert_eq!(buf[(sidebar.x, sidebar.y)].symbol(), "┌");
        assert_eq!(buf[(sidebar.x, sidebar.y)].fg, Color::DarkGray);
        assert_eq!(buf[(sidebar.x + 1, sidebar.y)].fg, Color::Gray);

        // Insert mode: only the Composer is visually active (green thick frame);
        // Sidebar and Timeline both fall back to the unfocused plain frame.
        state.mode = InputMode::Insert;
        state.focus = Focus::Timeline;
        let buf = render_buffer(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar");
        let timeline = state.layout.timeline.expect("timeline");
        let composer = state.layout.composer.expect("composer");
        assert_eq!(buf[(sidebar.x, sidebar.y)].symbol(), "┌");
        assert_eq!(buf[(sidebar.x, sidebar.y)].fg, Color::DarkGray);
        assert_eq!(buf[(timeline.x, timeline.y)].symbol(), "┌");
        assert_eq!(buf[(timeline.x, timeline.y)].fg, Color::DarkGray);
        assert_eq!(buf[(composer.x, composer.y)].symbol(), "┏");
        assert_eq!(buf[(composer.x, composer.y)].fg, Color::LightGreen);
        assert!(buf[(composer.x, composer.y)].modifier.contains(Modifier::BOLD));
        assert_eq!(buf[(composer.x + 1, composer.y)].bg, Color::Green);
        assert_eq!(buf[(composer.x + 1, composer.y)].fg, Color::Black);
    }

    #[test]
    fn bot_chat_and_file_and_git_diff_subpanes_use_focus_frame_helpers() {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotView};
        use crate::state::{BotModal, BotPane, FileLoadState, FileTabState, GitDiffFocus, GitDiffModal};

        // Bot Chat focused vs unfocused.
        let mut state = sample_state();
        state.selected_workspace = Some("wks_1".to_owned());
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: LOCAL_HOST_ID.to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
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
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();
        state.focus = Focus::Timeline;
        let buf = render_buffer(&mut state, 120, 36);
        let timeline = state.layout.timeline.expect("bot chat");
        assert_eq!(buf[(timeline.x, timeline.y)].symbol(), "┏");
        assert_eq!(buf[(timeline.x, timeline.y)].fg, Color::LightCyan);
        assert_eq!(buf[(timeline.x + 1, timeline.y)].bg, Color::Cyan);
        assert_eq!(buf[(timeline.x + 1, timeline.y)].fg, Color::Black);
        state.focus = Focus::Sidebar;
        let buf = render_buffer(&mut state, 120, 36);
        assert_eq!(buf[(timeline.x, timeline.y)].symbol(), "┌");
        assert_eq!(buf[(timeline.x, timeline.y)].fg, Color::DarkGray);
        assert_eq!(buf[(timeline.x + 1, timeline.y)].fg, Color::Gray);

        // Insert mode in Bot Chat: Composer is the single visual focus.
        state.mode = InputMode::Insert;
        state.focus = Focus::Timeline;
        let buf = render_buffer(&mut state, 120, 36);
        let sidebar = state.layout.sidebar.expect("sidebar");
        let composer = state.layout.composer.expect("composer");
        assert_eq!(buf[(timeline.x, timeline.y)].symbol(), "┌");
        assert_eq!(buf[(timeline.x, timeline.y)].fg, Color::DarkGray);
        assert_eq!(buf[(sidebar.x, sidebar.y)].symbol(), "┌");
        assert_eq!(buf[(sidebar.x, sidebar.y)].fg, Color::DarkGray);
        assert_eq!(buf[(composer.x, composer.y)].symbol(), "┏");
        assert_eq!(buf[(composer.x, composer.y)].fg, Color::LightGreen);
        state.mode = InputMode::Normal;

        // File Tab focused vs unfocused.
        let mut state = sample_state();
        let mut tab = FileTabState::new(
            "wks_1".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/tmp/ait".to_owned(),
            "src/auth.rs".to_owned(),
            false,
        );
        tab.load_state = FileLoadState::Error("not loaded".to_owned());
        let tab_id = tab.id.clone();
        state.file_tabs.insert(tab_id.clone(), tab);
        state.select_agent(tab_id);
        state.focus = Focus::Timeline;
        let buf = render_buffer(&mut state, 120, 36);
        let timeline = state.layout.timeline.expect("file tab");
        assert_eq!(buf[(timeline.x, timeline.y)].symbol(), "┏");
        assert_eq!(buf[(timeline.x, timeline.y)].fg, Color::LightCyan);
        assert_eq!(buf[(timeline.x + 1, timeline.y)].bg, Color::Cyan);
        assert_eq!(buf[(timeline.x + 1, timeline.y)].fg, Color::Black);
        state.focus = Focus::Sidebar;
        let buf = render_buffer(&mut state, 120, 36);
        assert_eq!(buf[(timeline.x, timeline.y)].symbol(), "┌");
        assert_eq!(buf[(timeline.x, timeline.y)].fg, Color::DarkGray);
        assert_eq!(buf[(timeline.x + 1, timeline.y)].fg, Color::Gray);

        // Git Diff: outer frame stays Plain Cyan; focused inner pane is Thick.
        let mut state = sample_state();
        let mut modal = GitDiffModal::new(
            "wks_1".to_owned(),
            "ait".to_owned(),
            LOCAL_HOST_ID.to_owned(),
            "/tmp/ait".to_owned(),
            true,
            true,
            Vec::new(),
        );
        modal.status_loading = false;
        modal.diff_loading = false;
        modal.focus = GitDiffFocus::Files;
        state.modal = Some(Modal::GitDiff(Box::new(modal)));
        render_buffer(&mut state, 120, 36);
        let modal_layout = state.layout.modal.clone().expect("git diff layout");
        let outer = modal_layout.rect;
        let files = modal_layout.git_diff_files_area.expect("files pane");
        let content = modal_layout.git_diff_content_area.expect("diff pane");
        let buf = render_buffer(&mut state, 120, 36);
        assert_eq!(buf[(outer.x, outer.y)].symbol(), "┌");
        assert_eq!(buf[(outer.x, outer.y)].fg, Color::Cyan);
        assert_eq!(buf[(files.x, files.y)].symbol(), "┏");
        assert_eq!(buf[(files.x, files.y)].fg, Color::LightCyan);
        assert_eq!(buf[(files.x + 1, files.y)].bg, Color::Cyan);
        assert_eq!(buf[(content.x, content.y)].symbol(), "┌");
        assert_eq!(buf[(content.x, content.y)].fg, Color::DarkGray);
        assert_eq!(buf[(content.x + 1, content.y)].fg, Color::Gray);

        if let Some(Modal::GitDiff(modal)) = state.modal.as_mut() {
            modal.focus = GitDiffFocus::Diff;
        }
        let buf = render_buffer(&mut state, 120, 36);
        let modal_layout = state.layout.modal.clone().expect("git diff layout");
        let files = modal_layout.git_diff_files_area.expect("files pane");
        let content = modal_layout.git_diff_content_area.expect("diff pane");
        assert_eq!(buf[(content.x, content.y)].symbol(), "┏");
        assert_eq!(buf[(content.x, content.y)].fg, Color::LightCyan);
        assert_eq!(buf[(content.x + 1, content.y)].bg, Color::Cyan);
        assert_eq!(buf[(files.x, files.y)].symbol(), "┌");
        assert_eq!(buf[(files.x, files.y)].fg, Color::DarkGray);
        assert_eq!(buf[(files.x + 1, files.y)].fg, Color::Gray);
    }

    fn bot_chat_feature_state() -> AppState {
        use crate::bot::{
            BotConversation, BotExecution, BotNotification, BotStateKind, BotTurn,
            BotTurnMessage, BotView,
        };
        use crate::state::{BotModal, BotPane};

        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.workspaces.push(Workspace {
            id: "wks_1".to_owned(),
            name: "ait".to_owned(),
            workspace_directory: "/tmp/ait".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("wks_1".to_owned());
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            crate::bot::BOT_CORE_CAPABILITIES
                .iter()
                .map(|method| (*method).to_owned())
                .collect(),
        );
        let timestamp = "2026-12-22T10:05:00Z";
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: LOCAL_HOST_ID.to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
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
                    generation: 0,
                    next_sequence: 4,
                    ..Default::default()
                }),
                turns: vec![
                    BotTurn {
                        id: "turn-0".to_owned(),
                        conversation_id: "conv-1".to_owned(),
                        sequence: 0,
                        generation: 0,
                        text: "hello".to_owned(),
                        messages: vec![BotTurnMessage {
                            id: "m0".to_owned(),
                            text: "hi back".to_owned(),
                            status: "completed".to_owned(),
                        }],
                        status: "completed".to_owned(),
                        created_at: timestamp.to_owned(),
                        ..Default::default()
                    },
                    BotTurn {
                        id: "turn-1".to_owned(),
                        conversation_id: "conv-1".to_owned(),
                        sequence: 1,
                        generation: 0,
                        status: "completed".to_owned(),
                        wake: vec![BotNotification {
                            id: "n1".to_owned(),
                            kind: "workspace".to_owned(),
                            title: "workspace changed".to_owned(),
                            summary: Some("file saved".to_owned()),
                        }],
                        silent: true,
                        ..Default::default()
                    },
                    BotTurn {
                        id: "turn-2".to_owned(),
                        conversation_id: "conv-1".to_owned(),
                        sequence: 2,
                        generation: 0,
                        status: "completed".to_owned(),
                        wake: vec![BotNotification {
                            id: "n2".to_owned(),
                            kind: "workspace".to_owned(),
                            title: "second event".to_owned(),
                            summary: None,
                        }],
                        silent: true,
                        ..Default::default()
                    },
                    BotTurn {
                        id: "turn-3".to_owned(),
                        conversation_id: "conv-1".to_owned(),
                        sequence: 3,
                        generation: 0,
                        text: "next".to_owned(),
                        messages: vec![BotTurnMessage {
                            id: "m3".to_owned(),
                            text: "done".to_owned(),
                            status: "completed".to_owned(),
                        }],
                        status: "completed".to_owned(),
                        created_at: "not-a-timestamp".to_owned(),
                        ..Default::default()
                    },
                ],
                history_loaded: true,
                ..Default::default()
            },
        );
        state.select_bot_tab();
        state.focus = Focus::Timeline;
        state
    }

    #[test]
    fn bot_chat_v_mode_folds_wake_turns_selects_entries_and_shows_reply_time() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = bot_chat_feature_state();
        let buf = render_buffer(&mut state, 120, 40);
        let text = buffer_text(&buf);
        assert!(
            text.contains("Bot: ait") && squash_text(&text).contains("全部"),
            "{text}"
        );
        let expected_time =
            crate::state::timeline::format_local_hhmm("2026-12-22T10:05:00Z").unwrap();
        let bot_row = find_row_containing(&buf, "Bot ──").expect("bot header row");
        let row: String = (0..120)
            .map(|x| buf[(x, bot_row)].symbol())
            .collect();
        assert!(row.contains(&expected_time), "missing Bot reply time: {row}");
        // Invalid timestamp hides the time instead of rendering garbage.
        assert!(!text.contains("NaN"));

        // Narrow widths degrade gracefully without panicking.
        let narrow = render_buffer(&mut state, 40, 20);
        let _ = buffer_text(&narrow);

        // `v` switches to Conversation mode and folds the two silent wake turns.
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE));
        assert_eq!(state.timeline_mode, crate::state::timeline::TimelineMode::Conversation);
        let buf = render_buffer(&mut state, 120, 40);
        let text = buffer_text(&buf);
        let flat = squash_text(&text);
        assert!(flat.contains("对话"), "{text}");
        assert!(flat.contains("2条工作区事件唤醒"), "{text}");
        assert!(!text.contains("workspace changed"), "{text}");

        // `[` selects the collapsed segment and renders the ▌ marker.
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE));
        assert_eq!(state.active_bot().unwrap().selected_entry, Some(1));
        let buf = render_buffer(&mut state, 120, 40);
        let row_y = find_row_containing(&buf, "工作区事件唤醒").expect("collapsed row");
        let row: String = (0..120).map(|x| buf[(x, row_y)].symbol()).collect();
        assert!(row.contains("▌▸"), "missing selection marker: {row}");

        // Enter expands: the collapsed header row stays visible with ▾/收起 and
        // the child turns render right below it.
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let buf = render_buffer(&mut state, 120, 40);
        let expanded = buffer_text(&buf);
        let expanded_flat = squash_text(&expanded);
        assert!(expanded.contains("workspace changed"), "{expanded}");
        assert!(expanded_flat.contains("2条工作区事件唤醒"), "{expanded}");
        assert!(expanded_flat.contains("▾"), "{expanded}");
        assert!(expanded_flat.contains("收起"), "{expanded}");
        let header_y = find_row_containing(&buf, "收起").expect("expanded header row");
        let header_row: String = (0..120)
            .map(|x| buf[(x, header_y)].symbol())
            .collect();
        assert!(header_row.contains("▌▾"), "selected expanded header: {header_row}");
        // Enter again collapses the selected expanded segment.
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let buf = render_buffer(&mut state, 120, 40);
        let collapsed = buffer_text(&buf);
        assert!(!collapsed.contains("workspace changed"), "{collapsed}");
        let collapsed_flat = squash_text(&collapsed);
        assert!(collapsed_flat.contains("▸") && collapsed_flat.contains("展开"), "{collapsed}");
        // Space also toggles the selected collapsible segment and keeps the header.
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        let buf = render_buffer(&mut state, 120, 40);
        assert!(buffer_text(&buf).contains("workspace changed"));
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        let buf = render_buffer(&mut state, 120, 40);
        assert!(!buffer_text(&buf).contains("workspace changed"));

        // Clicking the collapsed header expands it; clicking the expanded
        // header (still a Collapsed hit target) collapses it.
        let buf = render_buffer(&mut state, 120, 40);
        let row_y = find_row_containing(&buf, "工作区事件唤醒").expect("collapsed row");
        let timeline = state.layout.timeline.expect("timeline");
        let click_header = |state: &mut AppState, row_y: u16| {
            input::handle_mouse(
                state,
                MouseEvent {
                    kind: MouseEventKind::Down(MouseButton::Left),
                    column: timeline.x + 2,
                    row: row_y,
                    modifiers: KeyModifiers::NONE,
                },
            );
        };
        click_header(&mut state, row_y);
        let buf = render_buffer(&mut state, 120, 40);
        assert!(buffer_text(&buf).contains("workspace changed"));
        let expanded_header_y = find_row_containing(&buf, "收起").expect("expanded header");
        click_header(&mut state, expanded_header_y);
        let buf = render_buffer(&mut state, 120, 40);
        assert!(!buffer_text(&buf).contains("workspace changed"));

        // Expand with a click, then collapse with Enter on the selected header.
        let collapsed_header_y =
            find_row_containing(&buf, "工作区事件唤醒").expect("collapsed header");
        click_header(&mut state, collapsed_header_y);
        let buf = render_buffer(&mut state, 120, 40);
        assert!(buffer_text(&buf).contains("workspace changed"));
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let buf = render_buffer(&mut state, 120, 40);
        assert!(!buffer_text(&buf).contains("workspace changed"));

        // `]` moves from the expanded header to its first child, and Enter on
        // the selected child collapses the whole segment.
        let collapsed_header_y =
            find_row_containing(&buf, "工作区事件唤醒").expect("collapsed header");
        click_header(&mut state, collapsed_header_y);
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE));
        {
            let modal = state.active_bot().unwrap();
            assert_eq!(modal.selected_entry, Some(1));
            assert_eq!(modal.selected_collapsed, None);
        }
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let buf = render_buffer(&mut state, 120, 40);
        assert!(!buffer_text(&buf).contains("workspace changed"));
        {
            let modal = state.active_bot().unwrap();
            assert_eq!(modal.selected_entry, Some(1));
            assert_eq!(modal.selected_collapsed, Some(1));
        }

        // Click a normal turn row to select it.
        let timeline = state.layout.timeline.expect("timeline");
        let you_row = find_row_containing(&buf, "You ──").expect("user header");
        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: timeline.x + 2,
                row: you_row,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert_eq!(state.active_bot().unwrap().selected_entry, Some(0));
        assert_eq!(state.focus, Focus::Timeline);
        let buf = render_buffer(&mut state, 120, 40);
        let you_row = find_row_containing(&buf, "You ──").expect("user header");
        let row: String = (0..120).map(|x| buf[(x, you_row)].symbol()).collect();
        assert!(row.contains("▌ You"), "missing selected marker: {row}");
    }

    #[test]
    fn bot_chat_projects_session_usage_prompt_suggestion_and_permissions() {
        use crate::bot::{BotConversation, BotExecution, BotStateKind, BotTurn, BotView};
        use crate::client::protocol::AgentUsage;
        use crate::state::{BotModal, BotPane};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.workspaces.push(Workspace {
            id: "wks_1".to_owned(),
            name: "ait".to_owned(),
            workspace_directory: "/tmp/ait".to_owned(),
            ..Default::default()
        });
        state.selected_workspace = Some("wks_1".to_owned());
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            crate::bot::BOT_CORE_CAPABILITIES
                .iter()
                .map(|method| (*method).to_owned())
                .collect(),
        );
        let permission = PendingPermission {
            id: "perm-bot".to_owned(),
            provider: "codex".to_owned(),
            name: "bash".to_owned(),
            kind: "tool".to_owned(),
            title: Some("Run command".to_owned()),
            description: None,
            detail: Some(json!({"type": "shell", "command": "cargo test"})),
            owner_agent_id: None,
            requesting_agent_id: None,
            question_form: None,
            raw: json!({}),
        };
        state.bot_tabs.insert(
            "wks_1".to_owned(),
            BotModal {
                host_id: LOCAL_HOST_ID.to_owned(),
                workspace_id: "wks_1".to_owned(),
                workspace_title: "ait".to_owned(),
                supported: true,
                loaded: true,
                view: BotPane::Chat,
                follow: true,
                bot: Some(BotView {
                    workspace_id: "wks_1".to_owned(),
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
                    generation: 0,
                    next_sequence: 1,
                    session_agent_id: Some("session-1".to_owned()),
                    ..Default::default()
                }),
                turns: vec![BotTurn {
                    id: "turn-1".to_owned(),
                    conversation_id: "conv-1".to_owned(),
                    sequence: 1,
                    generation: 0,
                    text: "hello".to_owned(),
                    status: "completed".to_owned(),
                    ..Default::default()
                }],
                history_loaded: true,
                session_usage: Some(AgentUsage {
                    total_cost_usd: Some(0.12),
                    context_window_max_tokens: Some(1_000),
                    context_window_used_tokens: Some(420),
                    ..Default::default()
                }),
                session_prompt_suggestion: Some("Run cargo test".to_owned()),
                session_pending_permissions: vec![permission],
                ..Default::default()
            },
        );
        state.select_bot_tab();
        state.focus = Focus::Timeline;
        state.sync_synthetic_agents();

        let snapshot = state.current_agent().expect("bot snapshot").clone();
        assert_eq!(snapshot.last_usage.as_ref().unwrap().total_cost_usd, Some(0.12));
        assert_eq!(snapshot.prompt_suggestion.as_deref(), Some("Run cargo test"));
        assert_eq!(snapshot.pending_permissions.len(), 1);
        assert_eq!(
            snapshot.pending_permissions[0].owner_agent_id.as_deref(),
            Some("session-1")
        );
        assert_eq!(state.total_pending_permissions(), 1);
        assert_eq!(
            state.pending_agent_ids(),
            vec![crate::state::bot_tab_id("wks_1")]
        );

        let buf = render_buffer(&mut state, 120, 36);
        let text = buffer_text(&buf);
        assert!(state.layout.composer_context_usage.is_some());
        assert!(text.contains("42%"), "{text}");
        assert!(text.contains("$0.12"), "{text}");
        assert!(text.contains("Run cargo test"), "{text}");
        assert!(text.contains("[Tab]"), "{text}");
        assert!(text.contains("PERMISSION"), "{text}");

        // `C` opens ContextUsage for the Bot snapshot.
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('C'), KeyModifiers::NONE));
        assert!(matches!(state.modal, Some(Modal::ContextUsage(_))));
        state.modal = None;

        // Prompt suggestion is shown in Insert and accepted with Tab.
        state.mode = InputMode::Insert;
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(state.composer.text(), "Run cargo test");
        state.mode = InputMode::Normal;

        // `y` resolves the Bot permission against the hidden session agent id.
        let actions = input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(actions.iter().any(|action| matches!(
            action,
            crate::state::Action::Rpc(RpcRequest { method, params, .. })
                if method == "agent.permission.resolve.request"
                    && params["agentId"] == "session-1"
                    && params["response"]["behavior"] == "allow"
        )), "{actions:?}");

        // `P` opens PermissionDetail with target_agent_id = session-1.
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Char('P'), KeyModifiers::NONE));
        match &state.modal {
            Some(Modal::PermissionDetail(modal)) => {
                assert_eq!(modal.target_agent_id, "session-1");
                assert_eq!(modal.host_id, LOCAL_HOST_ID);
            }
            other => panic!("expected permission detail modal, got {other:?}"),
        }
    }

    #[test]
    fn bot_composer_shows_thinking_default_and_click_opens_picker() {
        use crate::client::protocol::{ModelInfo, SelectOption};
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = bot_chat_feature_state();
        if let Some(bot) = state.active_bot_mut().and_then(|modal| modal.bot.as_mut()) {
            bot.execution.thinking = None;
        }
        let key = state.bot_catalog_cache_key(LOCAL_HOST_ID);
        state.bot_catalog_cache.models.insert(
            key,
            std::collections::HashMap::from([(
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
        state.sync_synthetic_agents();
        let buf = render_buffer(&mut state, 120, 36);
        let thinking = state.layout.composer_thinking.expect("thinking control");
        let row: String = (0..120)
            .map(|x| buf[(x, thinking.y)].symbol())
            .collect();
        assert!(row.contains("Thinking: default"), "{row}");
        input::handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: thinking.x + 1,
                row: thinking.y,
                modifiers: KeyModifiers::NONE,
            },
        );
        match &state.modal {
            Some(Modal::Picker(picker)) => {
                assert_eq!(picker.kind, crate::state::PickerKind::Thinking);
                assert_eq!(picker.agent_id, crate::state::bot_tab_id("wks_1"));
                let ids: Vec<&str> = picker.options.iter().map(|o| o.id.as_str()).collect();
                assert_eq!(ids, ["__default__", "low", "high"]);
            }
            other => panic!("expected Bot thinking picker, got {other:?}"),
        }
    }

    #[test]
    fn header_shows_live_and_working_agent_process_counts_across_hosts() {
        let mut state = sample_state();
        state.agents[2].host_id = "node-remote".to_owned();
        state.agents.push(AgentSnapshot {
            id: "agent-4".to_owned(),
            status: "closed".to_owned(),
            host_id: "node-remote".to_owned(),
            ..Default::default()
        });
        state.agents.push(AgentSnapshot {
            id: "agent-5".to_owned(),
            status: "error".to_owned(),
            host_id: "node-remote".to_owned(),
            ..Default::default()
        });

        let wide = render_text(&mut state, 120, 36);
        let top = wide.lines().next().expect("top line");
        assert!(top.contains("Agents: 5 / 3 / 1"), "{top}");
        assert!(top.contains("Workspaces:2"), "{top}");

        let narrow = render_text(&mut state, 80, 36);
        let top = narrow.lines().next().expect("top line");
        assert!(top.contains("Agents: 5 / 3 / 1"), "{top}");

        let tiny = render_text(&mut state, 42, 36);
        let top = tiny.lines().next().expect("top line");
        assert!(top.contains("Agents: 5 / 3 / 1"), "{top}");
    }

    #[test]
    fn header_counts_have_distinct_colors_and_hover_annotations() {
        use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

        fn moved(column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn compact(text: String) -> String {
            text.chars().filter(|ch| !ch.is_whitespace()).collect()
        }

        let mut state = sample_state();
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut state)).unwrap();
        let buffer = terminal.backend().buffer();
        let agents_rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::HeaderAgentsCount)
            .expect("agents count rect");
        let process_rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::HeaderProcessCount)
            .expect("process count rect");
        let working_rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::HeaderWorkingCount)
            .expect("working count rect");
        assert_eq!(buffer[(agents_rect.x, agents_rect.y)].fg, Color::Cyan);
        assert_eq!(buffer[(process_rect.x, process_rect.y)].fg, Color::Green);
        assert_eq!(buffer[(working_rect.x, working_rect.y)].fg, Color::Yellow);

        input::handle_mouse(&mut state, moved(process_rect.x, process_rect.y));
        assert_eq!(state.hover_target, Some(ClickKind::HeaderProcessCount));
        let text = compact(render_text(&mut state, 120, 36));
        assert!(text.contains("真实Agent进程数"), "{text}");
        assert!(!text.contains("正在工作的Agent进程数"), "{text}");

        render(&mut state, 120, 36);
        let working_rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::HeaderWorkingCount)
            .expect("working count rect");
        input::handle_mouse(&mut state, moved(working_rect.x, working_rect.y));
        assert_eq!(state.hover_target, Some(ClickKind::HeaderWorkingCount));
        let text = compact(render_text(&mut state, 120, 36));
        assert!(text.contains("正在工作的Agent进程数"), "{text}");
        assert!(!text.contains("真实Agent进程数"), "{text}");

        render(&mut state, 120, 36);
        let agents_rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::HeaderAgentsCount)
            .expect("agents count rect");
        input::handle_mouse(&mut state, moved(agents_rect.x, agents_rect.y));
        assert_eq!(state.hover_target, Some(ClickKind::HeaderAgentsCount));
        let text = compact(render_text(&mut state, 120, 36));
        assert!(text.contains("已加载的活跃Agent总数"), "{text}");

        input::handle_mouse(&mut state, moved(0, 35));
        let text = compact(render_text(&mut state, 120, 36));
        assert!(!text.contains("已加载的活跃Agent总数"), "{text}");
    }

    #[test]
    fn header_process_counts_show_dash_when_disconnected_or_loading() {
        let mut state = sample_state();
        state.connection = ConnectionStatus::Disconnected {
            reason: "closed".to_owned(),
        };
        let disconnected = render_text(&mut state, 120, 36);
        let top = disconnected.lines().next().expect("top line");
        assert!(top.contains("Agents: 3 / - / -"), "{top}");

        let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
        state.connection = ConnectionStatus::Connecting;
        let connecting = render_text(&mut state, 120, 36);
        let top = connecting.lines().next().expect("top line");
        assert!(top.contains("Agents: 0 / - / -"), "{top}");

        state.connection = ConnectionStatus::Connected {
            version: "0.3.21".to_owned(),
        };
        let loading = render_text(&mut state, 120, 36);
        let top = loading.lines().next().expect("top line");
        assert!(top.contains("Agents: 0 / - / -"), "{top}");

        state.host_registry.mark_agents_loaded(LOCAL_HOST_ID);
        let loaded = render_text(&mut state, 120, 36);
        let top = loaded.lines().next().expect("top line");
        assert!(top.contains("Agents: 0 / 0 / 0"), "{top}");
    }

    #[test]
    fn status_message_queued_is_clickable_with_q_hint_and_opens_readonly_modal() {
        use crate::state::QueuedMessagesTarget;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.selected_workspace = Some("wks_1".to_owned());
        state.status_message = "Message queued".to_owned();
        state.on_event(
            "agent_stream",
            &json!({
                "agentId": "agent-1",
                "event": {
                    "type": "queue_updated",
                    "provider": "codex",
                    "queue": {
                        "nextTurn": [
                            {"messageId": "m1", "text": "first queued message",
                             "imageCount": 1, "attachmentCount": 2,
                             "createdAt": "2026-12-23T10:00:00+08:00"},
                            {"messageId": "m2", "text": "second queued message", "createdAt": null}
                        ],
                        "nextStep": [{"messageId": "s1", "text": "steer queued message"}]
                    }
                }
            }),
        );

        let rendered = render_text(&mut state, 120, 36);
        assert!(rendered.contains("Message queued [Q]"), "{rendered}");
        let rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::QueuedStatus)
            .expect("queued status click target");
        let mouse = |kind: MouseEventKind, x: u16, y: u16| MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        };

        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, rect.x + 1, rect.y),
        );
        assert_eq!(state.hover_target, Some(ClickKind::QueuedStatus));
        render(&mut state, 120, 36);
        let hovered = render_text(&mut state, 120, 36);
        assert!(hovered.contains("[Q]"), "{hovered}");

        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), rect.x + 1, rect.y),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(modal))
                if modal.target == QueuedMessagesTarget::Agent("agent-1".to_owned())
        ));
        let modal_text = render_text(&mut state, 120, 36);
        let modal_flat = squash_text(&modal_text);
        let expected_time =
            crate::state::timeline::format_local_hhmm("2026-12-23T10:00:00+08:00").unwrap();
        for needle in [
            "排队消息",
            "Agent: fix-login-bug",
            "ID: agent-1",
            "Host: local",
            "排队消息: 3 条",
            "first queued message",
            "second queued message",
            "steer queued message",
            "下一轮",
            "当前回合下一步",
            "图片 1",
            "附件 2",
            "时间未知",
            expected_time.as_str(),
            "Esc / Enter 关闭",
        ] {
            assert!(
                modal_flat.contains(&squash_text(needle)),
                "missing {needle}:\n{modal_text}"
            );
        }

        // Esc closes back to the normal UI.
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );
        assert!(state.modal.is_none());

        // Normal Q opens the same modal; Enter closes it.
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('Q'), KeyModifiers::SHIFT),
        );
        assert!(matches!(state.modal, Some(Modal::QueuedMessages(_))));
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert!(state.modal.is_none());

        // Insert Q remains a literal character instead of opening the modal.
        state.mode = InputMode::Insert;
        state.composer.set_text("");
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('Q'), KeyModifiers::SHIFT),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.composer.text(), "Q");

        // Opening from Insert via click preserves Insert mode after closing.
        state.mode = InputMode::Insert;
        state.composer.set_text("");
        render(&mut state, 120, 36);
        let rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::QueuedStatus)
            .expect("queued status click target");
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), rect.x + 1, rect.y),
        );
        assert!(matches!(state.modal, Some(Modal::QueuedMessages(_))));
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );
        assert!(state.modal.is_none());
        assert_eq!(state.mode, InputMode::Insert);
    }

    #[test]
    fn queued_messages_modal_empty_click_outside_scroll_and_narrow_layout() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = sample_state();
        state.selected_agent = Some("agent-1".to_owned());
        state.selected_workspace = Some("wks_1".to_owned());
        state.status_message = "消息已发送".to_owned();
        render(&mut state, 120, 36);
        assert!(
            state
                .layout
                .hit_map
                .target_rect(&ClickKind::QueuedStatus)
                .is_none(),
            "non-queued status must not be clickable"
        );
        assert!(!render_text(&mut state, 120, 36).contains("Message queued [Q]"));

        // Message queued with no queue data still opens a useful empty state.
        state.status_message = "Message queued".to_owned();
        render(&mut state, 120, 36);
        let rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::QueuedStatus)
            .expect("queued status click target");
        let mouse = |kind: MouseEventKind, x: u16, y: u16| MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        };
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), rect.x, rect.y),
        );
        let empty = render_text(&mut state, 120, 36);
        let empty_flat = squash_text(&empty);
        assert!(empty_flat.contains(&squash_text("排队消息: 0 条")), "{empty}");
        assert!(empty_flat.contains(&squash_text("当前没有排队消息")), "{empty}");
        assert!(empty_flat.contains(&squash_text("已发送或已开始执行")), "{empty}");

        // Click outside closes; click inside keeps the modal open.
        let modal_rect = state.layout.modal.as_ref().expect("modal layout").rect;
        let _ = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                modal_rect.x + 2,
                modal_rect.y + 2,
            ),
        );
        assert!(matches!(state.modal, Some(Modal::QueuedMessages(_))));
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), 0, 0),
        );
        assert!(state.modal.is_none());

        // Many long queued messages scroll with j/k, PgUp/PgDn, g/G and wheel.
        let items: Vec<_> = (0..14)
            .map(|idx| {
                json!({
                    "messageId": format!("m{idx}"),
                    "text": format!("第 {idx} 条排队消息内容很长，用来验证折行与滚动不会截断或溢出"),
                    "createdAt": "2026-12-23T10:00:00+08:00"
                })
            })
            .collect();
        state.on_event(
            "agent_stream",
            &json!({
                "agentId": "agent-1",
                "event": {
                    "type": "queue_updated",
                    "provider": "codex",
                    "queue": {"nextTurn": items, "nextStep": []}
                }
            }),
        );
        state.status_message = "Message queued".to_owned();
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('Q'), KeyModifiers::SHIFT),
        );
        assert!(matches!(state.modal, Some(Modal::QueuedMessages(_))));
        render(&mut state, 100, 18);
        let max_scroll = match &state.modal {
            Some(Modal::QueuedMessages(modal)) => {
                assert!(modal.max_scroll > 0, "long queue should need scrolling");
                assert!(modal.viewport_rows > 0);
                modal.max_scroll
            }
            _ => unreachable!(),
        };
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
        );
        assert_eq!(
            match &state.modal {
                Some(Modal::QueuedMessages(modal)) => modal.scroll,
                _ => 0,
            },
            1
        );
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        );
        let after_page = match &state.modal {
            Some(Modal::QueuedMessages(modal)) => modal.scroll,
            _ => 0,
        };
        assert!(after_page > 1 && after_page <= max_scroll);
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT),
        );
        assert_eq!(
            match &state.modal {
                Some(Modal::QueuedMessages(modal)) => modal.scroll,
                _ => 0,
            },
            max_scroll
        );
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE),
        );
        assert_eq!(
            match &state.modal {
                Some(Modal::QueuedMessages(modal)) => modal.scroll,
                _ => 0,
            },
            0
        );
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::ScrollDown, 50, 10),
        );
        assert_eq!(
            match &state.modal {
                Some(Modal::QueuedMessages(modal)) => modal.scroll,
                _ => 0,
            },
            3
        );
        let _ = input::handle_mouse(&mut state, mouse(MouseEventKind::ScrollUp, 50, 10));
        assert_eq!(
            match &state.modal {
                Some(Modal::QueuedMessages(modal)) => modal.scroll,
                _ => 0,
            },
            0
        );
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE),
        );
        assert_eq!(
            match &state.modal {
                Some(Modal::QueuedMessages(modal)) => modal.scroll,
                _ => 0,
            },
            0
        );

        // Narrow terminal renders wrapped content and truncates safely.
        let narrow = render_text(&mut state, 42, 16);
        assert!(squash_text(&narrow).contains(&squash_text("排队消息")), "{narrow}");
        assert!(!narrow.contains("NaN"), "{narrow}");

        // Updates while open are reflected live: queue drained -> empty state.
        state.on_event(
            "agent_stream",
            &json!({
                "agentId": "agent-1",
                "event": {"type": "queue_updated", "provider": "codex",
                          "queue": {"nextTurn": [], "nextStep": []}}
            }),
        );
        let drained = render_text(&mut state, 100, 24);
        assert!(
            squash_text(&drained).contains(&squash_text("当前没有排队消息")),
            "{drained}"
        );
        // A shrunken viewport clamps the stored scroll offset back to 0.
        assert_eq!(
            match &state.modal {
                Some(Modal::QueuedMessages(modal)) => modal.scroll,
                _ => 0,
            },
            0
        );
    }

    #[test]
    fn bot_chat_queued_status_opens_bot_queue_modal_and_narrow_status_stays_clickable() {
        use crate::bot::BotTurn;
        use crate::state::QueuedMessagesTarget;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let mut state = bot_chat_feature_state();
        state.active_bot_mut().unwrap().turns.push(BotTurn {
            id: "turn-queued".to_owned(),
            conversation_id: "conv-1".to_owned(),
            sequence: 9,
            generation: 0,
            status: "queued".to_owned(),
            message_id: "bot-m1".to_owned(),
            text: "bot queued follow-up".to_owned(),
            created_at: "2026-12-23T10:00:00+08:00".to_owned(),
            ..Default::default()
        });
        state.status_message = "Message queued".to_owned();
        let rendered = render_text(&mut state, 120, 40);
        assert!(rendered.contains("Message queued [Q]"), "{rendered}");
        let rect = state
            .layout
            .hit_map
            .target_rect(&ClickKind::QueuedStatus)
            .expect("bot queued status click target");
        let mouse = |kind: MouseEventKind, x: u16, y: u16| MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        };
        let _ = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), rect.x, rect.y),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(modal))
                if modal.target == QueuedMessagesTarget::Bot("wks_1".to_owned())
        ));
        let modal_text = render_text(&mut state, 120, 40);
        let modal_flat = squash_text(&modal_text);
        assert!(modal_flat.contains(&squash_text("Bot: ait")), "{modal_text}");
        assert!(modal_flat.contains(&squash_text("bot queued follow-up")), "{modal_text}");
        assert!(modal_flat.contains(&squash_text("Bot 排队中")), "{modal_text}");
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE),
        );
        assert!(state.modal.is_none());

        // Q also works while a Bot subview (e.g. Settings) is active.
        state.active_bot_mut().unwrap().view = crate::state::BotPane::Settings;
        state.mode = InputMode::Normal;
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('Q'), KeyModifiers::NONE),
        );
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(modal))
                if modal.target == QueuedMessagesTarget::Bot("wks_1".to_owned())
        ));
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );
        assert!(state.modal.is_none());
        state.active_bot_mut().unwrap().view = crate::state::BotPane::Chat;

        // Narrow terminal keeps the queued status clickable (truncated if needed).
        state.status_message = "Message queued".to_owned();
        let _ = render_text(&mut state, 52, 24);
        assert!(
            state
                .layout
                .hit_map
                .target_rect(&ClickKind::QueuedStatus)
                .is_some(),
            "narrow queued status should preserve click target"
        );
    }

    #[test]
    fn selected_line_uses_theme_tokens_and_no_color_stays_monochrome() {
        for id in crate::ui::theme::ThemeId::ALL {
            let theme = crate::ui::theme::Theme::resolve(id, false);
            crate::ui::theme::with_active_theme(theme, || {
                let mut line = Line::from(vec![
                    Span::styled("title", Style::default().fg(Color::Gray)),
                    Span::styled(" x", Style::default().fg(Color::Red)),
                ]);
                apply_selected_line(&mut line, 12);
                let used: usize = line
                    .spans
                    .iter()
                    .map(|span| crate::ui::composer::display_width(&span.content))
                    .sum();
                assert_eq!(used, 12, "{id:?} selected row must fill width");
                assert!(
                    line.spans.iter().all(|span| {
                        span.style.bg == Some(theme.selected_bg)
                            && span.style.fg == Some(theme.on_selected)
                    }),
                    "{id:?} selected row must use theme selection tokens"
                );
            });
        }
        let no_color = crate::ui::theme::Theme::resolve(crate::ui::theme::ThemeId::Default, true);
        crate::ui::theme::with_active_theme(no_color, || {
            let mut line = Line::from(Span::styled(
                "title",
                Style::default().fg(Color::DarkGray),
            ));
            apply_selected_line(&mut line, 8);
            assert!(
                line.spans.iter().all(|span| {
                    span.style.fg == Some(Color::Reset) && span.style.bg == Some(Color::Reset)
                }),
                "NO_COLOR selected row must not emit colors"
            );
            let used: usize = line
                .spans
                .iter()
                .map(|span| crate::ui::composer::display_width(&span.content))
                .sum();
            assert_eq!(used, 8);
        });
    }

    #[test]
    fn hover_line_uses_theme_tokens_and_no_color_stays_monochrome() {
        for id in crate::ui::theme::ThemeId::ALL {
            let theme = crate::ui::theme::Theme::resolve(id, false);
            crate::ui::theme::with_active_theme(theme, || {
                let mut line = Line::from(vec![
                    Span::styled("title", Style::default().fg(Color::Gray)),
                    Span::styled(" x", Style::default().fg(Color::Red)),
                ]);
                apply_line_hover_bg(&mut line, 12, false);
                let used: usize = line
                    .spans
                    .iter()
                    .map(|span| crate::ui::composer::display_width(&span.content))
                    .sum();
                assert_eq!(used, 12, "{id:?} hover row must fill width");
                assert!(
                    line.spans.iter().all(|span| {
                        span.style.bg == Some(theme.hover_bg)
                            && span.style.fg == Some(theme.hover_fg)
                    }),
                    "{id:?} hover row must use theme hover tokens"
                );
                assert_ne!(
                    theme.hover_bg, theme.selected_bg,
                    "{id:?} hover must stay distinct from selection"
                );
            });
        }

        let theme = crate::ui::theme::Theme::resolve(crate::ui::theme::ThemeId::Default, false);
        crate::ui::theme::with_active_theme(theme, || {
            let badge_bg = Color::Rgb(10, 20, 30);
            let mut line = Line::from(vec![
                Span::styled(
                    "badge",
                    Style::default().fg(Color::Yellow).bg(badge_bg),
                ),
                Span::styled(" text", Style::default().fg(Color::Gray)),
            ]);
            apply_line_hover_bg(&mut line, 12, true);
            assert_eq!(line.spans[0].style.bg, Some(badge_bg));
            assert_eq!(line.spans[0].style.fg, Some(Color::Yellow));
            assert_eq!(line.spans[1].style.bg, Some(theme.hover_bg));
            assert_eq!(line.spans[1].style.fg, Some(theme.hover_fg));
            let padding = line.spans.last().expect("padding span");
            assert_eq!(padding.style.bg, Some(theme.hover_bg));
            assert_eq!(padding.style.fg, Some(theme.hover_fg));
        });

        let no_color = crate::ui::theme::Theme::resolve(crate::ui::theme::ThemeId::Default, true);
        crate::ui::theme::with_active_theme(no_color, || {
            let mut line = Line::from(Span::styled(
                "title",
                Style::default().fg(Color::DarkGray),
            ));
            apply_line_hover_bg(&mut line, 8, false);
            assert!(
                line.spans.iter().all(|span| {
                    span.style.fg == Some(Color::Reset) && span.style.bg == Some(Color::Reset)
                }),
                "NO_COLOR hover row must not emit colors"
            );
            let used: usize = line
                .spans
                .iter()
                .map(|span| crate::ui::composer::display_width(&span.content))
                .sum();
            assert_eq!(used, 8);
        });
    }

    #[test]
    fn timeline_reply_copy_button_left_of_time_copies_raw_markdown_and_y_works() {
        use crate::state::{Action, ClickKind, TimelineView};
        use chrono::TimeZone;
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        let assistant_text = "第一行 **粗体**\n\n- 列表项 `code`";
        let local_ts = |hour: u32, minute: u32, second: u32| {
            chrono::Local
                .with_ymd_and_hms(2026, 12, 24, hour, minute, second)
                .single()
                .expect("local time")
                .to_rfc3339()
        };
        let mut state = sample_state();
        state.agents[0].status = "idle".to_owned();
        state.timelines.insert(
            "agent-1".to_owned(),
            Timeline {
                entries: vec![
                    TimelineEntry {
                        provider: "codex".to_owned(),
                        item: json!({"type":"user_message","text":"修复登录"}),
                        timestamp: local_ts(10, 0, 0),
                        turn_id: Some("turn-1".to_owned()),
                        seq_start: 1,
                        seq_end: 1,
                    },
                    TimelineEntry {
                        provider: "codex".to_owned(),
                        item: json!({"type":"assistant_message","text": assistant_text, "messageId":"msg-a1"}),
                        timestamp: local_ts(10, 0, 7),
                        turn_id: Some("turn-1".to_owned()),
                        seq_start: 2,
                        seq_end: 2,
                    },
                ],
                ..Default::default()
            },
        );
        state.timeline_views.insert(
            "agent-1".to_owned(),
            TimelineView {
                selected_entry: Some(1),
                follow: false,
                ..Default::default()
            },
        );

        let buf = render_buffer(&mut state, 120, 36);
        let header_y = find_row_containing(&buf, "[复制]").expect("copy badge row");
        let row: String = (0..120)
            .map(|x| buf[(x, header_y)].symbol())
            .collect();
        let row_flat = squash_text(&row);
        assert!(row_flat.contains("7s·10:00"), "missing turn time: {row}");
        assert!(
            row_flat.find("[复制]").unwrap() < row_flat.find("10:00").unwrap(),
            "copy badge must sit left of time: {row}"
        );
        assert!(row_flat.contains("Assistant"));

        let (rect, entry_index) = state
            .layout
            .timeline_copy_buttons
            .iter()
            .copied()
            .find(|(_, index)| *index == 1)
            .expect("assistant copy button rect");
        assert_eq!(entry_index, 1);
        assert_eq!(rect.y, header_y);
        assert_eq!(rect.height, 1);
        assert_eq!(rect.width, 6);
        let timeline = state.layout.timeline.expect("timeline area");
        assert!(rect.x >= timeline.x && rect.x + rect.width <= timeline.x + timeline.width);
        let rendered_badge: String = (rect.x..rect.x + rect.width)
            .map(|x| buf[(x, rect.y)].symbol())
            .collect();
        assert_eq!(squash_text(&rendered_badge), "[复制]");

        // Hover highlights only the badge and resolves to the copy target.
        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, rect.x + 1, rect.y),
        );
        assert_eq!(
            state.hover_target,
            Some(ClickKind::TimelineCopyReply(1))
        );
        let hover_buf = render_buffer(&mut state, 120, 36);
        assert_eq!(
            hover_buf[(rect.x, rect.y)].bg,
            crate::ui::theme::Theme::default().hover_bg
        );

        // Clicking copies the exact raw Markdown reply text (no role/time).
        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                rect.x + 1,
                rect.y,
            ),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == assistant_text
        ));
        assert!(state.status_message.contains("复制"), "{}", state.status_message);

        // Normal Y copies the selected assistant reply too.
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::SHIFT),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == assistant_text
        ));

        // Normal Y on a selected user message refuses instead of copying it.
        state.timeline_views.get_mut("agent-1").unwrap().selected_entry = Some(0);
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert!(state.status_message.contains("Assistant"));

        // Narrow terminals keep the copy action while never overflowing.
        state.sidebar_visible = false;
        let narrow = render_buffer(&mut state, 22, 20);
        assert!(squash_text(&buffer_text(&narrow)).contains("[复制]"));
        assert!(
            state
                .layout
                .timeline_copy_buttons
                .iter()
                .any(|(_, index)| *index == 1)
        );
        let too_narrow = render_buffer(&mut state, 21, 20);
        assert!(!squash_text(&buffer_text(&too_narrow)).contains("[复制]"));

        // Badge renders across all themes.
        for id in crate::ui::theme::ThemeId::ALL {
            state.sidebar_visible = true;
            state.settings.appearance.theme = id.as_str().to_owned();
            let themed = render_buffer(&mut state, 120, 36);
            assert!(
                squash_text(&buffer_text(&themed)).contains("[复制]"),
                "copy badge missing in theme {}",
                id.as_str()
            );
        }
    }

    #[test]
    fn bot_chat_reply_copy_button_copies_joined_messages_and_y_works() {
        use crate::bot::BotTurnMessage;
        use crate::state::{Action, ClickKind};
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        let mouse = |kind: MouseEventKind, column: u16, row: u16| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        let mut state = bot_chat_feature_state();
        // Give the first turn two messages; ait joins them with a blank line.
        state.active_bot_mut().unwrap().turns[0]
            .messages
            .push(BotTurnMessage {
                id: "m0b".to_owned(),
                text: "second part".to_owned(),
                status: "completed".to_owned(),
            });
        let buf = render_buffer(&mut state, 120, 40);
        let text = buffer_text(&buf);
        assert!(squash_text(&text).contains("[复制]"), "{text}");
        let (rect, turn_index) = state
            .layout
            .bot_copy_buttons
            .iter()
            .copied()
            .find(|(_, index)| *index == 0)
            .expect("bot turn 0 copy button");
        assert_eq!(turn_index, 0);
        // Bot reply header sits above body; time is to the right of [复制].
        let header_y = rect.y;
        let row: String = (0..120)
            .map(|x| buf[(x, header_y)].symbol())
            .collect();
        let expected_time =
            crate::state::timeline::format_local_hhmm("2026-12-22T10:05:00Z").unwrap();
        let row_flat = squash_text(&row);
        assert!(row_flat.contains(&expected_time), "{row}");
        assert!(
            row_flat.find("[复制]").unwrap() < row_flat.find(&expected_time).unwrap(),
            "{row}"
        );
        let rendered_badge: String = (rect.x..rect.x + rect.width)
            .map(|x| buf[(x, rect.y)].symbol())
            .collect();
        assert_eq!(squash_text(&rendered_badge), "[复制]");

        input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Moved, rect.x + 1, rect.y),
        );
        assert_eq!(state.hover_target, Some(ClickKind::BotCopyReply(0)));
        let hover_buf = render_buffer(&mut state, 120, 40);
        assert_eq!(
            hover_buf[(rect.x, rect.y)].bg,
            crate::ui::theme::Theme::default().hover_bg
        );
        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                rect.x + 1,
                rect.y,
            ),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == "hi back\n\nsecond part"
        ));
        assert!(state.status_message.contains("复制"), "{}", state.status_message);

        // Selected Bot turn + Normal Y copies the same joined reply text.
        state.active_bot_mut().unwrap().selected_entry = Some(0);
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::SHIFT),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == "hi back\n\nsecond part"
        ));
    }
    #[test]
    fn file_tab_copy_button_hover_click_narrow_keyboard_and_priority() {
        use crate::file_tab::{FS_EXPLORER_METHOD, FS_FILE_SUBSCRIBE_METHOD};
        use crate::state::{Action, ClickKind, FileLoadState, Focus, InputMode};
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };

        fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }
        }
        fn load_file(state: &mut AppState, path: &str, content: &str) {
            let _ = state.open_file_tab(
                "wks_1".to_owned(),
                LOCAL_HOST_ID.to_owned(),
                "/tmp/ait".to_owned(),
                path.to_owned(),
            );
            state.on_rpc_result(
                FS_EXPLORER_METHOD,
                json!({
                    "cwd": "/tmp/ait",
                    "path": path,
                    "mode": "file",
                    "file": {
                        "path": path,
                        "kind": "text",
                        "encoding": "utf-8",
                        "content": content,
                        "size": content.len(),
                        "modifiedAt": "2026-12-25T00:00:00Z",
                        "revision": "rev-1"
                    },
                    "error": null
                }),
            );
        }
        let rect_overlaps = |a: Rect, b: Rect| {
            a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
        };

        let mut state = sample_state();
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                FS_EXPLORER_METHOD.to_owned(),
                FS_FILE_SUBSCRIBE_METHOD.to_owned(),
            ],
        );
        state.focus = Focus::Timeline;
        state.mode = InputMode::Normal;
        state.sidebar_visible = false;
        let raw_md = "# Title\n\n**bold** and `code`\nline2\n";
        let long_path = "docs/very/long/path/example.md";
        load_file(&mut state, long_path, raw_md);
        let first_tab = state.selected_agent.clone().expect("file tab selected");

        let buf = render_buffer(&mut state, 120, 36);
        let text = buffer_text(&buf);
        assert!(squash_text(&text).contains("[复制]"), "{text}");
        let rect = state.layout.file_copy_button.expect("file copy rect");
        let rendered_btn: String = (rect.x..rect.x + rect.width)
            .map(|x| buf[(x, rect.y)].symbol())
            .collect();
        assert_eq!(squash_text(&rendered_btn), "[复制]");
        let timeline = state.layout.timeline.expect("file frame");
        assert_eq!(
            rect.y, timeline.y,
            "copy button sits on the frame title row"
        );
        assert!(rect.x > timeline.x);
        assert!(rect.x + rect.width < timeline.x + timeline.width);
        assert!(
            state
                .layout
                .tab_close_buttons
                .iter()
                .all(|(close, _)| !rect_overlaps(*close, rect)),
            "file copy button must not overlap tab close targets"
        );

        // Hover target + highlight match the Agent top-right copy button.
        input::handle_mouse(&mut state, mouse(MouseEventKind::Moved, rect.x + 1, rect.y));
        assert_eq!(state.hover_target, Some(ClickKind::FileCopyPath));
        assert_eq!(ClickKind::FileCopyPath.shortcut_hint(), Some("Ctrl+Y"));
        let hover_buf = render_buffer(&mut state, 120, 36);
        assert_eq!(
            hover_buf[(rect.x + 1, rect.y)].bg,
            crate::ui::theme::Theme::default().hover_bg
        );
        assert_eq!(
            hover_buf[(rect.x + 1, rect.y)].fg,
            crate::ui::theme::Theme::default().hover_fg
        );

        // Clicking copies the full display path, not the file source/gutter text.
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), rect.x + 1, rect.y),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == long_path
        ));
        assert!(
            state.status_message.contains("文件路径已复制到剪贴板"),
            "{}",
            state.status_message
        );
        assert!(state.status_message.contains(long_path));
        assert_eq!(state.selected_agent.as_deref(), Some(first_tab.as_str()));
        assert_eq!(state.mode, InputMode::Normal);

        // Clicking elsewhere on the frame title does not trigger copy.
        state.status_message.clear();
        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                timeline.x + 2,
                timeline.y,
            ),
        );
        assert!(actions.is_empty(), "{actions:?}");
        assert!(!state.status_message.contains("已复制"));

        // Real tab close hit targets still close the file tab when clicked.
        let (close_rect, close_id) = state
            .layout
            .tab_close_buttons
            .iter()
            .find(|(_, id)| id == &first_tab)
            .cloned()
            .expect("file tab close button");
        assert!(!rect_overlaps(close_rect, rect));
        assert!(matches!(
            state
                .layout
                .hit_map
                .hit_test(
                    ratatui::layout::Position::new(close_rect.x, close_rect.y),
                    false
                )
                .map(|target| target.kind.clone()),
            Some(ClickKind::TabClose(id)) if id == close_id
        ));

        // Source mode copies the same full path; Ctrl+Y and Y both copy it.
        let _ = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE),
        );
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == long_path
        ));
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::SHIFT),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == long_path
        ));

        // Typing `y` into file search edits the query instead of copying.
        state.open_file_tab_search();
        state.status_message.clear();
        let actions = input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE),
        );
        assert!(actions.is_empty());
        assert_eq!(state.active_file_tab().unwrap().search_input.text(), "y");
        assert!(!state.status_message.contains("已复制"));
        let _ = input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));

        // Narrow terminal truncates the displayed title but still copies the
        // full path; the button stays visible and clickable.
        let narrow = render_buffer(&mut state, 20, 12);
        let narrow_text = buffer_text(&narrow);
        assert!(
            squash_text(&narrow_text).contains("[复制]"),
            "{narrow_text}"
        );
        assert!(
            !narrow_text.contains(long_path),
            "narrow title should be truncated: {narrow_text}"
        );
        let narrow_rect = state
            .layout
            .file_copy_button
            .expect("narrow file copy rect");
        assert!(narrow_rect.width > 0 && narrow_rect.x + narrow_rect.width <= 20);
        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                narrow_rect.x + 1,
                narrow_rect.y,
            ),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == long_path
        ));

        // A second file tab copies its own path; switching tabs switches source.
        let second_raw = "fn other() {}\n";
        load_file(&mut state, "src/other.rs", second_raw);
        let second_tab = state.selected_agent.clone().expect("second file tab");
        assert_ne!(second_tab, first_tab);
        render_buffer(&mut state, 120, 36);
        let rect = state.layout.file_copy_button.expect("second copy rect");
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), rect.x + 1, rect.y),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == "src/other.rs"
        ));
        let _ = state.select_agent(first_tab.clone());
        render_buffer(&mut state, 120, 36);
        let rect = state
            .layout
            .file_copy_button
            .expect("first copy rect again");
        let actions = input::handle_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), rect.x + 1, rect.y),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == long_path
        ));

        // Error/loading/binary states still copy the path; only a missing path
        // is refused with an explicit status hint.
        {
            let tab = state.file_tabs.get_mut(&first_tab).unwrap();
            tab.load_state = FileLoadState::Error("not loaded".to_owned());
            tab.request_inflight = false;
        }
        render_buffer(&mut state, 120, 36);
        let error_rect = state.layout.file_copy_button.expect("error copy rect");
        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                error_rect.x + 1,
                error_rect.y,
            ),
        );
        assert!(matches!(
            actions.as_slice(),
            [Action::CopyText { text }] if text == long_path
        ));

        {
            let tab = state.file_tabs.get_mut(&first_tab).unwrap();
            tab.rel_path = "   ".to_owned();
        }
        render_buffer(&mut state, 120, 36);
        let disabled_rect = state.layout.file_copy_button.expect("empty path copy rect");
        let actions = input::handle_mouse(
            &mut state,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                disabled_rect.x + 1,
                disabled_rect.y,
            ),
        );
        assert!(actions.is_empty(), "{actions:?}");
        assert!(
            state.status_message.contains("路径为空"),
            "{}",
            state.status_message
        );
        assert!(!state.status_message.contains("已复制到剪贴板"));
    }

    #[test]
    fn context_usage_modal_renders_agent_statistics_and_clamps_scroll() {
        use crate::client::protocol::{AGENT_STATISTICS_GET_METHOD, AgentStatistics};

        let mut state = sample_state();
        state
            .host_registry
            .set_capabilities(LOCAL_HOST_ID, vec![AGENT_STATISTICS_GET_METHOD.to_owned()]);
        state.modal = Some(Modal::ContextUsage(crate::state::ContextUsageModal {
            host_id: LOCAL_HOST_ID.to_owned(),
            target_agent_id: state.selected_agent.clone(),
            supported: true,
            loading: false,
            data: Some(AgentStatistics::from_value(&serde_json::json!({
                "turnId": "t1",
                "running": false,
                "calls": 5,
                "partial": false,
                "requests": 8,
                "inputTokens": 2000,
                "cacheReadTokens": 8000,
                "cacheWriteTokens": 0,
                "outputTokens": 1500,
                "reasoningTokens": 300,
                "reportedCostUsd": 0.0425,
                "childTokens": 600,
                "turnRequests": 2,
                "turnOutputTokens": 400,
                "durationMs": 4200,
                "firstTokenMs": 350,
                "firstTextMs": 720,
                "generation": {
                    "tokens": 300,
                    "elapsedMs": 2000,
                    "contentOnly": true,
                    "requests": 1
                }
            }))),
            error: None,
            scroll: 0,
        }));

        let text = render_text(&mut state, 100, 34);
        let flat: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(flat.contains("会话用量"), "{text}");
        assert!(text.contains("80.0%"), "{text}");
        assert!(text.contains("$0.0425"), "{text}");
        assert!(flat.contains("正文速度"), "{text}");
        assert!(text.contains("150.0 tok/s"), "{text}");
        assert!(text.contains("(1/2)"), "{text}");
        assert!(text.contains("4.20 s"), "{text}");
        assert!(flat.contains("r刷新"), "{text}");

        // Small height clamps End scroll to the actual content bounds.
        if let Some(Modal::ContextUsage(modal)) = &mut state.modal {
            modal.scroll = u16::MAX;
        }
        let _ = render_text(&mut state, 80, 18);
        match &state.modal {
            Some(Modal::ContextUsage(modal)) => {
                assert!(modal.scroll < u16::MAX, "scroll should be clamped");
                assert!(modal.scroll > 0, "short viewport should allow scrolling");
            }
            other => panic!("expected ContextUsage modal, got {other:?}"),
        }
    }

    #[test]
    fn queued_messages_modal_renders_selection_error_and_editor() {
        use crate::client::protocol::AGENT_QUEUE_UPDATE_METHOD;

        let mut state = sample_state();
        state
            .host_registry
            .set_capabilities(LOCAL_HOST_ID, vec![AGENT_QUEUE_UPDATE_METHOD.to_owned()]);
        state.selected_agent = Some("agent-1".to_owned());
        state.selected_workspace = Some("wks_1".to_owned());
        state.on_event(
            "agent_stream",
            &json!({
                "agentId": "agent-1",
                "event": {
                    "type": "queue_updated",
                    "provider": "codex",
                    "queue": {
                        "nextTurn": [
                            { "messageId": "m1", "text": "hello queue" }
                        ],
                        "nextStep": []
                    }
                }
            }),
        );
        let _ = state.open_queued_messages_modal();
        let text = render_text(&mut state, 100, 32);
        let flat = squash_text(&text);
        assert!(text.contains("❯"), "{text}");
        assert!(flat.contains(&squash_text("e 编辑")), "{text}");
        assert!(flat.contains(&squash_text("s 引导")), "{text}");
        assert!(flat.contains(&squash_text("d 移除")), "{text}");

        state.start_edit_queued_message();
        if let Some(Modal::QueuedMessages(modal)) = &mut state.modal {
            modal.error = Some("输入内容不能为空".to_owned());
        }
        let edit_text = render_text(&mut state, 100, 32);
        let edit_flat = squash_text(&edit_text);
        assert!(edit_flat.contains(&squash_text("编辑排队消息")), "{edit_text}");
        assert!(edit_flat.contains(&squash_text("输入内容不能为空")), "{edit_text}");
        assert!(edit_text.contains("hello queue"), "{edit_text}");
    }

    #[test]
    fn queued_messages_modal_auto_scrolls_to_keep_selected_item_visible() {
        use crate::client::protocol::AGENT_QUEUE_UPDATE_METHOD;

        let mut state = sample_state();
        state
            .host_registry
            .set_capabilities(LOCAL_HOST_ID, vec![AGENT_QUEUE_UPDATE_METHOD.to_owned()]);
        state.selected_agent = Some("agent-1".to_owned());
        state.selected_workspace = Some("wks_1".to_owned());
        let items: Vec<_> = (0..10)
            .map(|idx| json!({ "messageId": format!("m{idx}"), "text": format!("queued-item-{idx}") }))
            .collect();
        state.on_event(
            "agent_stream",
            &json!({
                "agentId": "agent-1",
                "event": {
                    "type": "queue_updated",
                    "provider": "codex",
                    "queue": { "nextTurn": items, "nextStep": [] }
                }
            }),
        );
        let _ = state.open_queued_messages_modal();
        let initial = render_text(&mut state, 80, 18);
        assert!(squash_text(&initial).contains(&squash_text("j/k ↑/↓ 选择")), "{initial}");

        // Move selection to the last item; render should auto-scroll and clear follow_selection.
        state.select_queued_message_index(9);
        assert!(matches!(
            &state.modal,
            Some(Modal::QueuedMessages(m)) if m.follow_selection
        ));
        let scrolled = render_text(&mut state, 80, 18);
        assert!(scrolled.contains("queued-item-9"), "{scrolled}");
        match &state.modal {
            Some(Modal::QueuedMessages(m)) => {
                assert!(m.scroll > 0, "expected viewport to scroll down");
                assert!(!m.follow_selection, "follow_selection should reset after render");
            }
            other => panic!("expected QueuedMessages modal, got {other:?}"),
        }
    }

    #[test]
    fn side_questions_modal_renders_wide_narrow_and_compose_box() {
        use crate::side_questions::{
            SIDE_QUESTION_ASK_METHOD, SIDE_QUESTION_HISTORY_METHOD, SideQuestionsState,
        };

        let mut state = sample_state();
        state.host_registry.set_capabilities(
            LOCAL_HOST_ID,
            vec![
                SIDE_QUESTION_ASK_METHOD.to_owned(),
                SIDE_QUESTION_HISTORY_METHOD.to_owned(),
            ],
        );
        state.selected_agent = Some("agent-1".to_owned());
        state.agents[0].side_questions = SideQuestionsState::from_value(&json!({
            "available": true,
            "records": [{
                "id": "t1",
                "title": "Explain borrow checker",
                "question": "Why does this fail?",
                "answer": "Because value was moved.",
                "status": "complete",
                "followUps": [{
                    "id": "f1",
                    "question": "How to fix?",
                    "answer": "Borrow with &.",
                    "status": "complete"
                }]
            }]
        }));
        let _ = state.open_side_questions_modal();

        let wide = render_text(&mut state, 110, 34);
        let wide_flat = squash_text(&wide);
        assert!(wide_flat.contains(&squash_text("侧边追问")), "{wide}");
        assert!(wide_flat.contains(&squash_text("Explain borrow checker")), "{wide}");
        assert!(wide_flat.contains(&squash_text("Borrow with &.")), "{wide}");
        assert!(wide_flat.contains(&squash_text("已完成")), "{wide}");

        // Compose box renders on narrow terminal without panicking.
        state.start_new_side_question();
        let narrow = render_text(&mut state, 60, 22);
        let narrow_flat = squash_text(&narrow);
        assert!(narrow_flat.contains(&squash_text("新侧边追问")), "{narrow}");
    }
