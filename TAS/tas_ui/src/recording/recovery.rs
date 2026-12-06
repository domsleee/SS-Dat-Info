use super::{
    completed_session_label, IdentityStamps, RecordingFile, RecordingSessionKind, RecordingSnapshot,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const RECOVERY_DEBOUNCE_EARLY_MS: u64 = 1_500;
const RECOVERY_DEBOUNCE_MID_MS: u64 = 5_000;
const RECOVERY_DEBOUNCE_LATE_MS: u64 = 10_000;
const RECOVERY_PHASE_MID_TICKS: u32 = 12_000;
const RECOVERY_PHASE_LATE_TICKS: u32 = 48_000;
const DEFAULT_RECOVERY_DEBOUNCE_MS: u64 = RECOVERY_DEBOUNCE_EARLY_MS;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoverySessionContext {
    pub kind: RecordingSessionKind,
    pub start_tick: u32,
    pub end_tick: u32,
    pub label: String,
    #[serde(default)]
    pub level: Option<String>,
    #[serde(flatten)]
    pub stamps: IdentityStamps,
}

impl RecoverySessionContext {
    pub fn from_ticks(kind: RecordingSessionKind, start_tick: u32, end_tick: u32) -> Option<Self> {
        let label = completed_session_label(kind, start_tick, end_tick)?;
        Some(Self {
            kind,
            start_tick,
            end_tick,
            label,
            level: None,
            stamps: IdentityStamps::default(),
        })
    }

    pub fn rider_label(&self) -> Option<String> {
        tas_shared::rider_label(
            self.stamps
                .rider_character
                .unwrap_or(tas_shared::TAS_CHARACTER_UNKNOWN),
            self.stamps.rider_stance.unwrap_or(u32::MAX),
        )
    }

    pub fn physics_label(&self) -> Option<String> {
        tas_shared::physics_mode_label(
            self.stamps
                .renderer_id
                .unwrap_or(tas_shared::TAS_RENDERER_UNKNOWN),
            self.stamps.fpu_control_word.unwrap_or(0),
        )
    }

    pub fn with_level(mut self, level: Option<&str>) -> Self {
        self.level = level.map(str::to_string);
        self
    }
}

pub struct RecoveryCheckpoint {
    pub session: RecoverySessionContext,
    pub snapshot: RecordingSnapshot,
}

pub struct RecoveryStore {
    root: PathBuf,
    metadata_path: PathBuf,
    recording_path: PathBuf,
    last_recorded_count: u32,
    last_write_at: Option<Instant>,
    debounce: Duration,
}

impl RecoveryStore {
    pub fn new() -> Result<Self, String> {
        let root = crate::settings::data_root_dir().join("recovery");
        Self::new_with(root, Duration::from_millis(DEFAULT_RECOVERY_DEBOUNCE_MS))
    }

    pub(crate) fn new_with(root: PathBuf, debounce: Duration) -> Result<Self, String> {
        std::fs::create_dir_all(&root)
            .map_err(|e| format!("failed to create recovery dir {}: {}", root.display(), e))?;

        Ok(Self {
            metadata_path: root.join("recovery_checkpoint.json"),
            recording_path: root.join("recovery_checkpoint.tasrec"),
            root,
            last_recorded_count: 0,
            last_write_at: None,
            debounce,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn effective_debounce(&self, recorded_count: u32) -> Duration {
        if self.debounce.is_zero() {
            return Duration::ZERO;
        }
        let ms = match recorded_count {
            0..RECOVERY_PHASE_MID_TICKS => RECOVERY_DEBOUNCE_EARLY_MS,
            RECOVERY_PHASE_MID_TICKS..RECOVERY_PHASE_LATE_TICKS => RECOVERY_DEBOUNCE_MID_MS,
            _ => RECOVERY_DEBOUNCE_LATE_MS,
        };
        Duration::from_millis(ms)
    }

    pub fn begin_session(&mut self) {
        self.last_recorded_count = 0;
        self.last_write_at = None;
    }

    pub fn should_checkpoint(&self, recorded_count: u32, force: bool) -> bool {
        if recorded_count == 0 {
            return false;
        }
        if force {
            return true;
        }
        if recorded_count <= self.last_recorded_count {
            return false;
        }
        if let Some(last_write_at) = self.last_write_at {
            if last_write_at.elapsed() < self.effective_debounce(recorded_count) {
                return false;
            }
        }
        true
    }

    pub fn take_write_job(
        &mut self,
        snapshot: &RecordingSnapshot,
        session: &RecoverySessionContext,
        force: bool,
    ) -> Option<RecoveryWriteJob> {
        if !self.should_checkpoint(snapshot.recorded_count, force) {
            return None;
        }
        self.last_recorded_count = snapshot.recorded_count;
        self.last_write_at = Some(Instant::now());
        Some(RecoveryWriteJob {
            snapshot: snapshot.clone(),
            session: session.clone(),
            recording_path: self.recording_path.clone(),
        })
    }
}

pub struct RecoveryWriteJob {
    snapshot: RecordingSnapshot,
    session: RecoverySessionContext,
    recording_path: PathBuf,
}

impl RecoveryWriteJob {
    pub fn write(self) -> Result<(), String> {
        if self.session.end_tick != self.snapshot.recorded_count
            || self.session.start_tick >= self.session.end_tick
        {
            return Err("Recovery session does not match its recording".into());
        }
        let mut state = tas_shared::zeroed_boxed();
        self.snapshot.restore_to(&mut state);
        let identity = self.session.stamps.clone();
        let bytes = RecordingFile::encode(&state, Some(&identity), Some(self.session))?;
        tas_codec::save_atomic(&self.recording_path, &bytes)
    }
}

pub struct RecoveryWriter {
    inner: Result<crate::worker::CoalescingWriter<RecoveryWriteJob>, String>,
    spawn_error_reported: std::sync::atomic::AtomicBool,
}

impl RecoveryWriter {
    pub fn new() -> Self {
        Self {
            inner: crate::worker::CoalescingWriter::spawn("recovery", RecoveryWriteJob::write),
            spawn_error_reported: std::sync::atomic::AtomicBool::new(false),
        }
    }
    pub fn submit(&self, job: RecoveryWriteJob) -> bool {
        self.inner.as_ref().is_ok_and(|writer| writer.submit(job))
    }
    pub fn flush(&self) -> Result<(), String> {
        self.inner.as_ref().map_err(Clone::clone)?.flush()
    }
    pub fn take_errors(&self) -> Vec<String> {
        match &self.inner {
            Ok(writer) => writer.take_errors(),
            Err(error) => {
                if !self
                    .spawn_error_reported
                    .swap(true, std::sync::atomic::Ordering::AcqRel)
                {
                    vec![error.clone()]
                } else {
                    Vec::new()
                }
            }
        }
    }
}

impl RecoveryStore {
    pub fn load_pending(&self) -> Result<Option<RecoveryCheckpoint>, String> {
        if !self.recording_path.exists() {
            if !self.metadata_path.exists() {
                return Ok(None);
            }
            remove_if_exists(&self.metadata_path)?;
            return Err(
                "Recovery metadata from an older build had no recording beside it; removed".into(),
            );
        }
        let data = tas_codec::read_bounded(&self.recording_path)?;
        let mut state = tas_shared::zeroed_boxed();
        let meta = RecordingFile::load_bytes(&mut state, &data)?;
        if state.recorded_count == 0 {
            return Ok(None);
        }
        let session = match meta.recovery_session {
            Some(session) => {
                if session.end_tick != state.recorded_count
                    || session.start_tick >= session.end_tick
                {
                    return Err("Recovery session does not match its recording".into());
                }
                session
            }
            None => {
                let mut session = RecoverySessionContext::from_ticks(
                    RecordingSessionKind::Rec,
                    0,
                    state.recorded_count,
                )
                .ok_or("Empty recovery recording")?;
                session.label = "Recovered recording (legacy session unknown)".into();
                session.stamps = IdentityStamps {
                    input_model: None,
                    trajectory_ticks: None,
                    ..IdentityStamps::from_metadata(&meta)
                };
                session
            }
        };
        Ok(Some(RecoveryCheckpoint {
            session,
            snapshot: RecordingSnapshot::from_state(&state),
        }))
    }

    pub fn retry_failed_write(&mut self) {
        self.last_recorded_count = 0;
        self.last_write_at = None;
    }

    pub fn clear_pending(&mut self) -> Result<(), String> {
        remove_if_exists(&self.metadata_path)?;
        remove_if_exists(&self.recording_path)?;
        self.last_recorded_count = 0;
        self.last_write_at = None;
        Ok(())
    }
}

fn remove_if_exists(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    std::fs::remove_file(path).map_err(|e| format!("failed to remove {}: {}", path.display(), e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::test_support::*;
    use crate::recording::RecordingHistory;
    use tas_shared::TasSharedState;

    fn persist_checkpoint(
        store: &mut RecoveryStore,
        state: &TasSharedState,
        session: &RecoverySessionContext,
        force: bool,
    ) -> Result<bool, String> {
        let snapshot = RecordingSnapshot::from_state(state);
        let Some(job) = store.take_write_job(&snapshot, session, force) else {
            return Ok(false);
        };
        job.write()?;
        Ok(true)
    }

    #[test]
    fn a_flat_checkpoint_session_still_deserializes() {
        let json = r#"{"kind":"Rec","start_tick":0,"end_tick":406,"label":"Recorded 0:04.06",
            "level":"FE","fpu_control_word":639,"renderer_id":3,"rider_character":1,
            "rider_stance":0,"input_model":1}"#;
        let session: RecoverySessionContext = serde_json::from_str(json).unwrap();
        assert_eq!(session.level.as_deref(), Some("FE"));
        assert_eq!(
            session.stamps,
            IdentityStamps {
                renderer_id: Some(3),
                fpu_control_word: Some(0x027F),
                rider_character: Some(1),
                rider_stance: Some(0),
                input_model: Some(1),
                trajectory_ticks: None,
            }
        );
        let bare: RecoverySessionContext = serde_json::from_str(
            r#"{"kind":"Continue","start_tick":10,"end_tick":20,"label":"x"}"#,
        )
        .unwrap();
        assert_eq!(bare.stamps, IdentityStamps::default());
        let written = serde_json::to_value(&session).unwrap();
        assert_eq!(written["fpu_control_word"], 639);
        assert_eq!(written["rider_character"], 1);
    }

    #[test]
    fn recovery_store_persists_and_loads_checkpoint() {
        let root = unique_temp_root("tas_ui_recovery_store_roundtrip");
        let mut store = RecoveryStore::new_with(root.clone(), Duration::ZERO).unwrap();
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 5;
        for i in 0..5 {
            state.input_log[i] = (i as u8) + 1;
            state.rec_coords[i] = [i as f32, 0.0, i as f32 * 1.5];
        }
        let session = RecoverySessionContext::from_ticks(RecordingSessionKind::Rec, 0, 5).unwrap();

        assert!(persist_checkpoint(&mut store, &state, &session, true).unwrap());
        let pending = store.load_pending().unwrap().expect("expected checkpoint");
        assert_eq!(pending.snapshot.recorded_count, 5);
        assert_eq!(pending.session.label, "Recorded 0:00.05");

        store.clear_pending().unwrap();
        assert!(store.load_pending().unwrap().is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn recovery_ignores_unbound_legacy_sidecar_and_recovers_first_recording() {
        let root = unique_temp_root("recovery_legacy_pair");
        let store = RecoveryStore::new_with(root.clone(), Duration::ZERO).unwrap();
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 2;
        state.input_log[0] = 8;
        RecordingFile::save(&state, &store.recording_path, None).unwrap();
        for sidecar in [None, Some(r#"{"session":{"level":"FE"}}"#)] {
            if let Some(json) = sidecar {
                std::fs::write(&store.metadata_path, json).unwrap();
            }
            let loaded = store.load_pending().unwrap().unwrap();
            assert_eq!(loaded.snapshot.input_log[0], 8);
            assert_eq!(loaded.session.level, None);
            assert!(loaded.session.label.contains("legacy session unknown"));
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(windows)]
    #[test]
    fn failed_checkpoint_publish_preserves_old_complete_session() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = unique_temp_root("recovery_failed_publish");
        let mut store = RecoveryStore::new_with(root.clone(), Duration::ZERO).unwrap();
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 2;
        state.input_log[0] = 1;
        let old = RecoverySessionContext::from_ticks(RecordingSessionKind::Rec, 0, 2)
            .unwrap()
            .with_level(Some("FE"));
        persist_checkpoint(&mut store, &state, &old, true).unwrap();
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&store.recording_path)
            .unwrap();
        state.input_log[0] = 8;
        let new = RecoverySessionContext::from_ticks(RecordingSessionKind::Rec, 0, 2)
            .unwrap()
            .with_level(Some("AM"));
        let writer = RecoveryWriter::new();
        assert!(writer.submit(
            store
                .take_write_job(&RecordingSnapshot::from_state(&state), &new, true)
                .unwrap()
        ));
        assert!(writer.flush().is_err());
        assert!(!writer.take_errors().is_empty());
        drop(lock);
        let loaded = store.load_pending().unwrap().unwrap();
        assert_eq!(loaded.snapshot.input_log[0], 1);
        assert_eq!(loaded.session.level.as_deref(), Some("FE"));
        store.retry_failed_write();
        persist_checkpoint(&mut store, &state, &new, false).unwrap();
        let loaded = store.load_pending().unwrap().unwrap();
        assert_eq!(loaded.snapshot.input_log[0], 8);
        assert_eq!(loaded.session.level.as_deref(), Some("AM"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn recovery_debounce_grows_with_length() {
        let prod = RecoveryStore::new_with(
            unique_temp_root("tas_ui_debounce_phases"),
            Duration::from_millis(RECOVERY_DEBOUNCE_EARLY_MS),
        )
        .unwrap();
        assert_eq!(prod.effective_debounce(0).as_millis(), 1_500);
        assert_eq!(prod.effective_debounce(11_999).as_millis(), 1_500);
        assert_eq!(prod.effective_debounce(12_000).as_millis(), 5_000);
        assert_eq!(prod.effective_debounce(47_999).as_millis(), 5_000);
        assert_eq!(prod.effective_debounce(48_000).as_millis(), 10_000);
        assert_eq!(prod.effective_debounce(65_536).as_millis(), 10_000);

        let test =
            RecoveryStore::new_with(unique_temp_root("tas_ui_debounce_zero"), Duration::ZERO)
                .unwrap();
        assert!(test.effective_debounce(0).is_zero());
        assert!(test.effective_debounce(60_000).is_zero());
    }

    #[test]
    fn recovery_writer_flush_drains_before_clear() {
        let root = unique_temp_root("tas_ui_recovery_writer_drain");
        let mut store = RecoveryStore::new_with(root.clone(), Duration::ZERO).unwrap();
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 3;
        state.input_log[0] = 9;
        let snap = RecordingSnapshot::from_state(&state);
        let session = RecoverySessionContext::from_ticks(RecordingSessionKind::Rec, 0, 3).unwrap();
        let job = store.take_write_job(&snap, &session, true).expect("job");

        let writer = RecoveryWriter::new();
        writer.submit(job);
        writer.flush().unwrap();

        assert!(
            store.load_pending().unwrap().is_some(),
            "checkpoint durable once flush returns"
        );
        store.clear_pending().unwrap();
        assert!(store.load_pending().unwrap().is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn recovery_store_skips_unchanged_non_forced_writes() {
        let root = unique_temp_root("tas_ui_recovery_store_skip");
        let mut store = RecoveryStore::new_with(root.clone(), Duration::ZERO).unwrap();
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 3;
        state.input_log[0] = 0x01;
        state.input_log[1] = 0x02;
        state.input_log[2] = 0x04;
        let session3 = RecoverySessionContext::from_ticks(RecordingSessionKind::Rec, 0, 3).unwrap();

        assert!(persist_checkpoint(&mut store, &state, &session3, true).unwrap());
        assert!(!persist_checkpoint(&mut store, &state, &session3, false).unwrap());

        state.recorded_count = 4;
        state.input_log[3] = 0x08;
        let session4 = RecoverySessionContext::from_ticks(RecordingSessionKind::Rec, 0, 4).unwrap();
        assert!(persist_checkpoint(&mut store, &state, &session4, false).unwrap());

        let pending = store.load_pending().unwrap().expect("expected checkpoint");
        assert_eq!(pending.snapshot.recorded_count, 4);
        assert_eq!(pending.session.label, "Recorded 0:00.04");

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn recovery_store_replaces_checkpoint_atomically() {
        let root = unique_temp_root("tas_ui_recovery_store_atomic");
        let mut store = RecoveryStore::new_with(root.clone(), Duration::ZERO).unwrap();
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 2;
        state.input_log[0] = 0x01;
        state.input_log[1] = 0x02;
        let session2 = RecoverySessionContext::from_ticks(RecordingSessionKind::Rec, 0, 2).unwrap();
        assert!(persist_checkpoint(&mut store, &state, &session2, true).unwrap());

        state.recorded_count = 6;
        for i in 2..6 {
            state.input_log[i] = 0x08;
        }
        let session6 = RecoverySessionContext::from_ticks(RecordingSessionKind::Rec, 0, 6).unwrap();
        assert!(persist_checkpoint(&mut store, &state, &session6, true).unwrap());

        let metadata =
            RecordingFile::read_metadata(&root.join("recovery_checkpoint.tasrec")).unwrap();
        assert_eq!(metadata.recorded_count, 6);
        assert_eq!(metadata.recovery_session.unwrap().end_tick, 6);
        assert!(!root.join("recovery_checkpoint.json").exists());

        let tmp_files = std::fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp"))
            .count();
        assert_eq!(tmp_files, 0, "temp files should not remain after replace");

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn recovery_checkpoint_becomes_pinned_history_entry() {
        let dir = std::env::temp_dir().join(format!(
            "ssb_recov_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let mut store = RecoveryStore::new_with(dir.clone(), Duration::from_millis(0)).unwrap();
        let state = state_with_ticks(406);
        let snap = RecordingSnapshot::from_state(&state);
        let mut session = RecoverySessionContext::from_ticks(RecordingSessionKind::Rec, 0, 406)
            .unwrap()
            .with_level(Some("FE"));
        session.stamps = IdentityStamps {
            renderer_id: Some(tas_shared::TAS_RENDERER_OPENGL),
            fpu_control_word: Some(0x027F),
            rider_character: Some(tas_shared::TAS_CHARACTER_KEITH),
            rider_stance: Some(0),
            ..Default::default()
        };
        store
            .take_write_job(&snap, &session, true)
            .unwrap()
            .write()
            .unwrap();

        let cp = store.load_pending().unwrap().expect("checkpoint present");
        let mut history = RecordingHistory::new(16);
        assert!(history.push_snapshot_data_with_session(
            cp.snapshot,
            cp.session.label.clone(),
            cp.session.start_tick,
            cp.session.end_tick,
            None,
        ));
        let id = history.entries().last().unwrap().entry_id;
        history.set_level(id, cp.session.level.clone());
        history.set_rider(id, cp.session.rider_label());
        history.set_physics(id, cp.session.physics_label());
        history.set_stamps(id, cp.session.stamps.clone());
        history.set_pinned(id, true);
        history.rename(id, format!("Recovered · {}", cp.session.label));

        let e = &history.entries()[0];
        assert!(e.pinned, "recovered entry is pinned");
        assert!(e.custom_name.as_deref().unwrap().starts_with("Recovered"));
        assert_eq!(e.level.as_deref(), Some("FE"));
        assert_eq!(e.physics.as_deref(), Some("OpenGL/53-bit"));
        assert_eq!(e.rider.as_deref(), Some("Keith · regular"));
        assert_eq!(
            e.stamps,
            IdentityStamps {
                renderer_id: Some(tas_shared::TAS_RENDERER_OPENGL),
                fpu_control_word: Some(0x027F),
                rider_character: Some(tas_shared::TAS_CHARACTER_KEITH),
                rider_stance: Some(0),
                input_model: None,
                trajectory_ticks: None,
            },
            "all three checkpoint stamps survive recovery"
        );

        let v2dir = std::env::temp_dir().join(format!(
            "ssb_recov_v2_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let (mut hstore, _) =
            crate::history_store::HistoryStore::open_eager(v2dir.clone()).unwrap();
        hstore
            .persist(
                &history.to_stored_entries(),
                history.current_entry_id(),
                history.next_entry_id(),
            )
            .unwrap();
        let (_hs, hres) = crate::history_store::HistoryStore::open_eager(v2dir.clone()).unwrap();
        let reloaded = &hres.entries[0];
        assert!(reloaded.meta.pinned, "recovered entry persisted as pinned");
        assert!(reloaded
            .meta
            .user_name
            .as_deref()
            .unwrap()
            .starts_with("Recovered"));
        assert_eq!(
            reloaded.meta.physics.as_deref(),
            Some("OpenGL/53-bit"),
            "physics stamp persisted"
        );
        assert_eq!(
            reloaded.meta.rider.as_deref(),
            Some("Keith · regular"),
            "rider stamp persisted"
        );
        assert_eq!(
            reloaded.meta.stamps.rider_character,
            Some(tas_shared::TAS_CHARACTER_KEITH),
            "raw stamps persisted"
        );
        let _ = std::fs::remove_dir_all(&v2dir);

        store.clear_pending().unwrap();
        assert!(
            store.load_pending().unwrap().is_none(),
            "checkpoint cleared"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
