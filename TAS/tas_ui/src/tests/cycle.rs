use super::*;

#[test]
fn cont_with_no_recording_does_not_arm_catchup() {
    let mut app = test_app();
    app.transport.playback_speed = 1.0;
    app.settings.cont_catchup_speed = 32.0;
    app.queue_restart_then(TasCommand::ArmContinue);
    assert!(
        app.transport.resume_speed.is_none(),
        "CONT without recording must not engage catchup speed"
    );
    assert!(
        (app.transport.playback_speed - 1.0).abs() < 0.001,
        "playback_speed must remain at pre-CONT value, got {}",
        app.transport.playback_speed
    );
    assert!(
        !app.transport.is_running(),
        "CONT without recording must not arm a controller"
    );
}

#[test]
fn cont_from_zero_records_a_fresh_take() {
    for (recorded, from) in [(100, 0), (0, 0), (0, 40)] {
        let mut app = idle_in_level_app(recorded);
        app.transport.playback_speed = 1.0;
        app.settings.cont_catchup_speed = 32.0;
        app.view.continue_from_frame = from;
        app.queue_restart_then(TasCommand::ArmContinue);
        assert!(
            app.transport.is_running(),
            "recorded={recorded} from={from}: nothing armed"
        );
        assert_eq!(app.session.pending, Some(crate::session::StartContext::Rec));
        assert!(
            app.transport.resume_speed.is_none(),
            "a fresh take must not catch up"
        );
        assert!((app.transport.playback_speed - 1.0).abs() < 0.001);
    }
}

#[test]
fn a_cycle_takes_the_finish_baseline_when_it_starts() {
    let mut app = idle_in_level_app(100);
    app.conn
        .shared
        .as_mut()
        .unwrap()
        .state_mut()
        .race_finish_seq
        .store(4, std::sync::atomic::Ordering::Release);
    app.view.continue_from_frame = 50;
    app.session.finish.seen_seq = 0;
    app.queue_restart_then(TasCommand::ArmContinue);
    assert!(app.transport.is_running());
    assert_eq!(app.session.finish.seen_seq, 2);
    assert!(app.session.finish.baseline_armed);
    app.transport.state = crate::transport_runtime::TransportState::Idle;
    let state = app.conn.shared.as_mut().unwrap().state_mut();
    state.race_finish_tick = 60;
    state.race_finish_mode = TasMode::Rec as u32;
    state.race_finish_valid = 1;
    state.race_finish_time_bits = 10.0f32.to_bits();
    state
        .race_finish_seq
        .store(6, std::sync::atomic::Ordering::Release);
    state.mode = TasMode::Rec as u32;
    state.recorded_count = 61;
    app.track_mode_transitions();
    assert_eq!(
        app.session.finish.seen_seq, 2,
        "REC keeps the cycle's baseline"
    );
    assert!(!app.session.finish.baseline_armed);
    app.watch_finish_line();
    assert_eq!(app.session.finish.at_tick, Some(60));
}

#[test]
fn the_buffer_model_falls_back_to_the_dll_when_nothing_was_loaded() {
    let mut app = test_app();
    let mut shared = TasSharedMemoryClient::new_test_mapping();
    shared.state_mut().input_model = tas_shared::TAS_INPUT_MODEL_HELD;
    app.conn.shared = Some(shared);
    app.take.identity.stamps = None;
    assert_eq!(
        app.take
            .input_model(app.conn.shared.as_ref().map(|s| s.state())),
        tas_shared::TAS_INPUT_MODEL_HELD
    );
    app.take.identity.stamps = Some(crate::recording::IdentityStamps::default());
    assert_eq!(
        app.take
            .input_model(app.conn.shared.as_ref().map(|s| s.state())),
        tas_shared::TAS_INPUT_MODEL_INJECTED,
        "a loaded take without a stamp is injected"
    );
}

#[test]
fn play_and_cont_refuse_a_take_from_another_track() {
    let arm = |take: Option<&str>, live: u32, command: TasCommand| {
        let mut app = idle_in_level_app(100);
        app.conn.shared.as_mut().unwrap().state_mut().level_id = live;
        app.view.continue_from_frame = 50;
        app.take.identity.level = take.map(Into::into);
        app.queue_restart_then(command);
        app.transport.is_running()
    };
    let (fe, ve) = (0, 6);
    assert!(!arm(Some("FE"), ve, TasCommand::ArmPlay));
    assert!(!arm(Some("FE"), ve, TasCommand::ArmContinue));
    assert!(arm(Some("FE"), ve, TasCommand::ArmRec), "REC records here");
    assert!(arm(Some("FE"), fe, TasCommand::ArmPlay));
    assert!(
        arm(Some("FE"), u32::MAX, TasCommand::ArmPlay),
        "unknown track"
    );
}

#[test]
fn play_refuses_another_rider_or_precision() {
    let arm = |take_rider: &str, take_cw: u32, live_cw: u32| {
        let mut app = idle_in_level_app(100);
        let state = app.conn.shared.as_mut().unwrap().state_mut();
        state.level_id = u32::MAX;
        state.fpu_control_word = live_cw;
        app.history
            .list
            .set_live_rider(Some("Vincent · regular".into()));
        app.take.identity.rider = Some(take_rider.into());
        app.take.identity.stamps = Some(crate::recording::IdentityStamps {
            fpu_control_word: Some(take_cw),
            ..Default::default()
        });
        app.queue_restart_then(TasCommand::ArmPlay);
        app.transport.is_running()
    };
    assert!(!arm("Keith · regular", 0x027F, 0x027F), "another character");
    assert!(!arm("Vincent · goofy", 0x027F, 0x027F), "another stance");
    assert!(
        !arm("Vincent · regular", 0x027F, 0x007F),
        "53-bit take, 24-bit game"
    );
    assert!(arm("Vincent · regular", 0x027F, 0x027F));
    assert!(
        arm("Vincent · regular", 0x027F, 0),
        "live precision not sampled yet"
    );
}

#[test]
fn a_cont_summary_never_reports_an_earlier_cycles_outcome() {
    use tas_shared::transport::CompletedVia;
    let mut app = idle_in_level_app(100);
    app.transport.last_outcome = Some(CompletedVia::Matched);
    app.view.continue_from_frame = 50;
    app.queue_restart_then(TasCommand::ArmContinue);
    assert!(app.transport.is_running());
    let state = app.conn.shared.as_mut().unwrap().state_mut();
    state.mode = TasMode::Rec as u32;
    state.recorded_count = 51;
    app.track_mode_transitions();
    let summary = app
        .log_lines
        .lines()
        .iter()
        .find(|l| l.contains("CONT resumed at frame 50"))
        .cloned()
        .expect("a summary");
    assert!(summary.contains("nothing to watch"), "{summary}");
}

#[test]
fn arm_play_preserves_staged_continue_from_frame() {
    let mut app = idle_in_level_app(200);
    app.view.stage_continue_frame(145);
    app.queue_restart_then(TasCommand::ArmPlay);
    assert!(app.transport.is_running());
    assert_eq!(app.view.continue_from_frame, 145);
    assert_eq!(app.view.continue_from_text, "145");
}

#[test]
fn refused_replacement_arm_keeps_running_cont_and_catchup_intact() {
    let mut app = idle_in_level_app(200);
    app.transport.playback_speed = 1.0;
    app.settings.cont_catchup_speed = 64.0;
    app.view.stage_continue_frame(120);
    app.queue_restart_then(TasCommand::ArmContinue);
    assert!(app.transport.is_running());
    assert_eq!(app.transport.resume_speed, Some(1.0));

    app.conn.shared.as_mut().unwrap().state_mut().level_id = 6;
    app.take.identity.level = Some("FE".into());
    app.queue_restart_then(TasCommand::ArmPlay);
    assert_eq!(
        app.transport.running_command(),
        Some(TasCommand::ArmContinue)
    );
    assert_eq!(app.transport.resume_speed, Some(1.0));
}

#[test]
fn foreign_owner_playback_speed_is_never_overwritten_and_restart_cancels_cycle() {
    let mut app = idle_in_level_app(200);
    {
        let state = app.conn.shared.as_mut().unwrap().state_mut();
        state.owner_pid = std::process::id().wrapping_add(1).max(1);
        state.playback_speed = 16.0;
    }
    app.transport.playback_speed = 0.5;
    app.assert_playback_speed();
    assert_eq!(
        app.conn.shared.as_ref().unwrap().state().playback_speed,
        16.0,
        "foreign controller's playback speed must not be overwritten"
    );

    app.queue_restart_then(TasCommand::ArmPlay);
    assert!(app.transport.is_running());
    assert_eq!(
        app.conn.shared.as_ref().unwrap().state().playback_speed,
        16.0,
        "unowned start must not overwrite playback speed before acquisition"
    );
    app.send_action_command(TasCommand::Restart);
    assert!(
        !app.transport.is_running(),
        "direct Restart must cancel any running cycle instead of stranding it"
    );
}
