use eframe::egui;
use tas_shared::{TasCommand, TasMode};

use crate::history_runtime::BufferOperation;
use crate::panels::{history, transport};
use crate::transport_runtime::normalize_playback_speed;
use crate::{
    editor, game_connection, history_runtime, history_store, host, recording, session, settings,
    take_buffer, transport_runtime, ui_log, view,
};

pub(crate) fn stop_is_acknowledged(mode: u32, command_idle: bool) -> bool {
    mode == TasMode::Off as u32 && command_idle
}

pub(crate) struct TasApp {
    pub(crate) host: Box<dyn host::Host>,
    pub(crate) conn: game_connection::GameConnection,
    pub(crate) history: history_runtime::HistoryRuntime,
    pub(crate) take: take_buffer::TakeBuffer,
    pub(crate) editor: editor::Editor,
    pub(crate) transport: transport_runtime::TransportRuntime,
    pub(crate) session: session::Session,
    pub(crate) view: view::View,

    pub(crate) settings: settings::Settings,
    pub(crate) log_lines: ui_log::UiLog,
}

impl TasApp {
    pub(crate) fn blank(settings: settings::Settings) -> Self {
        Self::blank_with_host(settings, Box::new(host::RealHost))
    }

    pub(crate) fn blank_with_host(
        mut settings: settings::Settings,
        host: Box<dyn host::Host>,
    ) -> Self {
        settings.history_cap = settings.history_cap.max(1);
        let now = host.now();
        Self {
            conn: game_connection::GameConnection::new(now),
            host,
            history: history_runtime::HistoryRuntime::new(settings.history_cap),
            take: take_buffer::TakeBuffer::default(),
            log_lines: ui_log::UiLog::default(),
            editor: editor::Editor::default(),
            transport: transport_runtime::TransportRuntime::new(normalize_playback_speed(
                settings.playback_speed,
            )),
            settings,
            session: session::Session::default(),
            view: view::View::default(),
        }
    }

    pub(crate) fn new() -> Self {
        let mut app = Self::blank(settings::Settings::load());
        app.conn.open();
        if app.conn.shared.is_some() {
            app.conn.game_pid_seen = app.host.game_pid();
        }

        let history_dir = history_store::default_history_dir();
        let history_notices = app.history.open_stores(&history_dir);
        let recovery_store_notice = app
            .history
            .recovery_store
            .as_ref()
            .map(|store| format!("Crash recovery: {}", store.root().display()));
        app.log_lines = ui_log::UiLog::new(&history_dir);

        for msg in history_notices {
            app.push_log(&msg);
        }
        if let Some(msg) = recovery_store_notice {
            app.push_log(&msg);
        }
        let still_recording = app
            .conn
            .shared
            .as_ref()
            .is_some_and(|s| app.history.pending_checkpoint_is_live(s.state()));
        if still_recording {
            app.log_lines.push(
                "The game is still recording the unsaved take; it reaches history when it stops",
            );
        }
        let recovered_checkpoint = !still_recording
            && app
                .history
                .recover_pending_checkpoint_matching(None, &mut app.log_lines);
        app.history
            .persist_if_needed(app.host.now(), &mut app.log_lines);

        if recovered_checkpoint {
            app.history
                .clear_recovery_after_durable_persist(app.host.now(), &mut app.log_lines);
        }

        app.adopt_buffer_identity();
        if let Some(path) = std::env::var_os("SSB_INTERFACE_E2E_RECORDING") {
            let setup = (|| -> Result<(), String> {
                let splice = std::env::var("SSB_INTERFACE_E2E_SPLICE")
                    .map_err(|e| e.to_string())?
                    .parse::<u32>()
                    .map_err(|e| e.to_string())?;
                app.prepare_e2e_recording(std::path::Path::new(&path), splice)
            })();
            if let Err(error) = setup {
                eprintln!("UI E2E setup failed: {error}");
                std::process::exit(1);
            }
            app.push_log("UI E2E ready");
        }

        app
    }

    pub(crate) fn prepare_e2e_recording(
        &mut self,
        path: &std::path::Path,
        splice: u32,
    ) -> Result<(), String> {
        let shared = self.conn.shared.as_mut().ok_or("No game connection")?;
        if shared.mode_volatile() != TasMode::Off as u32 || !shared.command_idle() {
            return Err("Game must be stopped before UI fixture loading".into());
        }
        if splice > recording::RecordingFile::read_metadata(path)?.recorded_count {
            return Err("Splice outside recording".into());
        }
        tas_shared::level::check_recording_matches_live(
            &path.to_string_lossy(),
            shared.state().level_id,
        )?;
        if !self
            .take
            .load_file(shared.state_mut(), &mut self.log_lines, path)
        {
            return Err("Could not load UI fixture".into());
        }
        self.history
            .list
            .push_loaded_snapshot(shared.state(), path, self.take.stamps().cloned());
        self.apply_transport_action(transport::Action::SetContinueFrame(splice));
        Ok(())
    }

    pub(crate) fn playback_speed_for_settings(&self) -> f32 {
        normalize_playback_speed(self.transport.resume_or_playback_speed())
    }

    pub(crate) fn try_reconnect(&mut self) {
        if self.conn.try_reconnect() {
            self.conn.game_pid_seen = self.host.game_pid();
            self.editor.detach();
            self.push_log("Connected to TAS_Helper.dll shared memory");
            self.adopt_buffer_identity();
        }
    }

    pub(crate) fn adopt_buffer_identity(&mut self) {
        if self.take.identity.stamps.is_some() {
            return;
        }
        let Some(shared) = self.conn.shared.as_ref() else {
            return;
        };
        if !self.history.list.current_holds(shared.state()) {
            return;
        }
        self.adopt_selected_entry_stamps();
        self.push_log("The game's take is the selected history entry: using its stamps");
    }

    pub(crate) fn adopt_selected_entry_stamps(&mut self) {
        if self.take.adopt_current_entry(&self.history.list) {
            self.take
                .warn_live_mismatch(&mut self.log_lines, &self.history.list);
        }
    }

    pub(crate) fn push_log(&mut self, msg: &str) {
        self.log_lines.push(msg);
    }

    pub(crate) fn send_action_command(&mut self, command: TasCommand) {
        if matches!(command, TasCommand::Stop | TasCommand::Restart) {
            self.transport.clear_catchup();
            self.reset_continue_runtime_state();
        }
        if let Some(shared) = self.conn.shared.as_mut() {
            shared.send_command(command);
        }
        self.log_lines.push(format!("Sent: {:?}", command));
    }

    pub(crate) fn stop_active_session_for_load(&mut self) -> bool {
        let (mode, command_idle) = self
            .conn
            .shared
            .as_ref()
            .map(|s| (s.mode_volatile(), s.command_idle()))
            .unwrap_or((TasMode::Off as u32, true));
        let had_session = mode == TasMode::Rec as u32 || self.session.active.is_some();
        if stop_is_acknowledged(mode, command_idle) && !self.transport.is_running() {
            if had_session {
                if let Some((recorded, snap)) = self.conn.shared.as_ref().map(|s| {
                    (
                        s.recorded_count_volatile(),
                        recording::RecordingSnapshot::from_state(s.state()),
                    )
                }) {
                    self.finalize_recording_session(&snap, recorded);
                }
            }
            self.editor.detach();
            self.session.last_mode = TasMode::Off as u32;
            self.session.finish.clear(self.conn.live_finish_seq());
            self.sync_live_level();
            return true;
        }
        self.log_lines.push("Stopping active session before load");
        self.send_action_command(TasCommand::Stop);
        let deadline = self.host.now() + std::time::Duration::from_millis(250);
        let stopped = loop {
            let stopped = self
                .conn
                .shared
                .as_ref()
                .map(|s| stop_is_acknowledged(s.mode_volatile(), s.command_idle()))
                .unwrap_or(true);
            if stopped || self.host.now() >= deadline {
                break stopped;
            }
            self.host.wait(std::time::Duration::from_millis(2));
        };
        if !stopped {
            self.log_lines.push(
                "Load/restore refused: Stop was not acknowledged; recording buffer unchanged",
            );
            return false;
        }
        self.editor.detach();
        if had_session {
            if let Some((recorded, snap)) = self.conn.shared.as_ref().map(|s| {
                (
                    s.recorded_count_volatile(),
                    recording::RecordingSnapshot::from_state(s.state()),
                )
            }) {
                self.finalize_recording_session(&snap, recorded);
            }
        }
        self.session.last_mode = TasMode::Off as u32;
        self.session.finish.clear(self.conn.live_finish_seq());
        self.sync_live_level();
        true
    }

    pub(crate) fn sync_live_level(&mut self) {
        let Some(live) = self.conn.live_identity() else {
            return;
        };
        self.history.list.set_live_physics(live.physics);
        self.history.list.set_live_rider(live.rider);
        self.history.list.set_live_stamps(live.stamps);
        match live.level {
            game_connection::LiveLevel::Resolved(code) => self.history.list.set_live_level(code),
            game_connection::LiveLevel::Changed => self.history.list.enter_resolving(),
            game_connection::LiveLevel::Frozen => {}
        }
    }

    pub(crate) fn apply_transport_action(&mut self, cmd: transport::Action) {
        match cmd {
            transport::Action::Send(c) => self.send_action_command(c),
            transport::Action::RestartThen(c) => self.queue_restart_then(c),
            transport::Action::Undo => self.run_buffer_operation(BufferOperation::Undo),
            transport::Action::Redo => self.run_buffer_operation(BufferOperation::Redo),
            transport::Action::SetContinueFrame(frame) => {
                self.view.stage_continue_frame(frame);
            }
            transport::Action::SetResumeSpeed(spd) => {
                self.transport
                    .set_resume_speed(spd, self.conn.shared.as_mut());
                self.log_lines.push(format!("Resume speed: {}x", spd));
            }
            transport::Action::Log(msg) => {
                self.log_lines.push(msg);
            }
        }
    }

    pub(crate) fn apply_pending_input_edit(&mut self) {
        if !self.editor.has_pending() {
            return;
        }
        let mode = match self.conn.shared.as_ref() {
            Some(shared) => shared.state().mode,
            None => {
                self.editor.pending = editor::PendingEdit::None;
                return;
            }
        };
        if mode != TasMode::Off as u32 {
            if self.editor.wait_for_stop() {
                self.log_lines.push("[script] stopping run to apply edit…");
                self.send_action_command(TasCommand::Stop);
            }
            return;
        }
        if self
            .conn
            .shared
            .as_ref()
            .is_some_and(|shared| !shared.command_idle())
        {
            return;
        }
        let rearm = self.transport.running_command();
        if rearm.is_some() {
            self.reset_continue_runtime_state();
        }
        let Some(editor::Edit {
            events,
            commit,
            label,
        }) = self.editor.take_pending()
        else {
            return;
        };
        let shared = match self.conn.shared.as_mut() {
            Some(shared) => shared,
            None => return,
        };
        self.take.apply_edit(shared.state_mut(), &events);
        if commit {
            let snapshot = recording::RecordingSnapshot::from_state(shared.state());
            let label = if label.is_empty() {
                "Edited inputs".to_string()
            } else {
                label
            };
            let take_level = self
                .take
                .identity
                .level
                .clone()
                .or_else(|| self.history.list.live_level().map(str::to_string));
            self.history.list.push_edited_snapshot(
                snapshot,
                label,
                self.take.stamps().cloned(),
                take_level,
            );
        }
        if let Some(command) = rearm {
            self.log_lines
                .push(format!("{command:?} re-armed with the edited take"));
            self.queue_restart_then(command);
        }
    }

    pub(crate) fn check_game_health(&mut self) {
        if let Some(fc) = self.conn.sample_activity(self.host.now()) {
            self.on_dll_reinitialised(fc);
        }
        if !self.conn.health_check_due(self.host.now()) {
            return;
        }

        let mut pid = None;
        if self.conn.shared.is_some() {
            pid = self.host.game_pid();
            self.on_game_pid_observed(pid);
            if let Some(pid) = pid {
                self.conn.poll_crash_record(pid, &mut self.log_lines);
            }
        }

        if self.conn.stale_check_due()
            && pid.is_none()
            && (self.conn.shared.is_some() || self.host.game_pid().is_none())
        {
            self.disconnect_from_dead_game();
        }
    }

    pub(crate) fn save_recording_flow(&mut self) {
        let level = self.conn.level_for_save().map(str::to_string);
        let Some(shared) = self.conn.shared.as_ref() else {
            self.log_lines
                .push("Save ignored: not connected to the game");
            return;
        };
        if shared.recorded_count_volatile() == 0 {
            self.log_lines.push("Save ignored: nothing is recorded");
            return;
        }
        if let Some(path) = recording::save_dialog(
            self.host.as_ref(),
            shared.state(),
            &mut self.log_lines,
            level.as_deref(),
            self.take.stamps(),
        ) {
            self.history
                .list
                .push_save_marker(shared.state(), &path, self.take.stamps().cloned());
        }
    }

    pub(crate) fn load_recording_flow(&mut self) {
        let level_id = match self.conn.shared.as_ref() {
            Some(s) => tas_shared::resolved_level_id(s.state()).unwrap_or(u32::MAX),
            None => return,
        };
        let Some(path) = self.host.pick_load_path(level_id) else {
            return;
        };
        self.run_buffer_operation(BufferOperation::Load(path));
    }

    pub(crate) fn run_buffer_operation(&mut self, op: BufferOperation) {
        if matches!(op, BufferOperation::Undo | BufferOperation::Redo) {
            let game_in_game = self
                .conn
                .shared
                .as_ref()
                .map(|s| s.state().game_in_game != 0)
                .unwrap_or(false);
            let menu_hidden = crate::panels::history::rows_hidden(
                &self.history.list,
                !self.arming_allowed(),
                game_in_game,
            );
            if menu_hidden {
                return;
            }
            let recording_active = self.session.active.is_some()
                || self
                    .conn
                    .shared
                    .as_ref()
                    .is_some_and(|s| s.mode_volatile() == TasMode::Rec as u32);
            let nothing_to_step = match op {
                BufferOperation::Undo => self.history.list.undo_depth() == 0,
                BufferOperation::Redo => self.history.list.redo_depth() == 0,
                _ => false,
            };
            if !recording_active && nothing_to_step {
                return;
            }
        }
        if !self.stop_active_session_for_load() {
            return;
        }
        match op {
            BufferOperation::Undo | BufferOperation::Redo => {
                let undo = matches!(op, BufferOperation::Undo);
                let restored = self.take.restore_from(
                    self.conn.shared.as_mut().map(|s| s.state_mut()),
                    &mut self.history.list,
                    |h| if undo { h.undo() } else { h.redo() },
                );
                if restored.is_some() {
                    self.log_lines.push(if undo {
                        "Undo: restored previous recording"
                    } else {
                        "Redo: restored next recording"
                    });
                    self.take
                        .warn_live_mismatch(&mut self.log_lines, &self.history.list);
                }
            }
            BufferOperation::Restore { entry_id, fallback } => {
                let idx = match entry_id {
                    Some(id) => match self
                        .history
                        .list
                        .entries()
                        .iter()
                        .position(|e| e.entry_id == id)
                    {
                        Some(pos) => pos,
                        None => {
                            self.log_lines
                                .push("History restore aborted: that entry was evicted");
                            return;
                        }
                    },
                    None => fallback,
                };
                if !self.history.list.entry_on_current_level(idx) {
                    self.log_lines.push(format!(
                        "History restore refused: that entry is not for the \
                         current track ({})",
                        self.history.list.live_level().unwrap_or("resolving")
                    ));
                    return;
                }
                let Some(shared) = self.conn.shared.as_mut() else {
                    return;
                };
                let restored =
                    self.take
                        .restore_from(Some(shared.state_mut()), &mut self.history.list, |h| {
                            h.restore_index(idx)
                        });
                if let Some(count) = restored {
                    let label = self
                        .history
                        .list
                        .entries()
                        .get(idx)
                        .map(|entry| entry.label.clone())
                        .unwrap_or_else(|| format!("Entry {}", idx + 1));
                    self.log_lines.push(format!("History restore: {}", label));
                    self.take
                        .warn_live_mismatch(&mut self.log_lines, &self.history.list);
                    self.view.timeline.fit(count);
                }
            }
            BufferOperation::Load(path) => {
                let live_id = self
                    .conn
                    .shared
                    .as_ref()
                    .and_then(|s| tas_shared::resolved_level_id(s.state()))
                    .unwrap_or(u32::MAX);
                if let Err(msg) = tas_shared::level::check_recording_matches_live(
                    &path.to_string_lossy(),
                    live_id,
                ) {
                    self.log_lines.push(format!("Load refused: {}", msg));
                    return;
                }
                let Some(shared) = self.conn.shared.as_mut() else {
                    return;
                };
                if self
                    .take
                    .load_file(shared.state_mut(), &mut self.log_lines, &path)
                {
                    let _ = self.history.list.push_loaded_snapshot(
                        shared.state(),
                        &path,
                        self.take.stamps().cloned(),
                    );
                    if shared.state().recorded_count > 0 {
                        self.queue_restart_then(TasCommand::ArmPlay);
                    }
                }
            }
        }
    }
}

impl eframe::App for TasApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        crate::theme::CLEAR_COLOR
    }

    fn on_exit(&mut self) {
        self.settings.playback_speed = self.playback_speed_for_settings();
        self.settings.save();
        self.history
            .flush_on_exit(self.host.now(), &mut self.log_lines);
        self.log_lines.flush_to_file();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.update_frame(ctx);
    }
}

impl TasApp {
    pub(crate) fn update_frame(&mut self, ctx: &egui::Context) {
        self.sync_frame_state();
        self.track_mode_transitions();

        let had_keyboard_focus = ctx.wants_keyboard_input();

        self.show_menu_bar(ctx);
        self.show_game_exit_banner(ctx);
        self.show_log_panel(ctx);
        if self.show_connection_error(ctx) {
            let prev_panels = (self.settings.show_history, self.settings.show_log);
            let mut shortcut_actions = self.handle_shortcuts_with_focus(ctx, had_keyboard_focus);
            shortcut_actions.extend(self.poll_global_shortcuts());
            for cmd in shortcut_actions {
                self.apply_transport_action(cmd);
            }
            if (self.settings.show_history, self.settings.show_log) != prev_panels {
                ctx.request_repaint();
            }
            return;
        }

        let connected = self.conn.shared.is_some();
        if !connected {
            let prev_panels = (self.settings.show_history, self.settings.show_log);
            let mut shortcut_actions = self.handle_shortcuts_with_focus(ctx, had_keyboard_focus);
            shortcut_actions.extend(self.poll_global_shortcuts());
            for cmd in shortcut_actions {
                self.apply_transport_action(cmd);
            }
            if (self.settings.show_history, self.settings.show_log) != prev_panels {
                ctx.request_repaint();
            }
            return;
        }

        self.show_left_panel(ctx);
        let history_actions = self.show_history_panel(ctx);
        self.apply_history_actions(history_actions);

        self.editor.poll_script(&mut self.log_lines);
        self.apply_pending_input_edit();

        self.step_cycle(ctx);

        let was_running = self.transport.is_running();
        self.show_central_panel(ctx);
        self.apply_pending_input_edit();

        let prev_panels = (self.settings.show_history, self.settings.show_log);
        let mut shortcut_actions = self.handle_shortcuts_with_focus(ctx, had_keyboard_focus);
        shortcut_actions.extend(self.poll_global_shortcuts());
        for cmd in shortcut_actions {
            self.apply_transport_action(cmd);
        }
        if !was_running && self.transport.is_running() {
            self.step_cycle(ctx);
        }
        if (self.settings.show_history, self.settings.show_log) != prev_panels {
            ctx.request_repaint();
        }

        self.assert_playback_speed();
        self.scan_drift();

        self.conn.drain_dll_log(&mut self.log_lines);

        for w in self.history.list.take_warnings() {
            self.log_lines.push(format!("History: {}", w));
        }
        self.history
            .persist_if_needed(self.host.now(), &mut self.log_lines);

        self.schedule_repaint(ctx);
    }

    pub(crate) fn sync_frame_state(&mut self) {
        self.log_lines.flush_to_file();

        self.sync_live_level();

        self.check_game_health();
    }

    pub(crate) fn track_mode_transitions(&mut self) {
        let mode_probe = self.conn.shared.as_ref().map(|shared| {
            (
                shared.mode_volatile(),
                shared.recorded_count_volatile(),
                shared.state().continue_from_frame,
            )
        });
        if let Some((current_mode, recorded, continue_from)) = mode_probe {
            if current_mode == TasMode::Rec as u32
                && self.session.last_mode != TasMode::Rec as u32
                && self.session.pending_splice().is_some()
            {
                let splice = self.session.pending_splice().unwrap_or(continue_from);
                if self.take.trajectory_limit() >= splice {
                    if let Some(shared) = self.conn.shared.as_ref() {
                        self.view.drift.latch_pre_adoption_splice(
                            shared.state(),
                            splice as usize,
                            &mut self.log_lines,
                        );
                    }
                }
                if let Some(shared) = self.conn.shared.as_mut() {
                    take_buffer::TakeBuffer::adopt_replayed_prefix(shared.state_mut(), splice);
                }
            }
            if current_mode != self.session.last_mode {
                if self.session.last_mode == TasMode::Rec as u32
                    && current_mode != TasMode::Rec as u32
                {
                    if let Some((final_recorded, snap)) = self.conn.shared.as_ref().map(|shared| {
                        let snap = recording::RecordingSnapshot::from_state(shared.state());
                        let count = snap.recorded_count.max(recorded);
                        (count, snap)
                    }) {
                        self.finalize_recording_session(&snap, final_recorded);
                    }
                }
                if current_mode == TasMode::Rec as u32 {
                    self.start_recording_session(continue_from, recorded);
                    self.take.recorded_live(
                        &self.history.list,
                        self.conn.shared.as_ref().map(|s| s.state()),
                        self.conn.live_level_code(),
                    );
                    self.log_cont_resume_summary();
                    self.transport.clear_catchup();
                    self.transport.hand_over_to_rec(self.conn.shared.as_mut());
                    self.session.finish.restart(self.conn.live_finish_seq());
                }
                self.session.last_mode = current_mode;
            }
            if current_mode == TasMode::Rec as u32 {
                self.update_recording_recovery_progress(recorded);
                self.watch_finish_line();
            }
        }
    }

    pub(crate) fn watch_finish_line(&mut self) {
        let Some(shared) = self.conn.shared.as_ref() else {
            return;
        };
        if let Some(line) = self.session.finish.observe(shared.state()) {
            self.log_lines.push(line);
            self.apply_transport_action(transport::Action::Send(TasCommand::Stop));
        }
    }

    pub(crate) fn apply_history_actions(&mut self, history_actions: Vec<history::HistoryAction>) {
        if !history_actions.is_empty() {
            for action in history_actions {
                match action {
                    history::HistoryAction::Restore(idx) => {
                        let entry_id = self.history.list.entries().get(idx).map(|e| e.entry_id);
                        self.run_buffer_operation(BufferOperation::Restore {
                            entry_id,
                            fallback: idx,
                        });
                    }
                    history::HistoryAction::ClearSelection => {
                        self.history.list.clear_selection();
                    }
                    history::HistoryAction::SetPin(id, pinned) => {
                        self.history.list.set_pinned(id, pinned);
                    }
                    history::HistoryAction::Rename(id, name) => {
                        self.history.list.rename(id, name);
                    }
                }
            }
        }
    }

    pub(crate) fn assert_playback_speed(&mut self) {
        if self.transport.is_running() && !self.transport.owns_game() {
            return;
        }
        if let Some(shared) = self.conn.shared.as_mut() {
            if transport_runtime::foreign_owner(shared.state()) {
                return;
            }
            let mode = shared.mode_volatile();
            let target = self.transport.speed_to_assert(mode);
            let state = shared.state_mut();
            if state.playback_speed.to_bits() != target.to_bits() {
                state.playback_speed = target;
            }
        }
    }

    pub(crate) fn scan_drift(&mut self) {
        if let Some(shared) = self.conn.shared.as_ref() {
            self.view.drift.scan(
                shared.state(),
                self.take.trajectory_limit(),
                &mut self.log_lines,
            );
        }
    }
}
