const PLANE_RADIUS: f32 = 90.5;

pub const START_POINTS: &[(&str, &[[f32; 3]])] = &[
    ("AE", &[[645.168, -831.709, 110.084]]),
    ("AH", &[[645.168, -831.709, 110.084]]),
    ("AM", &[[645.168, -831.709, 110.084]]),
    (
        "FE",
        &[[519.368, -1384.164, 99.782], [412.575, -232.188, -64.914]],
    ),
    (
        "FH",
        &[[518.553, -1535.384, 99.917], [412.575, -257.286, -64.914]],
    ),
    (
        "FM",
        &[[518.553, -1535.384, 99.917], [412.575, -257.286, -64.914]],
    ),
    ("PE", &[[240.940, -319.582, 127.939]]),
    ("VE", &[[729.527, -457.721, 231.772]]),
    ("VH", &[[439.386, -501.646, 114.804]]),
    ("VM", &[[801.000, -481.165, 299.284]]),
];

pub const SPAWN_CENTROIDS: &[(&str, [f32; 3])] = &[
    ("AE", [642.890, -842.161, 96.513]),
    ("AH", [642.890, -842.161, 96.513]),
    ("AM", [642.890, -842.161, 96.513]),
    ("FE", [519.968, -1401.603, 53.645]),
    ("FH", [519.968, -1554.112, 53.645]),
    ("FM", [519.968, -1554.112, 53.645]),
    ("VE", [728.664, -461.080, 225.150]),
    ("VH", [441.358, -513.598, 94.347]),
    ("VM", [800.886, -484.151, 291.386]),
];

const SPAWN_MATCH_RADIUS: f32 = 40.0;

pub fn level_code_from_spawn(pos: &[f32; 3]) -> Option<&'static str> {
    let r_sq = SPAWN_MATCH_RADIUS * SPAWN_MATCH_RADIUS;
    let mut matches: Vec<&'static str> = Vec::new();
    for (code, c) in SPAWN_CENTROIDS {
        let dx = pos[0] - c[0];
        let dy = pos[1] - c[1];
        let dz = pos[2] - c[2];
        if dx * dx + dy * dy + dz * dz <= r_sq {
            matches.push(code);
        }
    }
    match matches.as_slice() {
        [one] => Some(one),
        _ => None,
    }
}

fn points_for(
    table: &'static [(&'static str, &'static [[f32; 3]])],
    code: &str,
) -> Option<&'static [[f32; 3]]> {
    table.iter().find(|(c, _)| *c == code).map(|(_, p)| *p)
}

fn dist_sq_xz(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dz = a[2] - b[2];
    dx * dx + dz * dz
}

pub fn start_cross_tick(
    rec_coords: &[[f32; 3]],
    recorded_count: u32,
    level_code: Option<&str>,
) -> Option<u32> {
    let code = level_code?;
    let points = points_for(START_POINTS, code)?;
    let n = (recorded_count as usize).min(rec_coords.len());
    if n < 2 {
        return None;
    }
    let spawn = &rec_coords[0];
    let sp = points.iter().min_by(|a, b| {
        dist_sq_xz(a, spawn)
            .partial_cmp(&dist_sq_xz(b, spawn))
            .unwrap_or(std::cmp::Ordering::Equal)
    })?;
    (1..n)
        .find(|&i| {
            let (prev, cur) = (&rec_coords[i - 1], &rec_coords[i]);
            prev[2] < sp[2] && cur[2] >= sp[2] && (cur[0] - sp[0]).abs() <= PLANE_RADIUS
        })
        .map(|i| i as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fe_run() -> Vec<[f32; 3]> {
        let mut v = Vec::new();
        for _ in 0..50 {
            v.push([519.2, -1401.6, 53.6]);
        }
        for i in 0..2000 {
            let t = i as f32 + 1.0;
            v.push([519.2 + (t * 0.01), -1401.6 + 0.5 * t, 53.6 + 1.5 * t]);
        }
        v
    }

    #[test]
    fn detects_fe_start_after_first_moving() {
        let coords = fe_run();
        let tick = start_cross_tick(&coords, coords.len() as u32, Some("FE")).unwrap();
        assert!(tick > 50, "crossed at {}", tick);
        assert!(coords[tick as usize][2] >= 99.782);
        assert!(coords[tick as usize - 1][2] < 99.782);
    }

    #[test]
    fn picks_nearest_start_point_of_variants() {
        let coords = fe_run();
        let tick = start_cross_tick(&coords, coords.len() as u32, Some("FE")).unwrap();
        assert!((coords[tick as usize][2] - 99.782).abs() < 2.0);
    }

    #[test]
    fn none_when_level_unknown_or_no_cross() {
        let coords = fe_run();
        assert_eq!(start_cross_tick(&coords, coords.len() as u32, None), None);
        let short: Vec<[f32; 3]> = coords[..60].to_vec();
        assert_eq!(start_cross_tick(&short, 60, Some("FE")), None);
    }

    #[test]
    fn off_line_crossing_outside_radius_does_not_count() {
        let mut v = Vec::new();
        for i in 0..200 {
            v.push([519.2 + 200.0, -1401.6, 53.6 + 1.5 * (i as f32)]);
        }
        assert_eq!(start_cross_tick(&v, 200, Some("FE")), None);
    }

    #[test]
    fn spawn_classifier_tags_unique_spawns_only() {
        assert_eq!(level_code_from_spawn(&[519.2, -1401.6, 53.6]), Some("FE"));
        assert_eq!(level_code_from_spawn(&[728.7, -461.1, 225.2]), Some("VE"));
        assert_eq!(level_code_from_spawn(&[441.4, -513.6, 94.3]), Some("VH"));
        assert_eq!(level_code_from_spawn(&[800.9, -484.2, 291.4]), Some("VM"));
        assert_eq!(level_code_from_spawn(&[642.9, -842.2, 96.5]), None);
        assert_eq!(level_code_from_spawn(&[519.9, -1554.1, 53.6]), None);
        assert_eq!(level_code_from_spawn(&[0.0, 0.0, 0.0]), None);
    }

    #[test]
    fn all_nine_tracks_have_a_start() {
        for code in ["FE", "FM", "FH", "AE", "AM", "AH", "VE", "VM", "VH"] {
            assert!(points_for(START_POINTS, code).is_some_and(|p| !p.is_empty()));
        }
    }
}
