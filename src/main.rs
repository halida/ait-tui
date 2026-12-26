mod autocomplete;
mod bot;
mod client;
mod clipboard;
mod command_center;
mod config;
mod file_tab;
mod file_links;
mod fork;
mod git_diff;
mod history;
mod keyboard;
mod model_catalog_cache;
mod notify;
mod online;
#[cfg(test)]
mod perf_tests;
mod question;
mod quota;
mod rewind;
mod schedules;
mod settings;
mod side_questions;
mod state;
mod task_board;
mod ui;
mod usage;

use std::collections::HashMap;
use std::future::Future;
use std::io::Write;
use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Parser;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event,
    EventStream, KeyEventKind, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures_util::{FutureExt, StreamExt};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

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
    state.init_user_settings_from_default_path();
    state.online_saved = online::load_saved_entry();
    state.command_center_recent = command_center::load_recent();
    if let Some(path) = model_catalog_cache::default_model_catalog_cache_path() {
        state.init_model_catalog_cache(path);
    }
    let keyboard = keyboard::detect();
    let terminal = init_terminal(keyboard)?;
    let mut terminal = terminal;
    let mut guard = TerminalGuard {
        active: true,
        keyboard,
    };

    let result = tui_loop(
        &mut terminal,
        &mut state,
        &client,
        &mut rx,
        &ev_tx,
        &logger,
        keyboard,
    )
    .await;

    guard.active = false;
    restore_terminal(keyboard);
    task.abort();
    result
}

struct TerminalGuard {
    active: bool,
    keyboard: keyboard::KeyboardProtocol,
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        if self.active {
            restore_terminal(self.keyboard);
        }
    }
}

fn init_terminal(
    keyboard: keyboard::KeyboardProtocol,
) -> Result<Terminal<CrosstermBackend<std::io::Stdout>>> {
    enable_raw_mode()?;
    let mut stdout = std::io::stdout();
    execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )?;
    keyboard.write_enable(&mut stdout)?;
    let backend = CrosstermBackend::new(stdout);
    let terminal = Terminal::new(backend)?;
    Ok(terminal)
}

fn restore_terminal(keyboard: keyboard::KeyboardProtocol) {
    let _ = disable_raw_mode();
    let mut stdout = std::io::stdout();
    let _ = keyboard.write_disable(&mut stdout);
    let _ = execute!(
        stdout,
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
}

fn reenter_terminal(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    keyboard: keyboard::KeyboardProtocol,
) {
    let _ = enable_raw_mode();
    let mut stdout = std::io::stdout();
    let _ = execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    );
    let _ = keyboard.write_enable(&mut stdout);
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
                // Clipboard copy is best-effort (tmux/terminal may truncate
                // the long URL); the on-disk copy stays retrievable via
                // `ssh <host> 'cat ~/.config/ait-tui/login-url.txt'`.
                online::save_login_url(url);
                let copy = clipboard::copy_text(url);
                state.status_message = if copy.is_ok() {
                    "Login URL ready (Ctrl+Y copies; full copy in ~/.config/ait-tui/login-url.txt)"
                        .to_owned()
                } else {
                    format!(
                        "{} | full copy in ~/.config/ait-tui/login-url.txt",
                        clipboard::failure_message(&copy, clipboard::in_tmux())
                    )
                };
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

/// Pure redraw gate used by the 120ms tick branch: redraw only when something
/// visible is animating, a poll changed visible state, an action was emitted,
/// or the online snapshot changed.
fn tick_needs_redraw(
    has_active_animation: bool,
    poll_changed: bool,
    has_actions: bool,
    online_changed: bool,
) -> bool {
    has_active_animation || poll_changed || has_actions || online_changed
}

/// Rebind the watch receiver after `online_account` is created, replaced or
/// cleared, marking the current snapshot as already observed.
fn subscribe_online_account(
    online_account: &Option<online::Account>,
    online_rx: &mut Option<tokio::sync::watch::Receiver<online::Snapshot>>,
    online_snapshot: &mut Option<online::Snapshot>,
) {
    match online_account {
        Some(account) => {
            let mut rx = account.subscribe();
            let snapshot = rx.borrow_and_update().clone();
            *online_rx = Some(rx);
            *online_snapshot = Some(snapshot);
        }
        None => {
            *online_rx = None;
            *online_snapshot = None;
        }
    }
}

/// Maximum number of queued server events applied before yielding to the
/// renderer/input path. Together with `CLIENT_EVENT_BATCH_BUDGET` this keeps
/// per-iteration work bounded.
const CLIENT_EVENT_BATCH_MAX: usize = 64;
/// Wall-clock budget for draining queued server events in one pass.
const CLIENT_EVENT_BATCH_BUDGET: Duration = Duration::from_millis(4);
/// Minimum interval between coalesced streaming redraws. Keyboard/mouse and
/// other interactive state changes still request an immediate repaint.
const STREAM_DRAW_COALESCE: Duration = Duration::from_millis(16);
/// Background poll/animation tick interval.
const TICK_INTERVAL: Duration = Duration::from_millis(120);
/// After this many consecutive terminal input events, the next wait gives
/// other ready sources (deadline/online/server channel) priority once.
const MAX_CONSECUTIVE_INPUT: usize = 8;

/// Bounded queue-drain budget for server events. Events are taken FIFO from
/// the channel and any left over stay queued for the next iteration.
#[derive(Debug)]
struct EventBatchBudget {
    max_events: usize,
    budget: Duration,
    started: Instant,
    count: usize,
}

impl EventBatchBudget {
    fn new(max_events: usize, budget: Duration, started: Instant) -> Self {
        Self {
            max_events,
            budget,
            started,
            count: 0,
        }
    }

    fn record(&mut self) {
        self.count += 1;
    }

    fn can_take(&self, now: Instant) -> bool {
        self.count < self.max_events && now.saturating_duration_since(self.started) < self.budget
    }
}

/// Coalescing redraw scheduler. Interactive updates request an immediate
/// deadline; streaming server events are delayed to at most one draw per
/// `STREAM_DRAW_COALESCE` window relative to the last draw.
#[derive(Debug)]
struct RedrawScheduler {
    dirty: bool,
    deadline: Option<Instant>,
    last_draw: Option<Instant>,
}

impl RedrawScheduler {
    fn new(now: Instant) -> Self {
        Self {
            dirty: true,
            deadline: Some(now),
            last_draw: None,
        }
    }

    fn request(&mut self, now: Instant, immediate: bool, coalesce: Duration) {
        let candidate = if immediate {
            now
        } else {
            match self.last_draw {
                Some(last_draw) => (last_draw + coalesce).max(now),
                None => now,
            }
        };
        let deadline = if self.dirty {
            self.deadline
                .map_or(candidate, |existing| existing.min(candidate))
        } else {
            candidate
        };
        self.dirty = true;
        self.deadline = Some(deadline);
    }

    fn take_due(&mut self, now: Instant) -> bool {
        if self.dirty && self.deadline.is_some_and(|deadline| deadline <= now) {
            self.dirty = false;
            self.deadline = None;
            self.last_draw = Some(now);
            true
        } else {
            false
        }
    }

    fn deadline(&self) -> Option<Instant> {
        self.dirty.then_some(self.deadline).flatten()
    }
}

async fn wait_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => {
            tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await;
        }
        None => std::future::pending::<()>().await,
    }
}

/// Tracks consecutive terminal input handling so sustained input cannot
/// starve server events, online updates or due draw/tick deadlines.
#[derive(Debug, Default)]
struct InputFairness {
    streak: usize,
}

impl InputFairness {
    fn input_first(&self) -> bool {
        self.streak < MAX_CONSECUTIVE_INPUT
    }

    fn on_input(&mut self) {
        self.streak = self.streak.saturating_add(1);
    }

    fn on_other(&mut self) {
        self.streak = 0;
    }
}

enum Wake<T> {
    Input(Option<T>),
    Deadline,
    Online(Result<(), ()>),
    Client(Option<ClientEvent>),
}

/// Bounded-fair wait over terminal input, timer deadlines, online watch and
/// the server event channel. `biased` only chooses within the current mode;
/// alternating to `!input_first` gives other ready branches priority after a
/// bounded input streak while still falling back to input if nothing else is
/// ready.
async fn fair_select<T, F, O>(
    input: F,
    deadline: Instant,
    online: O,
    rx: &mut tokio::sync::mpsc::Receiver<ClientEvent>,
    input_first: bool,
) -> Wake<T>
where
    F: Future<Output = Option<T>>,
    O: Future<Output = Result<(), ()>>,
{
    if input_first {
        tokio::select! {
            biased;
            event = input => Wake::Input(event),
            _ = wait_until(Some(deadline)) => Wake::Deadline,
            result = online => Wake::Online(result),
            maybe = rx.recv() => Wake::Client(maybe),
        }
    } else {
        tokio::select! {
            biased;
            _ = wait_until(Some(deadline)) => Wake::Deadline,
            result = online => Wake::Online(result),
            maybe = rx.recv() => Wake::Client(maybe),
            event = input => Wake::Input(event),
        }
    }
}

/// A pure timeline delta for a non-selected agent cannot change the visible
/// UI; skipping its redraw request avoids background traffic repainting the
/// active tab. Every other event is treated as potentially visible.
fn client_event_may_change_ui(state: &AppState, event: &ClientEvent) -> bool {
    match event {
        ClientEvent::Event { method, params, .. } => {
            let timeline_only = matches!(
                method.as_str(),
                "agent.timeline.append" | "agent.timeline.replacement"
            ) || (matches!(method.as_str(), "agent_stream" | "agent.stream")
                && params
                    .get("event")
                    .and_then(|event| event.get("type"))
                    .and_then(serde_json::Value::as_str)
                    == Some("timeline"));
            if !timeline_only {
                return true;
            }
            let Some(agent_id) = params.get("agentId").and_then(serde_json::Value::as_str) else {
                return true;
            };
            state.selected_agent.as_deref() == Some(agent_id)
        }
        _ => true,
    }
}

async fn tui_loop(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    state: &mut AppState,
    client: &client::ClientHandle,
    rx: &mut tokio::sync::mpsc::Receiver<ClientEvent>,
    ev_tx: &tokio::sync::mpsc::Sender<ClientEvent>,
    logger: &Logger,
    keyboard: keyboard::KeyboardProtocol,
) -> Result<()> {
    let mut events: Option<EventStream> = Some(EventStream::new());
    let mut next_tick = Instant::now();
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
    let mut online_rx: Option<tokio::sync::watch::Receiver<online::Snapshot>> = None;
    let mut online_snapshot: Option<online::Snapshot> = None;
    let mut redraw = RedrawScheduler::new(Instant::now());
    let mut fairness = InputFairness::default();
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
    subscribe_online_account(&online_account, &mut online_rx, &mut online_snapshot);

    'main: loop {
        if let Some(req) = pending_editor.take() {
            let mut ctx = (&mut events, &mut *terminal);
            let outcome = suspend_and_run_editor(
                &mut ctx,
                &req,
                |(ev, _)| {
                    **ev = None;
                    restore_terminal(keyboard);
                },
                |(ev, term)| {
                    reenter_terminal(term, keyboard);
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
            redraw.request(Instant::now(), true, STREAM_DRAW_COALESCE);
        }
        let now = Instant::now();
        if now >= next_tick {
            state.animation_tick = state.animation_tick.wrapping_add(1);
            let share_changed = state.poll_share_file();
            let question_changed = state.poll_question_timeout();
            let permission_changed = state.poll_permission_detail_timeout();
            let (quota_actions, quota_redraw) = state.poll_quota_resume();
            let poll_changed =
                share_changed || question_changed || permission_changed || quota_redraw;
            let mut actions = state.poll_bot();
            actions.extend(state.poll_usage());
            actions.extend(state.poll_command_center());
            actions.extend(state.poll_composer_autocomplete());
            actions.extend(state.poll_new_workspace_directory_suggestions());
            actions.extend(state.poll_notifications());
            actions.extend(quota_actions);
            let has_actions = !actions.is_empty();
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
                subscribe_online_account(&online_account, &mut online_rx, &mut online_snapshot);
            }
            if tick_needs_redraw(
                state.has_active_animation(),
                poll_changed,
                has_actions,
                online_changed,
            ) {
                redraw.request(Instant::now(), true, STREAM_DRAW_COALESCE);
            }
            if quit {
                state.should_quit = true;
            }
            let mut scheduled = now + TICK_INTERVAL;
            let finished = Instant::now();
            if scheduled <= finished {
                scheduled = finished + TICK_INTERVAL;
            }
            next_tick = scheduled;
        }
        if redraw.take_due(now) {
            let hover_before = state.hover_target.clone();
            terminal.draw(|frame| ui::draw(frame, state))?;
            // `draw` refreshes hover against the freshly built layout; if that
            // changed the target, repaint once more with the new highlight.
            if state.hover_target != hover_before {
                redraw.request(Instant::now(), true, STREAM_DRAW_COALESCE);
                continue;
            }
        }
        if state.should_quit {
            break;
        }

        let event = if let Some(event) = pending_event.take() {
            fairness.on_input();
            event
        } else {
            let event_stream = events.as_mut().expect("event stream active");
            let deadline = redraw
                .deadline()
                .map_or(next_tick, |draw_deadline| draw_deadline.min(next_tick));
            let wake = fair_select(
                event_stream.next(),
                deadline,
                async {
                    match online_rx.as_mut() {
                        Some(rx) => rx.changed().await.map_err(|_| ()),
                        None => std::future::pending().await,
                    }
                },
                rx,
                fairness.input_first(),
            )
            .await;
            match wake {
                Wake::Input(Some(Ok(event))) => {
                    fairness.on_input();
                    event
                }
                Wake::Input(_) => break,
                Wake::Deadline => {
                    fairness.on_other();
                    continue;
                }
                Wake::Online(maybe_online) => {
                    fairness.on_other();
                    match maybe_online {
                        Ok(()) => {
                            let snapshot =
                                online_rx.as_mut().map(|rx| rx.borrow_and_update().clone());
                            if let Some(snapshot) = snapshot
                                && online_snapshot.as_ref() != Some(&snapshot)
                            {
                                online_snapshot = Some(snapshot);
                                sync_online_state(
                                    &online_account,
                                    state,
                                    &mut remotes,
                                    &mut synced_login_url,
                                    ev_tx,
                                    logger,
                                );
                                redraw.request(Instant::now(), true, STREAM_DRAW_COALESCE);
                            }
                        }
                        Err(()) => {
                            online_rx = None;
                        }
                    }
                    continue;
                }
                Wake::Client(maybe_client) => {
                    fairness.on_other();
                    let Some(first_event) = maybe_client else {
                        break 'main;
                    };
                    let mut batch = EventBatchBudget::new(
                        CLIENT_EVENT_BATCH_MAX,
                        CLIENT_EVENT_BATCH_BUDGET,
                        Instant::now(),
                    );
                    let mut next_event = Some(first_event);
                    let mut batch_visible = false;
                    let mut channel_closed = false;
                    loop {
                        let event = match next_event.take() {
                            Some(event) => event,
                            None => {
                                if !batch.can_take(Instant::now()) {
                                    break;
                                }
                                match rx.try_recv() {
                                    Ok(event) => event,
                                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {
                                        channel_closed = true;
                                        break;
                                    }
                                }
                            }
                        };
                        batch.record();
                        logger.log(&format!(
                            "client event: {}",
                            client::summarize_client_event(&event)
                        ));
                        let may_change_ui = client_event_may_change_ui(state, &event);
                        let actions = state.on_client_event(event);
                        let actions_present = !actions.is_empty();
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
                            subscribe_online_account(
                                &online_account,
                                &mut online_rx,
                                &mut online_snapshot,
                            );
                        }
                        if may_change_ui || actions_present || online_changed {
                            batch_visible = true;
                        }
                        if quit {
                            state.should_quit = true;
                            break;
                        }
                    }
                    if batch_visible {
                        redraw.request(Instant::now(), false, STREAM_DRAW_COALESCE);
                    }
                    if channel_closed {
                        break 'main;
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
                    subscribe_online_account(&online_account, &mut online_rx, &mut online_snapshot);
                }
                redraw.request(Instant::now(), true, STREAM_DRAW_COALESCE);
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
                let (actions, redraw_changed) = apply_mouse(state, mouse);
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
                    subscribe_online_account(&online_account, &mut online_rx, &mut online_snapshot);
                }
                if redraw_changed || online_changed {
                    redraw.request(Instant::now(), true, STREAM_DRAW_COALESCE);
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
                    subscribe_online_account(&online_account, &mut online_rx, &mut online_snapshot);
                }
                redraw.request(Instant::now(), true, STREAM_DRAW_COALESCE);
                if quit {
                    state.should_quit = true;
                }
            }
            Event::Resize(_, _) => {
                redraw.request(Instant::now(), true, STREAM_DRAW_COALESCE);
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

/// Emit one terminal notification. Best-effort: write failures never disturb
/// the TUI event loop.
fn write_terminal_notification(method: notify::NotifyMethod, title: &str, body: &str) {
    let sequence = notify::encode_notification(method, title, body, notify::tmux_active());
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(sequence.as_bytes());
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

/// Send one ready-to-dispatch RPC to the client owning its host; when that
/// host is not connected, notify state so the exact pending UI state unlocks.
async fn send_rpc_request(
    state: &mut AppState,
    client: &client::ClientHandle,
    remotes: &Remotes,
    request: state::RpcRequest,
) {
    let host_id = request.host_id.clone();
    let connected = if host_id == LOCAL_HOST_ID {
        state.connection.is_connected()
    } else {
        remotes.contains_key(&host_id)
    };
    let Some(handle) = connected
        .then(|| handle_for_host(client, remotes, &host_id))
        .flatten()
    else {
        state.on_request_send_failed(&request.request_id);
        return;
    };
    if let Err(error) = handle
        .send(ClientCommand::Request {
            request_id: request.request_id.clone(),
            method: request.method,
            params: request.params,
        })
        .await
    {
        state.on_request_send_failed(&request.request_id);
        state.status_message = format!("Send request failed: {error}");
    }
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
        Action::Rpc(request) => {
            send_rpc_request(state, client, remotes, request).await;
            false
        }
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
            let copy = clipboard::copy_text(&text);
            apply_copy_status(&copy, clipboard::in_tmux(), &mut state.status_message);
            false
        }
        Action::Notify {
            method,
            title,
            body,
        } => {
            write_terminal_notification(method, &title, &body);
            false
        }
        Action::OpenExternalEditor { tab_id, path, line } => {
            *pending_editor = Some(ExternalEditorRequest { tab_id, path, line });
            false
        }
        Action::UploadFile {
            request_id,
            params,
            path,
        } => {
            let _ = client
                .send(ClientCommand::Upload {
                    request_id,
                    params,
                    path,
                })
                .await;
            false
        }
    }
}

/// Apply a clipboard delivery result to the status line. Success keeps an
/// existing actionable status (e.g. which ID/reply was copied); only an empty
/// status gets the generic confirmation. Failures replace it with the
/// actionable backend hint (tmux vs terminal/OSC 52).
fn apply_copy_status(result: &clipboard::CopyResult, in_tmux: bool, status: &mut String) {
    if result.is_ok() {
        if status.trim().is_empty() {
            *status = "已复制到剪贴板".to_owned();
        }
    } else {
        *status = clipboard::failure_message(result, in_tmux);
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
        state.layout.hit_map.push(
            state::HitLayer::Base,
            Rect::new(1, 1, 10, 3),
            state::ClickKind::Composer,
        );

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
        state.layout.hit_map = Default::default();
        state.layout.hit_map.push(
            state::HitLayer::Base,
            Rect::new(1, 1, 10, 3),
            state::ClickKind::TimelineEntry {
                index: 0,
                is_tool: false,
            },
        );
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
        let with_action = state::permission_resolve_params(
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

        let fallback = state::permission_resolve_params("a1", "perm-2", "deny", None, None, None, None);
        assert_eq!(
            fallback["response"],
            serde_json::json!({"behavior": "deny"})
        );
        assert!(fallback.get("requestingAgentId").is_none());

        let question_submit = state::permission_resolve_params(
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

        let question_dismiss = state::permission_resolve_params(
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

    #[test]
    fn redraw_scheduler_coalesces_streaming_and_prioritizes_input() {
        let t0 = Instant::now();
        let mut scheduler = RedrawScheduler::new(t0);
        assert!(scheduler.take_due(t0), "initial frame is drawn immediately");
        let t1 = t0 + Duration::from_millis(1);
        scheduler.request(t1, false, STREAM_DRAW_COALESCE);
        let stream_deadline = t0 + STREAM_DRAW_COALESCE;
        assert_eq!(scheduler.deadline(), Some(stream_deadline));
        assert!(!scheduler.take_due(t1));
        // More streaming events in the same window keep the original deadline.
        let t2 = t0 + Duration::from_millis(5);
        scheduler.request(t2, false, STREAM_DRAW_COALESCE);
        assert_eq!(scheduler.deadline(), Some(stream_deadline));
        // Interactive input pulls the pending draw to "now".
        let input_at = t0 + Duration::from_millis(6);
        scheduler.request(input_at, true, STREAM_DRAW_COALESCE);
        assert_eq!(scheduler.deadline(), Some(input_at));
        assert!(scheduler.take_due(input_at));
        // After a draw, the next streaming frame waits for the coalesce window.
        let t3 = input_at + Duration::from_millis(1);
        scheduler.request(t3, false, STREAM_DRAW_COALESCE);
        assert_eq!(scheduler.deadline(), Some(input_at + STREAM_DRAW_COALESCE));
        assert!(scheduler.take_due(input_at + STREAM_DRAW_COALESCE));
    }

    #[test]
    fn event_batch_budget_bounds_count_and_elapsed_time() {
        let t0 = Instant::now();
        let mut by_count = EventBatchBudget::new(3, Duration::from_millis(50), t0);
        assert!(by_count.can_take(t0));
        for _ in 0..3 {
            by_count.record();
        }
        assert!(!by_count.can_take(t0), "count budget stops the batch");
        let mut by_time = EventBatchBudget::new(64, Duration::from_millis(4), t0);
        by_time.record();
        assert!(by_time.can_take(t0 + Duration::from_millis(3)));
        assert!(!by_time.can_take(t0 + Duration::from_millis(4)));
    }

    fn dummy_client_event() -> ClientEvent {
        ClientEvent::Connecting {
            host_id: LOCAL_HOST_ID.to_owned(),
            url: "ws://test".to_owned(),
            attempt: 1,
        }
    }

    #[tokio::test]
    async fn fair_select_deadline_fires_under_continuous_server_channel() {
        let (tx, mut rx) = tokio::sync::mpsc::channel::<ClientEvent>(1);
        let feeder = tokio::spawn(async move {
            loop {
                if tx.send(dummy_client_event()).await.is_err() {
                    break;
                }
            }
        });
        let start = Instant::now();
        let deadline = start + TICK_INTERVAL;
        let mut client_events = 0usize;
        let mut deadline_hit = false;
        while start.elapsed() < Duration::from_secs(2) {
            let input = std::future::pending::<Option<Result<Event, std::io::Error>>>();
            let online = std::future::pending::<Result<(), ()>>();
            match fair_select(input, deadline, online, &mut rx, true).await {
                Wake::Client(Some(_)) => client_events += 1,
                Wake::Deadline => {
                    deadline_hit = true;
                    break;
                }
                Wake::Input(_) | Wake::Online(_) | Wake::Client(None) => break,
            }
        }
        feeder.abort();
        assert!(
            client_events > 0,
            "continuous server events should be processed before the deadline"
        );
        assert!(
            deadline_hit,
            "timer deadline must fire even when the server channel is always ready"
        );
        assert!(
            start.elapsed() >= TICK_INTERVAL,
            "deadline must not fire before it is due"
        );
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "deadline was starved by the server stream"
        );
    }

    #[tokio::test]
    async fn fair_select_bounds_input_and_tick_under_both_continuous_streams() {
        let (server_tx, mut rx) = tokio::sync::mpsc::channel::<ClientEvent>(4);
        let server_feeder = tokio::spawn(async move {
            loop {
                if server_tx.send(dummy_client_event()).await.is_err() {
                    break;
                }
            }
        });
        let (input_tx, mut input_rx) =
            tokio::sync::mpsc::channel::<Result<Event, std::io::Error>>(4);
        let input_feeder = tokio::spawn(async move {
            loop {
                if input_tx.send(Ok(Event::Resize(80, 24))).await.is_err() {
                    break;
                }
            }
        });
        let start = Instant::now();
        let deadline = start + TICK_INTERVAL;
        let mut fairness = InputFairness::default();
        let mut input_events = 0usize;
        let mut server_events = 0usize;
        let mut current_input_streak = 0usize;
        let mut max_input_streak = 0usize;
        let mut deadline_hit = false;
        while start.elapsed() < Duration::from_secs(2) {
            let input = input_rx.recv();
            let online = std::future::pending::<Result<(), ()>>();
            match fair_select(input, deadline, online, &mut rx, fairness.input_first()).await {
                Wake::Input(Some(_)) => {
                    fairness.on_input();
                    input_events += 1;
                    current_input_streak += 1;
                    max_input_streak = max_input_streak.max(current_input_streak);
                }
                Wake::Client(Some(_)) => {
                    fairness.on_other();
                    server_events += 1;
                    current_input_streak = 0;
                }
                Wake::Deadline => {
                    fairness.on_other();
                    deadline_hit = true;
                    break;
                }
                Wake::Input(None) | Wake::Client(None) | Wake::Online(_) => break,
            }
        }
        input_feeder.abort();
        server_feeder.abort();
        assert!(input_events > 0, "input should still be processed");
        assert!(
            server_events > 0,
            "server events must not be starved by continuous input"
        );
        assert!(
            max_input_streak <= MAX_CONSECUTIVE_INPUT,
            "input streak exceeded bound: {max_input_streak}"
        );
        assert!(
            deadline_hit,
            "tick/draw deadline must fire under continuous input and server streams"
        );
        assert!(
            start.elapsed() >= TICK_INTERVAL,
            "deadline must not fire before it is due"
        );
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "deadline was starved by input + server streams"
        );
    }

    #[test]
    fn client_event_ui_visibility_skips_only_background_timeline_deltas() {
        let mut state = AppState::new("ws://test/v1/ws".to_owned());
        state.selected_agent = Some("agent-1".to_owned());
        let timeline_delta = |agent_id: &str| ClientEvent::Event {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent_stream".to_owned(),
            params: serde_json::json!({
                "agentId": agent_id,
                "event": {"type": "timeline", "item": {"type": "assistant_message", "text": "x"}}
            }),
        };
        assert!(!client_event_may_change_ui(
            &state,
            &timeline_delta("agent-2")
        ));
        assert!(client_event_may_change_ui(
            &state,
            &timeline_delta("agent-1")
        ));
        let turn_status = ClientEvent::Event {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent_stream".to_owned(),
            params: serde_json::json!({
                "agentId": "agent-2",
                "event": {"type": "turn_completed"}
            }),
        };
        assert!(client_event_may_change_ui(&state, &turn_status));
        let rpc = ClientEvent::RpcResult {
            host_id: LOCAL_HOST_ID.to_owned(),
            method: "agent.list.request".to_owned(),
            request_id: "r1".to_owned(),
            result: serde_json::json!({}),
        };
        assert!(client_event_may_change_ui(&state, &rpc));
    }

    #[test]
    fn tick_needs_redraw_only_on_animation_poll_actions_or_online_change() {
        assert!(!tick_needs_redraw(false, false, false, false));
        assert!(tick_needs_redraw(true, false, false, false));
        assert!(tick_needs_redraw(false, true, false, false));
        assert!(tick_needs_redraw(false, false, true, false));
        assert!(tick_needs_redraw(false, false, false, true));
    }

    #[test]
    fn copy_status_preserves_success_status_and_reports_failure_hints() {
        let ok = clipboard::CopyResult {
            method: Some(clipboard::CopyMethod::Osc52),
            error: None,
        };
        let mut status = "Agent ID 已复制到剪贴板: agent-1".to_owned();
        apply_copy_status(&ok, false, &mut status);
        assert_eq!(
            status, "Agent ID 已复制到剪贴板: agent-1",
            "success must keep the specific status hint"
        );
        let mut empty = "   ".to_owned();
        apply_copy_status(&ok, true, &mut empty);
        assert_eq!(empty, "已复制到剪贴板");
        let mut file_ok = "文件路径已复制到剪贴板: src/lib.rs".to_owned();
        apply_copy_status(&ok, false, &mut file_ok);
        assert_eq!(file_ok, "文件路径已复制到剪贴板: src/lib.rs");

        let failed = clipboard::CopyResult {
            method: None,
            error: Some("wl-copy: exit 1; tmux: no server; OSC 52: stdout closed".to_owned()),
        };
        let mut file_failed = "文件路径已复制到剪贴板: src/lib.rs".to_owned();
        apply_copy_status(&failed, false, &mut file_failed);
        assert!(
            file_failed.starts_with("复制失败：")
                && file_failed.contains("wl-copy")
                && !file_failed.contains("已复制到剪贴板"),
            "file copy failure must replace optimistic status with actionable hint: {file_failed}"
        );
        let mut tmux_status = "回复内容已复制到剪贴板".to_owned();
        apply_copy_status(&failed, true, &mut tmux_status);
        assert!(
            tmux_status.starts_with("复制失败：")
                && tmux_status.contains("set -g set-clipboard on"),
            "tmux failure must replace the optimistic status: {tmux_status}"
        );
        let mut plain_status = String::new();
        apply_copy_status(&failed, false, &mut plain_status);
        assert!(
            plain_status.contains("复制失败：")
                && plain_status.contains("OSC 52")
                && plain_status.contains("wl-copy"),
            "plain failure must be actionable: {plain_status}"
        );
    }
}
