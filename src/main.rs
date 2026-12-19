mod client;
mod config;
mod online;
mod state;
mod ui;
mod usage;

use std::io::Write;
use std::time::Duration;

use anyhow::Result;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use clap::Parser;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event,
    EventStream, KeyEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures_util::StreamExt;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::time::interval;

use client::{ClientCommand, ClientEvent, Logger};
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
    let (client, mut rx, task) = client::spawn(cfg.url.clone(), cfg.token.clone(), logger.clone());

    let mut state = AppState::new(cfg.url.clone());
    state.online_saved = online::load_saved_entry();
    let terminal = init_terminal()?;
    let mut terminal = terminal;
    let mut guard = TerminalGuard { active: true };

    let result = tui_loop(&mut terminal, &mut state, &client, &mut rx, &logger).await;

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
        EnableBracketedPaste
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
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
}

async fn tui_loop(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    state: &mut AppState,
    client: &client::ClientHandle,
    rx: &mut tokio::sync::mpsc::Receiver<ClientEvent>,
    logger: &Logger,
) -> Result<()> {
    let mut events = EventStream::new();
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

    loop {
        if let Some(account) = &online_account {
            let snapshot = account.snapshot();
            if snapshot.browser_url != synced_login_url {
                synced_login_url = snapshot.browser_url.clone();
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
        } else {
            synced_login_url = None;
        }
        terminal.draw(|frame| ui::draw(frame, state))?;
        if state.should_quit {
            break;
        }

        tokio::select! {
            maybe_event = events.next() => {
                let Some(Ok(event)) = maybe_event else { break; };
                match event {
                    Event::Key(key) if key.kind == KeyEventKind::Press => {
                        let actions = ui::input::handle_key(state, key);
                        for action in actions {
                            if dispatch_action(action, client, &mut online_account).await {
                                state.should_quit = true;
                            }
                        }
                    }
                    Event::Mouse(mouse) => {
                        let actions = ui::input::handle_mouse(state, mouse);
                        for action in actions {
                            dispatch_action(action, client, &mut online_account).await;
                        }
                    }
                    Event::Paste(text) => {
                        let actions = ui::input::handle_paste(state, &text);
                        for action in actions {
                            dispatch_action(action, client, &mut online_account).await;
                        }
                    }
                    Event::Resize(_, _) => {}
                    _ => {}
                }
            }
            maybe_client = rx.recv() => {
                let Some(event) = maybe_client else { break; };
                logger.log(&format!("client event: {event:?}"));
                let actions = state.on_client_event(event);
                for action in actions {
                    if dispatch_action(action, client, &mut online_account).await {
                        state.should_quit = true;
                    }
                }
            }
            _ = tick.tick() => {
                state.animation_tick = state.animation_tick.wrapping_add(1);
            }
        }
    }
    Ok(())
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
async fn dispatch_action(
    action: Action,
    client: &client::ClientHandle,
    online_account: &mut Option<online::Account>,
) -> bool {
    match action {
        Action::Quit => true,
        Action::OnlineLogin { entry, manual } => {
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
            if let Some(account) = online_account.as_ref() {
                account.submit_callback(&url);
            }
            false
        }
        Action::OnlineLogout => {
            if let Some(account) = online_account.take() {
                account.logout();
            }
            false
        }
        Action::CopyText { text } => {
            copy_to_clipboard_osc52(&text);
            false
        }
        Action::Request { method, params } => {
            let _ = client.send(ClientCommand::Request { method, params }).await;
            false
        }
        Action::ReleaseSubscription(id) => {
            let _ = client
                .send(ClientCommand::Request {
                    method: "subscription.release.request".to_owned(),
                    params: serde_json::json!({ "subscriptionId": id }),
                })
                .await;
            false
        }
        Action::SendMessage {
            agent_id,
            text,
            active_turn_behavior,
        } => {
            let message_id = uuid::Uuid::new_v4().to_string();
            let mut params = serde_json::json!({
                "agentId": agent_id,
                "text": text,
                "messageId": message_id,
            });
            if let Some(behavior) = active_turn_behavior {
                params["activeTurnBehavior"] = serde_json::json!(behavior);
            }
            let _ = client
                .send(ClientCommand::Request {
                    method: "agent.message.send.request".to_owned(),
                    params,
                })
                .await;
            false
        }
        Action::CancelAgent { agent_id } => {
            let _ = client
                .send(ClientCommand::Request {
                    method: "agent.cancel.request".to_owned(),
                    params: serde_json::json!({ "agentId": agent_id }),
                })
                .await;
            false
        }
        Action::ArchiveAgent { agent_id } => {
            let _ = client
                .send(ClientCommand::Request {
                    method: "agent.archive.request".to_owned(),
                    params: serde_json::json!({ "agentId": agent_id }),
                })
                .await;
            false
        }
        Action::ArchiveWorkspace { workspace_id } => {
            let _ = client
                .send(ClientCommand::Request {
                    method: "workspace.archive.request".to_owned(),
                    params: serde_json::json!({ "workspaceId": workspace_id }),
                })
                .await;
            false
        }
        Action::SetAgentModel { agent_id, model_id } => {
            let _ = client
                .send(ClientCommand::Request {
                    method: "agent.model.set.request".to_owned(),
                    params: serde_json::json!({
                        "agentId": agent_id,
                        "modelId": model_id,
                    }),
                })
                .await;
            false
        }
        Action::SetAgentThinking {
            agent_id,
            thinking_option_id,
        } => {
            let _ = client
                .send(ClientCommand::Request {
                    method: "agent.thinking.set.request".to_owned(),
                    params: serde_json::json!({
                        "agentId": agent_id,
                        "thinkingOptionId": thinking_option_id,
                    }),
                })
                .await;
            false
        }
        Action::SetAgentMode { agent_id, mode_id } => {
            let _ = client
                .send(ClientCommand::Request {
                    method: "agent.mode.set.request".to_owned(),
                    params: serde_json::json!({
                        "agentId": agent_id,
                        "modeId": mode_id,
                    }),
                })
                .await;
            false
        }
        Action::ResolvePermission {
            agent_id,
            request_id,
            behavior,
            requesting_agent_id,
        } => {
            let mut params = serde_json::json!({
                "agentId": agent_id,
                "requestId": request_id,
                "response": { "behavior": behavior },
            });
            if let Some(requesting) = requesting_agent_id {
                params["requestingAgentId"] = serde_json::Value::String(requesting);
            }
            let _ = client
                .send(ClientCommand::Request {
                    method: "agent.permission.resolve.request".to_owned(),
                    params,
                })
                .await;
            false
        }
        Action::FetchTimeline {
            agent_id,
            allow_cached,
        } => {
            let mut params = serde_json::json!({
                "agentId": agent_id,
                "direction": "tail",
                "limit": 200,
            });
            if allow_cached {
                params["allowCached"] = serde_json::Value::Bool(true);
            }
            let _ = client
                .send(ClientCommand::Request {
                    method: "agent.timeline.get.request".to_owned(),
                    params,
                })
                .await;
            false
        }
        Action::SubscribeTimeline { agent_id } => {
            let _ = client
                .send(ClientCommand::Request {
                    method: "agent.timeline.set_subscription.request".to_owned(),
                    params: serde_json::json!({ "agentIds": [agent_id] }),
                })
                .await;
            false
        }
        Action::FetchProviders => {
            let _ = client
                .send(ClientCommand::Request {
                    method: "provider.available.list.request".to_owned(),
                    params: serde_json::json!({}),
                })
                .await;
            false
        }
        Action::FetchModels { provider } => {
            let _ = client
                .send(ClientCommand::Request {
                    method: "provider.models.list.request".to_owned(),
                    params: serde_json::json!({ "provider": provider }),
                })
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
            let _ = client
                .send(ClientCommand::Request {
                    method: "agent.create.request".to_owned(),
                    params,
                })
                .await;
            false
        }
    }
}
