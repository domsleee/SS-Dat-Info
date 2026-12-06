pub const ALIGN_MAX_RETRIES: u32 = 0;

pub const ALIGN_VERIFY_FRAMES: u32 = 1024;

pub const GATE_ALIGN_PRE_GATE_LEAD: u32 = 8;

pub fn describe_divergence(
    play_coords: &[[f32; 3]],
    rec_coords: &[[f32; 3]],
    live_gate: u32,
    rec_gate: u32,
    at: u32,
) -> String {
    let get = |coords: &[[f32; 3]], base: u32| {
        base.checked_add(at)
            .and_then(|i| coords.get(i as usize).copied())
    };
    match (get(rec_coords, rec_gate), get(play_coords, live_gate)) {
        (Some(r), Some(p)) => format!(
            "gate+{at}: recorded ({}, {}, {}) vs replayed ({}, {}, {})",
            r[0], r[1], r[2], p[0], p[1], p[2]
        ),
        _ => format!("gate+{at}"),
    }
}

pub fn detect_first_moving(rec_coords: &[[f32; 3]], recorded_count: u32) -> Option<u32> {
    let start = rec_coords.first()?.map(f32::to_bits);
    let n = (recorded_count as usize).min(rec_coords.len());
    rec_coords[..n]
        .iter()
        .position(|c| c.map(f32::to_bits) != start)
        .map(|j| j as u32)
}

pub fn pre_gate_hold_overwrites(input_log: &[u8], rec_gate: u32) -> u32 {
    let g = rec_gate as usize;
    if g == 0 || g >= input_log.len() {
        return 0;
    }
    let mask = input_log[g];
    let from = g.saturating_sub(GATE_ALIGN_PRE_GATE_LEAD as usize);
    input_log[from..g].iter().filter(|&&b| b != mask).count() as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignVerdict {
    Pending,
    CaptureFailed,
    MissingTrajectory,
    Matched,
    Diverged { at: Option<u32> },
}

#[allow(clippy::too_many_arguments)]
pub fn check_aligned_trajectory(
    play_coords: &[[f32; 3]],
    rec_coords: &[[f32; 3]],
    recorded_count: u32,
    playback_pos: u32,
    live_gate: u32,
    rec_gate: u32,
    capture_ok: bool,
    max_depth_rel: u32,
) -> AlignVerdict {
    check_aligned_trajectory_from(
        play_coords,
        rec_coords,
        recorded_count,
        playback_pos,
        live_gate,
        rec_gate,
        capture_ok,
        max_depth_rel,
        0,
    )
    .0
}

#[allow(clippy::too_many_arguments)]
pub fn check_aligned_trajectory_from(
    play_coords: &[[f32; 3]],
    rec_coords: &[[f32; 3]],
    recorded_count: u32,
    playback_pos: u32,
    live_gate: u32,
    rec_gate: u32,
    capture_ok: bool,
    max_depth_rel: u32,
    verified_up_to: usize,
) -> (AlignVerdict, usize) {
    if !capture_ok {
        return (AlignVerdict::CaptureFailed, verified_up_to);
    }
    if live_gate == 0 || playback_pos <= live_gate {
        return (AlignVerdict::Pending, verified_up_to);
    }

    let rec_end = (recorded_count as usize).min(rec_coords.len());
    let rec_gate = rec_gate as usize;
    let live_gate = live_gate as usize;
    if rec_gate >= rec_end || live_gate >= play_coords.len() {
        return (AlignVerdict::MissingTrajectory, verified_up_to);
    }

    let depth = (rec_end - rec_gate)
        .min(ALIGN_VERIFY_FRAMES as usize)
        .min(max_depth_rel as usize);
    if depth == 0 {
        return (AlignVerdict::MissingTrajectory, verified_up_to);
    }
    let play_cap = play_coords.len().saturating_sub(live_gate);
    let available = (playback_pos as usize)
        .saturating_sub(live_gate)
        .min(play_cap)
        .min(depth);

    let start_k = verified_up_to.min(available);
    for k in start_k..available {
        let p = play_coords[live_gate + k];
        let r = rec_coords[rec_gate + k];
        if !p.iter().all(|v| v.is_finite())
            || !r.iter().all(|v| v.is_finite())
            || p.map(f32::to_bits) != r.map(f32::to_bits)
        {
            return (AlignVerdict::Diverged { at: Some(k as u32) }, k);
        }
    }

    let verdict = if available == depth {
        AlignVerdict::Matched
    } else if play_cap < depth {
        AlignVerdict::CaptureFailed
    } else {
        AlignVerdict::Pending
    };
    (verdict, available)
}

#[cfg(test)]
pub(crate) fn aligned_trajectory(
    rec_gate: usize,
    live_gate: usize,
    depth: usize,
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let len = (rec_gate.max(live_gate) + depth + 16).max(400);
    let mut rec = vec![[0.0; 3]; len];
    let mut play = vec![[0.0; 3]; len];
    for k in 0..depth {
        let point = [k as f32 + 1.25, k as f32 * 0.5 + 2.0, -(k as f32)];
        rec[rec_gate + k] = point;
        play[live_gate + k] = point;
    }
    (play, rec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_first_moving_finds_the_first_departure() {
        let mut c = vec![[1.0, 2.0, 3.0]; 10];
        c[5] = [1.0, 2.0, 3.5];
        assert_eq!(detect_first_moving(&c, 10), Some(5));
        assert_eq!(detect_first_moving(&[[1.0, 2.0, 3.0]; 10], 10), None);
        assert_eq!(detect_first_moving(&[], 0), None);
        let mut c2 = vec![[1.0, 2.0, 3.0]; 10];
        c2[5] = [9.0, 9.0, 9.0];
        assert_eq!(detect_first_moving(&c2, 3), None);
        assert_eq!(detect_first_moving(&c2, 6), Some(5));
    }

    #[test]
    fn matches_a_shifted_gate_relative_trajectory() {
        let (play, rec) = aligned_trajectory(299, 297, 101);
        assert_eq!(
            check_aligned_trajectory(&play, &rec, 400, 398, 297, 299, true, u32::MAX),
            AlignVerdict::Matched
        );
    }

    #[test]
    fn checks_past_the_settle_window() {
        let (mut play, rec) = aligned_trajectory(299, 297, 101);
        play[297 + 80][2] += 0.5;
        assert_eq!(
            check_aligned_trajectory(&play, &rec, 400, 398, 297, 299, true, u32::MAX),
            AlignVerdict::Diverged { at: Some(80) }
        );
    }

    #[test]
    fn cont_depth_is_capped_at_the_splice() {
        let (play, rec) = aligned_trajectory(299, 297, 70);
        assert_eq!(
            check_aligned_trajectory(&play, &rec, 400, 367, 297, 299, true, 70),
            AlignVerdict::Matched
        );
    }

    #[test]
    fn rejects_a_one_bit_hidden_state_difference() {
        let (mut play, rec) = aligned_trajectory(299, 297, 101);
        play[297][0] = f32::from_bits(play[297][0].to_bits() + 1);
        assert_eq!(
            check_aligned_trajectory(&play, &rec, 400, 298, 297, 299, true, u32::MAX),
            AlignVerdict::Diverged { at: Some(0) }
        );
    }

    #[test]
    fn waits_for_the_full_window_and_a_clean_capture() {
        let (play, rec) = aligned_trajectory(299, 297, 101);
        assert_eq!(
            check_aligned_trajectory(&play, &rec, 400, 397, 297, 299, true, u32::MAX),
            AlignVerdict::Pending
        );
        assert_eq!(
            check_aligned_trajectory(&play, &rec, 400, 398, 297, 299, false, u32::MAX),
            AlignVerdict::CaptureFailed
        );
    }

    #[test]
    fn insufficient_play_coords_capacity_reports_capture_failed() {
        let (play, rec) = aligned_trajectory(10, 395, 5);
        assert_eq!(
            check_aligned_trajectory(&play[..400], &rec[..400], 400, 400, 395, 10, true, u32::MAX),
            AlignVerdict::CaptureFailed
        );
        assert_eq!(
            describe_divergence(&play, &rec, u32::MAX, u32::MAX, 1),
            "gate+1"
        );
    }
}
