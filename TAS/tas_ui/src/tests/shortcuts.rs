use super::*;
use crate::shortcuts::compute_global_key_edges;

fn press_key(app: &mut TasApp, key: Key, modifiers: Modifiers) -> Vec<transport::Action> {
    let ctx = egui::Context::default();
    let input = RawInput {
        events: vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }],
        ..Default::default()
    };

    let mut actions = Vec::new();
    let _ = ctx.run(input, |_ctx| {
        actions = app.handle_shortcuts(_ctx);
    });
    actions
}

fn action_has_command(actions: &[transport::Action], cmd: TasCommand) -> bool {
    actions
        .iter()
        .any(|a| matches!(a, transport::Action::Send(c) if *c == cmd))
}

fn action_has_restart_then(actions: &[transport::Action], cmd: TasCommand) -> bool {
    actions
        .iter()
        .any(|a| matches!(a, transport::Action::RestartThen(c) if *c == cmd))
}

fn action_has_log(actions: &[transport::Action], needle: &str) -> bool {
    actions
        .iter()
        .any(|a| matches!(a, transport::Action::Log(s) if s.contains(needle)))
}

#[test]
fn shortcut_f9_f10_arm_rec_and_play() {
    for (key, recorded, command, name) in [
        (Key::F9, 0, TasCommand::ArmRec, "F9"),
        (Key::F10, 100, TasCommand::ArmPlay, "F10"),
    ] {
        let mut app = idle_in_level_app(recorded);
        let actions = press_key(&mut app, key, Modifiers::NONE);
        assert!(action_has_restart_then(&actions, command), "{name}");
        assert!(action_has_log(&actions, name), "{name}");
    }
}

#[test]
fn shortcuts_are_inert_without_a_game() {
    let mut app = test_app();
    for key in [Key::F9, Key::F10, Key::F12] {
        let actions = press_key(&mut app, key, Modifiers::NONE);
        assert!(!action_has_restart_then(&actions, TasCommand::ArmRec));
        assert!(!action_has_restart_then(&actions, TasCommand::ArmPlay));
        assert!(!action_has_restart_then(&actions, TasCommand::ArmContinue));
        assert!(action_has_log(&actions, "not connected"));
    }
}

#[test]
fn shortcut_f11_and_space_stop() {
    for (key, name) in [(Key::F11, "F11"), (Key::Space, "Space")] {
        let mut app = test_app();
        let actions = press_key(&mut app, key, Modifiers::NONE);
        assert!(action_has_command(&actions, TasCommand::Stop), "{name}");
        assert!(action_has_log(&actions, name), "{name}");
    }
}

#[test]
fn shortcut_f8_marks_current_playback_tick_as_continue_from() {
    let mut app = idle_in_level_app(200);
    {
        let s = app.conn.shared.as_mut().unwrap().state_mut();
        s.mode = TasMode::Play as u32;
        s.playback_pos = 135;
    }
    let actions = press_key(&mut app, Key::F8, Modifiers::NONE);
    assert!(matches!(
        actions.first(),
        Some(transport::Action::SetContinueFrame(135))
    ));
    assert!(action_has_log(&actions, "From = 135t"));
}

#[test]
fn shortcut_f12_arms_continue() {
    let mut app = idle_in_level_app(100);
    app.view.continue_from_text = "50".into();
    let actions = press_key(&mut app, Key::F12, Modifiers::NONE);
    assert!(matches!(
        actions.first(),
        Some(transport::Action::SetContinueFrame(50))
    ));
    assert!(action_has_restart_then(&actions, TasCommand::ArmContinue));
    assert!(action_has_log(&actions, "F12"));
}

#[test]
fn shortcut_f5_sends_restart_in_level_and_logs_refusal_otherwise() {
    let mut disconnected = test_app();
    let actions = press_key(&mut disconnected, Key::F5, Modifiers::NONE);
    assert!(!action_has_command(&actions, TasCommand::Restart));
    assert!(action_has_log(&actions, "not connected"));

    let mut in_level = idle_in_level_app(100);
    let actions = press_key(&mut in_level, Key::F5, Modifiers::NONE);
    assert!(action_has_command(&actions, TasCommand::Restart));
    assert!(action_has_log(&actions, "F5 restart"));
}

#[test]
fn shortcut_ctrl_z_undoes() {
    let mut app = test_app();
    let actions = press_key(&mut app, Key::Z, Modifiers::CTRL);
    assert!(
        actions.iter().any(|a| matches!(a, transport::Action::Undo)),
        "Ctrl+Z must produce Undo action, got: {:?}",
        actions.len()
    );
    assert!(action_has_log(&actions, "Undo"), "Ctrl+Z must log Undo");
}

#[test]
fn shortcut_ctrl_y_redoes() {
    let mut app = test_app();
    let actions = press_key(&mut app, Key::Y, Modifiers::CTRL);
    assert!(
        actions.iter().any(|a| matches!(a, transport::Action::Redo)),
        "Ctrl+Y must produce Redo action"
    );
    assert!(action_has_log(&actions, "Redo"), "Ctrl+Y must log Redo");
}

#[test]
fn shortcut_shift_z_only_redoes() {
    for modifiers in [Modifiers::CTRL, Modifiers::MAC_CMD] {
        let mut app = test_app();
        let actions = press_key(
            &mut app,
            Key::Z,
            Modifiers {
                shift: true,
                ..modifiers
            },
        );
        assert_eq!(
            actions
                .iter()
                .filter(|a| matches!(a, transport::Action::Redo))
                .count(),
            1
        );
        assert!(!actions.iter().any(|a| matches!(a, transport::Action::Undo)));
    }
}

#[test]
fn zoom_in_shrinks_window() {
    let mut app = test_app();
    app.view.timeline = timeline::TimelineView::chosen(100, 1100);
    press_key(&mut app, Key::Plus, Modifiers::NONE);
    assert!(app.view.timeline.end - app.view.timeline.start < 1000);
}

#[test]
fn zoom_out_grows_window() {
    let mut app = test_app();
    app.view.timeline = timeline::TimelineView::chosen(100, 1100);
    press_key(&mut app, Key::Minus, Modifiers::NONE);
    assert!(app.view.timeline.end - app.view.timeline.start > 1000);
}

#[test]
fn zoom_in_clamps_to_min_window() {
    let mut app = test_app();
    app.view.timeline = timeline::TimelineView::chosen(500, 560);
    press_key(&mut app, Key::Plus, Modifiers::NONE);
    assert!(app.view.timeline.end - app.view.timeline.start >= 60);
}

#[test]
fn global_shortcut_edges_fire_only_on_press() {
    let mut prev = [false; 4];
    let edges = compute_global_key_edges([true, false, false, false], &mut prev);
    assert_eq!(edges, [true, false, false, false]);
    assert_eq!(prev, [true, false, false, false]);
    let edges = compute_global_key_edges([true, false, false, false], &mut prev);
    assert_eq!(edges, [false, false, false, false]);
    let edges = compute_global_key_edges([false, false, false, false], &mut prev);
    assert_eq!(edges, [false, false, false, false]);
    assert_eq!(prev, [false, false, false, false]);
    let edges = compute_global_key_edges([true, false, false, false], &mut prev);
    assert_eq!(edges, [true, false, false, false]);
}

fn only_log(actions: &[transport::Action]) -> String {
    match actions {
        [transport::Action::Log(line)] => line.clone(),
        other => panic!("expected a single log line, got {}", other.len()),
    }
}

#[test]
fn shortcuts_follow_the_button_rule() {
    let mut app = idle_in_level_app(100);
    app.conn.shared.as_mut().unwrap().state_mut().mode = TasMode::Rec as u32;

    let line = only_log(&app.shortcut_arm("Shortcut: F9 REC", TasCommand::ArmRec));
    assert!(
        line.contains("ignored") && line.contains("STOP first"),
        "{line}"
    );

    app.conn.shared.as_mut().unwrap().state_mut().mode = TasMode::Off as u32;
    app.conn.shared.as_mut().unwrap().state_mut().recorded_count = 0;
    let line = only_log(&app.shortcut_arm("Shortcut: F10 PLAY", TasCommand::ArmPlay));
    assert!(line.contains("nothing is recorded"), "{line}");

    app.conn.shared.as_mut().unwrap().state_mut().recorded_count = 100;
    app.view.continue_from_text = "abc".into();
    app.view.continue_from_frame = 40;
    let line = only_log(&app.shortcut_arm("Shortcut: F12 CONT", TasCommand::ArmContinue));
    assert!(line.contains("\"abc\""), "{line}");
    assert_eq!(
        (
            app.view.continue_from_text.as_str(),
            app.view.continue_from_frame
        ),
        ("abc", 40)
    );

    app.view.continue_from_text = "500".into();
    let actions = app.shortcut_arm("Shortcut: F12 CONT", TasCommand::ArmContinue);
    assert!(matches!(
        actions.as_slice(),
        [
            transport::Action::SetContinueFrame(100),
            transport::Action::Log(_),
            transport::Action::RestartThen(TasCommand::ArmContinue)
        ]
    ));
    assert_eq!(
        (
            app.view.continue_from_text.as_str(),
            app.view.continue_from_frame
        ),
        ("100", 100)
    );

    app.conn.cycle_advance_at = std::time::Instant::now() - std::time::Duration::from_secs(5);
    let line = only_log(&app.shortcut_arm("Global F9 (in-game): REC", TasCommand::ArmRec));
    assert!(line.contains("enter a level first"), "{line}");
}

#[test]
fn undo_and_redo_shortcuts_are_blocked_in_main_menu_without_live_level() {
    let mut app = idle_in_level_app(10);
    app.history.list.set_live_level(Some("FE"));
    app.history
        .list
        .push_snapshot(app.conn.shared.as_ref().unwrap().state(), "FE run 1");
    app.conn.shared.as_mut().unwrap().state_mut().recorded_count = 20;
    app.history
        .list
        .push_snapshot(app.conn.shared.as_ref().unwrap().state(), "FE run 2");
    app.conn.shared.as_mut().unwrap().state_mut().recorded_count = 30;
    app.history
        .list
        .push_snapshot(app.conn.shared.as_ref().unwrap().state(), "FE run 3");
    let _ = app.history.list.undo();
    app.history.list.clear_live_identity();
    assert!(app.history.list.undo_depth() > 0);
    assert!(app.history.list.redo_depth() > 0);

    app.conn.shared.as_mut().unwrap().state_mut().recorded_count = 0;
    app.conn.shared.as_mut().unwrap().state_mut().game_in_game = 0;
    app.conn.cycle_advance_at = std::time::Instant::now() - std::time::Duration::from_secs(5);

    app.apply_transport_action(transport::Action::Undo);
    app.apply_transport_action(transport::Action::Redo);
    assert_eq!(
        app.conn.shared.as_ref().unwrap().state().recorded_count,
        0,
        "Ctrl+Z/Ctrl+Y in Main Menu must not restore a track snapshot into the live buffer"
    );

    let mut rec_app = idle_in_level_app(50);
    rec_app.history.list.enter_resolving();
    rec_app.conn.shared.as_mut().unwrap().state_mut().mode = TasMode::Rec as u32;
    rec_app.apply_transport_action(transport::Action::Undo);
    rec_app.apply_transport_action(transport::Action::Redo);
    assert!(
        rec_app.conn.shared.as_ref().unwrap().command_idle(),
        "Ctrl+Z/Ctrl+Y while level is resolving must not stop an active recording"
    );
}

struct MockShortcutHost {
    f8_down: bool,
    use_latched: bool,
    latched: std::cell::Cell<u8>,
    game_pid: Option<u32>,
    fg_pid: Option<u32>,
}

impl crate::host::Host for MockShortcutHost {
    fn now(&self) -> std::time::Instant {
        std::time::Instant::now()
    }
    fn wait(&self, _d: std::time::Duration) {}
    fn key_is_down(&self, vk: i32) -> bool {
        vk == crate::win32::VK_F8 && self.f8_down
    }
    fn uses_latched_global_keys(&self) -> bool {
        self.use_latched
    }
    fn take_latched_global_keys(&self) -> u8 {
        self.latched.replace(0)
    }
    fn game_pid(&self) -> Option<u32> {
        self.game_pid
    }
    fn foreground_pid(&self) -> Option<u32> {
        self.fg_pid
    }
    fn pick_load_path(&self, _level_id: u32) -> Option<std::path::PathBuf> {
        None
    }
    fn pick_save_path(
        &self,
        _level: Option<&str>,
        _default_name: &str,
    ) -> Option<std::path::PathBuf> {
        None
    }
    fn open_file(&self, _path: &std::path::Path) {}
    fn open_folder(&self, _path: &std::path::Path) -> Result<(), String> {
        Ok(())
    }
    fn diagnostics_dir(&self) -> std::path::PathBuf {
        std::env::temp_dir()
    }
}

#[test]
fn global_f8_respects_foreground_covers_off_rec_and_aligned_play() {
    let mut app = TasApp::blank_with_host(
        settings::Settings::default(),
        Box::new(MockShortcutHost {
            f8_down: true,
            use_latched: false,
            latched: std::cell::Cell::new(0),
            game_pid: Some(42),
            fg_pid: Some(99),
        }),
    );
    let mut shared = TasSharedMemoryClient::new_test_mapping();
    shared.state_mut().game_in_game = 1;
    shared.state_mut().recorded_count = 600;
    shared.state_mut().mode = TasMode::Off as u32;
    app.conn.shared = Some(shared);
    app.conn.game_pid_seen = Some(42);
    assert!(app.poll_global_shortcuts().is_empty());

    app.view.prev_global_keys = [false; 5];
    app.host = Box::new(MockShortcutHost {
        f8_down: true,
        use_latched: false,
        latched: std::cell::Cell::new(0),
        game_pid: Some(42),
        fg_pid: Some(42),
    });
    let actions_off = app.poll_global_shortcuts();
    assert!(matches!(
        actions_off.first(),
        Some(transport::Action::SetContinueFrame(600))
    ));

    app.view.prev_global_keys = [false; 5];
    app.conn.shared.as_mut().unwrap().state_mut().mode = TasMode::Rec as u32;
    app.conn.shared.as_mut().unwrap().state_mut().recorded_count = 640;
    let actions_rec = app.poll_global_shortcuts();
    assert!(matches!(
        actions_rec.first(),
        Some(transport::Action::SetContinueFrame(640))
    ));

    app.view.prev_global_keys = [false; 5];
    {
        let s = app.conn.shared.as_mut().unwrap().state_mut();
        s.mode = TasMode::Play as u32;
        s.gate_align_rec = 300;
        s.gate_index = 320;
        s.playback_pos = 510;
    }
    let actions_play = app.poll_global_shortcuts();
    assert!(matches!(
        actions_play.first(),
        Some(transport::Action::SetContinueFrame(490))
    ));

    app.host = Box::new(MockShortcutHost {
        f8_down: true,
        use_latched: true,
        latched: std::cell::Cell::new(0),
        game_pid: Some(42),
        fg_pid: Some(42),
    });
    app.view.prev_global_keys = [false; 5];
    assert!(
        app.poll_global_shortcuts().is_empty(),
        "latched mode must not double-fire by also edge-detecting key_is_down before wakeup latches"
    );

    app.host = Box::new(MockShortcutHost {
        f8_down: false,
        use_latched: true,
        latched: std::cell::Cell::new(1u8 << 0),
        game_pid: Some(42),
        fg_pid: Some(42),
    });
    let actions_latched = app.poll_global_shortcuts();
    assert!(
        matches!(
            actions_latched.first(),
            Some(transport::Action::SetContinueFrame(490))
        ),
        "a latched quick tap released before update_frame must still fire once"
    );
    assert!(
        app.poll_global_shortcuts().is_empty(),
        "latched edge must be consumed and not fire twice"
    );
}
