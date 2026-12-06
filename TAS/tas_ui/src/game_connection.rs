use std::time::{Duration, Instant};

use tas_shared::TasSharedMemoryClient;

use crate::host::Host;
use crate::recording;
use crate::ui_log::UiLog;

pub(crate) struct GameConnection {
    pub(crate) shared: Option<TasSharedMemoryClient>,
    pub(crate) connect_error: Option<String>,
    last_reconnect_attempt: Instant,
    pub(crate) log_read_cursor: u32,
    pub(crate) game_pid_cached: Option<u32>,
    pub(crate) game_pid_seen: Option<u32>,
    pub(crate) expect_ring_restart: Option<u32>,
    pub(crate) game_exit_banner: Option<String>,
    game_exit_reported_pid: Option<u32>,
    crash_seq_seen: u32,
    last_frame_count: u32,
    stale_frame_ticks: u32,
    last_health_check: Instant,
    pub(crate) cycle_fc: u32,
    cycle_fc_seeded: bool,
    pub(crate) cycle_advance_at: Instant,
    pub(crate) last_resolved_level: Option<String>,
    last_resolved_epoch: Option<u32>,
}

pub(crate) struct LiveIdentity {
    pub(crate) physics: Option<String>,
    pub(crate) rider: Option<String>,
    pub(crate) stamps: recording::IdentityStamps,
    pub(crate) level: LiveLevel,
}

pub(crate) enum LiveLevel {
    Resolved(Option<&'static str>),
    Changed,
    Frozen,
}

impl GameConnection {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            shared: None,
            connect_error: None,
            last_reconnect_attempt: now,
            log_read_cursor: 0,
            game_pid_cached: None,
            game_pid_seen: None,
            expect_ring_restart: None,
            game_exit_banner: None,
            game_exit_reported_pid: None,
            crash_seq_seen: 0,
            last_frame_count: 0,
            stale_frame_ticks: 0,
            last_health_check: now,
            cycle_fc: 0,
            cycle_fc_seeded: false,
            cycle_advance_at: now.checked_sub(Duration::from_secs(600)).unwrap_or(now),
            last_resolved_level: None,
            last_resolved_epoch: None,
        }
    }

    pub(crate) fn open(&mut self) {
        match TasSharedMemoryClient::open() {
            Ok(s) => self.shared = Some(s),
            Err(e) => self.connect_error = Some(e),
        }
    }

    pub(crate) fn try_reconnect(&mut self) -> bool {
        match TasSharedMemoryClient::open() {
            Ok(s) => {
                self.shared = Some(s);
                self.connect_error = None;
                self.cycle_fc_seeded = false;
                self.game_exit_reported_pid = None;
                self.crash_seq_seen = 0;
                true
            }
            Err(e) => {
                self.connect_error = Some(e);
                false
            }
        }
    }

    pub(crate) fn reconnect_due(&mut self, now: Instant) -> bool {
        if now.saturating_duration_since(self.last_reconnect_attempt) < Duration::from_secs(2) {
            return false;
        }
        self.last_reconnect_attempt = now;
        true
    }

    pub(crate) fn disconnect(&mut self) {
        self.shared = None;
        self.connect_error =
            Some("Supreme.exe has exited. Inject TAS_Helper.dll after restarting the game.".into());
        self.stale_frame_ticks = 0;
        self.log_read_cursor = 0;
        self.game_pid_cached = None;
        self.game_pid_seen = None;
        self.expect_ring_restart = None;
        self.crash_seq_seen = 0;
        self.last_resolved_epoch = None;
        self.last_resolved_level = None;
    }

    pub(crate) fn sample_activity(&mut self, now: Instant) -> Option<u32> {
        let fc = self.shared.as_ref()?.frame_count_volatile();
        if !self.cycle_fc_seeded {
            self.cycle_fc_seeded = true;
            self.cycle_fc = fc;
        } else if fc < self.cycle_fc {
            return Some(fc);
        } else if fc != self.cycle_fc {
            self.cycle_fc = fc;
            self.cycle_advance_at = now;
        }
        None
    }

    pub(crate) fn health_check_due(&mut self, now: Instant) -> bool {
        if now.saturating_duration_since(self.last_health_check) < Duration::from_secs(1) {
            return false;
        }
        self.last_health_check = now;
        true
    }

    pub(crate) fn stale_check_due(&mut self) -> bool {
        let Some(shared) = self.shared.as_ref() else {
            return false;
        };
        let current_frame = shared.frame_count_volatile();
        if current_frame == self.last_frame_count {
            self.stale_frame_ticks += 1;
            self.stale_frame_ticks.is_multiple_of(5)
        } else {
            self.last_frame_count = current_frame;
            self.stale_frame_ticks = 0;
            false
        }
    }

    pub(crate) fn rebaseline(&mut self, fc: u32) {
        self.cycle_fc = fc;
        self.last_frame_count = fc;
        self.stale_frame_ticks = 0;
    }

    pub(crate) fn reset_for_new_game(&mut self, fc: u32) {
        self.rebaseline(fc);
        self.game_pid_cached = None;
        self.crash_seq_seen = 0;
        self.last_resolved_epoch = None;
        self.last_resolved_level = None;
    }

    pub(crate) fn arming_allowed(&self, now: Instant) -> bool {
        self.shared
            .as_ref()
            .is_some_and(|shared| shared.state().game_in_game != 0 && self.ticking_within(now, 400))
    }

    pub(crate) fn ticking_within(&self, now: Instant, ms: u64) -> bool {
        now.saturating_duration_since(self.cycle_advance_at) < Duration::from_millis(ms)
    }

    pub(crate) fn live_identity(&mut self) -> Option<LiveIdentity> {
        let shared = self.shared.as_ref()?;
        let level = match tas_shared::resolved_level_id_with_epoch(shared.state()) {
            Some((id, epoch)) => {
                let code = tas_shared::level::code_from_id(id);
                if let Some(c) = code {
                    self.last_resolved_level = Some(c.to_string());
                }
                self.last_resolved_epoch = Some(epoch);
                LiveLevel::Resolved(code)
            }
            None => {
                let epoch_now = shared.state().level_epoch;
                if self.last_resolved_epoch != Some(epoch_now) {
                    LiveLevel::Changed
                } else {
                    LiveLevel::Frozen
                }
            }
        };
        Some(LiveIdentity {
            physics: shared.physics_mode(),
            rider: shared.rider(),
            stamps: recording::IdentityStamps::from_live(shared.state()),
            level,
        })
    }

    pub(crate) fn live_level_code(&self) -> Option<&'static str> {
        self.shared
            .as_ref()
            .and_then(|s| tas_shared::resolved_level_id(s.state()))
            .and_then(tas_shared::level::code_from_id)
    }

    pub(crate) fn level_for_save(&self) -> Option<&str> {
        crate::level::level_for_save(
            self.shared
                .as_ref()
                .and_then(|s| crate::level::resolved_level_code(s.state())),
            self.last_resolved_level.as_deref(),
        )
    }

    pub(crate) fn live_finish_seq(&self) -> u32 {
        self.shared
            .as_ref()
            .and_then(|s| tas_shared::race_clock::race_finish(s.state()))
            .map_or(0, |f| f.seq)
    }

    pub(crate) fn game_pid_for_shortcuts(&mut self, host: &dyn Host) -> Option<u32> {
        self.game_pid_cached.or_else(|| {
            let resolved = host.game_pid();
            self.game_pid_cached = resolved;
            resolved
        })
    }

    pub(crate) fn drain_dll_log(&mut self, log: &mut UiLog) {
        let Some(ref shared) = self.shared else {
            return;
        };
        use tas_shared::TasLogSeverity;
        if shared.state().log_write_seq < self.log_read_cursor {
            self.log_read_cursor = 0;
        }
        let (entries, new_cursor) = shared.state().read_log_entries(self.log_read_cursor);
        self.log_read_cursor = new_cursor;
        for (_, severity, text) in entries {
            let prefix = match severity {
                TasLogSeverity::Debug => "[DLL:DBG]",
                TasLogSeverity::Info => "[DLL]",
                TasLogSeverity::Warn => "[DLL:WARN]",
                TasLogSeverity::Error => "[DLL:ERR]",
            };
            log.push(format!("{} {}", prefix, text));
        }
    }

    pub(crate) fn poll_crash_record(&mut self, pid: u32, log: &mut UiLog) {
        let Some(shared) = self.shared.as_ref() else {
            return;
        };
        let seq = shared
            .state()
            .crash_seq
            .load(std::sync::atomic::Ordering::Acquire);
        if seq == self.crash_seq_seen || (seq & 1) != 0 {
            return;
        }
        self.crash_seq_seen = seq;
        if let Some(record) = tas_shared::crash::crash_record(shared.state(), pid) {
            let banner =
                format!("The game faulted: {record}. It may be showing its own error dialog.");
            log.push(banner.as_str());
            self.game_exit_banner = Some(banner);
        }
    }

    pub(crate) fn report_game_exit(&mut self, pid: u32, take_saved: bool, log: &mut UiLog) {
        if self.game_exit_reported_pid == Some(pid) {
            return;
        }
        self.game_exit_reported_pid = Some(pid);
        let Some(shared) = self.shared.as_ref() else {
            return;
        };
        let saved = if take_saved {
            " The take in progress was saved to history."
        } else {
            ""
        };
        let banner = match tas_shared::crash::game_exit(shared.state(), pid) {
            tas_shared::crash::GameExit::Clean => {
                log.push("The game closed normally");
                return;
            }
            tas_shared::crash::GameExit::Crashed(record) => {
                format!("The game crashed: {record}.{saved}")
            }
            tas_shared::crash::GameExit::Unexplained => format!(
                "The game closed without a crash record: it was killed, or it crashed \
                 where the TAS could not see.{saved}"
            ),
        };
        log.push(banner.as_str());
        self.game_exit_banner = Some(banner);
    }
}
