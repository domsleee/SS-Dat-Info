use super::file::RecordingMetadata;
use super::{IdentityStamps, RecordingFile};
use crate::ui_log::UiLog;
use std::path::PathBuf;
use tas_shared::TasSharedState;

pub fn recordings_dir() -> PathBuf {
    let dir = crate::settings::data_root_dir().join("recordings");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn recordings_dir_for_level(level: Option<&str>) -> PathBuf {
    match level {
        Some(code) => {
            let dir = recordings_dir().join(code);
            let _ = std::fs::create_dir_all(&dir);
            dir
        }
        None => recordings_dir(),
    }
}

fn load_dir_for_level(level: Option<&str>) -> PathBuf {
    if let Some(code) = level {
        let dir = recordings_dir().join(code);
        let has_recs = std::fs::read_dir(&dir)
            .map(|entries| {
                entries.flatten().any(|e| {
                    e.path()
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("tasrec"))
                })
            })
            .unwrap_or(false);
        if has_recs {
            return dir;
        }
    }
    recordings_dir()
}

pub fn pick_save_path(level: Option<&str>, default_name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Save TAS Recording")
        .set_directory(recordings_dir_for_level(level))
        .set_file_name(default_name)
        .add_filter("TAS Recording", &["tasrec"])
        .save_file()
}

pub fn save_dialog(
    host: &dyn crate::host::Host,
    state: &TasSharedState,
    log: &mut UiLog,
    level: Option<&str>,
    identity: Option<&IdentityStamps>,
) -> Option<PathBuf> {
    let race_cs = crate::level::race_centiseconds(&state.rec_coords, state.recorded_count);
    let default_name = crate::level::default_recording_name(level, race_cs);
    if let Some(path) = host.pick_save_path(level, &default_name) {
        match RecordingFile::save(state, &path, identity) {
            Ok(()) => {
                log.push(format!("Saved recording to {}", path.display()));
                return Some(path);
            }
            Err(e) => {
                log.push(format!("Save error: {}", e));
            }
        }
    }
    None
}

pub fn pick_recording_path(level_id: u32) -> Option<PathBuf> {
    let level = tas_shared::level::code_from_id(level_id);
    rfd::FileDialog::new()
        .set_title("Load TAS Recording")
        .set_directory(load_dir_for_level(level))
        .add_filter("TAS Recording", &["tasrec"])
        .pick_file()
}

pub fn load_recording_path(
    state: &mut TasSharedState,
    log: &mut UiLog,
    path: &std::path::Path,
) -> Option<RecordingMetadata> {
    match RecordingFile::load(state, path) {
        Ok(meta) => {
            let live_physics =
                tas_shared::physics_mode_label(state.renderer_id, state.fpu_control_word);
            let (rider_character, rider_stance) = tas_shared::rider_pair(state);
            let live_rider = tas_shared::rider_label(rider_character, rider_stance);
            warn_identity_mismatch(
                log,
                (meta.physics_label().as_deref(), live_physics.as_deref()),
                (meta.rider_label().as_deref(), live_rider.as_deref()),
            );
            log.push(format!(
                "Loaded {} ticks from {}",
                meta.recorded_count,
                path.display()
            ));
            Some(meta)
        }
        Err(e) => {
            log.push(format!("Load error: {}", e));
            None
        }
    }
}

pub fn warn_identity_mismatch(
    log: &mut UiLog,
    physics: (Option<&str>, Option<&str>),
    rider: (Option<&str>, Option<&str>),
) {
    if let (Some(take), Some(live)) = physics {
        if take != live {
            log.push(format!(
                "WARNING: this take was recorded under {take} but the game is running {live}: \
                 the physics round differently, a replay will not be bit-exact"
            ));
        }
    }
    if let (Some(take), Some(live)) = rider {
        if take != live {
            log.push(format!(
                "WARNING: this take was recorded as {take} but the rider is {live}: \
                 a different character or stance has different physics, a replay will not \
                 line up"
            ));
        }
    }
}
