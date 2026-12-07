use std::time::{Duration, Instant};

use crate::recording::{self, RecordingHistory, RecordingSessionKind};
use crate::ui_log::UiLog;
use crate::{history_store, start_line};
use tas_shared::{TasMode, TasSharedState};

#[derive(Clone, Copy)]
pub(crate) struct CheckpointOwner {
    pub(crate) kind: RecordingSessionKind,
    pub(crate) start_tick: u32,
    pub(crate) max_recorded_count: u32,
}

pub(crate) enum BufferOperation {
    Undo,
    Redo,
    Restore {
        entry_id: Option<u64>,
        fallback: usize,
    },
    Load(std::path::PathBuf),
}

pub(crate) fn checkpoint_clear_decision(
    flush: Option<Result<(), String>>,
) -> (bool, Option<String>) {
    match flush {
        Some(Ok(())) => (true, None),
        Some(Err(e)) => (
            false,
            Some(format!(
                "[history] persist failed — keeping recovery checkpoint: {}",
                e
            )),
        ),
        None => (
            false,
            Some(
                "[history] store unavailable — keeping recovery checkpoint (no history was written)"
                    .to_string(),
            ),
        ),
    }
}

pub(crate) struct HistoryRuntime {
    pub(crate) list: RecordingHistory,
    pub(crate) dir: Option<std::path::PathBuf>,
    pub(crate) writer: Option<history_store::HistoryWriter>,
    last_persisted_revision: u64,
    last_queued_revision: u64,
    last_failed_revision: u64,
    retry_after: Option<Instant>,
    pub(crate) recovery_store: Option<recording::RecoveryStore>,
    pub(crate) recovery_writer: recording::RecoveryWriter,
}

impl HistoryRuntime {
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            list: RecordingHistory::new(cap),
            dir: None,
            writer: None,
            last_persisted_revision: 0,
            last_queued_revision: 0,
            last_failed_revision: 0,
            retry_after: None,
            recovery_store: None,
            recovery_writer: recording::RecoveryWriter::new(),
        }
    }

    pub(crate) fn open_stores(&mut self, dir: &std::path::Path) -> Vec<String> {
        let mut notices = Vec::new();
        self.writer = match history_store::HistoryWriter::open(dir.to_path_buf()) {
            Ok((writer, load)) => {
                self.list.set_blob_dir(dir.to_path_buf());
                if load.entries.is_empty() {
                    self.list.adopt_id_floor(load.next_entry_id);
                } else {
                    self.list
                        .apply_loaded(load.entries, load.current_entry_id, load.next_entry_id);
                }
                for warning in load.warnings {
                    notices.push(format!("History: {}", warning));
                }
                notices.push(format!("History store: {}", dir.display()));
                self.dir = Some(dir.to_path_buf());
                Some(writer)
            }
            Err(e) => {
                notices.push(format!("History store disabled: {}", e));
                None
            }
        };
        let backfilled = self.list.backfill_levels(start_line::level_code_from_spawn);
        if backfilled > 0 {
            notices.push(format!(
                "History: backfilled level tags on {} entries (by spawn position)",
                backfilled
            ));
        }
        self.recovery_store = recording::RecoveryStore::new().ok();
        notices
    }

    pub(crate) fn flush_on_exit(&mut self, now: Instant, log: &mut UiLog) {
        let target_revision = self.list.revision();
        self.persist_with_force(now, true, log);
        let Some(writer) = self.writer.as_ref() else {
            return;
        };
        let flush_res = writer.flush();
        for error in writer.take_errors() {
            log.push(format!("History persistence failed on exit: {error}"));
        }
        let durable = writer.durable_revision();
        self.last_persisted_revision = self.last_persisted_revision.max(durable);
        if let Err(error) = flush_res {
            log.push(format!("History flush failed on exit: {error}"));
        } else if durable < target_revision {
            log.push(format!(
                "History shutdown persist incomplete (durable {durable} < target {target_revision})"
            ));
        }
    }

    pub(crate) fn persist_if_needed(&mut self, now: Instant, log: &mut UiLog) {
        self.persist_with_force(now, false, log);
    }

    fn persist_with_force(&mut self, now: Instant, force: bool, log: &mut UiLog) {
        let revision = self.list.revision();
        let Some(writer) = self.writer.as_ref() else {
            return;
        };

        for error in writer.take_errors() {
            log.push(format!("History persistence failed: {error}"));
        }

        self.last_persisted_revision = self.last_persisted_revision.max(writer.durable_revision());
        for (id, blob) in writer.take_durable_blobs() {
            self.list.mark_durable(id, blob);
        }
        let failed = writer.failed_revision();
        if failed == 0 || self.last_persisted_revision >= failed {
            self.last_failed_revision = 0;
            self.retry_after = None;
        } else if failed != self.last_failed_revision && failed > self.last_persisted_revision {
            self.last_failed_revision = failed;
            self.last_queued_revision = self.last_persisted_revision;
            self.retry_after = Some(now + Duration::from_secs(1));
            log.push(format!(
                "[history] background persist of revision {} failed; retrying",
                failed
            ));
        }

        if revision == self.last_persisted_revision || revision == self.last_queued_revision {
            return;
        }
        if !force && self.retry_after.is_some_and(|deadline| now < deadline) {
            return;
        }
        let entries = self.list.to_stored_entries();
        let current = self.list.current_entry_id();
        let next = self.list.next_entry_id();
        if !writer.persist(entries, current, next, revision) {
            return;
        }
        self.last_failed_revision = 0;
        self.last_queued_revision = revision;
        self.retry_after = None;
    }

    pub(crate) fn clear_recovery_after_durable_persist(&mut self, now: Instant, log: &mut UiLog) {
        let target_revision = self.list.revision();
        self.persist_with_force(now, true, log);
        let flush = self.writer.as_ref().map(|writer| {
            let result = writer.flush();
            let durable_rev = writer.durable_revision();
            if result.is_ok() {
                self.last_persisted_revision = self.last_persisted_revision.max(durable_rev);
            }
            result.and_then(|()| {
                if durable_rev >= target_revision {
                    Ok(())
                } else {
                    Err(format!(
                        "history revision {} is not durable yet (durable: {})",
                        target_revision, durable_rev
                    ))
                }
            })
        });
        let (durable, notice) = checkpoint_clear_decision(flush);
        if let Some(notice) = notice {
            log.push(notice);
        }
        if let Err(error) = self.recovery_writer.flush() {
            log.push(format!("Recovery flush failed: {error}"));
        }
        if durable {
            if let Some(store) = self.recovery_store.as_mut() {
                if let Err(error) = store.clear_pending() {
                    log.push(format!(
                        "Could not clear durable recovery checkpoint: {error}"
                    ));
                }
            }
        }
    }

    pub(crate) fn needs_recovery_checkpoint(
        &mut self,
        recorded_count: u32,
        log: &mut UiLog,
    ) -> bool {
        for error in self.recovery_writer.take_errors() {
            log.push(format!("Recovery persistence failed: {error}"));
            if let Some(store) = self.recovery_store.as_mut() {
                store.retry_failed_write();
            }
        }
        self.recovery_store
            .as_ref()
            .is_some_and(|store| store.should_checkpoint(recorded_count, false))
    }

    pub(crate) fn persist_recovery_snapshot_if_needed(
        &mut self,
        snapshot: &recording::RecordingSnapshot,
        session: &recording::RecoverySessionContext,
        force: bool,
        log: &mut UiLog,
    ) {
        for error in self.recovery_writer.take_errors() {
            log.push(format!("Recovery persistence failed: {error}"));
            if let Some(store) = self.recovery_store.as_mut() {
                store.retry_failed_write();
            }
        }
        let job = match self.recovery_store.as_mut() {
            Some(store) => store.take_write_job(snapshot, session, force),
            None => None,
        };
        if let Some(job) = job {
            if !self.recovery_writer.submit(job) {
                log.push("Recovery writer unavailable; checkpoint was not queued");
                if let Some(store) = self.recovery_store.as_mut() {
                    store.retry_failed_write();
                }
            }
        }
    }

    pub(crate) fn pending_checkpoint_is_live(&self, live: &TasSharedState) -> bool {
        let Some(Ok(Some(cp))) = self.recovery_store.as_ref().map(|s| s.load_pending()) else {
            return false;
        };
        let n = cp.session.end_tick as usize;
        live.mode == TasMode::Rec as u32
            && live.recorded_count as usize >= n
            && n <= cp.snapshot.input_log.len()
            && cp.snapshot.input_log[..n] == live.input_log[..n]
    }

    pub(crate) fn recover_pending_checkpoint_matching(
        &mut self,
        owner: Option<CheckpointOwner>,
        log: &mut UiLog,
    ) -> bool {
        if self.recovery_store.is_none() {
            return false;
        }
        if let Err(error) = self.recovery_writer.flush() {
            log.push(format!("Recovery flush failed: {error}"));
        }
        let Some(store) = self.recovery_store.as_ref() else {
            return false;
        };
        let cp = match store.load_pending() {
            Ok(Some(cp)) => cp,
            Ok(None) => return false,
            Err(err) => {
                log.push(format!("Crash recovery check failed: {}", err));
                return false;
            }
        };
        if let Some(owner) = owner {
            let mine = cp.session.kind == owner.kind
                && cp.session.start_tick == owner.start_tick
                && cp.session.end_tick <= owner.max_recorded_count;
            if !mine {
                log.push(format!(
                    "Recovery checkpoint ({}) belongs to another session - kept on disk for the next launch",
                    cp.session.label
                ));
                return false;
            }
        }
        let session_label = cp.session.label.clone();
        let (start, end) = (cp.session.start_tick, cp.session.end_tick);
        let cp_level = cp.session.level.clone();
        let cp_rider = cp.session.rider_label();
        let cp_physics = cp.session.physics_label();
        if !self.list.push_snapshot_data_with_session(
            cp.snapshot,
            session_label.clone(),
            start,
            end,
            Some(cp.session.stamps),
        ) {
            return false;
        }
        if let Some(id) = self.list.entries().last().map(|e| e.entry_id) {
            self.list.set_level(id, cp_level);
            self.list.set_rider(id, cp_rider);
            self.list.set_physics(id, cp_physics);
            self.list.set_pinned(id, true);
            self.list.rename(id, "⟲".to_string());
        }
        log.push(format!(
            "Recovered an unsaved recording ({}) → pinned in history",
            session_label
        ));
        true
    }
}
