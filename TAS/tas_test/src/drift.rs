use tas_shared::TasSharedState;

#[derive(Debug, Clone, Default)]
pub struct DriftResult {
    pub max_drift_x: f64,
    pub max_drift_y: f64,
    pub max_drift_z: f64,
    pub max_drift_frame_x: usize,
    pub max_drift_frame_y: usize,
    pub max_drift_frame_z: usize,
}

impl DriftResult {
    pub fn is_zero(&self) -> bool {
        self.max_drift_x == 0.0 && self.max_drift_y == 0.0 && self.max_drift_z == 0.0
    }
}

fn compute_drift_between(
    rec_coords: &[[f32; 3]],
    play_coords: &[[f32; 3]],
    rec_start: usize,
    play_start: usize,
    count: usize,
) -> DriftResult {
    let mut result = DriftResult::default();
    let count = count
        .min(rec_coords.len().saturating_sub(rec_start))
        .min(play_coords.len().saturating_sub(play_start));
    if count == 0 {
        return result;
    }

    for offset in 0..count {
        let rec_i = rec_start + offset;
        let [rec_x, rec_y, rec_z] = rec_coords[rec_i];
        let [play_x, play_y, play_z] = play_coords[play_start + offset];

        let dx = (rec_x as f64 - play_x as f64).abs();
        let dy = (rec_y as f64 - play_y as f64).abs();
        let dz = (rec_z as f64 - play_z as f64).abs();

        let sanitize = |d: f64| if d.is_nan() { f64::INFINITY } else { d };
        let (dx, dy, dz) = (sanitize(dx), sanitize(dy), sanitize(dz));

        if dx > result.max_drift_x {
            result.max_drift_x = dx;
            result.max_drift_frame_x = rec_i;
        }
        if dy > result.max_drift_y {
            result.max_drift_y = dy;
            result.max_drift_frame_y = rec_i;
        }
        if dz > result.max_drift_z {
            result.max_drift_z = dz;
            result.max_drift_frame_z = rec_i;
        }
    }

    result
}

pub fn compute_drift(state: &TasSharedState, count: u32) -> DriftResult {
    compute_drift_between(&state.rec_coords, &state.play_coords, 0, 0, count as usize)
}

pub fn compute_gate_relative_drift(
    state: &TasSharedState,
    rec_gate: u32,
    play_gate: u32,
    count: u32,
) -> DriftResult {
    compute_drift_between(
        &state.rec_coords,
        &state.play_coords,
        rec_gate as usize,
        play_gate as usize,
        count as usize,
    )
}

pub fn bit_mismatches(
    rec: &[[f32; 3]],
    play: &[[f32; 3]],
    rec_gate: u32,
    play_gate: u32,
    n: u32,
) -> (u32, Option<u32>) {
    let pairs = rec[rec_gate as usize..]
        .iter()
        .zip(&play[play_gate as usize..])
        .take(n as usize);
    let mut differ = (0, None);
    for (i, (r, p)) in pairs.enumerate() {
        if r.map(f32::to_bits) != p.map(f32::to_bits) {
            differ.0 += 1;
            differ.1.get_or_insert(i as u32);
        }
    }
    differ
}

pub fn compute_movement(coords: &[[f32; 3]], count: usize) -> (f64, f64, f64) {
    if count < 2 {
        return (0.0, 0.0, 0.0);
    }
    let mut max_dx: f64 = 0.0;
    let mut max_dy: f64 = 0.0;
    let mut max_dz: f64 = 0.0;

    for i in 0..count {
        let dx = (coords[i][0] as f64 - coords[0][0] as f64).abs();
        let dy = (coords[i][1] as f64 - coords[0][1] as f64).abs();
        let dz = (coords[i][2] as f64 - coords[0][2] as f64).abs();
        if dx > max_dx {
            max_dx = dx;
        }
        if dy > max_dy {
            max_dy = dy;
        }
        if dz > max_dz {
            max_dz = dz;
        }
    }
    (max_dx, max_dy, max_dz)
}

pub fn count_transitions(input_log: &[u8], count: usize) -> u32 {
    if count < 2 {
        return 0;
    }
    let mut transitions = 0u32;
    for i in 1..count {
        if input_log[i] != input_log[i - 1] {
            transitions += 1;
        }
    }
    transitions
}

pub fn first_input_tick(input_log: &[u8], count: usize) -> i32 {
    for (i, &byte) in input_log[..count].iter().enumerate() {
        if byte != 0 {
            return i as i32;
        }
    }
    -1
}

#[cfg(test)]
mod tests {
    use super::*;
    use tas_shared::zeroed_boxed as zeroed_state;

    #[test]
    fn drift_zero_when_coords_identical() {
        let mut state = zeroed_state();
        for i in 0..100 {
            state.rec_coords[i] = [1.0, 2.0, 3.0 + i as f32];
            state.play_coords[i] = [1.0, 2.0, 3.0 + i as f32];
        }
        let d = compute_drift(&state, 100);
        assert!(d.is_zero());
        assert_eq!(d.max_drift_frame_x, 0);
        assert_eq!(d.max_drift_frame_z, 0);
    }

    #[test]
    fn drift_detects_x_difference() {
        let mut state = zeroed_state();
        for i in 0..50 {
            state.rec_coords[i] = [10.0, 0.0, 0.0];
            state.play_coords[i] = [10.0, 0.0, 0.0];
        }
        state.play_coords[30][0] = 15.0;

        let d = compute_drift(&state, 50);
        assert!(!d.is_zero());
        assert_eq!(d.max_drift_x, 5.0);
        assert_eq!(d.max_drift_frame_x, 30);
        assert_eq!(d.max_drift_z, 0.0);
    }

    #[test]
    fn drift_detects_z_difference() {
        let mut state = zeroed_state();
        state.rec_coords[10] = [0.0, 0.0, 100.0];
        state.play_coords[10] = [0.0, 0.0, 100.5];

        let d = compute_drift(&state, 20);
        assert_eq!(d.max_drift_z as f32, 0.5);
        assert_eq!(d.max_drift_frame_z, 10);
    }

    #[test]
    fn drift_count_zero() {
        let state = zeroed_state();
        let d = compute_drift(&state, 0);
        assert!(d.is_zero());
    }

    #[test]
    fn drift_detects_y_difference() {
        let mut state = zeroed_state();
        for i in 0..50 {
            state.rec_coords[i] = [10.0, 5.0, 20.0];
            state.play_coords[i] = [10.0, 5.0, 20.0];
        }
        state.play_coords[30][1] = 8.0;

        let d = compute_drift(&state, 50);
        assert!(
            !d.is_zero(),
            "a vertical-only divergence must not report zero drift"
        );
        assert_eq!(d.max_drift_y, 3.0);
        assert_eq!(d.max_drift_frame_y, 30);
        assert_eq!(d.max_drift_x, 0.0);
        assert_eq!(d.max_drift_z, 0.0);
    }

    #[test]
    fn is_zero_catches_y_alone() {
        let d = DriftResult {
            max_drift_y: 0.5,
            ..Default::default()
        };
        assert!(!d.is_zero());
    }

    #[test]
    fn nan_coordinate_is_not_zero_drift() {
        let mut state = zeroed_state();
        for i in 0..20 {
            state.rec_coords[i] = [1.0, 2.0, 3.0];
            state.play_coords[i] = [1.0, 2.0, 3.0];
        }
        state.play_coords[7][1] = f32::NAN;

        let d = compute_drift(&state, 20);
        assert!(!d.is_zero(), "NaN must not read as zero drift");
        assert!(d.max_drift_y.is_infinite());
    }

    #[test]
    fn bit_mismatches_count_from_each_gate() {
        let rec = [
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 2.0],
            [0.0, 0.0, 3.0],
            [0.0, 0.0, 4.0],
        ];
        let mut play = [[9.0; 3], [0.0, 0.0, 2.0], [0.0, 0.0, 3.0], [0.0, 0.0, 4.0]];
        assert_eq!(bit_mismatches(&rec, &play, 1, 1, 10), (0, None));
        play[2][1] = -0.0;
        assert_eq!(bit_mismatches(&rec, &play, 1, 1, 10), (1, Some(1)));
        assert_eq!(bit_mismatches(&rec, &play, 1, 1, 1), (0, None));
        assert_eq!(bit_mismatches(&rec, &play, 0, 1, 3), (3, Some(0)));
    }

    #[test]
    fn gate_relative_drift_compares_equal_offsets_not_equal_indices() {
        let mut state = zeroed_state();
        let rec_gate = 3usize;
        let play_gate = 5usize;
        for offset in 0..6 {
            let coord = [10.0 + offset as f32, 20.0, 30.0 + offset as f32];
            state.rec_coords[rec_gate + offset] = coord;
            state.play_coords[play_gate + offset] = coord;
        }
        assert!(!compute_drift(&state, 11).is_zero());
        assert!(
            compute_gate_relative_drift(&state, rec_gate as u32, play_gate as u32, 6).is_zero()
        );

        state.play_coords[play_gate + 4][1] += 0.25;
        let d = compute_gate_relative_drift(&state, rec_gate as u32, play_gate as u32, 6);
        assert_eq!(d.max_drift_y, 0.25);
        assert_eq!(d.max_drift_frame_y, rec_gate + 4);
    }

    #[test]
    fn movement_zero_with_single_coord() {
        let coords = [[1.0, 2.0, 3.0]];
        let (dx, dy, dz) = compute_movement(&coords, 1);
        assert_eq!(dx, 0.0);
        assert_eq!(dy, 0.0);
        assert_eq!(dz, 0.0);
    }

    #[test]
    fn movement_zero_with_empty() {
        let coords: &[[f32; 3]] = &[];
        let (dx, dy, dz) = compute_movement(coords, 0);
        assert_eq!(dx, 0.0);
        assert_eq!(dy, 0.0);
        assert_eq!(dz, 0.0);
    }

    #[test]
    fn movement_measures_from_first_coord() {
        let coords = [[0.0, 0.0, 0.0], [5.0, 3.0, 10.0], [2.0, 1.0, 20.0]];
        let (dx, dy, dz) = compute_movement(&coords, 3);
        assert_eq!(dx, 5.0);
        assert_eq!(dy, 3.0);
        assert_eq!(dz, 20.0);
    }

    #[test]
    fn transitions_empty() {
        assert_eq!(count_transitions(&[], 0), 0);
    }

    #[test]
    fn transitions_single() {
        assert_eq!(count_transitions(&[0x01], 1), 0);
    }

    #[test]
    fn transitions_no_change() {
        assert_eq!(count_transitions(&[0x01, 0x01, 0x01], 3), 0);
    }

    #[test]
    fn transitions_every_tick() {
        assert_eq!(count_transitions(&[0, 1, 0, 1], 4), 3);
    }

    #[test]
    fn transitions_typical_lr() {
        let log = [0x01, 0x01, 0x01, 0x02, 0x02, 0x02];
        assert_eq!(count_transitions(&log, 6), 1);
    }

    #[test]
    fn first_input_none() {
        assert_eq!(first_input_tick(&[0, 0, 0], 3), -1);
    }

    #[test]
    fn first_input_empty() {
        assert_eq!(first_input_tick(&[], 0), -1);
    }

    #[test]
    fn first_input_immediate() {
        assert_eq!(first_input_tick(&[0x01, 0, 0], 3), 0);
    }

    #[test]
    fn first_input_delayed() {
        assert_eq!(first_input_tick(&[0, 0, 0, 0x04, 0x04], 5), 3);
    }
}
