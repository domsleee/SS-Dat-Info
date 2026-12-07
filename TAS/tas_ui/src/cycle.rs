use eframe::egui;
use tas_shared::TasCommand;

use crate::recording::RecordingSessionKind;
use crate::session::StartContext;
use crate::transport_runtime::{ArmRequest, CycleEvent};
use crate::{take_buffer, TasApp};

impl TasApp {
    pub(crate) fn reset_continue_runtime_state(&mut self) {
        self.session.cancel_pending();
        self.transport.cancel(self.conn.shared.as_mut());
    }

    fn save_divergence_report(&mut self, reason: &str) {
        let rec_gate = self.recording_gate();
        let Some(shared) = self.conn.shared.as_ref() else {
            return;
        };
        let state = shared.state();
        let live_gate = state.gate_index;
        let window = |coords: &[[f32; 3]], from: u32| -> Vec<[f32; 3]> {
            coords
                .iter()
                .skip(from as usize)
                .take(tas_shared::align::ALIGN_VERIFY_FRAMES as usize)
                .copied()
                .collect()
        };
        let report = serde_json::json!({
            "reason": reason,
            "recording_gate": rec_gate,
            "live_gate": live_gate,
            "recorded_count": state.recorded_count,
            "playback_pos": state.playback_pos,
            "physics_mode": shared.physics_mode(),
            "rider": shared.rider(),
            "recorded_from_gate": window(&state.rec_coords[..], rec_gate),
            "replayed_from_gate": window(&state.play_coords[..], live_gate),
        });
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let dir = self.host.diagnostics_dir();
        let path = dir.join(format!("divergence-{stamp}.json"));
        let written = std::fs::create_dir_all(&dir).and_then(|_| {
            std::fs::write(
                &path,
                serde_json::to_vec_pretty(&report).unwrap_or_default(),
            )
        });
        match written {
            Ok(()) => self.push_log(&format!("Divergence report saved to {}", path.display())),
            Err(e) => self.push_log(&format!("Divergence report could not be saved: {e}")),
        }
    }

    fn recording_gate(&self) -> u32 {
        self.conn
            .shared
            .as_ref()
            .map_or(0, |shared| take_buffer::recording_gate(shared.state()))
    }

    pub(crate) fn queue_restart_then(&mut self, command: TasCommand) {
        let replacing = match self.transport.running_command() {
            Some(running) if running == command => {
                self.log_lines
                    .push(format!("{command:?} ignored: it is already in progress"));
                return;
            }
            Some(running) => Some(running),
            None => None,
        };
        self.check_game_health();
        let state = self.conn.shared.as_ref().map(|s| s.state());
        let request = ArmRequest {
            command,
            arming_allowed: self.arming_allowed(),
            recorded: state.map_or(0, |s| s.recorded_count),
            continue_from_frame: self.view.continue_from_frame,
            gate: self.recording_gate(),
            input_model: self.take.input_model(state),
            trajectory_ticks: self.take.trajectory_limit(),
        };
        let mismatch = || {
            state.and_then(|state| {
                self.take
                    .replay_mismatch(state, self.history.list.live_rider())
            })
        };
        let Some(request) = request.resolve(mismatch, &mut self.log_lines) else {
            return;
        };

        if let Some(running) = replacing {
            self.log_lines
                .push(format!("{command:?} replaces the {running:?} in progress"));
            self.transport.clear_catchup();
            self.reset_continue_runtime_state();
        }

        let pending = match request.command {
            TasCommand::ArmContinue => Some(StartContext::Continue {
                splice: request.continue_from_frame,
            }),
            TasCommand::ArmPlay => None,
            _ => {
                self.editor.detach();
                Some(StartContext::Rec)
            }
        };
        self.session.expect(pending, self.conn.live_finish_seq());
        self.transport.start(
            request,
            self.settings.cont_catchup_speed,
            self.conn.shared.as_mut(),
            self.host.now(),
            &mut self.log_lines,
        );
    }

    pub(crate) fn step_cycle(&mut self, ctx: &egui::Context) {
        let event = self.transport.step(
            self.conn.shared.as_mut(),
            self.host.as_ref(),
            &mut self.log_lines,
        );
        match event {
            None | Some(CycleEvent::Done) | Some(CycleEvent::Lost) => {}
            Some(CycleEvent::Yielded) => {
                ctx.request_repaint_after(self.transport.cycle_poll_delay(self.host.now()))
            }
            Some(CycleEvent::Stalled) => {
                if let Some(shared) = self.conn.shared.as_mut() {
                    shared.send_command(TasCommand::Stop);
                }
                self.abort_cycle();
            }
            Some(CycleEvent::Aborted { reason }) => {
                if reason.contains("diverged") {
                    self.save_divergence_report(&reason);
                }
                self.abort_cycle();
            }
        }
    }

    fn abort_cycle(&mut self) {
        self.transport
            .restore_speed_after_abort(self.conn.shared.as_mut());
        self.reset_continue_runtime_state();
    }

    pub(crate) fn log_cont_resume_summary(&mut self) {
        use tas_shared::transport::CompletedVia;
        let Some(session) = self.session.active else {
            return;
        };
        if session.kind != RecordingSessionKind::Continue {
            return;
        }
        let (attempts, via) = self
            .transport
            .last_outcome
            .take()
            .unwrap_or((1, CompletedVia::Unjudged));
        let verdict = match via {
            CompletedVia::Matched => "trajectory matched",
            CompletedVia::Unjudged => "nothing to watch",
        };
        self.push_log(&format!(
            "CONT resumed at frame {} after {} attempt{} — {}",
            session.start_tick,
            attempts,
            if attempts == 1 { "" } else { "s" },
            verdict,
        ));
    }

    pub(crate) fn arming_allowed(&self) -> bool {
        self.conn.arming_allowed(self.host.now())
    }
}
