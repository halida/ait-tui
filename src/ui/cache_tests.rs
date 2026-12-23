use super::*;
use crate::client::LOCAL_HOST_ID;
use crate::client::protocol::{AgentSnapshot, TimelineEntry, TimelinePage, Workspace};
use crate::settings::{SettingChange, SettingItemId, SettingValue, SettingsSectionId};
use crate::state::timeline::{Row, Timeline, TimelineMode, collapsed_segment_key, project_rows};
use crate::state::{ConnectionStatus, Focus, InputMode};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use serde_json::json;

fn cache_state_with_timeline(timeline: Timeline) -> AppState {
    let mut state = AppState::new("ws://127.0.0.1:7316/v1/ws".to_owned());
    state.connection = ConnectionStatus::Connected {
        version: "perf".to_owned(),
    };
    state.workspaces.push(Workspace {
        id: "ws-1".to_owned(),
        project_id: "prj-1".to_owned(),
        name: "perf".to_owned(),
        title: Some("perf".to_owned()),
        project_display_name: "perf".to_owned(),
        workspace_directory: "/tmp/perf".to_owned(),
        status: "running".to_owned(),
        labels: vec![],
        ..Default::default()
    });
    state.agents = vec![AgentSnapshot {
        id: "agent-1".to_owned(),
        provider: "codex".to_owned(),
        cwd: "/tmp/perf".to_owned(),
        workspace_id: Some("ws-1".to_owned()),
        status: "running".to_owned(),
        title: Some("cache-check".to_owned()),
        host_id: LOCAL_HOST_ID.to_owned(),
        ..Default::default()
    }];
    state.selected_workspace = Some("ws-1".to_owned());
    state.selected_agent = Some("agent-1".to_owned());
    state.focus = Focus::Timeline;
    state.mode = InputMode::Normal;
    state.timelines.insert("agent-1".to_owned(), timeline);
    state
}

fn mixed_entry(seq: u64, index: usize) -> TimelineEntry {
    let turn = format!("turn-{}", index / 10 + 1);
    let item = match index % 10 {
        0 => json!({
            "type": "user_message",
            "text": format!("question {seq}\n\nwith **markdown** detail")
        }),
        1 | 5 | 9 => json!({
            "type": "assistant_message",
            "text": format!(
                "## Answer {seq}\n\n- first item\n- second item\n- see src/lib.rs:12\n\n```rust\nlet value = {seq};\n```"
            )
        }),
        2 | 6 => json!({"type": "reasoning", "text": format!("thinking through {seq}")}),
        3 | 7 => json!({
            "type": "tool_call",
            "callId": format!("call-{seq}"),
            "name": "bash",
            "status": "running",
            "detail": {"type": "shell", "command": format!("cargo test {seq}")}
        }),
        _ => {
            json!({"type": "todo", "items": [{"content": format!("todo {seq}"), "completed": false}]})
        }
    };
    TimelineEntry {
        provider: "codex".to_owned(),
        item,
        timestamp: "2026-12-23T10:00:00Z".to_owned(),
        turn_id: Some(turn),
        seq_start: seq,
        seq_end: seq,
    }
}

fn mixed_timeline(count: usize) -> Timeline {
    Timeline::from_page(TimelinePage {
        agent_id: "agent-1".to_owned(),
        epoch: "epoch-1".to_owned(),
        entries: (0..count)
            .map(|index| mixed_entry(index as u64 + 1, index))
            .collect(),
        ..Default::default()
    })
}

fn compact_entry(seq: u64, index: usize) -> TimelineEntry {
    let item = if index.is_multiple_of(100) {
        json!({
            "type": "assistant_message",
            "text": format!("## Milestone {seq}\n\n- markdown entry")
        })
    } else if index % 50 == 25 {
        json!({
            "type": "tool_call",
            "callId": format!("call-{seq}"),
            "name": "bash",
            "status": "completed",
            "detail": {"type": "shell", "command": format!("run {seq}")}
        })
    } else {
        json!({"type": "error", "message": format!("entry {seq}")})
    };
    TimelineEntry {
        provider: "codex".to_owned(),
        item,
        timestamp: "2026-12-23T10:00:00Z".to_owned(),
        turn_id: Some(format!("turn-{seq}")),
        seq_start: seq,
        seq_end: seq,
    }
}

fn compact_timeline(count: usize) -> Timeline {
    Timeline::from_page(TimelinePage {
        agent_id: "agent-1".to_owned(),
        epoch: "epoch-1".to_owned(),
        entries: (0..count)
            .map(|index| compact_entry(index as u64 + 1, index))
            .collect(),
        ..Default::default()
    })
}

#[derive(Debug, PartialEq, Eq)]
struct InteractionSnapshot {
    timeline: Option<ratatui::layout::Rect>,
    timeline_rows: Vec<(u16, usize, bool)>,
    timeline_collapsed_rows: Vec<(u16, usize, usize)>,
    timeline_rewind_button: Option<(ratatui::layout::Rect, usize)>,
    timeline_fork_button: Option<(ratatui::layout::Rect, usize)>,
    file_links: Vec<(ratatui::layout::Rect, crate::file_links::FileLinkTarget)>,
    agent_id_button: Option<ratatui::layout::Rect>,
    hit_map: crate::state::HitMap,
}

fn interaction_snapshot(state: &AppState) -> InteractionSnapshot {
    let layout = &state.layout;
    InteractionSnapshot {
        timeline: layout.timeline,
        timeline_rows: layout.timeline_rows.clone(),
        timeline_collapsed_rows: layout.timeline_collapsed_rows.clone(),
        timeline_rewind_button: layout.timeline_rewind_button,
        timeline_fork_button: layout.timeline_fork_button,
        file_links: layout.file_links.clone(),
        agent_id_button: layout.agent_id_button,
        hit_map: layout.hit_map.clone(),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct CellSnapshot {
    symbol: String,
    fg: Color,
    bg: Color,
    modifier: Modifier,
}

fn render_snapshot(state: &mut AppState, width: u16, height: u16) -> Vec<CellSnapshot> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, state)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| CellSnapshot {
            symbol: cell.symbol().to_owned(),
            fg: cell.fg,
            bg: cell.bg,
            modifier: cell.modifier,
        })
        .collect()
}

/// Render with the incremental block cache, then clear all timeline render
/// caches and render again; the full buffers (symbols and styles) must match.
fn assert_incremental_matches_cold(state: &mut AppState, width: u16, height: u16, context: &str) {
    let incremental = render_snapshot(state, width, height);
    let incremental_interaction = interaction_snapshot(state);
    {
        let view = state
            .timeline_views
            .get_mut("agent-1")
            .expect("timeline view");
        view.lines_cache = None;
        view.projection = Default::default();
    }
    let cold = render_snapshot(state, width, height);
    let cold_interaction = interaction_snapshot(state);
    assert_eq!(
        incremental, cold,
        "incremental cache render differs from cold rebuild: {context}"
    );
    assert_eq!(
        incremental_interaction, cold_interaction,
        "incremental cache click hit regions differ from cold rebuild: {context}"
    );
}

fn render_and_track(state: &mut AppState, width: u16, height: u16) -> (u64, u64, u64) {
    let _ = render_snapshot(state, width, height);
    let cache = state
        .timeline_views
        .get("agent-1")
        .unwrap()
        .lines_cache
        .as_ref()
        .unwrap();
    (
        cache.generation,
        cache.markdown_cache.hits(),
        cache.markdown_cache.misses(),
    )
}

#[test]
fn timeline_block_cache_reuses_history_on_selection_and_streaming_delta() {
    let mut state = cache_state_with_timeline(mixed_timeline(160));
    let (generation, _, initial_misses) = render_and_track(&mut state, 120, 36);
    assert_eq!(
        initial_misses, 64,
        "initial render parses each message body once"
    );

    // Moving selection only rebuilds headers; history bodies stay cached.
    state
        .timeline_views
        .get_mut("agent-1")
        .unwrap()
        .selected_entry = Some(0);
    let (selection_generation, _, misses_after_selection) = render_and_track(&mut state, 120, 36);
    assert_eq!(selection_generation, generation + 1);
    assert_eq!(
        misses_after_selection, initial_misses,
        "selection change must not reparse markdown history"
    );

    // A streaming tail delta reparses only the last message.
    let next_seq = 161;
    state.timelines.get_mut("agent-1").unwrap().append_live(
        TimelineEntry {
            provider: "codex".to_owned(),
            item: json!({"type": "assistant_message", "text": " tail"}),
            timestamp: "2026-12-23T10:00:01Z".to_owned(),
            turn_id: Some("turn-16".to_owned()),
            seq_start: next_seq,
            seq_end: next_seq,
        },
        Some("epoch-1"),
    );
    let (delta_generation, _, misses_after_delta) = render_and_track(&mut state, 120, 36);
    assert_eq!(delta_generation, selection_generation + 1);
    assert_eq!(
        misses_after_delta,
        misses_after_selection + 1,
        "only the changed tail message should be re-parsed"
    );

    // A duplicate delta is ignored by both state revision and line cache.
    let revision_before = state.timelines.get("agent-1").unwrap().revision;
    state.timelines.get_mut("agent-1").unwrap().append_live(
        TimelineEntry {
            provider: "codex".to_owned(),
            item: json!({"type": "assistant_message", "text": " tail"}),
            timestamp: "2026-12-23T10:00:01Z".to_owned(),
            turn_id: Some("turn-16".to_owned()),
            seq_start: next_seq,
            seq_end: next_seq,
        },
        Some("epoch-1"),
    );
    let (duplicate_generation, _, duplicate_misses) = render_and_track(&mut state, 120, 36);
    assert_eq!(
        state.timelines.get("agent-1").unwrap().revision,
        revision_before,
        "duplicate delta must not bump timeline revision"
    );
    assert_eq!(
        duplicate_generation, delta_generation,
        "duplicate delta must not invalidate line cache"
    );
    assert_eq!(duplicate_misses, misses_after_delta);
}

#[test]
fn incremental_timeline_cache_matches_cold_render_across_mutations() {
    let mut state = cache_state_with_timeline(mixed_timeline(160));
    assert_incremental_matches_cold(&mut state, 120, 36, "initial render");
    let initial_interaction = interaction_snapshot(&state);
    assert!(
        !initial_interaction.file_links.is_empty(),
        "fixture should expose clickable file-link hit regions"
    );
    assert!(
        !initial_interaction.timeline_rows.is_empty(),
        "fixture should expose clickable timeline row hit regions"
    );
    let (row_y, row_index, row_is_tool) = initial_interaction.timeline_rows[0];
    assert!(
        initial_interaction
            .hit_map
            .target_rect(&ClickKind::TimelineEntry {
                index: row_index,
                is_tool: row_is_tool
            })
            .is_some(),
        "timeline row hit region missing at y={row_y}"
    );

    state
        .timeline_views
        .get_mut("agent-1")
        .unwrap()
        .selected_entry = Some(42);
    assert_incremental_matches_cold(&mut state, 120, 36, "selection move");

    let entry = state
        .timelines
        .get("agent-1")
        .unwrap()
        .entries
        .iter()
        .find(|entry| entry.item_type() == "tool_call")
        .expect("tool entry")
        .clone();
    let entry_key = entry.entry_key();
    let call_id = entry.call_id().expect("call id").to_owned();
    state
        .timeline_views
        .get_mut("agent-1")
        .unwrap()
        .expanded
        .insert(entry_key);
    assert_incremental_matches_cold(&mut state, 120, 36, "expand tool entry");

    state.timeline_mode = TimelineMode::Conversation;
    assert_incremental_matches_cold(&mut state, 120, 36, "conversation mode");

    let (segment_key, segment_start, segment_end) = {
        let entries = &state.timelines.get("agent-1").unwrap().entries;
        let rows = project_rows(entries, TimelineMode::Conversation, true);
        rows.iter()
            .find_map(|row| match row {
                Row::Collapsed { range, .. } => Some((
                    collapsed_segment_key(entries, range.start),
                    range.start,
                    range.end,
                )),
                Row::Item(_) => None,
            })
            .expect("collapsed process segment")
    };
    assert!(segment_end > segment_start);
    {
        let view = state.timeline_views.get_mut("agent-1").unwrap();
        view.expanded.insert(segment_key.clone());
        view.selected_entry = Some(segment_start);
        view.selected_collapsed = Some(segment_start);
    }
    assert_incremental_matches_cold(
        &mut state,
        120,
        36,
        "expand collapsed segment and select it",
    );

    state.timelines.get_mut("agent-1").unwrap().append_live(
        TimelineEntry {
            provider: "codex".to_owned(),
            item: json!({
                "type": "tool_call",
                "callId": call_id,
                "name": "bash",
                "status": "completed",
                "detail": {
                    "type": "shell",
                    "command": "cargo test",
                    "output": "test result: ok"
                }
            }),
            timestamp: "2026-12-23T10:00:09Z".to_owned(),
            turn_id: Some("turn-1".to_owned()),
            seq_start: 10_000,
            seq_end: 10_000,
        },
        Some("epoch-1"),
    );
    assert_incremental_matches_cold(&mut state, 120, 36, "tool lifecycle update");

    state
        .timelines
        .get_mut("agent-1")
        .unwrap()
        .apply_page(TimelinePage {
            agent_id: "agent-1".to_owned(),
            epoch: "epoch-1".to_owned(),
            entries: vec![TimelineEntry {
                provider: "codex".to_owned(),
                item: json!({"type": "user_message", "text": "older history page"}),
                timestamp: "2026-12-23T09:59:00Z".to_owned(),
                turn_id: Some("turn-0".to_owned()),
                seq_start: 0,
                seq_end: 0,
            }],
            ..Default::default()
        });
    assert_incremental_matches_cold(&mut state, 120, 36, "history insertion");

    assert_incremental_matches_cold(&mut state, 80, 24, "width change 80x24");
    assert_incremental_matches_cold(&mut state, 120, 36, "width change back 120x36");

    state.apply_setting_change(SettingChange {
        item_id: SettingItemId::from("appearance.theme"),
        section: SettingsSectionId::Appearance,
        value: SettingValue::Select("light".to_owned()),
    });
    assert_incremental_matches_cold(&mut state, 120, 36, "theme switch");
    state
        .timeline_views
        .get_mut("agent-1")
        .unwrap()
        .selected_entry = Some(0);
    assert_incremental_matches_cold(&mut state, 120, 36, "selection after theme switch");

    state.timelines.get_mut("agent-1").unwrap().append_live(
        TimelineEntry {
            provider: "codex".to_owned(),
            item: json!({"type": "user_message", "text": "new epoch"}),
            timestamp: "2026-12-23T10:01:00Z".to_owned(),
            turn_id: Some("turn-new".to_owned()),
            seq_start: 20_000,
            seq_end: 20_000,
        },
        Some("epoch-2"),
    );
    assert_incremental_matches_cold(&mut state, 120, 36, "epoch replacement");
}

#[test]
fn timeline_cache_matches_cold_render_across_2000_entry_truncation() {
    let mut state = cache_state_with_timeline(compact_timeline(1999));
    assert_incremental_matches_cold(&mut state, 80, 24, "1999 entries initial");

    for seq in [2000u64, 2001] {
        state.timelines.get_mut("agent-1").unwrap().append_live(
            TimelineEntry {
                provider: "codex".to_owned(),
                item: json!({"type": "error", "message": format!("entry {seq}")}),
                timestamp: "2026-12-23T10:00:05Z".to_owned(),
                turn_id: Some(format!("turn-{seq}")),
                seq_start: seq,
                seq_end: seq,
            },
            Some("epoch-1"),
        );
        assert_incremental_matches_cold(
            &mut state,
            80,
            24,
            &format!("append seq {seq} with 2000-entry truncation"),
        );
    }
    let entries = &state.timelines.get("agent-1").unwrap().entries;
    assert_eq!(entries.len(), 2000);
    assert_eq!(entries.first().map(|entry| entry.seq_start), Some(2));
}
