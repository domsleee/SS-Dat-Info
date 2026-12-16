use std::thread;
use std::time::{Duration, Instant};

use tas_shared::race_clock::race_clock;
use tas_shared::TasMode;

use crate::harness;
use crate::replay;
use crate::video_rate;

const RECORDING: &str = "FE-decent-done.tasrec";
const CONT_SPLICE_FRAME: u32 = 6700;
const FINISH_APPROACH_FRAME: u32 = 6400;
const DIALOG_IDLE_SECS: u64 = 12;
const MAX_TICKS_PER_SEC: f64 = 140.0;
const MIN_MENU_VIDEO_FPS: f64 = 10.0;
const MAX_MENU_VIDEO_FPS: f64 = 30.0;
const MIN_VIDEO_SAMPLE_HZ: f64 = 1.5 * MAX_MENU_VIDEO_FPS;

const HIGH_TIMES: &str = r"Saved_Data\Forest_Tracks_Easy_high_times.txt";
const HIGH_TIMES_BACKUP: &str = r"Saved_Data\Forest_Tracks_Easy_high_times.txt.tas-test-backup";
const SLOW_HIGH_TIMES: &str =
    "{\r\n\t\"penguy\",40.0,80.0,120.0,\"Cloudy\",\"1999/10/17\",1 \r\n}\r\n";

struct TestHighTimes {
    table: std::path::PathBuf,
    backup: std::path::PathBuf,
}

impl TestHighTimes {
    fn install() -> Result<Self, String> {
        let folder = harness::required_env("SUPREME_FOLDER")?;
        let folder = std::path::Path::new(&folder);
        let guard = Self {
            table: folder.join(HIGH_TIMES),
            backup: folder.join(HIGH_TIMES_BACKUP),
        };
        harness::kill_game();
        if guard.backup.exists() {
            println!("  Restoring the high-times table left by an interrupted run");
            guard.restore()?;
        }
        if guard.table.exists() {
            std::fs::copy(&guard.table, &guard.backup)
                .map_err(|e| format!("backing up {}: {e}", guard.table.display()))?;
        }
        std::fs::write(&guard.table, SLOW_HIGH_TIMES)
            .map_err(|e| format!("writing the test high-times table: {e}"))?;
        Ok(guard)
    }

    fn restore(&self) -> Result<(), String> {
        std::fs::copy(&self.backup, &self.table)
            .and_then(|_| std::fs::remove_file(&self.backup))
            .map_err(|e| {
                format!(
                    "restoring {} from {}: {e}",
                    self.table.display(),
                    self.backup.display()
                )
            })
    }
}

impl Drop for TestHighTimes {
    fn drop(&mut self) {
        harness::kill_game();
        if !self.backup.exists() {
            let _ = std::fs::remove_file(&self.table);
        } else if let Err(error) = self.restore() {
            eprintln!("ERROR: {error}; your table is still in the backup file");
        }
        harness::ensure_game_running();
    }
}

fn unfinished_quit_modal(client: &mut tas_shared::TasSharedMemoryClient) -> bool {
    const SCREEN: &str = "ID_ARCADE_IN_GAME_MENU";
    fn command(
        client: &mut tas_shared::TasSharedMemoryClient,
        kind: u32,
        target: &str,
    ) -> Option<u32> {
        let seq = tas_shared::menu_command_submit(client.state_mut(), kind, target, SCREEN).ok()?;
        crate::menu::wait_for_ack(client, seq)
    }
    println!("--- Unfinished race: confirmation must hide and protect the pause menu ---");
    if !harness::restart_and_stabilize_inprocess(client) || !harness::send_escape() {
        return false;
    }
    thread::sleep(Duration::from_millis(300));
    if command(
        client,
        tas_shared::TAS_MENU_CMD_ACTIVATE,
        "ID_IN_GAME_QUIT_GAME",
    ) != Some(tas_shared::TAS_MENU_RESULT_OK)
    {
        eprintln!("FAIL: could not open unfinished-race quit confirmation");
        return false;
    }
    thread::sleep(Duration::from_millis(300));
    let hidden = tas_shared::menu_doc(client.state()).is_none();
    let mut protected = true;
    for kind in [
        tas_shared::TAS_MENU_CMD_ACTIVATE,
        tas_shared::TAS_MENU_CMD_FOCUS,
        tas_shared::TAS_MENU_CMD_UP,
        tas_shared::TAS_MENU_CMD_DOWN,
        tas_shared::TAS_MENU_CMD_LEFT,
        tas_shared::TAS_MENU_CMD_RIGHT,
        tas_shared::TAS_MENU_CMD_TRIGGER,
    ] {
        protected &= command(client, kind, "ID_IN_GAME_QUIT_GAME")
            == Some(tas_shared::TAS_MENU_RESULT_NO_MENU);
    }
    if !harness::dismiss_finish_prompt() {
        return false;
    }
    thread::sleep(Duration::from_millis(300));
    let restored = tas_shared::menu_doc(client.state()).is_some()
        && command(client, tas_shared::TAS_MENU_CMD_ACTIVATE, "ID_CONTINUE")
            == Some(tas_shared::TAS_MENU_RESULT_OK);
    println!("  hidden={hidden}, all commands refused={protected}, Continue restored={restored}");
    hidden && protected && restored
}

fn idle_profile_passes(idle_ticks: u32, resumed_ticks: u32, peak_rate: f64) -> bool {
    idle_ticks <= 1 && resumed_ticks > 0 && (0.0..=MAX_TICKS_PER_SEC).contains(&peak_rate)
}

fn wait_engine_frozen(client: &tas_shared::TasSharedMemoryClient, deadline_secs: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(deadline_secs);
    let mut last_fc = client.state().frame_count;
    let mut stable_since = Instant::now();
    let mut last_beat = Instant::now();
    loop {
        if Instant::now() > deadline {
            let s = client.state();
            eprintln!(
                "ERROR: engine never froze at the dialog (fc={} pos={} mode={} rec={})",
                s.frame_count, s.playback_pos, s.mode, s.recorded_count
            );
            return false;
        }
        thread::sleep(Duration::from_millis(100));
        let state = client.state();
        if state.mode == TasMode::Off as u32
            && state.recorded_count > CONT_SPLICE_FRAME
            && state.playback_pos >= state.recorded_count
        {
            eprintln!("FAIL: fixture finished without the save prompt, although the test's slow high-times table should guarantee one");
            return false;
        }
        let fc = client.state().frame_count;
        if fc != last_fc {
            last_fc = fc;
            stable_since = Instant::now();
        } else if stable_since.elapsed() > Duration::from_secs(2) {
            let state = client.state();
            let progress = if state.mode == TasMode::Rec as u32 {
                state.recorded_count
            } else {
                state.playback_pos
            };
            let clock = race_clock(state);
            if progress > CONT_SPLICE_FRAME && clock.is_some_and(|c| c.started && c.seconds > 0.0) {
                return true;
            }
            eprintln!(
                "FAIL: engine froze before a finishing run (progress={progress}, race clock={clock:?})"
            );
            return false;
        }
        if last_beat.elapsed() > Duration::from_secs(5) {
            last_beat = Instant::now();
            let s = client.state();
            println!(
                "  [beat] fc={} pos={} mode={} rec={} tc={}",
                s.frame_count, s.playback_pos, s.mode, s.recorded_count, s.tick_count
            );
        }
    }
}

fn idle_dismiss_profile(client: &tas_shared::TasSharedMemoryClient, label: &str) -> (f64, bool) {
    println!(
        "  [{}] idling {}s at the dialog (untouched)...",
        label, DIALOG_IDLE_SECS
    );
    let t0 = client.state().tick_count;
    thread::sleep(Duration::from_secs(DIALOG_IDLE_SECS));
    let idled = client.state().tick_count.wrapping_sub(t0);
    println!(
        "  [{}] during idle: {} ticks advanced (must be ~0)",
        label, idled
    );

    if !harness::dismiss_finish_prompt() {
        eprintln!("FAIL: {label}: physical dialog dismissal failed");
        return (f64::INFINITY, false);
    }

    let mut prev = client.state().tick_count;
    let after_dismiss = prev;
    let mut max_bucket = 0u32;
    for _ in 0..30 {
        thread::sleep(Duration::from_millis(100));
        let tc = client.state().tick_count;
        max_bucket = max_bucket.max(tc.wrapping_sub(prev));
        prev = tc;
    }
    let rate = f64::from(max_bucket) * 10.0;
    let resumed_ticks = prev.wrapping_sub(after_dismiss);
    let resumed = resumed_ticks > 0;
    let ok = idle_profile_passes(idled, resumed_ticks, rate);
    if !resumed || idled > 1 {
        eprintln!("FAIL: {label}: idle ticks={idled}, resumed={resumed}");
        eprintln!(
            "Menu after dismissal: {:?}",
            tas_shared::menu_doc(client.state())
        );
    }
    println!(
        "  [{}] post-dismiss max rate {:.0} ticks/sec (ceiling {:.0}) -> {}",
        label,
        rate,
        MAX_TICKS_PER_SEC,
        if ok { "OK" } else { "BURST" }
    );
    (rate, ok)
}

pub fn run() -> bool {
    harness::stop_competing_tas_ui_writer();
    if let Err(error) = crate::pico::discover(true) {
        eprintln!("ERROR: Finish-dialog firmware preflight: {error}");
        return false;
    }
    let path = match harness::fixture_path(RECORDING) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return false;
        }
    };
    println!(
        "=== Save-dialog + menu-speed END TO END: {} ===",
        path.display()
    );

    let _high_times = match TestHighTimes::install() {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return false;
        }
    };
    let mut client = harness::ensure_game_running();
    harness::stop_competing_tas_ui_writer();
    harness::stop(&mut client);
    thread::sleep(Duration::from_millis(200));

    if !unfinished_quit_modal(&mut client) {
        eprintln!("FAIL: unfinished-race modal protection");
        return false;
    }

    let loaded = match replay::load_tasrec(&path) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("ERROR: {}", e);
            return false;
        }
    };
    replay::write_to_shared(&mut client, &loaded);
    println!("  {} ticks loaded", loaded.count);
    harness::focus_game();

    println!("--- PHASE A: aligned PLAY, 1x through the finish ---");
    client.state_mut().playback_speed = 64.0;
    if harness::restart_play_aligned_inprocess(&mut client).is_none() {
        eprintln!("ERROR: aligned PLAY failed to arm");
        return false;
    }
    let approach = Instant::now();
    while client.mode_volatile() == TasMode::Play as u32
        && client.playback_pos_volatile() < FINISH_APPROACH_FRAME
        && approach.elapsed() < Duration::from_secs(120)
    {
        thread::sleep(Duration::from_millis(10));
    }
    client.state_mut().playback_speed = 1.0;
    println!(
        "  1x from pos={} to the finish",
        client.playback_pos_volatile()
    );
    if !wait_engine_frozen(&client, 240) {
        return false;
    }
    println!(
        "  finish reached: pos={} race clock={:?}",
        client.state().playback_pos,
        race_clock(client.state())
    );
    let (_rate_a, pass_a) = idle_dismiss_profile(&client, "A/PLAY");
    if !pass_a {
        return false;
    }

    println!(
        "--- PHASE B: CONT from {} -> splice -> REC crosses the finish ---",
        CONT_SPLICE_FRAME
    );
    harness::stop(&mut client);
    thread::sleep(Duration::from_millis(300));
    replay::write_to_shared(&mut client, &loaded);
    client.state_mut().cont_resume_speed = 1.0;
    client.state_mut().playback_speed = 64.0;
    if !harness::restart_continue_and_splice_inprocess(&mut client, CONT_SPLICE_FRAME) {
        eprintln!("ERROR: CONT cycle failed");
        return false;
    }
    let mode_after = client.state().mode;
    println!(
        "  splice done: mode={} ({}) recorded_count={}",
        mode_after,
        if mode_after == TasMode::Rec as u32 {
            "REC"
        } else {
            "not REC!"
        },
        client.state().recorded_count
    );
    if !wait_engine_frozen(&client, 120) {
        return false;
    }
    let rec_at_dialog = client.state().recorded_count;
    let pass_b_rec =
        client.state().mode == TasMode::Rec as u32 && rec_at_dialog > CONT_SPLICE_FRAME;
    println!(
        "  dialog reached IN REC: recorded_count={} (> splice {}) -> {}",
        rec_at_dialog,
        CONT_SPLICE_FRAME,
        if pass_b_rec { "OK" } else { "WRONG MODE/COUNT" }
    );
    let (_rate_b, pass_b_burst) = idle_dismiss_profile(&client, "B/REC");

    println!("--- PHASE C: quit to the main menu, measure what the user sees ---");
    if !harness::send_escape() {
        eprintln!("ERROR: opening the pause menu failed; Phase C would measure the wrong screen");
        return false;
    }
    if let Err(e) = crate::menu::activate_and_wait(
        &mut client,
        "Return To Menu",
        "ID_ARCADE_MENU",
        Duration::from_secs(10),
    ) {
        eprintln!("ERROR: pause-menu navigation failed: {}", e);
        return false;
    }
    println!("  pause menu -> ID_ARCADE_MENU");
    match crate::menu::activate_and_wait(
        &mut client,
        "ID_BACK",
        "ID_MAIN_MENU",
        Duration::from_secs(10),
    ) {
        Ok(()) => println!("  arcade menu -> ID_MAIN_MENU"),
        Err(e) => {
            eprintln!("ERROR: arcade back navigation failed: {}", e);
            return false;
        }
    }

    println!("  menu video (screen sampler):");
    let pass_c_video = video_rate::run(Some(6), None).is_some_and(|rate| {
        let pass = menu_video_passes(rate.change_hz, rate.sample_hz);
        println!(
            "  menu video {:.1} fps sampled at {:.0} Hz (native is {:.0} to {:.0} fps, sampled at {:.0} Hz or more) -> {}",
            rate.change_hz,
            rate.sample_hz,
            MIN_MENU_VIDEO_FPS,
            MAX_MENU_VIDEO_FPS,
            MIN_VIDEO_SAMPLE_HZ,
            if pass {
                "native OK"
            } else {
                "NOT NATIVE OR UNRESOLVED"
            }
        );
        pass
    });

    let suppress = client.state().cont_suppress_input;
    let pass_c_flag = suppress == 0;
    println!(
        "  cont_suppress_input at the menu: {} -> {}",
        suppress,
        if pass_c_flag {
            "clear OK"
        } else {
            "STALE (keyboard dead)"
        }
    );

    harness::stop(&mut client);

    println!();
    println!(
        "  A: PLAY-dialog no burst: {} | B: REC-dialog reached: {} + no burst: {} | C: video: {} flag: {}",
        pass_a, pass_b_rec, pass_b_burst, pass_c_video, pass_c_flag
    );
    let ok = pass_a && pass_b_rec && pass_b_burst && pass_c_video && pass_c_flag;
    if ok {
        println!(
            "\n*** DIALOG-E2E PASSED: save-dialog and menu behave at native speed end to end ***"
        );
    } else {
        println!("\n*** DIALOG-E2E FAILED ***");
    }
    ok
}

fn menu_video_passes(change_hz: f64, sample_hz: f64) -> bool {
    (MIN_MENU_VIDEO_FPS..=MAX_MENU_VIDEO_FPS).contains(&change_hz)
        && sample_hz >= MIN_VIDEO_SAMPLE_HZ
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_sped_up_stalled_or_unresolved_menu_video_cannot_pass_as_native() {
        assert!(menu_video_passes(18.0, 400.0));
        assert!(menu_video_passes(21.8, 165.0));
        assert!(menu_video_passes(20.0, 59.94));
        assert!(menu_video_passes(20.0, 50.0));
        assert!(!menu_video_passes(32.1, 400.0));
        assert!(!menu_video_passes(63.0, 400.0));
        assert!(!menu_video_passes(59.9, 59.94));
        assert!(!menu_video_passes(0.0, 400.0));
        assert!(!menu_video_passes(0.17, 400.0));
        assert!(!menu_video_passes(f64::NAN, 400.0));
        assert!(!menu_video_passes(20.0, 30.0));
    }

    #[test]
    fn a_frozen_game_or_failed_idle_cannot_pass_as_no_burst() {
        assert!(idle_profile_passes(0, 300, 110.0));
        assert!(!idle_profile_passes(0, 0, 0.0));
        assert!(!idle_profile_passes(30, 300, 110.0));
        assert!(!idle_profile_passes(0, 300, 150.0));
        assert!(!idle_profile_passes(0, 300, f64::NAN));
    }
}
