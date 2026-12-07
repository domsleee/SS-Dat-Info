use std::thread;
use std::time::{Duration, Instant};

use tas_shared::TasMode;

use crate::harness;

const SPLICE_AT: u32 = 2000;
const REPLAY_SPEED: f32 = 32.0;

pub fn run() -> bool {
    println!("=== BUG #2 REGRESSION: CONT-during-PLAY must not start REC ===\n");
    let mut client = harness::ensure_game_running();
    harness::print_status(&client);
    harness::stop_competing_tas_ui_writer();
    harness::stop(&mut client);
    thread::sleep(Duration::from_millis(100));

    let loaded = match harness::load_fixture(&mut client, "FE-10065.tasrec") {
        Ok(l) => l,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return false;
        }
    };
    client.state_mut().playback_speed = REPLAY_SPEED;
    println!("  Loaded {} ticks", loaded.count);

    if !harness::restart_and_stabilize_inprocess(&mut client) {
        eprintln!("ERROR: F5 restart failed");
        return false;
    }

    harness::arm_play(&mut client);

    let t0 = Instant::now();
    loop {
        let pos = client.playback_pos_volatile();
        if pos >= 100 {
            break;
        }
        if client.state().mode != TasMode::Play as u32 || t0.elapsed() > Duration::from_secs(10) {
            eprintln!(
                "  ERROR: replay didn't start (pos={}, mode={})",
                pos,
                client.state().mode
            );
            harness::stop(&mut client);
            return false;
        }
        thread::sleep(Duration::from_millis(2));
    }
    let pos_at_inject = client.playback_pos_volatile();
    if pos_at_inject >= SPLICE_AT || client.mode_volatile() != TasMode::Play as u32 {
        eprintln!("FAIL: missed the pre-splice injection window ({pos_at_inject})");
        harness::stop(&mut client);
        return false;
    }
    println!(
        "  Replay running (pos={}); injecting stray continue_from_frame={} mid-PLAY",
        pos_at_inject, SPLICE_AT
    );
    client.state_mut().continue_from_frame = SPLICE_AT;

    let mut hijacked = false;
    let mut crossed = false;
    let t1 = Instant::now();
    loop {
        let (mode, pos) = {
            let s = client.state();
            (s.mode, s.playback_pos)
        };
        if mode == TasMode::Rec as u32 {
            hijacked = true;
            println!("  !!! HIJACKED: mode flipped to REC at pos={}", pos);
            break;
        }
        if pos > SPLICE_AT + 100 {
            crossed = true;
            break;
        }
        if mode != TasMode::Play as u32 {
            crossed = pos >= SPLICE_AT;
            break;
        }
        if t1.elapsed() > Duration::from_secs(20) {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }

    harness::stop(&mut client);

    println!();
    if hijacked {
        println!(
            "*** BUG #2 FAILED: plain PLAY was hijacked into REC by a stray splice marker ***"
        );
        false
    } else if crossed {
        println!(
            "*** BUG #2 PASSED: replay crossed frame {} still in PLAY — no REC hijack ***",
            SPLICE_AT
        );
        true
    } else {
        println!("*** BUG #2 INCONCLUSIVE: replay never reached the splice frame ***");
        false
    }
}
