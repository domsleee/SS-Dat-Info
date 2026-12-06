pub const TAS_CHARACTER_UNKNOWN: u32 = 0;
pub const TAS_CHARACTER_KEITH: u32 = 1;
pub const TAS_CHARACTER_VINCENT: u32 = 2;
pub const TAS_CHARACTER_AKIKO: u32 = 3;
pub const TAS_CHARACTER_KARL: u32 = 4;
pub const TAS_CHARACTER_MIKE: u32 = 5;
pub const TAS_CHARACTER_ULRIKA: u32 = 6;
pub const TAS_CHARACTER_OTHER: u32 = 7;

pub fn character_id_from_name(name: &str) -> u32 {
    let name = name.trim();
    if name.is_empty() || name.eq_ignore_ascii_case("unknown") {
        return TAS_CHARACTER_UNKNOWN;
    }
    for id in TAS_CHARACTER_KEITH..=TAS_CHARACTER_OTHER {
        if character_name(id).eq_ignore_ascii_case(name) {
            return id;
        }
    }
    TAS_CHARACTER_OTHER
}

pub fn character_name(id: u32) -> &'static str {
    match id {
        TAS_CHARACTER_KEITH => "Keith",
        TAS_CHARACTER_VINCENT => "Vincent",
        TAS_CHARACTER_AKIKO => "Akiko",
        TAS_CHARACTER_KARL => "Karl",
        TAS_CHARACTER_MIKE => "Mike",
        TAS_CHARACTER_ULRIKA => "Ulrika",
        TAS_CHARACTER_OTHER => "other",
        _ => "unknown",
    }
}

pub const TAS_STANCE_REGULAR: u32 = 0;
pub const TAS_STANCE_GOOFY: u32 = 1;

pub fn stance_name(stance: u32) -> &'static str {
    match stance {
        TAS_STANCE_REGULAR => "regular",
        TAS_STANCE_GOOFY => "goofy",
        _ => "unknown",
    }
}

pub fn rider_label(character: u32, stance: u32) -> Option<String> {
    if character == TAS_CHARACTER_UNKNOWN {
        return None;
    }
    let mut label = character_name(character).to_string();
    if stance != u32::MAX {
        label.push_str(" · ");
        label.push_str(stance_name(stance));
    }
    Some(label)
}

pub fn rider_mismatch_advice(
    loaded_rider: Option<&str>,
    live_rider: Option<&str>,
) -> Option<String> {
    let want = loaded_rider?;
    let have = live_rider?;
    fn split(label: &str) -> (&str, Option<&str>) {
        let mut parts = label.splitn(2, " · ");
        let character = parts.next().unwrap_or(label);
        (
            character,
            parts
                .next()
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown")),
        )
    }
    let (want_char, want_stance) = split(want);
    let (have_char, have_stance) = split(have);
    if want_char.eq_ignore_ascii_case("unknown") || have_char.eq_ignore_ascii_case("unknown") {
        return None;
    }
    let screen = if want_char != have_char {
        "Select Character (and Select Board for the stance)"
    } else {
        match (want_stance, have_stance) {
            (Some(a), Some(b)) if a != b => "Select Board (Stance)",
            _ => return None,
        }
    };
    Some(format!(
        "this take was recorded as {} but the rider is {}: the physics differ, it will not \
         line up. Return to the menu, set it on the {} screen and re-enter the track - a \
         restart does not change it",
        want, have, screen
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rider_stamp_distinguishes_characters_and_stances() {
        assert_eq!(
            rider_label(TAS_CHARACTER_VINCENT, TAS_STANCE_REGULAR).as_deref(),
            Some("Vincent · regular")
        );
        assert_eq!(
            rider_label(TAS_CHARACTER_KEITH, TAS_STANCE_GOOFY).as_deref(),
            Some("Keith · goofy")
        );
        assert_ne!(
            rider_label(TAS_CHARACTER_KEITH, 0),
            rider_label(TAS_CHARACTER_VINCENT, 0)
        );
        assert_ne!(
            rider_label(TAS_CHARACTER_KEITH, 0),
            rider_label(TAS_CHARACTER_KEITH, 1)
        );
        assert_eq!(
            rider_label(TAS_CHARACTER_KEITH, u32::MAX).as_deref(),
            Some("Keith")
        );
        assert_eq!(rider_label(TAS_CHARACTER_UNKNOWN, 0), None);
        assert_eq!(
            rider_label(TAS_CHARACTER_OTHER, 0).as_deref(),
            Some("other · regular")
        );
        assert_eq!(
            rider_label(TAS_CHARACTER_KEITH, 7).as_deref(),
            Some("Keith · unknown")
        );
        assert_eq!(character_name(TAS_CHARACTER_ULRIKA), "Ulrika");
        assert_eq!(character_name(99), "unknown");
        assert_eq!(character_id_from_name("vincent"), TAS_CHARACTER_VINCENT);
        assert_eq!(character_id_from_name("Nobody"), TAS_CHARACTER_OTHER);
        assert_eq!(character_id_from_name(""), TAS_CHARACTER_UNKNOWN);
    }

    #[test]
    fn rider_mismatch_advice_names_the_menu_screen() {
        let stance = rider_mismatch_advice(Some("Keith · goofy"), Some("Keith · regular")).unwrap();
        assert!(
            stance.contains("Keith · goofy") && stance.contains("Keith · regular"),
            "{}",
            stance
        );
        assert!(
            stance.contains("Select Board (Stance)") && !stance.contains("Select Character"),
            "{}",
            stance
        );
        assert!(stance.contains("restart does not change it"), "{}", stance);
        let character =
            rider_mismatch_advice(Some("Keith · regular"), Some("Vincent · regular")).unwrap();
        assert!(character.contains("Select Character"), "{}", character);
        assert_eq!(
            rider_mismatch_advice(Some("Keith · goofy"), Some("Keith · goofy")),
            None
        );
        assert_eq!(
            rider_mismatch_advice(Some("Keith"), Some("Keith · regular")),
            None
        );
        assert_eq!(
            rider_mismatch_advice(Some("Keith · regular"), Some("Keith")),
            None
        );
        assert_eq!(rider_mismatch_advice(Some("Keith"), Some("Keith")), None);
        let no_stance = rider_mismatch_advice(Some("Keith"), Some("Vincent · regular")).unwrap();
        assert!(no_stance.contains("Select Character"), "{}", no_stance);
        assert_eq!(rider_mismatch_advice(Some("Keith · goofy"), None), None);
        assert_eq!(rider_mismatch_advice(None, Some("Keith · goofy")), None);
        assert_eq!(
            rider_mismatch_advice(Some("Keith · unknown"), Some("Keith · regular")),
            None
        );
        assert_eq!(
            rider_mismatch_advice(Some("Keith · regular"), Some("Keith · unknown")),
            None
        );
        assert_eq!(character_id_from_name("unknown"), TAS_CHARACTER_UNKNOWN);
        assert_eq!(character_id_from_name("Unknown"), TAS_CHARACTER_UNKNOWN);
    }
}
