mod autocomplete;
mod bot;
mod client;
mod command_center;
mod config;
mod file_tab;
mod file_links;
mod fork;
mod git_diff;
mod history;
mod online;
mod question;
mod rewind;
mod schedules;
mod state;
mod task_board;
mod ui;
mod usage;

use std::collections::HashMap;
use std::io::Write;
use std::time::Duration;

use anyhow::Result;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use clap::Parser;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event,
    EventStream, KeyEventKind, KeyboardEnhancementFlags, MouseEvent, MouseEventKind,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures_util::{FutureExt, StreamExt};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::time::interval;

use client::{ClientCommand, ClientEvent, LOCAL_HOST_ID, Logger};
use config::{Cli, resolve_config};
use state::{Action, AppState};

#[tokio::main]
async fn main() -> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let cli = Cli::parse();
    let cfg = resolve_config(&cli)?;
    let logger = Logger::new(cli.log_file.clone());

    if cli.probe {
        let summary = client::probe(&cfg.url, cfg.token.as_deref(), &logger).await?;
        println!("{summary}");
        return Ok(());
    }

    run_tui(cfg, logger).await
}

async fn run_tui(cfg: config::ResolvedConfig, logger: Logger) -> Result<()> {
    let (ev_tx, mut rx) = tokio::sync::mpsc::channel::<ClientEvent>(512);
    let (client, task) = client::spawn_into(
        cfg.url.clone(),
        cfg.token.clone(),
        logger.clone(),
        ev_tx.clone(),
    );

    let mut state = AppState::new(cfg.url.clone());
    state.online_saved = online::load_saved_entry();
    state.command_center_recent = command_center::load_recent();
    let terminal = init_terminal()?;
    let mut terminal = terminal;
    let mut guard = TerminalGuard { active: true };

    let result = tui_loop(&mut terminal, &mut state, &client, &mut rx, &ev_tx, &logger).await;

    guard.active = false;
    restore_terminal();
    task.abort();
    result
}

struct TerminalGuard {
    active: bool,
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        if self.active {
            restore_terminal();
        }
    }
}

fn init_terminal() -> Result<Terminal<CrosstermBackend<std::io::Stdout>>> {
    enable_raw_mode()?;
    let mut stdout = std::io::stdout();
    execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste,
        PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
    )?;
    let backend = CrosstermBackend::new(stdout);
    let terminal = Terminal::new(backend)?;
    Ok(terminal)
}

fn restore_terminal() {
    let _ = disable_raw_mode();
    let mut stdout = std::io::stdout();
    let _ = execute!(
        stdout,
        PopKeyboardEnhancementFlags,
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
}

fn reenter_terminal(terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>) {
    let _ = enable_raw_mode();
    let mut stdout = std::io::stdout();
    let _ = execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste,
        PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
    );
    let _ = terminal.clear();
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ExternalEditorRequest {
    tab_id: String,
    path: std::path::PathBuf,
    line: Option<usize>,
}

fn suspend_and_run_editor<C, S, R, E>(
    ctx: &mut C,
    req: &ExternalEditorRequest,
    suspend: S,
    resume: R,
    exec: E,
) -> std::result::Result<(), String>
where
    S: FnOnce(&mut C),
    R: FnOnce(&mut C),
    E: FnOnce(&std::path::Path, Option<usize>) -> std::result::Result<(), String>,
{
    suspend(ctx);
    let outcome = exec(&req.path, req.line);
    resume(ctx);
    outcome
}

fn spawn_external_editor(
    path: &std::path::Path,
    line: Option<usize>,
) -> std::result::Result<(), String> {
    let Some((program, base_args)) = file_tab::resolve_editor_command(
        |key| std::env::var(key).ok(),
        file_tab::binary_exists_on_path,
    ) else {
        return Err(
            "未找到可用的外部编辑器（请设置 $VISUAL/$EDITOR 或安装 nvim/vim/vi）".to_owned(),
        );
    };
    let args = file_tab::build_editor_args(&program, &base_args, path, line);
    let status = std::process::Command::new(&program)
        .args(&args)
        .status()
        .map_err(|err| format!("启动编辑器 {program} 失败: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        let code = status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "signal".to_owned());
        Err(format!("编辑器 {program} 非零退出 (code: {code})"))
    }
}

/// Spawn RPC clients for online sibling hosts missing from `remotes` and
/// abort those whose host left the online snapshot.
fn sync_remote_clients(
    account: &online::Account,
    state: &mut AppState,
    remotes: &mut HashMap<String, (client::ClientHandle, tokio::task::JoinHandle<()>)>,
    ev_tx: &tokio::sync::mpsc::Sender<ClientEvent>,
    logger: &Logger,
) {
    let mut desired: Vec<(String, String)> = Vec::new();
    for host in &state.online.hosts {
        if !host.online() {
            continue;
        }
        let Some(node_id) = host.node_id.as_deref().filter(|id| !id.is_empty()) else {
            continue;
        };
        if state.online.own_node.as_deref() == Some(node_id) {
            continue;
        }
        // The local daemon's own online entry would duplicate the direct
        // connection's lists; dedupe by server_id.
        if !state.local_server_id.is_empty()
            && host.server_id.as_deref() == Some(state.local_server_id.as_str())
        {
            continue;
        }
        desired.push((node_id.to_owned(), host.label()));
    }
    remotes.retain(|id, (_, task)| {
        if desired.iter().any(|(node_id, _)| node_id == id) {
            true
        } else {
            task.abort();
            // Aborting kills the task without a Disconnected event; drop
            // its records here so no stale duplicates linger.
            state.remove_host_records(id);
            false
        }
    });
    for (node_id, label) in desired {
        let std::collections::hash_map::Entry::Vacant(vacant) = remotes.entry(node_id.clone())
        else {
            continue;
        };
        let (handle, task) = client::spawn_remote(
            account.clone(),
            node_id.clone(),
            node_id,
            label,
            logger.clone(),
            ev_tx.clone(),
        );
        vacant.insert((handle, task));
    }
}

/// Snapshot the online account, sync the login URL file and spawn/abort remote
/// host clients. Called on startup, timer ticks and online-related actions —
/// never on pure mouse-move events.
fn sync_online_state(
    online_account: &Option<online::Account>,
    state: &mut AppState,
    remotes: &mut HashMap<String, (client::ClientHandle, tokio::task::JoinHandle<()>)>,
    synced_login_url: &mut Option<String>,
    ev_tx: &tokio::sync::mpsc::Sender<ClientEvent>,
    logger: &Logger,
) {
    if let Some(account) = online_account {
        let snapshot = account.snapshot();
        if snapshot.browser_url != *synced_login_url {
            *synced_login_url = snapshot.browser_url.clone();
            if let Some(url) = snapshot.browser_url.as_deref() {
                // OSC 52 copy is best-effort (tmux/terminal may truncate
                // the long URL); the on-disk copy stays retrievable via
                // `ssh <host> 'cat ~/.config/ait-tui/login-url.txt'`.
                online::save_login_url(url);
                copy_to_clipboard_osc52(url);
                state.status_message =
                    "Login URL ready (Ctrl+Y copies; full copy in ~/.config/ait-tui/login-url.txt)"
                        .to_owned();
            } else {
                online::clear_login_url();
            }
        }
        state.apply_online_snapshot(snapshot);
        sync_remote_clients(account, state, remotes, ev_tx, logger);
    } else {
        *synced_login_url = None;
        for (_, (_, task)) in remotes.drain() {
            task.abort();
        }
    }
}

/// Apply a mouse event and decide whether it requires a repaint. Passive
/// move/up/drag events only repaint when the hovered target actually changed.
fn apply_mouse(state: &mut AppState, mouse: MouseEvent) -> (Vec<Action>, bool) {
    let kind = mouse.kind;
    let previous_hover = state.hover_target.clone();
    let actions = ui::input::handle_mouse(state, mouse);
    let hover_changed = state.hover_target != previous_hover;
    let redraw = ui::input::mouse_event_needs_redraw(kind, &actions, hover_changed);
    (actions, redraw)
}

async fn tui_loop(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    state: &mut AppState,
    client: &client::ClientHandle,
    rx: &mut tokio::sync::mpsc::Receiver<ClientEvent>,
    ev_tx: &tokio::sync::mpsc::Sender<ClientEvent>,
    logger: &Logger,
) -> Result<()> {
    let mut events: Option<EventStream> = Some(EventStream::new());
    let mut tick = interval(Duration::from_millis(120));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Auto-resume a persisted online session so re-entering the TUI stays
    // signed in; absent/expired sessions simply start signed out.
    let mut online_account: Option<online::Account> =
        online::load_stored_session().map(online::Account::resume);
    // A login URL file left by a previous process is stale (its sign-in is
    // dead); drop it so it can never be pasted by mistake.
    online::clear_login_url();
    let mut synced_login_url: Option<String> = None;
    // Remote host clients keyed by Hub node id, spawned for every online
    // sibling host and aborted when it leaves the online snapshot.
    let mut remotes: HashMap<String, (client::ClientHandle, tokio::task::JoinHandle<()>)> =
        HashMap::new();
    let mut needs_redraw = true;
    let mut pending_event: Option<Event> = None;
    let mut pending_editor: Option<ExternalEditorRequest> = None;

    sync_online_state(
        &online_account,
        state,
        &mut remotes,
        &mut synced_login_url,
        ev_tx,
        logger,
    );

    loop {
        if let Some(req) = pending_editor.take() {
            let mut ctx = (&mut events, &mut *terminal);
            let outcome = suspend_and_run_editor(
                &mut ctx,
                &req,
                |(ev, _)| {
                    **ev = None;
                    restore_terminal();
                },
                |(ev, term)| {
                    reenter_terminal(term);
                    **ev = Some(EventStream::new());
                },
                spawn_external_editor,
            );
            match outcome {
                Ok(()) => {
                    state.status_message = "编辑器已退出，正在刷新文件…".to_owned();
                }
                Err(err) => {
                    state.status_message = err;
                }
            }
            let refresh = state.refresh_file_tab(&req.tab_id);
            let mut online_changed = false;
            let mut ignored_editor = None;
            let _ = run_actions(
                refresh,
                state,
                client,
                &remotes,
                &mut online_account,
                &mut online_changed,
                &mut ignored_editor,
            )
            .await;
            needs_redraw = true;
        }
        if needs_redraw {
            let hover_before = state.hover_target.clone();
            terminal.draw(|frame| ui::draw(frame, state))?;
            // `draw` refreshes hover against the freshly built layout; if that
            // changed the target, repaint once more with the new highlight.
            needs_redraw = state.hover_target != hover_before;
        }
        if state.should_quit {
            break;
        }

        let event = if let Some(event) = pending_event.take() {
            event
        } else {
            let event_stream = events.as_mut().expect("event stream active");
            tokio::select! {
                maybe_event = event_stream.next() => {
                    let Some(Ok(event)) = maybe_event else { break; };
                    event
                }
                maybe_client = rx.recv() => {
                    let Some(event) = maybe_client else { break; };
                    logger.log(&format!("client event: {}", client::summarize_client_event(&event)));
                    let actions = state.on_client_event(event);
                    let mut online_changed = false;
                    let quit = run_actions(
                        actions,
                        state,
                        client,
                        &remotes,
                        &mut online_account,
                        &mut online_changed,
                        &mut pending_editor,
                    ).await;
                    if online_changed {
                        sync_online_state(
                            &online_account,
                            state,
                            &mut remotes,
                            &mut synced_login_url,
                            ev_tx,
                            logger,
                        );
                    }
                    needs_redraw = true;
                    if quit {
                        state.should_quit = true;
                    }
                    continue;
                }
                _ = tick.tick() => {
                    state.animation_tick = state.animation_tick.wrapping_add(1);
                    state.poll_share_file();
                    state.poll_question_timeout();
                    state.poll_permission_detail_timeout();
                    sync_online_state(
                        &online_account,
                        state,
                        &mut remotes,
                        &mut synced_login_url,
                        ev_tx,
                        logger,
                    );
                    let mut actions = state.poll_bot();
                    actions.extend(state.poll_usage());
                    actions.extend(state.poll_command_center());
                    actions.extend(state.poll_composer_autocomplete());
                    let mut online_changed = false;
                    let quit = run_actions(
                        actions,
                        state,
                        client,
                        &remotes,
                        &mut online_account,
                        &mut online_changed,
                        &mut pending_editor,
                    ).await;
                    if online_changed {
                        sync_online_state(
                            &online_account,
                            state,
                            &mut remotes,
                            &mut synced_login_url,
                            ev_tx,
                            logger,
                        );
                    }
                    needs_redraw = true;
                    if quit {
                        state.should_quit = true;
                    }
                    continue;
                }
            }
        };

        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                let actions = ui::input::handle_key(state, key);
                let mut online_changed = false;
                let quit = run_actions(
                    actions,
                    state,
                    client,
                    &remotes,
                    &mut online_account,
                    &mut online_changed,
                    &mut pending_editor,
                )
                .await;
                if online_changed {
                    sync_online_state(
                        &online_account,
                        state,
                        &mut remotes,
                        &mut synced_login_url,
                        ev_tx,
                        logger,
                    );
                }
                needs_redraw = true;
                if quit {
                    state.should_quit = true;
                }
            }
            Event::Mouse(mut mouse) => {
                if mouse.kind == MouseEventKind::Moved
                    && let Some(event_stream) = events.as_mut()
                {
                    // Coalesce consecutive queued moves into the last position;
                    // keep the first non-move event for the next loop pass.
                    loop {
                        match event_stream.next().now_or_never() {
                            Some(Some(Ok(Event::Mouse(next))))
                                if next.kind == MouseEventKind::Moved =>
                            {
                                mouse = next;
                            }
                            Some(Some(Ok(other))) => {
                                pending_event = Some(other);
                                break;
                            }
                            Some(Some(Err(_))) | Some(None) => break,
                            None => break,
                        }
                    }
                }
                let (actions, redraw) = apply_mouse(state, mouse);
                let mut online_changed = false;
                let quit = run_actions(
                    actions,
                    state,
                    client,
                    &remotes,
                    &mut online_account,
                    &mut online_changed,
                    &mut pending_editor,
                )
                .await;
                if online_changed {
                    sync_online_state(
                        &online_account,
                        state,
                        &mut remotes,
                        &mut synced_login_url,
                        ev_tx,
                        logger,
                    );
                }
                if redraw || online_changed {
                    needs_redraw = true;
                }
                if quit {
                    state.should_quit = true;
                }
            }
            Event::Paste(text) => {
                let actions = ui::input::handle_paste(state, &text);
                let mut online_changed = false;
                let quit = run_actions(
                    actions,
                    state,
                    client,
                    &remotes,
                    &mut online_account,
                    &mut online_changed,
                    &mut pending_editor,
                )
                .await;
                if online_changed {
                    sync_online_state(
                        &online_account,
                        state,
                        &mut remotes,
                        &mut synced_login_url,
                        ev_tx,
                        logger,
                    );
                }
                needs_redraw = true;
                if quit {
                    state.should_quit = true;
                }
            }
            Event::Resize(_, _) => {
                needs_redraw = true;
            }
            _ => {}
        }
    }
    for (_, (_, task)) in remotes.drain() {
        task.abort();
    }
    Ok(())
}

async fn run_actions(
    actions: Vec<Action>,
    state: &mut AppState,
    client: &client::ClientHandle,
    remotes: &Remotes,
    online_account: &mut Option<online::Account>,
    online_changed: &mut bool,
    pending_editor: &mut Option<ExternalEditorRequest>,
) -> bool {
    for action in actions {
        if dispatch_action(
            action,
            state,
            client,
            remotes,
            online_account,
            online_changed,
            pending_editor,
        )
        .await
        {
            return true;
        }
    }
    false
}

/// Copy through the terminal's OSC 52 clipboard channel, including through tmux when enabled.
fn copy_to_clipboard_osc52(text: &str) {
    if text.is_empty() {
        return;
    }
    let encoded = BASE64.encode(text);
    let mut stdout = std::io::stdout();
    let _ = write!(stdout, "\x1b]52;c;{encoded}\x07");
    let _ = stdout.flush();
}

/// Execute one UI action against the daemon client. Returns true when the UI should quit.
type Remotes = HashMap<String, (client::ClientHandle, tokio::task::JoinHandle<()>)>;

fn handle_for_host(
    client: &client::ClientHandle,
    remotes: &Remotes,
    host_id: &str,
) -> Option<client::ClientHandle> {
    if host_id == LOCAL_HOST_ID {
        Some(client.clone())
    } else {
        remotes.get(host_id).map(|(handle, _)| handle.clone())
    }
}

/// Send one request to the client owning `host_id`; when that host is not
/// connected, notify state so pending UI callbacks are unlocked.
async fn send_request_to(
    state: &mut AppState,
    client: &client::ClientHandle,
    remotes: &Remotes,
    host_id: &str,
    method: String,
    params: serde_json::Value,
) {
    let connected = if host_id == LOCAL_HOST_ID {
        state.connection.is_connected()
    } else {
        remotes.contains_key(host_id)
    };
    let Some(handle) = connected
        .then(|| handle_for_host(client, remotes, host_id))
        .flatten()
    else {
        state.on_request_send_failed(host_id, &method, &params);
        return;
    };
    let request_id = uuid::Uuid::new_v4().to_string();
    state.register_request(host_id, &request_id, &method, &params);
    if let Err(error) = handle
        .send(ClientCommand::Request {
            request_id: request_id.clone(),
            method: method.clone(),
            params,
        })
        .await
    {
        state.take_pending_request(&request_id);
        state.on_request_send_failed(host_id, &method, &serde_json::Value::Null);
        state.status_message = format!("Send request failed: {error}");
    }
}

fn permission_resolve_params(
    agent_id: &str,
    request_id: &str,
    behavior: &str,
    selected_action_id: Option<&str>,
    requesting_agent_id: Option<&str>,
    updated_input: Option<&serde_json::Value>,
    message: Option<&str>,
) -> serde_json::Value {
    let mut response = serde_json::json!({ "behavior": behavior });
    if let Some(selected) = selected_action_id {
        response["selectedActionId"] = serde_json::Value::String(selected.to_owned());
    }
    if let Some(updated_input) = updated_input {
        response["updatedInput"] = updated_input.clone();
    }
    if let Some(message) = message {
        response["message"] = serde_json::Value::String(message.to_owned());
    }
    let mut params = serde_json::json!({
        "agentId": agent_id,
        "requestId": request_id,
        "response": response,
    });
    if let Some(requesting) = requesting_agent_id {
        params["requestingAgentId"] = serde_json::Value::String(requesting.to_owned());
    }
    params
}

async fn dispatch_action(
    action: Action,
    state: &mut AppState,
    client: &client::ClientHandle,
    remotes: &Remotes,
    online_account: &mut Option<online::Account>,
    online_changed: &mut bool,
    pending_editor: &mut Option<ExternalEditorRequest>,
) -> bool {
    match action {
        Action::Quit => true,
        Action::OnlineLogin { entry, manual } => {
            *online_changed = true;
            if let Some(previous) = online_account.take() {
                previous.logout();
            }
            match &entry {
                online::Entry::Auto => online::save_saved_entry("auto", None),
                online::Entry::Cn => online::save_saved_entry("cn", None),
                online::Entry::Global => online::save_saved_entry("global", None),
                online::Entry::Custom(center) => {
                    online::save_saved_entry("custom", Some(center));
                }
            }
            let mode = if manual {
                online::LoginMode::Manual
            } else {
                online::LoginMode::Local
            };
            *online_account = Some(online::Account::login(
                entry,
                online::installation_id(),
                mode,
            ));
            false
        }
        Action::OnlineCallback { url } => {
            *online_changed = true;
            if let Some(account) = online_account.as_ref() {
                account.submit_callback(&url);
            }
            false
        }
        Action::OnlineLogout => {
            *online_changed = true;
            if let Some(account) = online_account.take() {
                account.logout();
            }
            false
        }
        Action::CopyText { text } => {
            copy_to_clipboard_osc52(&text);
            false
        }
        Action::OpenExternalEditor { tab_id, path, line } => {
            *pending_editor = Some(ExternalEditorRequest { tab_id, path, line });
            false
        }
        Action::Request { method, params } => {
            send_request_to(state, client, remotes, LOCAL_HOST_ID, method, params).await;
            false
        }
        Action::RequestTo {
            host_id,
            method,
            params,
        } => {
            send_request_to(state, client, remotes, &host_id, method, params).await;
            false
        }
        Action::ReleaseSubscription(id) => {
            send_request_to(
                state,
                client,
                remotes,
                LOCAL_HOST_ID,
                "subscription.release.request".to_owned(),
                serde_json::json!({ "subscriptionId": id }),
            )
            .await;
            false
        }
        Action::SendMessage {
            agent_id,
            text,
            active_turn_behavior,
            images,
            attachments,
        } => {
            let host_id = state.host_for_agent(&agent_id);
            let message_id = uuid::Uuid::new_v4().to_string();
            let mut params = serde_json::json!({
                "agentId": agent_id,
                "text": text,
                "messageId": message_id,
            });
            if let Some(behavior) = active_turn_behavior {
                params["activeTurnBehavior"] = serde_json::json!(behavior);
            }
            if !images.is_empty() {
                params["images"] = serde_json::json!(images);
            }
            if !attachments.is_empty() {
                params["attachments"] = serde_json::json!(attachments);
            }
            send_request_to(
                state,
                client,
                remotes,
                &host_id,
                "agent.message.send.request".to_owned(),
                params,
            )
            .await;
            false
        }
        Action::UploadFile {
            request_id,
            params,
            path,
        } => {
            state.register_request(LOCAL_HOST_ID, &request_id, "file.upload.request", &params);
            let _ = client
                .send(ClientCommand::Upload {
                    request_id,
                    params,
                    path,
                })
                .await;
            false
        }
        Action::CancelAgent { agent_id, host_id } => {
            send_request_to(
                state,
                client,
                remotes,
                &host_id,
                "agent.cancel.request".to_owned(),
                serde_json::json!({ "agentId": agent_id }),
            )
            .await;
            false
        }
        Action::ArchiveAgent { agent_id, host_id } => {
            send_request_to(
                state,
                client,
                remotes,
                &host_id,
                "agent.archive.request".to_owned(),
                serde_json::json!({ "agentId": agent_id }),
            )
            .await;
            false
        }
        Action::ArchiveWorkspace { workspace_id } => {
            let host_id = state.host_for_workspace(&workspace_id);
            send_request_to(
                state,
                client,
                remotes,
                &host_id,
                "workspace.archive.request".to_owned(),
                serde_json::json!({ "workspaceId": workspace_id }),
            )
            .await;
            false
        }
        Action::RewindAgent {
            agent_id,
            host_id,
            message_id,
            mode,
        } => {
            send_request_to(
                state,
                client,
                remotes,
                &host_id,
                rewind::AGENT_REWIND_METHOD.to_owned(),
                rewind::build_rewind_params(&agent_id, &message_id, mode),
            )
            .await;
            false
        }
        Action::SetAgentModel { agent_id, model_id } => {
            let host_id = state.host_for_agent(&agent_id);
            send_request_to(
                state,
                client,
                remotes,
                &host_id,
                "agent.model.set.request".to_owned(),
                serde_json::json!({
                    "agentId": agent_id,
                    "modelId": model_id,
                }),
            )
            .await;
            false
        }
        Action::SetAgentThinking {
            agent_id,
            thinking_option_id,
        } => {
            let host_id = state.host_for_agent(&agent_id);
            send_request_to(
                state,
                client,
                remotes,
                &host_id,
                "agent.thinking.set.request".to_owned(),
                serde_json::json!({
                    "agentId": agent_id,
                    "thinkingOptionId": thinking_option_id,
                }),
            )
            .await;
            false
        }
        Action::SetAgentMode { agent_id, mode_id } => {
            let host_id = state.host_for_agent(&agent_id);
            send_request_to(
                state,
                client,
                remotes,
                &host_id,
                "agent.mode.set.request".to_owned(),
                serde_json::json!({
                    "agentId": agent_id,
                    "modeId": mode_id,
                }),
            )
            .await;
            false
        }
        Action::ResolvePermission {
            agent_id,
            host_id,
            request_id,
            behavior,
            selected_action_id,
            requesting_agent_id,
            updated_input,
            message,
        } => {
            let params = permission_resolve_params(
                &agent_id,
                &request_id,
                &behavior,
                selected_action_id.as_deref(),
                requesting_agent_id.as_deref(),
                updated_input.as_ref(),
                message.as_deref(),
            );
            send_request_to(
                state,
                client,
                remotes,
                &host_id,
                "agent.permission.resolve.request".to_owned(),
                params,
            )
            .await;
            false
        }
        Action::FetchTimeline {
            agent_id,
            allow_cached,
        } => {
            let host_id = state.host_for_agent(&agent_id);
            let mut params = serde_json::json!({
                "agentId": agent_id,
                "direction": "tail",
                "limit": 200,
            });
            if allow_cached {
                params["allowCached"] = serde_json::Value::Bool(true);
            }
            send_request_to(
                state,
                client,
                remotes,
                &host_id,
                "agent.timeline.get.request".to_owned(),
                params,
            )
            .await;
            false
        }
        Action::SubscribeTimeline { agent_id } => {
            let host_id = state.host_for_agent(&agent_id);
            send_request_to(
                state,
                client,
                remotes,
                &host_id,
                "agent.timeline.set_subscription.request".to_owned(),
                serde_json::json!({ "agentIds": [agent_id] }),
            )
            .await;
            false
        }
        Action::FetchProviders => {
            send_request_to(
                state,
                client,
                remotes,
                LOCAL_HOST_ID,
                "provider.available.list.request".to_owned(),
                serde_json::json!({}),
            )
            .await;
            false
        }
        Action::FetchModels { provider } => {
            send_request_to(
                state,
                client,
                remotes,
                LOCAL_HOST_ID,
                "provider.models.list.request".to_owned(),
                serde_json::json!({ "provider": provider }),
            )
            .await;
            false
        }
        Action::CreateAgent {
            provider,
            model,
            prompt,
            workspace_id,
            cwd,
        } => {
            let mut config = serde_json::json!({ "provider": provider, "cwd": cwd });
            if let Some(model) = model.filter(|m| !m.trim().is_empty()) {
                config["model"] = serde_json::Value::String(model);
            }
            let mut params = serde_json::json!({
                "config": config,
                "idempotencyKey": uuid::Uuid::new_v4().to_string(),
            });
            if let Some(workspace_id) = workspace_id {
                params["workspaceId"] = serde_json::Value::String(workspace_id);
            }
            if !prompt.trim().is_empty() {
                params["initialPrompt"] = serde_json::Value::String(prompt);
                params["clientMessageId"] =
                    serde_json::Value::String(uuid::Uuid::new_v4().to_string());
            }
            send_request_to(
                state,
                client,
                remotes,
                LOCAL_HOST_ID,
                "agent.create.request".to_owned(),
                params,
            )
            .await;
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyModifiers, MouseButton};
    use ratatui::layout::Rect;

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn mouse_move_inside_same_target_does_not_request_redraw() {
        let mut state = AppState::new("ws://example.invalid".to_owned());
        state.layout.click_targets = vec![state::ClickTarget {
            kind: state::ClickKind::Composer,
            rect: Rect::new(1, 1, 10, 3),
        }];

        let (_, redraw) = apply_mouse(&mut state, mouse(MouseEventKind::Moved, 2, 2));
        assert!(redraw, "entering a hover target must redraw");
        assert_eq!(state.hover_target, Some(state::ClickKind::Composer));

        let (_, redraw) = apply_mouse(&mut state, mouse(MouseEventKind::Moved, 5, 2));
        assert!(!redraw, "moving within the same target must not redraw");
        assert_eq!(state.hover_target, Some(state::ClickKind::Composer));

        let (_, redraw) = apply_mouse(&mut state, mouse(MouseEventKind::Moved, 50, 20));
        assert!(redraw, "leaving a hover target must redraw");
        assert_eq!(state.hover_target, None);

        let (_, redraw) = apply_mouse(&mut state, mouse(MouseEventKind::Moved, 60, 20));
        assert!(!redraw, "moving with no hover target must not redraw");

        // Plain timeline entries stay clickable but never become hover targets.
        state.layout.click_targets = vec![state::ClickTarget {
            kind: state::ClickKind::TimelineEntry {
                index: 0,
                is_tool: false,
            },
            rect: Rect::new(1, 1, 10, 3),
        }];
        let (_, redraw) = apply_mouse(&mut state, mouse(MouseEventKind::Moved, 2, 2));
        assert!(!redraw);
        assert_eq!(state.hover_target, None);

        // Active clicks always redraw even without actions.
        let (_, redraw) = apply_mouse(
            &mut state,
            mouse(MouseEventKind::Down(MouseButton::Left), 2, 2),
        );
        assert!(redraw);
    }

    #[test]
    fn permission_resolve_params_include_selected_action_when_present() {
        let with_action = permission_resolve_params(
            "a1",
            "perm-1",
            "allow",
            Some("implement"),
            Some("child-1"),
            None,
            None,
        );
        assert_eq!(with_action["response"]["behavior"], "allow");
        assert_eq!(with_action["response"]["selectedActionId"], "implement");
        assert_eq!(with_action["requestingAgentId"], "child-1");
        assert!(with_action["response"].get("updatedInput").is_none());
        assert!(with_action["response"].get("message").is_none());

        let fallback = permission_resolve_params("a1", "perm-2", "deny", None, None, None, None);
        assert_eq!(
            fallback["response"],
            serde_json::json!({"behavior": "deny"})
        );
        assert!(fallback.get("requestingAgentId").is_none());

        let question_submit = permission_resolve_params(
            "owner-1",
            "q-1",
            "allow",
            None,
            Some("child-1"),
            Some(&serde_json::json!({"answers": {"Color": "Blue"}})),
            None,
        );
        assert_eq!(question_submit["agentId"], "owner-1");
        assert_eq!(question_submit["requestingAgentId"], "child-1");
        assert_eq!(
            question_submit["response"],
            serde_json::json!({
                "behavior": "allow",
                "updatedInput": {"answers": {"Color": "Blue"}}
            })
        );

        let question_dismiss = permission_resolve_params(
            "a1",
            "q-2",
            "deny",
            None,
            None,
            None,
            Some("Dismissed by user"),
        );
        assert_eq!(
            question_dismiss["response"],
            serde_json::json!({
                "behavior": "deny",
                "message": "Dismissed by user"
            })
        );
    }

    #[test]
    fn suspend_and_run_editor_always_resumes_on_success_and_error() {
        let req = ExternalEditorRequest {
            tab_id: "file-tab:ws_1:a.rs".to_owned(),
            path: std::path::PathBuf::from("/repo/a.rs"),
            line: Some(12),
        };
        let mut events_log: Vec<&str> = Vec::new();
        let ok = suspend_and_run_editor(
            &mut events_log,
            &req,
            |log| log.push("suspend"),
            |log| log.push("resume"),
            |path, line| {
                assert_eq!(path, std::path::Path::new("/repo/a.rs"));
                assert_eq!(line, Some(12));
                Ok(())
            },
        );
        assert!(ok.is_ok());
        assert_eq!(events_log, vec!["suspend", "resume"]);

        let mut err_log: Vec<&str> = Vec::new();
        let err = suspend_and_run_editor(
            &mut err_log,
            &req,
            |log| log.push("suspend"),
            |log| log.push("resume"),
            |_, _| Err("spawn failed".to_owned()),
        );
        assert_eq!(err.err().as_deref(), Some("spawn failed"));
        assert_eq!(err_log, vec!["suspend", "resume"]);
    }
}
