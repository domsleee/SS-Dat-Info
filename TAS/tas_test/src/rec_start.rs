use crate::replay;

const MAX_START_RATIO: f64 = 0.30;
const HEAD_FRAMES: usize = 10;
const MIN_FRAMES: usize = 300;
const MIN_TRAVEL: f64 = 1.0;
const MIN_PREFIX: usize = 60;
const MIN_MOVING_FRAMES: usize = 120;

#[derive(Debug, Clone, Copy)]
pub struct StartAnalysis {
    pub count: usize,
    pub start_speed: f64,
    pub mid_speed: f64,
    pub ratio: f64,
    pub stationary_prefix: usize,
    pub first_moving: usize,
    pub travel: f64,
}

fn frame_speed(c: &[[f32; 3]], i: usize) -> f64 {
    let a = c[i - 1];
    let b = c[i];
    let dx = (b[0] - a[0]) as f64;
    let dy = (b[1] - a[1]) as f64;
    let dz = (b[2] - a[2]) as f64;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

pub fn analyze_start(coords: &[[f32; 3]], count: usize) -> StartAnalysis {
    let n = count.min(coords.len());
    if n < 2 {
        return StartAnalysis {
            count: n,
            start_speed: 0.0,
            mid_speed: 0.0,
            ratio: 1.0,
            stationary_prefix: 0,
            first_moving: n,
            travel: 0.0,
        };
    }

    let head = HEAD_FRAMES.min(n - 1);
    let mut start_sum = 0.0;
    for i in 1..=head {
        start_sum += frame_speed(coords, i);
    }
    let start_speed = start_sum / head as f64;

    let lo = (2 * n / 3).max(1);
    let mut mid_sum = 0.0;
    let mut midc = 0usize;
    for i in lo..n {
        mid_sum += frame_speed(coords, i);
        midc += 1;
    }
    let mid_speed = if midc > 0 { mid_sum / midc as f64 } else { 0.0 };

    let ratio = if mid_speed > 1e-9 {
        start_speed / mid_speed
    } else {
        1.0
    };

    let eps = (mid_speed * 0.1).max(1e-3);
    let first_moving = (1..n).find(|&i| frame_speed(coords, i) >= eps).unwrap_or(n);
    let stationary_prefix = first_moving - 1;

    let mut travel = 0.0;
    for i in 1..n {
        travel += frame_speed(coords, i);
    }

    StartAnalysis {
        count: n,
        start_speed,
        mid_speed,
        ratio,
        stationary_prefix,
        first_moving,
        travel,
    }
}

fn degenerate(a: &StartAnalysis) -> bool {
    a.count < MIN_FRAMES || a.travel.is_nan() || a.travel < MIN_TRAVEL
}

fn failures(a: &StartAnalysis) -> Vec<String> {
    let mut reasons = Vec::new();
    if degenerate(a) {
        reasons.push(format!(
            "degenerate recording (frames={}, path_len={:.2})",
            a.count, a.travel
        ));
    }
    if a.ratio.is_nan() || a.ratio >= MAX_START_RATIO {
        reasons.push(format!(
            "opening is {:.1}% of run speed (>= {:.0}% — rec[0] already moving)",
            a.ratio * 100.0,
            MAX_START_RATIO * 100.0
        ));
    }
    if a.stationary_prefix < MIN_PREFIX {
        reasons.push(format!(
            "stationary_prefix={} (< {} — countdown not captured, armed late)",
            a.stationary_prefix, MIN_PREFIX
        ));
    }
    if a.count.saturating_sub(a.first_moving) < MIN_MOVING_FRAMES {
        reasons.push(format!(
            "only {} moving frames after the countdown (< {})",
            a.count.saturating_sub(a.first_moving),
            MIN_MOVING_FRAMES
        ));
    }
    reasons
}

pub fn passes(a: &StartAnalysis) -> bool {
    failures(a).is_empty()
}

fn print_analysis(label: &str, a: &StartAnalysis) {
    println!(
        "  {label}: frames={} start_speed={:.5} mid_speed={:.5} ratio={:.3} \
         stationary_prefix={} first_moving={} path_len={:.2}",
        a.count, a.start_speed, a.mid_speed, a.ratio, a.stationary_prefix, a.first_moving, a.travel
    );
}

fn verdict(a: &StartAnalysis) -> bool {
    if degenerate(a) {
        println!(
            "*** REC-START INCONCLUSIVE: degenerate recording (frames={}, path_len={:.2}) — \
             need a real run to judge the start. ***",
            a.count, a.travel
        );
        return false;
    }
    let reasons = failures(a);
    if reasons.is_empty() {
        println!(
            "*** REC-START OK: recording begins at the spawn (opening is {:.1}% of run speed, \
             stationary_prefix={} frames, {} moving frames after the countdown) ***",
            a.ratio * 100.0,
            a.stationary_prefix,
            a.count.saturating_sub(a.first_moving)
        );
        return true;
    }
    println!(
        "*** REC-START FAILED: spawn / countdown / pre-timer inputs NOT captured — {} ***",
        reasons.join("; ")
    );
    false
}

pub fn check_file(path: &str) -> bool {
    println!("=== REC-START check (file): {path} ===");
    let loaded = match replay::load_tasrec(std::path::Path::new(path)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("ERROR: failed to load {path}: {e}");
            std::process::exit(2);
        }
    };
    let count = loaded.count as usize;
    let a = analyze_start(
        &loaded.rec_coords[..count.min(loaded.rec_coords.len())],
        count,
    );
    print_analysis(path, &a);
    verdict(&a)
}
