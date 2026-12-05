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

/// Owns recovery persistence for one interactive session.
#[derive(Debug)]
pub struct RecoverySession {
    slot: RecoverySlot,
    session_id: String,
    started_at: String,
    pending: bool,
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
        let session = Self {
            slot,
            session_id: format!("{}-{nanos}", std::process::id()),
            started_at: now.to_rfc3339(),
            pending: previous.is_some(),
            last_write: None,
            last_structure: None,
            last_content: None,
        };
        Ok(RecoveryStartup::Ready(session, previous))
    }

    /// Recovery directory this session owns.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.slot.dir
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
            self.slot.discard()?;
            self.decide();
        }
        Ok(())
    }

    /// Writes a checkpoint when one is due.
    ///
    /// Returns `true` when bytes were written. Never writes while a recovery
    /// decision is pending.
    pub fn checkpoint(&mut self, buffers: &BufferManager, force: bool) -> Result<bool, Diagnostic> {
        if self.pending {
            return Ok(false);
        }
        let has_content = self.dir().join(super::RECOVERY_FILE_NAME).exists()
            || buffers.buffers.iter().any(|buffer| {
                has_recovery_content(buffer.file_path.as_deref(), buffer.editor.text())
            });
        if !has_content {
            return Ok(false);
        }

        let structure = structure_signature(buffers);
        let structural_change = self.last_structure != Some(structure);
        let due = self
            .last_write
            .is_none_or(|at| at.elapsed() >= CHECKPOINT_INTERVAL);

        if !force && !structural_change && !due {
            return Ok(false);
        }

        let content = content_signature(buffers);
        if !force && !structural_change && self.last_content == Some(content) {
            return Ok(false);
        }

        let journal =
            RecoveryJournal::from_buffers_at(buffers, &self.session_id, &self.started_at, false);
        // An oversized journal is refused with the actionable diagnostic in
        // the writer, and the runtime surfaces it once rather than silently
        // dropping crash protection.
        journal.save_owned(&self.slot)?;
        self.last_write = Some(Instant::now());
        self.last_structure = Some(structure);
        self.last_content = Some(content);
        Ok(true)
    }

    /// Marks the journal as a clean exit.
    ///
    /// This only writes when no recovery decision
    /// is outstanding: quitting without deciding must not replace the crashed
    /// journal with the empty workspace it landed on.
    pub fn finish(&mut self, buffers: &BufferManager) -> Result<(), Diagnostic> {
        if self.pending {
            return Ok(());
        }
        let journal =
            RecoveryJournal::from_buffers_at(buffers, &self.session_id, &self.started_at, true);
        journal.save_owned(&self.slot)?;
        Ok(())
    }
}
