//! Session state persistence and automatic buffer crash recovery.
//!
//! The journal is an ordinary JSON file under the data directory. It is
//! written atomically, bounded in size, and only ever read to offer a recovery
//! decision. It is not a database and it is not a substitute for saving a
//! query the operator meant to keep.

use crate::buffer::{BufferManager, EditorBuffer, EditorSplitMode};
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

pub mod session;

pub use session::{RecoverySession, RecoveryStartup};

/// Current schema version for session recovery serialization.
pub const RECOVERY_SCHEMA_VERSION: u32 = 1;

/// The canonical directory name under the data directory.
pub const RECOVERY_DIR_NAME: &str = "recovery";

/// The canonical file name for session recovery journals.
pub const RECOVERY_FILE_NAME: &str = "session_journal.json";

/// Largest single buffer worth checkpointing. A buffer above this bound is
/// stored truncated and reported as such rather than silently cut.
pub const MAX_RECOVERED_BUFFER_BYTES: usize = 1024 * 1024;

/// Largest journal accepted from disk. A larger file is refused, not parsed.
pub const MAX_JOURNAL_BYTES: u64 = 24 * 1024 * 1024;

/// Whether a captured buffer carries state worth retaining across a crash.
/// File-backed tabs preserve their exact editor contents, including empty and
/// whitespace-only buffers; scratch tabs need nonblank SQL to qualify.
pub(crate) fn has_recovery_content(file_path: Option<&Path>, sql: &str) -> bool {
    file_path.is_some() || !sql.trim().is_empty()
}

/// State of an individual recovered SQL editor buffer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveredBuffer {
    /// Unique identifier for this buffer session.
    pub id: u64,
    /// Human-readable buffer title.
    pub title: String,
    /// Optional underlying file path.
    pub file_path: Option<PathBuf>,
    /// The stored SQL, which may have a missing tail.
    pub sql: String,
    /// Cursor offset position within the buffer.
    pub cursor_offset: usize,
    /// Whether the buffer contained unsaved edits.
    pub dirty: bool,
    /// Whether this or an earlier checkpoint omitted the tail of the source.
    #[serde(default)]
    pub truncated: bool,
}

impl RecoveredBuffer {
    /// Captures one editor buffer, bounding its stored text.
    #[must_use]
    pub fn capture(buffer: &EditorBuffer) -> Self {
        let text = buffer.editor.text();
        let (sql, truncated) = if text.len() > MAX_RECOVERED_BUFFER_BYTES {
            let mut end = MAX_RECOVERED_BUFFER_BYTES;
            while end > 0 && !text.is_char_boundary(end) {
                end -= 1;
            }
            (text[..end].to_owned(), true)
        } else {
            (text.to_owned(), buffer.editor.has_missing_recovery_tail())
        };
        Self {
            id: buffer.id,
            title: buffer.title.clone(),
            file_path: buffer.file_path.clone(),
            sql,
            cursor_offset: buffer.editor.cursor(),
            dirty: buffer.editor.is_modified(),
            truncated,
        }
    }
}

/// Persistent journal documenting active multi-tab editor state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryJournal {
    /// Schema format version.
    pub version: u32,
    /// Unique session identifier.
    pub session_id: String,
    /// Timestamp when session started (RFC3339).
    pub started_at: String,
    /// Timestamp when session was last checkpointed (RFC3339).
    pub saved_at: String,
    /// Whether this session was terminated cleanly.
    pub clean_exit: bool,
    /// The zero-based index of the active buffer.
    pub active_buffer_idx: usize,
    /// The secondary pane's zero-based index in the original buffer order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_buffer_idx: Option<usize>,
    /// The active split view mode ("none", "vertical", "horizontal").
    pub split_mode: String,
    /// All saved buffer snapshots.
    pub buffers: Vec<RecoveredBuffer>,
}

impl RecoveryJournal {
    /// Constructs a recovery journal snapshot from an active `BufferManager`.
    #[must_use]
    pub fn from_buffers(buffers: &BufferManager, session_id: &str, clean_exit: bool) -> Self {
        let now = chrono::Local::now().to_rfc3339();
        Self::from_buffers_at(buffers, session_id, &now, clean_exit)
    }

    /// Constructs a snapshot with an explicit session start timestamp.
    #[must_use]
    pub fn from_buffers_at(
        buffers: &BufferManager,
        session_id: &str,
        started_at: &str,
        clean_exit: bool,
    ) -> Self {
        let split_mode = match buffers.split_mode {
            EditorSplitMode::None => "none",
            EditorSplitMode::Vertical => "vertical",
            EditorSplitMode::Horizontal => "horizontal",
        }
        .to_owned();

        Self {
            version: RECOVERY_SCHEMA_VERSION,
            session_id: session_id.to_owned(),
            started_at: started_at.to_owned(),
            saved_at: chrono::Local::now().to_rfc3339(),
            clean_exit,
            active_buffer_idx: buffers.active_idx,
            secondary_buffer_idx: buffers
                .secondary_idx
                .filter(|_| buffers.split_mode != EditorSplitMode::None),
            split_mode,
            buffers: buffers
                .buffers
                .iter()
                .map(RecoveredBuffer::capture)
                .collect(),
        }
    }

    /// Formatted human-readable timestamp of when the journal was last checkpointed.
    #[must_use]
    pub fn saved_when(&self) -> String {
        chrono::DateTime::parse_from_rfc3339(&self.saved_at).map_or_else(
            |_| self.saved_at.clone(),
            |parsed| parsed.format("%Y-%m-%d %H:%M:%S").to_string(),
        )
    }

    /// Returns true if startup should offer to restore this journal.
    ///
    /// A lone untouched starter buffer is not a crash worth interrupting the
    /// operator for. Multiple open tabs, a loaded file, or an edited buffer
    /// are.
    #[must_use]
    pub fn has_recoverable_content(&self) -> bool {
        !self.clean_exit
            && self.buffers.iter().any(|b| {
                has_recovery_content(b.file_path.as_deref(), &b.sql)
                    && (self.buffers.len() > 1 || b.dirty || b.file_path.is_some())
            })
    }

    /// Number of buffers retained if this journal is restored.
    #[must_use]
    pub fn recoverable_buffer_count(&self) -> usize {
        self.buffers
            .iter()
            .filter(|b| has_recovery_content(b.file_path.as_deref(), &b.sql))
            .count()
    }

    /// Number of buffers that were edited and never saved to a file.
    #[must_use]
    pub fn unsaved_buffer_count(&self) -> usize {
        self.buffers
            .iter()
            .filter(|b| !b.sql.trim().is_empty() && b.dirty && b.file_path.is_none())
            .count()
    }

    /// Number of buffers whose source was truncated by recovery.
    #[must_use]
    pub fn truncated_buffer_count(&self) -> usize {
        self.buffers.iter().filter(|b| b.truncated).count()
    }

    /// Restores the journal's snapshots into a target `BufferManager`.
    ///
    /// Empty scratch tabs are omitted. Pane positions refer to the original
    /// journal order.
    pub fn restore_into(&self, target: &mut BufferManager) -> usize {
        let valid_buffers: Vec<(usize, &RecoveredBuffer)> = self
            .buffers
            .iter()
            .enumerate()
            .filter(|(_, b)| has_recovery_content(b.file_path.as_deref(), &b.sql))
            .collect();

        if valid_buffers.is_empty() {
            return 0;
        }

        target.buffers.clear();
        for (i, (_, b)) in valid_buffers.iter().enumerate() {
            let mut ed_buf =
                EditorBuffer::new((i + 1) as u64, b.title.clone(), Some(b.sql.clone()));
            ed_buf.file_path = b.file_path.clone();
            ed_buf.editor.set_cursor(b.cursor_offset);
            ed_buf.editor.restore_modified(b.dirty);
            ed_buf.editor.restore_missing_recovery_tail(b.truncated);
            target.buffers.push(ed_buf);
        }

        // The journal index refers to the pre-filtered vector. Select the
        // first retained original position at or after it, or the last
        // survivor when the recorded position is out of range.
        target.active_idx = valid_buffers
            .iter()
            .position(|(original_idx, _)| *original_idx >= self.active_buffer_idx)
            .unwrap_or(valid_buffers.len() - 1);
        target.split_mode = match self.split_mode.as_str() {
            "vertical" => EditorSplitMode::Vertical,
            "horizontal" => EditorSplitMode::Horizontal,
            _ => EditorSplitMode::None,
        };
        if target.buffers.len() < 2 {
            // A split needs two panes; a single restored tab cannot fill one.
            target.split_mode = EditorSplitMode::None;
        }
        target.secondary_idx = if target.split_mode == EditorSplitMode::None {
            None
        } else {
            // Older journals omit the secondary position. Use the next tab
            // when the saved position is absent or no longer distinct.
            let secondary = self.secondary_buffer_idx.and_then(|saved_idx| {
                valid_buffers
                    .iter()
                    .position(|(original_idx, _)| *original_idx == saved_idx)
            });
            Some(
                secondary
                    .filter(|idx| *idx != target.active_idx)
                    .unwrap_or((target.active_idx + 1) % valid_buffers.len()),
            )
        };
        target.next_id = target
            .buffers
            .iter()
            .map(|buffer| buffer.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);

        valid_buffers.len()
    }

    /// Atomically persists the journal to `<recovery_dir>/session_journal.json`.
    ///
    /// The bytes go to a sibling temporary file, are flushed to the device, and
    /// only then does a rename publish them. A crash mid-write leaves the prior
    /// journal intact.
    pub fn save_to_disk(&self, recovery_dir: &Path) -> Result<PathBuf, Diagnostic> {
        create_recovery_dir(recovery_dir)?;
        let slot = RecoverySlot::claim_idle(recovery_dir)?;
        self.save_owned(&slot)
    }

    fn save_owned(&self, slot: &RecoverySlot) -> Result<PathBuf, Diagnostic> {
        use std::io::Write as _;

        let recovery_dir = &slot.dir;
        let file_path = recovery_dir.join(RECOVERY_FILE_NAME);

        let json = serde_json::to_string_pretty(self).map_err(|e| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!("failed to serialize recovery journal: {e}"),
                "saving recovery journal",
            )
        })?;

        if json.len() as u64 > MAX_JOURNAL_BYTES {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "recovery journal would be {} bytes, above the {MAX_JOURNAL_BYTES}-byte bound",
                    json.len()
                ),
                "saving recovery journal",
            )
            .likely_cause("too much editor content is open in one session")
            .next_action("save large buffers to files and close the tabs you do not need"));
        }

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let tmp_path = recovery_dir.join(format!(
            "{RECOVERY_FILE_NAME}.tmp.{}.{nonce}",
            std::process::id()
        ));

        let mut file = {
            let mut options = std::fs::OpenOptions::new();
            // Exclusive creation, never reopening a pre-existing entry: a
            // same-user symlink planted at a predictable temp name must not be
            // followed or truncated.
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                options.mode(0o600);
            }
            options.open(&tmp_path)
        }
        .map_err(|e| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "failed to create temporary recovery file {}: {e}",
                    tmp_path.display()
                ),
                "saving recovery journal",
            )
        })?;
        if let Err(e) = file
            .write_all(json.as_bytes())
            .and_then(|()| file.sync_all())
        {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("failed to write recovery journal: {e}"),
                "saving recovery journal",
            ));
        }
        drop(file);

        if let Err(e) = std::fs::rename(&tmp_path, &file_path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("failed to atomically publish recovery journal: {e}"),
                "saving recovery journal",
            ));
        }

        // Make the rename itself durable where the platform supports it.
        #[cfg(unix)]
        if let Ok(dir) = std::fs::File::open(recovery_dir) {
            let _ = dir.sync_all();
        }

        Ok(file_path)
    }

    /// Loads the session journal from `<recovery_dir>/session_journal.json` if it exists.
    pub fn load_from_disk(recovery_dir: &Path) -> Result<Option<Self>, Diagnostic> {
        let file_path = recovery_dir.join(RECOVERY_FILE_NAME);
        use std::io::Read as _;

        let read_error = |error: std::io::Error| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "failed to read recovery journal {}: {error}",
                    file_path.display()
                ),
                "loading recovery journal",
            )
        };
        let file = match crate::platform::open_regular_file(&file_path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(read_error(error)),
        };
        // A live workbench may replace the pathname while a headless reader
        // is exporting. Inspect and read the same open checkpoint.
        let metadata = file.metadata().map_err(read_error)?;
        if metadata.len() > MAX_JOURNAL_BYTES {
            return Err(oversized_journal(metadata.len()));
        }

        let mut content = String::new();
        file.take(MAX_JOURNAL_BYTES + 1)
            .read_to_string(&mut content)
            .map_err(read_error)?;
        if content.len() as u64 > MAX_JOURNAL_BYTES {
            return Err(oversized_journal(content.len() as u64));
        }

        let journal: Self = serde_json::from_str(&content).map_err(|e| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!("failed to parse recovery journal JSON: {e}"),
                "loading recovery journal",
            )
            .likely_cause("the journal was damaged or came from an incompatible build")
            .next_action("run `ignatius recovery discard` to remove it")
        })?;

        if journal.version > RECOVERY_SCHEMA_VERSION {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "recovery journal version {} is newer than this build understands ({RECOVERY_SCHEMA_VERSION})",
                    journal.version
                ),
                "loading recovery journal",
            )
            .next_action("upgrade Ignatius, or run `ignatius recovery discard` to remove it"));
        }

        Ok(Some(journal))
    }

    /// Discards and deletes the recovery journal file from disk.
    pub fn discard(recovery_dir: &Path) -> Result<(), Diagnostic> {
        discard_idle_journal(recovery_dir).map(|_| ())
    }

    /// Marks the journal clean while the recovery slot is idle.
    pub fn mark_clean_exit(recovery_dir: &Path) -> Result<(), Diagnostic> {
        if let Some(slot) = RecoverySlot::claim_existing(recovery_dir)?
            && let Some(mut journal) = Self::load_from_disk(recovery_dir)?
        {
            journal.clean_exit = true;
            journal.saved_at = chrono::Local::now().to_rfc3339();
            journal.save_owned(&slot)?;
        }
        Ok(())
    }
}

fn oversized_journal(size: u64) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Usage,
        format!("recovery journal is {size} bytes, above the {MAX_JOURNAL_BYTES}-byte bound"),
        "loading recovery journal",
    )
    .likely_cause("the journal was not written by this build or was damaged")
    .next_action("run `ignatius recovery discard` to remove it")
}

fn create_recovery_dir(dir: &Path) -> Result<(), Diagnostic> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(dir).map_err(|error| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "failed to create recovery directory {}: {error}",
                dir.display()
            ),
            "opening the recovery slot",
        )
    })
}

const LOCK_FILE_NAME: &str = "session.lock";
pub(crate) const DISCARD_OPERATION: &str = "discarding recovery journal";

/// The lock is on a permanent sibling. The journal itself is replaced on
/// every successful checkpoint and cannot carry a stable ownership lock.
#[derive(Debug)]
struct RecoverySlot {
    dir: PathBuf,
    lock: std::fs::File,
}

impl RecoverySlot {
    fn try_claim(dir: &Path) -> Result<Option<Self>, Diagnostic> {
        let path = dir.join(LOCK_FILE_NAME);
        let file = match crate::platform::create_private_file(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                // Some filesystems require write access for an exclusive lock.
                crate::platform::open_writable_regular_file(&path)
            }
            result => result,
        }
        .map_err(slot_error)?;

        match file.try_lock() {
            Ok(()) => Ok(Some(Self {
                dir: dir.to_path_buf(),
                lock: file,
            })),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(error)) => Err(slot_error(error)),
        }
    }

    fn claim_idle(dir: &Path) -> Result<Self, Diagnostic> {
        Self::try_claim(dir)?.ok_or_else(|| {
            Diagnostic::new(
                DiagnosticKind::Config,
                "session recovery slot is in use",
                "claiming the recovery slot",
            )
            .next_action("close the other workbench and retry")
        })
    }

    fn claim_existing(dir: &Path) -> Result<Option<Self>, Diagnostic> {
        match std::fs::symlink_metadata(dir) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(slot_error(error)),
            Ok(_) => Self::claim_idle(dir).map(Some),
        }
    }

    fn discard(&self) -> Result<bool, Diagnostic> {
        let path = self.dir.join(RECOVERY_FILE_NAME);
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "failed to remove recovery journal {}: {error}",
                    path.display()
                ),
                DISCARD_OPERATION,
            )),
        }
    }
}

impl Drop for RecoverySlot {
    fn drop(&mut self) {
        // Release the claim even if an in-flight spawn briefly inherited a descriptor.
        let _ = self.lock.unlock();
    }
}

fn slot_error(error: std::io::Error) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Config,
        format!("could not claim the session recovery slot: {error}"),
        "opening the recovery slot",
    )
    .next_action("check the recovery directory and its session.lock file, then retry")
}

/// Removes a journal only while this process owns the otherwise idle slot.
/// Returns whether a journal was removed. An absent recovery directory stays absent.
pub fn discard_idle_journal(recovery_dir: &Path) -> Result<bool, Diagnostic> {
    match RecoverySlot::claim_existing(recovery_dir)? {
        Some(slot) => slot.discard(),
        None => Ok(false),
    }
}

/// A cheap structural identity for a buffer workspace.
///
/// Tab count, order, identities, titles, paths and layout change on the actions
/// a user would be upset to lose, so they trigger an immediate checkpoint.
/// Text itself is deliberately excluded: ordinary typing is throttled by
/// [`RecoverySession`] and would otherwise write on every keystroke.
#[must_use]
pub fn structure_signature(buffers: &BufferManager) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    buffers.buffers.len().hash(&mut hasher);
    buffers.active_idx.hash(&mut hasher);
    buffers.split_mode.label().hash(&mut hasher);
    buffers.secondary_idx.hash(&mut hasher);
    for buffer in &buffers.buffers {
        buffer.id.hash(&mut hasher);
        buffer.title.hash(&mut hasher);
        buffer.file_path.hash(&mut hasher);
    }
    hasher.finish()
}

/// A content identity covering text, cursor position and any missing tail.
#[must_use]
pub fn content_signature(buffers: &BufferManager) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for buffer in &buffers.buffers {
        buffer.editor.text().hash(&mut hasher);
        buffer.editor.cursor().hash(&mut hasher);
        buffer.editor.has_missing_recovery_tail().hash(&mut hasher);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests;
