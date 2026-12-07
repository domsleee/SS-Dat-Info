use super::editing::delete_the_left_block;
use super::*;

#[test]
fn cont_over_an_edit_adopts_the_replayed_prefix() {
    let mut h = Harness::with_standard_take();
    let n = h.state().recorded_count as usize;
    let recorded = h.state().rec_coords[..n].to_vec();
    delete_the_left_block(&mut h);

    h.click("transport.from");
    h.clear_field();
    h.type_text("150");
    h.game().delays.push((TasCommand::ArmContinue, 4));
    h.game().keyboard = Box::new(|i| if (160..190).contains(&i) { LEFT } else { 0 });
    h.click("transport.cont");
    h.run_until("the watcher approves the prefix", 1000, |h| {
        !h.app.transport.is_running()
    });
    assert!(!h.aborted(), "{}", h.log());
    assert_eq!(
        (h.mode(), h.state().continue_from_frame),
        (TasMode::Play, 150)
    );
    h.run_game_until("the splice, then REC", |s| {
        s.continue_from_frame == 0 && s.mode == TasMode::Rec as u32 && s.recorded_count >= 160
    });
    let rec_gate = h.rec_gate();
    let live_gate = *h.game().live_gates.last().unwrap() as usize;
    assert_ne!(rec_gate, live_gate);
    let own = h.state().rec_coords[150..160].to_vec();

    h.frame();
    let s = h.state();
    assert_eq!(s.rec_coords[..rec_gate], recorded[..rec_gate], "spawn kept");
    assert_eq!(
        s.rec_coords[rec_gate..150],
        s.play_coords[live_gate..live_gate + 150 - rec_gate],
        "the replayed prefix is the take's trajectory"
    );
    assert_ne!(
        s.rec_coords[111..150],
        recorded[111..150],
        "past the edit it moved"
    );
    assert_eq!(s.rec_coords[150..160], own[..], "REC's own ticks untouched");

    h.click("transport.stop");
    h.run_until("REC stops", 100, |h| h.app.session.active.is_none());
    let entry = h.app.history.list.entries().last().unwrap();
    assert_eq!(entry.start_tick, 150);
    assert!(entry.label.starts_with("Continued from"), "{}", entry.label);
    assert_eq!(entry.stamps.trajectory_ticks, None, "the new take is whole");
    let n = h.state().recorded_count as usize;
    let (input, coords) = (h.input(), h.state().rec_coords[..n].to_vec());
    let index = h.app.history.list.current_index().unwrap();
    let snapshot = h.app.history.list.restore_index(index).unwrap();
    assert_eq!(snapshot.input_log[..n], input[..]);
    assert_eq!(snapshot.rec_coords[..n], coords[..]);

    h.play();
    assert!(!h.aborted(), "{}", h.log());
    assert!(h.replay_matches_take());
    assert_eq!(h.app.view.drift.tracker.max_drift(), 0.0);
}

#[test]
fn the_splice_is_judged_after_the_prefix_is_adopted() {
    let mut h = Harness::with_standard_take();
    delete_the_left_block(&mut h);
    h.click("transport.from");
    h.clear_field();
    h.type_text("150");
    h.game().delays.push((TasCommand::ArmContinue, 4));
    h.click("transport.cont");
    h.run_until("the watcher approves the prefix", 1000, |h| {
        !h.app.transport.is_running()
    });
    h.run_game_until("the splice, then REC", |s| {
        s.continue_from_frame == 0 && s.mode == TasMode::Rec as u32 && s.recorded_count >= 160
    });
    assert_eq!(h.log_count("CONT splice"), 0);
    h.frame();
    assert_eq!(
        h.log_count("CONT splice 150: X=0.000000000 Z=0.000000000"),
        1,
        "{}",
        h.log()
    );
    assert_eq!(h.log_count("CONT splice"), 1);
}

#[test]
fn unedited_cont_splice_does_not_mask_real_splice_drift() {
    let mut app = crate::tests::test_app();
    let mut shared = tas_shared::TasSharedMemoryClient::new_test_mapping();
    {
        let s = shared.state_mut();
        s.arm_generation = 7;
        s.recorded_count = 100;
        for (t, slot) in s.rec_coords[..100].iter_mut().enumerate() {
            *slot = if t < 10 {
                [1.0, 2.0, 3.0]
            } else {
                [t as f32, 0.0, 0.0]
            };
        }
        s.gate_index = 12;
        s.capture_ok = 1;
        for (k, slot) in s.play_coords[12..82].iter_mut().enumerate() {
            *slot = [(10 + k) as f32, 0.0, 0.0];
        }
        s.play_coords[81][0] += 0.5;
        s.playback_pos = 82;
        s.segment_start_frame = 80;
        s.mode = TasMode::Rec as u32;
        s.continue_from_frame = 0;
    }
    app.conn.shared = Some(shared);
    app.session.last_mode = TasMode::Play as u32;
    app.session.pending = Some(crate::session::StartContext::Continue { splice: 80 });

    app.track_mode_transitions();
    app.scan_drift();

    let s = app.conn.shared.as_ref().unwrap().state();
    assert_eq!(
        s.rec_coords[79],
        [79.5, 0.0, 0.0],
        "CONT adopts the replayed prefix so the saved take is one continuous run"
    );
    assert!(
        app.log_lines
            .lines()
            .iter()
            .any(|l| l.contains("CONT splice 80: X=0.500000000 Z=0.000000000")),
        "{:?}",
        app.log_lines.lines()
    );
    assert!(app.view.drift.tracker.banner_visible(s));
    app.scan_drift();
    assert!(
        app.view
            .drift
            .tracker
            .banner_visible(app.conn.shared.as_ref().unwrap().state()),
        "latched splice mismatch must survive subsequent REC frames after adoption"
    );
}

#[test]
fn cont_splice_with_failed_capture_keeps_existing_trajectory() {
    let mut app = crate::tests::test_app();
    let mut shared = tas_shared::TasSharedMemoryClient::new_test_mapping();
    {
        let s = shared.state_mut();
        s.arm_generation = 8;
        s.recorded_count = 100;
        for (t, slot) in s.rec_coords[..100].iter_mut().enumerate() {
            *slot = if t < 10 {
                [1.0, 2.0, 3.0]
            } else {
                [t as f32, 0.0, 0.0]
            };
        }
        s.gate_index = 12;
        s.capture_ok = 0;
        s.play_coords[12..82].fill([999.0, 999.0, 999.0]);
        s.playback_pos = 82;
        s.segment_start_frame = 80;
        s.mode = TasMode::Rec as u32;
        s.continue_from_frame = 0;
    }
    app.conn.shared = Some(shared);
    app.session.last_mode = TasMode::Play as u32;
    app.session.pending = Some(crate::session::StartContext::Continue { splice: 80 });

    app.track_mode_transitions();
    let s = app.conn.shared.as_ref().unwrap().state();
    assert_eq!(s.rec_coords[50], [50.0, 0.0, 0.0]);
    assert_eq!(s.rec_coords[79], [79.0, 0.0, 0.0]);
}

#[test]
fn paste_race_time_and_f12_in_same_frame_arms_cont_at_pasted_time() {
    let mut h = Harness::with_standard_take();
    let anchor = h.app.current_timer_anchor();
    let expected = (anchor + 100).min(h.state().recorded_count);
    assert!(expected > 0);

    h.click("transport.from");
    h.clear_field();
    h.frame_with(
        vec![
            Event::Paste("0:01.00".into()),
            Event::Key {
                key: Key::F12,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
        ],
        Modifiers::NONE,
    );
    assert_eq!(
        h.app.view.continue_from_frame, expected,
        "same-frame Paste + F12 must resolve the pasted race time before arming CONT"
    );
    assert_eq!(
        h.app.transport.running_command(),
        Some(TasCommand::ArmContinue),
        "same-frame Paste + F12 must arm ArmContinue, not ArmRec"
    );
}

#[test]
fn end_button_in_off_mode_targets_recorded_end_even_after_partial_playback() {
    let mut h = Harness::with_standard_take();
    let total = h.state().recorded_count;
    assert!(total > 100);
    h.app.conn.shared.as_mut().unwrap().state_mut().playback_pos = 42;
    h.app.view.stage_continue_frame(10);
    h.frame();
    h.click("transport.snap");
    assert_eq!(
        h.app.view.continue_from_frame, total,
        "End button in Off mode must jump to recorded_count, not stale playback_pos"
    );
}
