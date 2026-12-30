//! Multi-tab and split editor buffer management.

use crate::app::editor::Editor;
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Maximum number of concurrent editor buffers.
pub const MAX_EDITOR_BUFFERS: usize = 16;

/// Maximum character length of a custom editor buffer title.
pub const MAX_BUFFER_TITLE_CHARS: usize = 48;

/// Sanitizes and bounds a user-supplied buffer title for single-line tab display.
///
/// Strips control and bidirectional formatting characters, escapes any remaining
/// unsafe sequences via [`crate::query::value::sanitize_for_display`], trims
/// surrounding whitespace, and caps length at [`MAX_BUFFER_TITLE_CHARS`]
/// characters. Returns `None` if nothing non-empty remains.
#[must_use]
pub fn sanitize_buffer_title(title: &str) -> Option<String> {
    let stripped: String = title
        .chars()
        .filter(|&ch| {
            !ch.is_control()
                && !matches!(
                    ch as u32,
                    0x200e | 0x200f | 0x202a..=0x202e | 0x2066..=0x2069
                )
        })
        .collect();
    let trimmed = stripped.trim();
    if trimmed.is_empty() {
        return None;
    }
    let display_safe = crate::query::value::sanitize_for_display(trimmed);
    let capped: String = display_safe
        .trim()
        .chars()
        .take(MAX_BUFFER_TITLE_CHARS)
        .collect();
    let final_title = capped.trim();
    if final_title.is_empty() {
        None
    } else {
        Some(final_title.to_owned())
    }
}

/// Layout split mode for editor buffers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EditorSplitMode {
    /// Single buffer fills the entire editor pane.
    #[default]
    None,
    /// Dual side-by-side vertical split.
    Vertical,
    /// Dual stacked horizontal split.
    Horizontal,
}

impl EditorSplitMode {
    /// Human-readable label for status capsules.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::None => "OFF",
            Self::Vertical => "VERTICAL",
            Self::Horizontal => "HORIZONTAL",
        }
    }

    /// Cycles to the next split mode (None -> Vertical -> Horizontal -> None).
    #[must_use]
    pub const fn next(&self) -> Self {
        match self {
            Self::None => Self::Vertical,
            Self::Vertical => Self::Horizontal,
            Self::Horizontal => Self::None,
        }
    }
}

/// An individual named SQL editor buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorBuffer {
    /// Unique buffer identity.
    pub id: u64,
    /// Display title (e.g. "buffer-1.sql" or custom/file name).
    pub title: String,
    /// The SQL editor containing buffer text, cursor, and undo/redo history.
    pub editor: Editor,
    /// Optional underlying filesystem path if saved or loaded.
    pub file_path: Option<PathBuf>,
    /// Last saved-query library name associated with this tab.
    pub saved_query_name: Option<String>,
    /// The exact library file last read or written by this tab.
    pub(crate) saved_query_revision: Option<crate::queries::SavedQueryRevision>,
    /// Whether this buffer is pinned against accidental closure.
    pub pinned: bool,
}

impl EditorBuffer {
    /// Creates a new editor buffer with the given id, title, and initial text.
    #[must_use]
    pub fn new(id: u64, title: impl Into<String>, initial_text: Option<String>) -> Self {
        let editor = if let Some(txt) = initial_text {
            Editor::with_text(txt)
        } else {
            Editor::default()
        };
        Self {
            id,
            title: title.into(),
            editor,
            file_path: None,
            saved_query_name: None,
            saved_query_revision: None,
            pinned: false,
        }
    }

    /// Display label with modification indicator if modified.
    #[must_use]
    pub fn display_label(&self) -> String {
        if self.editor.is_modified() {
            format!("{} *", self.title)
        } else {
            self.title.clone()
        }
    }
}

/// Manager coordinating multiple SQL editor tabs and split views.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BufferManager {
    /// All currently open editor buffers (1..=MAX_EDITOR_BUFFERS).
    pub buffers: Vec<EditorBuffer>,
    /// Index of the primary active buffer in `buffers`.
    pub active_idx: usize,
    /// Split mode for dual-pane editing.
    pub split_mode: EditorSplitMode,
    /// Index of the secondary buffer shown in split mode, if any.
    pub secondary_idx: Option<usize>,
    /// Next monotonic buffer identity.
    pub next_id: u64,
}

impl Default for BufferManager {
    fn default() -> Self {
        Self::new()
    }
}

impl BufferManager {
    /// Creates a new buffer manager initialized with a single scratch buffer.
    #[must_use]
    pub fn new() -> Self {
        let initial_buffer = EditorBuffer::new(1, "buffer-1.sql", None);
        Self {
            buffers: vec![initial_buffer],
            active_idx: 0,
            split_mode: EditorSplitMode::None,
            secondary_idx: None,
            next_id: 2,
        }
    }

    /// Number of open buffers.
    #[must_use]
    pub fn count(&self) -> usize {
        self.buffers.len()
    }

    /// The active buffer.
    #[must_use]
    pub fn active_buffer(&self) -> &EditorBuffer {
        &self.buffers[self.active_idx.min(self.buffers.len().saturating_sub(1))]
    }

    /// Mutable reference to the active buffer.
    pub fn active_buffer_mut(&mut self) -> &mut EditorBuffer {
        let idx = self.active_idx.min(self.buffers.len().saturating_sub(1));
        &mut self.buffers[idx]
    }

    /// The active editor.
    #[must_use]
    pub fn active_editor(&self) -> &Editor {
        &self.active_buffer().editor
    }

    /// Mutable reference to the active editor.
    pub fn active_editor_mut(&mut self) -> &mut Editor {
        &mut self.active_buffer_mut().editor
    }

    /// The secondary buffer when in split mode.
    #[must_use]
    pub fn secondary_buffer(&self) -> Option<&EditorBuffer> {
        if self.split_mode == EditorSplitMode::None {
            return None;
        }
        let sec_idx = self.secondary_idx?;
        self.buffers.get(sec_idx)
    }

    /// Mutable reference to the secondary buffer.
    pub fn secondary_buffer_mut(&mut self) -> Option<&mut EditorBuffer> {
        if self.split_mode == EditorSplitMode::None {
            return None;
        }
        let sec_idx = self.secondary_idx?;
        self.buffers.get_mut(sec_idx)
    }

    /// Adds a new buffer and focuses it, returning the new active index.
    /// Returns current active index if already at `MAX_EDITOR_BUFFERS`.
    pub fn new_buffer(&mut self, title: Option<String>, initial_text: Option<String>) -> usize {
        if self.buffers.len() >= MAX_EDITOR_BUFFERS {
            return self.active_idx;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let default_title = format!("buffer-{id}.sql");
        let title = title.unwrap_or(default_title);
        let new_buf = EditorBuffer::new(id, title, initial_text);
        self.buffers.push(new_buf);
        self.active_idx = self.buffers.len() - 1;
        self.active_idx
    }

    /// Closes the currently active buffer.
    /// Returns `false` without altering buffers when the active buffer is pinned.
    /// If it is the last remaining unpinned buffer, resets it to an empty default buffer.
    /// Returns true if a buffer was closed/reset.
    pub fn close_active(&mut self) -> bool {
        if self.active_buffer().pinned {
            return false;
        }
        if self.buffers.len() <= 1 {
            // Reset lone buffer
            self.buffers[0] = EditorBuffer::new(self.next_id, "buffer-1.sql", None);
            self.next_id = self.next_id.wrapping_add(1);
            self.active_idx = 0;
            self.split_mode = EditorSplitMode::None;
            self.secondary_idx = None;
            return true;
        }

        self.buffers.remove(self.active_idx);
        // The other pane keeps its buffer when one before it goes.
        self.secondary_idx = self
            .secondary_idx
            .map(|sec| sec - usize::from(sec > self.active_idx));
        if self.buffers.len() == 1 {
            self.split_mode = EditorSplitMode::None;
        }
        if self.active_idx >= self.buffers.len() {
            self.active_idx = self.buffers.len().saturating_sub(1);
        }

        // Adjust secondary_idx if affected
        if let Some(sec) = self.secondary_idx {
            if sec >= self.buffers.len() {
                self.secondary_idx = if self.buffers.len() > 1 {
                    Some(0)
                } else {
                    None
                };
            }
            if self.secondary_idx == Some(self.active_idx) {
                // Secondary cannot be identical to active
                self.secondary_idx = self
                    .buffers
                    .iter()
                    .enumerate()
                    .position(|(i, _)| i != self.active_idx);
            }
        }

        true
    }

    /// Toggles the pinned state of the active buffer and returns its new state.
    pub fn toggle_pin_active(&mut self) -> bool {
        let buf = self.active_buffer_mut();
        buf.pinned = !buf.pinned;
        buf.pinned
    }

    /// Renames the active buffer after sanitizing, trimming, and bounding `title`.
    /// Returns `false` without changing the title if the sanitized title is empty.
    pub fn rename_active(&mut self, title: &str) -> bool {
        let Some(clean) = sanitize_buffer_title(title) else {
            return false;
        };
        self.active_buffer_mut().title = clean;
        true
    }

    /// Switches active buffer to the specified index if within bounds.
    pub fn switch_to(&mut self, idx: usize) {
        if idx < self.buffers.len() {
            self.active_idx = idx;
        }
    }

    /// Switches active buffer to the buffer with `id`, swapping `secondary_idx`
    /// with the previously active buffer when in split mode to keep panes distinct.
    pub fn switch_to_id(&mut self, id: u64) -> Option<usize> {
        let target = self.buffers.iter().position(|b| b.id == id)?;
        let prev = self.active_idx;
        self.active_idx = target;
        if self.secondary_idx == Some(target) && prev != target {
            self.secondary_idx = Some(prev);
        }
        Some(target)
    }

    /// Duplicates the active buffer's SQL text and caret into a fresh unpinned
    /// scratch tab (clearing file and saved-query associations), returning `None`
    /// if already at `MAX_EDITOR_BUFFERS`.
    pub fn duplicate_active(&mut self) -> Option<usize> {
        if self.buffers.len() >= MAX_EDITOR_BUFFERS {
            return None;
        }
        let active = self.active_buffer();
        let text = active.editor.text().to_owned();
        let cursor = active.editor.cursor();
        let unsaved = active.editor.has_unsaved_text();
        let candidate_title = format!("{} (copy)", active.title);
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let title =
            sanitize_buffer_title(&candidate_title).unwrap_or_else(|| format!("buffer-{id}.sql"));
        let mut duplicated = EditorBuffer::new(id, title, Some(text));
        duplicated.editor.set_cursor(cursor);
        // A copy of a draft can outlive the draft, so it is one too.
        duplicated.editor.restore_modified(unsaved);
        self.buffers.push(duplicated);
        self.active_idx = self.buffers.len() - 1;
        Some(self.active_idx)
    }

    /// Closes every non-active unpinned buffer, keeping the active buffer and
    /// all pinned buffers intact and adjusting split-mode indices cleanly.
    ///
    /// Returns `(closed_count, kept_pinned_count)`.
    pub fn close_others(&mut self) -> (usize, usize) {
        let active_idx = self.active_idx.min(self.buffers.len().saturating_sub(1));
        let active_id = self.buffers[active_idx].id;
        let secondary_id = self
            .secondary_idx
            .and_then(|i| self.buffers.get(i).map(|b| b.id));
        let mut closed = 0usize;
        let mut kept_pinned = 0usize;
        let mut retained = Vec::with_capacity(self.buffers.len());
        for (idx, buf) in std::mem::take(&mut self.buffers).into_iter().enumerate() {
            if idx == active_idx {
                retained.push(buf);
            } else if buf.pinned {
                kept_pinned += 1;
                retained.push(buf);
            } else {
                closed += 1;
            }
        }
        self.buffers = retained;
        self.active_idx = self
            .buffers
            .iter()
            .position(|b| b.id == active_id)
            .unwrap_or(0);
        if self.buffers.len() <= 1 {
            self.split_mode = EditorSplitMode::None;
            self.secondary_idx = None;
        } else if self.split_mode != EditorSplitMode::None {
            let next_secondary = secondary_id
                .and_then(|id| self.buffers.iter().position(|b| b.id == id))
                .filter(|idx| *idx != self.active_idx)
                .or_else(|| {
                    self.buffers
                        .iter()
                        .enumerate()
                        .position(|(i, _)| i != self.active_idx)
                });
            self.secondary_idx = next_secondary;
        }
        (closed, kept_pinned)
    }

    /// Cycles active buffer to the next tab.
    pub fn next_buffer(&mut self) {
        if !self.buffers.is_empty() {
            self.active_idx = (self.active_idx + 1) % self.buffers.len();
        }
    }

    /// Cycles active buffer to the previous tab.
    pub fn prev_buffer(&mut self) {
        if !self.buffers.is_empty() {
            self.active_idx = if self.active_idx == 0 {
                self.buffers.len() - 1
            } else {
                self.active_idx - 1
            };
        }
    }

    /// Cycles the editor split mode (None -> Vertical -> Horizontal -> None).
    pub fn cycle_split_mode(&mut self) {
        self.split_mode = self.split_mode.next();
        if self.split_mode != EditorSplitMode::None {
            // Ensure secondary_idx is pointing to a different buffer if available
            if self.buffers.len() > 1 {
                if self.secondary_idx.is_none() || self.secondary_idx == Some(self.active_idx) {
                    self.secondary_idx = self
                        .buffers
                        .iter()
                        .enumerate()
                        .position(|(i, _)| i != self.active_idx);
                }
            } else {
                // Cannot split with only 1 buffer
                self.split_mode = EditorSplitMode::None;
                self.secondary_idx = None;
            }
        } else {
            self.secondary_idx = None;
        }
    }

    /// Loads multiple files into buffers. If files are provided, the first file replaces
    /// the initial empty buffer, and subsequent files are added as new buffers.
    ///
    /// # Errors
    ///
    /// Refuses more files than there can be buffers, and a file that cannot be
    /// read: an empty buffer under its name would look like its contents.
    pub fn load_files(&mut self, files: &[PathBuf]) -> Result<(), Diagnostic> {
        let refused = |headline: String| {
            Diagnostic::new(DiagnosticKind::Usage, headline, "opening the SQL files")
        };
        if files.len() > MAX_EDITOR_BUFFERS {
            return Err(refused(format!(
                "{} files are too many: the editor holds {MAX_EDITOR_BUFFERS}",
                files.len()
            ))
            .next_action("open fewer files"));
        }
        for (i, path) in files.iter().enumerate() {
            let title = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("buffer.sql")
                .to_string();
            let content = std::fs::read_to_string(path).map_err(|error| {
                refused(format!("could not read {}: {error}", path.display()))
                    .next_action("check the path and that the file is UTF-8 text")
            })?;
            if i == 0 {
                self.buffers[0] = EditorBuffer::new(self.buffers[0].id, title, Some(content));
                self.buffers[0].file_path = Some(path.clone());
            } else {
                let idx = self.new_buffer(Some(title), Some(content));
                self.buffers[idx].file_path = Some(path.clone());
            }
        }
        self.active_idx = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
