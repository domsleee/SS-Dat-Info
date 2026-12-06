use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use tas_shared::{TasCommand, TasMode, TasSharedMemoryClient};

use crate::menu;
use crate::win32;

pub fn pico_port() -> String {
    std::env::var("TAS_PICO_PORT").unwrap_or_else(|_| "COM7".into())
}

pub struct PicoKeys {
    port: std::fs::File,
    port_name: String,
}

impl PicoKeys {
    pub fn open_checked() -> Result<PicoKeys, String> {
        let port_name = pico_port();
        let com_path = format!("\\\\.\\{}", port_name);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&com_path)
            .map_err(|error| format!("Cannot open Pico {port_name}: {error}"))
            .map(|port| PicoKeys { port, port_name })
    }

    pub fn send(&mut self, mask: u8) -> bool {
        self.port
            .write_all(&[mask])
            .and_then(|_| self.port.flush())
            .is_ok()
    }

    pub fn port_name(&self) -> &str {
        &self.port_name
    }
}

impl Drop for PicoKeys {
    fn drop(&mut self) {
        let _ = self.port.write_all(&[0xFF]);
        let _ = self.port.flush();
    }
}

pub fn open_pico_after_release(within: Duration) -> Result<PicoKeys, String> {
    let deadline = Instant::now() + within;
    loop {
        match PicoKeys::open_checked() {
            Ok(keys) => return Ok(keys),
            Err(error) if Instant::now() >= deadline => return Err(error),
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
}

const F5_SETTLE_MS: u64 = 4000;
const STABILIZE_FRAMES: u32 = 500;
const RESTART_TIMEOUT_SECS: u64 = 15;
const PLAYBACK_TIMEOUT_SECS: u64 = 120;
const WATCH_TIMEOUT_SECS: f64 = 2.0 * (3.0 + tas_shared::align::ALIGN_VERIFY_FRAMES as f64 / 100.0);

pub fn focus_game() {
    if let Some(hwnd) = win32::find_game_window() {
        win32::bring_to_front(hwnd);
    }
    thread::sleep(Duration::from_millis(200));
}

pub fn send_escape() -> bool {
    focus_game();
    if let Ok(mut keys) = PicoKeys::open_checked() {
        if !keys.send(0x80) {
            eprintln!(
                "  WARNING: Pico on {} opened but the Escape press failed to write",
                keys.port_name()
            );
            return false;
        }
        thread::sleep(Duration::from_millis(80));
        println!("  Escape sent via Pico ({})", keys.port_name());
        return true;
    }
    eprintln!(
        "  ERROR: Pico not available on {} — cannot send physical Escape",
        pico_port()
    );
    false
}

pub fn dismiss_save_dialog() {
    if let Some(hwnd) = win32::find_game_window() {
        win32::post_key(hwnd, win32::VK_RETURN, Duration::from_millis(30));
    }
    thread::sleep(Duration::from_millis(150));
}

pub fn stop_competing_tas_ui_writer() -> u32 {
    let stopped = kill_images(&["tas_ui.exe"], None);
    if stopped > 0 {
        println!("  Stopped competing tas_ui writer(s): {stopped}");
    }
    stopped
}

pub fn ensure_exclusive_runtime_ownership(client: &mut TasSharedMemoryClient, failure_hint: &str) {
    let stopped_writers = stop_competing_tas_ui_writer();
    stop(client);
    thread::sleep(Duration::from_millis(100));
    if stopped_writers == 0 {
        return;
    }

    println!(
        "  Runtime warmup after tas_ui stop ({} writer(s) killed)",
        stopped_writers
    );
    println!(
        "  NOTE: If {} persists after this, rerun from a clean revive with tas_ui closed.",
        failure_hint
    );
    if !restart_and_stabilize_inprocess(client) {
        eprintln!("ERROR: Game not alive during pre-test warmup restart");
        std::process::exit(1);
    }
    stop(client);
    thread::sleep(Duration::from_millis(100));
}

pub fn send_f5_pico() -> bool {
    send_pico_key(0x40, "F5", 100)
}

pub fn dismiss_finish_prompt() -> bool {
    send_pico_key(0x02, "RIGHT (No)", 80) && send_pico_key(0xFC, "Enter", 80)
}

fn send_pico_key(command: u8, label: &str, hold_ms: u64) -> bool {
    focus_game();
    let mut keys = match PicoKeys::open_checked() {
        Ok(keys) => keys,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return false;
        }
    };
    if !keys.send(command) {
        eprintln!("ERROR: Pico {label} press failed");
        return false;
    }
    thread::sleep(Duration::from_millis(hold_ms));
    if !keys.send(0xFF) {
        eprintln!("ERROR: Pico {label} release failed");
        return false;
    }
    println!("  {label} sent via Pico ({})", keys.port_name());
    true
}

pub fn wait_frames(client: &TasSharedMemoryClient, count: u32) {
    let start_fc = client.frame_count_volatile();
    let timeout = Instant::now();
    while client.frame_count_volatile() < start_fc + count {
        thread::sleep(Duration::from_millis(10));
        if timeout.elapsed() > Duration::from_secs(15) {
            eprintln!("  WARNING: wait_frames timeout ({} frames)", count);
            break;
        }
    }
}

pub fn check_liveness(client: &TasSharedMemoryClient) -> bool {
    let fc1 = client.frame_count_volatile();
    thread::sleep(Duration::from_millis(500));
    let fc2 = client.frame_count_volatile();
    let delta = fc2.saturating_sub(fc1);
    println!("  Liveness: {} frames/500ms", delta);
    delta > 0
}

pub fn restart_and_stabilize(client: &TasSharedMemoryClient) -> bool {
    dismiss_save_dialog();

    println!("  Sending F5 (normalize)...");
    if !send_f5_pico() {
        return false;
    }
    thread::sleep(Duration::from_millis(F5_SETTLE_MS));
    wait_frames(client, 100);

    println!("  Sending F5 (restart)...");
    if !send_f5_pico() {
        return false;
    }
    thread::sleep(Duration::from_millis(F5_SETTLE_MS));
    wait_frames(client, STABILIZE_FRAMES);
    println!("  Stabilized at frame {}", client.frame_count_volatile());
    check_liveness(client)
}

pub fn restart_inprocess(client: &mut TasSharedMemoryClient) -> bool {
    client.reset_restart_state();
    client.send_command(TasCommand::Restart);
    let start = Instant::now();
    while client.restart_state() != 2 {
        if start.elapsed() > Duration::from_secs(RESTART_TIMEOUT_SECS) {
            eprintln!(
                "  ERROR: In-process restart timeout (restart_state={})",
                client.restart_state()
            );
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
    client.reset_restart_state();
    true
}

pub fn restart_and_stabilize_inprocess(client: &mut TasSharedMemoryClient) -> bool {
    dismiss_save_dialog();
    client.send_command(TasCommand::Stop);
    thread::sleep(Duration::from_millis(50));
    if !restart_inprocess(client) {
        return false;
    }
    println!(
        "  In-process restart stabilized at frame {}",
        client.frame_count_volatile()
    );
    true
}

pub fn arm_rec(client: &mut TasSharedMemoryClient) {
    client.send_command(TasCommand::ArmRec);
    thread::sleep(Duration::from_millis(50));
    let mode = client.mode_volatile();
    println!("  ARM_REC -> mode={} (expect 1=REC)", mode);
}

pub fn arm_play(client: &mut TasSharedMemoryClient) {
    client.send_command(TasCommand::ArmPlay);
    thread::sleep(Duration::from_millis(50));
    let mode = client.mode_volatile();
    println!("  ARM_PLAY -> mode={} (expect 2=PLAY)", mode);
}

pub fn stop(client: &mut TasSharedMemoryClient) {
    client.send_command(TasCommand::Stop);
    thread::sleep(Duration::from_millis(100));
}

pub fn wait_playback(client: &TasSharedMemoryClient, expected: u32) -> bool {
    let start = Instant::now();
    loop {
        thread::sleep(Duration::from_millis(50));
        if client.mode_volatile() != TasMode::Play as u32 {
            let pos = client.playback_pos_volatile();
            if pos >= expected {
                println!("  Playback complete: {}/{}", pos, expected);
                return true;
            }
            eprintln!(
                "  Playback exited PLAY early at {}/{} (treating as failure)",
                pos, expected
            );
            return false;
        }
        if start.elapsed() > Duration::from_secs(PLAYBACK_TIMEOUT_SECS) {
            let pos = client.playback_pos_volatile();
            eprintln!("  Playback timeout at {}/{}", pos, expected);
            return false;
        }
    }
}

pub fn restart_play_aligned_unwatched(
    client: &mut TasSharedMemoryClient,
) -> Result<(u32, u32), String> {
    let rec_gate = {
        let s = client.state();
        tas_shared::align::detect_first_moving(&s.rec_coords[..], s.recorded_count)
            .ok_or("the loaded recording never leaves the spawn")?
    };
    if !restart_and_stabilize_inprocess(client) {
        return Err("in-process restart failed".into());
    }
    client.state_mut().gate_align_rec = rec_gate;
    let generation = client.state().arm_generation;
    arm_play(client);
    let deadline = Instant::now() + Duration::from_secs(10);
    while client.state().arm_generation == generation {
        if Instant::now() > deadline {
            return Err("the DLL never processed ARM_PLAY".into());
        }
        thread::sleep(Duration::from_millis(5));
    }
    loop {
        let play_gate = client.state().gate_index;
        if play_gate != 0 {
            return Ok((rec_gate, play_gate));
        }
        if Instant::now() > deadline {
            return Err("aligned PLAY never observed a live gate".into());
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn drive_cycle(
    client: &mut TasSharedMemoryClient,
    cfg: tas_shared::transport::ArmConfig,
    label: &str,
) -> Option<u32> {
    use tas_shared::transport::{StepOutcome, TransportController};

    let mut controller = TransportController::new(cfg);
    stop_competing_tas_ui_writer();
    dismiss_save_dialog();

    let replay_secs = WATCH_TIMEOUT_SECS / (cfg.speed as f64).clamp(0.05, 1.0);
    let per_attempt = Duration::from_secs_f64(RESTART_TIMEOUT_SECS as f64 + replay_secs);
    let mut attempt_deadline = Instant::now() + per_attempt;
    loop {
        match controller.step(client) {
            StepOutcome::InProgress => {
                if Instant::now() > attempt_deadline {
                    let st = client.state();
                    eprintln!(
                        "  ERROR: {} attempt stalled in {} | mode={} restart_state={} playback_pos={} arm_generation={} recorded={}",
                        label,
                        controller.phase_name(),
                        st.mode,
                        st.restart_state,
                        st.playback_pos,
                        st.arm_generation,
                        st.recorded_count
                    );
                    client.send_command(TasCommand::Stop);
                    return None;
                }
                thread::sleep(Duration::from_millis(5));
            }
            StepOutcome::Reroll { attempt, observed } => {
                println!(
                    "  Retry {}/{}: {} watcher reroll (first mismatch at gate+{:?})",
                    attempt, cfg.max_retries, label, observed
                );
                dismiss_save_dialog();
                attempt_deadline = Instant::now() + per_attempt;
            }
            StepOutcome::Done { retries_used, .. } => return Some(retries_used),
            StepOutcome::Aborted { reason } => {
                eprintln!("  ERROR: {} aborted: {}", label, reason);
                stop(client);
                return None;
            }
        }
    }
}

pub fn restart_play_aligned_inprocess(client: &mut TasSharedMemoryClient) -> Option<(u32, u32)> {
    use tas_shared::transport::{Arm, ArmConfig};

    let rec_gate = {
        let s = client.state();
        tas_shared::align::detect_first_moving(&s.rec_coords[..], s.recorded_count)?
    };
    let cfg = ArmConfig {
        arm: Arm::Play,
        speed: client.state().playback_speed.max(1.0),
        continue_from_frame: 0,
        gate_align_rec: rec_gate,
        max_retries: tas_shared::align::ALIGN_MAX_RETRIES,
        input_model: client.state().input_model,
        trajectory_ticks: u32::MAX,
    };
    let retries_used = drive_cycle(client, cfg, "PLAY")?;
    let gate = client.state().gate_index;
    println!(
        "  Aligned PLAY watcher accepted after {} retr{}: recording gate {}, live gate {} (offset {:+})",
        retries_used,
        if retries_used == 1 { "y" } else { "ies" },
        rec_gate,
        gate,
        gate as i64 - rec_gate as i64
    );
    Some((rec_gate, gate))
}

pub(crate) fn required_env(name: &str) -> Result<String, String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| format!("{name} is not set (needed to launch the game)"))
}

fn launch_game(supreme_folder: &str) -> bool {
    let exe = format!(r"{}\Supreme.exe", supreme_folder);
    println!("Launching {}...", exe);
    if !win32::shell_open(&exe, supreme_folder) {
        eprintln!("  Failed to start Supreme.exe");
        return false;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        if win32::find_game_window().is_some() {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    eprintln!("  The game window never appeared");
    false
}

fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
}

fn kill_images(images: &[&str], exclude_pid: Option<u32>) -> u32 {
    let mut command = Command::new("taskkill");
    let suite_pid = std::env::var("TAS_SUITE_PID")
        .ok()
        .and_then(|s| s.parse().ok());
    command.args(kill_arguments(images, exclude_pid, suite_pid));
    hide_console(&mut command);
    match command.output() {
        Ok(out) => String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|line| line.contains("PID"))
            .count() as u32,
        Err(_) => 0,
    }
}

fn kill_arguments(images: &[&str], me: Option<u32>, suite: Option<u32>) -> Vec<String> {
    let mut args = vec!["/F".to_string()];
    for image in images {
        args.extend(["/IM".into(), image.to_string()]);
    }
    args.extend(["/FI".into(), "IMAGENAME ne supreme-service.exe".into()]);
    for pid in me.into_iter().chain(suite) {
        args.extend(["/FI".into(), format!("PID ne {pid}")]);
    }
    args
}

pub fn kill_game() {
    let images = [
        "Supreme.exe",
        "Supreme_v1.035.exe",
        "display-config.exe",
        "Display_Config.exe",
        "tas_ui.exe",
        "tas_test.exe",
    ];
    kill_images(&images, Some(std::process::id()));
    let start = Instant::now();
    while (win32::find_game_window().is_some() || TasSharedMemoryClient::open().is_ok())
        && start.elapsed() < Duration::from_secs(3)
    {
        thread::sleep(Duration::from_millis(20));
    }
}

fn inject_dll(label: &str, dll_path: &str, supreme_folder: &str) -> bool {
    let injector = format!(r"{}\Display_Config_Resources\Injector.exe", supreme_folder);

    println!("Injecting {}...", label);
    println!("  DLL: {}", dll_path);

    match Command::new(&injector).arg(dll_path).status() {
        Ok(s) if s.success() => {
            println!("  {} injected", label);
            true
        }
        Ok(s) => {
            eprintln!("  Injector.exe exited with {} for {}", s, label);
            false
        }
        Err(e) => {
            eprintln!("  Failed to run Injector.exe: {}", e);
            false
        }
    }
}

fn no_revive() -> bool {
    std::env::var("NO_REVIVE").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn normalize_playback_speed(client: &mut TasSharedMemoryClient) {
    let prev = client.state().playback_speed;
    if prev != 1.0 {
        println!(
            "  Normalised leftover playback_speed {}x -> 1.0x (leaked from a previous run)",
            prev
        );
        client.state_mut().playback_speed = 1.0;
    }
}

const DEFAULT_EXPECTED_LEVEL: &str = "FE";

const LEVEL_SCAN_TIMEOUT_SECS: u64 = 12;

pub fn verify_expected_level(client: &TasSharedMemoryClient) {
    let expected =
        std::env::var("TAS_TEST_LEVEL").unwrap_or_else(|_| DEFAULT_EXPECTED_LEVEL.to_string());
    if expected.eq_ignore_ascii_case("any") {
        println!("  Track check: SKIPPED (TAS_TEST_LEVEL=any)");
        return;
    }

    let start = Instant::now();
    let mut live = None;
    while start.elapsed() < Duration::from_secs(LEVEL_SCAN_TIMEOUT_SECS) {
        if let Some(code) =
            tas_shared::resolved_level_id(client.state()).and_then(tas_shared::level::code_from_id)
        {
            live = Some(code);
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }

    match live {
        Some(code) if code.eq_ignore_ascii_case(&expected) => {
            println!("  Track check: on {} as expected", code);
        }
        Some(code) => {
            eprintln!(
                "ERROR: wrong track — the game is on {} but this run expects {}.\n  \
                 Recording or replaying here produces meaningless results: the spawn is on a\n  \
                 different map, so a replay's start matcher can never match and a fresh REC\n  \
                 captures another course entirely.\n  \
                 Navigate to {} (or set TAS_TEST_LEVEL={} / TAS_TEST_LEVEL=any).",
                code, expected, expected, code
            );
            std::process::exit(1);
        }
        None => {
            eprintln!(
                "ERROR: could not identify the track after {}s — level_id stayed 0x{:08X}.\n  \
                 The game is at a menu, mid-teardown, or in a mode the scan does not cover.\n  \
                 This run expects {}. Navigate into {} (or set TAS_TEST_LEVEL=any to bypass).",
                LEVEL_SCAN_TIMEOUT_SECS,
                client.state().level_id,
                expected,
                expected
            );
            std::process::exit(1);
        }
    }
}

fn navigation_level() -> String {
    std::env::var("TAS_TEST_LEVEL")
        .ok()
        .filter(|code| !code.trim().is_empty() && !code.eq_ignore_ascii_case("any"))
        .unwrap_or_else(|| DEFAULT_EXPECTED_LEVEL.to_string())
}

fn track_labels(code: &str) -> Option<(&'static str, &'static str)> {
    let mut chars = code.trim().chars().map(|c| c.to_ascii_uppercase());
    let area = match chars.next()? {
        'F' => "Forest",
        'A' => "Alpine",
        'V' => "Village",
        _ => return None,
    };
    let difficulty = match chars.next()? {
        'E' => "Easy",
        'M' => "Medium",
        'H' => "Hard",
        _ => return None,
    };
    chars.next().is_none().then_some((area, difficulty))
}

fn navigate_to_race(client: &mut TasSharedMemoryClient, code: &str) -> Result<(), String> {
    let (area, difficulty) = track_labels(code)
        .ok_or_else(|| format!("{code} is not a Time Attack track the menu can select"))?;
    let step = Duration::from_secs(10);
    menu::wait_for_screen(client, "ID_MAIN_MENU", Duration::from_secs(30))?;
    menu::activate_and_wait(client, "Arcade", "ID_ARCADE_MENU", step)?;
    menu::activate_and_wait(client, "Time Attack", "ID_ARCADE_CHOOSE_TRACK", step)?;
    menu::activate_and_wait(client, area, "ID_ARCADE_CHOOSE_TRACK", step)?;
    menu::activate_and_wait(client, difficulty, "ID_ARCADE_CHOOSE_TRACK", step)?;
    println!("  Menu: {area} {difficulty} selected; proceeding to the race");
    for _ in 0..6 {
        let from = menu::screen_in_doc(&menu::activate(client, "ID_OK", step)?);
        let start = Instant::now();
        loop {
            if client.game_in_game_volatile() != 0 {
                return Ok(());
            }
            let now = menu::current_screen(client);
            if now.is_some() && now != from {
                break;
            }
            if start.elapsed() > Duration::from_secs(30) {
                return Err("a proceed neither changed the page nor started the race".into());
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
    Err("still in the menu after six proceeds".into())
}

fn wait_for_cycle(client: &TasSharedMemoryClient, timeout: Duration) -> bool {
    let start = Instant::now();
    let base = client.frame_count_volatile();
    while start.elapsed() < timeout {
        thread::sleep(Duration::from_millis(20));
        if client.frame_count_volatile() != base {
            return true;
        }
    }
    false
}

pub fn ensure_game_running() -> TasSharedMemoryClient {
    if PicoKeys::open_checked().is_ok_and(|mut keys| keys.send(0xFF)) {
        println!("  Pico: released all keys ({})", pico_port());
    }

    if let Ok(c) = TasSharedMemoryClient::open() {
        if check_liveness(&c) {
            print_hooks("Game already live", &c);
            verify_expected_level(&c);
            let mut c = c;
            normalize_playback_speed(&mut c);
            return c;
        }
    }

    if no_revive() {
        eprintln!("ERROR: Game not running and NO_REVIVE=1 is set");
        std::process::exit(1);
    }

    println!("Game not live — launching fresh...");
    let supreme_folder = match required_env("SUPREME_FOLDER") {
        Ok(folder) => folder,
        Err(error) => {
            eprintln!("ERROR: {error}");
            std::process::exit(1);
        }
    };
    kill_game();
    if !launch_game(&supreme_folder) {
        std::process::exit(1);
    }

    let tas_helper = format!(
        r"{}\Display_Config_Resources\TAS\TAS_Helper.dll",
        supreme_folder
    );
    if !inject_dll("TAS_Helper.dll", &tas_helper, &supreme_folder) {
        eprintln!("ERROR: TAS_Helper.dll injection failed");
        std::process::exit(1);
    }
    focus_game();

    let mut client = match TasSharedMemoryClient::open() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ERROR: No shared memory after injection: {}", e);
            std::process::exit(1);
        }
    };
    let level = navigation_level();
    println!("Navigating to {} through the menu channel...", level);
    if let Err(error) = navigate_to_race(&mut client, &level) {
        eprintln!("ERROR: menu navigation to {} failed: {}", level, error);
        std::process::exit(1);
    }
    if !wait_for_cycle(&client, Duration::from_secs(30)) {
        eprintln!("ERROR: the race never started ticking after the menu proceeded");
        std::process::exit(1);
    }
    print_hooks("Connected after launch", &client);
    verify_expected_level(&client);
    normalize_playback_speed(&mut client);
    client
}

pub fn connect() -> TasSharedMemoryClient {
    match TasSharedMemoryClient::open() {
        Ok(c) => {
            print_hooks("Connected", &c);
            c
        }
        Err(e) => {
            eprintln!("Failed to connect to shared memory: {}", e);
            std::process::exit(1);
        }
    }
}

fn print_hooks(label: &str, client: &TasSharedMemoryClient) {
    let s = client.state();
    println!(
        "{label} (version {}). Hooks: cycle={} key_handler={} observer={} tick={}",
        s.version,
        s.cycle_cave_hooked,
        s.key_handler_cave_hooked,
        s.observer_cave_hooked,
        s.tick_cave_hooked
    );
}

pub fn print_status(client: &TasSharedMemoryClient) {
    let s = client.state();
    println!(
        "State: mode={} recorded={} playback_pos={} game_in_game={}",
        s.mode_str(),
        s.recorded_count,
        s.playback_pos,
        s.game_in_game
    );
    println!(
        "Level: epoch={} scan_epoch={} resolved={}",
        s.level_epoch,
        s.level_scan_epoch,
        tas_shared::level_is_resolved(s)
    );
    match tas_shared::level_context(s) {
        Some((id, path)) => println!("Path: gen={} id={:#x} {:?}", s.level_path_gen, id, path),
        None => println!("Path: gen={} UNRESOLVED", s.level_path_gen),
    }
    println!(
        "Ptrs: replay={:#010x} player={:#010x} level_id={:#x} race_clock={:?} pos=({:.2},{:.2},{:.2})",
        s.replay_ptr, s.player_ptr, s.level_id, tas_shared::race_clock::race_clock(s),
        s.player_x, s.player_y, s.player_z
    );
    let last_input = s
        .recorded_count
        .checked_sub(1)
        .and_then(|i| s.input_log.get(i as usize))
        .copied();
    println!(
        "Cont: from={} suppress_input={} splice_approved={} gate_align_rec={} gate_index={} \
         arm_gen={} restart_state={} speed={} resume_speed={} last_input={} \
         bb3b10_calls={} bb3b10_blocked={} handler_blocked={}",
        s.continue_from_frame,
        s.cont_suppress_input,
        s.cont_splice_approved,
        s.gate_align_rec,
        s.gate_index,
        s.arm_generation,
        s.restart_state,
        s.playback_speed,
        s.cont_resume_speed,
        last_input.map_or("-".to_string(), |b| format!("{b:#04x}")),
        s.bb3b10_call_count,
        s.bb3b10_block_count,
        s.handler_block_count
    );
}

pub fn print_results(client: &TasSharedMemoryClient) {
    let s = client.state();
    let drift = crate::drift::compute_drift(s, s.recorded_count.min(s.playback_pos));
    println!("=== RESULTS ===");
    println!("Recorded: {} ticks", s.recorded_count);
    println!("Played: {} ticks", s.playback_pos);
    println!(
        "Max drift X: {:.9} (frame {})",
        drift.max_drift_x, drift.max_drift_frame_x
    );
    println!(
        "Max drift Y: {:.9} (frame {})",
        drift.max_drift_y, drift.max_drift_frame_y
    );
    println!(
        "Max drift Z: {:.9} (frame {})",
        drift.max_drift_z, drift.max_drift_frame_z
    );
    println!("BB3B10 calls: {}", s.bb3b10_call_count);
    println!(
        "Handler blocks (key-handler cave): {}",
        s.handler_block_count
    );
    println!("BB3B10 blocks (observer cave): {}", s.bb3b10_block_count);
}

pub fn wait_continue_splice(client: &TasSharedMemoryClient, splice_frame: u32) -> bool {
    let start = Instant::now();
    loop {
        thread::sleep(Duration::from_millis(2));
        let s = client.state();
        if s.mode == TasMode::Rec as u32 {
            let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
            let baseline_ms = splice_frame as f64 * 10.0;
            let effective_speed = if elapsed_ms > 0.0 {
                baseline_ms / elapsed_ms
            } else {
                f64::INFINITY
            };
            println!(
                "  CONT splice complete: mode=REC at pos={}, segment_count={}",
                s.recorded_count, s.segment_count
            );
            println!(
                "  CONT catch-up wall-clock: {:.1} ms (effective {:.2}x vs 1x baseline {:.1} ms)",
                elapsed_ms, effective_speed, baseline_ms
            );
            return true;
        }
        if s.mode == TasMode::Off as u32 {
            eprintln!("  ERROR: Mode went to OFF during CONT replay");
            return false;
        }
        if start.elapsed() > Duration::from_secs(PLAYBACK_TIMEOUT_SECS) {
            eprintln!(
                "  CONT replay timeout: playback_pos={}/{}",
                s.playback_pos, splice_frame
            );
            return false;
        }
    }
}

pub fn restart_continue_and_splice_inprocess(
    client: &mut TasSharedMemoryClient,
    splice_frame: u32,
    max_retries: u32,
) -> Option<u32> {
    use tas_shared::transport::{Arm, ArmConfig};

    let gate_align_rec = {
        let s = client.state();
        tas_shared::align::detect_first_moving(&s.rec_coords[..], s.recorded_count).unwrap_or(0)
    };
    println!("  CONT aligned on recording gate {}", gate_align_rec);
    let cfg = ArmConfig {
        arm: Arm::Continue,
        speed: client.state().playback_speed,
        continue_from_frame: splice_frame,
        gate_align_rec,
        max_retries,
        input_model: client.state().input_model,
        trajectory_ticks: u32::MAX,
    };
    let retries_used = drive_cycle(client, cfg, "CONT")?;
    println!(
        "  CONT prefix accepted after {} reroll(s), waiting for splice...",
        retries_used
    );
    wait_continue_splice(client, splice_frame).then_some(retries_used)
}

pub fn drive_pico_steps(steps: &[crate::patterns::PatternStep]) -> Result<(), String> {
    if !win32::find_game_window().is_some_and(win32::is_foreground) {
        focus_game();
    }
    let port_name = pico_port();
    let mut port = PicoKeys::open_checked()?;
    let total = crate::patterns::total_ticks(steps);
    let ms_per_tick = 10u64;
    let start = Instant::now();
    let mut prev_mask = 0xFFu8;
    let mut last_send: Option<Instant> = None;
    let mut current_step = 0usize;

    for tick in 0..total {
        while current_step < steps.len() && tick >= steps[current_step].stop_tick {
            current_step += 1;
        }
        let mask = if current_step < steps.len() {
            steps[current_step].mask
        } else {
            0
        };

        let keepalive_due =
            mask != 0 && last_send.is_some_and(|sent| sent.elapsed() >= Duration::from_millis(200));
        if mask != prev_mask || keepalive_due {
            let send_byte = if mask == 0 { 0xFF } else { mask };
            let sent = port.send(send_byte);
            require_pico_write(sent, &port_name)?;
            prev_mask = mask;
            last_send = Some(Instant::now());
        }

        let target = Duration::from_millis((tick as u64 + 1) * ms_per_tick);
        if let Some(remaining) = target.checked_sub(start.elapsed()) {
            thread::sleep(remaining);
        }
    }

    let released = port.send(0xFF);
    require_pico_write(released, &port_name)?;
    Ok(())
}

pub fn drive_or_stop(
    client: &mut TasSharedMemoryClient,
    steps: &[crate::patterns::PatternStep],
) -> bool {
    let result = drive_pico_steps(steps);
    if let Err(error) = &result {
        eprintln!("ERROR: {error}");
        stop(client);
    }
    result.is_ok()
}

fn require_pico_write(sent: bool, port: &str) -> Result<(), String> {
    if sent {
        Ok(())
    } else {
        Err(format!("Pico {port} write failed; cannot verify steering"))
    }
}

pub fn assert_proven_config(client: &TasSharedMemoryClient) {
    let s = client.state();
    if s.playback_speed != 1.0 && s.playback_speed != 0.0 {
        eprintln!(
            "ERROR: playback_speed must be 1.0 or 0.0 (got {})",
            s.playback_speed
        );
        std::process::exit(1);
    }
    println!(
        "Config OK: speed={} (tick cave={})",
        s.playback_speed,
        if s.tick_cave_hooked == 1 {
            "hooked"
        } else {
            "missing"
        }
    );
}

pub fn require_speed_preconditions(client: &TasSharedMemoryClient) -> bool {
    if client.state().tick_cave_hooked != 1 {
        eprintln!("FAIL: the tick cave is not hooked — speed scaling cannot be measured");
        return false;
    }
    true
}

pub fn repo_path(relative: impl AsRef<Path>) -> Result<PathBuf, String> {
    let relative = relative.as_ref();
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        candidates.push(dir.join("../../..").join(relative));
    }
    candidates.push(relative.to_path_buf());
    candidates
        .iter()
        .find(|p| p.is_file())
        .cloned()
        .ok_or_else(|| {
            format!(
                "Couldn't locate {} (tried {candidates:?})",
                relative.display()
            )
        })
}

pub fn fixture_path(name: &str) -> Result<PathBuf, String> {
    repo_path(Path::new("TAS/recordings").join(name)).or_else(|error| {
        let from_tas = Path::new("recordings").join(name);
        from_tas.is_file().then_some(from_tas).ok_or(error)
    })
}

pub fn load_fixture(
    client: &mut TasSharedMemoryClient,
    name: &str,
) -> Result<crate::replay::LoadedRecording, String> {
    let loaded = crate::replay::load_tasrec(&fixture_path(name)?)
        .map_err(|e| format!("loading {name}: {e}"))?;
    crate::replay::write_to_shared(client, &loaded);
    Ok(loaded)
}

pub fn wait_idle(client: &TasSharedMemoryClient, within: Duration) -> bool {
    let deadline = Instant::now() + within;
    while !client.command_idle() {
        if Instant::now() > deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(5));
    }
    true
}

pub fn cleanup(client: &mut TasSharedMemoryClient) {
    stop(client);
    if !wait_idle(client, Duration::from_secs(3)) {
        eprintln!("  WARNING: the cleanup STOP was not consumed");
    }
    client.state_mut().playback_speed = 1.0;
}

pub fn run_case(
    name: &str,
    check: impl FnOnce(&mut TasSharedMemoryClient) -> Result<String, String>,
) -> bool {
    let mut client = ensure_game_running();
    stop_competing_tas_ui_writer();
    let result = check(&mut client);
    cleanup(&mut client);
    let detail = |text: &str| {
        if text.is_empty() {
            String::new()
        } else {
            format!(": {text}")
        }
    };
    match result {
        Ok(text) => {
            println!("\n*** {name} PASSED{} ***", detail(&text));
            true
        }
        Err(e) => {
            eprintln!("\n*** {name} FAILED{} ***", detail(&e));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn track_codes_map_to_the_menu_labels_navigation_activates() {
        assert_eq!(super::track_labels("FE"), Some(("Forest", "Easy")));
        assert_eq!(super::track_labels("am"), Some(("Alpine", "Medium")));
        assert_eq!(super::track_labels(" VH "), Some(("Village", "Hard")));
        for code in ["PE", "F", "FEX", "", "XE"] {
            assert_eq!(super::track_labels(code), None, "{code:?}");
        }
    }

    #[test]
    fn game_reset_excludes_both_child_and_suite_parent() {
        let args = super::kill_arguments(&["Supreme.exe", "tas_test.exe"], Some(123), Some(456));
        assert!(args.windows(2).any(|pair| pair == ["/IM", "Supreme.exe"]));
        assert!(args.windows(2).any(|pair| pair == ["/IM", "tas_test.exe"]));
        for filter in [
            "PID ne 123",
            "PID ne 456",
            "IMAGENAME ne supreme-service.exe",
        ] {
            assert!(args.windows(2).any(|pair| pair == ["/FI", filter]));
        }
        assert!(!args.iter().any(|a| a == "/T"));
    }
    #[test]
    fn failed_steering_or_release_write_is_an_error() {
        assert!(super::require_pico_write(true, "test-port").is_ok());
        assert!(super::require_pico_write(false, "test-port")
            .unwrap_err()
            .contains("write failed"));
    }

    #[test]
    fn required_env_rejects_missing_and_blank() {
        unsafe { std::env::remove_var("TAS_TEST_REQUIRED_ENV_PROBE") };
        let err = super::required_env("TAS_TEST_REQUIRED_ENV_PROBE").unwrap_err();
        assert!(err.contains("TAS_TEST_REQUIRED_ENV_PROBE"));
        unsafe { std::env::set_var("TAS_TEST_REQUIRED_ENV_PROBE", "  ") };
        assert!(super::required_env("TAS_TEST_REQUIRED_ENV_PROBE").is_err());
        unsafe { std::env::set_var("TAS_TEST_REQUIRED_ENV_PROBE", "x") };
        assert_eq!(
            super::required_env("TAS_TEST_REQUIRED_ENV_PROBE").unwrap(),
            "x"
        );
    }
}
