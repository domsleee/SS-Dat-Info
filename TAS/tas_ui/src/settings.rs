use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub show_history: bool,
    pub show_config: bool,
    pub show_log: bool,
    pub compact_layout: bool,
    pub log_show_dll: bool,

    pub playback_speed: f32,
    pub cont_catchup_speed: f32,

    pub history_cap: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            show_history: true,
            show_config: false,
            show_log: false,
            compact_layout: false,
            log_show_dll: false,
            playback_speed: 1.0,
            cont_catchup_speed: 256.0,
            history_cap: 500,
        }
    }
}

fn settings_path() -> PathBuf {
    if let Some(root) = std::env::var_os("SSB_INTERFACE_DATA_DIR") {
        return PathBuf::from(root).join("ssb_interface_settings.json");
    }
    let exe = std::env::current_exe().unwrap_or_default();
    renamed(
        exe.with_file_name("ssb_inspect_settings.json"),
        exe.with_file_name("ssb_interface_settings.json"),
    )
}

fn renamed(old: PathBuf, new: PathBuf) -> PathBuf {
    if !new.exists() && old.exists() && std::fs::rename(&old, &new).is_err() {
        return old;
    }
    new
}

fn sanitize_catchup_speed(speed: f32) -> f32 {
    if speed.is_finite() {
        speed.clamp(1.0, 1024.0)
    } else {
        Settings::default().cont_catchup_speed
    }
}

impl Settings {
    pub fn load() -> Self {
        let path = settings_path();
        let mut settings: Self = match std::fs::read_to_string(&path) {
            Ok(json) => serde_json::from_str(&json).unwrap_or_default(),
            Err(_) => Self::default(),
        };
        settings.sanitize();
        settings
    }

    pub fn sanitize(&mut self) {
        self.cont_catchup_speed = sanitize_catchup_speed(self.cont_catchup_speed);
        self.playback_speed =
            crate::transport_runtime::normalize_playback_speed(self.playback_speed);
        self.history_cap = self.history_cap.max(1);
    }

    pub fn save(&self) {
        let path = settings_path();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = tas_codec::save_atomic(&path, json.as_bytes());
        }
    }
}

pub fn data_root_dir() -> PathBuf {
    if let Some(over) = std::env::var_os("SSB_INTERFACE_DATA_DIR") {
        return PathBuf::from(over);
    }
    if let Some(dir) = game_data_root_from_exe() {
        return dir;
    }
    let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default());
    renamed(home.join(".ssb-inspector"), home.join(".ssb-interface"))
}

fn game_data_root_from_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe_dir = exe.parent()?;
    let parent = exe_dir.parent()?;
    if parent
        .file_name()?
        .to_str()?
        .eq_ignore_ascii_case("Display_Config_Resources")
    {
        Some(exe_dir.join("data"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renamed_moves_old_when_new_is_missing_and_keeps_new_when_both_exist() {
        let root = std::env::temp_dir().join(format!("ssb_settings_mig_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let old = root.join("old.json");
        let new = root.join("new.json");
        std::fs::write(&old, "old").unwrap();
        let chosen = renamed(old.clone(), new.clone());
        assert_eq!(chosen, new);
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "old");
        assert!(!old.exists());

        std::fs::write(&old, "legacy").unwrap();
        std::fs::write(&new, "current").unwrap();
        let chosen = renamed(old.clone(), new.clone());
        assert_eq!(chosen, new);
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "current");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn renamed_falls_back_to_old_when_rename_fails() {
        let root =
            std::env::temp_dir().join(format!("ssb_settings_mig_fail_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let old = root.join("old.json");
        std::fs::write(&old, "keep").unwrap();
        let impossible_new = root.join("missing_parent").join("new.json");
        let chosen = renamed(old.clone(), impossible_new);
        assert_eq!(chosen, old);
        assert!(old.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sanitize_clamps_invalid_speeds_and_cap() {
        let mut s = Settings {
            playback_speed: -5.0,
            cont_catchup_speed: 0.0,
            history_cap: 0,
            ..Default::default()
        };
        s.sanitize();
        assert_eq!(s.playback_speed, 1.0);
        assert_eq!(s.cont_catchup_speed, 1.0);
        assert_eq!(s.history_cap, 1);

        s.cont_catchup_speed = f32::NAN;
        s.sanitize();
        assert_eq!(s.cont_catchup_speed, 256.0);

        s.cont_catchup_speed = 9999.0;
        s.sanitize();
        assert_eq!(s.cont_catchup_speed, 1024.0);
    }
}
