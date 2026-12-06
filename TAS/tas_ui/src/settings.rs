use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub show_pico_panel: bool,
    pub show_history: bool,
    pub show_config: bool,
    pub show_log: bool,

    pub playback_speed: f32,
    pub cont_catchup_speed: f32,

    pub history_cap: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            show_pico_panel: false,
            show_history: false,
            show_config: false,
            show_log: false,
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
    if !new.exists() && old.exists() {
        let _ = std::fs::rename(&old, &new);
    }
    new
}

impl Settings {
    pub fn load() -> Self {
        let path = settings_path();
        match std::fs::read_to_string(&path) {
            Ok(json) => serde_json::from_str(&json).unwrap_or_default(),
            Err(_) => Self::default(),
        }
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
