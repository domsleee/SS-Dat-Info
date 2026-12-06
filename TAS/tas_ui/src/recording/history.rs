use super::{FinishStamp, IdentityStamps, RecordingSnapshot};
use crate::history_store::BlobRef;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tas_shared::TasSharedState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryEntryKind {
    Snapshot,
    SaveMarker,
    LoadSnapshot,
}

pub(crate) enum SnapshotSlot {
    Marker,
    Loaded {
        snapshot: RecordingSnapshot,
        on_disk: Option<BlobRef>,
    },
    OnDisk(BlobRef),
    Unavailable,
}

impl SnapshotSlot {
    fn restorable(&self) -> bool {
        matches!(self, SnapshotSlot::Loaded { .. } | SnapshotSlot::OnDisk(_))
    }

    fn loaded(&self) -> Option<&RecordingSnapshot> {
        match self {
            SnapshotSlot::Loaded { snapshot, .. } => Some(snapshot),
            _ => None,
        }
    }
}

pub struct HistoryEntry {
    pub entry_id: u64,
    pub pinned: bool,
    pub custom_name: Option<String>,
    pub label: String,
    pub created_at: chrono::DateTime<chrono::Local>,
    pub kind: HistoryEntryKind,
    pub start_tick: u32,
    pub end_tick: u32,
    pub first_moving: Option<u32>,
    pub clock_start: Option<u32>,
    pub finish_time_cs: Option<u32>,
    pub finish_time_exact: bool,
    pub level: Option<String>,
    pub physics: Option<String>,
    pub rider: Option<String>,
    pub stamps: IdentityStamps,
    snapshot: SnapshotSlot,
}

impl HistoryEntry {
    fn new(label: String, kind: HistoryEntryKind, snapshot: SnapshotSlot) -> Self {
        let end_tick = snapshot.loaded().map_or(0, |s| s.recorded_count);
        let first_moving = snapshot
            .loaded()
            .and_then(|s| tas_shared::align::detect_first_moving(s.rec_coords.as_ref(), end_tick));
        Self {
            entry_id: 0,
            pinned: false,
            custom_name: None,
            label,
            created_at: chrono::Local::now(),
            kind,
            start_tick: 0,
            end_tick,
            first_moving,
            clock_start: None,
            finish_time_cs: None,
            finish_time_exact: false,
            level: None,
            physics: None,
            rider: None,
            stamps: IdentityStamps::default(),
            snapshot,
        }
    }

    fn with_session(mut self, start_tick: u32, end_tick: u32) -> Self {
        self.start_tick = start_tick;
        self.end_tick = end_tick;
        self
    }

    pub fn can_restore(&self) -> bool {
        self.snapshot.restorable()
    }
}

pub struct RecordingHistory {
    capacity: usize,
    entries: Vec<HistoryEntry>,
    current_index: Option<usize>,
    next_entry_id: u64,
    revision: u64,
    live_level: Option<String>,
    level_resolving: bool,
    blob_dir: Option<PathBuf>,
    warnings: Vec<String>,
    live_physics: Option<String>,
    live_rider: Option<String>,
    live_stamps: Option<IdentityStamps>,
}

impl RecordingHistory {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: Vec::with_capacity(capacity.max(1)),
            current_index: None,
            next_entry_id: 1,
            revision: 0,
            live_level: None,
            level_resolving: false,
            blob_dir: None,
            warnings: Vec::new(),
            live_physics: None,
            live_rider: None,
            live_stamps: None,
        }
    }

    pub fn set_live_physics(&mut self, label: Option<String>) {
        if label.is_some() && self.live_physics != label {
            self.live_physics = label;
        }
    }

    pub fn live_physics(&self) -> Option<&str> {
        self.live_physics.as_deref()
    }

    pub fn set_live_rider(&mut self, label: Option<String>) {
        if label.is_some() && self.live_rider != label {
            self.live_rider = label;
        }
    }

    pub fn live_rider(&self) -> Option<&str> {
        self.live_rider.as_deref()
    }

    pub fn set_live_stamps(&mut self, stamps: IdentityStamps) {
        let cur = self.live_stamps.get_or_insert_with(IdentityStamps::default);
        if stamps.renderer_id.is_some() {
            cur.renderer_id = stamps.renderer_id;
        }
        if stamps.fpu_control_word.is_some() {
            cur.fpu_control_word = stamps.fpu_control_word;
        }
        if stamps.rider_character.is_some() {
            cur.rider_character = stamps.rider_character;
        }
        if stamps.rider_stance.is_some() {
            cur.rider_stance = stamps.rider_stance;
        }
        if stamps.input_model.is_some() {
            cur.input_model = stamps.input_model;
        }
    }

    pub fn set_blob_dir(&mut self, dir: PathBuf) {
        self.blob_dir = Some(dir);
    }

    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }
    fn load_slot(&mut self, index: usize) -> Option<&RecordingSnapshot> {
        let blob = match &self.entries[index].snapshot {
            SnapshotSlot::Loaded { .. } => return self.entries[index].snapshot.loaded(),
            SnapshotSlot::OnDisk(blob) => *blob,
            SnapshotSlot::Marker | SnapshotSlot::Unavailable => return None,
        };
        let id = self.entries[index].entry_id;
        let loaded = self
            .blob_dir
            .as_deref()
            .ok_or_else(|| "history store directory unknown".to_string())
            .and_then(|dir| crate::history_store::load_blob(dir, id, blob))
            .and_then(RecordingSnapshot::from_persisted);
        match loaded {
            Ok(snapshot) => {
                self.entries[index].snapshot = SnapshotSlot::Loaded {
                    snapshot,
                    on_disk: Some(blob),
                };
                self.entries[index].snapshot.loaded()
            }
            Err(e) => {
                self.warnings.push(format!(
                    "history entry {} ('{}') cannot be restored: {}",
                    id, self.entries[index].label, e
                ));
                self.entries[index].snapshot = SnapshotSlot::Unavailable;
                None
            }
        }
    }

    fn demote_resident_except(&mut self, keep: usize) {
        let current = self.current_index;
        for (i, e) in self.entries.iter_mut().enumerate() {
            if i == keep || current == Some(i) {
                continue;
            }
            if let SnapshotSlot::Loaded {
                on_disk: Some(blob),
                ..
            } = &e.snapshot
            {
                let blob = *blob;
                e.snapshot = SnapshotSlot::OnDisk(blob);
            }
        }
    }

    pub fn mark_durable(&mut self, id: u64, blob: BlobRef) {
        let Some(i) = self.entries.iter().position(|e| e.entry_id == id) else {
            return;
        };
        if let SnapshotSlot::Loaded { on_disk, .. } = &mut self.entries[i].snapshot {
            if on_disk.is_none() {
                *on_disk = Some(blob);
            }
        }
        if self.current_index != Some(i) {
            if let SnapshotSlot::Loaded {
                on_disk: Some(blob),
                ..
            } = &self.entries[i].snapshot
            {
                let blob = *blob;
                self.entries[i].snapshot = SnapshotSlot::OnDisk(blob);
            }
        }
    }

    pub fn set_live_level(&mut self, level: Option<&str>) {
        if let Some(code) = level {
            if self.live_level.as_deref() != Some(code) {
                self.live_level = Some(code.to_owned());
            }
            self.level_resolving = false;
        }
    }

    pub fn enter_resolving(&mut self) {
        self.live_level = None;
        self.level_resolving = true;
    }

    pub fn clear_live_identity(&mut self) {
        self.live_physics = None;
        self.live_rider = None;
        self.live_stamps = None;
        self.live_level = None;
        self.level_resolving = false;
    }

    pub fn level_is_resolving(&self) -> bool {
        self.level_resolving
    }

    pub fn live_level(&self) -> Option<&str> {
        self.live_level.as_deref()
    }

    pub fn backfill_levels<F>(&mut self, classify: F) -> usize
    where
        F: Fn(&[f32; 3]) -> Option<&'static str>,
    {
        let mut tagged = 0;
        for i in 0..self.entries.len() {
            if self.entries[i].level.is_some() {
                continue;
            }
            let spawn = match &self.entries[i].snapshot {
                SnapshotSlot::Loaded { snapshot, .. } => {
                    (snapshot.recorded_count > 0).then_some(snapshot.rec_coords[0])
                }
                SnapshotSlot::OnDisk(blob) => self.blob_dir.as_deref().and_then(|dir| {
                    crate::history_store::load_blob(dir, self.entries[i].entry_id, *blob)
                        .ok()
                        .and_then(|ps| ps.rec_coords.first().copied())
                }),
                SnapshotSlot::Marker | SnapshotSlot::Unavailable => None,
            };
            let Some(spawn) = spawn else {
                continue;
            };
            if let Some(code) = classify(&spawn) {
                self.entries[i].level = Some(code.to_string());
                tagged += 1;
            }
        }
        if tagged > 0 {
            self.bump();
        }
        tagged
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_entry_id;
        self.next_entry_id = self
            .next_entry_id
            .checked_add(1)
            .expect("entry_id overflow");
        id
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn next_entry_id(&self) -> u64 {
        self.next_entry_id
    }

    pub fn adopt_id_floor(&mut self, floor: u64) {
        if floor > self.next_entry_id {
            self.next_entry_id = floor;
            self.bump();
        }
    }

    #[cfg(test)]
    pub fn push_snapshot(&mut self, state: &TasSharedState, label: impl Into<String>) -> bool {
        self.push_snapshot_data(RecordingSnapshot::from_state(state), label)
    }

    #[cfg(test)]
    pub fn push_snapshot_data(
        &mut self,
        snapshot: RecordingSnapshot,
        label: impl Into<String>,
    ) -> bool {
        self.push_snapshot_entry(
            snapshot,
            label.into(),
            HistoryEntryKind::Snapshot,
            SnapshotMeta::default(),
        )
    }

    pub fn push_snapshot_data_with_session(
        &mut self,
        snapshot: RecordingSnapshot,
        label: impl Into<String>,
        start_tick: u32,
        end_tick: u32,
        stamps: Option<IdentityStamps>,
    ) -> bool {
        self.push_snapshot_entry(
            snapshot,
            label.into(),
            HistoryEntryKind::Snapshot,
            SnapshotMeta {
                session: Some((start_tick, end_tick)),
                stamps,
                ..Default::default()
            },
        )
    }

    pub fn push_edited_snapshot(
        &mut self,
        snapshot: RecordingSnapshot,
        label: impl Into<String>,
        stamps: Option<IdentityStamps>,
        level: Option<String>,
    ) -> bool {
        self.push_snapshot_entry(
            snapshot,
            label.into(),
            HistoryEntryKind::Snapshot,
            SnapshotMeta {
                session: Some((0, 0)),
                stamps,
                level_override: Some(level),
                ..Default::default()
            },
        )
    }

    pub fn push_completed_session(
        &mut self,
        snapshot: RecordingSnapshot,
        label: impl Into<String>,
        start_tick: u32,
        end_tick: u32,
        finish: Option<FinishStamp>,
    ) -> bool {
        self.push_snapshot_entry(
            snapshot,
            label.into(),
            HistoryEntryKind::Snapshot,
            SnapshotMeta {
                session: Some((start_tick, end_tick)),
                finish,
                ..Default::default()
            },
        )
    }

    pub fn push_loaded_snapshot(
        &mut self,
        state: &TasSharedState,
        path: &Path,
        stamps: Option<IdentityStamps>,
    ) -> bool {
        let label = format!("Load: {}", short_file_label(path));
        let file_level = tas_shared::level::code_from_recording_name(&path.to_string_lossy())
            .map(str::to_string)
            .or_else(|| self.live_level.clone());
        self.push_snapshot_entry(
            RecordingSnapshot::from_state(state),
            label,
            HistoryEntryKind::LoadSnapshot,
            SnapshotMeta {
                stamps,
                level_override: Some(file_level),
                ..Default::default()
            },
        )
    }

    pub fn push_save_marker(
        &mut self,
        state: &TasSharedState,
        path: &Path,
        stamps: Option<IdentityStamps>,
    ) {
        if self.current_index.is_none() && state.recorded_count > 0 {
            self.push_snapshot_entry(
                RecordingSnapshot::from_state(state),
                "Current recording".to_string(),
                HistoryEntryKind::Snapshot,
                SnapshotMeta {
                    stamps,
                    ..Default::default()
                },
            );
        }
        let label = format!("Save: {}", short_file_label(path));
        let mut marker =
            HistoryEntry::new(label, HistoryEntryKind::SaveMarker, SnapshotSlot::Marker);
        marker.entry_id = self.alloc_id();
        marker.level = self.live_level.clone();
        if let Some(current) = self.current_index {
            let insert_at = (current + 1).min(self.entries.len());
            self.entries.insert(insert_at, marker);
            self.enforce_capacity();
        } else {
            self.entries.push(marker);
            self.enforce_capacity();
        }
        self.bump();
    }

    pub fn entry_on_current_level(&self, i: usize) -> bool {
        if i >= self.entries.len() {
            return false;
        }
        if self.level_resolving {
            return false;
        }
        match (self.live_level.as_deref(), self.entries[i].level.as_deref()) {
            (Some(want), Some(have)) => want == have,
            _ => true,
        }
    }

    fn restorable_here(&self, i: usize) -> bool {
        self.entries[i].can_restore() && self.entry_on_current_level(i)
    }

    fn select(&mut self, i: usize) -> Option<&RecordingSnapshot> {
        self.load_slot(i)?;
        self.current_index = Some(i);
        self.demote_resident_except(i);
        self.bump();
        self.entries[i].snapshot.loaded()
    }

    pub fn undo(&mut self) -> Option<&RecordingSnapshot> {
        let current = self.current_index?;
        let prev = (0..current).rev().find(|&i| self.restorable_here(i))?;
        self.select(prev)
    }

    pub fn redo(&mut self) -> Option<&RecordingSnapshot> {
        let current = self.current_index?;
        let next = ((current + 1)..self.entries.len()).find(|&i| self.restorable_here(i))?;
        self.select(next)
    }

    pub fn restore_index(&mut self, index: usize) -> Option<&RecordingSnapshot> {
        if index >= self.entries.len() {
            return None;
        }
        if !self.entry_on_current_level(index) {
            return None;
        }
        self.select(index)
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current_index
    }

    pub fn current_holds(&mut self, state: &TasSharedState) -> bool {
        let Some(index) = self.current_index else {
            return false;
        };
        let n = state.recorded_count as usize;
        if n == 0 {
            return false;
        }
        self.load_slot(index).is_some_and(|snapshot| {
            snapshot.recorded_count as usize == n
                && n <= snapshot.input_log.len()
                && snapshot.input_log[..n] == state.input_log[..n]
        })
    }

    pub fn clear_selection(&mut self) {
        self.current_index = None;
        self.bump();
    }

    pub fn to_stored_entries(&self) -> Vec<crate::history_store::StoredEntry> {
        self.entries
            .iter()
            .map(|e| crate::history_store::StoredEntry {
                meta: crate::history_store::EntryMeta {
                    entry_id: e.entry_id,
                    name: e.label.clone(),
                    user_name: e.custom_name.clone(),
                    pinned: e.pinned,
                    kind: e.kind,
                    start_tick: e.start_tick,
                    end_tick: e.end_tick,
                    first_moving: e.first_moving,
                    clock_start: e.clock_start,
                    finish_time_cs: e.finish_time_cs,
                    finish_time_exact: e.finish_time_exact,
                    level: e.level.clone(),
                    physics: e.physics.clone(),
                    rider: e.rider.clone(),
                    stamps: e.stamps.clone(),
                    created_at_iso: e.created_at.to_rfc3339(),
                },
                snapshot: match &e.snapshot {
                    SnapshotSlot::Loaded {
                        snapshot,
                        on_disk: None,
                    } => Some(snapshot.to_persisted()),
                    _ => None,
                },
            })
            .collect()
    }

    pub fn current_entry_id(&self) -> Option<u64> {
        self.current_index.map(|i| self.entries[i].entry_id)
    }

    pub fn set_level(&mut self, entry_id: u64, level: Option<String>) -> bool {
        if !self.update_entry(entry_id, level, |e| &mut e.level) {
            return false;
        }
        if let Some(e) = self.entries.iter_mut().find(|e| e.entry_id == entry_id) {
            if e.clock_start.is_none() {
                e.clock_start = e.snapshot.loaded().and_then(|s| {
                    crate::start_line::start_cross_tick(
                        s.rec_coords.as_ref(),
                        s.recorded_count,
                        e.level.as_deref(),
                    )
                });
            }
        }
        true
    }

    pub fn set_rider(&mut self, entry_id: u64, rider: Option<String>) -> bool {
        self.update_entry(entry_id, rider, |e| &mut e.rider)
    }

    pub fn set_physics(&mut self, entry_id: u64, physics: Option<String>) -> bool {
        self.update_entry(entry_id, physics, |e| &mut e.physics)
    }

    #[cfg(test)]
    pub fn set_stamps(&mut self, entry_id: u64, stamps: IdentityStamps) -> bool {
        self.update_entry(entry_id, stamps, |e| &mut e.stamps)
    }

    fn update_entry<T: PartialEq>(
        &mut self,
        entry_id: u64,
        value: T,
        field: impl FnOnce(&mut HistoryEntry) -> &mut T,
    ) -> bool {
        let Some(e) = self.entries.iter_mut().find(|e| e.entry_id == entry_id) else {
            return false;
        };
        let slot = field(e);
        if *slot == value {
            return false;
        }
        *slot = value;
        self.bump();
        true
    }

    pub fn set_pinned(&mut self, entry_id: u64, pinned: bool) -> bool {
        let mut changed = false;
        let found = if let Some(e) = self.entries.iter_mut().find(|e| e.entry_id == entry_id) {
            if e.pinned != pinned {
                e.pinned = pinned;
                changed = true;
            }
            true
        } else {
            false
        };
        if changed {
            self.bump();
            if !pinned {
                self.enforce_capacity();
            }
        }
        found
    }

    pub fn rename(&mut self, entry_id: u64, name: impl Into<String>) -> bool {
        let name = name.into();
        let new = {
            let t = name.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        };
        if let Some(e) = self.entries.iter_mut().find(|e| e.entry_id == entry_id) {
            if e.custom_name != new {
                e.custom_name = new;
                self.bump();
            }
            true
        } else {
            false
        }
    }

    pub fn set_capacity(&mut self, capacity: usize) {
        let cap = capacity.max(1);
        if cap != self.capacity {
            self.capacity = cap;
            self.enforce_capacity();
            self.bump();
        }
    }

    pub fn apply_loaded(
        &mut self,
        loaded: Vec<crate::history_store::LoadedEntry>,
        current_entry_id: Option<u64>,
        next_entry_id_floor: u64,
    ) {
        let mut entries = Vec::with_capacity(loaded.len());
        for le in loaded {
            let snapshot = match (le.snapshot, le.blob, le.available) {
                (Some(ps), blob, _) => match RecordingSnapshot::from_persisted(ps) {
                    Ok(snapshot) => SnapshotSlot::Loaded {
                        snapshot,
                        on_disk: blob,
                    },
                    Err(_) => {
                        if blob.is_some() {
                            SnapshotSlot::Unavailable
                        } else {
                            SnapshotSlot::Marker
                        }
                    }
                },
                (None, Some(blob), true) => SnapshotSlot::OnDisk(blob),
                (None, Some(_), false) => SnapshotSlot::Unavailable,
                (None, None, _) => SnapshotSlot::Marker,
            };
            let meta = le.meta;
            let created_at = chrono::DateTime::parse_from_rfc3339(&meta.created_at_iso)
                .ok()
                .map(|dt| dt.with_timezone(&chrono::Local))
                .unwrap_or_else(chrono::Local::now);
            entries.push(HistoryEntry {
                entry_id: meta.entry_id,
                pinned: meta.pinned,
                custom_name: meta.user_name,
                label: meta.name,
                created_at,
                kind: meta.kind,
                start_tick: meta.start_tick,
                end_tick: meta.end_tick,
                first_moving: meta.first_moving,
                clock_start: meta.clock_start,
                finish_time_cs: meta.finish_time_cs,
                finish_time_exact: meta.finish_time_exact,
                level: meta.level,
                physics: meta.physics,
                rider: meta.rider,
                stamps: meta.stamps,
                snapshot,
            });
        }
        let max_id_plus_1 = entries.iter().map(|e| e.entry_id + 1).max().unwrap_or(1);
        let loaded_len = entries.len();
        self.entries = entries;
        self.next_entry_id = self
            .next_entry_id
            .max(next_entry_id_floor)
            .max(max_id_plus_1);
        self.current_index = current_entry_id
            .and_then(|id| self.entries.iter().position(|e| e.entry_id == id))
            .filter(|&i| self.entries[i].can_restore());
        self.enforce_capacity_preserving_none();
        if self.entries.len() != loaded_len {
            self.bump();
        }
    }

    pub fn undo_depth(&self) -> usize {
        let Some(current) = self.current_index else {
            return 0;
        };
        (0..current).filter(|&i| self.restorable_here(i)).count()
    }

    pub fn redo_depth(&self) -> usize {
        let Some(current) = self.current_index else {
            return 0;
        };
        ((current + 1)..self.entries.len())
            .filter(|&i| self.restorable_here(i))
            .count()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    fn enforce_capacity(&mut self) {
        self.evict_to_cap();
        if self.current_index.is_none() {
            self.current_index = self
                .entries
                .iter()
                .enumerate()
                .rev()
                .find_map(|(idx, entry)| entry.can_restore().then_some(idx));
        }
    }

    fn enforce_capacity_preserving_none(&mut self) {
        self.evict_to_cap();
    }

    fn evict_to_cap(&mut self) {
        loop {
            let unpinned = self.entries.iter().filter(|e| !e.pinned).count();
            if unpinned <= self.capacity {
                break;
            }
            let cur = self.current_index;
            let victim = self
                .entries
                .iter()
                .enumerate()
                .find(|(i, e)| !e.pinned && cur != Some(*i))
                .map(|(i, _)| i);
            let Some(victim) = victim else {
                break;
            };
            self.entries.remove(victim);
            self.current_index = self
                .current_index
                .map(|idx| if idx > victim { idx - 1 } else { idx });
        }
    }

    fn push_snapshot_entry(
        &mut self,
        snapshot: RecordingSnapshot,
        label: String,
        kind: HistoryEntryKind,
        meta: SnapshotMeta,
    ) -> bool {
        if snapshot.recorded_count == 0 {
            return false;
        }

        let level = meta
            .level_override
            .unwrap_or_else(|| self.live_level.clone());
        let clock_start = crate::start_line::start_cross_tick(
            snapshot.rec_coords.as_ref(),
            snapshot.recorded_count,
            level.as_deref(),
        );
        let mut entry = HistoryEntry::new(
            label,
            kind,
            SnapshotSlot::Loaded {
                snapshot,
                on_disk: None,
            },
        );
        entry.entry_id = self.alloc_id();
        entry.clock_start = clock_start;
        entry.level = level;
        match meta.stamps {
            Some(stamps) => {
                entry.physics = stamps.physics_label();
                entry.rider = stamps.rider_label();
                entry.stamps = stamps;
            }
            None => {
                entry.physics = self.live_physics.clone();
                entry.rider = self.live_rider.clone();
                entry.stamps = self.live_stamps.clone().unwrap_or_default();
            }
        }
        entry.finish_time_cs = meta.finish.map(|f| f.cs);
        entry.finish_time_exact = meta.finish.is_some_and(|f| f.exact);
        if let Some((start_tick, end_tick)) = meta.session {
            entry = entry.with_session(start_tick, end_tick);
        }
        self.entries.push(entry);
        let newest = self.entries.len() - 1;
        self.current_index = Some(newest);
        self.demote_resident_except(newest);
        self.enforce_capacity();
        self.bump();
        true
    }
}

#[derive(Default)]
struct SnapshotMeta {
    session: Option<(u32, u32)>,
    finish: Option<FinishStamp>,
    stamps: Option<IdentityStamps>,
    level_override: Option<Option<String>>,
}

fn short_file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::test_support::*;
    use crate::recording::{finished_session_label, PersistedSnapshot};

    #[test]
    fn history_new_is_empty() {
        let history = RecordingHistory::new(4);
        assert_eq!(history.len(), 0);
        assert_eq!(history.undo_depth(), 0);
        assert_eq!(history.redo_depth(), 0);
    }

    #[test]
    fn history_push_undo_redo() {
        let mut history = RecordingHistory::new(8);
        let a = one_tick_state(0x01);
        let b = one_tick_state(0x02);
        let c = one_tick_state(0x04);

        assert!(history.push_snapshot(&a, "A"));
        assert!(history.push_snapshot(&b, "B"));
        assert!(history.push_snapshot(&c, "C"));
        assert_eq!(history.current_index(), Some(2));
        assert_eq!(history.undo_depth(), 2);
        assert_eq!(history.redo_depth(), 0);

        let snap = history.undo().unwrap();
        assert_eq!(snap.input_log[0], 0x02);
        assert_eq!(history.current_index(), Some(1));
        assert_eq!(history.undo_depth(), 1);
        assert_eq!(history.redo_depth(), 1);

        let snap = history.redo().unwrap();
        assert_eq!(snap.input_log[0], 0x04);
        assert_eq!(history.current_index(), Some(2));
    }

    #[test]
    fn history_branch_keeps_previous_states_append_only() {
        let mut history = RecordingHistory::new(8);
        let a = one_tick_state(0x01);
        let b = one_tick_state(0x02);
        let c = one_tick_state(0x04);
        let d = one_tick_state(0x08);

        assert!(history.push_snapshot(&a, "A"));
        assert!(history.push_snapshot(&b, "B"));
        assert!(history.push_snapshot(&c, "C"));
        let _ = history.undo();
        assert_eq!(history.current_index(), Some(1));
        assert_eq!(history.redo_depth(), 1);

        assert!(history.push_snapshot(&d, "D"));
        assert_eq!(history.len(), 4);
        assert_eq!(history.current_index(), Some(3));
        assert_eq!(history.entries()[2].label, "C");
        assert_eq!(history.entries()[3].label, "D");
        assert_eq!(history.redo_depth(), 0);
    }

    #[test]
    fn history_save_marker_keeps_current_cursor() {
        let mut history = RecordingHistory::new(8);
        let a = one_tick_state(0x01);
        let b = one_tick_state(0x02);
        assert!(history.push_snapshot(&a, "A"));
        assert!(history.push_snapshot(&b, "B"));
        let before = history.current_index();

        history.push_save_marker(&b, Path::new("C:\\temp\\run.tasrec"), None);
        assert_eq!(history.len(), 3);
        assert_eq!(history.current_index(), before);
        assert_eq!(history.entries()[2].kind, HistoryEntryKind::SaveMarker);
        assert!(!history.entries()[2].can_restore());
    }

    #[test]
    fn history_load_snapshot_becomes_current() {
        let mut history = RecordingHistory::new(8);
        let a = one_tick_state(0x01);
        let loaded = one_tick_state(0x20);
        assert!(history.push_snapshot(&a, "A"));
        assert!(history.push_loaded_snapshot(&loaded, Path::new("C:\\temp\\loaded.tasrec"), None));
        let current = history.current_index().unwrap();
        assert_eq!(
            history.entries()[current].kind,
            HistoryEntryKind::LoadSnapshot
        );
        assert!(history.entries()[current].label.contains("loaded.tasrec"));
        assert_eq!(history.undo_depth(), 1);
    }

    #[test]
    fn history_restore_index_skips_non_restorable_entries() {
        let mut history = RecordingHistory::new(8);
        let a = one_tick_state(0x01);
        let b = one_tick_state(0x02);
        assert!(history.push_snapshot(&a, "A"));
        assert!(history.push_snapshot(&b, "B"));
        history.push_save_marker(&b, Path::new("run.tasrec"), None);

        assert!(history.restore_index(2).is_none());
        let snap = history.restore_index(0).unwrap();
        assert_eq!(snap.input_log[0], 0x01);
        assert_eq!(history.current_index(), Some(0));
    }

    #[test]
    fn history_capacity_eviction_preserves_recent_entries() {
        let mut history = RecordingHistory::new(2);
        assert!(history.push_snapshot(&one_tick_state(0x01), "A"));
        assert!(history.push_snapshot(&one_tick_state(0x02), "B"));
        assert!(history.push_snapshot(&one_tick_state(0x04), "C"));
        assert_eq!(history.len(), 2);
        assert_eq!(history.entries()[0].label, "B");
        assert_eq!(history.entries()[1].label, "C");
        assert_eq!(history.current_index(), Some(1));
    }

    #[test]
    fn adopt_id_floor_only_raises() {
        let mut h = RecordingHistory::new(8);
        h.adopt_id_floor(50);
        assert_eq!(h.next_entry_id(), 50);
        h.adopt_id_floor(10);
        assert_eq!(h.next_entry_id(), 50, "floor never lowers the allocator");
    }

    #[test]
    fn lazy_history_entries_restore_from_store_and_stay_off_heap() {
        use crate::history_store::{HistoryStore, StoredEntry};
        let dir = std::env::temp_dir().join(format!(
            "tas_ui_lazy_hist_{}_{}",
            std::process::id(),
            chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let mk = |id: u64, count: u32| {
            let mut input_log = vec![0u8; count as usize];
            input_log[0] = id as u8;
            StoredEntry {
                meta: crate::history_store::EntryMeta {
                    entry_id: id,
                    name: format!("take {}", id),
                    user_name: None,
                    pinned: false,
                    kind: HistoryEntryKind::Snapshot,
                    start_tick: 0,
                    end_tick: count,
                    first_moving: None,
                    clock_start: None,
                    finish_time_cs: None,
                    finish_time_exact: false,
                    level: None,
                    physics: None,
                    rider: None,
                    stamps: IdentityStamps::default(),
                    created_at_iso: "2026-09-02T00:00:00+10:00".to_string(),
                },
                snapshot: Some(PersistedSnapshot {
                    recorded_count: count,
                    input_log,
                    rec_coords: vec![[id as f32, 0.0, 0.0]; count as usize],
                }),
            }
        };
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store.persist(&[mk(1, 3), mk(2, 5)], Some(2), 3).unwrap();
        drop(store);

        let (_lazy, load) = HistoryStore::open_lazy(dir.clone()).unwrap();
        let mut history = RecordingHistory::new(8);
        history.set_blob_dir(dir.clone());
        history.apply_loaded(load.entries, load.current_entry_id, load.next_entry_id);
        assert_eq!(history.len(), 2);
        assert!(history.entries().iter().all(|e| e.can_restore()));
        assert!(
            history
                .entries()
                .iter()
                .all(|e| matches!(e.snapshot, SnapshotSlot::OnDisk(_))),
            "nothing resident after a lazy load"
        );
        assert!(history
            .to_stored_entries()
            .iter()
            .all(|e| e.snapshot.is_none()));

        let snap = history.restore_index(0).expect("restorable");
        assert_eq!(snap.recorded_count, 3);
        assert_eq!(snap.input_log[0], 1);
        assert!(matches!(
            history.entries()[0].snapshot,
            SnapshotSlot::Loaded { .. }
        ));
        history.restore_index(1).expect("restorable");
        assert!(matches!(
            history.entries()[0].snapshot,
            SnapshotSlot::OnDisk(_)
        ));
        assert!(matches!(
            history.entries()[1].snapshot,
            SnapshotSlot::Loaded { .. }
        ));

        let p = dir.join("1.tasrec");
        let mut bytes = std::fs::read(&p).unwrap();
        bytes[4] ^= 0xFF;
        std::fs::write(&p, &bytes).unwrap();
        assert!(history.restore_index(0).is_none());
        assert!(!history.entries()[0].can_restore());
        assert_eq!(history.current_index(), Some(1));
        assert!(!history.take_warnings().is_empty());

        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 4;
        state.input_log[0] = 9;
        assert!(history.push_snapshot_data_with_session(
            RecordingSnapshot::from_state(&state),
            "take 3".to_string(),
            0,
            4,
            None
        ));
        let stored = history.to_stored_entries();
        assert!(stored[2].snapshot.is_some(), "new take travels with bytes");
        let blob = crate::history_store::BlobRef {
            size: 0,
            checksum: 0,
        };
        history.mark_durable(stored[2].meta.entry_id, blob);
        assert!(
            matches!(history.entries()[2].snapshot, SnapshotSlot::Loaded { .. }),
            "current entry stays resident"
        );
        history.restore_index(1).expect("restorable");
        assert!(matches!(
            history.entries()[2].snapshot,
            SnapshotSlot::OnDisk(_)
        ));
        assert!(history.to_stored_entries()[2].snapshot.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_entries_carry_the_rider_stamp_through_the_store() {
        let mut history = RecordingHistory::new(8);
        history.set_live_rider(Some("Vincent · regular".to_string()));
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 3;
        assert!(history.push_snapshot_data_with_session(
            RecordingSnapshot::from_state(&state),
            "take".to_string(),
            0,
            3,
            None
        ));
        assert_eq!(
            history.entries()[0].rider.as_deref(),
            Some("Vincent · regular")
        );
        history.set_live_rider(None);
        assert_eq!(
            history.live_rider(),
            Some("Vincent · regular"),
            "unknown never erases known"
        );

        let stored = history.to_stored_entries();
        assert_eq!(stored[0].meta.rider.as_deref(), Some("Vincent · regular"));
        let dir = std::env::temp_dir().join(format!(
            "tas_ui_rider_{}_{}",
            std::process::id(),
            chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let (mut store, _) = crate::history_store::HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(&stored, history.current_entry_id(), history.next_entry_id())
            .unwrap();
        drop(store);
        let (_s, load) = crate::history_store::HistoryStore::open_lazy(dir.clone()).unwrap();
        assert_eq!(
            load.entries[0].meta.rider.as_deref(),
            Some("Vincent · regular")
        );
        let mut reloaded = RecordingHistory::new(8);
        reloaded.set_blob_dir(dir.clone());
        reloaded.apply_loaded(load.entries, load.current_entry_id, load.next_entry_id);
        assert_eq!(
            reloaded.entries()[0].rider.as_deref(),
            Some("Vincent · regular")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn finished_sessions_keep_their_race_time_through_the_store() {
        let mut history = RecordingHistory::new(8);
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 3;
        let stamp = FinishStamp {
            cs: 5334,
            exact: true,
        };
        assert!(history.push_completed_session(
            RecordingSnapshot::from_state(&state),
            finished_session_label(stamp),
            0,
            3,
            Some(stamp)
        ));
        assert!(history.push_snapshot_data_with_session(
            RecordingSnapshot::from_state(&state),
            "Recorded 0:00.03".to_string(),
            0,
            3,
            None
        ));
        assert_eq!(history.entries()[0].finish_time_cs, Some(5334));
        assert!(history.entries()[0].finish_time_exact);
        assert_eq!(history.entries()[0].label, "Finish 0:53.34");
        assert_eq!(
            history.entries()[1].finish_time_cs,
            None,
            "a hand-stopped take is not a finish"
        );

        let stored = history.to_stored_entries();
        assert_eq!(stored[0].meta.finish_time_cs, Some(5334));
        let dir = std::env::temp_dir().join(format!(
            "tas_ui_finish_{}_{}",
            std::process::id(),
            chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let (mut store, _) = crate::history_store::HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(&stored, history.current_entry_id(), history.next_entry_id())
            .unwrap();
        drop(store);
        let (_s, load) = crate::history_store::HistoryStore::open_lazy(dir.clone()).unwrap();
        assert_eq!(load.entries[0].meta.finish_time_cs, Some(5334));
        assert_eq!(load.entries[1].meta.finish_time_cs, None);
        let mut reloaded = RecordingHistory::new(8);
        reloaded.set_blob_dir(dir.clone());
        reloaded.apply_loaded(load.entries, load.current_entry_id, load.next_entry_id);
        assert_eq!(reloaded.entries()[0].finish_time_cs, Some(5334));
        assert!(reloaded.entries()[0].finish_time_exact);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn history_entries_carry_the_physics_stamp_through_the_store() {
        let mut history = RecordingHistory::new(8);
        history.set_live_physics(Some("OpenGL/53-bit".to_string()));
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 3;
        assert!(history.push_snapshot_data_with_session(
            RecordingSnapshot::from_state(&state),
            "take".to_string(),
            0,
            3,
            None
        ));
        assert_eq!(
            history.entries()[0].physics.as_deref(),
            Some("OpenGL/53-bit")
        );
        history.set_live_physics(None);
        assert_eq!(history.live_physics(), Some("OpenGL/53-bit"));

        let stored = history.to_stored_entries();
        assert_eq!(stored[0].meta.physics.as_deref(), Some("OpenGL/53-bit"));
        let dir = std::env::temp_dir().join(format!(
            "tas_ui_physics_{}_{}",
            std::process::id(),
            chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let (mut store, _) = crate::history_store::HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(&stored, history.current_entry_id(), history.next_entry_id())
            .unwrap();
        drop(store);
        let (_s, load) = crate::history_store::HistoryStore::open_lazy(dir.clone()).unwrap();
        assert_eq!(
            load.entries[0].meta.physics.as_deref(),
            Some("OpenGL/53-bit")
        );
        let mut reloaded = RecordingHistory::new(8);
        reloaded.set_blob_dir(dir.clone());
        reloaded.apply_loaded(load.entries, load.current_entry_id, load.next_entry_id);
        assert_eq!(
            reloaded.entries()[0].physics.as_deref(),
            Some("OpenGL/53-bit")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn backfill_levels_tags_unambiguous_spawns_idempotently() {
        let mut h = RecordingHistory::new(8);
        let mut fe = state_with_ticks(10);
        fe.rec_coords[0] = [519.2, -1401.6, 53.6];
        assert!(h.push_snapshot(&fe, "fe run"));
        let mut alpine = state_with_ticks(10);
        alpine.rec_coords[0] = [642.9, -842.2, 96.5];
        assert!(h.push_snapshot(&alpine, "alpine run"));
        for e in &mut h.entries {
            e.level = None;
        }

        let rev = h.revision();
        assert_eq!(
            h.backfill_levels(crate::start_line::level_code_from_spawn),
            1
        );
        assert_eq!(h.entries()[0].level.as_deref(), Some("FE"));
        assert_eq!(h.entries()[1].level, None);
        assert!(h.revision() > rev, "tagging must mark history dirty");

        let rev = h.revision();
        assert_eq!(
            h.backfill_levels(crate::start_line::level_code_from_spawn),
            0
        );
        assert_eq!(h.revision(), rev);
    }

    #[test]
    fn level_change_does_not_carry_the_old_level_into_the_new_one() {
        let mut h = RecordingHistory::new(8);
        h.set_live_level(Some("FE"));
        assert_eq!(h.live_level(), Some("FE"));

        h.enter_resolving();

        assert_ne!(
            h.live_level(),
            Some("FE"),
            "after the level changed underneath us, FE is no longer a fact — \
             continuing to assert it filters the panel to the wrong track and \
             mis-stamps anything pushed during the load"
        );
        assert!(
            h.level_is_resolving(),
            "the transition window should be an explicit 'resolving' state, not \
             silently rendered as the previous level"
        );

        let mut snap = RecordingSnapshot::new_empty();
        snap.recorded_count = 10;
        h.push_snapshot_data(snap, "mid-load");
        assert_eq!(
            h.entries().last().and_then(|e| e.level.as_deref()),
            None,
            "an entry pushed mid-transition must be untagged, never tagged FE"
        );

        h.set_live_level(Some("FM"));
        assert_eq!(h.live_level(), Some("FM"));
        assert!(!h.level_is_resolving());
    }

    #[test]
    fn restore_index_does_not_cross_levels() {
        let mut h = RecordingHistory::new(8);

        h.set_live_level(Some("FE"));
        let mut fe = RecordingSnapshot::new_empty();
        fe.recorded_count = 10;
        h.push_snapshot_data(fe, "fe-run");

        h.set_live_level(Some("FM"));
        let mut fm = RecordingSnapshot::new_empty();
        fm.recorded_count = 20;
        h.push_snapshot_data(fm, "fm-run");

        assert_eq!(h.entries()[0].level.as_deref(), Some("FE"));
        assert!(
            h.restore_index(0).is_none(),
            "restoring another track's entry by index must be refused, not just \
             hidden from the list"
        );
        assert_ne!(h.current_index(), Some(0));

        assert!(h.restore_index(1).is_some());

        h.enter_resolving();
        assert!(
            h.restore_index(1).is_none(),
            "must refuse every entry while the track is unknown"
        );
    }

    #[test]
    fn a_recovered_entry_is_tagged_and_does_not_leak_across_tracks() {
        let mut h = RecordingHistory::new(8);

        h.set_live_level(None);
        let mut snap = RecordingSnapshot::new_empty();
        snap.recorded_count = 10;
        h.push_snapshot_data(snap, "⟲");
        let id = h.entries().last().unwrap().entry_id;
        assert_eq!(
            h.entries().last().unwrap().level,
            None,
            "precondition: the push itself cannot know the level"
        );

        h.set_level(id, Some("FE".to_string()));
        h.set_pinned(id, true);

        h.set_live_level(Some("FM"));
        let idx = h.entries().iter().position(|e| e.entry_id == id).unwrap();
        assert!(
            !h.entry_on_current_level(idx),
            "a recovered FE recording must not show (or restore) on FM, pinned or not"
        );
        assert!(h.restore_index(idx).is_none());

        h.set_live_level(Some("FE"));
        assert!(h.entry_on_current_level(idx));
        assert!(h.restore_index(idx).is_some());
    }

    #[test]
    fn a_recovered_entry_with_no_recorded_level_stays_untagged() {
        let mut h = RecordingHistory::new(8);
        h.set_live_level(None);
        let mut snap = RecordingSnapshot::new_empty();
        snap.recorded_count = 10;
        h.push_snapshot_data(snap, "⟲");
        let id = h.entries().last().unwrap().entry_id;

        assert!(!h.set_level(id, None), "no-op when there is nothing to set");
        h.set_live_level(Some("VH"));
        let idx = h.entries().iter().position(|e| e.entry_id == id).unwrap();
        assert!(h.entry_on_current_level(idx));
    }

    #[test]
    fn untagged_entries_remain_restorable() {
        let mut h = RecordingHistory::new(8);

        h.set_live_level(None);
        let mut legacy = RecordingSnapshot::new_empty();
        legacy.recorded_count = 10;
        h.push_snapshot_data(legacy, "legacy-run");
        assert_eq!(h.entries()[0].level, None);

        h.set_live_level(Some("VH"));
        assert!(
            h.restore_index(0).is_some(),
            "an untagged entry must stay reachable on any track"
        );

        h.enter_resolving();
        assert!(h.restore_index(0).is_none());
    }

    #[test]
    fn undo_does_not_cross_levels() {
        let mut h = RecordingHistory::new(8);

        h.set_live_level(Some("FE"));
        let mut fe = RecordingSnapshot::new_empty();
        fe.recorded_count = 10;
        h.push_snapshot_data(fe, "fe-run");

        h.set_live_level(Some("FM"));
        let mut fm = RecordingSnapshot::new_empty();
        fm.recorded_count = 20;
        h.push_snapshot_data(fm, "fm-run");

        assert_eq!(
            h.undo_depth(),
            0,
            "an FE entry must not be undo-reachable from FM"
        );
        assert!(
            h.undo().is_none(),
            "Ctrl+Z must not restore another track's recording"
        );

        h.set_live_level(Some("FE"));
        assert_eq!(h.undo_depth(), 1);
    }

    #[test]
    fn stamping_a_recovered_entrys_track_finds_its_clock_start() {
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 3;
        state.rec_coords[0] = [519.2, -1401.6, 53.6];
        state.rec_coords[1] = [519.2, -1401.1, 99.0];
        state.rec_coords[2] = [519.2, -1400.6, 100.0];
        let mut h = RecordingHistory::new(4);
        h.push_snapshot_data(RecordingSnapshot::from_state(&state), "Recovered");
        let id = h.entries()[0].entry_id;
        assert_eq!(h.entries()[0].clock_start, None, "no track yet");
        assert!(h.set_level(id, Some("FE".into())));
        assert_eq!(h.entries()[0].clock_start, Some(2));
    }

    #[test]
    fn set_live_level_is_sticky_across_unknown() {
        let mut h = RecordingHistory::new(8);
        assert_eq!(h.live_level(), None);
        h.set_live_level(Some("FE"));
        assert_eq!(h.live_level(), Some("FE"));
        h.set_live_level(None);
        assert_eq!(h.live_level(), Some("FE"));
        h.set_live_level(Some("AM"));
        assert_eq!(h.live_level(), Some("AM"));
    }

    #[test]
    fn entry_ids_unique_and_monotonic() {
        let mut h = RecordingHistory::new(16);
        for i in 0..5 {
            assert!(h.push_snapshot(&state_with_ticks(10 + i), format!("S{}", i)));
        }
        let ids: Vec<u64> = h.entries().iter().map(|e| e.entry_id).collect();
        let mut uniq = ids.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), ids.len(), "ids unique");
        assert!(ids.windows(2).all(|w| w[0] < w[1]), "ids monotonic");
    }

    #[test]
    fn soft_cap_evicts_oldest_unpinned() {
        let mut h = RecordingHistory::new(3);
        for i in 0..5 {
            h.push_snapshot(&state_with_ticks(10 + i), format!("S{}", i));
        }
        assert_eq!(h.len(), 3, "capped to 3 unpinned");
        let labels: Vec<&str> = h.entries().iter().map(|e| e.label.as_str()).collect();
        assert_eq!(labels, vec!["S2", "S3", "S4"], "oldest unpinned evicted");
    }

    #[test]
    fn pinned_survive_eviction() {
        let mut h = RecordingHistory::new(3);
        h.push_snapshot(&state_with_ticks(10), "A");
        let a_id = h.entries()[0].entry_id;
        assert!(h.set_pinned(a_id, true));
        for i in 0..5 {
            h.push_snapshot(&state_with_ticks(20 + i), format!("U{}", i));
        }
        assert!(
            h.entries().iter().any(|e| e.entry_id == a_id),
            "pinned A survived"
        );
        assert_eq!(
            h.entries().iter().filter(|e| !e.pinned).count(),
            3,
            "unpinned still capped"
        );
    }

    #[test]
    fn current_entry_never_evicted() {
        let mut h = RecordingHistory::new(3);
        for lbl in ["A", "B", "C"] {
            h.push_snapshot(&state_with_ticks(10), lbl);
        }
        h.restore_index(0);
        let a_id = h.entries()[0].entry_id;
        h.capacity = 2;
        h.enforce_capacity();
        assert!(
            h.entries().iter().any(|e| e.entry_id == a_id),
            "current (oldest) entry not evicted"
        );
    }

    #[test]
    fn set_capacity_trims_immediately() {
        let mut h = RecordingHistory::new(10);
        for i in 0..6 {
            h.push_snapshot(&state_with_ticks(5), format!("S{}", i));
        }
        assert_eq!(h.len(), 6);
        h.set_capacity(3);
        assert_eq!(
            h.entries().iter().filter(|e| !e.pinned).count(),
            3,
            "lowering the cap trims unpinned immediately"
        );
    }

    #[test]
    fn ids_never_reused_after_eviction_and_reload() {
        use crate::history_store::HistoryStore;
        let dir = std::env::temp_dir().join(format!(
            "ssb_idreuse_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let mut h = RecordingHistory::new(3);
        for i in 0..6 {
            h.push_snapshot(&state_with_ticks(5), format!("S{}", i));
        }
        let evicted = [1u64, 2, 3];
        let next_before = h.next_entry_id();

        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(&h.to_stored_entries(), h.current_entry_id(), next_before)
            .unwrap();
        let (_s, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        let mut h2 = RecordingHistory::new(3);
        h2.apply_loaded(res.entries, res.current_entry_id, res.next_entry_id);

        h2.push_snapshot(&state_with_ticks(5), "new");
        let new_id = h2
            .entries()
            .iter()
            .find(|e| e.label == "new")
            .unwrap()
            .entry_id;
        assert!(
            new_id >= next_before,
            "id {} reused (next was {})",
            new_id,
            next_before
        );
        assert!(
            !evicted.contains(&new_id),
            "id {} reused an EVICTED id",
            new_id
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pinned_and_current_survive_lowered_cap_on_load() {
        use crate::history_store::HistoryStore;
        let dir = std::env::temp_dir().join(format!(
            "ssb_pinload_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let mut h = RecordingHistory::new(10);
        for i in 0..6 {
            h.push_snapshot(&state_with_ticks(5), format!("S{}", i));
        }
        let pin_id = h.entries()[0].entry_id;
        assert!(h.set_pinned(pin_id, true));
        h.restore_index(1);
        let cur_id = h.current_entry_id();

        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(&h.to_stored_entries(), cur_id, h.next_entry_id())
            .unwrap();
        let (_s, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        let mut h2 = RecordingHistory::new(2);
        h2.apply_loaded(res.entries, res.current_entry_id, res.next_entry_id);

        assert!(
            h2.entries()
                .iter()
                .any(|e| e.entry_id == pin_id && e.pinned),
            "pinned entry must survive a lowered cap on load"
        );
        assert_eq!(
            h2.current_entry_id(),
            cur_id,
            "current entry must survive a lowered cap on load"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn all_pinned_over_cap_keeps_all() {
        let mut h = RecordingHistory::new(4);
        for i in 0..4 {
            h.push_snapshot(&state_with_ticks(10), format!("P{}", i));
        }
        let ids: Vec<u64> = h.entries().iter().map(|e| e.entry_id).collect();
        for id in &ids {
            h.set_pinned(*id, true);
        }
        h.capacity = 2;
        h.enforce_capacity();
        assert_eq!(h.len(), 4, "all-pinned kept despite cap 2");
    }

    #[test]
    fn rename_and_pin_bump_revision_only_on_change() {
        let mut h = RecordingHistory::new(8);
        h.push_snapshot(&state_with_ticks(5), "A");
        let id = h.entries()[0].entry_id;
        let r0 = h.revision();
        assert!(h.rename(id, "A2"));
        assert!(h.revision() > r0);
        let r1 = h.revision();
        assert!(h.set_pinned(id, true));
        assert!(h.revision() > r1);
        let r2 = h.revision();
        h.rename(id, "A2");
        h.set_pinned(id, true);
        assert_eq!(h.revision(), r2, "no-op meta change doesn't bump");
    }

    #[test]
    fn bridge_roundtrips_through_v2_store() {
        use crate::history_store::HistoryStore;
        let dir = std::env::temp_dir().join(format!(
            "ssb_bridge_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));

        let mut h = RecordingHistory::new(16);
        h.push_snapshot(&state_with_ticks(5), "A");
        h.push_snapshot(&state_with_ticks(7), "B");
        h.push_save_marker(&state_with_ticks(7), Path::new("run.tasrec"), None);
        let b_id = h.entries()[1].entry_id;
        h.set_pinned(b_id, true);
        h.rename(b_id, "B renamed");
        h.restore_index(1);
        let cur = h.current_entry_id();

        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(&h.to_stored_entries(), cur, h.next_entry_id())
            .unwrap();

        let (_s2, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        let mut h2 = RecordingHistory::new(16);
        h2.apply_loaded(res.entries, res.current_entry_id, res.next_entry_id);

        assert_eq!(h2.len(), h.len());
        let b2 = h2.entries().iter().find(|e| e.entry_id == b_id).unwrap();
        assert_eq!(b2.custom_name.as_deref(), Some("B renamed"));
        assert!(b2.pinned);
        assert_eq!(h2.current_entry_id(), cur);
        let max_loaded_id = h2.entries().iter().map(|e| e.entry_id).max().unwrap();
        assert!(
            h2.next_entry_id() > max_loaded_id,
            "next id ({}) must be past EVERY loaded id ({}), incl. the save marker",
            h2.next_entry_id(),
            max_loaded_id
        );
        let a2 = h2.entries().iter().find(|e| e.label == "A").unwrap();
        assert!(a2.can_restore());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_name_roundtrips_and_clears() {
        use crate::history_store::HistoryStore;
        let dir = std::env::temp_dir().join(format!(
            "ssb_name_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let mut h = RecordingHistory::new(16);
        h.push_snapshot(&state_with_ticks(5), "Recorded 0:05");
        let id = h.entries()[0].entry_id;
        assert!(h.rename(id, "  my best run  "));

        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(
                &h.to_stored_entries(),
                h.current_entry_id(),
                h.next_entry_id(),
            )
            .unwrap();
        let (_s, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        let mut h2 = RecordingHistory::new(16);
        h2.apply_loaded(res.entries, res.current_entry_id, res.next_entry_id);

        let e = h2.entries().iter().find(|e| e.entry_id == id).unwrap();
        assert_eq!(e.custom_name.as_deref(), Some("my best run"));
        assert_eq!(
            e.label, "Recorded 0:05",
            "auto label preserved alongside name"
        );

        assert!(h2.rename(id, "   "));
        assert_eq!(
            h2.entries()
                .iter()
                .find(|e| e.entry_id == id)
                .unwrap()
                .custom_name,
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn push_save_marker_bumps_revision() {
        let mut h = RecordingHistory::new(8);
        h.push_snapshot(&state_with_ticks(5), "A");
        let r = h.revision();
        h.push_save_marker(&state_with_ticks(5), Path::new("x.tasrec"), None);
        assert!(h.revision() > r, "save marker must bump revision");
    }

    #[test]
    fn unpin_triggers_eviction() {
        let mut h = RecordingHistory::new(2);
        h.push_snapshot(&state_with_ticks(5), "A");
        let a = h.entries()[0].entry_id;
        h.set_pinned(a, true);
        h.push_snapshot(&state_with_ticks(5), "B");
        h.push_snapshot(&state_with_ticks(5), "C");
        assert_eq!(h.len(), 3);
        h.set_pinned(a, false);
        assert!(
            !h.entries().iter().any(|e| e.entry_id == a),
            "unpinned-over-cap A evicted"
        );
        assert_eq!(h.entries().iter().filter(|e| !e.pinned).count(), 2);
    }

    #[test]
    fn apply_loaded_lowered_cap_trims() {
        use crate::history_store::HistoryStore;
        let dir = std::env::temp_dir().join(format!(
            "ssb_captrim_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let mut h = RecordingHistory::new(10);
        for i in 0..6 {
            h.push_snapshot(&state_with_ticks(5), format!("S{}", i));
        }
        let cur = h.current_entry_id();
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(&h.to_stored_entries(), cur, h.next_entry_id())
            .unwrap();

        let (_s, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        let mut h2 = RecordingHistory::new(3);
        h2.apply_loaded(res.entries, res.current_entry_id, res.next_entry_id);
        assert_eq!(
            h2.entries().iter().filter(|e| !e.pinned).count(),
            3,
            "lowered cap trims unpinned on load"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_undo_redo_full_cycle_restores_correct_data() {
        let mut history = RecordingHistory::new(8);
        let s1 = state_with_ticks(5);
        let s2 = state_with_ticks(15);
        let s3 = state_with_ticks(25);

        assert!(history.push_snapshot(&s1, "5 ticks"));
        assert!(history.push_snapshot(&s2, "15 ticks"));
        assert!(history.push_snapshot(&s3, "25 ticks"));

        let snap = history.undo().unwrap();
        assert_eq!(snap.recorded_count, 15);

        let snap = history.undo().unwrap();
        assert_eq!(snap.recorded_count, 5);

        assert!(history.undo().is_none());
        assert_eq!(history.undo_depth(), 0);

        let snap = history.redo().unwrap();
        assert_eq!(snap.recorded_count, 15);

        let snap = history.redo().unwrap();
        assert_eq!(snap.recorded_count, 25);

        assert!(history.redo().is_none());
        assert_eq!(history.redo_depth(), 0);
    }

    #[test]
    fn history_save_marker_after_undo_does_not_shift_selection() {
        let mut history = RecordingHistory::new(16);
        let s1 = state_with_ticks(10);
        let s2 = state_with_ticks(20);
        let s3 = state_with_ticks(30);

        assert!(history.push_snapshot(&s1, "A"));
        assert!(history.push_snapshot(&s2, "B"));
        assert!(history.push_snapshot(&s3, "C"));

        history.undo().unwrap();
        assert_eq!(history.current_index(), Some(1));

        history.push_save_marker(&s2, Path::new("test.tasrec"), None);
        assert_eq!(history.current_index(), Some(1));
        assert_eq!(history.len(), 4);
        assert_eq!(history.entries()[2].kind, HistoryEntryKind::SaveMarker);
        assert!(!history.entries()[2].can_restore());
    }

    #[test]
    fn history_capacity_eviction_under_undo_keeps_valid_cursor() {
        let mut history = RecordingHistory::new(3);
        let s1 = state_with_ticks(10);
        let s2 = state_with_ticks(20);
        let s3 = state_with_ticks(30);
        let s4 = state_with_ticks(40);

        assert!(history.push_snapshot(&s1, "A"));
        assert!(history.push_snapshot(&s2, "B"));
        assert!(history.push_snapshot(&s3, "C"));
        assert_eq!(history.len(), 3);
        assert_eq!(history.current_index(), Some(2));

        history.undo().unwrap();
        assert_eq!(history.current_index(), Some(1));

        assert!(history.push_snapshot(&s4, "D"));
        assert_eq!(history.len(), 3);
        let idx = history.current_index().unwrap();
        assert_eq!(history.entries()[idx].label, "D");
    }

    #[test]
    fn history_zero_recorded_count_is_rejected() {
        let mut history = RecordingHistory::new(8);
        let empty = tas_shared::zeroed_boxed();
        assert!(!history.push_snapshot(&empty, "Empty"));
        assert_eq!(history.len(), 0);
    }

    #[test]
    fn history_restore_index_validates_bounds() {
        let mut history = RecordingHistory::new(4);
        let s1 = state_with_ticks(10);
        assert!(history.push_snapshot(&s1, "A"));

        assert!(history.restore_index(99).is_none());
        assert_eq!(history.current_index(), Some(0));
    }

    #[test]
    fn history_mixed_workflow_rec_save_undo_load_continue() {
        let mut history = RecordingHistory::new(32);
        let s10 = state_with_ticks(10);
        let s20 = state_with_ticks(20);
        let s15 = state_with_ticks(15);
        let s_loaded = state_with_ticks(50);

        assert!(history.push_snapshot(&s10, "Recorded 0:00.10"));
        assert!(history.push_snapshot(&s20, "Recorded 0:00.20"));

        history.push_save_marker(&s20, Path::new("run.tasrec"), None);

        let snap = history.undo().unwrap();
        assert_eq!(snap.recorded_count, 10);

        assert!(history.push_snapshot(&s15, "Continued from 0:00.10, total 0:00.15"));

        assert!(history.push_loaded_snapshot(&s_loaded, Path::new("other.tasrec"), None));

        assert_eq!(history.len(), 5);
        assert_eq!(history.entries()[0].label, "Recorded 0:00.10");
        assert_eq!(history.entries()[1].label, "Recorded 0:00.20");
        assert_eq!(history.entries()[2].kind, HistoryEntryKind::SaveMarker);
        assert_eq!(
            history.entries()[3].label,
            "Continued from 0:00.10, total 0:00.15"
        );
        assert!(history.entries()[4].label.contains("other.tasrec"));
        assert_eq!(history.entries()[4].kind, HistoryEntryKind::LoadSnapshot);

        assert_eq!(history.undo_depth(), 3);
    }

    #[test]
    fn history_load_snapshot_is_undoable() {
        let mut history = RecordingHistory::new(8);
        let s1 = state_with_ticks(10);
        let s_loaded = state_with_ticks(50);

        assert!(history.push_snapshot(&s1, "Recording"));
        assert!(history.push_loaded_snapshot(&s_loaded, Path::new("loaded.tasrec"), None));

        assert!(history.undo_depth() > 0);
        let snap = history.undo().unwrap();
        assert_eq!(snap.recorded_count, 10);

        assert!(history.redo_depth() > 0);
        let snap = history.redo().unwrap();
        assert_eq!(snap.recorded_count, 50);
    }
}
