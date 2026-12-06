use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use tas_shared::{
    TasCommand, TasMode, TasSharedMemoryClient, TAS_INPUT_MODEL_HELD, TAS_INPUT_MODEL_INJECTED,
};

use crate::command_edges::FIXTURE;
use crate::gamemem::GameMemory;
use crate::{drift, harness};

const TAILS: [&[u8]; 2] = [
    &[0, 0, 0, 0x02, 0x01, 0x02, 0x00],
    &[0, 0, 0, 0x03, 0x00, 0x01, 0x00],
];
const LENGTH: u32 = 1200;

pub fn run_pending() -> bool {
    println!(
        "=== RELEASE-PENDING: nothing stays held when a replay ends with queued presses ===\n"
    );
    harness::run_case("RELEASE-PENDING", |client| {
        let memory = GameMemory::attach().ok_or("cannot read the game's memory")?;
        for tail in TAILS {
            for model in [TAS_INPUT_MODEL_INJECTED, TAS_INPUT_MODEL_HELD] {
                play_tail(client, &memory, model, tail)?;
            }
        }
        Ok(String::new())
    })
}

fn play_tail(
    client: &mut TasSharedMemoryClient,
    memory: &GameMemory,
    model: u32,
    tail: &[u8],
) -> Result<(), String> {
    harness::stop(client);
    harness::load_fixture(client, FIXTURE)?;
    {
        let s = client.state_mut();
        let start = LENGTH as usize - tail.len();
        s.input_log[start..LENGTH as usize].copy_from_slice(tail);
        s.recorded_count = LENGTH;
        s.input_model = model;
        s.playback_speed = 4.0;
    }
    if !harness::restart_and_stabilize_inprocess(client) {
        return Err("restart failed".into());
    }
    harness::arm_play(client);
    let deadline = Instant::now() + Duration::from_secs(60);
    while client.mode_volatile() != TasMode::Off as u32 {
        if Instant::now() > deadline {
            return Err("the replay did not end".into());
        }
        thread::sleep(Duration::from_millis(5));
    }
    client.state_mut().playback_speed = 1.0;
    thread::sleep(Duration::from_millis(300));
    let observer = memory.observer_tas_mask()?;
    let buffer = memory.held_tas_mask()?;
    if observer != 0 || buffer != 0 {
        return Err(format!(
            "model {model}, tail {tail:?}: after the replay ended the observer holds {observer:#04x} and the key buffer {buffer:#04x}"
        ));
    }
    println!("  model {model}, tail {tail:?}: the replay ended with nothing held");
    Ok(())
}

pub fn run_on_arm() -> bool {
    println!(
        "=== RELEASE-ON-ARM: an arm on the tick a press is still queued leaves nothing held ===\n"
    );
    harness::run_case("RELEASE-ON-ARM", |client| {
        let memory = GameMemory::attach().ok_or("cannot read the game's memory")?;
        for arm in [TasCommand::ArmContinue, TasCommand::ArmRec] {
            arm_on_pending(client, &memory, arm)?;
        }
        Ok(String::new())
    })
}

fn arm_on_pending(
    client: &mut TasSharedMemoryClient,
    memory: &GameMemory,
    arm: TasCommand,
) -> Result<(), String> {
    const T: u32 = 900;
    harness::stop(client);
    harness::load_fixture(client, FIXTURE)?;
    {
        let s = client.state_mut();
        for i in T as usize - 20..LENGTH as usize {
            s.input_log[i] = 0;
        }
        s.input_log[T as usize..T as usize + 4].copy_from_slice(&[0x02, 0x01, 0x02, 0x00]);
        s.recorded_count = LENGTH;
        s.input_model = TAS_INPUT_MODEL_INJECTED;
        s.continue_from_frame = 100;
        s.playback_speed = 4.0;
    }
    if !harness::restart_and_stabilize_inprocess(client) {
        return Err("restart failed".into());
    }
    harness::arm_play(client);
    let deadline = Instant::now() + Duration::from_secs(60);
    let wait_pos = |client: &TasSharedMemoryClient, pos: u32| -> Result<(), String> {
        while client.playback_pos_volatile() < pos {
            if Instant::now() > deadline || client.mode_volatile() != TasMode::Play as u32 {
                return Err(format!("the replay never reached tick {pos}"));
            }
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    };
    wait_pos(client, T - 30)?;
    client.state_mut().playback_speed = 0.05;
    wait_pos(client, T + 4)?;
    let at = client.playback_pos_volatile();
    client.send_command(arm);
    thread::sleep(Duration::from_millis(1000));
    let observer = memory.observer_tas_mask()?;
    let buffer = memory.held_tas_mask()?;
    harness::stop(client);
    client.state_mut().playback_speed = 1.0;
    thread::sleep(Duration::from_millis(300));
    if at != T + 4 {
        return Err(format!("{arm:?}: sent at tick {at}, not {}; rerun", T + 4));
    }
    if observer != 0 || buffer != 0 {
        return Err(format!(
            "{arm:?} on the pending tick: the observer holds {observer:#04x}, the key buffer {buffer:#04x}"
        ));
    }
    println!("  {arm:?} on the tick RIGHT's press was queued: nothing held afterwards");
    Ok(())
}

pub fn run_enter_spam() -> bool {
    println!("=== PLAY-ENTER-SPAM: real Enter taps leave an injected replay bit for bit ===\n");
    harness::run_case("PLAY-ENTER-SPAM", enter_spam)
}

fn enter_spam(client: &mut TasSharedMemoryClient) -> Result<String, String> {
    harness::stop(client);
    harness::load_fixture(client, FIXTURE)?;
    let count = client.state().recorded_count.min(2000);
    client.state_mut().recorded_count = count;
    client.state_mut().input_model = TAS_INPUT_MODEL_INJECTED;
    client.state_mut().playback_speed = 1.0;
    let rec: Vec<[f32; 3]> = client.state().rec_coords[..count as usize].to_vec();
    harness::focus_game();
    let (rec_gate, live_gate) = harness::restart_play_aligned_unwatched(client)?;
    let running = Arc::new(AtomicBool::new(true));
    let flag = running.clone();
    let tapper = thread::spawn(move || -> Result<u32, String> {
        let mut keys = harness::PicoKeys::open_checked()?;
        let mut taps = 0;
        while flag.load(Ordering::Relaxed) {
            if !keys.send(0xFC) {
                return Err("Pico Enter failed".into());
            }
            thread::sleep(Duration::from_millis(30));
            if !keys.send(0xFF) {
                return Err("Pico release failed".into());
            }
            taps += 1;
            thread::sleep(Duration::from_millis(40));
        }
        Ok(taps)
    });
    let end = live_gate + (count - rec_gate);
    let finished = harness::wait_playback(client, end);
    running.store(false, Ordering::Relaxed);
    let taps = tapper.join().map_err(|_| "the Pico thread panicked")??;
    if !finished {
        return Err("the replay did not finish".into());
    }
    let (mismatches, _) = drift::bit_mismatches(
        &rec,
        &client.state().play_coords,
        rec_gate,
        live_gate,
        count - rec_gate,
    );
    if mismatches > 0 {
        return Err(format!(
            "{mismatches} ticks differ with Enter tapped {taps} times"
        ));
    }
    println!(
        "  {} ticks from the gate replayed bit for bit with Enter tapped {taps} times",
        count - rec_gate
    );
    Ok(String::new())
}
