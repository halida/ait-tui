use super::*;

use crate::client::protocol::Workspace;
use crate::client::{ClientEvent, LOCAL_HOST_ID};
use crate::state::{Action, ConnectionStatus, HostInfo, InputMode, Modal, RpcRequest};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use serde_json::json;

fn directory_state() -> AppState {
    let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
    state.connection = ConnectionStatus::Connected {
        version: "0.3.25".to_owned(),
    };
    state.hosts = vec![HostInfo {
        id: LOCAL_HOST_ID.to_owned(),
        label: "Local".to_owned(),
        server_id: "srv-local".to_owned(),
        version: None,
    }];
    state.local_server_id = "srv-local".to_owned();
    state
        .host_registry
        .set_capabilities(LOCAL_HOST_ID, vec![DIRECTORY_SUGGESTIONS_METHOD.to_owned()]);
    state.workspaces = vec![Workspace {
        id: "w1".to_owned(),
        workspace_directory: "/repo".to_owned(),
        host_id: LOCAL_HOST_ID.to_owned(),
        ..Default::default()
    }];
    state.selected_workspace = Some("w1".to_owned());
    state
}

fn add_remote_host(state: &mut AppState, capability: bool) {
    state.hosts.push(HostInfo {
        id: "node-remote".to_owned(),
        label: "t14".to_owned(),
        server_id: "srv-remote".to_owned(),
        version: None,
    });
    if capability {
        state
            .host_registry
            .set_capabilities("node-remote", vec![DIRECTORY_SUGGESTIONS_METHOD.to_owned()]);
    }
}

fn open_modal(state: &mut AppState, path: &str) {
    state.open_new_workspace_modal();
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.kind = WorkspaceKind::Directory;
        modal.field = WorkspaceField::Path;
        modal.path.set_text(path);
        modal.error = None;
    }
    state.sync_new_workspace_directory_suggestions();
}

fn poll_request(state: &mut AppState) -> Action {
    for _ in 0..5 {
        if let Some(action) = state
            .poll_new_workspace_directory_suggestions()
            .into_iter()
            .next()
        {
            return action;
        }
    }
    panic!("no directory suggestions request emitted");
}

fn request_parts(action: &Action) -> (&str, &str, &str, &Value) {
    let Action::Rpc(RpcRequest {
        request_id,
        host_id,
        method,
        params,
    }) = action
    else {
        panic!("expected RPC action, got {action:?}");
    };
    (request_id, host_id, method, params)
}

fn result_event(host_id: &str, method: &str, request_id: &str, result: Value) -> ClientEvent {
    ClientEvent::RpcResult {
        host_id: host_id.to_owned(),
        method: method.to_owned(),
        request_id: request_id.to_owned(),
        result,
    }
}

fn error_event(
    host_id: &str,
    method: &str,
    request_id: &str,
    code: &str,
    message: &str,
) -> ClientEvent {
    ClientEvent::RpcError {
        host_id: host_id.to_owned(),
        method: method.to_owned(),
        request_id: Some(request_id.to_owned()),
        code: code.to_owned(),
        message: message.to_owned(),
    }
}

fn deliver_json(state: &mut AppState, action: &Action, result: Value) {
    let (request_id, host_id, method, _) = request_parts(action);
    state.on_client_event(result_event(host_id, method, request_id, result));
}

fn entries_payload(paths: &[&str]) -> Value {
    json!({
        "entries": paths.iter().map(|path| json!({"path": path, "kind": "directory"})).collect::<Vec<_>>(),
        "directories": paths,
        "error": null,
        "requestId": "req-1"
    })
}

#[test]
fn split_and_join_paths_cover_roots_tilde_relative_and_parent_queries() {
    assert!(split_workspace_directory_path("").is_none());
    assert!(split_workspace_directory_path("   ").is_none());
    assert_eq!(
        split_workspace_directory_path("~"),
        Some(WorkspaceDirectoryPathParts {
            parent: "~/".to_owned(),
            query: String::new(),
        })
    );
    assert_eq!(
        split_workspace_directory_path("~/pro"),
        Some(WorkspaceDirectoryPathParts {
            parent: "~/".to_owned(),
            query: "pro".to_owned(),
        })
    );
    assert_eq!(
        split_workspace_directory_path("/"),
        Some(WorkspaceDirectoryPathParts {
            parent: "/".to_owned(),
            query: String::new(),
        })
    );
    assert_eq!(
        split_workspace_directory_path("/tmp/work"),
        Some(WorkspaceDirectoryPathParts {
            parent: "/tmp/".to_owned(),
            query: "work".to_owned(),
        })
    );
    assert_eq!(
        split_workspace_directory_path("proj"),
        Some(WorkspaceDirectoryPathParts {
            parent: "~/".to_owned(),
            query: "proj".to_owned(),
        })
    );
}

#[test]
fn parsing_directory_suggestions_filters_dedupes_preserves_order_and_limits() {
    let payload = json!({
        "entries": [
            {"path": "foo", "kind": "directory"},
            {"path": "foo.txt", "kind": "file"},
            {"path": "foo", "kind": "directory"},
            {"path": "nested/bar", "kind": "directory"},
            {"path": "..", "kind": "directory"}
        ],
        "directories": ["foo", "baz", "nested/bar"],
        "error": null,
        "requestId": "r1"
    });
    let parsed = parse_workspace_directory_suggestions(&payload, "/tmp/", 10);
    assert!(parsed.error.is_none());
    let paths: Vec<&str> = parsed
        .entries
        .iter()
        .map(|entry| entry.path.as_str())
        .collect();
    assert_eq!(paths, ["/tmp/foo/", "/tmp/nested/bar/", "/tmp/baz/"]);
    assert_eq!(parsed.entries[0].name, "foo");
    assert_eq!(parsed.entries[1].name, "bar");
    assert_eq!(parsed.entries[0].relative, "foo");

    let limited = parse_workspace_directory_suggestions(&payload, "/tmp/", 2);
    assert_eq!(limited.entries.len(), 2);
    assert_eq!(limited.entries[1].path, "/tmp/nested/bar/");

    let home = parse_workspace_directory_suggestions(&payload, "~/", 1);
    assert_eq!(home.entries[0].path, "~/foo/");
    let root = parse_workspace_directory_suggestions(&payload, "/", 1);
    assert_eq!(root.entries[0].path, "/foo/");
    let absolute = parse_workspace_directory_suggestions(
        &json!({"entries": [{"path": "/opt/dir", "kind": "directory"}], "error": null}),
        "/tmp/",
        5,
    );
    assert_eq!(absolute.entries[0].path, "/opt/dir/");
    let error = parse_workspace_directory_suggestions(
        &json!({"entries": [{"path": "foo", "kind": "directory"}], "error": "Access denied"}),
        "/tmp/",
        5,
    );
    assert_eq!(error.error.as_deref(), Some("Access denied"));
    assert!(error.entries.is_empty());
    let fallback = parse_workspace_directory_suggestions(
        &json!({"directories": ["only-array"], "error": null}),
        "/tmp/",
        5,
    );
    assert_eq!(fallback.entries[0].path, "/tmp/only-array/");
}

#[test]
fn prefilled_workspace_directory_lists_children_until_path_is_edited() {
    let mut state = directory_state();
    state.open_new_workspace_modal();
    let action = poll_request(&mut state);
    let (_, _, _, params) = request_parts(&action);
    assert_eq!(params["cwd"], "/repo/");
    assert_eq!(params["query"], "");
    assert_eq!(params["includeFiles"], false);
    assert_eq!(params["includeDirectories"], true);
    deliver_json(&mut state, &action, entries_payload(&["src", "tests"]));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.path.text() == "/repo"
                && modal.dir_entries.len() == 2
                && modal.dir_entries[0].path == "/repo/src/"
                && modal.dir_entries[1].path == "/repo/tests/"
    ));

    // Editing the prefilled path returns to partial-name completion in its parent.
    state.key(KeyCode::Char('x'), KeyModifiers::NONE);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.path.text() == "/repox"
                && modal.dir_prefilled_path.is_none()
                && modal.dir_entries.is_empty()
    ));
    let next = poll_request(&mut state);
    let (_, _, _, params) = request_parts(&next);
    assert_eq!(params["cwd"], "/");
    assert_eq!(params["query"], "repox");
}

#[test]
fn request_params_use_parent_cwd_partial_query_and_limit() {
    let mut state = directory_state();
    open_modal(&mut state, "/home/halida/proj");
    let action = poll_request(&mut state);
    let (_, host_id, method, params) = request_parts(&action);
    assert_eq!(host_id, LOCAL_HOST_ID);
    assert_eq!(method, DIRECTORY_SUGGESTIONS_METHOD);
    assert_eq!(params["cwd"], "/home/halida/");
    assert_eq!(params["query"], "proj");
    assert_eq!(params["includeFiles"], false);
    assert_eq!(params["includeDirectories"], true);
    assert_eq!(params["limit"], 50);

    let mut state = directory_state();
    open_modal(&mut state, "/");
    let action = poll_request(&mut state);
    let (_, _, _, params) = request_parts(&action);
    assert_eq!(params["cwd"], "/");
    assert_eq!(params["query"], "");

    let mut state = directory_state();
    open_modal(&mut state, "~");
    let action = poll_request(&mut state);
    let (_, _, _, params) = request_parts(&action);
    assert_eq!(params["cwd"], "~/");
    assert_eq!(params["query"], "");
}

#[test]
fn request_routes_to_selected_remote_host_and_requires_capability() {
    let mut state = directory_state();
    add_remote_host(&mut state, true);
    open_modal(&mut state, "/home/work");
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.field = WorkspaceField::Host;
        modal.cycle_host(1);
        modal.field = WorkspaceField::Path;
    }
    state.sync_new_workspace_directory_suggestions();
    let action = poll_request(&mut state);
    let (_, host_id, method, _) = request_parts(&action);
    assert_eq!(host_id, "node-remote");
    assert_eq!(method, DIRECTORY_SUGGESTIONS_METHOD);

    let mut old = directory_state();
    add_remote_host(&mut old, false);
    open_modal(&mut old, "/home/work");
    if let Some(Modal::NewWorkspace(modal)) = &mut old.modal {
        modal.field = WorkspaceField::Host;
        modal.cycle_host(1);
        modal.field = WorkspaceField::Path;
    }
    old.sync_new_workspace_directory_suggestions();
    assert!(old.poll_new_workspace_directory_suggestions().is_empty());
    assert!(matches!(
        &old.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_entries.is_empty()
                && !modal.dir_loading
                && modal.dir_notice.as_deref().is_some_and(|note| note.contains("不支持目录建议"))
    ));
    // Plain text input and submission still work on the old daemon.
    old.submit_new_workspace_modal();
    assert!(matches!(
        &old.modal,
        Some(Modal::NewWorkspace(modal)) if modal.pending
    ));
}

#[test]
fn typing_debounces_and_stale_path_or_host_responses_are_dropped() {
    let mut state = directory_state();
    add_remote_host(&mut state, true);
    open_modal(&mut state, "/home/");
    // First tick decrements the debounce; the next dispatch emits the request.
    assert!(state.poll_new_workspace_directory_suggestions().is_empty());
    let first = poll_request(&mut state);
    let (first_id, first_host, first_method, _) = request_parts(&first);
    let first_id = first_id.to_owned();
    let first_host = first_host.to_owned();
    let first_method = first_method.to_owned();

    // Editing resets the old in-flight request immediately.
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.path.set_text("/home/pro");
    }
    state.sync_new_workspace_directory_suggestions();
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_entries.is_empty()
                && modal.dir_loading
                && modal.dir_debounce_ticks == Some(1)
    ));
    let second = poll_request(&mut state);
    let (second_id, _, _, second_params) = request_parts(&second);
    assert_eq!(second_params["cwd"], "/home/");
    assert_eq!(second_params["query"], "pro");
    // Old response for the previous query must not populate the new results.
    state.on_client_event(result_event(
        &first_host,
        &first_method,
        &first_id,
        entries_payload(&["stale"]),
    ));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_entries.is_empty() && modal.dir_loading
    ));
    let second_id = second_id.to_owned();
    deliver_json(
        &mut state,
        &second,
        entries_payload(&["projects", "prompts"]),
    );
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if !modal.dir_loading
                && modal.dir_entries.len() == 2
                && modal.dir_entries[0].path == "/home/projects/"
                && modal.dir_entries[1].path == "/home/prompts/"
    ));
    // A duplicate delivery of an old request id must not overwrite newer entries.
    state.on_client_event(result_event(
        &first_host,
        &first_method,
        &second_id,
        entries_payload(&["late"]),
    ));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_entries.len() == 2
                && modal.dir_entries[0].path == "/home/projects/"
                && modal.dir_notice.is_none()
    ));

    // Path edit while in flight: response for the pre-edit path is ignored.
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.path.set_text("/home/projects/");
    }
    state.sync_new_workspace_directory_suggestions();
    let third = poll_request(&mut state);
    let (third_id, third_host, third_method, _) = request_parts(&third);
    let third_id = third_id.to_owned();
    let third_host = third_host.to_owned();
    let third_method = third_method.to_owned();
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.path.set_text("/home/projects/ui");
    }
    state.sync_new_workspace_directory_suggestions();
    state.on_client_event(result_event(
        &third_host,
        &third_method,
        &third_id,
        entries_payload(&["old-child"]),
    ));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_entries.is_empty() && modal.dir_loading
    ));

    // Host switch invalidates in-flight responses from the old host.
    let local_request = poll_request(&mut state);
    let (local_id, local_host, local_method, _) = request_parts(&local_request);
    let local_id = local_id.to_owned();
    let local_host = local_host.to_owned();
    let local_method = local_method.to_owned();
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.field = WorkspaceField::Host;
        modal.cycle_host(1);
        modal.field = WorkspaceField::Path;
    }
    state.sync_new_workspace_directory_suggestions();
    state.on_client_event(result_event(
        &local_host,
        &local_method,
        &local_id,
        entries_payload(&["wrong-host"]),
    ));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.dir_entries.is_empty()
    ));
    let remote = poll_request(&mut state);
    let (_, remote_host, _, _) = request_parts(&remote);
    assert_eq!(remote_host, "node-remote");
    deliver_json(&mut state, &remote, entries_payload(&["remote-dir"]));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_entries.len() == 1
                && modal.dir_entries[0].path == "/home/projects/remote-dir/"
    ));
}

#[test]
fn switching_kind_or_field_and_closing_cleans_pending_and_list_state() {
    let mut state = directory_state();
    open_modal(&mut state, "/repo");
    let action = poll_request(&mut state);
    let (request_id, host_id, method, _) = request_parts(&action);
    let request_id = request_id.to_owned();
    let host_id = host_id.to_owned();
    let method = method.to_owned();
    deliver_json(&mut state, &action, entries_payload(&["src", "tests"]));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.dir_entries.len() == 2
    ));

    // Tab to another field hides/cancels pending debounce without clearing loaded rows.
    state.key(KeyCode::Tab, KeyModifiers::NONE);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.field == WorkspaceField::Title && modal.dir_entries.len() == 2
    ));
    state.key(KeyCode::BackTab, KeyModifiers::SHIFT);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.field == WorkspaceField::Path && modal.dir_entries.len() == 2
    ));

    // Switching Kind to Worktree clears rows and refuses new suggestion requests.
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.toggle_kind();
    }
    state.sync_new_workspace_directory_suggestions();
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.kind == WorkspaceKind::Worktree
                && modal.dir_entries.is_empty()
                && modal.dir_inflight.is_none()
                && modal.dir_debounce_ticks.is_none()
    ));
    assert!(state.poll_new_workspace_directory_suggestions().is_empty());

    // Back to Directory schedules a fresh request; closing drops the modal and
    // late responses are ignored.
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.kind = WorkspaceKind::Directory;
        modal.field = WorkspaceField::Path;
    }
    state.sync_new_workspace_directory_suggestions();
    let before_close = poll_request(&mut state);
    let (before_id, before_host, before_method, _) = request_parts(&before_close);
    let before_id = before_id.to_owned();
    let before_host = before_host.to_owned();
    let before_method = before_method.to_owned();
    state.key(KeyCode::Esc, KeyModifiers::NONE);
    assert!(state.modal.is_none());
    state.on_client_event(result_event(
        &before_host,
        &before_method,
        &before_id,
        entries_payload(&["after-close"]),
    ));
    assert!(state.modal.is_none());

    // Reopening the same path starts a new generation; both the pre-close
    // in-flight response and any older response cannot fill it.
    open_modal(&mut state, "/repo/");
    let after_reopen = poll_request(&mut state);
    state.on_client_event(result_event(
        &before_host,
        &before_method,
        &before_id,
        entries_payload(&["stale-close"]),
    ));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_entries.is_empty() && modal.dir_loading
    ));
    state.on_client_event(result_event(
        &host_id,
        &method,
        &request_id,
        entries_payload(&["stale-old"]),
    ));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.dir_entries.is_empty()
    ));
    deliver_json(&mut state, &after_reopen, entries_payload(&["fresh"]));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_entries.len() == 1
                && modal.dir_entries[0].path == "/repo/fresh/"
    ));
}

#[test]
fn host_disconnect_clears_suggestions_and_keeps_modal_usable() {
    let mut state = directory_state();
    open_modal(&mut state, "/repo");
    let action = poll_request(&mut state);
    deliver_json(&mut state, &action, entries_payload(&["src"]));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.dir_entries.len() == 1
    ));
    state.on_client_event(ClientEvent::Disconnected {
        host_id: LOCAL_HOST_ID.to_owned(),
        reason: "socket closed".to_owned(),
    });
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_entries.is_empty()
                && !modal.dir_loading
                && modal.dir_error.is_none()
                && modal.dir_notice.as_deref().is_some_and(|note| note.contains("离线"))
    ));
    // Older response arriving after disconnect is ignored.
    let stale_id = request_parts(&action).0.to_owned();
    state.on_client_event(result_event(
        LOCAL_HOST_ID,
        DIRECTORY_SUGGESTIONS_METHOD,
        &stale_id,
        entries_payload(&["late"]),
    ));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.dir_entries.is_empty()
    ));
}

#[test]
fn daemon_empty_error_rpc_error_and_send_failure_degrade_gracefully() {
    let mut state = directory_state();
    open_modal(&mut state, "/missing");
    let action = poll_request(&mut state);
    deliver_json(
        &mut state,
        &action,
        json!({"entries": [], "directories": [], "error": null, "requestId": "r"}),
    );
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if !modal.dir_loading
                && modal.dir_entries.is_empty()
                && modal.dir_error.is_none()
                && modal.dir_notice.as_deref() == Some("No matching directories")
    ));

    // Daemon-reported error payload.
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.path.set_text("/denied");
    }
    state.sync_new_workspace_directory_suggestions();
    let denied = poll_request(&mut state);
    deliver_json(
        &mut state,
        &denied,
        json!({"entries": [], "directories": [], "error": "Permission denied", "requestId": "r"}),
    );
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if !modal.dir_loading
                && modal.dir_entries.is_empty()
                && modal.dir_error.as_deref() == Some("Permission denied")
    ));

    // RPC error clears loading/rows and keeps the modal editable.
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.path.set_text("/rpc-error");
    }
    state.sync_new_workspace_directory_suggestions();
    let rpc_fail = poll_request(&mut state);
    let (id, host, method, _) = request_parts(&rpc_fail);
    state.on_client_event(error_event(host, method, id, "internal", "boom"));
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if !modal.dir_loading
                && modal.dir_entries.is_empty()
                && modal.dir_error.as_deref().is_some_and(|e| e.contains("boom"))
    ));
    state.key(KeyCode::Char('x'), KeyModifiers::NONE);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.path.text() == "/rpc-errorx"
    ));

    // Send failure (host not connected) follows the same path.
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.path.set_text("/send-fail");
    }
    state.sync_new_workspace_directory_suggestions();
    let send_fail = poll_request(&mut state);
    let (id, _, _, _) = request_parts(&send_fail);
    state.on_request_send_failed(id);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if !modal.dir_loading
                && modal.dir_entries.is_empty()
                && modal.dir_error.as_deref().is_some_and(|e| e.contains("not connected"))
    ));
    let actions = state.submit_new_workspace_modal();
    assert!(matches!(
        actions.as_slice(),
        [Action::Rpc(RpcRequest { method, params, .. })]
            if method == "workspace.create.request" && params["source"]["path"] == "/send-fail"
    ));
}

#[test]
fn empty_path_clears_suggestions_and_validation_still_requires_path() {
    let mut state = directory_state();
    open_modal(&mut state, "/repo");
    let action = poll_request(&mut state);
    deliver_json(&mut state, &action, entries_payload(&["src"]));
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.path.set_text("");
    }
    state.sync_new_workspace_directory_suggestions();
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_entries.is_empty()
                && !modal.dir_loading
                && modal.dir_error.is_none()
                && modal.dir_notice.is_none()
                && modal.dir_debounce_ticks.is_none()
    ));
    assert!(state.poll_new_workspace_directory_suggestions().is_empty());
    let actions = state.submit_new_workspace_modal();
    assert!(actions.is_empty());
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.error.as_deref() == Some("Enter a directory path")
    ));
}

#[test]
fn offline_connection_degrades_without_rpc_before_submit() {
    let mut state = directory_state();
    state.connection = ConnectionStatus::Disconnected {
        reason: "offline".to_owned(),
    };
    open_modal(&mut state, "/repo");
    assert!(state.poll_new_workspace_directory_suggestions().is_empty());
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_entries.is_empty()
                && modal.dir_notice.as_deref().is_some_and(|note| note.contains("离线"))
    ));
}

#[test]
fn applying_suggestion_appends_slash_and_requests_children_without_submitting() {
    let mut state = directory_state();
    open_modal(&mut state, "/repo/");
    let action = poll_request(&mut state);
    deliver_json(&mut state, &action, entries_payload(&["src", "tests"]));
    let actions = state.apply_new_workspace_directory_suggestion(1);
    assert!(actions.is_empty());
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.path.text() == "/repo/tests/"
                && modal.path.cursor() == "/repo/tests/".len()
                && modal.field == WorkspaceField::Path
                && !modal.pending
                && modal.dir_entries.is_empty()
                && modal.dir_loading
                && modal.dir_debounce_ticks == Some(1)
    ));
    let child = poll_request(&mut state);
    let (_, _, _, params) = request_parts(&child);
    assert_eq!(params["cwd"], "/repo/tests/");
    assert_eq!(params["query"], "");
    assert_eq!(params["includeFiles"], false);
    assert_eq!(params["includeDirectories"], true);

    // Out-of-range and pending clicks are ignored and never submit.
    let before = match &state.modal {
        Some(Modal::NewWorkspace(modal)) => modal.path.text().to_owned(),
        _ => unreachable!(),
    };
    state.apply_new_workspace_directory_suggestion(99);
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.pending = true;
    }
    state.apply_new_workspace_directory_suggestion(0);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.path.text() == before.as_str() && modal.pending
    ));
}

#[test]
fn suggestion_selection_clamps_and_scrolls_to_keep_selected_visible() {
    let mut state = directory_state();
    open_modal(&mut state, "/repo");
    let action = poll_request(&mut state);
    let dirs: Vec<String> = (0..12).map(|index| format!("d{index:02}")).collect();
    let refs: Vec<&str> = dirs.iter().map(String::as_str).collect();
    deliver_json(&mut state, &action, entries_payload(&refs));
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.ensure_directory_selection_visible(4);
    }
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_entries.len() == 12 && modal.dir_selected == 0 && modal.dir_scroll == 0
    ));
    for _ in 0..5 {
        state.move_new_workspace_directory_selection(1);
    }
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_selected == 5 && modal.dir_scroll > 0
    ));
    state.move_new_workspace_directory_page(true);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.dir_selected == 10
    ));
    state.move_new_workspace_directory_selection(100);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.dir_selected == 11
    ));
    state.move_new_workspace_directory_selection(-100);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.dir_selected == 0 && modal.dir_scroll == 0
    ));

    // Rendering narrow and short terminals keeps selected row visible and does
    // not overflow hit rows.
    if let Some(Modal::NewWorkspace(modal)) = &mut state.modal {
        modal.dir_selected = 9;
    }
    for (width, height) in [(120, 36), (80, 24), (40, 12), (32, 10)] {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("terminal");
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut state))
            .expect("draw");
    }
}

trait KeyExt {
    fn key(&mut self, code: KeyCode, modifiers: KeyModifiers);
}

impl KeyExt for AppState {
    fn key(&mut self, code: KeyCode, modifiers: KeyModifiers) {
        let _ = crate::ui::input::handle_key(self, KeyEvent::new(code, modifiers));
    }
}

#[test]
fn keyboard_navigation_and_enter_apply_preserve_original_modal_keys() {
    let mut state = directory_state();
    open_modal(&mut state, "/repo/");
    let action = poll_request(&mut state);
    deliver_json(
        &mut state,
        &action,
        entries_payload(&["alpha", "beta", "gamma"]),
    );
    assert_eq!(state.mode, InputMode::Normal);

    // Ctrl+N / Ctrl+P move suggestion selection; Up/Down still cycle fields.
    state.key(KeyCode::Char('n'), KeyModifiers::CONTROL);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.dir_selected == 1
    ));
    state.key(KeyCode::Char('p'), KeyModifiers::CONTROL);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.dir_selected == 0
    ));
    state.key(KeyCode::PageDown, KeyModifiers::NONE);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.dir_selected == 2
    ));
    state.key(KeyCode::Down, KeyModifiers::NONE);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.field == WorkspaceField::Title
    ));
    state.key(KeyCode::Up, KeyModifiers::NONE);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.field == WorkspaceField::Path
    ));

    // Enter applies the selected directory (adds `/`) instead of moving on.
    state.key(KeyCode::Char('n'), KeyModifiers::CONTROL);
    state.key(KeyCode::Enter, KeyModifiers::NONE);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.path.text() == "/repo/gamma/"
                && modal.field == WorkspaceField::Path
                && modal.dir_entries.is_empty()
                && !modal.pending
    ));
    let child = poll_request(&mut state);
    let (_, _, _, params) = request_parts(&child);
    assert_eq!(params["cwd"], "/repo/gamma/");
    assert_eq!(params["query"], "");

    // Tab/Shift+Tab and Esc still work.
    state.key(KeyCode::Tab, KeyModifiers::NONE);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.field == WorkspaceField::Title
    ));
    state.key(KeyCode::BackTab, KeyModifiers::SHIFT);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal)) if modal.field == WorkspaceField::Path
    ));

    // Ctrl+S / Ctrl+Enter / Alt+Enter keep submitting the workspace request.
    for (code, modifiers) in [
        (KeyCode::Char('s'), KeyModifiers::CONTROL),
        (KeyCode::Enter, KeyModifiers::CONTROL),
        (KeyCode::Enter, KeyModifiers::ALT),
    ] {
        let mut submit_state = directory_state();
        open_modal(&mut submit_state, "/repo/");
        let actions =
            crate::ui::input::handle_key(&mut submit_state, KeyEvent::new(code, modifiers));
        assert!(matches!(
            actions.as_slice(),
            [Action::Rpc(RpcRequest { method, params, .. })]
                if method == "workspace.create.request"
                    && params["source"]["path"] == "/repo/"
        ));
        assert!(matches!(
            &submit_state.modal,
            Some(Modal::NewWorkspace(modal)) if modal.pending
        ));
    }
    state.key(KeyCode::Esc, KeyModifiers::NONE);
    assert!(state.modal.is_none());
}

#[test]
fn typing_and_pasting_in_path_reschedule_and_clear_only_on_clear() {
    let mut state = directory_state();
    open_modal(&mut state, "/repo/");
    let action = poll_request(&mut state);
    deliver_json(&mut state, &action, entries_payload(&["src"]));
    // Typing appends and triggers a fresh debounce.
    state.key(KeyCode::Char('s'), KeyModifiers::NONE);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.path.text() == "/repo/s"
                && modal.dir_entries.is_empty()
                && modal.dir_debounce_ticks == Some(1)
    ));
    // Paste goes through the same debounce; Ctrl+U clears suggestions.
    let actions = crate::ui::input::handle_paste(&mut state, "rc/ui");
    assert!(actions.is_empty());
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.path.text() == "/repo/src/ui"
                && modal.dir_entries.is_empty()
    ));
    state.key(KeyCode::Char('u'), KeyModifiers::CONTROL);
    assert!(matches!(
        &state.modal,
        Some(Modal::NewWorkspace(modal))
            if modal.path.text().is_empty()
                && modal.dir_entries.is_empty()
                && modal.dir_debounce_ticks.is_none()
                && !modal.dir_loading
    ));
    assert!(state.poll_new_workspace_directory_suggestions().is_empty());
}
