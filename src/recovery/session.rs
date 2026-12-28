//! Runtime checkpoints for the crash recovery journal.
//!
//! The reducer stays pure. This type owns the wall clock, the session identity
//! and the decision to write, so the interactive runtime only has to say "look
//! at the current buffers" and "the session is ending".

use super::{
    RecoveryJournal, RecoverySlot, content_signature, create_recovery_dir, has_recovery_content,
    structure_signature,
};
use crate::buffer::BufferManager;
use crate::diagnostics::Diagnostic;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Ordinary typing is checkpointed at most this often. Structural changes
/// (new tab, close tab, split, save path) bypass the throttle.
pub const CHECKPOINT_INTERVAL: Duration = Duration::from_secs(2);

/// Startup outcome for the workbench's single recovery slot.
#[derive(Debug)]
pub enum RecoveryStartup {
    /// Recovery was disabled before touching any local state.
    Disabled,
    /// Another process owns the slot.
    Busy,
    /// This workbench owns the slot, with a possible previous draft to review.
    Ready(RecoverySession, Option<Box<RecoveryJournal>>),
}

/// Snapshot of a due recovery checkpoint ready to persist on a background thread.
///
/// Checkpoints share the session's exclusive writer lock and a monotonic sequence
/// counter, so concurrent background writes are serialized and a superseded
/// snapshot never overwrites a newer checkpoint or clean exit.
#[derive(Debug)]
pub struct PendingCheckpoint {
    slot: Arc<Mutex<RecoverySlot>>,
    latest_seq: Arc<AtomicU64>,
    completed_seq: Arc<AtomicU64>,
    has_journal_on_disk: Arc<AtomicBool>,
    write_failed: Arc<AtomicBool>,
    seq: u64,
    journal: RecoveryJournal,
    completed: bool,
}

impl PendingCheckpoint {
    /// Writes this checkpoint atomically unless a newer checkpoint or clean exit
    /// has already superseded it.
    ///
    /// Returns `Ok(true)` when bytes were published to disk, or `Ok(false)` when
    /// skipped as stale.
    pub fn write(mut self) -> Result<bool, Diagnostic> {
        if self.latest_seq.load(Ordering::Acquire) != self.seq {
            self.finish_tracking();
            return Ok(false);
        }
        let result = {
            let slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
            if self.latest_seq.load(Ordering::Acquire) != self.seq {
                None
            } else {
                let res = self.journal.save_owned(&slot);
                if res.is_ok() {
                    self.has_journal_on_disk.store(true, Ordering::Release);
                } else {
                    self.write_failed.store(true, Ordering::Release);
                }
                Some(res)
            }
        };
        self.finish_tracking();
        match result {
            Some(res) => res.map(|_| true),
            None => Ok(false),
        }
    }

    fn finish_tracking(&mut self) {
        if !self.completed {
            self.completed = true;
            self.completed_seq.fetch_max(self.seq, Ordering::AcqRel);
        }
    }
}

impl Drop for PendingCheckpoint {
    fn drop(&mut self) {
        self.finish_tracking();
    }
}

/// Owns recovery persistence for one interactive session.
#[derive(Debug)]
pub struct RecoverySession {
    dir: PathBuf,
    slot: Arc<Mutex<RecoverySlot>>,
    session_id: String,
    started_at: String,
    pending: bool,
    has_journal_on_disk: Arc<AtomicBool>,
    /// A copy did not reach the disk, so its content is due again.
    write_failed: Arc<AtomicBool>,
    latest_seq: Arc<AtomicU64>,
    completed_seq: Arc<AtomicU64>,
    last_write: Option<Instant>,
    last_structure: Option<u64>,
    last_content: Option<u64>,
}

impl RecoverySession {
    /// Claims the slot before loading, preserving or retiring a previous journal.
    pub fn start(dir: PathBuf, enabled: bool) -> Result<RecoveryStartup, Diagnostic> {
        if !enabled {
            return Ok(RecoveryStartup::Disabled);
        }
        create_recovery_dir(&dir)?;
        let Some(slot) = RecoverySlot::try_claim(&dir)? else {
            return Ok(RecoveryStartup::Busy);
        };
        let previous = match RecoveryJournal::load_from_disk(&dir)? {
            Some(journal) if journal.has_recoverable_content() => Some(Box::new(journal)),
            Some(_) => {
                slot.discard()?;
                None
            }
            None => None,
        };
        let now = chrono::Local::now();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let has_journal = previous.is_some();
        let session = Self {
            dir: slot.dir.clone(),
            slot: Arc::new(Mutex::new(slot)),
            session_id: format!("{}-{nanos}", std::process::id()),
            started_at: now.to_rfc3339(),
            pending: has_journal,
            has_journal_on_disk: Arc::new(AtomicBool::new(has_journal)),
            write_failed: Arc::new(AtomicBool::new(false)),
            latest_seq: Arc::new(AtomicU64::new(0)),
            completed_seq: Arc::new(AtomicU64::new(0)),
            last_write: None,
            last_structure: None,
            last_content: None,
        };
        Ok(RecoveryStartup::Ready(session, previous))
    }

    /// Recovery directory this session owns.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Whether an undecided journal is being preserved.
    #[must_use]
    pub const fn is_pending(&self) -> bool {
        self.pending
    }

    /// Allows a fresh checkpoint after the operator accepts a recovered workspace.
    pub fn decide(&mut self) {
        self.pending = false;
        self.last_write = None;
        self.last_structure = None;
        self.last_content = None;
    }

    /// Removes the journal awaiting a decision. On failure it stays pending.
    pub fn discard_pending(&mut self) -> Result<(), Diagnostic> {
        if self.pending {
            let seq = self.latest_seq.fetch_add(1, Ordering::AcqRel) + 1;
            let result = {
                let slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
                slot.discard()
            };
            self.completed_seq.fetch_max(seq, Ordering::AcqRel);
            result?;
            self.has_journal_on_disk.store(false, Ordering::Release);
            self.decide();
        }
        Ok(())
    }

    /// Prepares a checkpoint snapshot when one is due, without performing disk I/O.
    ///
    /// Returns `None` while a recovery decision is pending, when nothing needs
    /// to be persisted, or when ordinary typing is still inside the throttle
    /// interval. The returned [`PendingCheckpoint`] can be executed on a
    /// blocking worker thread via [`PendingCheckpoint::write`].
    #[must_use]
    pub fn prepare_checkpoint(
        &mut self,
        buffers: &BufferManager,
        force: bool,
    ) -> Option<PendingCheckpoint> {
        if self.pending {
            return None;
        }
        let journal_present_or_in_flight = self.has_journal_on_disk.load(Ordering::Acquire)
            || self.latest_seq.load(Ordering::Acquire) > self.completed_seq.load(Ordering::Acquire);
        let has_content = journal_present_or_in_flight
            || buffers.buffers.iter().any(|buffer| {
                has_recovery_content(buffer.file_path.as_deref(), buffer.editor.text())
            });
        if !has_content {
            return None;
        }

        let structure = structure_signature(buffers);
        let structural_change = self.last_structure != Some(structure);
        let due = self
            .last_write
            .is_none_or(|at| at.elapsed() >= CHECKPOINT_INTERVAL);

        if !force && !structural_change && !due {
            return None;
        }

        let content = content_signature(buffers);
        let retry = self.write_failed.load(Ordering::Acquire);
        if !force && !structural_change && !retry && self.last_content == Some(content) {
            return None;
        }
        self.write_failed.store(false, Ordering::Release);

        let journal =
            RecoveryJournal::from_buffers_at(buffers, &self.session_id, &self.started_at, false);
        let seq = self.latest_seq.fetch_add(1, Ordering::AcqRel) + 1;
        self.last_write = Some(Instant::now());
        self.last_structure = Some(structure);
        self.last_content = Some(content);
        Some(PendingCheckpoint {
            slot: Arc::clone(&self.slot),
            latest_seq: Arc::clone(&self.latest_seq),
            completed_seq: Arc::clone(&self.completed_seq),
            has_journal_on_disk: Arc::clone(&self.has_journal_on_disk),
            write_failed: Arc::clone(&self.write_failed),
            seq,
            journal,
            completed: false,
        })
    }

    /// Writes a checkpoint synchronously when one is due.
    ///
    /// Returns `true` when bytes were written. Never writes while a recovery
    /// decision is pending.
    pub fn checkpoint(&mut self, buffers: &BufferManager, force: bool) -> Result<bool, Diagnostic> {
        let prev_write = self.last_write;
        let prev_structure = self.last_structure;
        let prev_content = self.last_content;
        let Some(pending) = self.prepare_checkpoint(buffers, force) else {
            return Ok(false);
        };
        // An oversized journal is refused with the actionable diagnostic in
        // the writer, and the runtime surfaces it once rather than silently
        // dropping crash protection.
        match pending.write() {
            Ok(written) => Ok(written),
            Err(error) => {
                self.last_write = prev_write;
                self.last_structure = prev_structure;
                self.last_content = prev_content;
                Err(error)
            }
        }
    }

    /// Marks the journal as a clean exit synchronously.
    ///
    /// This only writes when no recovery decision
    /// is outstanding: quitting without deciding must not replace the crashed
    /// journal with the empty workspace it landed on.
    pub fn finish(&mut self, buffers: &BufferManager) -> Result<(), Diagnostic> {
        if self.pending {
            return Ok(());
        }
        // Supersede any queued background checkpoint before waiting on the
        // writer lock so a stale draft cannot overwrite the clean-exit marker.
        let seq = self.latest_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let journal =
            RecoveryJournal::from_buffers_at(buffers, &self.session_id, &self.started_at, true);
        let slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        let result = journal.save_owned(&slot);
        if result.is_ok() {
            self.has_journal_on_disk.store(true, Ordering::Release);
        }
        self.completed_seq.fetch_max(seq, Ordering::AcqRel);
        result.map(|_| ())
    }
}
