use tas_shared::TasMode;

use crate::recording;
use crate::TasApp;

impl TasApp {
    pub(crate) fn on_dll_reinitialised(&mut self, fc: u32) {
        let current_pid = self.host.game_pid();
        self.on_dll_reinitialised_with(fc, current_pid);
    }

    pub(crate) fn on_dll_reinitialised_with(&mut self, fc: u32, current_pid: Option<u32>) {
        let expected_for = self.conn.expect_ring_restart.take();
        let same_relaunch =
            expected_for.is_some() && current_pid.is_none_or(|pid| Some(pid) == expected_for);
        if same_relaunch {
            self.push_log(&format!(
                "TAS_Helper.dll re-initialised its shared memory (frame counter {} → {})",
                self.conn.cycle_fc, fc
            ));
            self.conn.rebaseline(fc);
            self.conn.log_read_cursor = 0;
            return;
        }
        let why = format!(
            "TAS_Helper.dll re-initialised its shared memory (frame counter {} → {}, \
             pid {:?}, expected {:?}): the game was restarted with tas_ui open — \
             resetting the session view",
            self.conn.cycle_fc, fc, current_pid, expected_for
        );
        self.reset_session_view_for_new_game(&why, fc, false);
        self.conn.log_read_cursor = 0;
        self.conn.game_pid_seen = current_pid;
    }

    pub(crate) fn on_game_process_changed(&mut self, old_pid: u32, new_pid: u32) {
        let fc = self
            .conn
            .shared
            .as_ref()
            .map_or(0, |shared| shared.frame_count_volatile());
        let old_never_ticked = self.conn.cycle_fc == 0;
        let mapping_is_old = !old_never_ticked && fc >= self.conn.cycle_fc;
        let stale_mode = self
            .conn
            .shared
            .as_ref()
            .map_or(TasMode::Off as u32, |shared| shared.mode_volatile());
        let take_saved = if mapping_is_old && self.session.active.is_some() {
            self.capture_take_from_mapping(
                "The game process that owned the recording in progress is gone",
            )
        } else {
            false
        };
        if mapping_is_old {
            self.conn
                .report_game_exit(old_pid, take_saved, &mut self.log_lines);
        }
        let why = format!(
            "Supreme.exe was replaced (pid {old_pid} → {new_pid}) with tas_ui still mapped: \
             resetting the session view"
        );
        self.reset_session_view_for_new_game(&why, fc, mapping_is_old);
        if mapping_is_old {
            self.session.last_mode = stale_mode;
        }
        if mapping_is_old && !old_never_ticked {
            self.conn.expect_ring_restart = Some(new_pid);
        } else {
            self.conn.expect_ring_restart = None;
            self.conn.log_read_cursor = 0;
        }
    }

    fn reset_view_for_game_boundary(&mut self) {
        self.editor.detach();
        self.take.replace_identity(Default::default());
        self.session.finish.clear(self.conn.live_finish_seq());
        self.session.finish.baseline_armed = false;
        self.view.drift = crate::view::DriftView::default();
        self.history.list.clear_live_identity();
    }

    fn reset_session_view_for_new_game(&mut self, why: &str, fc: u32, mapping_is_old: bool) {
        self.push_log(why);
        if self.session.active.is_some() {
            if mapping_is_old {
                self.capture_take_from_mapping(
                    "The game process that owned the recording in progress is gone",
                );
            } else {
                let owner = self.session.active.take();
                self.push_log(
                    "The recording in progress was lost with the old game process; \
                     recovering its last checkpoint",
                );
                if self.history.recover_pending_checkpoint_matching(
                    owner.map(|o| o.owner()),
                    &mut self.log_lines,
                ) {
                    self.history
                        .clear_recovery_after_durable_persist(self.host.now(), &mut self.log_lines);
                }
            }
        }
        self.conn.reset_for_new_game(fc);
        self.transport.clear_catchup();
        self.session.pending = None;
        self.transport
            .forget_for_new_game(self.conn.shared.as_mut(), mapping_is_old);
        self.reset_view_for_game_boundary();
        self.session.last_mode = TasMode::Off as u32;
    }

    fn capture_take_from_mapping(&mut self, why: &str) -> bool {
        if self.session.active.is_none() {
            return false;
        }
        let capture = self.conn.shared.as_ref().map(|shared| {
            let snapshot = recording::RecordingSnapshot::from_state(shared.state());
            let recorded = snapshot.recorded_count;
            (snapshot, recorded)
        });
        if let Some((snapshot, recorded)) = capture {
            self.push_log(&format!(
                "{why} — captured its {recorded} ticks from shared memory"
            ));
            self.finalize_recording_session(&snapshot, recorded);
            return true;
        }
        false
    }

    pub(crate) fn on_game_pid_observed(&mut self, pid: Option<u32>) {
        match pid {
            Some(pid) => {
                if let Some(seen) = self.conn.game_pid_seen {
                    if seen != pid {
                        self.on_game_process_changed(seen, pid);
                    }
                }
                self.conn.game_pid_seen = Some(pid);
            }
            None => {
                let Some(dead) = self.conn.game_pid_seen else {
                    return;
                };
                let mut take_saved = false;
                if self.session.active.is_some() {
                    take_saved = self.capture_take_from_mapping("Game exited during a recording");
                    self.session.last_mode = self
                        .conn
                        .shared
                        .as_ref()
                        .map_or(TasMode::Off as u32, |shared| shared.mode_volatile());
                }
                self.conn
                    .report_game_exit(dead, take_saved, &mut self.log_lines);
            }
        }
    }

    pub(crate) fn disconnect_from_dead_game(&mut self) {
        self.push_log("Game process not found — disconnecting shared memory");
        self.capture_take_from_mapping("Game exited during a recording");
        self.conn.disconnect();
        self.transport.clear_catchup();
        self.reset_continue_runtime_state();
        self.reset_view_for_game_boundary();
        self.session.last_mode = TasMode::Off as u32;
    }
}
