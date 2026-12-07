use crate::harness;
use std::thread;
use std::time::Duration;
use tas_shared::{input_bits, TasCommand, ARG4_SOURCE_TIME_CURRENT, TAS_MAX_TICKS};

const STEER_START: usize = 360;
const STEER_END: usize = 560;
const TOTAL: u32 = 580;
const TURN_MIN: f64 = 6.0;
const CONTRAST_MIN: f64 = 5.0;
const BOGUS_ARG4: u32 = 0x00BA_DBAD;

fn replay_turn_swing(
    client: &mut tas_shared::TasSharedMemoryClient,
    override_arg4: u32,
) -> Option<(f64, u32)> {
    if !harness::restart_and_stabilize_inprocess(client) {
        eprintln!("ERROR: game not alive for restart");
        return None;
    }
    {
        let s = client.state_mut();
        s.test_arg4_override = override_arg4;
        s.arg4_source = 0;
        s.input_model = tas_shared::TAS_INPUT_MODEL_INJECTED;
        for (i, slot) in s.input_log[..TOTAL as usize].iter_mut().enumerate() {
            *slot = if (STEER_START..STEER_END).contains(&i) {
                input_bits::RIGHT
            } else {
                0
            };
        }
        s.recorded_count = TOTAL;
    }
    harness::arm_play(client);
    if !harness::wait_playback(client, STEER_END as u32) {
        eprintln!("ERROR: playback did not reach the steered span");
        harness::stop(client);
        client.state_mut().test_arg4_override = 0;
        return None;
    }
    thread::sleep(Duration::from_millis(200));
    let end = STEER_END.min(TAS_MAX_TICKS);
    let coords: Vec<[f32; 3]> = client.state().play_coords[..end].to_vec();
    let arg4_source = client.state().arg4_source;
    harness::stop(client);
    client.state_mut().test_arg4_override = 0;

    let end = end.min(coords.len());
    if end <= STEER_START + 50 {
        eprintln!(
            "  (replay covered too few steered frames: {})",
            end.saturating_sub(STEER_START)
        );
        return None;
    }
    let xs = &coords[STEER_START..end];
    let xmin = xs.iter().map(|c| c[0] as f64).fold(f64::INFINITY, f64::min);
    let xmax = xs
        .iter()
        .map(|c| c[0] as f64)
        .fold(f64::NEG_INFINITY, f64::max);
    Some((xmax - xmin, arg4_source))
}

pub fn run() -> bool {
    println!("=== STEER-IMPACT regression test (live) ===");
    println!(
        "  Invariant: replaying a hard RIGHT turns the boarder with a correct \
         BB3B10 arg4, and is silently discarded (straight) with a wrong one."
    );
    let mut client = harness::ensure_game_running();

    println!(
        "  Phase A: forced WRONG arg4 (0x{:06X}) — expect NO turn ...",
        BOGUS_ARG4
    );
    let Some((wrong_swing, _)) = replay_turn_swing(&mut client, BOGUS_ARG4) else {
        println!("*** STEER-IMPACT INCONCLUSIVE (phase A did not produce a usable replay) ***");
        return false;
    };
    println!("    phase A lateral swing = {:.3}", wrong_swing);

    println!("  Phase B: live Time stamp (override 0) — expect a turn via Time::Current ...");
    let Some((live_swing, live_source)) = replay_turn_swing(&mut client, 0) else {
        println!("*** STEER-IMPACT INCONCLUSIVE (phase B did not produce a usable replay) ***");
        return false;
    };
    println!(
        "    phase B lateral swing = {:.3}, arg4_source = {} (1 = Time::Current)",
        live_swing, live_source
    );

    client.send_command(TasCommand::Stop);

    let b_ok = live_swing >= TURN_MIN;
    let a_ok = wrong_swing <= live_swing - CONTRAST_MIN;
    let src_ok = live_source == ARG4_SOURCE_TIME_CURRENT;
    if a_ok && b_ok && src_ok {
        println!(
            "*** STEER-IMPACT OK: wrong Time → natural line ({:.2}, ≥{:.1} under the \
             live run), live Kernel::Time::Current → turn ({:.2} ≥ {:.1}). Injection \
             is Time-gated and steers via the game's own clock. ***",
            wrong_swing, CONTRAST_MIN, live_swing, TURN_MIN
        );
        return true;
    }
    if !b_ok {
        println!(
            "*** STEER-IMPACT FAILED: the live Time stamp did NOT steer the boarder (swing \
             {:.2} < {:.1}) — injected steering is dead (broken inject path / Time stamp) ***",
            live_swing, TURN_MIN
        );
    } else if !a_ok {
        println!(
            "*** STEER-IMPACT FAILED: a WRONG event Time still steered (swing {:.2} vs live \
             {:.2}, contrast < {:.1}) — injection is ignoring the Time stamp (the guard can't \
             detect a real-world stale stamp) ***",
            wrong_swing, live_swing, CONTRAST_MIN
        );
    }
    if !src_ok {
        println!(
            "*** STEER-IMPACT FAILED: arg4_source = {} (expected 1 = Kernel::Time::Current) — \
             the proper Time path didn't fire ***",
            live_source
        );
    }
    false
}
