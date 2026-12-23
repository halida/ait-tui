//! Repeatable release-mode synthetic render probes. Run with:
//! `cargo test --release --locked -- --ignored --nocapture --test-threads=1 perf_`
//!
//! Every scenario builds the same synthetic long-history timeline, then
//! measures in-process wall time for state updates plus `ui::draw` into a
//! TestBackend. These are synthetic render/layout throughput numbers, not
//! end-to-end terminal input latency, real daemon event rates or screen
//! display latency. Results are printed as `PERF <name> ...` lines.

use std::time::Instant;

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use serde_json::json;

use crate::client::ClientEvent;
use crate::client::protocol::{AgentSnapshot, TimelineEntry, TimelinePage, Workspace};
use crate::state::timeline::{Timeline, TimelineMode};
use crate::state::{AppState, ConnectionStatus, Focus, InputMode};
use crate::ui::draw;

const LONG_HISTORY_ENTRIES: usize = 2000;

fn sample_workspace() -> Workspace {
    Workspace {
        id: "ws-1".to_owned(),
        project_id: "prj-1".to_owned(),
        name: "perf".to_owned(),
        title: Some("perf".to_owned()),
        project_display_name: "perf".to_owned(),
        workspace_directory: "/tmp/perf".to_owned(),
        status: "running".to_owned(),
        labels: vec![],
        ..Default::default()
    }
}

fn synthetic_entry(seq: u64, index: usize) -> TimelineEntry {
    let turn = format!("turn-{}", index / 10 + 1);
    match index % 10 {
        0 => TimelineEntry {
            provider: "codex".to_owned(),
            item: json!({"type": "user_message", "text": format!("user request {index}: inspect and fix the failing module")}),
            timestamp: "2026-12-23T10:00:00Z".to_owned(),
            turn_id: Some(turn),
            seq_start: seq,
            seq_end: seq,
        },
        1 | 5 | 9 => TimelineEntry {
            provider: "codex".to_owned(),
            item: json!({
                "type": "assistant_message",
                "messageId": format!("m-{index}"),
                "text": format!(
                    "## Summary {index}\n\n**Key point** with `inline_code()` and a [link](src/lib.rs).\n\n- item one for request {index}\n- item two with more detail to wrap on a narrow terminal\n\n```rust\nfn sample_{index}() -> usize {{\n    let value = {index};\n    value + 1\n}}\n```\n\n{tail}",
                    tail = "streaming text ".repeat(6)
                )
            }),
            timestamp: "2026-12-23T10:00:08Z".to_owned(),
            turn_id: Some(turn),
            seq_start: seq,
            seq_end: seq,
        },
        2 | 6 => TimelineEntry {
            provider: "codex".to_owned(),
            item: json!({
                "type": "reasoning",
                "text": format!("checking approach {index} ").repeat(4)
            }),
            timestamp: "2026-12-23T10:00:02Z".to_owned(),
            turn_id: Some(turn),
            seq_start: seq,
            seq_end: seq,
        },
        3 | 7 => TimelineEntry {
            provider: "codex".to_owned(),
            item: json!({
                "type": "tool_call",
                "callId": format!("call-{index}"),
                "name": "bash",
                "status": "completed",
                "detail": {
                    "type": "shell",
                    "command": format!("cargo test --package module-{index}"),
                    "output": "test result: ok"
                }
            }),
            timestamp: "2026-12-23T10:00:04Z".to_owned(),
            turn_id: Some(turn),
            seq_start: seq,
            seq_end: seq,
        },
        _ => TimelineEntry {
            provider: "codex".to_owned(),
            item: json!({"type": "todo", "items": [
                {"content": format!("task {index}"), "completed": index.is_multiple_of(2)}
            ]}),
            timestamp: "2026-12-23T10:00:05Z".to_owned(),
            turn_id: Some(turn),
            seq_start: seq,
            seq_end: seq,
        },
    }
}

fn build_state(entries: usize) -> AppState {
    let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
    state.connection = ConnectionStatus::Connected {
        version: "perf".to_owned(),
    };
    state.workspaces.push(sample_workspace());
    state.agents = vec![
        AgentSnapshot {
            id: "agent-1".to_owned(),
            provider: "codex".to_owned(),
            cwd: "/tmp/perf".to_owned(),
            workspace_id: Some("ws-1".to_owned()),
            status: "running".to_owned(),
            title: Some("long-history".to_owned()),
            host_id: "local".to_owned(),
            ..Default::default()
        },
        AgentSnapshot {
            id: "agent-2".to_owned(),
            provider: "codex".to_owned(),
            cwd: "/tmp/perf".to_owned(),
            workspace_id: Some("ws-1".to_owned()),
            status: "running".to_owned(),
            title: Some("background".to_owned()),
            host_id: "local".to_owned(),
            ..Default::default()
        },
    ];
    state.selected_workspace = Some("ws-1".to_owned());
    state.selected_agent = Some("agent-1".to_owned());
    state.focus = Focus::Timeline;
    state.mode = InputMode::Normal;
    let timeline = Timeline::from_page(TimelinePage {
        agent_id: "agent-1".to_owned(),
        epoch: "epoch-1".to_owned(),
        entries: (0..entries)
            .map(|index| synthetic_entry(index as u64 + 1, index))
            .collect(),
        ..Default::default()
    });
    state.timelines.insert("agent-1".to_owned(), timeline);
    state
}

fn render_into(terminal: &mut Terminal<TestBackend>, state: &mut AppState) {
    terminal
        .draw(|frame| draw(frame, state))
        .expect("draw should succeed");
}

fn line_cache_generation(state: &AppState) -> Option<u64> {
    state
        .timeline_views
        .get("agent-1")
        .and_then(|view| view.lines_cache.as_ref())
        .map(|cache| cache.generation)
}

fn markdown_stats(state: &AppState) -> (u64, u64) {
    state
        .timeline_views
        .get("agent-1")
        .and_then(|view| view.lines_cache.as_ref())
        .map(|cache| (cache.markdown_cache.hits(), cache.markdown_cache.misses()))
        .unwrap_or((0, 0))
}

fn perf_delta_event(agent_id: &str, seq: u64, delta: &str) -> ClientEvent {
    ClientEvent::Event {
        host_id: "local".to_owned(),
        method: "agent_stream".to_owned(),
        params: json!({
            "agentId": agent_id,
            "epoch": "epoch-1",
            "seq": seq,
            "timestamp": "2026-12-23T10:00:09Z",
            "event": {
                "type": "timeline",
                "turnId": "turn-200",
                "item": {"type": "assistant_message", "messageId": "m-stream", "text": delta}
            }
        }),
    }
}

fn report(name: &str, iters: usize, elapsed: std::time::Duration, state: &AppState) {
    let per_op_us = elapsed.as_secs_f64() * 1e6 / iters as f64;
    let (hits, misses) = markdown_stats(state);
    let generation = line_cache_generation(state);
    let entries = state
        .timelines
        .get("agent-1")
        .map(|t| t.entries.len())
        .unwrap_or(0);
    let total_ms = elapsed.as_secs_f64() * 1e3;
    println!(
        "PERF {name} iters={iters} total_ms={total_ms:.2} per_op_us={per_op_us:.1} generation={generation:?} md_hits={hits} md_misses={misses} entries={entries}"
    );
    println!("PERF_META {name} per_op_us={per_op_us:.1}");
}

#[test]
#[ignore]
fn perf_long_history_cold_render() {
    for (width, height) in [(80u16, 24u16), (160, 48)] {
        let iters = 5;
        let mut total = std::time::Duration::ZERO;
        for _ in 0..iters {
            let mut state = build_state(LONG_HISTORY_ENTRIES);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let start = Instant::now();
            render_into(&mut terminal, &mut state);
            total += start.elapsed();
        }
        let name = format!("long_history_cold_{width}x{height}");
        let state = build_state(LONG_HISTORY_ENTRIES);
        report(&name, iters, total, &state);
    }
}

#[test]
#[ignore]
fn perf_streaming_delta() {
    for (width, height) in [(80u16, 24u16), (160, 48)] {
        let iters = 120;
        let mut state = build_state(LONG_HISTORY_ENTRIES);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        render_into(&mut terminal, &mut state);
        let start = Instant::now();
        for i in 0..iters {
            let next_seq = LONG_HISTORY_ENTRIES as u64 + 1 + i as u64;
            let event = perf_delta_event("agent-1", next_seq, &format!("delta{i} "));
            let _ = state.on_client_event(event);
            render_into(&mut terminal, &mut state);
        }
        let name = format!("streaming_delta_{width}x{height}");
        report(&name, iters, start.elapsed(), &state);
    }
}

#[test]
#[ignore]
fn perf_selection_move() {
    for (width, height) in [(80u16, 24u16), (160, 48)] {
        let iters = 120;
        let mut state = build_state(LONG_HISTORY_ENTRIES);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        render_into(&mut terminal, &mut state);
        let start = Instant::now();
        for i in 0..iters {
            let selected = (i * 37) % LONG_HISTORY_ENTRIES;
            state
                .timeline_views
                .entry("agent-1".to_owned())
                .or_default()
                .selected_entry = Some(selected);
            render_into(&mut terminal, &mut state);
        }
        let name = format!("selection_move_{width}x{height}");
        report(&name, iters, start.elapsed(), &state);
    }
}

#[test]
#[ignore]
fn perf_scroll() {
    for (width, height) in [(80u16, 24u16), (160, 48)] {
        let iters = 240;
        let mut state = build_state(LONG_HISTORY_ENTRIES);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        render_into(&mut terminal, &mut state);
        let view = state
            .timeline_views
            .entry("agent-1".to_owned())
            .or_default();
        view.follow = false;
        let max_scroll = view.max_scroll().max(1);
        let start = Instant::now();
        for i in 0..iters {
            let view = state.timeline_views.get_mut("agent-1").unwrap();
            view.scroll = (i * 7) % max_scroll;
            render_into(&mut terminal, &mut state);
        }
        let name = format!("scroll_{width}x{height}");
        report(&name, iters, start.elapsed(), &state);
    }
}

#[test]
#[ignore]
fn perf_background_event() {
    for (width, height) in [(80u16, 24u16), (160, 48)] {
        let iters = 120;
        let mut state = build_state(LONG_HISTORY_ENTRIES);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        render_into(&mut terminal, &mut state);
        let start = Instant::now();
        for i in 0..iters {
            let event = perf_delta_event("agent-2", i as u64 + 1, &format!("background{i} "));
            let _ = state.on_client_event(event);
            render_into(&mut terminal, &mut state);
        }
        let name = format!("background_event_{width}x{height}");
        report(&name, iters, start.elapsed(), &state);
    }
}

/// Synthetic in-process cost of dispatching one key via `ui::input::handle_key`
/// plus a full `ui::draw` into `TestBackend`. Does not exercise the terminal
/// input loop, scheduling or real end-to-end input latency.
#[test]
#[ignore]
fn perf_key_dispatch_and_draw() {
    for (width, height) in [(80u16, 24u16), (160, 48)] {
        let iters = 120;
        let mut state = build_state(LONG_HISTORY_ENTRIES);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        render_into(&mut terminal, &mut state);
        let key = crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('k'),
            crossterm::event::KeyModifiers::NONE,
        );
        let start = Instant::now();
        for _ in 0..iters {
            let actions = crate::ui::input::handle_key(&mut state, key);
            let _ = actions;
            render_into(&mut terminal, &mut state);
        }
        let name = format!("key_dispatch_and_draw_render_{width}x{height}");
        report(&name, iters, start.elapsed(), &state);
    }
}

/// Synthetic emulation of the old loop: apply one delta and draw immediately
/// for every synthetic queued server delta. Not an end-to-end measurement.
#[test]
#[ignore]
fn perf_synthetic_old_loop_delta_burst_emulation() {
    for (width, height) in [(80u16, 24u16)] {
        let iters = 200;
        let mut state = build_state(LONG_HISTORY_ENTRIES);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        render_into(&mut terminal, &mut state);
        let start = Instant::now();
        for i in 0..iters {
            let next_seq = LONG_HISTORY_ENTRIES as u64 + 1 + i as u64;
            let event = perf_delta_event("agent-1", next_seq, &format!("burst{i} "));
            let _ = state.on_client_event(event);
            render_into(&mut terminal, &mut state);
        }
        let name = format!("synthetic_old_loop_delta_burst_{width}x{height}");
        report(&name, iters, start.elapsed(), &state);
    }
}

#[test]
#[ignore]
fn perf_conversation_mode_streaming() {
    let width = 160u16;
    let height = 48u16;
    let iters = 120;
    let mut state = build_state(LONG_HISTORY_ENTRIES);
    state.timeline_mode = TimelineMode::Conversation;
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    render_into(&mut terminal, &mut state);
    let start = Instant::now();
    for i in 0..iters {
        let next_seq = LONG_HISTORY_ENTRIES as u64 + 1 + i as u64;
        let event = perf_delta_event("agent-1", next_seq, &format!("delta{i} "));
        let _ = state.on_client_event(event);
        render_into(&mut terminal, &mut state);
    }
    let name = format!("conversation_streaming_{width}x{height}");
    report(&name, iters, start.elapsed(), &state);
}

/// Synthetic queue-throughput probe: drains a prebuilt VecDeque of streaming
/// deltas with production `EventBatchBudget` and `RedrawScheduler` primitives,
/// drawing into TestBackend. Reports BOTH: (1) processing wall time excluding
/// the 16ms coalesce wait (`processing_*`), and (2) simulated completion
/// latency including that wait (`simulated_completion_*`, still synthetic).
/// Neither is a real terminal/end-to-end interactive latency measurement.
#[test]
#[ignore]
fn perf_synthetic_batched_queue_throughput() {
    use crate::{
        CLIENT_EVENT_BATCH_BUDGET, CLIENT_EVENT_BATCH_MAX, EventBatchBudget, RedrawScheduler,
        STREAM_DRAW_COALESCE,
    };
    use std::collections::VecDeque;

    let width = 80u16;
    let height = 24u16;
    let iters = 200usize;
    let mut state = build_state(LONG_HISTORY_ENTRIES);
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    render_into(&mut terminal, &mut state);
    let mut queue: VecDeque<ClientEvent> = VecDeque::new();
    for i in 0..iters {
        let next_seq = LONG_HISTORY_ENTRIES as u64 + 1 + i as u64;
        queue.push_back(perf_delta_event("agent-1", next_seq, &format!("burst{i} ")));
    }
    let start = Instant::now();
    let mut scheduler = RedrawScheduler::new(start);
    let mut draws = 0usize;
    let mut processed = 0usize;
    while !queue.is_empty() {
        let mut batch = EventBatchBudget::new(
            CLIENT_EVENT_BATCH_MAX,
            CLIENT_EVENT_BATCH_BUDGET,
            Instant::now(),
        );
        while batch.can_take(Instant::now()) {
            let Some(event) = queue.pop_front() else {
                break;
            };
            let _ = state.on_client_event(event);
            processed += 1;
            batch.record();
        }
        let now = Instant::now();
        scheduler.request(now, false, STREAM_DRAW_COALESCE);
        if scheduler.take_due(now) {
            render_into(&mut terminal, &mut state);
            draws += 1;
        }
    }
    let queue_drained_at = Instant::now();
    let scheduled_deadline = scheduler.deadline();
    let final_draw_start =
        scheduled_deadline.map_or(queue_drained_at, |deadline| deadline.max(queue_drained_at));
    let final_draw_begin = Instant::now();
    if let Some(deadline) = scheduled_deadline
        && scheduler.take_due(deadline)
    {
        render_into(&mut terminal, &mut state);
        draws += 1;
    }
    let final_draw_duration = final_draw_begin.elapsed();
    // Processing wall time includes all event application and draw work, but
    // deliberately excludes the 16ms coalesce wait (the final draw is executed
    // immediately at `final_draw_start` without sleeping).
    let processing_elapsed = start.elapsed();
    // Simulated completion adds the coalesce wait from queue drain to the
    // scheduled final draw start, plus the final draw work. Still synthetic:
    // no real terminal/daemon scheduling.
    let simulated_completion =
        final_draw_start.saturating_duration_since(start) + final_draw_duration;
    let simulated_wait = final_draw_start.saturating_duration_since(queue_drained_at);
    let (hits, misses) = markdown_stats(&state);
    println!(
        "PERF synthetic_batched_queue_throughput_{width}x{height} iters={processed} total_ms={:.2} per_op_us={:.1} processing_ms={:.2} processing_us_per_op={:.1} simulated_completion_ms={:.2} simulated_completion_us={:.1} simulated_wait_ms={:.2} draws={draws} generation={:?} md_hits={hits} md_misses={misses}",
        processing_elapsed.as_secs_f64() * 1e3,
        processing_elapsed.as_secs_f64() * 1e6 / processed as f64,
        processing_elapsed.as_secs_f64() * 1e3,
        processing_elapsed.as_secs_f64() * 1e6 / processed as f64,
        simulated_completion.as_secs_f64() * 1e3,
        simulated_completion.as_secs_f64() * 1e6,
        simulated_wait.as_secs_f64() * 1e3,
        line_cache_generation(&state),
    );
    assert_eq!(processed, iters, "no server event may be dropped");
    assert!(
        draws < 10,
        "burst must coalesce into bounded draws, got {draws}"
    );
    assert!(
        simulated_completion >= processing_elapsed || simulated_wait.is_zero(),
        "simulated completion must not be shorter than processing work"
    );
}

/// Synthetic probe: background timeline deltas for a non-selected agent are
/// applied to state without requesting a repaint. Measures in-process queue
/// drain only, not end-to-end event latency.
#[test]
#[ignore]
fn perf_synthetic_background_selective_redraw() {
    use crate::client_event_may_change_ui;
    use std::collections::VecDeque;

    let width = 80u16;
    let height = 24u16;
    let iters = 200usize;
    let mut state = build_state(LONG_HISTORY_ENTRIES);
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    render_into(&mut terminal, &mut state);
    let mut queue: VecDeque<ClientEvent> = VecDeque::new();
    for i in 0..iters {
        queue.push_back(perf_delta_event(
            "agent-2",
            i as u64 + 1,
            &format!("background{i} "),
        ));
    }
    let start = Instant::now();
    let mut draws = 0usize;
    while let Some(event) = queue.pop_front() {
        let visible = client_event_may_change_ui(&state, &event);
        let _ = state.on_client_event(event);
        if visible {
            render_into(&mut terminal, &mut state);
            draws += 1;
        }
    }
    let elapsed = start.elapsed();
    println!(
        "PERF synthetic_background_selective_{width}x{height} iters={iters} total_ms={:.2} per_op_us={:.1} draws={draws}",
        elapsed.as_secs_f64() * 1e3,
        elapsed.as_secs_f64() * 1e6 / iters as f64,
    );
    assert_eq!(draws, 0, "background timeline deltas must not repaint");
    assert_eq!(
        state
            .timelines
            .get("agent-2")
            .map(|timeline| timeline.entries.len()),
        Some(1),
        "background deltas must still be applied"
    );
}
