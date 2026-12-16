use crate::harness;
use std::time::{Duration, Instant};

const OBSERVE_DEFAULT_SECS: u64 = 4;

fn plausible(path: &str) -> bool {
    let l = path.to_ascii_lowercase();
    l.contains("levels") && l.contains("tracks")
}

pub fn run(secs: Option<u64>) -> bool {
    let observe = Duration::from_secs(secs.unwrap_or(OBSERVE_DEFAULT_SECS).max(1));
    let client = harness::ensure_game_running();
    let state = client.state();

    println!("\n=== level-seq: is the seqlock actually engaged? ===");

    let seq0 = state
        .level_ctx_seq
        .load(std::sync::atomic::Ordering::Acquire);
    println!("  level_ctx_seq at connect: {}", seq0);
    if seq0 == 0 {
        eprintln!(
            "\nFAIL: level_ctx_seq is 0 — the DLL has NEVER published through the \
             seqlock.\n  \
             Start() publishes during init, so a live DLL cannot be at 0: the \
             publishContext() calls are missing, or an older TAS_Helper.dll is loaded.\n  \
             Redeploy with `just deploy_run` and re-run."
        );
        return false;
    }

    let mut reads_ok = 0usize;
    let mut reads_none = 0usize;
    let mut odd_samples = 0usize;
    let mut samples = 0usize;
    let mut advances = 0usize;
    let mut bad_path: Option<String> = None;
    let mut last_seq = seq0;
    let mut last_ctx: Option<(u32, String)> = None;
    let mut ids_seen: Vec<u32> = Vec::new();

    let start = Instant::now();
    while start.elapsed() < observe {
        samples += 1;
        let seq = state
            .level_ctx_seq
            .load(std::sync::atomic::Ordering::Acquire);
        if seq & 1 != 0 {
            odd_samples += 1;
        }
        if seq != last_seq {
            advances += 1;
            last_seq = seq;
        }

        match tas_shared::level_context(state) {
            Some((id, path)) => {
                reads_ok += 1;
                if !ids_seen.contains(&id) {
                    ids_seen.push(id);
                }
                if !path.is_empty() && !plausible(&path) && bad_path.is_none() {
                    bad_path = Some(path.clone());
                }
                last_ctx = Some((id, path));
            }
            None => reads_none += 1,
        }
        std::thread::sleep(Duration::from_millis(2));
    }

    println!(
        "  {} samples over {:?}: {} clean reads, {} rejected, {} sequence advances, \
         {} samples caught mid-write",
        samples, observe, reads_ok, reads_none, advances, odd_samples
    );
    println!("  ids seen resolved: {:?}", ids_seen);
    match &last_ctx {
        Some((id, path)) => println!("  last context: id={:#x} path={:?}", id, path),
        None => println!("  last context: UNRESOLVED (menu, or the scan has not settled)"),
    }

    let mut ok = true;

    if let Some(p) = bad_path {
        eprintln!(
            "\nFAIL: a clean read returned an implausible path: {:?}\n  \
             It passed the sequence check, so either the writer mutates the group \
             outside publishContext(), or the reader's window does not cover every \
             field it reads.",
            p
        );
        ok = false;
    }

    if reads_ok == 0 {
        eprintln!(
            "\nFAIL: not one clean read in {} attempts.\n  \
             Either the sequence is stuck ODD (a writer killed between its two \
             increments locks out every reader), or the level is unresolved for the \
             whole window. Check `tas_test shm`: if the level is unresolved the scan \
             has not identified the track, which is not a seqlock fault — get into a \
             race and re-run.",
            samples
        );
        ok = false;
    }

    if ids_seen.len() > 1 {
        eprintln!(
            "\nFAIL: the scan resolved to {} DIFFERENT tracks in one window: {:?}\n  \
             The level did not change (that would have shown as a path change), so \
             the level scan is not converging.",
            ids_seen.len(),
            ids_seen
        );
        ok = false;
    }

    if samples > 0 && odd_samples * 2 > samples {
        eprintln!(
            "\nFAIL: the sequence was odd in {}/{} samples — the writer looks wedged \
             mid-publish rather than momentarily busy.",
            odd_samples, samples
        );
        ok = false;
    }

    if ok {
        println!("\n*** level-seq PASSED: the seqlock is engaged and reads are coherent ***");
    }
    ok
}
