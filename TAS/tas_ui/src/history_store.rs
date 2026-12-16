use crate::recording::{HistoryEntryKind, PersistedSnapshot};
use crate::worker::CoalescingWriter;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tas_shared::TAS_MAX_TICKS;

const MAGIC: &str = "ssb-history";
const SCHEMA: u32 = 1;
const CURRENT_BLOB_FORMAT: u32 = 2;
const HASH_ALGO: &str = "crc32";

const BLOB_BYTES_PER_TICK: usize = 1 + 3 * 4;
const MAX_SNAPSHOT_BYTES: u64 = (4 + TAS_MAX_TICKS * BLOB_BYTES_PER_TICK) as u64;
const MAX_MANIFEST_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct EntryMeta {
    pub entry_id: u64,
    pub name: String,
    #[serde(default)]
    pub user_name: Option<String>,
    pub pinned: bool,
    pub kind: HistoryEntryKind,
    pub start_tick: u32,
    pub end_tick: u32,
    pub first_moving: Option<u32>,
    #[serde(default)]
    pub clock_start: Option<u32>,
    #[serde(default)]
    pub finish_time_cs: Option<u32>,
    #[serde(default)]
    pub finish_time_exact: bool,
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub physics: Option<String>,
    #[serde(default)]
    pub rider: Option<String>,
    #[serde(default)]
    pub stamps: crate::recording::IdentityStamps,
    pub created_at_iso: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct StoredEntry {
    pub meta: EntryMeta,
    pub snapshot: Option<PersistedSnapshot>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct LoadedEntry {
    pub meta: EntryMeta,
    pub snapshot: Option<PersistedSnapshot>,
    pub blob: Option<BlobRef>,
    pub available: bool,
}

#[derive(Debug, Default)]
pub struct LoadResult {
    pub entries: Vec<LoadedEntry>,
    pub current_entry_id: Option<u64>,
    pub next_entry_id: u64,
    pub warnings: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone)]
struct ManifestEntry {
    #[serde(flatten)]
    meta: EntryMeta,
    size: Option<u64>,
    checksum: Option<u32>,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    magic: String,
    schema: u32,
    blob_format: u32,
    hash_algo: String,
    next_entry_id: u64,
    current_entry_id: Option<u64>,
    entries: Vec<ManifestEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlobRef {
    pub size: u64,
    pub checksum: u32,
}

#[derive(Debug)]
pub struct HistoryStore {
    dir: PathBuf,
    referenced: HashSet<u64>,
    blobs: HashMap<u64, BlobRef>,
    unavailable: HashMap<u64, BlobRef>,
}

impl HistoryStore {
    pub fn open_lazy(dir: PathBuf) -> Result<(Self, LoadResult), String> {
        Self::open_in_with(dir, false)
    }

    #[cfg(test)]
    pub fn open_eager(dir: PathBuf) -> Result<(Self, LoadResult), String> {
        Self::open_in_with(dir, true)
    }

    fn open_in_with(dir: PathBuf, eager: bool) -> Result<(Self, LoadResult), String> {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("failed to create history dir {}: {}", dir.display(), e))?;

        let mut warnings = Vec::new();
        let disk_ids = list_blob_ids(&dir);
        let manifest = read_manifest(&dir, &mut warnings);

        let mut entries = Vec::new();
        let mut referenced = HashSet::new();
        let mut blobs = HashMap::new();
        let mut unavailable: HashMap<u64, BlobRef> = HashMap::new();
        let mut max_manifest_id = 0u64;
        let mut stored_next = 0u64;
        let mut persisted_current = None;

        if let Some(m) = &manifest {
            stored_next = m.next_entry_id;
            persisted_current = m.current_entry_id;
            for me in &m.entries {
                let id = me.meta.entry_id;
                max_manifest_id = max_manifest_id.max(id);
                if me.checksum.is_some() {
                    referenced.insert(id);
                }

                let blob_info = BlobRef {
                    size: me.size.unwrap_or(0),
                    checksum: me.checksum.unwrap_or(0),
                };
                let (snapshot, available, blob) = match me.checksum {
                    None => (None, true, None),
                    Some(expected) => {
                        let read = if eager {
                            read_blob(&dir, id, expected, me.size).map(Some)
                        } else {
                            stat_blob(&dir, id, me.size).map(|()| None)
                        };
                        match read {
                            Ok(snap) => {
                                blobs.insert(id, blob_info);
                                (snap, true, Some(blob_info))
                            }
                            Err(BlobError::Missing) => {
                                warnings.push(format!(
                                    "history entry {} ('{}') blob missing — kept but unavailable",
                                    id, me.meta.name
                                ));
                                unavailable.insert(id, blob_info);
                                (None, false, Some(blob_info))
                            }
                            Err(BlobError::Corrupt) => {
                                let _ = quarantine_blob(&dir, id);
                                warnings.push(format!(
                                    "history entry {} ('{}') blob corrupt — quarantined, unavailable",
                                    id, me.meta.name
                                ));
                                unavailable.insert(id, blob_info);
                                (None, false, Some(blob_info))
                            }
                        }
                    }
                };

                entries.push(LoadedEntry {
                    meta: me.meta.clone(),
                    snapshot,
                    blob,
                    available,
                });
            }
        }

        let manifest_present = dir.join("manifest.json").exists();
        if manifest.is_none() {
            if !disk_ids.is_empty() {
                quarantine_unmanifested_blobs(&dir, &disk_ids).map_err(|failed| {
                    format!(
                        "history manifest unusable and orphan blobs {} could not be preserved; \
                         history disabled to protect them",
                        failed
                            .iter()
                            .map(|id| id.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                })?;
                warnings.push(format!(
                    "unusable manifest — {} recording blob(s) preserved as *.tasrec.orphaned (not GC'd); re-import manually",
                    disk_ids.len()
                ));
            }
            if manifest_present {
                set_aside_unusable_manifest(&dir, &mut warnings);
            }
        }
        if manifest.is_some() {
            for id in &disk_ids {
                if !referenced.contains(id) {
                    let p = blob_path(&dir, *id);
                    if std::fs::remove_file(&p).is_ok() {
                        warnings.push(format!("removed orphan blob {}", p.display()));
                    }
                }
            }
        }

        let max_disk_id = disk_ids
            .iter()
            .copied()
            .chain(preserved_blob_ids(&dir))
            .max()
            .unwrap_or(0);
        let next_entry_id = stored_next
            .max(max_manifest_id.saturating_add(1))
            .max(max_disk_id.saturating_add(1));

        let current_entry_id = resolve_current(&entries, persisted_current, &mut warnings);

        Ok((
            Self {
                dir,
                referenced,
                blobs,
                unavailable,
            },
            LoadResult {
                entries,
                current_entry_id,
                next_entry_id,
                warnings,
            },
        ))
    }

    pub fn persist(
        &mut self,
        entries: &[StoredEntry],
        current_entry_id: Option<u64>,
        next_entry_id: u64,
    ) -> Result<(), String> {
        let desired_ids: HashSet<u64> = entries.iter().map(|e| e.meta.entry_id).collect();

        let mut manifest_entries = Vec::with_capacity(entries.len());
        for e in entries {
            let id = e.meta.entry_id;
            let info = match &e.snapshot {
                None => self
                    .blobs
                    .get(&id)
                    .or_else(|| self.unavailable.get(&id))
                    .copied(),
                Some(snap) => Some(match self.blobs.get(&id) {
                    Some(info) => *info,
                    None => {
                        let info = self.write_blob(id, snap)?;
                        self.blobs.insert(id, info);
                        info
                    }
                }),
            };
            manifest_entries.push(ManifestEntry {
                meta: e.meta.clone(),
                size: info.map(|i| i.size),
                checksum: info.map(|i| i.checksum),
            });
        }

        let manifest = Manifest {
            magic: MAGIC.to_string(),
            schema: SCHEMA,
            blob_format: CURRENT_BLOB_FORMAT,
            hash_algo: HASH_ALGO.to_string(),
            next_entry_id,
            current_entry_id,
            entries: manifest_entries,
        };
        write_manifest_atomic(&self.dir, &manifest)?;

        let removed: Vec<u64> = self
            .referenced
            .iter()
            .copied()
            .filter(|id| !desired_ids.contains(id))
            .collect();
        for id in removed {
            self.unavailable.remove(&id);
            if self.blobs.remove(&id).is_some() {
                let _ = std::fs::remove_file(blob_path(&self.dir, id));
            }
        }

        self.referenced = manifest
            .entries
            .iter()
            .filter(|m| m.checksum.is_some())
            .map(|m| m.meta.entry_id)
            .collect();
        Ok(())
    }

    fn write_blob(&self, id: u64, snapshot: &PersistedSnapshot) -> Result<BlobRef, String> {
        let bytes = serialize_raw_blob(snapshot);
        let checksum = crc32fast::hash(&bytes);
        let size = bytes.len() as u64;
        let final_path = blob_path(&self.dir, id);

        if final_path.exists() {
            quarantine_blob(&self.dir, id)?;
        }
        tas_codec::save_atomic(&final_path, &bytes)?;
        Ok(BlobRef { size, checksum })
    }

    pub fn blob_ref(&self, id: u64) -> Option<BlobRef> {
        self.blobs.get(&id).copied()
    }
}

pub fn default_history_dir() -> PathBuf {
    crate::settings::data_root_dir().join("history")
}

struct PersistJob {
    entries: Vec<StoredEntry>,
    current_entry_id: Option<u64>,
    next_entry_id: u64,
    revision: u64,
}

pub struct HistoryWriter {
    inner: CoalescingWriter<PersistJob>,
    durable_revision: Arc<AtomicU64>,
    failed_revision: Arc<AtomicU64>,
    durable_blobs: Arc<Mutex<Vec<(u64, BlobRef)>>>,
}

impl HistoryWriter {
    pub fn open(dir: PathBuf) -> Result<(Self, LoadResult), String> {
        let (mut store, load) = HistoryStore::open_lazy(dir)?;
        let durable_revision = Arc::new(AtomicU64::new(0));
        let failed_revision = Arc::new(AtomicU64::new(0));
        let durable_blobs: Arc<Mutex<Vec<(u64, BlobRef)>>> = Arc::default();
        let worker_durable_revision = Arc::clone(&durable_revision);
        let worker_failed_revision = Arc::clone(&failed_revision);
        let worker_durable_blobs = Arc::clone(&durable_blobs);
        let inner = CoalescingWriter::spawn("history", move |job: PersistJob| {
            match store.persist(&job.entries, job.current_entry_id, job.next_entry_id) {
                Ok(()) => {
                    let refs: Vec<(u64, BlobRef)> = job
                        .entries
                        .iter()
                        .filter(|e| e.snapshot.is_some())
                        .filter_map(|e| {
                            store
                                .blob_ref(e.meta.entry_id)
                                .map(|b| (e.meta.entry_id, b))
                        })
                        .collect();
                    if !refs.is_empty() {
                        if let Ok(mut pending) = worker_durable_blobs.lock() {
                            pending.extend(refs);
                        }
                    }
                    worker_durable_revision.store(job.revision, Ordering::Release);
                    worker_failed_revision.store(0, Ordering::Release);
                    Ok(())
                }
                Err(e) => {
                    worker_failed_revision.store(job.revision, Ordering::Release);
                    Err(e)
                }
            }
        })?;
        Ok((
            Self {
                inner,
                durable_revision,
                failed_revision,
                durable_blobs,
            },
            load,
        ))
    }

    pub fn persist(
        &self,
        entries: Vec<StoredEntry>,
        current_entry_id: Option<u64>,
        next_entry_id: u64,
        revision: u64,
    ) -> bool {
        self.failed_revision.store(0, Ordering::Release);
        self.inner.submit(PersistJob {
            entries,
            current_entry_id,
            next_entry_id,
            revision,
        })
    }

    pub fn durable_revision(&self) -> u64 {
        self.durable_revision.load(Ordering::Acquire)
    }

    pub fn failed_revision(&self) -> u64 {
        self.failed_revision.load(Ordering::Acquire)
    }

    pub fn take_durable_blobs(&self) -> Vec<(u64, BlobRef)> {
        self.durable_blobs
            .lock()
            .map(|mut pending| std::mem::take(&mut *pending))
            .unwrap_or_default()
    }

    pub fn flush(&self) -> Result<(), String> {
        self.inner.flush()
    }

    pub fn take_errors(&self) -> Vec<String> {
        self.inner.take_errors()
    }
}

enum BlobError {
    Missing,
    Corrupt,
}

fn blob_path(dir: &Path, id: u64) -> PathBuf {
    dir.join(format!("{}.tasrec", id))
}

fn read_blob(
    dir: &Path,
    id: u64,
    expected_checksum: u32,
    expected_size: Option<u64>,
) -> Result<PersistedSnapshot, BlobError> {
    let path = blob_path(dir, id);

    stat_blob(dir, id, expected_size)?;

    let bytes = std::fs::read(&path).map_err(|_| BlobError::Missing)?;
    if crc32fast::hash(&bytes) != expected_checksum {
        return Err(BlobError::Corrupt);
    }

    let snapshot = parse_raw_blob(&bytes).ok_or(BlobError::Corrupt)?;
    snapshot.validate().map_err(|_| BlobError::Corrupt)?;
    Ok(snapshot)
}

fn stat_blob(dir: &Path, id: u64, expected_size: Option<u64>) -> Result<(), BlobError> {
    let meta = std::fs::metadata(blob_path(dir, id)).map_err(|_| BlobError::Missing)?;
    let len = meta.len();
    if len > MAX_SNAPSHOT_BYTES {
        return Err(BlobError::Corrupt);
    }
    if let Some(sz) = expected_size {
        if len != sz {
            return Err(BlobError::Corrupt);
        }
    }
    Ok(())
}

pub fn load_blob(dir: &Path, id: u64, blob: BlobRef) -> Result<PersistedSnapshot, String> {
    match read_blob(dir, id, blob.checksum, Some(blob.size)) {
        Ok(snapshot) => Ok(snapshot),
        Err(BlobError::Missing) => Err(format!("blob {} missing", blob_path(dir, id).display())),
        Err(BlobError::Corrupt) => {
            let _ = quarantine_blob(dir, id);
            Err(format!(
                "blob {} corrupt (quarantined)",
                blob_path(dir, id).display()
            ))
        }
    }
}

fn serialize_raw_blob(snapshot: &PersistedSnapshot) -> Vec<u8> {
    let count = snapshot.recorded_count as usize;
    let mut out = Vec::with_capacity(4 + count * BLOB_BYTES_PER_TICK);
    out.extend_from_slice(&snapshot.recorded_count.to_le_bytes());
    out.extend_from_slice(&snapshot.input_log);
    for c in &snapshot.rec_coords {
        out.extend_from_slice(&c[0].to_le_bytes());
        out.extend_from_slice(&c[1].to_le_bytes());
        out.extend_from_slice(&c[2].to_le_bytes());
    }
    out
}

fn parse_raw_blob(bytes: &[u8]) -> Option<PersistedSnapshot> {
    if bytes.len() < 4 {
        return None;
    }
    let count = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    if count > TAS_MAX_TICKS {
        return None;
    }
    if bytes.len() != 4 + count * BLOB_BYTES_PER_TICK {
        return None;
    }
    let input_end = 4 + count;
    let input_log = bytes[4..input_end].to_vec();
    let mut rec_coords = Vec::with_capacity(count);
    let (chunks, _) = bytes[input_end..].as_chunks::<12>();
    for chunk in chunks {
        rec_coords.push([
            f32::from_le_bytes(chunk[0..4].try_into().ok()?),
            f32::from_le_bytes(chunk[4..8].try_into().ok()?),
            f32::from_le_bytes(chunk[8..12].try_into().ok()?),
        ]);
    }
    Some(PersistedSnapshot {
        recorded_count: count as u32,
        input_log,
        rec_coords,
    })
}

fn quarantine_unmanifested_blobs(dir: &Path, ids: &[u64]) -> Result<(), Vec<u64>> {
    let mut failed = Vec::new();
    for &id in ids {
        let to = dir.join(format!("{}.tasrec.orphaned", id));
        if preserve_file(&blob_path(dir, id), &to).is_err() {
            failed.push(id);
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed)
    }
}

fn set_aside_unusable_manifest(dir: &Path, warnings: &mut Vec<String>) {
    if preserve_file(
        &dir.join("manifest.json"),
        &dir.join("manifest.corrupt.json"),
    )
    .is_err()
    {
        warnings.push("unusable manifest could not be set aside".to_string());
    }
}

fn quarantine_blob(dir: &Path, id: u64) -> Result<(), String> {
    let from = blob_path(dir, id);
    let to = dir.join(format!("{}.tasrec.corrupt", id));
    preserve_file(&from, &to).map_err(|e| format!("failed to preserve {}: {e}", from.display()))
}

fn preserve_file(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut source = std::fs::File::open(from)?;
    for attempt in 0u64.. {
        let destination = if attempt == 0 {
            to.to_path_buf()
        } else {
            to.with_file_name(format!(
                "{}.{}",
                to.file_name().unwrap().to_string_lossy(),
                attempt
            ))
        };
        let mut output = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && destination.is_file() => {
                continue
            }
            Err(e) => return Err(e),
        };
        let result = std::io::copy(&mut source, &mut output).and_then(|_| output.sync_all());
        drop(output);
        if let Err(error) = result {
            let _ = std::fs::remove_file(destination);
            return Err(error);
        }
        drop(source);
        return std::fs::remove_file(from);
    }
    unreachable!()
}

fn preserved_blob_ids(dir: &Path) -> Vec<u64> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let (id, suffix) = name.split_once(".tasrec.")?;
            (suffix.starts_with("orphaned") || suffix.starts_with("corrupt"))
                .then(|| id.parse().ok())
                .flatten()
        })
        .collect()
}

fn list_blob_ids(dir: &Path) -> Vec<u64> {
    let mut ids = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if let Some(stem) = name.strip_suffix(".tasrec") {
                if let Ok(id) = stem.parse::<u64>() {
                    ids.push(id);
                }
            }
        }
    }
    ids
}

fn read_manifest(dir: &Path, warnings: &mut Vec<String>) -> Option<Manifest> {
    let path = dir.join("manifest.json");
    if !path.exists() {
        return None;
    }
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > MAX_MANIFEST_BYTES {
            warnings.push(format!(
                "manifest too large ({} bytes) — ignored, blobs preserved",
                meta.len()
            ));
            return None;
        }
    }
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            warnings.push(format!("manifest unreadable: {}", e));
            return None;
        }
    };
    let manifest: Manifest = match serde_json::from_slice(&bytes) {
        Ok(m) => m,
        Err(e) => {
            warnings.push(format!("manifest corrupt: {}", e));
            return None;
        }
    };
    if manifest.magic != MAGIC
        || manifest.schema != SCHEMA
        || manifest.blob_format != CURRENT_BLOB_FORMAT
        || manifest.hash_algo != HASH_ALGO
    {
        warnings.push(format!(
            "manifest incompatible (magic={}, schema={}, blob_format={}, hash_algo={}) — ignored",
            manifest.magic, manifest.schema, manifest.blob_format, manifest.hash_algo
        ));
        return None;
    }
    Some(manifest)
}

fn write_manifest_atomic(dir: &Path, manifest: &Manifest) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(manifest)
        .map_err(|e| format!("failed to serialize manifest: {}", e))?;
    tas_codec::save_atomic(&dir.join("manifest.json"), &json)
}

fn resolve_current(
    entries: &[LoadedEntry],
    persisted: Option<u64>,
    warnings: &mut Vec<String>,
) -> Option<u64> {
    let target = persisted?;
    let pos = entries.iter().position(|e| e.meta.entry_id == target)?;
    let restorable = |e: &LoadedEntry| e.available && (e.snapshot.is_some() || e.blob.is_some());
    if restorable(&entries[pos]) {
        return Some(target);
    }
    let found = entries[..pos]
        .iter()
        .rev()
        .chain(&entries[pos + 1..])
        .find(|e| restorable(e))
        .map(|e| e.meta.entry_id);
    warnings.push(match found {
        Some(id) => format!("current entry {} unavailable — resolved to {}", target, id),
        None => format!(
            "current entry {} unavailable — no restorable entry left",
            target
        ),
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_quarantine_preserves_both_generations_and_id_floor() {
        let dir = tmp_dir("repeat_quarantine");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(blob_path(&dir, 7), b"first").unwrap();
        HistoryStore::open_lazy(dir.clone()).unwrap();
        let (_, load) = HistoryStore::open_lazy(dir.clone()).unwrap();
        assert!(load.next_entry_id > 7);
        std::fs::write(blob_path(&dir, 7), b"second").unwrap();
        HistoryStore::open_lazy(dir.clone()).unwrap();
        assert_eq!(
            std::fs::read(dir.join("7.tasrec.orphaned")).unwrap(),
            b"first"
        );
        assert_eq!(
            std::fs::read(dir.join("7.tasrec.orphaned.1")).unwrap(),
            b"second"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    fn tmp_dir(tag: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "ssb_hist_v2_{}_{}_{}",
            tag,
            std::process::id(),
            nonce
        ))
    }

    fn snap(count: u32, fill: u8) -> PersistedSnapshot {
        PersistedSnapshot {
            recorded_count: count,
            input_log: vec![fill; count as usize],
            rec_coords: vec![[fill as f32, 0.0, 1.0]; count as usize],
        }
    }

    fn meta(id: u64, name: &str, pinned: bool, kind: HistoryEntryKind, count: u32) -> EntryMeta {
        EntryMeta {
            entry_id: id,
            name: name.to_string(),
            user_name: None,
            pinned,
            kind,
            start_tick: 0,
            end_tick: count,
            first_moving: None,
            clock_start: None,
            finish_time_cs: None,
            finish_time_exact: false,
            level: None,
            physics: None,
            rider: None,
            stamps: crate::recording::IdentityStamps::default(),
            created_at_iso: "2026-06-06T00:00:00+00:00".to_string(),
        }
    }

    fn entry(id: u64, name: &str, pinned: bool, count: u32) -> StoredEntry {
        StoredEntry {
            meta: meta(id, name, pinned, HistoryEntryKind::Snapshot, count),
            snapshot: Some(snap(count, id as u8)),
        }
    }

    fn marker(id: u64, name: &str) -> StoredEntry {
        StoredEntry {
            meta: meta(id, name, false, HistoryEntryKind::SaveMarker, 0),
            snapshot: None,
        }
    }

    fn mtime(path: &Path) -> std::time::SystemTime {
        std::fs::metadata(path).unwrap().modified().unwrap()
    }

    #[test]
    fn history_writer_advances_revision_only_after_durable_commit() {
        let dir = tmp_dir("writer_revision");
        let (writer, _) = HistoryWriter::open(dir.clone()).unwrap();
        assert!(writer.persist(vec![entry(1, "A", false, 3)], Some(1), 2, 42));
        writer.flush().unwrap();
        assert_eq!(writer.durable_revision(), 42);
        assert_eq!(writer.failed_revision(), 0);
        assert!(writer.take_errors().is_empty());
        drop(writer);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn history_writer_reports_failed_revision_without_marking_it_durable() {
        let dir = tmp_dir("writer_failed_revision");
        let (writer, _) = HistoryWriter::open(dir.clone()).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(writer.persist(vec![entry(1, "A", false, 3)], Some(1), 2, 7));
        assert!(writer.flush().is_err());
        assert_eq!(writer.durable_revision(), 0);
        assert_eq!(writer.failed_revision(), 7);
        assert_eq!(
            writer.take_errors().len(),
            1,
            "the failure reaches the UI log"
        );
    }

    #[test]
    fn lazy_open_defers_blobs_and_persist_keeps_them() {
        let dir = tmp_dir("lazy");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        let entries = vec![
            entry(1, "A", false, 3),
            entry(2, "B", true, 5),
            marker(3, "saved"),
        ];
        store.persist(&entries, Some(2), 4).unwrap();
        drop(store);

        let (mut lazy, res) = HistoryStore::open_lazy(dir.clone()).unwrap();
        assert_eq!(res.entries.len(), 3);
        assert!(res.entries[0].snapshot.is_none() && res.entries[0].available);
        let blob1 = res.entries[0].blob.expect("lazy row carries its blob ref");
        assert!(res.entries[2].blob.is_none(), "marker has no blob");
        assert_eq!(lazy.blob_ref(1), Some(blob1));
        assert_eq!(res.current_entry_id, Some(2));

        let before = std::fs::read(blob_path(&dir, 1)).unwrap();
        let again = vec![
            StoredEntry {
                snapshot: None,
                ..entry(1, "A", false, 3)
            },
            StoredEntry {
                snapshot: None,
                ..entry(2, "B", true, 5)
            },
            marker(3, "saved"),
        ];
        lazy.persist(&again, Some(2), 4).unwrap();
        assert_eq!(std::fs::read(blob_path(&dir, 1)).unwrap(), before);
        assert!(blob_path(&dir, 2).exists());

        assert_eq!(
            load_blob(&dir, 1, blob1).unwrap(),
            entries[0].snapshot.clone().unwrap()
        );
        assert_loads_as(&dir, &entries, Some(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_blob_quarantines_corrupt_blob() {
        let dir = tmp_dir("lazy_corrupt");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(&[entry(1, "A", false, 4)], Some(1), 2)
            .unwrap();
        drop(store);
        let (_lazy, res) = HistoryStore::open_lazy(dir.clone()).unwrap();
        assert!(res.entries[0].available, "lazy open only stats the file");
        let blob = res.entries[0].blob.unwrap();
        let p = blob_path(&dir, 1);
        let mut bytes = std::fs::read(&p).unwrap();
        bytes[4] ^= 0xFF;
        std::fs::write(&p, &bytes).unwrap();
        assert!(load_blob(&dir, 1, blob).is_err());
        assert!(!p.exists(), "corrupt blob quarantined on demand");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn assert_loads_as(dir: &Path, desired: &[StoredEntry], cursor: Option<u64>) {
        let (_store, res) = HistoryStore::open_eager(dir.to_path_buf()).unwrap();
        assert_eq!(res.entries.len(), desired.len(), "entry count");
        for (got, want) in res.entries.iter().zip(desired.iter()) {
            assert_eq!(got.meta, want.meta);
            assert_eq!(
                got.snapshot, want.snapshot,
                "snapshot for {}",
                want.meta.entry_id
            );
            assert!(got.available);
        }
        assert_eq!(res.current_entry_id, cursor);
    }

    #[test]
    fn roundtrip_empty() {
        let dir = tmp_dir("empty");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store.persist(&[], None, 0).unwrap();
        assert_loads_as(&dir, &[], None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn append_writes_only_the_new_blob() {
        let dir = tmp_dir("append");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        let mut entries = vec![entry(1, "A", false, 3), entry(2, "B", false, 3)];
        store.persist(&entries, Some(2), 3).unwrap();
        let (t1, t2) = (mtime(&blob_path(&dir, 1)), mtime(&blob_path(&dir, 2)));
        std::thread::sleep(std::time::Duration::from_millis(20));
        entries.push(entry(3, "C", false, 3));
        store.persist(&entries, Some(3), 4).unwrap();
        assert!(blob_path(&dir, 3).exists());
        store.persist(&entries, Some(3), 4).unwrap();
        assert_eq!(mtime(&blob_path(&dir, 1)), t1);
        assert_eq!(mtime(&blob_path(&dir, 2)), t2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removed_entry_deletes_blob() {
        let dir = tmp_dir("rm");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        let entries = vec![entry(1, "A", false, 3), entry(2, "B", false, 3)];
        store.persist(&entries, Some(2), 3).unwrap();
        let trimmed = vec![entry(2, "B", false, 3)];
        store.persist(&trimmed, Some(2), 3).unwrap();
        assert!(!blob_path(&dir, 1).exists());
        assert!(blob_path(&dir, 2).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn marker_has_no_blob() {
        let dir = tmp_dir("marker");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store.persist(&[marker(1, "saved")], None, 2).unwrap();
        assert!(!blob_path(&dir, 1).exists());
        assert_loads_as(&dir, &[marker(1, "saved")], None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_blob_marks_unavailable_no_crash() {
        let dir = tmp_dir("missing");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(
                &[entry(1, "A", false, 3), entry(2, "B", false, 3)],
                Some(2),
                3,
            )
            .unwrap();
        std::fs::remove_file(blob_path(&dir, 1)).unwrap();
        let (_s, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert_eq!(res.entries.len(), 2, "bad entry still listed");
        assert!(!res.entries[0].available);
        assert!(res.entries[1].available);
        assert!(!res.warnings.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_blob_quarantined() {
        let dir = tmp_dir("corrupt");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(&[entry(1, "A", false, 3)], Some(1), 2)
            .unwrap();
        std::fs::write(blob_path(&dir, 1), b"garbage").unwrap();
        let (_s, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert!(!res.entries[0].available);
        assert!(
            dir.join("1.tasrec.corrupt").exists(),
            "corrupt blob quarantined"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn next_entry_id_never_reuses_and_respects_disk() {
        let dir = tmp_dir("nextid");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(&[entry(2, "A", false, 3)], Some(2), 100)
            .unwrap();
        let (_s, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert_eq!(
            res.next_entry_id, 100,
            "authoritative stored next_entry_id wins"
        );
        std::fs::write(blob_path(&dir, 250), b"x").unwrap();
        let (_s, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert!(res.next_entry_id >= 251, "next id past stray disk blob");
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
    }

    #[test]
    fn fuzz_disk_always_matches_model() {
        let dir = tmp_dir("fuzz");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        let mut model: Vec<StoredEntry> = Vec::new();
        let mut current: Option<u64> = None;
        let mut next_id: u64 = 1;
        let mut rng = Rng(0x9e3779b97f4a7c15);

        for _ in 0..200 {
            match rng.below(7) {
                0 | 1 => {
                    if model.len() < 20 {
                        let id = next_id;
                        next_id += 1;
                        model.push(entry(id, &format!("e{}", id), false, 1 + (id % 4) as u32));
                    }
                }
                2 => {
                    if model.len() < 20 {
                        let id = next_id;
                        next_id += 1;
                        model.push(marker(id, &format!("m{}", id)));
                    }
                }
                3 => {
                    if !model.is_empty() {
                        let idx = rng.below(model.len() as u64) as usize;
                        let removed = model.remove(idx).meta.entry_id;
                        if current == Some(removed) {
                            current = None;
                        }
                    }
                }
                4 => {
                    if !model.is_empty() {
                        let idx = rng.below(model.len() as u64) as usize;
                        model[idx].meta.name = format!("r{}", rng.next() % 1000);
                    }
                }
                5 => {
                    if !model.is_empty() {
                        let idx = rng.below(model.len() as u64) as usize;
                        model[idx].meta.pinned = !model[idx].meta.pinned;
                    }
                }
                _ => {
                    let cands: Vec<u64> = model
                        .iter()
                        .filter(|e| e.snapshot.is_some())
                        .map(|e| e.meta.entry_id)
                        .collect();
                    current = if cands.is_empty() {
                        None
                    } else {
                        Some(cands[rng.below(cands.len() as u64) as usize])
                    };
                }
            }

            store.persist(&model, current, next_id).unwrap();
            assert_loads_as(&dir, &model, current);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fault_injection_never_crashes_and_recovers() {
        let dir = tmp_dir("faults");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        let mut rng = Rng(0x00C0FFEE);
        let mut next_id = 1u64;

        for _ in 0..50 {
            let n = 3 + rng.below(6);
            let ids: Vec<u64> = (0..n)
                .map(|_| {
                    let id = next_id;
                    next_id += 1;
                    id
                })
                .collect();
            let model: Vec<StoredEntry> = ids
                .iter()
                .map(|&id| entry(id, &format!("e{}", id), false, 2))
                .collect();
            store.persist(&model, Some(ids[0]), next_id).unwrap();

            match rng.below(5) {
                0 => {
                    let _ = std::fs::remove_file(blob_path(&dir, ids[rng.below(n) as usize]));
                }
                1 => {
                    let _ = std::fs::write(blob_path(&dir, ids[rng.below(n) as usize]), b"corrupt");
                }
                2 => {
                    let _ = std::fs::write(dir.join("manifest.json"), b"{ not valid json");
                }
                3 => {
                    let _ = std::fs::write(dir.join("manifest.json.tmp"), b"junk");
                }
                _ => {}
            }

            let (s2, res) = HistoryStore::open_eager(dir.clone()).unwrap();
            assert!(
                res.next_entry_id >= *ids.last().unwrap(),
                "next_entry_id {} regressed below last issued id {}",
                res.next_entry_id,
                ids.last().unwrap()
            );
            for e in &res.entries {
                if e.available {
                    assert_eq!(e.meta.kind, HistoryEntryKind::Snapshot);
                }
            }
            store = s2;
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crash_after_blob_before_manifest_is_clean() {
        let dir = tmp_dir("crashblob");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        let committed = vec![entry(1, "A", false, 3), entry(2, "B", false, 3)];
        store.persist(&committed, Some(2), 3).unwrap();
        std::fs::write(blob_path(&dir, 3), b"halfwritten").unwrap();

        let (_s, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert_eq!(res.entries.len(), 2, "only committed entries");
        assert_eq!(res.entries[0].meta.entry_id, 1);
        assert_eq!(res.entries[1].meta.entry_id, 2);
        assert!(!blob_path(&dir, 3).exists(), "orphan blob GC'd");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stray_manifest_tmp_is_ignored() {
        let dir = tmp_dir("straytmp");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        let entries = vec![entry(1, "A", false, 3)];
        store.persist(&entries, Some(1), 2).unwrap();
        std::fs::write(dir.join("manifest.json.tmp"), b"{ garbage").unwrap();
        assert_loads_as(&dir, &entries, Some(1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cursor_resolves_when_current_unavailable() {
        let dir = tmp_dir("cursor");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(
                &[
                    entry(1, "A", false, 3),
                    entry(2, "B", false, 3),
                    entry(3, "C", false, 3),
                ],
                Some(2),
                4,
            )
            .unwrap();
        std::fs::remove_file(blob_path(&dir, 2)).unwrap();
        let (_s, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert_eq!(res.current_entry_id, Some(1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_manifest_preserves_blobs() {
        let dir = tmp_dir("corruptman");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(
                &[entry(1, "A", false, 3), entry(2, "B", false, 3)],
                Some(2),
                3,
            )
            .unwrap();
        let blob1 = std::fs::read(blob_path(&dir, 1)).unwrap();
        let blob2 = std::fs::read(blob_path(&dir, 2)).unwrap();
        std::fs::write(dir.join("manifest.json"), b"{ not valid json").unwrap();
        let (mut store2, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert!(res.entries.is_empty(), "unusable manifest -> no entries");
        assert!(
            res.warnings.iter().any(|w| w.contains("preserved")),
            "quarantine warning, got: {:?}",
            res.warnings
        );
        assert!(
            !blob_path(&dir, 1).exists(),
            "quarantined blob no longer at its live path"
        );
        store2.persist(&[], None, res.next_entry_id).unwrap();
        let (_s3, res3) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert!(res3.entries.is_empty());
        assert_eq!(
            std::fs::read(dir.join("1.tasrec.orphaned")).unwrap(),
            blob1,
            "quarantined bytes survive persist + reopen"
        );
        assert_eq!(
            std::fs::read(dir.join("2.tasrec.orphaned")).unwrap(),
            blob2,
            "quarantined bytes survive persist + reopen"
        );
        assert!(
            dir.join("manifest.corrupt.json").exists(),
            "bad manifest set aside, not silently overwritten"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn quarantine_failure_disables_store_until_released() {
        let dir = tmp_dir("quarfail");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(
                &[entry(1, "A", false, 3), entry(2, "B", false, 3)],
                Some(2),
                3,
            )
            .unwrap();
        let blob1 = std::fs::read(blob_path(&dir, 1)).unwrap();
        let blob2 = std::fs::read(blob_path(&dir, 2)).unwrap();
        std::fs::write(dir.join("manifest.json"), b"{ not valid json").unwrap();
        std::fs::create_dir_all(dir.join("2.tasrec.orphaned")).unwrap();
        let err = HistoryStore::open_eager(dir.clone()).unwrap_err();
        assert!(err.contains('2'), "names the unprotected blob, got: {err}");
        assert!(dir.join("1.tasrec.orphaned").exists());
        assert!(blob_path(&dir, 2).exists());
        assert!(dir.join("manifest.json").exists());
        assert!(!dir.join("manifest.corrupt.json").exists());
        std::fs::remove_dir_all(dir.join("2.tasrec.orphaned")).unwrap();
        let (mut store2, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert!(res.entries.is_empty());
        store2.persist(&[], None, res.next_entry_id).unwrap();
        let (_s3, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert_eq!(std::fs::read(dir.join("1.tasrec.orphaned")).unwrap(), blob1);
        assert_eq!(std::fs::read(dir.join("2.tasrec.orphaned")).unwrap(), blob2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_manifest_blobs_are_quarantined_not_freed() {
        let dir = tmp_dir("nomanifest");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(&[entry(1, "A", false, 3)], Some(1), 2)
            .unwrap();
        let blob1 = std::fs::read(blob_path(&dir, 1)).unwrap();
        drop(store);
        std::fs::remove_file(dir.join("manifest.json")).unwrap();
        let (mut store2, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert!(res.entries.is_empty());
        assert!(res.warnings.iter().any(|w| w.contains("preserved")));
        store2.persist(&[], None, res.next_entry_id).unwrap();
        let (_s3, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert_eq!(std::fs::read(dir.join("1.tasrec.orphaned")).unwrap(), blob1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unavailable_entry_not_demoted_to_marker_on_repersist() {
        let dir = tmp_dir("undemote");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(
                &[entry(1, "A", false, 3), entry(2, "B", false, 3)],
                Some(2),
                3,
            )
            .unwrap();
        std::fs::remove_file(blob_path(&dir, 1)).unwrap();

        let (mut store2, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert!(!res.entries[0].available, "1 unavailable on load");

        let e1_none = StoredEntry {
            snapshot: None,
            ..entry(1, "A", false, 3)
        };
        store2
            .persist(&[e1_none, entry(2, "B", false, 3)], Some(2), 3)
            .unwrap();

        let (_s3, res3) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert!(
            !res3.entries[0].available,
            "preserved as missing-blob entry, not demoted to a marker"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn blob_size_mismatch_rejected_without_reading() {
        let dir = tmp_dir("sizemismatch");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store
            .persist(&[entry(1, "A", false, 4)], Some(1), 2)
            .unwrap();
        let mut bytes = std::fs::read(blob_path(&dir, 1)).unwrap();
        bytes.extend_from_slice(&[0u8; 32]);
        std::fs::write(blob_path(&dir, 1), &bytes).unwrap();

        let (_s, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert!(
            !res.entries[0].available,
            "size-mismatched blob is unavailable"
        );
        assert!(dir.join("1.tasrec.corrupt").exists(), "quarantined");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn marker_row_does_not_protect_stray_blob() {
        let dir = tmp_dir("markerstray");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        store.persist(&[marker(1, "saved")], None, 2).unwrap();
        std::fs::write(blob_path(&dir, 1), b"stray").unwrap();
        let (_s, _res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert!(
            !blob_path(&dir, 1).exists(),
            "stray blob at a marker id must be GC'd, not protected"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn blobs_use_raw_format() {
        let dir = tmp_dir("rawfmt");
        let (mut store, _) = HistoryStore::open_eager(dir.clone()).unwrap();
        let e = entry(1, "A", false, 5);
        store.persist(std::slice::from_ref(&e), Some(1), 2).unwrap();
        let len = std::fs::metadata(blob_path(&dir, 1)).unwrap().len();
        assert_eq!(len, (4 + 5 * BLOB_BYTES_PER_TICK) as u64);
        assert_loads_as(&dir, &[e], Some(1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn older_manifest_rows_load_with_defaults() {
        let dir = tmp_dir("oldrows");
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = serialize_raw_blob(&snap(2, 1));
        std::fs::write(blob_path(&dir, 1), &bytes).unwrap();
        let manifest = serde_json::json!({
            "magic": MAGIC, "schema": SCHEMA, "blob_format": CURRENT_BLOB_FORMAT,
            "hash_algo": HASH_ALGO, "next_entry_id": 2, "current_entry_id": 1,
            "entries": [{
                "entry_id": 1, "name": "A", "pinned": false, "kind": "snapshot",
                "start_tick": 0, "end_tick": 2, "first_moving": null,
                "created_at_iso": "2026-06-06T00:00:00+00:00",
                "size": bytes.len(), "checksum": crc32fast::hash(&bytes), "blob_format": 2
            }]
        });
        std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
        let (_s, res) = HistoryStore::open_eager(dir.clone()).unwrap();
        assert_eq!(res.entries.len(), 1);
        assert!(res.entries[0].available);
        assert_eq!(res.entries[0].meta.level, None);
        assert_eq!(res.entries[0].meta.user_name, None);
        assert_eq!(res.entries[0].snapshot.as_ref().unwrap(), &snap(2, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
