use crate::state::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RaceClock {
    pub seconds: f32,
    pub started: bool,
    pub finished: bool,
}

pub fn race_clock(state: &TasSharedState) -> Option<RaceClock> {
    let (bits, flags) = with_seqlock(&state.race_seq, || unsafe {
        (
            load_u32(&state.race_clock_bits),
            load_u32(&state.race_clock_flags),
        )
    })?;
    if bits == u32::MAX {
        return None;
    }
    let seconds = f32::from_bits(bits);
    (seconds.is_finite() && seconds >= 0.0).then_some(RaceClock {
        seconds,
        started: flags & TAS_RACE_CLOCK_STARTED != 0,
        finished: flags & TAS_RACE_CLOCK_FINISHED != 0,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RaceFinish {
    pub seq: u32,
    pub tick: u32,
    pub mode: u32,
    pub valid: bool,
    pub seconds: f32,
}

pub fn race_finish(state: &TasSharedState) -> Option<RaceFinish> {
    use std::sync::atomic::Ordering;
    let finish = with_seqlock(&state.race_finish_seq, || unsafe {
        RaceFinish {
            seq: state.race_finish_seq.load(Ordering::Relaxed) / 2,
            tick: load_u32(&state.race_finish_tick),
            mode: load_u32(&state.race_finish_mode),
            valid: load_u32(&state.race_finish_valid) != 0,
            seconds: f32::from_bits(load_u32(&state.race_finish_time_bits)),
        }
    })?;
    (finish.seq != 0 && finish.seconds.is_finite() && finish.seconds >= 0.0).then_some(finish)
}

pub fn hud_time_cs_from_clock(clock: Option<RaceClock>, fpu_control_word: u32) -> Option<u32> {
    let clock = clock?;
    clock
        .started
        .then(|| hud_cs(clock.seconds, extended_precision(fpu_control_word)))
}

pub fn hud_time_cs(state: &TasSharedState) -> Option<u32> {
    let clock = race_clock(state);
    let cw = unsafe { std::ptr::read_volatile(&state.fpu_control_word) };
    hud_time_cs_from_clock(clock, cw)
}

const TICK_CHECKPOINT_STRIDE: u32 = 256;
const TICK_CHECKPOINT_MAX: u32 = 70_000;

fn tick_checkpoints() -> &'static [u32] {
    use std::sync::OnceLock;
    static TABLE: OnceLock<Vec<u32>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let entries = (TICK_CHECKPOINT_MAX / TICK_CHECKPOINT_STRIDE) as usize + 1;
        let mut table = Vec::with_capacity(entries);
        let mut t = 0.0f32;
        for n in 0..=TICK_CHECKPOINT_MAX {
            if n % TICK_CHECKPOINT_STRIDE == 0 {
                table.push(t.to_bits());
            }
            t += 0.01f32;
        }
        table
    })
}

pub fn ticks(seconds: f32, limit: u32) -> Option<u32> {
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    let target_bits = seconds.to_bits();
    let table = tick_checkpoints();
    let idx = table
        .partition_point(|&bits| bits <= target_bits)
        .saturating_sub(1);
    let start_n = (idx as u32) * TICK_CHECKPOINT_STRIDE;
    if start_n > limit {
        return None;
    }
    let mut t = f32::from_bits(table[idx]);
    for n in start_n..=limit {
        if t.to_bits() == target_bits {
            return Some(n);
        }
        if t > seconds {
            return None;
        }
        t += 0.01f32;
    }
    None
}

pub fn hud_cs(seconds: f32, extended: bool) -> u32 {
    if !seconds.is_finite() || seconds < 0.0 {
        return 0;
    }
    let (mm, cc) = if extended {
        let t = seconds as f64;
        (
            (t * 0.016666668f32 as f64).trunc() as u32,
            (t * 100.0).trunc() as u32 % 100,
        )
    } else {
        (
            (seconds * 0.016666668f32).trunc() as u32,
            (seconds * 100.0f32).trunc() as u32 % 100,
        )
    };
    let ss = seconds.trunc() as u32 % 60;
    mm.saturating_mul(6000)
        .saturating_add(ss.saturating_mul(100))
        .saturating_add(cc)
}

pub fn extended_precision(fpu_control_word: u32) -> bool {
    (fpu_control_word >> 8) & 3 != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sum(n: u32) -> f32 {
        (0..n).fold(0.0f32, |t, _| t + 0.01f32)
    }

    #[test]
    fn ticks_invert_the_float_sum() {
        for n in [
            0, 1, 2, 255, 256, 257, 299, 511, 512, 6000, 30_000, 60_000, 69_999, 70_000,
        ] {
            assert_eq!(ticks(sum(n), 70_000), Some(n), "n = {n}");
        }
        assert_eq!(ticks(sum(70_500), 71_000), Some(70_500));
    }

    #[test]
    fn a_value_off_the_sum_has_no_tick_count() {
        assert_eq!(ticks(0.015, 65_536), None);
        assert_eq!(ticks(sum(100), 50), None, "beyond the limit");
    }

    #[test]
    fn hud_shows_the_drift_the_game_shows() {
        assert_eq!(hud_cs(sum(6000), true), 5999);
        assert_eq!(hud_cs(sum(30_000), true), 4 * 6000 + 59 * 100 + 98);
        assert_eq!(hud_cs(sum(60_000), true), 10 * 6000 + 27);
    }

    #[test]
    fn the_first_tick_reads_zero_at_53_bits() {
        assert_eq!(hud_cs(sum(1), true), 0);
        assert_eq!(hud_cs(0.0, false), 0);
    }

    #[test]
    fn precision_can_move_the_centiseconds_by_one() {
        assert_eq!(hud_cs(0.01, false), 1);
        assert_eq!(hud_cs(0.01, true), 0);
    }

    #[test]
    fn hud_time_shows_only_a_started_race() {
        let mut state = zeroed_boxed();
        state.race_clock_bits = u32::MAX;
        assert_eq!(hud_time_cs(&state), None, "no clock");
        state.race_clock_bits = sum(6000).to_bits();
        assert_eq!(hud_time_cs(&state), None, "not started");
        state.race_clock_flags = TAS_RACE_CLOCK_STARTED;
        state.fpu_control_word = 0x027F;
        assert_eq!(hud_time_cs(&state), Some(5999));
    }

    #[test]
    fn race_finish_counts_clean_publications_only() {
        use std::sync::atomic::Ordering;
        let mut state = zeroed_boxed();
        assert_eq!(race_finish(&state), None, "no finish yet");
        state.race_finish_tick = 7;
        state.race_finish_seq.store(3, Ordering::Relaxed);
        assert_eq!(race_finish(&state), None, "writer mid-update");
        state.race_finish_seq.store(4, Ordering::Relaxed);
        assert_eq!(race_finish(&state).map(|f| (f.seq, f.tick)), Some((2, 7)));
    }

    #[test]
    fn control_word_precision() {
        assert!(!extended_precision(0x007F));
        assert!(extended_precision(0x027F));
        assert!(extended_precision(0x037F));
    }

    #[test]
    fn non_finite_and_negative_clocks_are_rejected_without_overflow() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
            let mut state = zeroed_boxed();
            state.race_clock_bits = bad.to_bits();
            state.race_clock_flags = TAS_RACE_CLOCK_STARTED;
            assert_eq!(race_clock(&state), None);
            assert_eq!(ticks(bad, 100), None);
            assert_eq!(hud_cs(bad, true), 0);
            assert_eq!(hud_cs(bad, false), 0);
        }
        assert_eq!(hud_cs(f32::MAX, true), u32::MAX);
    }

    #[test]
    fn race_finish_rejects_non_finite_and_negative_seconds() {
        use std::sync::atomic::Ordering;
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.5] {
            let mut state = zeroed_boxed();
            state.race_finish_tick = 100;
            state.race_finish_time_bits = bad.to_bits();
            state.race_finish_seq.store(2, Ordering::Relaxed);
            assert_eq!(
                race_finish(&state),
                None,
                "bad seconds {bad:?} must be rejected"
            );
        }
    }
}
