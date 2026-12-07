use tas_shared::{TasMode, TasSharedState};

use crate::history_runtime::CheckpointOwner;
use crate::recording::{self, RecordingSessionKind};
use crate::TasApp;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ActiveSession {
    pub(crate) kind: RecordingSessionKind,
    pub(crate) start_tick: u32,
    pub(crate) max_recorded_count: u32,
}

impl ActiveSession {
    pub(crate) fn owner(&self) -> CheckpointOwner {
        CheckpointOwner {
            kind: self.kind,
            start_tick: self.start_tick,
            max_recorded_count: self.max_recorded_count,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum StartContext {
    Rec,
    Continue { splice: u32 },
}

#[derive(Default)]
pub(crate) struct FinishWatch {
    pub(crate) seen_seq: u32,
    pub(crate) baseline_armed: bool,
    pub(crate) at_tick: Option<u32>,
    pub(crate) hud_cs: Option<u32>,
    pub(crate) valid: bool,
}

impl FinishWatch {
    pub(crate) fn restart(&mut self, live_seq: u32) {
        if !std::mem::take(&mut self.baseline_armed) {
            self.seen_seq = live_seq;
        }
        self.at_tick = None;
        self.hud_cs = None;
        self.valid = false;
    }

    pub(crate) fn clear(&mut self, live_seq: u32) {
        self.at_tick = None;
        self.hud_cs = None;
        self.valid = false;
        self.seen_seq = live_seq;
    }

    pub(crate) fn observe(&mut self, state: &TasSharedState) -> Option<String> {
        if self.at_tick.is_some() {
            return None;
        }
        let finish = tas_shared::race_clock::race_finish(state)?;
        if finish.seq == self.seen_seq || finish.mode != TasMode::Rec as u32 {
            return None;
        }
        self.at_tick = Some(finish.tick);
        self.valid = finish.valid;
        let cw = unsafe { std::ptr::read_volatile(&state.fpu_control_word) };
        self.hud_cs =
            (finish.valid && finish.seconds.is_finite() && finish.seconds >= 0.0).then(|| {
                tas_shared::race_clock::hud_cs(
                    finish.seconds,
                    tas_shared::race_clock::extended_precision(cw),
                )
            });
        let time = match self.hud_cs {
            Some(cs) => format!(" (race time {})", recording::format_recording_duration(cs)),
            None if !finish.valid => " (a checkpoint was missed: no official time)".to_string(),
            None => String::new(),
        };
        Some(format!(
            "\u{1F3C1} Finished at tick {}{} — recording stopped",
            finish.tick, time
        ))
    }

    fn stamp(
        &self,
        snapshot: &recording::RecordingSnapshot,
        end_tick: u32,
        level_code: impl FnOnce() -> Option<&'static str>,
    ) -> Option<recording::FinishStamp> {
        let tick = self.at_tick?;
        if !self.valid {
            return None;
        }
        Some(if let Some(hud) = self.hud_cs {
            recording::FinishStamp {
                cs: hud,
                exact: true,
            }
        } else {
            let start = crate::start_line::start_cross_tick(
                snapshot.rec_coords.as_ref(),
                end_tick,
                level_code(),
            );
            let first_moving =
                tas_shared::align::detect_first_moving(snapshot.rec_coords.as_ref(), end_tick);
            recording::FinishStamp {
                cs: recording::geometry_race_time_cs(tick, start, first_moving),
                exact: false,
            }
        })
    }
}

pub(crate) struct CompletedTake {
    pub(crate) owner: ActiveSession,
    pub(crate) label: String,
    pub(crate) session_label: String,
    pub(crate) start_tick: u32,
    pub(crate) end_tick: u32,
    pub(crate) finish: Option<recording::FinishStamp>,
}

#[derive(Default)]
pub(crate) struct Session {
    pub(crate) active: Option<ActiveSession>,
    pub(crate) pending: Option<StartContext>,
    pub(crate) last_mode: u32,
    pub(crate) finish: FinishWatch,
}

impl Session {
    pub(crate) fn expect(&mut self, pending: Option<StartContext>, live_finish_seq: u32) {
        self.pending = pending;
        self.finish.seen_seq = live_finish_seq;
        self.finish.baseline_armed = true;
    }

    pub(crate) fn cancel_pending(&mut self) {
        self.pending = None;
        self.finish.baseline_armed = false;
    }

    pub(crate) fn pending_splice(&self) -> Option<u32> {
        match self.pending {
            Some(StartContext::Continue { splice }) => Some(splice),
            _ => None,
        }
    }

    pub(crate) fn start(&mut self, continue_from_frame: u32, recorded_count: u32) -> ActiveSession {
        let (kind, start_tick) = match self.pending.take() {
            Some(StartContext::Rec) => (RecordingSessionKind::Rec, 0),
            Some(StartContext::Continue { splice }) => (RecordingSessionKind::Continue, splice),
            None if continue_from_frame > 0 => {
                (RecordingSessionKind::Continue, continue_from_frame)
            }
            None => (RecordingSessionKind::Rec, 0),
        };
        let session = ActiveSession {
            kind,
            start_tick,
            max_recorded_count: recorded_count.max(start_tick),
        };
        self.active = Some(session);
        session
    }

    pub(crate) fn checkpoint(
        &mut self,
        recorded: u32,
    ) -> Option<recording::RecoverySessionContext> {
        let session = self.active.as_mut()?;
        session.max_recorded_count = session.max_recorded_count.max(recorded);
        recording::RecoverySessionContext::from_ticks(
            session.kind,
            session.start_tick,
            session.max_recorded_count,
        )
    }

    pub(crate) fn complete(
        &mut self,
        snapshot: &recording::RecordingSnapshot,
        recorded_count: u32,
        level_code: impl FnOnce() -> Option<&'static str>,
    ) -> Option<CompletedTake> {
        let session = self.active.take()?;
        let end_tick = recorded_count.max(session.max_recorded_count);
        let context = recording::RecoverySessionContext::from_ticks(
            session.kind,
            session.start_tick,
            end_tick,
        )?;
        let finish = self.finish.stamp(snapshot, end_tick, level_code);
        Some(CompletedTake {
            owner: session,
            label: match finish {
                Some(f) => recording::finished_session_label(f),
                None => context.label.clone(),
            },
            session_label: context.label,
            start_tick: context.start_tick,
            end_tick: context.end_tick,
            finish,
        })
    }
}

impl TasApp {
    pub(crate) fn start_recording_session(
        &mut self,
        continue_from_frame: u32,
        recorded_count: u32,
    ) {
        if let Some(store) = self.history.recovery_store.as_mut() {
            store.begin_session();
        }
        let session = self.session.start(continue_from_frame, recorded_count);
        if session.kind == RecordingSessionKind::Rec {
            self.editor.detach();
            self.view.timeline.reset_default();
        }
    }

    pub(crate) fn update_recording_recovery_progress(&mut self, recorded: u32) {
        if self.session.checkpoint(recorded).is_none() {
            return;
        }
        if !self
            .history
            .needs_recovery_checkpoint(recorded, &mut self.log_lines)
        {
            return;
        }
        let Some(snapshot) = self
            .conn
            .shared
            .as_ref()
            .map(|shared| recording::RecordingSnapshot::from_state(shared.state()))
        else {
            return;
        };
        let level = self.conn.level_for_save().map(str::to_string);
        let live_stamps = self
            .conn
            .shared
            .as_ref()
            .map_or_else(Default::default, |s| {
                recording::IdentityStamps::from_live(s.state())
            });
        if let Some(session_context) = self.session.checkpoint(snapshot.recorded_count) {
            let mut session_context = session_context.with_level(level.as_deref());
            session_context.stamps = live_stamps;
            self.history.persist_recovery_snapshot_if_needed(
                &snapshot,
                &session_context,
                false,
                &mut self.log_lines,
            );
        }
    }

    pub(crate) fn finalize_recording_session(
        &mut self,
        snapshot: &recording::RecordingSnapshot,
        recorded_count: u32,
    ) -> bool {
        let Some(take) = self
            .session
            .complete(snapshot, recorded_count, || self.conn.live_level_code())
        else {
            return false;
        };
        let pushed = self.history.list.push_completed_session(
            snapshot.clone(),
            take.label,
            take.start_tick,
            take.end_tick,
            take.finish,
        );
        if !pushed {
            self.push_log(&format!(
                "Recording session ({}) was not added to history: the buffer is empty — \
                 recovering its checkpoint instead",
                take.session_label
            ));
            let recovered = self
                .history
                .recover_pending_checkpoint_matching(Some(take.owner.owner()), &mut self.log_lines);
            if recovered {
                self.history
                    .clear_recovery_after_durable_persist(self.host.now(), &mut self.log_lines);
            }
            return recovered;
        }
        self.history
            .clear_recovery_after_durable_persist(self.host.now(), &mut self.log_lines);
        if self.view.continue_from_frame == 0 && recorded_count > 0 {
            self.view.stage_continue_frame(recorded_count);
        }
        true
    }
}
