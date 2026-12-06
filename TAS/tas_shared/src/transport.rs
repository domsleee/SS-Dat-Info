use crate::align::{check_aligned_trajectory_from, AlignVerdict};
use crate::owner::OwnerAnswer;
use crate::{TasCommand, TasMode, TAS_OWNER_ACQUIRE, TAS_OWNER_RELEASE};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arm {
    Rec,
    Play,
    Continue,
}

impl Arm {
    fn command(self) -> TasCommand {
        match self {
            Arm::Rec => TasCommand::ArmRec,
            Arm::Play => TasCommand::ArmPlay,
            Arm::Continue => TasCommand::ArmContinue,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ArmConfig {
    pub arm: Arm,
    pub speed: f32,
    pub continue_from_frame: u32,
    pub gate_align_rec: u32,
    pub max_retries: u32,
    pub input_model: u32,
    pub trajectory_ticks: u32,
}

pub trait TransportPort {
    fn send_command(&mut self, cmd: TasCommand);
    fn command_idle(&self) -> bool;
    fn mode(&self) -> u32;
    fn restart_state(&self) -> u32;
    fn reset_restart_state(&mut self);
    fn playback_pos(&self) -> u32;
    fn play_coords(&self) -> &[[f32; 3]];
    fn rec_coords(&self) -> &[[f32; 3]];
    fn recorded_count(&self) -> u32;
    fn gate_index(&self) -> u32;
    fn set_continue_from_frame(&mut self, frame: u32);
    fn set_gate_align_rec(&mut self, frame: u32);
    fn set_input_model(&mut self, model: u32);
    fn set_playback_speed(&mut self, speed: f32);
    fn arm_generation(&self) -> u32;
    fn capture_ok(&self) -> bool;
    fn approve_cont_splice(&mut self);
    fn request_ownership(&mut self, kind: u32) -> u32;
    fn ownership_answer(&self, seq: u32) -> Option<OwnerAnswer>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Start,
    OwnWaitAck,
    Stop,
    StopWaitAck,
    RestartWaitDone,
    ArmWaitAck,
    Watch,
    Done,
    Aborted,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StepOutcome {
    InProgress,
    Reroll {
        attempt: u32,
        observed: Option<u32>,
    },
    Done {
        retries_used: u32,
        completed_via: CompletedVia,
    },
    Aborted {
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletedVia {
    Matched,
    Unjudged,
}

pub struct TransportController {
    cfg: ArmConfig,
    phase: Phase,
    retries_used: u32,
    completed_via: CompletedVia,
    arm_generation_at_arm: u32,
    verified_frames: usize,
    owner_seq: u32,
    owned: bool,
}

impl TransportController {
    pub fn new(cfg: ArmConfig) -> Self {
        Self {
            cfg,
            phase: Phase::Start,
            retries_used: 0,
            completed_via: CompletedVia::Unjudged,
            arm_generation_at_arm: 0,
            verified_frames: 0,
            owner_seq: 0,
            owned: false,
        }
    }

    pub fn phase_name(&self) -> &'static str {
        match self.phase {
            Phase::Start => "Start",
            Phase::OwnWaitAck => "OwnWaitAck (waiting for the DLL to register this controller)",
            Phase::Stop => "Stop",
            Phase::StopWaitAck => "StopWaitAck (waiting for the cycle cave to consume Stop)",
            Phase::RestartWaitDone => "RestartWaitDone (waiting for the F5 restart)",
            Phase::ArmWaitAck => "ArmWaitAck (waiting for the DLL to take the arm)",
            Phase::Watch => "Watch (waiting on the replay)",
            Phase::Done => "Done",
            Phase::Aborted => "Aborted",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self.phase, Phase::Done | Phase::Aborted)
    }

    pub fn is_owned(&self) -> bool {
        self.owned
    }

    pub fn needs_tight_polling(&self) -> bool {
        matches!(
            self.phase,
            Phase::Start
                | Phase::OwnWaitAck
                | Phase::Stop
                | Phase::StopWaitAck
                | Phase::RestartWaitDone
                | Phase::ArmWaitAck
        )
    }

    pub fn step(&mut self, port: &mut impl TransportPort) -> StepOutcome {
        let outcome = self.step_phase(port);
        if self.is_terminal() {
            self.release(port);
        }
        outcome
    }

    pub fn release(&mut self, port: &mut impl TransportPort) {
        if self.owned {
            self.owned = false;
            port.request_ownership(TAS_OWNER_RELEASE);
        } else if self.phase == Phase::OwnWaitAck {
            self.phase = Phase::Aborted;
            if matches!(
                port.ownership_answer(self.owner_seq),
                None | Some(OwnerAnswer::Owned)
            ) {
                port.request_ownership(TAS_OWNER_RELEASE);
            }
        }
    }

    fn step_phase(&mut self, port: &mut impl TransportPort) -> StepOutcome {
        let rec = TasMode::Rec as u32;
        let play = TasMode::Play as u32;
        match self.phase {
            Phase::Start => {
                self.owner_seq = port.request_ownership(TAS_OWNER_ACQUIRE);
                self.phase = Phase::OwnWaitAck;
                self.step_phase(port)
            }
            Phase::OwnWaitAck => match port.ownership_answer(self.owner_seq) {
                None => StepOutcome::InProgress,
                Some(OwnerAnswer::Owned) => {
                    self.owned = true;
                    self.phase = Phase::Stop;
                    self.step_phase(port)
                }
                Some(answer) => {
                    self.phase = Phase::Aborted;
                    StepOutcome::Aborted {
                        reason: format!("cannot drive the TAS: {answer}"),
                    }
                }
            },
            Phase::Stop => {
                port.send_command(self.restart_stop_command());
                self.phase = Phase::StopWaitAck;
                StepOutcome::InProgress
            }
            Phase::StopWaitAck => {
                if port.command_idle() && port.mode() == TasMode::Off as u32 {
                    port.set_continue_from_frame(0);
                    port.set_gate_align_rec(0);
                    port.reset_restart_state();
                    port.send_command(TasCommand::Restart);
                    self.phase = Phase::RestartWaitDone;
                }
                StepOutcome::InProgress
            }
            Phase::RestartWaitDone => {
                if port.restart_state() != 2 {
                    return StepOutcome::InProgress;
                }
                port.reset_restart_state();
                port.set_playback_speed(self.cfg.speed);
                port.set_continue_from_frame(self.cfg.continue_from_frame);
                port.set_gate_align_rec(self.cfg.gate_align_rec);
                port.set_input_model(self.cfg.input_model);
                self.arm_generation_at_arm = port.arm_generation();
                self.verified_frames = 0;
                port.send_command(self.cfg.arm.command());
                self.phase = if self.cfg.gate_align_rec > 0 {
                    Phase::Watch
                } else {
                    Phase::ArmWaitAck
                };
                StepOutcome::InProgress
            }
            Phase::ArmWaitAck => {
                if port.arm_generation() == self.arm_generation_at_arm {
                    StepOutcome::InProgress
                } else if self.cfg.arm == Arm::Continue
                    && port.mode() == TasMode::Off as u32
                    && port.playback_pos() == 0
                {
                    self.phase = Phase::Aborted;
                    StepOutcome::Aborted {
                        reason: "the DLL refused the arm (nothing replayed)".to_string(),
                    }
                } else {
                    self.finish(CompletedVia::Unjudged)
                }
            }
            Phase::Watch => {
                if port.arm_generation() == self.arm_generation_at_arm {
                    return StepOutcome::InProgress;
                }
                let mode = port.mode();
                if mode == rec {
                    port.send_command(TasCommand::Stop);
                    self.phase = Phase::Aborted;
                    return StepOutcome::Aborted {
                        reason: "REC started before this cycle approved a splice (another writer?)"
                            .to_string(),
                    };
                }
                let replay_ended = mode != play;
                let pos = port.playback_pos();
                if pos == 0 && replay_ended {
                    self.phase = Phase::Aborted;
                    return StepOutcome::Aborted {
                        reason: "the DLL refused the arm (nothing replayed)".to_string(),
                    };
                }
                let is_cont = self.cfg.arm == Arm::Continue;
                let judge_end = if is_cont {
                    self.cfg.continue_from_frame.min(self.cfg.trajectory_ticks)
                } else {
                    self.cfg.trajectory_ticks
                };
                if judge_end <= self.cfg.gate_align_rec {
                    if pos == 0 {
                        return StepOutcome::InProgress;
                    }
                    if !port.capture_ok() {
                        return self.reroll(port, "spawn capture was incomplete".to_string(), None);
                    }
                    let spawn_matches =
                        match (port.play_coords().first(), port.rec_coords().first()) {
                            (Some(p), Some(r)) => {
                                p.iter().all(|v| v.is_finite())
                                    && r.iter().all(|v| v.is_finite())
                                    && p.map(f32::to_bits) == r.map(f32::to_bits)
                            }
                            _ => false,
                        };
                    if !spawn_matches {
                        return self.reroll(
                            port,
                            "spawn differs from the recording".to_string(),
                            Some(0),
                        );
                    }
                    if is_cont {
                        port.approve_cont_splice();
                    }
                    return self.finish(CompletedVia::Unjudged);
                }
                let max_depth_rel = judge_end - self.cfg.gate_align_rec;
                let (verdict, verified) = check_aligned_trajectory_from(
                    port.play_coords(),
                    port.rec_coords(),
                    port.recorded_count(),
                    pos,
                    port.gate_index(),
                    self.cfg.gate_align_rec,
                    port.capture_ok(),
                    max_depth_rel,
                    self.verified_frames,
                );
                self.verified_frames = verified;
                match verdict {
                    AlignVerdict::Pending if replay_ended => self.reroll(
                        port,
                        "aligned replay ended before its watcher completed".to_string(),
                        None,
                    ),
                    AlignVerdict::Pending => StepOutcome::InProgress,
                    AlignVerdict::Matched => {
                        if is_cont {
                            port.approve_cont_splice();
                        }
                        self.finish(CompletedVia::Matched)
                    }
                    AlignVerdict::Diverged { at } => {
                        let detail = match at {
                            Some(at) => crate::align::describe_divergence(
                                port.play_coords(),
                                port.rec_coords(),
                                port.gate_index(),
                                self.cfg.gate_align_rec,
                                at,
                            ),
                            None => "an unknown frame".to_string(),
                        };
                        self.reroll(port, format!("replay diverged at {detail}"), at)
                    }
                    AlignVerdict::CaptureFailed => self.reroll(
                        port,
                        "aligned trajectory capture was incomplete".to_string(),
                        None,
                    ),
                    AlignVerdict::MissingTrajectory => self.reroll(
                        port,
                        "recording has no gate-relative trajectory to watch".to_string(),
                        None,
                    ),
                }
            }
            Phase::Done => StepOutcome::Done {
                retries_used: self.retries_used,
                completed_via: self.completed_via,
            },
            Phase::Aborted => StepOutcome::Aborted {
                reason: "transport cycle aborted".to_string(),
            },
        }
    }

    fn finish(&mut self, via: CompletedVia) -> StepOutcome {
        self.completed_via = via;
        self.phase = Phase::Done;
        StepOutcome::Done {
            retries_used: self.retries_used,
            completed_via: via,
        }
    }

    fn restart_stop_command(&self) -> TasCommand {
        if self.cfg.gate_align_rec > 0 {
            TasCommand::StopForRestart
        } else {
            TasCommand::Stop
        }
    }

    fn reroll(
        &mut self,
        port: &mut impl TransportPort,
        detail: String,
        observed: Option<u32>,
    ) -> StepOutcome {
        if self.retries_used == self.cfg.max_retries {
            port.send_command(TasCommand::Stop);
            self.phase = Phase::Aborted;
            let reason = if self.cfg.max_retries == 0 {
                format!("{detail}; a replay must match, so this is a TAS bug (not retried)")
            } else {
                format!("{} after {} retries", detail, self.cfg.max_retries)
            };
            return StepOutcome::Aborted { reason };
        }
        self.retries_used += 1;
        port.send_command(self.restart_stop_command());
        self.phase = Phase::StopWaitAck;
        StepOutcome::Reroll {
            attempt: self.retries_used,
            observed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::align::aligned_trajectory;

    #[derive(Default)]
    struct FakePort {
        mode: u32,
        restart_state: u32,
        playback_pos: u32,
        play_coords: Vec<[f32; 3]>,
        rec_coords: Vec<[f32; 3]>,
        recorded_count: u32,
        gate_index: u32,
        continue_from_frame: u32,
        gate_align_rec: u32,
        playback_speed: f32,
        arm_generation: u32,
        capture_ok_flag: bool,
        commands: Vec<TasCommand>,
        command_busy: bool,
        restart_while_not_off: bool,
        splice_approved: bool,
        input_model: u32,
        owner_requests: Vec<u32>,
        owner_answer: Option<Option<OwnerAnswer>>,
    }

    impl TransportPort for FakePort {
        fn send_command(&mut self, cmd: TasCommand) {
            if cmd == TasCommand::Restart && self.mode != TasMode::Off as u32 {
                self.restart_while_not_off = true;
            }
            if matches!(
                cmd,
                TasCommand::ArmRec | TasCommand::ArmPlay | TasCommand::ArmContinue
            ) {
                self.arm_generation = self.arm_generation.wrapping_add(1);
            }
            self.commands.push(cmd);
        }
        fn command_idle(&self) -> bool {
            !self.command_busy
        }
        fn mode(&self) -> u32 {
            self.mode
        }
        fn restart_state(&self) -> u32 {
            self.restart_state
        }
        fn reset_restart_state(&mut self) {
            self.restart_state = 0;
        }
        fn playback_pos(&self) -> u32 {
            self.playback_pos
        }
        fn play_coords(&self) -> &[[f32; 3]] {
            &self.play_coords
        }
        fn rec_coords(&self) -> &[[f32; 3]] {
            &self.rec_coords
        }
        fn recorded_count(&self) -> u32 {
            self.recorded_count
        }
        fn gate_index(&self) -> u32 {
            self.gate_index
        }
        fn set_continue_from_frame(&mut self, frame: u32) {
            self.continue_from_frame = frame;
        }
        fn set_gate_align_rec(&mut self, frame: u32) {
            self.gate_align_rec = frame;
        }
        fn set_input_model(&mut self, model: u32) {
            self.input_model = model;
        }
        fn set_playback_speed(&mut self, speed: f32) {
            self.playback_speed = speed;
        }
        fn arm_generation(&self) -> u32 {
            self.arm_generation
        }
        fn capture_ok(&self) -> bool {
            self.capture_ok_flag
        }
        fn request_ownership(&mut self, kind: u32) -> u32 {
            self.owner_requests.push(kind);
            self.owner_requests.len() as u32
        }
        fn ownership_answer(&self, _seq: u32) -> Option<OwnerAnswer> {
            self.owner_answer.unwrap_or(Some(OwnerAnswer::Owned))
        }
        fn approve_cont_splice(&mut self) {
            self.splice_approved = true;
        }
    }

    fn cfg(arm: Arm, max_retries: u32) -> ArmConfig {
        ArmConfig {
            arm,
            speed: 12.0,
            continue_from_frame: if arm == Arm::Continue { 320 } else { 0 },
            gate_align_rec: 0,
            max_retries,
            input_model: crate::TAS_INPUT_MODEL_INJECTED,
            trajectory_ticks: u32::MAX,
        }
    }

    #[test]
    fn rec_restart_serializes_stop_before_restart() {
        let mut p = FakePort {
            mode: TasMode::Rec as u32,
            command_busy: true,
            ..Default::default()
        };
        let mut c = TransportController::new(cfg(Arm::Rec, 0));

        assert_eq!(c.step(&mut p), StepOutcome::InProgress);
        assert_eq!(p.commands, vec![TasCommand::Stop]);
        p.mode = TasMode::Off as u32;
        assert_eq!(c.step(&mut p), StepOutcome::InProgress);
        assert_eq!(p.commands, vec![TasCommand::Stop]);
        p.command_busy = false;
        assert_eq!(c.step(&mut p), StepOutcome::InProgress);
        assert_eq!(p.commands.last(), Some(&TasCommand::Restart));

        p.restart_state = 2;
        let generation = p.arm_generation;
        p.command_busy = true;
        assert_eq!(c.step(&mut p), StepOutcome::InProgress);
        assert_eq!(p.commands.last(), Some(&TasCommand::ArmRec));
        p.arm_generation = generation;
        assert_eq!(c.step(&mut p), StepOutcome::InProgress);
        p.arm_generation = generation + 1;
        assert_eq!(
            c.step(&mut p),
            StepOutcome::Done {
                retries_used: 0,
                completed_via: CompletedVia::Unjudged
            }
        );
        assert_eq!(
            p.commands,
            vec![TasCommand::Stop, TasCommand::Restart, TasCommand::ArmRec]
        );
        assert!(!p.restart_while_not_off, "Restart sent while mode != OFF!");
        assert!(c.is_terminal());
    }

    #[test]
    fn aligned_play_stages_gate_only_after_restart() {
        let (play_coords, rec_coords) = aligned_trajectory(299, 297, 101);
        let mut p = FakePort {
            mode: TasMode::Off as u32,
            gate_align_rec: 777,
            gate_index: 297,
            playback_pos: 398,
            play_coords,
            rec_coords,
            recorded_count: 400,
            capture_ok_flag: true,
            ..Default::default()
        };
        let mut config = cfg(Arm::Play, 1);
        config.gate_align_rec = 299;
        let mut c = TransportController::new(config);
        assert_eq!(c.step(&mut p), StepOutcome::InProgress);
        assert_eq!(p.commands, vec![TasCommand::StopForRestart]);
        assert_eq!(
            p.gate_align_rec, 777,
            "alignment must not be cleared while a prior run may still be stopping"
        );
        assert_eq!(c.step(&mut p), StepOutcome::InProgress);
        assert_eq!(
            p.commands,
            vec![TasCommand::StopForRestart, TasCommand::Restart]
        );
        assert_eq!(
            p.gate_align_rec, 0,
            "restart must happen with alignment clear"
        );
        p.restart_state = 2;
        assert_eq!(c.step(&mut p), StepOutcome::InProgress);
        assert_eq!(
            p.commands,
            vec![
                TasCommand::StopForRestart,
                TasCommand::Restart,
                TasCommand::ArmPlay
            ]
        );
        assert_eq!(p.continue_from_frame, 0);
        assert_eq!(p.gate_align_rec, 299, "alignment must be armed with PLAY");
        p.mode = TasMode::Play as u32;
        assert_eq!(
            c.step(&mut p),
            StepOutcome::Done {
                retries_used: 0,
                completed_via: CompletedVia::Matched
            }
        );
    }

    #[test]
    fn aligned_play_rerolls_hidden_state_mismatch_then_accepts_exact_retry() {
        let (mut play_coords, rec_coords) = aligned_trajectory(299, 297, 101);
        play_coords[297][1] = f32::from_bits(play_coords[297][1].to_bits() + 1);
        let mut p = FakePort {
            gate_index: 297,
            playback_pos: 298,
            play_coords,
            rec_coords,
            recorded_count: 400,
            capture_ok_flag: true,
            ..Default::default()
        };
        let mut config = cfg(Arm::Play, 1);
        config.gate_align_rec = 299;
        let mut c = TransportController::new(config);
        drive_to_judge(&mut c, &mut p);

        assert_eq!(
            c.step(&mut p),
            StepOutcome::Reroll {
                attempt: 1,
                observed: Some(0),
            }
        );
        assert_eq!(
            p.gate_align_rec, 299,
            "reroll STOP must not clear alignment before mode is OFF"
        );

        drive_reroll_to_judge(&mut c, &mut p);
        let (play_coords, rec_coords) = aligned_trajectory(299, 300, 101);
        p.gate_index = 300;
        p.playback_pos = 401;
        p.play_coords = play_coords;
        p.rec_coords = rec_coords;
        assert_eq!(
            c.step(&mut p),
            StepOutcome::Done {
                retries_used: 1,
                completed_via: CompletedVia::Matched
            }
        );
    }

    #[test]
    fn aligned_play_rerolls_if_replay_ends_before_watcher_completes() {
        let (play_coords, rec_coords) = aligned_trajectory(299, 297, 64);
        let mut p = FakePort {
            gate_index: 297,
            playback_pos: 360,
            play_coords,
            rec_coords,
            recorded_count: 400,
            capture_ok_flag: true,
            ..Default::default()
        };
        let mut config = cfg(Arm::Play, 1);
        config.gate_align_rec = 299;
        let mut c = TransportController::new(config);
        drive_to_judge(&mut c, &mut p);
        p.mode = TasMode::Off as u32;

        assert!(matches!(
            c.step(&mut p),
            StepOutcome::Reroll {
                attempt: 1,
                observed: None,
            }
        ));
    }

    fn drive_to_judge(c: &mut TransportController, p: &mut FakePort) {
        c.step(p);
        p.mode = TasMode::Off as u32;
        p.command_busy = false;
        c.step(p);
        p.restart_state = 2;
        c.step(p);
        assert_eq!(p.commands.last(), Some(&c.cfg.arm.command()));
        p.mode = TasMode::Play as u32;
    }

    fn drive_reroll_to_judge(c: &mut TransportController, p: &mut FakePort) {
        p.mode = TasMode::Off as u32;
        p.command_busy = false;
        c.step(p);
        p.restart_state = 2;
        c.step(p);
        p.mode = TasMode::Play as u32;
    }

    #[test]
    fn play_without_a_gate_finishes_unjudged() {
        let mut p = FakePort {
            mode: TasMode::Rec as u32,
            ..Default::default()
        };
        let mut c = TransportController::new(cfg(Arm::Play, 30));
        c.step(&mut p);
        p.mode = TasMode::Off as u32;
        c.step(&mut p);
        p.restart_state = 2;
        c.step(&mut p);
        assert_eq!(
            c.step(&mut p),
            StepOutcome::Done {
                retries_used: 0,
                completed_via: CompletedVia::Unjudged
            }
        );
    }

    fn aligned_port(depth: usize) -> FakePort {
        let (play_coords, rec_coords) = aligned_trajectory(299, 297, depth);
        FakePort {
            mode: TasMode::Rec as u32,
            gate_index: 297,
            play_coords,
            rec_coords,
            recorded_count: 400,
            capture_ok_flag: true,
            ..Default::default()
        }
    }

    fn aligned_cont(splice: u32, max_retries: u32) -> TransportController {
        let mut config = cfg(Arm::Continue, max_retries);
        config.continue_from_frame = splice;
        config.gate_align_rec = 299;
        TransportController::new(config)
    }

    #[test]
    fn aligned_cont_just_past_the_gate_is_watched_then_approved() {
        let mut p = aligned_port(101);
        let mut c = aligned_cont(300, 1);
        drive_to_judge(&mut c, &mut p);
        assert_eq!(p.continue_from_frame, 300, "splice handed to the game");
        p.playback_pos = 297;
        assert_eq!(c.step(&mut p), StepOutcome::InProgress);
        assert!(!p.splice_approved);
        p.playback_pos = 298;
        assert_eq!(
            c.step(&mut p),
            StepOutcome::Done {
                retries_used: 0,
                completed_via: CompletedVia::Matched
            }
        );
        assert!(p.splice_approved);
    }

    #[test]
    fn aligned_cont_inside_the_countdown_checks_the_spawn_then_approves() {
        let mut p = aligned_port(101);
        let mut c = aligned_cont(250, 1);
        drive_to_judge(&mut c, &mut p);
        assert_eq!(
            c.step(&mut p),
            StepOutcome::InProgress,
            "nothing replayed yet"
        );
        p.playback_pos = 10;
        assert_eq!(
            c.step(&mut p),
            StepOutcome::Done {
                retries_used: 0,
                completed_via: CompletedVia::Unjudged
            }
        );
        assert!(p.splice_approved);
    }

    #[test]
    fn an_edited_take_is_judged_up_to_the_edit() {
        for arm in [Arm::Play, Arm::Continue] {
            let mut p = aligned_port(101);
            p.play_coords[297 + 30][0] += 1.0;
            let mut config = cfg(arm, 0);
            config.gate_align_rec = 299;
            config.continue_from_frame = if arm == Arm::Continue { 380 } else { 0 };
            config.trajectory_ticks = 320;
            let mut c = TransportController::new(config);
            drive_to_judge(&mut c, &mut p);
            p.playback_pos = 297 + 20;
            assert_eq!(c.step(&mut p), StepOutcome::InProgress, "{arm:?}");
            p.playback_pos = 297 + 21;
            assert_eq!(
                c.step(&mut p),
                StepOutcome::Done {
                    retries_used: 0,
                    completed_via: CompletedVia::Matched
                },
                "{arm:?}"
            );
            assert_eq!(p.splice_approved, arm == Arm::Continue);
        }
    }

    #[test]
    fn a_take_edited_inside_the_countdown_checks_the_spawn() {
        let mut p = aligned_port(101);
        p.play_coords[297 + 5][0] += 1.0;
        let mut config = cfg(Arm::Play, 0);
        config.gate_align_rec = 299;
        config.trajectory_ticks = 250;
        let mut c = TransportController::new(config);
        drive_to_judge(&mut c, &mut p);
        p.playback_pos = 10;
        assert_eq!(
            c.step(&mut p),
            StepOutcome::Done {
                retries_used: 0,
                completed_via: CompletedVia::Unjudged
            }
        );
        assert!(!p.splice_approved, "PLAY has no splice to approve");
    }

    #[test]
    fn aligned_cont_inside_the_countdown_rerolls_a_wrong_spawn() {
        let mut p = aligned_port(101);
        p.play_coords[0][0] = f32::from_bits(p.play_coords[0][0].to_bits() + 1);
        let mut c = aligned_cont(250, 1);
        drive_to_judge(&mut c, &mut p);
        p.playback_pos = 10;
        assert!(matches!(
            c.step(&mut p),
            StepOutcome::Reroll {
                attempt: 1,
                observed: Some(0)
            }
        ));
        assert!(!p.splice_approved);
    }

    #[test]
    fn aligned_cont_reroll_restores_the_splice_then_aborts_when_out_of_retries() {
        let mut p = aligned_port(101);
        p.play_coords[297][0] += 1.0;
        let mut c = aligned_cont(320, 1);
        drive_to_judge(&mut c, &mut p);
        p.playback_pos = 298;
        p.continue_from_frame = 0;
        assert!(matches!(
            c.step(&mut p),
            StepOutcome::Reroll { attempt: 1, .. }
        ));
        assert_eq!(
            p.continue_from_frame, 0,
            "reroll STOP must not stage splice before restart"
        );
        drive_reroll_to_judge(&mut c, &mut p);
        assert_eq!(p.continue_from_frame, 320, "splice re-asserted on reroll");
        p.playback_pos = 298;
        match c.step(&mut p) {
            StepOutcome::Aborted { reason } => assert!(reason.contains("diverged"), "{reason}"),
            other => panic!("expected Aborted, got {:?}", other),
        }
        assert!(!p.splice_approved);
        assert!(c.is_terminal());
    }

    #[test]
    fn judge_finishes_when_play_mode_is_never_observed() {
        let mut p = aligned_port(101);
        let mut config = cfg(Arm::Play, 1);
        config.gate_align_rec = 299;
        let mut c = TransportController::new(config);
        drive_to_judge(&mut c, &mut p);
        p.mode = TasMode::Off as u32;
        p.playback_pos = 398;
        assert_eq!(
            c.step(&mut p),
            StepOutcome::Done {
                retries_used: 0,
                completed_via: CompletedVia::Matched
            }
        );
    }

    #[test]
    fn rec_while_watching_aborts_instead_of_matching() {
        let mut p = aligned_port(101);
        let mut c = aligned_cont(320, 30);
        drive_to_judge(&mut c, &mut p);
        p.mode = TasMode::Rec as u32;
        p.playback_pos = 100;
        assert!(matches!(c.step(&mut p), StepOutcome::Aborted { .. }));
        assert_eq!(p.commands.last(), Some(&TasCommand::Stop));
        assert!(!p.splice_approved);
    }

    #[test]
    fn a_refused_arm_aborts_rather_than_reporting_success() {
        let mut p = aligned_port(101);
        let mut c = aligned_cont(320, 30);
        drive_to_judge(&mut c, &mut p);
        p.mode = TasMode::Off as u32;
        p.playback_pos = 0;
        assert!(matches!(c.step(&mut p), StepOutcome::Aborted { .. }));
        assert!(c.is_terminal());
    }
    #[test]
    fn a_cycle_registers_before_its_first_command() {
        let mut p = FakePort {
            owner_answer: Some(None),
            ..Default::default()
        };
        let mut c = TransportController::new(cfg(Arm::Play, 0));
        assert_eq!(c.step(&mut p), StepOutcome::InProgress);
        assert_eq!(p.owner_requests, vec![TAS_OWNER_ACQUIRE]);
        assert!(
            p.commands.is_empty(),
            "nothing is sent before the DLL answers"
        );
        assert_eq!(c.step(&mut p), StepOutcome::InProgress);
        assert!(p.commands.is_empty());
        p.owner_answer = None;
        c.step(&mut p);
        assert_eq!(p.commands, vec![TasCommand::Stop]);
        assert_eq!(
            p.owner_requests,
            vec![TAS_OWNER_ACQUIRE],
            "one request per cycle"
        );
    }

    #[test]
    fn a_busy_owner_aborts_the_cycle_without_touching_the_game() {
        let mut p = FakePort {
            owner_answer: Some(Some(OwnerAnswer::Busy { owner_pid: 77 })),
            ..Default::default()
        };
        let mut c = TransportController::new(cfg(Arm::Play, 0));
        match c.step(&mut p) {
            StepOutcome::Aborted { reason } => assert!(reason.contains("pid 77"), "{reason}"),
            other => panic!("expected Aborted, got {other:?}"),
        }
        assert!(p.commands.is_empty());
        assert_eq!(
            p.playback_speed, 0.0,
            "a refused cycle must not overwrite playback_speed"
        );
        assert_eq!(
            p.owner_requests,
            vec![TAS_OWNER_ACQUIRE],
            "a refused request owns nothing to release"
        );
    }

    #[test]
    fn cancelling_during_own_wait_ack_releases_ownership_once() {
        let mut p = FakePort {
            owner_answer: Some(None),
            ..Default::default()
        };
        let mut c = TransportController::new(cfg(Arm::Play, 0));
        assert_eq!(c.step(&mut p), StepOutcome::InProgress);
        assert_eq!(p.playback_speed, 0.0);
        c.release(&mut p);
        c.release(&mut p);
        assert_eq!(p.owner_requests, vec![TAS_OWNER_ACQUIRE, TAS_OWNER_RELEASE]);
    }

    #[test]
    fn unaligned_refused_cont_arm_aborts() {
        let mut p = FakePort::default();
        let mut c = TransportController::new(cfg(Arm::Continue, 0));
        c.step(&mut p);
        c.step(&mut p);
        p.restart_state = 2;
        c.step(&mut p);
        p.mode = TasMode::Off as u32;
        p.playback_pos = 0;
        assert!(matches!(c.step(&mut p), StepOutcome::Aborted { .. }));
        assert!(c.is_terminal());
    }

    #[test]
    fn nan_spawn_coordinates_never_match() {
        let mut p = aligned_port(101);
        p.play_coords[0] = [f32::NAN, 0.0, 0.0];
        p.rec_coords[0] = [f32::NAN, 0.0, 0.0];
        let mut c = aligned_cont(250, 0);
        drive_to_judge(&mut c, &mut p);
        p.playback_pos = 10;
        assert!(matches!(c.step(&mut p), StepOutcome::Aborted { .. }));
        assert!(!p.splice_approved);
    }

    #[test]
    fn a_finished_cycle_releases_ownership_once() {
        let mut p = FakePort::default();
        let mut c = TransportController::new(cfg(Arm::Rec, 0));
        for _ in 0..20 {
            if matches!(p.commands.last(), Some(TasCommand::Restart)) {
                p.restart_state = 2;
            }
            if c.is_terminal() {
                break;
            }
            c.step(&mut p);
        }
        assert!(c.is_terminal());
        c.step(&mut p);
        c.release(&mut p);
        assert_eq!(p.owner_requests, vec![TAS_OWNER_ACQUIRE, TAS_OWNER_RELEASE]);
    }

    #[test]
    fn a_cancelled_cycle_releases_ownership() {
        let mut p = FakePort::default();
        let mut c = TransportController::new(cfg(Arm::Play, 0));
        c.step(&mut p);
        assert!(!c.is_terminal());
        c.release(&mut p);
        c.release(&mut p);
        assert_eq!(p.owner_requests, vec![TAS_OWNER_ACQUIRE, TAS_OWNER_RELEASE]);
    }

    #[test]
    fn the_takes_input_model_is_staged_after_the_restart() {
        let mut p = FakePort {
            input_model: crate::TAS_INPUT_MODEL_INJECTED,
            ..Default::default()
        };
        let mut config = cfg(Arm::Play, 0);
        config.input_model = crate::TAS_INPUT_MODEL_HELD;
        let mut c = TransportController::new(config);
        c.step(&mut p);
        c.step(&mut p);
        assert_eq!(p.input_model, crate::TAS_INPUT_MODEL_INJECTED);
        p.restart_state = 2;
        c.step(&mut p);
        assert_eq!(p.commands.last(), Some(&TasCommand::ArmPlay));
        assert_eq!(p.input_model, crate::TAS_INPUT_MODEL_HELD);
    }
}
