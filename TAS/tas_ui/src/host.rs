use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(crate) trait Host {
    fn now(&self) -> Instant;
    fn wait(&self, d: Duration);
    fn key_is_down(&self, vk: i32) -> bool;
    fn uses_latched_global_keys(&self) -> bool {
        false
    }
    fn take_latched_global_keys(&self) -> u8 {
        0
    }
    fn game_pid(&self) -> Option<u32>;
    fn foreground_pid(&self) -> Option<u32>;
    fn pick_load_path(&self, level_id: u32) -> Option<PathBuf>;
    fn pick_save_path(&self, level: Option<&str>, default_name: &str) -> Option<PathBuf>;
    fn open_file(&self, path: &Path);
    fn open_folder(&self, path: &Path) -> Result<(), String>;
    fn diagnostics_dir(&self) -> PathBuf;
}

pub(crate) struct RealHost;

impl Host for RealHost {
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn wait(&self, d: Duration) {
        std::thread::sleep(d);
    }
    fn key_is_down(&self, vk: i32) -> bool {
        crate::win32::key_is_down(vk)
    }
    fn uses_latched_global_keys(&self) -> bool {
        true
    }
    fn take_latched_global_keys(&self) -> u8 {
        crate::win32::take_latched_global_key_edges()
    }
    fn game_pid(&self) -> Option<u32> {
        crate::win32::find_supreme_pid()
    }
    fn foreground_pid(&self) -> Option<u32> {
        crate::win32::foreground_window_pid()
    }
    fn pick_load_path(&self, level_id: u32) -> Option<PathBuf> {
        crate::recording::pick_recording_path(level_id)
    }
    fn pick_save_path(&self, level: Option<&str>, default_name: &str) -> Option<PathBuf> {
        crate::recording::pick_save_path(level, default_name)
    }
    fn open_file(&self, path: &Path) {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd")
            .arg("/C")
            .arg("start")
            .arg("")
            .arg(path)
            .creation_flags(0x0800_0000)
            .spawn();
    }
    fn open_folder(&self, path: &Path) -> Result<(), String> {
        std::process::Command::new("explorer")
            .arg(path)
            .spawn()
            .map_err(|e| format!("failed to launch explorer: {}", e))?;
        Ok(())
    }
    fn diagnostics_dir(&self) -> PathBuf {
        crate::settings::data_root_dir().join("diagnostics")
    }
}
