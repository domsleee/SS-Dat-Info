pub fn resolved_level_code(state: &tas_shared::TasSharedState) -> Option<&'static str> {
    tas_shared::resolved_level_id(state).and_then(tas_shared::level::code_from_id)
}

pub fn level_for_save<'a>(live: Option<&'a str>, last_known: Option<&'a str>) -> Option<&'a str> {
    live.or(last_known)
}

pub fn race_centiseconds(rec_coords: &[[f32; 3]], recorded_count: u32) -> Option<u32> {
    let gate = tas_shared::align::detect_first_moving(rec_coords, recorded_count)?;
    Some(recorded_count.saturating_sub(gate))
}

pub fn default_recording_name(level: Option<&str>, race_cs: Option<u32>) -> String {
    match (level, race_cs) {
        (Some(code), Some(cs)) => format!("{}-{}.tasrec", code, cs),
        (None, Some(cs)) => format!("{}.tasrec", cs),
        _ => format!("{}.tasrec", chrono::Local::now().format("%Y-%m-%d_%H%M%S")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn race_centiseconds_measures_from_gate() {
        let mut coords = vec![[1.0f32, 2.0, 3.0]; 100];
        for c in coords.iter_mut().skip(3) {
            c[0] = 9.0;
        }
        assert_eq!(race_centiseconds(&coords, 100), Some(97));
    }

    #[test]
    fn race_centiseconds_none_when_unmoved() {
        let coords = vec![[1.0f32, 2.0, 3.0]; 50];
        assert_eq!(race_centiseconds(&coords, 50), None);
    }

    #[test]
    fn default_name_formats_level_and_time() {
        assert_eq!(
            default_recording_name(Some("FE"), Some(5876)),
            "FE-5876.tasrec"
        );
    }

    #[test]
    fn save_level_survives_the_post_run_dialog() {
        assert_eq!(level_for_save(None, Some("FM")), Some("FM"));
        assert_eq!(
            default_recording_name(level_for_save(None, Some("FM")), Some(5876)),
            "FM-5876.tasrec"
        );
    }

    #[test]
    fn save_level_prefers_live_when_known() {
        assert_eq!(level_for_save(Some("VH"), Some("FE")), Some("VH"));
        assert_eq!(level_for_save(Some("VH"), None), Some("VH"));
    }

    #[test]
    fn save_level_unknown_degrades_to_time_only() {
        assert_eq!(level_for_save(None, None), None);
        assert_eq!(
            default_recording_name(level_for_save(None, None), Some(5876)),
            "5876.tasrec"
        );
    }

    #[test]
    fn default_name_falls_back_to_timestamp() {
        let n = default_recording_name(None, None);
        assert!(n.ends_with(".tasrec"));
        assert!(n.contains('-') || n.contains('_'));
    }
}
