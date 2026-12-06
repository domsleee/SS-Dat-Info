use super::*;
use crate::history_runtime::checkpoint_clear_decision;

#[test]
fn checkpoint_survives_missing_or_failed_history() {
    assert_eq!(checkpoint_clear_decision(Some(Ok(()))), (true, None));
    let (durable, notice) = checkpoint_clear_decision(Some(Err("disk full".into())));
    assert!(!durable);
    assert!(notice.unwrap().contains("keeping recovery checkpoint"));
    let (durable, notice) = checkpoint_clear_decision(None);
    assert!(!durable);
    assert!(notice.unwrap().contains("store unavailable"));
}

#[test]
fn fresh_recording_detaches_editor_but_continue_preserves_it() {
    let mut app = test_app();
    let path = crate::script_watch::ScriptWatch::fresh_path();
    assert_ne!(path, crate::script_watch::ScriptWatch::fresh_path());
    app.editor.script_watch = Some(crate::script_watch::ScriptWatch::new(path, String::new()));
    app.start_recording_session(10, 20);
    assert!(app.editor.script_watch.is_some());
    app.start_recording_session(0, 20);
    assert!(app.editor.script_watch.is_none());
}

#[test]
fn completed_rec_session_pushes_history_entry() {
    let mut app = test_app();
    let state = state_with_recorded_count(2303);
    app.session.active = Some(crate::session::ActiveSession {
        kind: RecordingSessionKind::Rec,
        start_tick: 0,
        max_recorded_count: 2303,
    });

    let snapshot = recording::RecordingSnapshot::from_state(&state);
    app.finalize_recording_session(&snapshot, 2303);

    assert_eq!(app.history.list.len(), 1);
    assert_eq!(app.history.list.entries()[0].label, "Recorded 0:23.03");
}

#[test]
fn completed_cont_session_pushes_history_entry() {
    let mut app = test_app();
    let state = state_with_recorded_count(5303);
    app.session.active = Some(crate::session::ActiveSession {
        kind: RecordingSessionKind::Continue,
        start_tick: 3000,
        max_recorded_count: 5303,
    });

    let snapshot = recording::RecordingSnapshot::from_state(&state);
    app.finalize_recording_session(&snapshot, 5303);

    assert_eq!(app.history.list.len(), 1);
    assert_eq!(
        app.history.list.entries()[0].label,
        "Continued from 0:30.00, total 0:53.03"
    );
}

#[test]
fn continue_session_uses_pending_continue_start_when_shared_resets_to_zero() {
    let mut app = test_app();
    app.session.pending = Some(crate::session::StartContext::Continue { splice: 3415 });
    app.start_recording_session(0, 3415);

    let session = app.session.active.expect("session should start");
    assert_eq!(session.kind, RecordingSessionKind::Continue);
    assert_eq!(session.start_tick, 3415);
    assert_eq!(session.max_recorded_count, 3415);
}

#[test]
fn play_stop_noop_does_not_push_history_entry() {
    let mut app = test_app();
    let state = state_with_recorded_count(100);

    let snapshot = recording::RecordingSnapshot::from_state(&state);
    app.finalize_recording_session(&snapshot, 100);
    assert_eq!(app.history.list.len(), 0);

    app.session.active = Some(crate::session::ActiveSession {
        kind: RecordingSessionKind::Rec,
        start_tick: 100,
        max_recorded_count: 100,
    });
    app.finalize_recording_session(&snapshot, 100);
    assert_eq!(app.history.list.len(), 0);
}

#[test]
fn a_cycle_queued_before_a_rec_is_finalized_keeps_both() {
    let mut app = idle_in_level_app(100);
    app.session.last_mode = TasMode::Rec as u32;
    app.session.active = Some(crate::session::ActiveSession {
        kind: RecordingSessionKind::Rec,
        start_tick: 0,
        max_recorded_count: 100,
    });
    app.view.continue_from_frame = 50;
    app.queue_restart_then(TasCommand::ArmContinue);
    assert!(app.transport.is_running());
    app.track_mode_transitions();
    assert_eq!(app.history.list.len(), 1, "the ended take is saved");
    assert!(app.session.active.is_none());
    assert_eq!(
        app.session.pending,
        Some(crate::session::StartContext::Continue { splice: 50 })
    );
}

#[test]
fn disqualified_finish_does_not_stamp_fabricated_finish_time() {
    let mut app = idle_in_level_app(200);
    app.session.active = Some(crate::session::ActiveSession {
        kind: RecordingSessionKind::Rec,
        start_tick: 0,
        max_recorded_count: 200,
    });
    {
        let state = app.conn.shared.as_mut().unwrap().state_mut();
        state.mode = TasMode::Rec as u32;
        state.race_finish_tick = 180;
        state.race_finish_mode = TasMode::Rec as u32;
        state.race_finish_valid = 0;
        state.race_finish_time_bits = 1.5f32.to_bits();
        state
            .race_finish_seq
            .store(2, std::sync::atomic::Ordering::Release);
    }
    let msg = app
        .session
        .finish
        .observe(app.conn.shared.as_ref().unwrap().state())
        .expect("finish message");
    assert!(msg.contains("no official time"), "{msg}");
    let snapshot =
        recording::RecordingSnapshot::from_state(app.conn.shared.as_ref().unwrap().state());
    app.finalize_recording_session(&snapshot, 200);
    let entry = app.history.list.entries().last().unwrap();
    assert_eq!(entry.finish_time_cs, None);
    assert!(!entry.finish_time_exact);
    assert!(
        entry.label.starts_with("Recorded"),
        "disqualified run must not get a Finish label: {}",
        entry.label
    );
}

#[test]
fn finalize_recording_session_auto_stages_from_only_when_zero() {
    let mut app = idle_in_level_app(350);
    app.session.active = Some(crate::session::ActiveSession {
        kind: RecordingSessionKind::Rec,
        start_tick: 0,
        max_recorded_count: 350,
    });
    let snap = recording::RecordingSnapshot::from_state(app.conn.shared.as_ref().unwrap().state());
    assert_eq!(app.view.continue_from_frame, 0);
    assert!(app.finalize_recording_session(&snap, 350));
    assert_eq!(app.view.continue_from_frame, 350);
    assert_eq!(app.view.continue_from_text, "350");

    app.view.stage_continue_frame(120);
    app.session.active = Some(crate::session::ActiveSession {
        kind: RecordingSessionKind::Continue,
        start_tick: 120,
        max_recorded_count: 500,
    });
    app.conn.shared.as_mut().unwrap().state_mut().recorded_count = 500;
    let snap2 = recording::RecordingSnapshot::from_state(app.conn.shared.as_ref().unwrap().state());
    assert!(app.finalize_recording_session(&snap2, 500));
    assert_eq!(app.view.continue_from_frame, 120);
    assert_eq!(app.view.continue_from_text, "120");
}

#[test]
fn start_recording_session_resets_timeline_on_rec_only() {
    let mut app = idle_in_level_app(200);
    app.view.timeline = timeline::TimelineView::chosen(50, 150);
    app.session.pending = Some(crate::session::StartContext::Continue { splice: 100 });
    app.start_recording_session(100, 200);
    assert_eq!(app.view.timeline.start, 50);
    assert_eq!(app.view.timeline.end, 150);

    app.session.pending = Some(crate::session::StartContext::Rec);
    app.start_recording_session(0, 0);
    assert_eq!(app.view.timeline, timeline::TimelineView::default());
}

#[test]
fn cached_timer_anchor_invalidates_when_coords_change_with_same_count() {
    let mut app = idle_in_level_app(5);
    {
        let s = app.conn.shared.as_mut().unwrap().state_mut();
        s.level_id = u32::MAX;
        for i in 0..5 {
            s.rec_coords[i] = [1.0, 2.0, 3.0];
        }
        s.rec_coords[2] = [1.0, 2.0, 4.0];
    }
    assert_eq!(app.cached_timer_anchor(None), 2);

    {
        let s = app.conn.shared.as_mut().unwrap().state_mut();
        s.rec_coords[2] = [1.0, 2.0, 3.0];
        s.rec_coords[4] = [1.0, 2.0, 5.0];
    }
    assert_eq!(app.cached_timer_anchor(None), 4);
}

#[test]
#[ignore]
fn perf_hot_paths_measurement() {
    use std::hint::black_box;
    use std::time::Instant;

    fn report(name: &str, samples_ns: &mut [u128]) {
        samples_ns.sort_unstable();
        let min = samples_ns[0] as f64 / 1000.0;
        let med = samples_ns[samples_ns.len() / 2] as f64 / 1000.0;
        let p95 = samples_ns[(samples_ns.len() * 95) / 100] as f64 / 1000.0;
        let max = samples_ns[samples_ns.len() - 1] as f64 / 1000.0;
        println!(
            "BENCH {name}: n={} min={min:.2}us median={med:.2}us p95={p95:.2}us max={max:.2}us",
            samples_ns.len()
        );
    }

    let mut app = idle_in_level_app(65_536);
    {
        let s = app.conn.shared.as_mut().unwrap().state_mut();
        s.level_id = 0;
        s.level_epoch = 1;
        s.level_scan_epoch = 1;
        for i in 0..65_536 {
            let z = if i < 450 {
                53.6
            } else {
                53.6 + (i - 450) as f32 * 0.25
            };
            s.rec_coords[i] = [519.2, -1401.6, z];
            s.input_log[i] = match i % 29 {
                0..=9 => 0x01,
                10..=14 => 0x05,
                15..=22 => 0x02,
                _ => 0x10,
            };
        }
    }

    let _ = app.cached_timer_anchor(Some("FE"));
    let mut samples = Vec::with_capacity(100);
    for _ in 0..100 {
        let t0 = Instant::now();
        let anchor = app.cached_timer_anchor(Some("FE"));
        samples.push(t0.elapsed().as_nanos());
        black_box(anchor);
    }
    report("cached_timer_anchor_steady_65k", &mut samples);

    samples.clear();
    for step in 0..100u32 {
        app.conn.shared.as_mut().unwrap().state_mut().recorded_count = 60_000 + step;
        let t0 = Instant::now();
        let anchor = app.cached_timer_anchor(Some("FE"));
        samples.push(t0.elapsed().as_nanos());
        black_box(anchor);
    }
    report("cached_timer_anchor_rec_growing_60k", &mut samples);

    let sum_60k = (0..60_000u32).fold(0.0f32, |t, _| t + 0.01f32);
    samples.clear();
    for _ in 0..100 {
        let t0 = Instant::now();
        let ticks = tas_shared::race_clock::ticks(black_box(sum_60k), 70_000);
        samples.push(t0.elapsed().as_nanos());
        black_box(ticks);
    }
    report("race_clock_ticks_60k", &mut samples);

    let log_copy = app.conn.shared.as_ref().unwrap().state().input_log;
    samples.clear();
    for _ in 0..100 {
        let t0 = Instant::now();
        let runs = crate::panels::input_script::runs_from_log(black_box(&log_copy), 65_536);
        samples.push(t0.elapsed().as_nanos());
        black_box(runs);
    }
    report("runs_from_log_65k", &mut samples);

    let state_ref = app.conn.shared.as_ref().unwrap().state();
    samples.clear();
    for _ in 0..200 {
        let t0 = Instant::now();
        let id = tas_shared::resolved_level_id(black_box(state_ref));
        samples.push(t0.elapsed().as_nanos());
        black_box(id);
    }
    report("resolved_level_id", &mut samples);
}
