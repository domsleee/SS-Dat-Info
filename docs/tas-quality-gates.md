# TAS quality gates

The TAS workspace has two test surfaces: hosted CI, which runs the Rust, C++
and Python suites without a game, and the live suite, which drives
`Supreme.exe` with the DLL injected on the developer's machine. This page is
the complete contract for both: every `tas_test` mode, the environment
variables, the artifacts and the recovery steps. Build and deploy commands are
in the [TAS README](../TAS/README.md).

## CI lane

The `tas:test` job in `.github/workflows/ci.yaml` runs on every pull request
and on pushes to `main`:

```
just check_all
MSBuild TAS/TAS_Helper/TAS_Helper.vcxproj /p:Configuration=Release /p:Platform=Win32
```

`just test_all` runs all offline TAS tests: Rust workspace tests, Python tools,
and standalone x86 C++ policy tests. `just check_all` adds fmt and Clippy.
CI invokes that same recipe. Prerequisites are Rust, Python, Just and Visual
Studio's x86 C++ toolchain. Individual `just test`, `just test_tools` and
`just test_dll` recipes remain available; unit tests do not first build the UI binary.
Windows Rust unit tests use private unnamed mappings, never the running game's
shared memory. The 14 C++ policy suites compile the pure policy headers (controller owner,
crash record, gate alignment, held keys, injection stamp, input gate, level
path, mapping owner, menu model, menu stale page, replay capture, rider
identity, setup config, shared layout) into standalone executables; the script
runs them hidden because a console window taking focus pauses a running game.

### Captured UI regression

`TAS/tas_ui/src/tests/data/cont-splice-4500/` backs the ordinary Rust test
`captured_ui_break_at_4500_exercises_production_banner`
(`cargo test --release -p tas_ui cont_splice`):

- `recording.tasrec` is the saved FE recording, history entry 2431 (5,032 ticks).
- `play-tail.bin` is 3,555 captured playback XYZ samples (42,660 bytes) whose coverage
  starts at recording tick 945. Intermediate differences reproduce the false
  banner while the actual splice endpoint matches.
- `capture.json` records the binary layouts, alignment and capture provenance.

The test drives that capture through the production drift scanner and banner,
including the PLAY-to-REC transition and a divergent-endpoint negative control.
`cont-ui-left-spam` covers the same bug against the real game.

## Live lane

Live tests control the game and replace its active recording. Save your run
first, use one injected game and one test controller at a time, and do not
play manually during a test. Prerequisites:

- Windows, Rust, and Supreme Snowboarding with the current TAS DLL deployed
  (`just deploy_run`).
- A Pico HID board running the firmware in `TAS/pico/` for the modes marked
  Pico below. The firmware releases every key 500 ms after the last byte, so
  the harness resends held keys every 200 ms to keep long holds going.
- `SUPREME_FOLDER` in the environment so the harness can launch the game, or a
  game already running with `NO_REVIVE=1`.
- The game on Forest Easy, unless `TAS_TEST_LEVEL` says otherwise.

Every mode requires exit code `0` in addition to its pass signature. Run a mode
from `TAS/` with `cargo run --release --bin tas_test -- <mode>`, or from the
repository root through the `just test_*` recipes named below. Modes marked
Pico drive steering or a keypress through the board. Scripted steering fails
on missing hardware or failed writes; it never substitutes a neutral recording.
Scripted patterns resend held keys every 200 ms, inside the firmware's 500 ms
safety release, so a hold lasts as long as the pattern says.

### Suites

| Mode | Pico | Pass signature | What it checks |
|---|---|---|---|
| `live-full` | yes | `Live suite report: .../summary.json`, every stage `passed` | Full ordered regression plan: short live suite plus replay/cycles, timing, CONT races, pause/resume, save/reload and dialog/menu navigation. `just test_live_full`. |
| `live-soak` | yes | `Live suite report: .../summary.json`, every stage `passed` | Same functional contracts with extended repetition counts. `just test_live_soak`. |
| `live [--recording PATH] [--splice N] [--iterations N]` | yes | `Live suite report: .../summary.json`, every stage `passed` | Runs `cont-ui-left-spam`, then `acceptance`, then `regression` as child processes; a failing stage stops the rest. `just test_live [splice] [iterations]`. |
| `ui-f12-from-zero` | no | `*** UI F12 FROM ZERO PASSED: ...` | Launches an isolated `tas_ui` with From at 0 and presses the real F12: the UI must record a fresh take (DLL in REC, a new take growing). |
| `cont-ui-left-spam [--recording PATH] [--splice N] [--iterations N]` | yes | `CONT UI LEFT-SPAM PASSED` | Launches an isolated `tas_ui.exe`, loads the captured 4500 recording, sends F12 and physical LEFT taps, checks the resume and zero splice mismatch on each of N splices, stops with F11. Each tap is sampled 40 ms after its write; a miss is watched (no resend) for up to 250 ms and reported as a WARNING with the trial's timeline (writes, samples, game focus, TAS state), or fails with that timeline if it never arrives. `just test_cont_ui_left_spam`. |
| `acceptance [N]` | yes | `*** ACCEPTANCE TEST PASSED ***` per run, `=== Acceptance: N/N runs passed ===` | Three phases: unsteered baseline REC, Pico-steered REC that must differ from it, PLAY that must match the steered REC. `just test_acceptance`. |
| `regression` | yes | `=== Regression Summary: 7/7 passed ===` | Seven distinct input contracts: captured edges must match the intended schedule, then REC/PLAY must have zero drift; writes the certificate. `just test_regression`. |

### Drift and replay

| Mode | Pico | Pass signature | What it checks |
|---|---|---|---|
| `segment` | yes | `*** MULTI-SEGMENT ZERO-DRIFT TEST PASSED ***` | Product-aligned CONT at frame 500 while LEFT is held, then RIGHT steering. Requires the DLL's two splice boundaries in shared memory, released tail and complete gate-relative zero drift; covers approval arriving at the parked splice. |
| `replay <file.tasrec> [--iterations N] [--verbose]` | no | `Result: ZERO DRIFT in all N iterations` | Loads a `.tasrec` and replays it N times through aligned PLAY; gate-relative drift, incomplete playback or a rejected alignment fails. `just test_replay FILE`. |
| `reliability [--iterations N] [--speed X]` | yes | `*** RELIABILITY TEST PASSED ***` | N consecutive steered REC+PLAY cycles at one speed (default 10 at 12x). Shares its procedure with drift-speed but uses a 50-tick neutral tail (drift-speed: 100) and mandatory movement gates (drift-speed: optional). |
| `drift-speed` | yes | `*** DRIFT-AT-SPEED TEST PASSED ***` | REC 2x/PLAY 2x and REC 1x/PLAY 2x both replay with zero drift. |
| `save-reload` | yes | `*** SAVE/RELOAD/REPLAY PASSED: complete gate-relative comparison across game restart ***` | Verify steered REC, save to disk, kill/relaunch, reclaim Pico and command ownership, require exact input/coordinate round-trip and complete product-aligned zero-drift replay. |
| `pause-resume` | yes | `*** PAUSE/RESUME REPLAY PASSED: ...` | Escape pause and resume during PLAY; the first 1000 frames stay bit-identical. |
| `stop-play-flake [--iterations N]` | no | `*** STOP+PLAY FLAKE TEST PASSED: N/N iterations matched the recording ***` | PLAY, STOP at varying frames, PLAY again; the second playback must match the recording bit for bit for 1000 frames from its gate. Default ten stop points, functional suite two. |
| `rec-start --file PATH` | no | `*** REC-START OK: recording begins at the spawn ...` | A saved `.tasrec` starts at the stationary spawn with the countdown, not mid-fall. `rec-repro` applies the same check to both of its live captures. |
| `rec-repro` | yes | `*** REC-REPRO OK: N transitions match in order+mask ...` | The same driven input recorded twice yields the same transitions within tolerance. |
| `steer-impact` | no | `*** STEER-IMPACT OK: ...` | Injected steering moves the player, and only with a live Kernel::Time stamp on the injection. |
| `restart-stress` | no | `*** RESTART-STRESS PASSED ***` | 40 in-process F5 restarts (suite) at varied spacing all complete; reports how long each took. |
| `refresh-tasrec <source.tasrec> <out.tasrec>` | no | `Saved refreshed baseline to PATH` | Replays a recording in the live game and writes it back with the freshly captured coordinates. |

### Speed and timing

| Mode | Pico | Pass signature | What it checks |
|---|---|---|---|
| `speed` | no | `*** SPEED TEST PASSED ***` | 0.25x and 2x tick counts scale against 1x; speed is back at 1x afterwards. |
| `speed-reset` | no | `*** SPEED RESET TEST PASSED ***` | After 2x REC and STOP the OFF-mode tick rate and F5 are back to normal. |
| `catchup-speed` | no | `*** CATCH-UP SPEED OK ***` | Median aligned time-to-splice at 64x and 256x versus 1x stays above the required ratios with bit-exact endpoint coordinates across all trials. |
| `play-pace` | no | `*** PLAY-PACE OK: 1× PLAY ran at N% of native wall time ...` | 1x PLAY of a fixed frame window takes native wall time. |
| `race-clock` | no | `*** RACE-CLOCK PASSED ***` | The game's race clock starts, never runs backward and finishes on a tick sum (1x and 8x). |
| `video-rate [secs] [--at X Y]` | no | rate summary | Distinct frames per second reaching the screen, measured from outside the process; works with no DLL injected. |
| `dialog-e2e` | yes | `*** DIALOG-E2E PASSED: save-dialog and menu behave at native speed end to end ***` | Real finishes that answer the save dialog No (Pico RIGHT, then Enter) in PLAY and after a CONT splice, then the main menu video rate, which must measure 10 to 30 distinct frames per second (native is about 20; the sped-up menu measured 63, and a stalled picture with one stray change measures 0.17) from a sampler running at 45 Hz or more (it reports the lower of the video rate and its own rate, so it only has to outrun the limit; 45 admits 50 and 59.94 Hz displays); the quit navigates by menu-document ids after one physical ESC. |

### CONT

| Mode | Pico | Pass signature | What it checks |
|---|---|---|---|
| `cont-reliability [--iterations N] [--speed X] [--splice N] [--file PATH]` | no | `*** CONT RELIABILITY PASSED: N/N splice cycles clean ***` | Repeated CONT splices at the given frame: zero drift in the replayed prefix, replay coverage and forward progress. Defaults to FE-tremendous at splice 2200. |
| `fe-cont-reliability [--iterations N]` | no | `*** FE-CONT-RELIABILITY PASSED ***` | FE-tremendous, splices at 2200 at 12x. Default five cycles, functional suite two. |
| `fe10065-cont [--iterations N]` | no | `*** FE-10065 CONT PASSED ***` | FE-10065, splices at 6200 at each of 64x and 256x, resume overshoot at most one frame and every resume at most 3000 ms. Default eight cycles per speed, functional suite two. |
| `cont-resume-pace` | no | `*** CONT-RESUME-PACE PASSED ***` | A CONT resumes at 1x, 2x and 0.5x without a tick burst after the splice. |
| `hitch-input-leak` | yes | `*** HITCH-INPUT-LEAK PASSED ***` | A frozen frame during PLAY does not let a live Pico key reach the game. |
| `cont-hijack` | no | `*** BUG #2 PASSED: replay crossed frame N still in PLAY — no REC hijack ***` | A `continue_from_frame` written during a plain PLAY leaves it in PLAY. |
| `cont-restart-race` | no | `*** PASS: serialised Stop→Restart is accepted by the cycle cave ***` | The product controller serializes STOP/restart/arm and the DLL acknowledges CONT. Command-overwrite behavior is tested deterministically offline. |
| `cont-input-protection` | no | every `PASS:` line, ending `PASS: ordinary STOP releases input protection (cont_suppress_input=0)` | Live input stays blocked through the CONT restart and STOP releases it, driven through the real transport controller. |
| `cont-refuse-release` | no | `*** CONT-REFUSE-RELEASE PASSED: ...` | An ARM_CONTINUE refused during PLAY leaves no replayed key held in the game's key buffer or keyboard observer (read from the game's memory, not shared memory). |
| `arm-over-live-release` | no | `*** ARM-OVER-LIVE-RELEASE PASSED: ...` | ARM_REC and ARM_PLAY sent over a live PLAY, with no STOP, release the keys the old session held. |
| `restart-while-parked` | no | `*** RESTART-WHILE-PARKED PASSED: ...` | A RESTART sent while an aligned CONT is parked at its unapproved splice is consumed, completes, and leaves the DLL OFF rather than splicing into REC on the rebuilt level. |
| `cont-convert` | yes | `*** CONT-CONVERT PASSED ***` | A CONT from a pre-v56 (injected) take converts the prefix to held keys at the splice; the new take, prefix and a Pico-recorded suffix, replays bit for bit under the held model over its whole length. |
| `finish-line` | Enter/RIGHT for the post-race prompt | `*** FINISH-LINE PASSED ***` | The finish from the game's Finish_Point: the same tick at 1x and 8x, valid, the race clock's final time, FE's finish plane passed on the next tick; a CONT's REC reports its own finish after the splice. |
| `ui-finish-autostop` | Enter/RIGHT for the post-race prompt | `*** UI FINISH AUTO-STOP PASSED: ... ***` | The deployed tas_ui CONTs FE-decent-done over the line (F12) and stops the take at the game's own finish, a tick after it. |
| `release-pending` | no | `*** RELEASE-PENDING PASSED ***` | Takes whose last ticks leave a press queued behind others (found by brute force over the observer's rules) end with nothing held in the observer or the key buffer, injected and held alike. |
| `release-on-arm` | no | `*** RELEASE-ON-ARM PASSED ***` | A refused CONT and an ARM_REC land on the tick an injected replay still has a press queued (0.05x around it); nothing may stay held. |
| `play-enter-spam` | yes | `*** PLAY-ENTER-SPAM PASSED ***` | Enter tapped on the real keyboard throughout a replay of an injected take: its releases pass but stay out of the observer's queue, so the replay stays bit for bit. |
| `owner-death` | no | `*** OWNER-DEATH PASSED ***` | A child controller that owns a cycle is killed mid-restart, in the countdown and mid-replay with keys held: the DLL stops the TAS, releases the keys and lifts the input block within 2 s. A reader's death changes nothing, a second controller is refused while the owner lives, and a living owner's block holds 12 s. |
| `countdown-anchor` | no | `*** COUNTDOWN-ANCHOR PASSED: the gate is always N tick(s) after release ... ***` | Over 15 aligned restarts the gate sits a fixed distance from the rider's countdown release, and the DLL's countdown prediction never misses the observed gate. |
| `crash-report` | no | `*** CRASH-REPORT PASSED ***` | Not in the suites: crashes and relaunches the game. A test-only command faults inside `Kernel::Time::Current`; the crash record names the call, the fault and the module, and the relaunched game starts with no record. Backs up and restores the FE replay files around the crash. |

### Diagnostics

These run on whatever track is loaded; the track guard below is skipped.

| Mode | Output | What it does |
|---|---|---|
| `shm [--command record\|play\|stop\|restart]` | `version=... command_idle=... renderer_id=... fpu_cw=...`, rider and status lines | Version-checked shared-memory read; never launches or restarts the game. With `--command` it publishes one named command when none is pending. |
| `pico` | JSON physical USB serial, drive, data and console ports; exit 0 | Shares updater discovery, verifies both firmware files and a fresh release acknowledgement. Does not launch the game. Requires the checkout's `TAS/pico` scripts and PowerShell. |
| `load <file.tasrec>` | `loaded N ticks from PATH` | Writes a recording into shared memory and exits, for arming through the real UI afterwards; refuses while the DLL is in REC or PLAY. |
| `menu [activate <id\|label> \| focus <id\|label> \| up \| down \| left \| right \| trigger]` | one JSON line `{"result":..,"doc":..}`, exit 0 on ok | Prints the menu document (page, selector, focusable items with labels and ids) or executes one command on the menu thread through the game's own entry points and prints the settled document. |
| `gamestate` | six status prints | Launches or reuses the game and prints `game_in_game` with the rest of the status. |
| `take-check` | drift summary | Compares the replay in shared memory with its recording over the whole length (reads only). |
| `level-seq [secs]` | `*** level-seq PASSED: the seqlock is engaged and reads are coherent ***` | The DLL publishes level context through the seqlock. |

### Track guard

Every mode outside the diagnostics table asserts that the game is on Forest
Easy before it runs and exits `1` with an explanation otherwise. On the wrong
track the spawn is on a different map, so a replay can never match and aborts,
while a fresh REC records another course. The check waits up to 12 s
for the DLL to publish a level. Level detection is driven by
`caves/lifecycle_cave.hpp` (Launch/Stop/Pump hooks), reading the engine's setup
object on race entry and clearing on exit. A level is known as soon as a track
loads.

```powershell
$env:TAS_TEST_LEVEL = 'AM'    # expect a different track
$env:TAS_TEST_LEVEL = 'any'   # disable the check for deliberate off-track work
```

Level codes are the nine Time-Attack tracks `FE FM FH AE AM AH VE VM VH` and
`PE` for Practice, which is a level in its own right. `level_id = 0xFFFFFFFF`
means the game is in a menu, mid teardown, or in Halfpipe, which the scan does
not classify.

## Environment variables

| Variable | Read by | Meaning |
|---|---|---|
| `SUPREME_FOLDER` | `tas_test` | Game folder; when no game is live the harness starts its `Supreme.exe`, injects `Display_Config_Resources\TAS\TAS_Helper.dll` and drives the menu into the race through the DLL's menu channel. Required whenever the harness has to launch the game, with no default. The root `justfile` reads it from the environment (`--set supreme_folder` overrides it), refuses deploy recipes until it is set, and exports it to the harness. |
| `NO_REVIVE` | `tas_test` | `1` or `true`: never launch the game; fail when none is live. |
| `TAS_TEST_LEVEL` | `tas_test` | Expected track code (default `FE`); `any` disables the track guard. |
| `TAS_TEST_OUTPUT` | `tas_test` | Artifact directory; default is next to `tas_test.exe`. |
| `TAS_PICO_PORT` | `tas_test` | Pico CDC data port (default `COM7`). |
| `TAS_PICO_SERIAL` | Pico updater and live-suite preflight | Select a physical board by USB serial. Discovery joins its disk and both CDC ports by PnP ancestry; multiple boards without a selector fail. Live preflight verifies files/ACK and forwards the discovered data port to children. |
| `SSB_INTERFACE_DATA_DIR` | `tas_ui` | Root for history, recovery, recordings, settings and the session log. Without it, settings sit next to the exe in every build, and the rest defaults to `data/` next to a deployed exe, or `~/.ssb-interface` for a dev build. |
| `SSB_INTERFACE_E2E_RECORDING`, `SSB_INTERFACE_E2E_SPLICE` | `tas_ui` | Harness-only. `cont-ui-left-spam` sets them on the UI it launches: load this recording and set From to this splice at startup. The UI refuses them without an isolated `SSB_INTERFACE_DATA_DIR`. |

## Artifacts

`TAS_TEST_OUTPUT` (default: beside `tas_test.exe`) receives
`regression_certificate.json` from `regression`; `acceptance_certificate.json` from
`acceptance`; `cont-ui-<timestamp>-<pid>/` from `cont-ui-left-spam` with the
child UI's isolated data directory and logs; and `live-<timestamp>-<pid>/`
from `live`/`live-full` with `summary.json` and a per-stage `output.log`, each stage's
own artifacts landing in its stage directory. `TAS/artifacts/` is git-ignored
for keeping these inside the checkout:

```powershell
$env:TAS_TEST_OUTPUT = 'C:\path\to\SS-Dat-Info\TAS\artifacts\latest'
```

## Recipes

CONT reliability against the default FE-tremendous baseline, one cycle at 32x,
from `TAS/`:

```powershell
cargo run --release --bin tas_test -- cont-reliability --iterations 1 --splice 2400 --speed 32
```

Use `--iterations 10` for repeated coverage and `--speed 64` or `--speed 100`
for other catch-up speeds. Success requires exit code 0, the
`CONT RELIABILITY PASSED` summary, zero measured drift, and passing coverage
and forward-progress checks. When a change touches a UI indicator, exercise the UI too and
poll it during the catch-up and after the PLAY-to-REC transition, which is
what `cont-ui-left-spam` does.

UI F12 with LEFT spam, five splices at 4500, from the repository root:

```powershell
just test_cont_ui_left_spam            # or: just test_cont_ui_left_spam 2200 5
```

The mode builds `tas_ui` beside `tas_test`, closes competing UI instances,
launches its own isolated `tas_ui`, loads the captured 4500 recording (or `--recording PATH`)
with From set to the splice, sends F12 through the UI, verifies physical LEFT
down/up transitions, checks the resume and an explicit zero splice
mismatch, then stops via F11. Aborts, missing verdicts, focus loss, process
exit and nonzero splice differences fail the test; `CONT prefix difference`
diagnostics alone do not. The child UI is closed on
success or failure and its logs and data stay under `TAS_TEST_OUTPUT`.

The short acceptance workflow is `just test_live` (or `just test_live 2200`).
The UI stage runs first because the later harness stages take ownership,
close the UI and replace the active recording. A missing UI, a missing splice
verdict or any failing stage fails the workflow and the later stages stay
`not-run` in `summary.json`.

Use `just test_live_full` for functional coverage, or `just test_live_soak` for
the same cases with extended UI, acceptance, replay, STOP and CONT repetitions.
The short lane uses two UI trials, one acceptance run and seven input cases.
The functional lane uses two repeated STOP/CONT/reliability cycles per
configuration; timing medians still require three samples. Both full lanes include a fresh-game
save/reload and end at the main menu after dialog navigation, so save your work
first and do not run them alongside another controller. They require a Pico, all
three committed FE fixtures, the deployed
game/injector/DLL, and a `tas_ui.exe` beside the harness. `NO_REVIVE=1` is
refused for this lane. Preflight checks the on-disk
DLL against the local build; this cannot identify an older DLL already injected
in a running game. Deploy and restart before testing a native change.

Point `SUPREME_FOLDER` at a dedicated test game copy so live tests never touch
your personal install, for example
`just --set supreme_folder 'C:\Games\Supreme-Test' test_live_full`.
`dialog-e2e` automatically backs up and swaps `Forest_Tracks_Easy_high_times.txt`
around its run so the "Save attack player?" prompt always appears without
touching existing scores.
The prompt is declined using physical Pico RIGHT + Enter (`0xFC`, current
firmware required), not Escape. Navigation then verifies Arcade followed by
the main menu through the published `ID_BACK` item. Missing prompts, no resumed
ticks, wrong pages and stale input protection all fail.

Each stage has a 1,800-second deadline, overridable by the positive integer
`TAS_STAGE_TIMEOUT_SECONDS`. The report is atomically updated before and after
each stage, with `running`, `passed`, `failed` or `not-run` states under `stages`.
After each child, including failure/timeout, the suite requires an acknowledged
ordinary STOP, cleared input protection and Pico key release, and restores 1x
speed. Natural PLAY completion alone is not sufficient cleanup. A cleanup failure
fails the stage and prevents the next child from starting.
Preflight failures are reported separately. Timeout kills only the owned child
process tree and fails the run. `TAS_SUITE_PID` identifies the parent suite
process to child helpers.
The checked-in plan explicitly excludes utilities and redundant CLI wrappers;
an offline test requires every mode to be classified. Timing gates require all
three successful finite measurements, not a median of surviving trials.

## Troubleshooting

- **Cycle cave not firing:** confirm the current DLL is injected and the game is
  in a race; `tas_test shm` shows the hook flags and the frame counter.
- **Wrong track or no level:** the guard names the track it saw. Navigate with
  `tas_test menu` and `tas_test menu activate <id>`, or set `TAS_TEST_LEVEL`.
- **CONT aborted:** check the track, the loaded recording and the
  restart state.
- **Drift:** keep the failing recording and logs, and compare the rider and
  physics-mode stamps (renderer precision, character, stance) with the live
  game before retrying. A clean retry leaves the failure unexplained.
- **Replay diverges:** a busy machine (a compile, or a git commit whose hook
  runs tests) or mismatched renderer/rider stamps can make aligned replays
  diverge and abort; reproduce on an idle machine and
  check `diagnostics/divergence-*.json` before calling it a regression.
- **Pico problems:** `TAS\pico\deploy.ps1 -Check` confirms the board runs the
  committed firmware; the harness releases all keys on the port before every
  run. A missing port or failed steering write fails a steered mode; fix the
  hardware connection before retrying.
- **The game crashes at a restart, a save or a quit to the menu:** the game
  restarts the level on every input poll that sees F5 down, and a restart
  takes about 30 ms, so a held F5 re-enters the level teardown several times
  and corrupts the heap (`sr.dll+0x13568` in the srConfig unlink, freed
  callbacks in the text-input and sound threads). `TAS_Helper.dll` drives
  in-process restarts via `caves/f5_restart_cave.hpp` so F5 stays pulsed for
  exactly one accept. Count `Player reset (2)` lines in `HMGEHLOG.TXT`
  per restart: one restart must add exactly one. Crash dumps land in
  `%LOCALAPPDATA%\CrashDumps`; WinDbg reads them with
  `WinDbgX -z <dump> -logo <file> -c ".ecxr; !analyze -v; kb; q"`.
