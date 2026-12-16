use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};

use crate::rider::TAS_CHARACTER_UNKNOWN;

pub const TAS_SHARED_MEMORY_NAME: &str = "Local\\SupremeTAS";

pub const TAS_SHARED_VERSION: u32 = 56;
pub const TAS_MENU_DOC_MAX: usize = 4096;
pub const TAS_MENU_CMD_TARGET_MAX: usize = 64;
pub const TAS_MENU_CMD_ACTIVATE: u32 = 1;
pub const TAS_MENU_CMD_FOCUS: u32 = 2;
pub const TAS_MENU_CMD_UP: u32 = 3;
pub const TAS_MENU_CMD_DOWN: u32 = 4;
pub const TAS_MENU_CMD_LEFT: u32 = 5;
pub const TAS_MENU_CMD_RIGHT: u32 = 6;
pub const TAS_MENU_CMD_TRIGGER: u32 = 7;
pub const TAS_MENU_RESULT_OK: u32 = 0;
pub const TAS_MENU_RESULT_NO_MENU: u32 = 1;
pub const TAS_MENU_RESULT_NOT_FOUND: u32 = 2;
pub const TAS_MENU_RESULT_DISABLED: u32 = 3;
pub const TAS_MENU_RESULT_BAD_KIND: u32 = 4;
pub const TAS_MENU_RESULT_FAULT: u32 = 5;
pub const TAS_MENU_RESULT_NOT_FOCUSABLE: u32 = 6;
pub const TAS_MENU_RESULT_STALE_PAGE: u32 = 7;
pub const TAS_MENU_RESULT_EXPIRED: u32 = 8;
pub const TAS_OWNER_ACQUIRE: u32 = 1;
pub const TAS_OWNER_RELEASE: u32 = 2;
pub const TAS_OWNER_RESULT_OWNED: u32 = 1;
pub const TAS_OWNER_RESULT_RELEASED: u32 = 2;
pub const TAS_OWNER_RESULT_BUSY: u32 = 3;
pub const TAS_OWNER_RESULT_NO_PROCESS: u32 = 4;
pub const TAS_OWNER_RESULT_WRONG_PROCESS: u32 = 5;
pub const TAS_OWNER_RESULT_NOT_OWNER: u32 = 6;
pub const TAS_OWNER_RESULT_BAD_KIND: u32 = 7;
pub const TAS_GAME_CALL_NONE: u32 = 0;
pub const TAS_GAME_CALL_MENU_TRIGGER: u32 = 1;
pub const TAS_GAME_CALL_MENU_MOVE: u32 = 2;
pub const TAS_GAME_CALL_MENU_FOCUS: u32 = 3;
pub const TAS_GAME_CALL_MENU_ACTIVE: u32 = 4;
pub const TAS_GAME_CALL_TIME_CURRENT: u32 = 5;
pub const TAS_GAME_CALL_TEST_FAULT: u32 = 6;
pub const TAS_GAME_CALL_OBSERVER_FLUSH: u32 = 7;
pub const TAS_CRASH_MODULE_MAX: usize = 32;
pub const TAS_INPUT_MODEL_INJECTED: u32 = 0;
pub const TAS_INPUT_MODEL_HELD: u32 = 1;
pub const TAS_RACE_CLOCK_STARTED: u32 = 1;
pub const TAS_RACE_CLOCK_FINISHED: u32 = 2;
pub const TAS_LEVEL_PATH_MAX: usize = 128;
pub const TAS_MENU_SCREEN_MAX: usize = 32;
pub const TAS_MAX_TICKS: usize = 65536;
pub const TAS_MAX_SEGMENTS: usize = 32;
pub const TAS_LOG_RING_SIZE: usize = 64;
pub const TAS_LOG_ENTRY_SIZE: usize = 120;

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TasCommand {
    Idle = 0,
    ArmRec = 1,
    ArmPlay = 2,
    Stop = 3,
    ArmContinue = 4,
    Restart = 5,
    StopForRestart = 9,
    TestFault = 0x7E57,
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TasMode {
    Off = 0,
    Rec = 1,
    Play = 2,
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TasLogSeverity {
    Debug = 0,
    Info = 1,
    Warn = 2,
    Error = 3,
}

#[repr(C)]
pub struct TasLogEntry {
    pub sequence: u32,
    pub severity: u32,
    pub text: [u8; TAS_LOG_ENTRY_SIZE],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct TasSegmentBoundary {
    pub frame: u32,
}

pub mod input_bits {
    pub const LEFT: u8 = 0x01;
    pub const RIGHT: u8 = 0x02;
    pub const UP: u8 = 0x04;
    pub const DOWN: u8 = 0x08;
    pub const JUMP: u8 = 0x10;
    pub const SHIFT: u8 = 0x20;

    pub const ALL: &[(u8, &str, &str)] = &[
        (LEFT, "L", "Left"),
        (RIGHT, "R", "Right"),
        (UP, "U", "Up"),
        (DOWN, "D", "Down"),
        (JUMP, "J", "Jump"),
        (SHIFT, "S", "Shift"),
    ];
}

#[repr(C)]
pub struct TasSharedState {
    pub version: u32,

    pub command: u32,
    pub continue_from_frame: u32,

    pub mode: u32,
    pub recorded_count: u32,
    pub playback_pos: u32,
    pub player_x: f32,
    pub player_y: f32,
    pub player_z: f32,

    pub bb3b10_call_count: u32,
    pub handler_block_count: u32,
    pub frame_count: u32,
    pub bb3b10_block_count: u32,

    pub cycle_cave_hooked: u32,
    pub key_handler_cave_hooked: u32,
    pub observer_cave_hooked: u32,
    pub tick_cave_hooked: u32,
    pub replay_capture_hooked: u32,

    pub replay_ptr: u32,
    pub player_ptr: u32,

    pub playback_speed: f32,

    pub restart_state: u32,

    pub velocity_x: f32,
    pub velocity_y: f32,
    pub velocity_z: f32,
    pub tick_count: u32,

    pub segment_start_frame: u32,
    pub segment_count: u32,
    pub segment_boundaries: [TasSegmentBoundary; TAS_MAX_SEGMENTS],

    pub input_log: [u8; TAS_MAX_TICKS],
    pub rec_coords: [[f32; 3]; TAS_MAX_TICKS],
    pub play_coords: [[f32; 3]; TAS_MAX_TICKS],

    pub log_write_seq: u32,
    pub log_ring: [TasLogEntry; TAS_LOG_RING_SIZE],

    pub cont_resume_speed: f32,

    pub game_in_game: u32,

    pub level_id: u32,

    pub race_time_cs: u32,
    pub race_start_ts: u32,

    pub test_arg4_override: u32,
    pub arg4_source: u32,

    pub cont_suppress_input: u32,

    pub level_epoch: u32,
    pub level_scan_epoch: u32,

    pub level_path: [u8; TAS_LEVEL_PATH_MAX],
    pub level_path_gen: u32,
    pub level_ctx_seq: AtomicU32,

    pub arm_generation: u32,
    pub gate_index: u32,
    pub gate_align_rec: u32,
    pub capture_ok: u32,
    pub cont_splice_approved: u32,

    pub fpu_control_word: u32,
    pub renderer_id: u32,
    pub rider_character: u32,
    pub rider_stance: u32,
    pub rider_seq: AtomicU32,
    pub race_seq: AtomicU32,

    pub menu_screen: [u8; TAS_MENU_SCREEN_MAX],

    pub menu_seq: AtomicU32,
    pub menu_doc: [u8; TAS_MENU_DOC_MAX],

    pub menu_cmd_seq: AtomicU32,
    pub menu_cmd_kind: u32,
    pub menu_cmd_target: [u8; TAS_MENU_CMD_TARGET_MAX],
    pub menu_cmd_screen: [u8; TAS_MENU_SCREEN_MAX],
    pub menu_cmd_ack: AtomicU32,
    pub menu_cmd_result: u32,

    pub owner_request_seq: AtomicU32,
    pub owner_request_kind: u32,
    pub owner_request_pid: u32,
    pub owner_request_created_lo: u32,
    pub owner_request_created_hi: u32,
    pub owner_ack_seq: AtomicU32,
    pub owner_result: u32,
    pub owner_pid: u32,
    pub owner_generation: u32,

    pub game_call: u32,
    pub crash_seq: AtomicU32,
    pub crash_pid: u32,
    pub crash_code: u32,
    pub crash_address: u32,
    pub crash_game_call: u32,
    pub crash_thread_id: u32,
    pub crash_module_offset: u32,
    pub crash_module: [u8; TAS_CRASH_MODULE_MAX],
    pub game_exit_clean: u32,

    pub race_clock_bits: u32,
    pub race_clock_flags: u32,
    pub race_ab_cs: u32,
    pub race_ab_bits: u32,

    pub input_model: u32,

    pub race_finish_seq: AtomicU32,
    pub race_finish_tick: u32,
    pub race_finish_mode: u32,
    pub race_finish_valid: u32,
    pub race_finish_time_bits: u32,
}

const SEQLOCK_RETRIES: usize = 64;

pub(crate) unsafe fn load_u32(p: *const u32) -> u32 {
    AtomicU32::from_ptr(p.cast_mut()).load(Ordering::Relaxed)
}

pub(crate) unsafe fn load_u8(p: *const u8) -> u8 {
    AtomicU8::from_ptr(p.cast_mut()).load(Ordering::Relaxed)
}

pub(crate) fn with_seqlock<T>(seq: &AtomicU32, read: impl Fn() -> T) -> Option<T> {
    for _ in 0..SEQLOCK_RETRIES {
        let s1 = seq.load(Ordering::Acquire);
        if s1 & 1 != 0 {
            std::hint::spin_loop();
            continue;
        }
        let value = read();
        std::sync::atomic::fence(Ordering::Acquire);
        if seq.load(Ordering::Relaxed) == s1 {
            return Some(value);
        }
        std::hint::spin_loop();
    }
    None
}

pub fn rider_pair(state: &TasSharedState) -> (u32, u32) {
    with_seqlock(&state.rider_seq, || unsafe {
        (
            load_u32(&state.rider_character),
            load_u32(&state.rider_stance),
        )
    })
    .unwrap_or((TAS_CHARACTER_UNKNOWN, u32::MAX))
}

struct LevelCtx {
    epoch: u32,
    scan_epoch: u32,
    id: u32,
    path: [u8; TAS_LEVEL_PATH_MAX],
}

impl LevelCtx {
    fn resolved_id(&self) -> Option<u32> {
        (self.epoch == self.scan_epoch).then_some(self.id)
    }
}

unsafe fn read_level_id_ctx(s: *const TasSharedState) -> Option<(u32, u32, u32)> {
    with_seqlock(&(*s).level_ctx_seq, || {
        (
            load_u32(std::ptr::addr_of!((*s).level_epoch)),
            load_u32(std::ptr::addr_of!((*s).level_scan_epoch)),
            load_u32(std::ptr::addr_of!((*s).level_id)),
        )
    })
}

unsafe fn read_level_ctx(s: *const TasSharedState) -> Option<LevelCtx> {
    with_seqlock(&(*s).level_ctx_seq, || LevelCtx {
        epoch: load_u32(std::ptr::addr_of!((*s).level_epoch)),
        scan_epoch: load_u32(std::ptr::addr_of!((*s).level_scan_epoch)),
        id: load_u32(std::ptr::addr_of!((*s).level_id)),
        path: std::array::from_fn(|i| load_u8(std::ptr::addr_of!((*s).level_path[i]))),
    })
}

pub fn resolved_level_id(state: &TasSharedState) -> Option<u32> {
    let (epoch, scan_epoch, id) = unsafe { read_level_id_ctx(state) }?;
    (epoch == scan_epoch).then_some(id)
}

pub fn resolved_level_id_with_epoch(state: &TasSharedState) -> Option<(u32, u32)> {
    let (epoch, scan_epoch, id) = unsafe { read_level_id_ctx(state) }?;
    (epoch == scan_epoch).then_some((id, epoch))
}

pub fn level_context(state: &TasSharedState) -> Option<(u32, String)> {
    let ctx = unsafe { read_level_ctx(state) }?;
    let id = ctx.resolved_id()?;
    let end = ctx
        .path
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(ctx.path.len());
    Some((id, String::from_utf8_lossy(&ctx.path[..end]).into_owned()))
}

pub fn level_is_resolved(state: &TasSharedState) -> bool {
    resolved_level_id(state).is_some()
}

pub const ARG4_SOURCE_TIME_CURRENT: u32 = 1;

impl TasSharedState {
    pub fn mode_enum(&self) -> TasMode {
        match unsafe { std::ptr::read_volatile(&self.mode) } {
            1 => TasMode::Rec,
            2 => TasMode::Play,
            _ => TasMode::Off,
        }
    }

    pub fn mode_str(&self) -> &'static str {
        match unsafe { std::ptr::read_volatile(&self.mode) } {
            1 => "REC",
            2 => "PLAY",
            _ => "OFF",
        }
    }

    pub fn read_log_entries(&self, after_seq: u32) -> (Vec<(u32, TasLogSeverity, String)>, u32) {
        let read = |p: &u32| unsafe { load_u32(p) };
        let write_seq = read(&self.log_write_seq);
        if write_seq == 0 || after_seq >= write_seq {
            return (Vec::new(), after_seq);
        }

        let start = write_seq.saturating_sub(TAS_LOG_RING_SIZE as u32);
        let effective_start = start.max(after_seq);

        let mut entries = Vec::new();
        let mut cursor = effective_start;
        for seq in effective_start..write_seq {
            let idx = (seq % TAS_LOG_RING_SIZE as u32) as usize;
            let entry = &self.log_ring[idx];
            let published = read(&entry.sequence);
            std::sync::atomic::fence(Ordering::Acquire);
            if published != seq + 1 {
                if published > seq + 1 {
                    cursor = seq + 1;
                    continue;
                }
                break;
            }
            let severity = match read(&entry.severity) {
                0 => TasLogSeverity::Debug,
                2 => TasLogSeverity::Warn,
                3 => TasLogSeverity::Error,
                _ => TasLogSeverity::Info,
            };
            let mut raw = [0u8; TAS_LOG_ENTRY_SIZE];
            for (dst, src) in raw.iter_mut().zip(&entry.text) {
                *dst = unsafe { load_u8(src) };
            }
            std::sync::atomic::fence(Ordering::Acquire);
            let len = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
            let text = std::str::from_utf8(&raw[..len])
                .unwrap_or("<invalid utf8>")
                .to_string();
            if read(&entry.sequence) != seq + 1 {
                cursor = seq + 1;
                continue;
            }
            entries.push((seq + 1, severity, text));
            cursor = seq + 1;
        }
        (entries, cursor)
    }
}

pub fn zeroed_boxed() -> Box<TasSharedState> {
    unsafe { Box::<TasSharedState>::new_zeroed().assume_init() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_decoding_defaults_unknown_to_off() {
        let mut state = zeroed_boxed();
        for (word, mode, name) in [
            (0, TasMode::Off, "OFF"),
            (1, TasMode::Rec, "REC"),
            (2, TasMode::Play, "PLAY"),
        ] {
            state.mode = word;
            assert_eq!(state.mode_enum(), mode);
            assert_eq!(state.mode_str(), name);
        }
        for bogus in [3, 42, u32::MAX] {
            state.mode = bogus;
            assert_eq!(
                state.mode_enum(),
                TasMode::Off,
                "mode {} should map to Off",
                bogus
            );
            assert_eq!(state.mode_str(), "OFF");
        }
    }

    fn write_log_entry(state: &mut TasSharedState, seq: u32, severity: u32, text: &str) {
        let idx = (seq % TAS_LOG_RING_SIZE as u32) as usize;
        state.log_ring[idx].sequence = seq + 1;
        state.log_ring[idx].severity = severity;
        let bytes = text.as_bytes();
        let len = bytes.len().min(TAS_LOG_ENTRY_SIZE);
        state.log_ring[idx].text[..len].copy_from_slice(&bytes[..len]);
        if len < TAS_LOG_ENTRY_SIZE {
            state.log_ring[idx].text[len] = 0;
        }
    }

    #[test]
    fn read_log_entries_empty() {
        let state = zeroed_boxed();
        let (entries, cursor) = state.read_log_entries(0);
        assert!(entries.is_empty());
        assert_eq!(cursor, 0);
    }

    #[test]
    fn read_log_entries_single() {
        let mut state = zeroed_boxed();
        write_log_entry(&mut state, 0, 1, "first");
        state.log_write_seq = 1;

        let (entries, cursor) = state.read_log_entries(0);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, 1);
        assert_eq!(entries[0].2, "first");
        assert_eq!(cursor, 1);
    }

    #[test]
    fn read_log_entries_cursor_skips_already_seen() {
        let mut state = zeroed_boxed();
        for i in 0..5u32 {
            write_log_entry(&mut state, i, 0, &format!("msg{}", i));
        }
        state.log_write_seq = 5;

        let (entries, cursor) = state.read_log_entries(3);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].2, "msg3");
        assert_eq!(entries[1].2, "msg4");
        assert_eq!(cursor, 5);
    }

    #[test]
    fn read_log_entries_cursor_at_write_seq_returns_empty() {
        let mut state = zeroed_boxed();
        write_log_entry(&mut state, 0, 0, "msg0");
        state.log_write_seq = 1;

        let (entries, cursor) = state.read_log_entries(1);
        assert!(entries.is_empty());
        assert_eq!(cursor, 1);
    }

    #[test]
    fn read_log_entries_wraparound() {
        let mut state = zeroed_boxed();
        let total = TAS_LOG_RING_SIZE as u32 + 10;
        for i in 0..total {
            write_log_entry(&mut state, i, 0, &format!("w{}", i));
        }
        state.log_write_seq = total;

        let (entries, cursor) = state.read_log_entries(0);
        assert_eq!(entries.len(), TAS_LOG_RING_SIZE);
        assert_eq!(entries[0].2, "w10");
        assert_eq!(cursor, total);
    }

    #[test]
    fn read_log_entries_sequence_gap_skips_stale() {
        let mut state = zeroed_boxed();
        write_log_entry(&mut state, 0, 1, "zero");
        state.log_write_seq = 2;

        let (entries, cursor) = state.read_log_entries(0);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].2, "zero");
        assert_eq!(
            cursor, 1,
            "cursor stops at the unpublished slot, not past it"
        );
    }

    #[test]
    fn read_log_entries_waits_for_reserved_slot_then_reads_it() {
        let mut state = zeroed_boxed();
        state.log_write_seq = 1;
        let (entries, cursor) = state.read_log_entries(0);
        assert!(entries.is_empty());
        assert_eq!(
            cursor, 0,
            "cursor must not advance past an unpublished slot"
        );
        write_log_entry(&mut state, 0, 1, "hello");
        let (entries, cursor) = state.read_log_entries(cursor);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].2, "hello");
        assert_eq!(cursor, 1);
        let (entries, cursor) = state.read_log_entries(cursor);
        assert!(entries.is_empty());
        assert_eq!(cursor, 1);
    }
}

#[cfg(test)]
mod level_epoch_tests {
    use super::*;

    #[test]
    fn resolved_only_when_the_scan_ran_in_the_current_context() {
        let mut s = zeroed_boxed();

        s.level_epoch = 0;
        s.level_scan_epoch = 0;
        assert!(level_is_resolved(&s));

        s.level_id = 0;
        assert!(level_is_resolved(&s));

        assert!(level_is_resolved(&s), "an F5 restart must not unresolve");

        s.level_epoch = 1;
        assert!(
            !level_is_resolved(&s),
            "after a context swap the stale level_id must not be trusted, even \
             though it still holds a concrete (previous) track id"
        );

        s.level_id = 1;
        s.level_scan_epoch = 1;
        assert!(level_is_resolved(&s));
        assert_eq!(crate::level::code_from_id(s.level_id), Some("FM"));
    }

    #[test]
    fn resolved_read_returns_id_and_validity_together() {
        let mut s = zeroed_boxed();
        s.level_epoch = 7;
        s.level_scan_epoch = 7;
        s.level_id = 2;
        assert_eq!(resolved_level_id(&s), Some(2));

        s.level_epoch = 8;
        assert_eq!(
            resolved_level_id(&s),
            None,
            "a stale but concrete level_id must not be handed out as resolved"
        );
        assert_eq!(s.level_id, 2, "the stale id is still physically present");
    }

    #[test]
    fn unknown_level_id_alone_is_not_a_context_change() {
        let mut s = zeroed_boxed();
        s.level_epoch = 3;
        s.level_scan_epoch = 3;
        s.level_id = u32::MAX;

        assert!(level_is_resolved(&s));
        assert_eq!(crate::level::code_from_id(s.level_id), None);
    }
}

#[cfg(test)]
mod level_seqlock_tests {
    use super::*;

    #[test]
    fn seqlock_reader_never_sees_a_spliced_context() {
        use std::ptr::addr_of_mut;
        use std::sync::atomic::{fence, AtomicBool};
        use std::time::{Duration, Instant};

        const PATH_A: &str = "data/levels/Forest/Tracks/Easy/aaaaa";
        const PATH_B: &str = "data/levels/Alpine/Tracks/Hard/bbbbb";
        const ID_A: u32 = 0;
        const ID_B: u32 = 5;

        const MIN_RUN: Duration = Duration::from_millis(200);
        const MIN_FLIPS: u32 = 10;

        struct StopOnDrop<'a>(&'a AtomicBool);
        impl Drop for StopOnDrop<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }

        let mut boxed = zeroed_boxed();
        boxed.level_epoch = 1;
        boxed.level_scan_epoch = 1;
        let addr = addr_of_mut!(*boxed) as usize;
        let stop = AtomicBool::new(false);

        let (seen_a, seen_b, flips) = std::thread::scope(|scope| {
            let _stop = StopOnDrop(&stop);
            scope.spawn(|| {
                let s = addr as *mut TasSharedState;
                let mut which = false;
                while !stop.load(Ordering::Relaxed) {
                    let (src, id) = if which {
                        (PATH_A.as_bytes(), ID_A)
                    } else {
                        (PATH_B.as_bytes(), ID_B)
                    };
                    which = !which;
                    unsafe {
                        let seq = &(*s).level_ctx_seq;
                        seq.fetch_add(1, Ordering::Relaxed);
                        fence(Ordering::Release);
                        AtomicU32::from_ptr(addr_of_mut!((*s).level_id))
                            .store(id, Ordering::Relaxed);
                        for (i, &c) in src.iter().chain(&[0]).enumerate() {
                            AtomicU8::from_ptr(addr_of_mut!((*s).level_path[i]))
                                .store(c, Ordering::Relaxed);
                            if i % 8 == 0 {
                                std::hint::spin_loop();
                            }
                        }
                        seq.fetch_add(1, Ordering::Release);
                    }
                    for _ in 0..2_000 {
                        std::hint::spin_loop();
                    }
                }
            });

            let s = addr as *const TasSharedState;
            let (mut seen_a, mut seen_b, mut flips) = (0u32, 0u32, 0u32);
            let mut last = None;
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(10)
                && (start.elapsed() < MIN_RUN || flips < MIN_FLIPS)
            {
                let Some(ctx) = (unsafe { read_level_ctx(s) }) else {
                    continue;
                };
                let end = ctx
                    .path
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(ctx.path.len());
                let path = &ctx.path[..end];
                let is_a = if path.is_empty() {
                    continue;
                } else if (path, ctx.id) == (PATH_A.as_bytes(), ID_A) {
                    seen_a += 1;
                    true
                } else if (path, ctx.id) == (PATH_B.as_bytes(), ID_B) {
                    seen_b += 1;
                    false
                } else {
                    panic!(
                        "incoherent context: id {} path {:?} — expected exactly one \
                         publication, ({PATH_A:?}, {ID_A}) or ({PATH_B:?}, {ID_B})",
                        ctx.id,
                        String::from_utf8_lossy(path)
                    );
                };
                if last.replace(is_a).is_some_and(|was_a| was_a != is_a) {
                    flips += 1;
                }
            }
            (seen_a, seen_b, flips)
        });
        drop(boxed);

        assert!(
            seen_a > 0 && seen_b > 0 && flips >= MIN_FLIPS,
            "reader never kept up with the writer (A={seen_a} B={seen_b} \
             changes={flips}), so nothing was actually tested"
        );
    }

    #[test]
    fn odd_sequence_is_refused() {
        let mut s = zeroed_boxed();
        s.level_epoch = 4;
        s.level_scan_epoch = 4;
        s.level_ctx_seq.store(3, Ordering::Relaxed);
        assert_eq!(level_context(&s), None, "must not read while seq is odd");

        s.level_ctx_seq.store(4, Ordering::Relaxed);
        assert!(level_context(&s).is_some());
    }

    #[test]
    fn clean_sequence_does_not_imply_resolved() {
        let mut s = zeroed_boxed();
        s.level_ctx_seq.store(8, Ordering::Relaxed);
        s.level_epoch = 5;
        s.level_scan_epoch = 4;
        s.level_id = 2;
        assert_eq!(level_context(&s), None);
    }
}
