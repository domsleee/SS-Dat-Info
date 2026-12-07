use std::time::{Duration, Instant};

use tas_shared::transport::{Arm, ArmConfig, CompletedVia, StepOutcome, TransportController};
use tas_shared::{TasCommand, TasMode, TasSharedMemoryClient};

use crate::host::Host;
use crate::ui_log::UiLog;

pub(crate) const DEFAULT_PLAYBACK_SPEED: f32 = 1.0;
const PLAYBACK_SPEED_PRESETS: [f32; 4] = [0.25, 0.5, 1.0, 2.0];

pub(crate) fn normalize_playback_speed(speed: f32) -> f32 {
    if !speed.is_finite() {
        return DEFAULT_PLAYBACK_SPEED;
    }
    for preset in PLAYBACK_SPEED_PRESETS {
        if (speed - preset).abs() < 0.01 {
            return preset;
        }
    }
    DEFAULT_PLAYBACK_SPEED
}

const ALIGN_MAX_RETRIES: u32 = tas_shared::align::ALIGN_MAX_RETRIES;

const CYCLE_BUDGET: Duration = Duration::from_secs(180);

#[derive(Debug, Clone, Copy)]
pub(crate) struct ArmRequest {
    pub(crate) command: TasCommand,
    pub(crate) arming_allowed: bool,
    pub(crate) recorded: u32,
    pub(crate) continue_from_frame: u32,
    pub(crate) gate: u32,
    pub(crate) input_model: u32,
    pub(crate) trajectory_ticks: u32,
}

impl ArmRequest {
    pub(crate) fn arm(&self) -> Arm {
        match self.command {
            TasCommand::ArmPlay => Arm::Play,
            TasCommand::ArmContinue => Arm::Continue,
            _ => Arm::Rec,
        }
    }

    fn label(&self) -> &'static str {
        match self.arm() {
            Arm::Continue => "CONT",
            Arm::Play => "PLAY",
            Arm::Rec => "REC",
        }
    }

    pub(crate) fn resolve(
        mut self,
        mismatch: impl FnOnce() -> Option<String>,
        log: &mut UiLog,
    ) -> Option<Self> {
        let command = self.command;
        if !self.arming_allowed {
            log.push(format!(
                "{:?} ignored: the game is in a menu / paused - enter a level first",
                command
            ));
            return None;
        }
        if command == TasCommand::ArmContinue
            && (self.recorded == 0 || self.continue_from_frame == 0)
        {
            log.push("CONT from frame 0: nothing to replay, recording a fresh take");
            self.command = TasCommand::ArmRec;
        }
        if self.command == TasCommand::ArmContinue && self.continue_from_frame > self.recorded {
            log.push(format!(
                "CONT ignored: continue_from_frame={} > recorded_count={}",
                self.continue_from_frame, self.recorded
            ));
            return None;
        }
        if self.command != TasCommand::ArmRec {
            if let Some(reason) = mismatch() {
                let verb = if self.command == TasCommand::ArmPlay {
                    "PLAY"
                } else {
                    "CONT"
                };
                log.push(format!("{verb} refused: {reason}"));
                return None;
            }
        }
        match self.command {
            TasCommand::ArmContinue => {}
            TasCommand::ArmPlay => self.continue_from_frame = 0,
            _ => {
                self.continue_from_frame = 0;
                self.gate = 0;
            }
        }
        Some(self)
    }
}

pub(crate) fn foreign_owner(state: &tas_shared::TasSharedState) -> bool {
    let owner = unsafe { std::ptr::read_volatile(&state.owner_pid) };
    owner != 0 && owner != std::process::id()
}

pub(crate) enum TransportState {
    Idle,
    Running {
        controller: TransportController,
        phase_name: &'static str,
        phase_entered_at: Instant,
        deadline: Instant,
        request: ArmRequest,
        pending_resume_speed: Option<f32>,
    },
}

pub(crate) enum CycleEvent {
    Yielded,
    Done,
    Aborted { reason: String },
    Stalled,
    Lost,
}

pub(crate) struct TransportRuntime {
    pub(crate) state: TransportState,
    pub(crate) playback_speed: f32,
    pub(crate) resume_speed: Option<f32>,
    pub(crate) last_outcome: Option<(u32, CompletedVia)>,
}

impl TransportRuntime {
    pub(crate) fn new(playback_speed: f32) -> Self {
        Self {
            state: TransportState::Idle,
            playback_speed,
            resume_speed: None,
            last_outcome: None,
        }
    }

    pub(crate) fn is_running(&self) -> bool {
        matches!(self.state, TransportState::Running { .. })
    }

    pub(crate) fn cycle_poll_delay(&self, now: Instant) -> Duration {
        match &self.state {
            TransportState::Running {
                controller,
                phase_entered_at,
                ..
            } if controller.needs_tight_polling() => {
                if now.saturating_duration_since(*phase_entered_at) >= Duration::from_millis(150) {
                    Duration::from_millis(16)
                } else {
                    Duration::from_millis(2)
                }
            }
            TransportState::Running { .. } if self.playback_speed > 2.0 => Duration::from_millis(8),
            _ => Duration::from_millis(16),
        }
    }

    pub(crate) fn owns_game(&self) -> bool {
        match &self.state {
            TransportState::Running { controller, .. } => controller.is_owned(),
            TransportState::Idle => false,
        }
    }

    pub(crate) fn running_command(&self) -> Option<TasCommand> {
        match &self.state {
            TransportState::Running { request, .. } => Some(request.command),
            TransportState::Idle => None,
        }
    }

    pub(crate) fn status_label(&self) -> Option<&'static str> {
        match &self.state {
            TransportState::Running { controller, .. } => {
                let phase = controller.phase_name();
                if phase.starts_with("Restart") {
                    Some("Restarting…")
                } else if phase.starts_with("Watch") {
                    Some("Watching replay…")
                } else {
                    Some("Syncing…")
                }
            }
            TransportState::Idle => None,
        }
    }

    pub(crate) fn resume_or_playback_speed(&self) -> f32 {
        self.resume_speed.unwrap_or(self.playback_speed)
    }

    pub(crate) fn speed_to_assert(&self, mode: u32) -> f32 {
        if self.resume_speed.is_some() && mode == TasMode::Rec as u32 {
            self.resume_or_playback_speed()
        } else {
            self.playback_speed
        }
    }

    pub(crate) fn clear_catchup(&mut self) {
        if let Some(saved) = self.resume_speed.take() {
            self.playback_speed = saved;
        }
    }

    pub(crate) fn set_resume_speed(
        &mut self,
        speed: f32,
        shared: Option<&mut TasSharedMemoryClient>,
    ) {
        self.resume_speed = Some(speed);
        if let TransportState::Running {
            pending_resume_speed,
            ..
        } = &mut self.state
        {
            *pending_resume_speed = Some(speed);
        }
        if let Some(shared) = shared {
            if !foreign_owner(shared.state()) && (!self.is_running() || self.owns_game()) {
                shared.state_mut().cont_resume_speed = speed;
            }
        }
    }

    pub(crate) fn start(
        &mut self,
        request: ArmRequest,
        catchup_speed: f32,
        shared: Option<&mut TasSharedMemoryClient>,
        now: Instant,
        log: &mut UiLog,
    ) {
        let command = request.command;
        if command == TasCommand::ArmContinue {
            if self.resume_speed.is_none() {
                self.resume_speed = Some(self.playback_speed);
            }
            self.playback_speed = catchup_speed;
        } else {
            self.clear_catchup();
            if command == TasCommand::ArmRec {
                self.playback_speed = DEFAULT_PLAYBACK_SPEED;
            }
        }

        if request.gate > 0 {
            if let Some(shared) = shared.as_deref() {
                let n = tas_shared::align::pre_gate_hold_overwrites(
                    &shared.state().input_log,
                    request.gate,
                );
                if n > 0 {
                    log.push(format!(
                        "WARNING: {} recorded input frame(s) in the {} frames before the gate differ from the gate mask; alignment replays them AS the gate mask",
                        n, tas_shared::align::GATE_ALIGN_PRE_GATE_LEAD
                    ));
                }
            }
        }

        let cont_resume_speed = if command == TasCommand::ArmContinue {
            self.resume_speed.unwrap_or(DEFAULT_PLAYBACK_SPEED)
        } else {
            0.0
        };

        let cfg = ArmConfig {
            arm: request.arm(),
            speed: self.playback_speed,
            continue_from_frame: request.continue_from_frame,
            gate_align_rec: request.gate,
            max_retries: if request.gate > 0 {
                ALIGN_MAX_RETRIES
            } else {
                0
            },
            input_model: request.input_model,
            trajectory_ticks: request.trajectory_ticks,
        };
        self.last_outcome = None;
        let controller = TransportController::new(cfg);
        let phase_name = controller.phase_name();
        self.state = TransportState::Running {
            controller,
            phase_name,
            phase_entered_at: now,
            deadline: now + CYCLE_BUDGET,
            request,
            pending_resume_speed: Some(cont_resume_speed),
        };
        let resume_at = if command == TasCommand::ArmContinue {
            format!(" @frame {}", request.continue_from_frame)
        } else {
            String::new()
        };
        log.push(format!(
            "In-process restart → {:?}{} (speed {}x)",
            command, resume_at, self.playback_speed
        ));
    }

    pub(crate) fn step(
        &mut self,
        mut shared: Option<&mut TasSharedMemoryClient>,
        host: &dyn Host,
        log: &mut UiLog,
    ) -> Option<CycleEvent> {
        let TransportState::Running {
            controller,
            phase_name,
            phase_entered_at,
            deadline,
            request,
            pending_resume_speed,
        } = &mut self.state
        else {
            return None;
        };
        let label = request.label();
        let spin_budget = if host.now().saturating_duration_since(*phase_entered_at)
            < Duration::from_millis(150)
        {
            Duration::from_millis(40)
        } else {
            Duration::ZERO
        };
        let mut spin_until = host.now() + spin_budget;
        loop {
            let Some(port) = shared.as_deref_mut() else {
                self.state = TransportState::Idle;
                return Some(CycleEvent::Lost);
            };
            let outcome = controller.step(port);
            let current_phase = controller.phase_name();
            if current_phase != *phase_name {
                *phase_name = current_phase;
                *phase_entered_at = host.now();
                spin_until = spin_until.max(*phase_entered_at + Duration::from_millis(40));
            }
            if controller.is_owned() {
                if let Some(resume) = pending_resume_speed.take() {
                    port.state_mut().cont_resume_speed = resume;
                }
            }
            match outcome {
                StepOutcome::InProgress => {
                    if host.now() > *deadline {
                        log.push(format!(
                            "{} gave up: stalled in {} for {}s",
                            label,
                            controller.phase_name(),
                            CYCLE_BUDGET.as_secs()
                        ));
                        return Some(CycleEvent::Stalled);
                    }
                    if !controller.needs_tight_polling() || host.now() >= spin_until {
                        return Some(CycleEvent::Yielded);
                    }
                    host.wait(Duration::from_millis(1));
                }
                StepOutcome::Reroll { attempt, observed } => {
                    let mismatch = observed
                        .map(|frame| frame.to_string())
                        .unwrap_or_else(|| "?".to_string());
                    log.push(format!(
                        "{} watcher reroll {}/{} (first mismatch at gate+{})",
                        label, attempt, ALIGN_MAX_RETRIES, mismatch
                    ));
                }
                StepOutcome::Done {
                    retries_used,
                    completed_via,
                } => {
                    if retries_used > 0 {
                        log.push(format!(
                            "{} watcher accepted after {} restart retr{}",
                            label,
                            retries_used,
                            if retries_used == 1 { "y" } else { "ies" }
                        ));
                    }
                    self.last_outcome = Some((retries_used + 1, completed_via));
                    self.state = TransportState::Idle;
                    set_suppress_input(shared, false);
                    return Some(CycleEvent::Done);
                }
                StepOutcome::Aborted { reason } => {
                    log.push(format!("{} aborted: {}", label, reason));
                    return Some(CycleEvent::Aborted { reason });
                }
            }
        }
    }

    pub(crate) fn cancel(&mut self, mut shared: Option<&mut TasSharedMemoryClient>) {
        if let TransportState::Running { mut controller, .. } =
            std::mem::replace(&mut self.state, TransportState::Idle)
        {
            if let Some(shared) = shared.as_deref_mut() {
                controller.release(shared);
            }
        }
        set_suppress_input(shared, false);
    }

    pub(crate) fn hand_over_to_rec(&mut self, mut shared: Option<&mut TasSharedMemoryClient>) {
        if let TransportState::Running { mut controller, .. } =
            std::mem::replace(&mut self.state, TransportState::Idle)
        {
            if let Some(shared) = shared.as_deref_mut() {
                controller.release(shared);
            }
            set_suppress_input(shared, false);
        }
    }

    pub(crate) fn forget_for_new_game(
        &mut self,
        shared: Option<&mut TasSharedMemoryClient>,
        mapping_is_old: bool,
    ) {
        let owned_cycle = self.is_running();
        self.state = TransportState::Idle;
        if owned_cycle && mapping_is_old {
            set_suppress_input(shared, false);
        }
    }

    pub(crate) fn restore_speed_after_abort(&mut self, shared: Option<&mut TasSharedMemoryClient>) {
        self.clear_catchup();
        if let Some(shared) = shared {
            if !foreign_owner(shared.state()) {
                shared.state_mut().playback_speed = self.playback_speed;
            }
        }
    }
}

pub(crate) fn set_suppress_input(shared: Option<&mut TasSharedMemoryClient>, on: bool) {
    if let Some(shared) = shared {
        let want = on as u32;
        if shared.state().cont_suppress_input != want {
            shared.state_mut().cont_suppress_input = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::{Path, PathBuf};

    use super::*;

    struct MockClockHost {
        now: Cell<Instant>,
    }

    impl MockClockHost {
        fn new(start: Instant) -> Self {
            Self {
                now: Cell::new(start),
            }
        }

        fn advance(&self, delta: Duration) {
            self.now.set(self.now.get() + delta);
        }
    }

    impl Host for MockClockHost {
        fn now(&self) -> Instant {
            self.now.get()
        }
        fn wait(&self, d: Duration) {
            self.advance(d);
        }
        fn key_is_down(&self, _vk: i32) -> bool {
            false
        }
        fn game_pid(&self) -> Option<u32> {
            None
        }
        fn foreground_pid(&self) -> Option<u32> {
            None
        }
        fn pick_load_path(&self, _level_id: u32) -> Option<PathBuf> {
            None
        }
        fn pick_save_path(&self, _level: Option<&str>, _default_name: &str) -> Option<PathBuf> {
            None
        }
        fn open_file(&self, _path: &Path) {}
        fn open_folder(&self, _path: &Path) -> Result<(), String> {
            Ok(())
        }
        fn diagnostics_dir(&self) -> PathBuf {
            PathBuf::new()
        }
    }

    #[test]
    fn a_catchup_asserts_its_speed_until_rec() {
        let mut transport = TransportRuntime::new(0.5);
        assert_eq!(transport.speed_to_assert(TasMode::Rec as u32), 0.5);
        transport.resume_speed = Some(0.5);
        transport.playback_speed = 64.0;
        assert_eq!(transport.speed_to_assert(TasMode::Play as u32), 64.0);
        assert_eq!(transport.speed_to_assert(TasMode::Off as u32), 64.0);
        assert_eq!(transport.speed_to_assert(TasMode::Rec as u32), 0.5);
        transport.clear_catchup();
        assert_eq!(transport.speed_to_assert(TasMode::Rec as u32), 0.5);
    }

    #[test]
    fn cycle_poll_delay_stays_fast_during_catchup_and_calm_during_1x_watch() {
        let clock = MockClockHost::new(Instant::now());
        let mut transport = TransportRuntime::new(1.0);
        assert_eq!(
            transport.cycle_poll_delay(clock.now()),
            Duration::from_millis(16)
        );
        let req = ArmRequest {
            command: TasCommand::ArmContinue,
            arming_allowed: true,
            recorded: 500,
            continue_from_frame: 400,
            gate: 299,
            input_model: tas_shared::TAS_INPUT_MODEL_HELD,
            trajectory_ticks: u32::MAX,
        };
        let cfg = ArmConfig {
            arm: Arm::Continue,
            speed: 256.0,
            continue_from_frame: 400,
            gate_align_rec: 299,
            max_retries: 0,
            input_model: tas_shared::TAS_INPUT_MODEL_HELD,
            trajectory_ticks: u32::MAX,
        };
        transport.playback_speed = 256.0;
        let t0 = clock.now();
        let controller = TransportController::new(cfg);
        let phase_name = controller.phase_name();
        transport.state = TransportState::Running {
            controller,
            phase_name,
            phase_entered_at: t0,
            deadline: t0 + Duration::from_secs(10),
            request: req,
            pending_resume_speed: None,
        };
        assert_eq!(
            transport.cycle_poll_delay(clock.now()),
            Duration::from_millis(2)
        );
        clock.advance(Duration::from_millis(200));
        assert_eq!(
            transport.cycle_poll_delay(clock.now()),
            Duration::from_millis(16)
        );
        let mut log = crate::ui_log::UiLog::default();
        let mut shared = TasSharedMemoryClient::new_test_mapping();
        shared.state_mut().mode = TasMode::Off as u32;
        shared.state_mut().restart_state = 2;
        shared.state_mut().owner_pid = std::process::id();
        shared.state_mut().owner_result = tas_shared::TAS_OWNER_RESULT_OWNED;
        let _ = transport.step(Some(&mut shared), &clock, &mut log);
        assert_eq!(
            transport.cycle_poll_delay(clock.now()),
            Duration::from_millis(2),
            "entering a new tight-polling phase must restore fast polling"
        );
        clock.advance(Duration::from_millis(110));
        assert_eq!(
            transport.cycle_poll_delay(clock.now()),
            Duration::from_millis(16),
            "stalling 150ms in the new tight-polling phase must back off again"
        );
        if let TransportState::Running { controller, .. } = &mut transport.state {
            for _ in 0..8 {
                let _ = controller.step(&mut shared);
                let req_seq = shared
                    .state()
                    .owner_request_seq
                    .load(std::sync::atomic::Ordering::Acquire);
                if req_seq > 0 {
                    shared
                        .state()
                        .owner_ack_seq
                        .store(req_seq, std::sync::atomic::Ordering::Release);
                }
                shared.state_mut().command = tas_shared::TasCommand::Idle as u32;
                shared.state_mut().restart_state = 2;
                if !controller.needs_tight_polling() {
                    break;
                }
            }
            assert!(!controller.needs_tight_polling());
        }
        assert_eq!(
            transport.cycle_poll_delay(clock.now()),
            Duration::from_millis(8)
        );
        transport.playback_speed = 1.0;
        assert_eq!(
            transport.cycle_poll_delay(clock.now()),
            Duration::from_millis(16)
        );
    }
}
