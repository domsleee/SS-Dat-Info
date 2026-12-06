use std::thread;
use std::time::{Duration, Instant};

use tas_shared::{TasCommand, TasMode};

use crate::harness;
use crate::replay;

const RECORDING: &str = "FE-tremendous.tasrec";
const SPLICE_FRAME: u32 = 2200;
const VERIFY_FRAMES: u32 = 2199;
const TRIALS: u32 = 3;
const SPLICE_TIMEOUT_SECS: u64 = 120;
const SLOW_SPEED: f32 = 1.0;
const FAST_SPEED: f32 = 64.0;
const TURBO_SPEED: f32 = 256.0;
const FAST_MIN_RATIO: f64 = 20.0;
const TURBO_MIN_RATIO: f64 = 40.0;
const TURBO_OVER_FAST_MAX_RATIO: f64 = 0.65;

struct TrialSample {
    restart_secs: f64,
    arm_secs: f64,
    catchup_secs: f64,
    ticks: u32,
    live_gate: u32,
    end_coord: [f32; 3],
}

fn time_to_splice(
    client: &mut tas_shared::TasSharedMemoryClient,
    restart_secs: f64,
    rec_gate: u32,
) -> Option<TrialSample> {
    client.state_mut().playback_pos = 0;
    let arm_start = Instant::now();
    let generation = client.state().arm_generation;
    client.send_command(TasCommand::ArmContinue);

    while client.state().arm_generation == generation {
        if arm_start.elapsed() > Duration::from_secs(2) {
            return None;
        }
        thread::sleep(Duration::from_millis(1));
    }
    let arm_secs = arm_start.elapsed().as_secs_f64();
    let catchup_start = Instant::now();
    let tick_start = client.frame_count_volatile();
    let rel_verify = VERIFY_FRAMES - rec_gate;
    let approve_depth = tas_shared::align::ALIGN_VERIFY_FRAMES.min(SPLICE_FRAME - rec_gate);

    let mut approved = false;
    loop {
        let live_gate = client.state().gate_index;
        let pos = client.playback_pos_volatile();
        if live_gate != 0 {
            if !approved && pos >= live_gate + approve_depth {
                client.state_mut().cont_splice_approved = 1;
                approved = true;
            }
            let target_pos = live_gate + rel_verify;
            if pos >= target_pos {
                let catchup_secs = catchup_start.elapsed().as_secs_f64();
                let ticks = client
                    .frame_count_volatile()
                    .saturating_sub(tick_start)
                    .max(1);
                let idx = (target_pos - 1) as usize;
                let end_coord = *client.state().play_coords.get(idx)?;
                return Some(TrialSample {
                    restart_secs,
                    arm_secs,
                    catchup_secs,
                    ticks,
                    live_gate,
                    end_coord,
                });
            }
        }
        let mode = client.mode_volatile();
        if mode == TasMode::Off as u32 {
            return None;
        }
        if catchup_start.elapsed() > Duration::from_secs(SPLICE_TIMEOUT_SECS) {
            return None;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

struct SpeedTiming {
    speed: f32,
    median_catchup_secs: f64,
    median_restart_secs: f64,
    median_arm_secs: f64,
    median_total_secs: f64,
    median_ticks: f64,
    samples: usize,
    end_coords: Vec<[f32; 3]>,
}

fn measure_speed(
    client: &mut tas_shared::TasSharedMemoryClient,
    rec: &replay::LoadedRecording,
    rec_gate: u32,
    speed: f32,
) -> SpeedTiming {
    println!("\n  --- {speed:.0}× ---");
    let mut catchup_samples = Vec::with_capacity(TRIALS as usize);
    let mut restart_samples = Vec::with_capacity(TRIALS as usize);
    let mut arm_samples = Vec::with_capacity(TRIALS as usize);
    let mut total_samples = Vec::with_capacity(TRIALS as usize);
    let mut tick_samples = Vec::with_capacity(TRIALS as usize);
    let mut end_coords = Vec::with_capacity(TRIALS as usize);
    for t in 0..TRIALS {
        client.state_mut().playback_speed = speed;
        replay::write_to_shared(client, rec);
        let restart_start = Instant::now();
        if !harness::restart_inprocess(client) {
            println!("    trial {}: restart timed out — skipped", t + 1);
            harness::stop(client);
            thread::sleep(Duration::from_millis(200));
            continue;
        }
        let restart_secs = restart_start.elapsed().as_secs_f64();
        {
            let st = client.state_mut();
            st.continue_from_frame = SPLICE_FRAME;
            st.gate_align_rec = rec_gate;
            st.cont_splice_approved = 0;
            st.playback_speed = speed;
        }
        match time_to_splice(client, restart_secs, rec_gate) {
            Some(sample) => {
                let total = sample.restart_secs + sample.arm_secs + sample.catchup_secs;
                println!(
                    "    trial {}: catchup={:.3}s (restart={:.0}ms arm={:.0}ms total={:.3}s) ticks={} gate={} end=({:.3},{:.3},{:.3})",
                    t + 1,
                    sample.catchup_secs,
                    sample.restart_secs * 1000.0,
                    sample.arm_secs * 1000.0,
                    total,
                    sample.ticks,
                    sample.live_gate,
                    sample.end_coord[0],
                    sample.end_coord[1],
                    sample.end_coord[2],
                );
                catchup_samples.push(sample.catchup_secs);
                restart_samples.push(sample.restart_secs);
                arm_samples.push(sample.arm_secs);
                total_samples.push(total);
                tick_samples.push(sample.ticks as f64);
                end_coords.push(sample.end_coord);
            }
            None => println!(
                "    trial {}: did not reach aligned splice frame {}",
                t + 1,
                VERIFY_FRAMES
            ),
        }
        harness::stop(client);
        thread::sleep(Duration::from_millis(200));
    }
    let samples = catchup_samples.len();
    let median_catchup_secs =
        crate::timing::complete_median(&mut catchup_samples, TRIALS as usize).unwrap_or(f64::NAN);
    let median_restart_secs =
        crate::timing::complete_median(&mut restart_samples, TRIALS as usize).unwrap_or(f64::NAN);
    let median_arm_secs =
        crate::timing::complete_median(&mut arm_samples, TRIALS as usize).unwrap_or(f64::NAN);
    let median_total_secs =
        crate::timing::complete_median(&mut total_samples, TRIALS as usize).unwrap_or(f64::NAN);
    let median_ticks =
        crate::timing::complete_median(&mut tick_samples, TRIALS as usize).unwrap_or(f64::NAN);
    println!(
        "    median: catchup={:.3}s restart={:.0}ms arm={:.0}ms total={:.3}s ticks={:.0} ({} samples)",
        median_catchup_secs,
        median_restart_secs * 1000.0,
        median_arm_secs * 1000.0,
        median_total_secs,
        median_ticks,
        samples
    );
    SpeedTiming {
        speed,
        median_catchup_secs,
        median_restart_secs,
        median_arm_secs,
        median_total_secs,
        median_ticks,
        samples,
        end_coords,
    }
}

fn coord_delta(a: [f32; 3], b: [f32; 3]) -> Option<f32> {
    if !a.iter().all(|v| v.is_finite()) || !b.iter().all(|v| v.is_finite()) {
        return None;
    }
    if a.map(f32::to_bits) == b.map(f32::to_bits) {
        return Some(0.0);
    }
    Some(((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt())
}

fn max_coord_delta(baseline: [f32; 3], coords: &[[f32; 3]]) -> Option<f32> {
    if coords.is_empty() {
        return None;
    }
    let mut worst = 0.0f32;
    for &c in coords {
        let d = coord_delta(baseline, c)?;
        if d > worst {
            worst = d;
        }
    }
    Some(worst)
}

fn judge_scaling(
    expected_coord: [f32; 3],
    slow: &SpeedTiming,
    fast: &SpeedTiming,
    turbo: &SpeedTiming,
) -> Result<(f64, f64, f64), String> {
    if slow.samples != TRIALS as usize
        || fast.samples != TRIALS as usize
        || turbo.samples != TRIALS as usize
        || slow.end_coords.len() != TRIALS as usize
        || fast.end_coords.len() != TRIALS as usize
        || turbo.end_coords.len() != TRIALS as usize
    {
        return Err("not all planned trials completed — splice path not working".to_string());
    }
    if !slow.median_catchup_secs.is_finite()
        || !fast.median_catchup_secs.is_finite()
        || !turbo.median_catchup_secs.is_finite()
        || fast.median_catchup_secs <= 0.0
        || turbo.median_catchup_secs <= 0.0
    {
        return Err("non-finite or zero median catch-up timing".to_string());
    }
    let slow_delta = max_coord_delta(expected_coord, &slow.end_coords)
        .ok_or_else(|| "missing or non-finite 1× end coordinates".to_string())?;
    let fast_delta = max_coord_delta(expected_coord, &fast.end_coords)
        .ok_or_else(|| "missing or non-finite 64× end coordinates".to_string())?;
    let turbo_delta = max_coord_delta(expected_coord, &turbo.end_coords)
        .ok_or_else(|| "missing or non-finite 256× end coordinates".to_string())?;
    if slow_delta != 0.0 {
        return Err(format!(
            "1× trials drifted from recording by {slow_delta:.6}"
        ));
    }
    if fast_delta != 0.0 {
        return Err(format!(
            "64× end coordinate drifted from recording by {fast_delta:.6}"
        ));
    }
    if turbo_delta != 0.0 {
        return Err(format!(
            "256× end coordinate drifted from recording by {turbo_delta:.6}"
        ));
    }
    let fast_ratio = slow.median_catchup_secs / fast.median_catchup_secs;
    let turbo_ratio = slow.median_catchup_secs / turbo.median_catchup_secs;
    let turbo_over_fast = turbo.median_catchup_secs / fast.median_catchup_secs;
    if fast_ratio < FAST_MIN_RATIO {
        return Err(format!(
            "64× catch-up is only {fast_ratio:.1}× faster than 1× (floor {FAST_MIN_RATIO:.1}×)"
        ));
    }
    if turbo_ratio < TURBO_MIN_RATIO {
        return Err(format!(
            "256× catch-up is only {turbo_ratio:.1}× faster than 1× (floor {TURBO_MIN_RATIO:.1}×) — quadratic ramp-up regression"
        ));
    }
    if turbo_over_fast > TURBO_OVER_FAST_MAX_RATIO {
        return Err(format!(
            "256× ({:.3}s) did not beat 64× ({:.3}s) by the required margin (ratio {turbo_over_fast:.2} > {TURBO_OVER_FAST_MAX_RATIO:.2})",
            turbo.median_catchup_secs, fast.median_catchup_secs
        ));
    }
    Ok((fast_ratio, turbo_ratio, turbo_over_fast))
}

pub fn run() -> bool {
    println!(
        "=== CATCH-UP SPEED test (aligned 1× vs {:.0}× vs {:.0}× to splice frame {}) ===",
        FAST_SPEED, TURBO_SPEED, VERIFY_FRAMES
    );

    let mut client = harness::ensure_game_running();
    harness::print_status(&client);
    harness::ensure_exclusive_runtime_ownership(&mut client, "catchup-speed scaling");
    let rec = match harness::load_fixture(&mut client, RECORDING) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return false;
        }
    };
    let Some(rec_gate) = tas_shared::align::detect_first_moving(&rec.rec_coords, rec.count)
        .filter(|&g| g > 0 && g < VERIFY_FRAMES)
    else {
        eprintln!("ERROR: recording {RECORDING} has no valid gate before frame {VERIFY_FRAMES}");
        return false;
    };
    let expected_coord = rec.rec_coords[(VERIFY_FRAMES - 1) as usize];
    println!(
        "  Fixture gate={} expected@frame {} = ({:.3},{:.3},{:.3})",
        rec_gate,
        VERIFY_FRAMES - 1,
        expected_coord[0],
        expected_coord[1],
        expected_coord[2]
    );

    let slow = measure_speed(&mut client, &rec, rec_gate, SLOW_SPEED);
    let fast = measure_speed(&mut client, &rec, rec_gate, FAST_SPEED);
    let turbo = measure_speed(&mut client, &rec, rec_gate, TURBO_SPEED);

    client.state_mut().playback_speed = 1.0;

    println!("\n=== CATCH-UP SPEED SUMMARY ===");
    for timing in [&slow, &fast, &turbo] {
        println!(
            "  {:3.0}×: catchup={:.3}s  restart={:.0}ms  arm={:.0}ms  total={:.3}s  ticks={:.0}  ({} samples)",
            timing.speed,
            timing.median_catchup_secs,
            timing.median_restart_secs * 1000.0,
            timing.median_arm_secs * 1000.0,
            timing.median_total_secs,
            timing.median_ticks,
            timing.samples
        );
    }

    for (label, coords) in [
        ("1×  ", &slow.end_coords),
        ("64× ", &fast.end_coords),
        ("256×", &turbo.end_coords),
    ] {
        if let Some(d) = max_coord_delta(expected_coord, coords) {
            println!("  splice end-coord max delta vs rec ({label}) = {d:.6}");
        }
    }

    match judge_scaling(expected_coord, &slow, &fast, &turbo) {
        Ok((fast_ratio, turbo_ratio, turbo_over_fast)) => {
            println!(
                "  effective catch-up: 64×={fast_ratio:.1}× (floor {FAST_MIN_RATIO:.0}×), 256×={turbo_ratio:.1}× (floor {TURBO_MIN_RATIO:.0}×), 256×/64×={turbo_over_fast:.2}"
            );
            println!("*** CATCH-UP SPEED OK ***");
            true
        }
        Err(reason) => {
            println!("*** CATCH-UP SPEED FAILED: {reason} ***");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timing(speed: f32, catchup: f64, coords: Vec<[f32; 3]>) -> SpeedTiming {
        SpeedTiming {
            speed,
            median_catchup_secs: catchup,
            median_restart_secs: 0.14,
            median_arm_secs: 0.01,
            median_total_secs: 0.15 + catchup,
            median_ticks: 2198.0,
            samples: coords.len(),
            end_coords: coords,
        }
    }

    #[test]
    fn scaling_accepts_linear_256x_catchup_with_exact_coords() {
        let p = [12.5, -3.25, 840.0];
        let res = judge_scaling(
            p,
            &timing(1.0, 22.0, vec![p; 3]),
            &timing(64.0, 0.36, vec![p; 3]),
            &timing(256.0, 0.11, vec![p; 3]),
        );
        assert!(res.is_ok(), "{res:?}");
    }

    #[test]
    fn scaling_rejects_old_quadratic_ramp_plateau() {
        let p = [12.5, -3.25, 840.0];
        let res = judge_scaling(
            p,
            &timing(1.0, 22.0, vec![p; 3]),
            &timing(64.0, 0.86, vec![p; 3]),
            &timing(256.0, 0.85, vec![p; 3]),
        );
        assert!(res.is_err());
    }

    #[test]
    fn scaling_rejects_any_coordinate_drift_in_any_trial() {
        let p = [12.5, -3.25, 840.0];
        let drifted = [12.5, -3.25, 840.001];
        assert!(judge_scaling(
            p,
            &timing(1.0, 22.0, vec![p; 3]),
            &timing(64.0, 0.36, vec![drifted, p, p]),
            &timing(256.0, 0.11, vec![p; 3]),
        )
        .is_err());
        assert!(judge_scaling(
            p,
            &timing(1.0, 22.0, vec![p; 3]),
            &timing(64.0, 0.36, vec![p; 3]),
            &timing(256.0, 0.11, vec![p, drifted, p]),
        )
        .is_err());
        assert!(judge_scaling(
            p,
            &timing(1.0, 22.0, vec![p, drifted, p]),
            &timing(64.0, 0.36, vec![p; 3]),
            &timing(256.0, 0.11, vec![p; 3]),
        )
        .is_err());
    }
}
