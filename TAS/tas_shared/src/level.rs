pub const CODES: [&str; 10] = ["FE", "FM", "FH", "AE", "AM", "AH", "VE", "VM", "VH", "PE"];

pub fn code_from_id(level_id: u32) -> Option<&'static str> {
    CODES.get(level_id as usize).copied()
}

pub fn code_from_recording_name(path: &str) -> Option<&'static str> {
    let stem = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let head = stem.split(['-', '_', '.']).next().unwrap_or("");
    CODES.iter().find(|c| c.eq_ignore_ascii_case(head)).copied()
}

pub fn check_recording_matches_live(
    recording_path: &str,
    live_level_id: u32,
) -> Result<(), String> {
    let (Some(want), Some(live)) = (
        code_from_recording_name(recording_path),
        code_from_id(live_level_id),
    ) else {
        return Ok(());
    };
    if want == live {
        Ok(())
    } else {
        Err(format!(
            "recording is for track {} but the game is on {} (level_id={}): \
                 navigate to {} first.",
            want, live, live_level_id, want
        ))
    }
}

#[cfg(test)]
mod level_tests {
    use super::*;

    #[test]
    fn id_maps_to_code_and_unknown_is_none() {
        assert_eq!(code_from_id(0), Some("FE"));
        assert_eq!(code_from_id(8), Some("VH"));
        assert_eq!(code_from_id(9), Some("PE"), "practice is a level now");
        assert_eq!(code_from_id(u32::MAX), None);
        assert_eq!(code_from_id(10), None);
    }

    #[test]
    fn recording_name_declares_its_track() {
        assert_eq!(code_from_recording_name("FE-tremendous.tasrec"), Some("FE"));
        assert_eq!(
            code_from_recording_name("TAS/recordings/FE-10065.tasrec"),
            Some("FE")
        );
        assert_eq!(code_from_recording_name(r"C:\x\VH_run.tasrec"), Some("VH"));
        assert_eq!(code_from_recording_name("scratch.tasrec"), None);
    }

    #[test]
    fn mismatch_is_rejected_and_unknown_is_allowed() {
        let err = check_recording_matches_live("FE-tremendous.tasrec", 4).unwrap_err();
        assert!(err.contains("FE"), "{}", err);
        assert!(err.contains("AM"), "{}", err);

        assert!(check_recording_matches_live("FE-tremendous.tasrec", 0).is_ok());
        assert!(check_recording_matches_live("FE-tremendous.tasrec", u32::MAX).is_ok());
        assert!(check_recording_matches_live("scratch.tasrec", 0).is_ok());
    }
}
