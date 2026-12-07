use serde::Serialize;

use crate::drift;
use crate::gates;
use crate::harness;
use crate::patterns;

#[derive(Debug, Serialize)]
pub struct AcceptanceResult {
    pub baseline_neutral: bool,
    pub steering: bool,
    pub replay_steered: bool,
    pub zero_drift: bool,
    pub baseline_count: u32,
    pub rec_count: u32,
    pub max_drift_x: f64,
    pub max_drift_z: f64,
    pub max_base_vs_rec_x: f64,
    pub max_play_vs_base_x: f64,
    pub gates_pass: bool,
    pub playback_complete: bool,
    pub rec_gate: u32,
    pub play_gate: u32,
}

impl AcceptanceResult {
    pub fn all_pass(&self) -> bool {
        self.baseline_neutral
            && self.steering
            && self.replay_steered
            && self.gates_pass
            && self.zero_drift
            && self.playback_complete
    }
}

const REC_DURATION_SECS: u64 = 5;

const STEER_PATTERN: &str = "R";
const STEER_HOLD_TICKS: u32 = 450;
const STEER_RELEASE_TICKS: u32 = 50;

pub fn run() -> AcceptanceResult {
    if let Err(error) = harness::PicoKeys::open_checked() {
        eprintln!("ACCEPTANCE SETUP FAILED: {error}");
        std::process::exit(1);
    }
    let mut client = harness::ensure_game_running();
    harness::print_status(&client);

    harness::assert_proven_config(&client);

    println!("\n=== Three-Phase Acceptance Test ===\n");

    println!("--- Phase 1: BASELINE (no steering) ---");
    if !harness::restart_and_stabilize_inprocess(&mut client) {
        eprintln!("ERROR: Game not alive for Phase 1");
        std::process::exit(1);
    }

    harness::arm_rec(&mut client);
    println!("  Recording baseline for {}s...", REC_DURATION_SECS);
    std::thread::sleep(std::time::Duration::from_secs(REC_DURATION_SECS));

    let baseline_count = client.state().recorded_count;
    harness::stop(&mut client);
    println!("  Baseline: {} ticks", baseline_count);

    if baseline_count == 0 {
        eprintln!("ERROR: No baseline ticks recorded");
        std::process::exit(1);
    }

    let n = baseline_count as usize;
    let baseline_coords: Vec<[f32; 3]> = client.state().rec_coords[..n].to_vec();

    let baseline_neutral = {
        let s = client.state();
        let transitions = crate::drift::count_transitions(&s.input_log, n);
        let first_in = crate::drift::first_input_tick(&s.input_log, n);
        println!(
            "  BASELINE diagnostics: transitions={} firstInput={}",
            transitions, first_in
        );
        transitions == 0 && first_in < 0
    };

    println!("\n--- Phase 2: RECORD (with Pico steering) ---");
    if !harness::restart_and_stabilize_inprocess(&mut client) {
        eprintln!("ERROR: Game not alive for Phase 2");
        std::process::exit(1);
    }

    harness::arm_rec(&mut client);

    println!("  Steering via Pico HID for {}s...", REC_DURATION_SECS);
    let steps = patterns::build_from_pattern(STEER_PATTERN, STEER_HOLD_TICKS);
    if !harness::drive_or_stop(&mut client, &steps) {
        std::process::exit(1);
    }
    std::thread::sleep(std::time::Duration::from_millis(
        STEER_RELEASE_TICKS as u64 * 10,
    ));

    let rec_count = client.state().recorded_count;
    harness::stop(&mut client);
    println!("  Recorded: {} ticks", rec_count);

    if rec_count == 0 {
        eprintln!("ERROR: No steered ticks recorded");
        std::process::exit(1);
    }

    let n_rec = rec_count as usize;
    let rec_coords: Vec<[f32; 3]> = client.state().rec_coords[..n_rec].to_vec();

    let rec_start = client.state().rec_coords[0];
    println!(
        "  REC start: ({:.4}, {:.4}, {:.4})",
        rec_start[0], rec_start[1], rec_start[2]
    );

    println!("\n--- Phase 3: PLAYBACK ---");
    let alignment = harness::restart_play_aligned_inprocess(&mut client);
    let (rec_gate, play_gate) = alignment.unwrap_or((0, 0));
    let expected_end = play_gate.saturating_add(rec_count.saturating_sub(rec_gate));
    let play_ok = alignment.is_some() && harness::wait_playback(&client, expected_end);

    if !play_ok {
        eprintln!("WARNING: Playback did not complete normally");
    }

    let state = client.state();
    harness::print_results(&client);

    let compare_count = baseline_count.min(rec_count) as usize;
    let max_base_vs_rec_x = max_distance(&baseline_coords[..compare_count], &rec_coords);
    let steering = max_base_vs_rec_x > 1.0;

    let play_compare = baseline_count.min(state.playback_pos) as usize;
    let max_play_vs_base_x = max_distance(&baseline_coords[..play_compare], &state.play_coords);
    let replay_steered = max_play_vs_base_x > 1.0;

    let compared = state
        .playback_pos
        .saturating_sub(play_gate)
        .min(rec_count.saturating_sub(rec_gate));
    let drift_result = drift::compute_gate_relative_drift(state, rec_gate, play_gate, compared);
    let (_, first_bit_mismatch) = drift::bit_mismatches(
        &state.rec_coords,
        &state.play_coords,
        rec_gate,
        play_gate,
        compared,
    );
    let zero_drift = drift_result.is_zero();

    let assessment = gates::run_gates(state, rec_count, rec_gate, play_gate);
    assessment.print_summary();

    let result = AcceptanceResult {
        baseline_neutral,
        steering,
        replay_steered,
        zero_drift,
        baseline_count,
        rec_count,
        max_drift_x: drift_result.max_drift_x,
        max_drift_z: drift_result.max_drift_z,
        max_base_vs_rec_x,
        max_play_vs_base_x,
        gates_pass: assessment.all_pass(),
        playback_complete: play_ok,
        rec_gate,
        play_gate,
    };

    println!("\n=== ACCEPTANCE VERDICT ===");
    println!(
        "VERDICT: baseline_neutral={} steering={} replay_steered={} zero_drift={}",
        result.baseline_neutral, result.steering, result.replay_steered, result.zero_drift
    );
    println!(
        "  base_vs_rec_X={:.4}  play_vs_base_X={:.4}",
        result.max_base_vs_rec_x, result.max_play_vs_base_x
    );
    println!(
        "  max_drift_X={:.9}  max_drift_Z={:.9}",
        result.max_drift_x, result.max_drift_z
    );
    println!(
        "  first gate-relative bit mismatch={:?}",
        first_bit_mismatch
    );

    if result.all_pass() {
        println!("\n*** ACCEPTANCE TEST PASSED ***");
    } else {
        println!("\n*** ACCEPTANCE TEST FAILED ***");
    }

    result
}

fn max_distance(a: &[[f32; 3]], b: &[[f32; 3]]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(p, q)| {
            (0..3)
                .map(|axis| (p[axis] as f64 - q[axis] as f64).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .fold(0.0, f64::max)
}
