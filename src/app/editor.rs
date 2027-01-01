//! The SQL buffer.
//!
//! A client people write real statements in needs an editor, not a text field.
//! What that means here is specific: the cursor moves the way it does everywhere
//! else, a mistake can be taken back, and nothing ever splits a character.
//!
//! The cursor is a byte offset at a character or complete line break boundary.
//! Statement selection uses these offsets to find the exact SQL at the cursor.
//!
//! Undo keeps whole snapshots of a buffer that is, by its nature, small: a
//! statement someone typed. Snapshots are simple enough to be obviously correct,
//! and correctness is worth more here than the memory a diff would save. The
//! history is capped so a long session cannot grow without bound.

use crate::query::highlight::{Token, tokens};
use crate::query::statements::{range_at, statement_ranges};
use std::collections::VecDeque;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, OnceLock};

/// How many undo steps are kept.
///
/// Enough to cover a session's worth of mistakes, bounded so the buffer's
/// history cannot outgrow the buffer by an unlimited factor.
const HISTORY_LIMIT: usize = 200;

/// Maximum total bytes of snapshot text that a new change leaves in the undo stack.
///
/// At least the most recent snapshot is always retained so undo still works
/// on buffers larger than this cap, while preventing unbounded RAM growth
/// across many open tabs.
const HISTORY_MAX_BYTES: usize = 32 * 1024 * 1024;

/// The largest paste the editor accepts, in bytes.
///
/// A paste is not typed input: it arrives all at once, and an accidental
/// clipboard of a whole document should be refused with a named reason rather
/// than frozen into the buffer and its history. The bound is one mebibyte.
pub const PASTE_LIMIT_BYTES: usize = 1_048_576;

/// Maximum number of literal find matches retained per search.
pub const MAX_FIND_MATCHES: usize = 10_000;

/// What kind of change was last made, so a run of typing folds into one undo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditKind {
    /// Characters were typed.
    Insert,
    /// Characters were removed.
    Delete,
    /// The whole buffer was replaced.
    Replace,
}

/// A point the buffer can be returned to.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    text: Arc<str>,
    cursor: usize,
    missing_recovery_tail: bool,
    /// Whether the change that undo and redo step over here put generated SQL
    /// in the place of text that was not saved.
    replaced_draft: bool,
}

/// Stands for a text without a second copy of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fingerprint {
    bytes: usize,
    hash: u64,
}

impl Fingerprint {
    fn of(text: &str) -> Self {
        use std::hash::{DefaultHasher, Hash, Hasher};

        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        Self {
            bytes: text.len(),
            hash: hasher.finish(),
        }
    }

    fn matches(self, text: &str) -> bool {
        self.bytes == text.len() && self == Self::of(text)
    }
}

/// The SQL text, with what it says, read when that is first asked for.
///
/// Every frame needs the reading, and only a change of the text changes it. Every way
/// to change the text goes through `deref_mut`, which forgets the reading. It is no part
/// of what the text is, so a copy reads for itself and two texts are equal without it.
#[derive(Default)]
struct Source {
    text: String,
    syntax: OnceLock<Vec<Token>>,
    statements: OnceLock<Vec<(usize, usize)>>,
}

impl From<String> for Source {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

impl Deref for Source {
    type Target = String;

    fn deref(&self) -> &String {
        &self.text
    }
}

impl DerefMut for Source {
    fn deref_mut(&mut self) -> &mut String {
        self.syntax.take();
        self.statements.take();
        &mut self.text
    }
}

impl Clone for Source {
    fn clone(&self) -> Self {
        self.text.clone().into()
    }
}

impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for Source {}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text.fmt(f)
    }
}

/// A multi-line SQL buffer with movement, editing and undo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    text: Source,
    /// Byte offset of the start of every line in `text` (always begins with `0`).
    line_starts: Vec<usize>,
    cursor: usize,
    /// Changes on edits and source replacement, so async diagnostics can tell
    /// whether their source span still belongs to the visible buffer.
    revision: u64,
    modified: bool,
    /// The text that came from elsewhere or was saved last, unless a crash left
    /// it unknown. Leaving that same text loses nothing.
    original: Option<Fingerprint>,
    /// This draft descends from a checkpoint that omitted the end of its source.
    missing_recovery_tail: bool,
    /// The column vertical movement is trying to keep, in characters.
    ///
    /// Without it, moving down through a short line and back up would land in
    /// the wrong place, which is the small thing that makes an editor feel wrong.
    goal_column: Option<usize>,
    past: VecDeque<Snapshot>,
    past_bytes: usize,
    future: VecDeque<Snapshot>,
    last_edit: Option<EditKind>,
    /// Whether the last character typed was whitespace, which is where one undo
    /// step ends and the next begins.
    last_insert_was_space: bool,
    /// Which lines are on screen.
    pub(crate) window: crate::app::list_window::ListWindow,
    /// The first visible display cell that a click left in place.
    pub(crate) held_column: Option<usize>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            text: Source::default(),
            line_starts: vec![0],
            cursor: 0,
            revision: 0,
            modified: false,
            original: Some(Fingerprint::of("")),
            missing_recovery_tail: false,
            goal_column: None,
            past: VecDeque::new(),
            past_bytes: 0,
            future: VecDeque::new(),
            last_edit: None,
            last_insert_was_space: false,
            window: crate::app::list_window::ListWindow::default(),
            held_column: None,
        }
    }
}

impl Editor {
    /// Creates an editor holding the given text, cursor at the end.
    #[must_use]
    pub fn with_text(text: impl Into<String>) -> Self {
        let text = text.into();
        let line_starts = compute_line_starts(&text);
        let cursor = text.len();
        Self {
            original: Some(Fingerprint::of(&text)),
            text: text.into(),
            line_starts,
            cursor,
            ..Self::default()
        }
    }

    /// The whole buffer.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The coloured runs of the buffer.
    pub(crate) fn syntax(&self) -> &[Token] {
        self.text.syntax.get_or_init(|| tokens(&self.text))
    }

    /// The byte range of the statement at the caret, as
    /// [`crate::query::statements::statement_at`] chooses it.
    pub(crate) fn statement_range(&self) -> Option<(usize, usize)> {
        let ranges = self
            .text
            .statements
            .get_or_init(|| statement_ranges(&self.text));
        range_at(ranges, self.cursor)
    }

    /// Where the one-based line begins, and where its line feed or the buffer ends.
    pub(crate) fn line_bounds(&self, one_based_line: usize) -> (usize, usize) {
        let start = self.start_of_line(one_based_line);
        (start, self.line_feed_after(start))
    }

    /// The body of the one-based line, with an empty body outside the buffer.
    pub(crate) fn line_text(&self, one_based_line: usize) -> &str {
        if one_based_line == 0 {
            return "";
        }
        let start = self.start_of_line(one_based_line);
        let end = line_content_end(&self.text, self.line_feed_after(start));
        &self.text[start..end]
    }

    /// The current line body and caret as a byte offset within that body.
    pub(crate) fn caret_line(&self) -> (&str, usize) {
        let start = self.line_start();
        (&self.text[start..self.line_end()], self.cursor - start)
    }

    /// The zero-based first visible line in a pane `height` rows tall.
    pub(crate) fn scroll_row(&self, line_count: usize, height: usize) -> usize {
        let (cursor_line, _) = self.position();
        self.window
            .start(cursor_line.saturating_sub(1), line_count, height)
    }

    /// Cursor position as a byte offset, always on a character boundary.
    #[must_use]
    pub const fn cursor(&self) -> usize {
        self.cursor
    }

    /// Revision of the buffer text. Cursor movement does not change it.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Places the caret on a UTF-8 or line break boundary without adding undo history.
    ///
    /// Error mapping uses this after a server response. It is intentionally not
    /// an edit: the SQL, modified flag and undo history remain untouched.
    pub fn set_cursor(&mut self, byte_offset: usize) {
        self.end_undo_run();
        self.goal_column = None;
        self.cursor = self.clamp_to_boundary(byte_offset);
    }

    /// Places the caret at one-based `(line, column)` character coordinates
    /// without adding undo history.
    pub fn set_position(&mut self, line: usize, column: usize) {
        let offset = self.offset_in_line(self.start_of_line(line), column.saturating_sub(1));
        self.set_cursor(offset);
    }

    /// Records that the buffer now matches something on disk.
    pub fn mark_saved(&mut self) {
        self.modified = false;
        self.original = Some(Fingerprint::of(&self.text));
    }

    /// Restores the unsaved-edit marker without touching text or undo history.
    ///
    /// This exists for crash recovery: the journal recorded whether the buffer
    /// had unsaved edits, and loading its text back through [`Self::set_text`]
    /// would correctly report "matches disk" for content that never did.
    pub const fn restore_modified(&mut self, modified: bool) {
        self.modified = modified;
        if modified {
            self.original = None;
        }
    }

    /// Whether recovery omitted the tail of the source this draft was edited from.
    pub(crate) const fn has_missing_recovery_tail(&self) -> bool {
        self.missing_recovery_tail
    }

    /// Applies the journal's missing-tail marker to a newly restored editor.
    pub(crate) const fn restore_missing_recovery_tail(&mut self, missing: bool) {
        self.missing_recovery_tail = missing;
    }

    /// Whether the buffer has unsaved edits.
    #[must_use]
    pub const fn is_modified(&self) -> bool {
        self.modified
    }

    /// Whether the buffer holds text that is neither what it started from nor
    /// what was saved last. This reads the whole text, so it is not for every key.
    pub(crate) fn has_unsaved_text(&self) -> bool {
        self.modified
            && !self.text.trim().is_empty()
            && self
                .original
                .is_none_or(|original| !original.matches(&self.text))
    }

    /// The line and column of the cursor, both one-based, for the status bar.
    #[must_use]
    pub fn position(&self) -> (usize, usize) {
        let line_index = self.line_index_at(self.cursor);
        let line_start = self.line_starts[line_index];
        let column = self.text[line_start..self.cursor].chars().count() + 1;
        (line_index + 1, column)
    }

    /// How many lines the buffer has. An empty buffer is one line.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Whether anything can be undone, for the interface to say so.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    /// Whether anything can be redone.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    // ------------------------------------------------------------- editing

    /// Inserts a character at the cursor.
    pub fn insert(&mut self, ch: char) {
        // One undo step is one word and the space that follows it. The step ends
        // when a word starts, not when a space is typed, so undo takes back
        // "two" rather than leaving a stranded space behind.
        let starts_a_word = self.last_insert_was_space && !ch.is_whitespace();
        let coalesce = self.last_edit == Some(EditKind::Insert) && !starts_a_word;
        self.record(EditKind::Insert, coalesce);
        self.last_insert_was_space = ch.is_whitespace();
        self.insert_char_at(self.cursor, ch);
        self.cursor += ch.len_utf8();
        self.after_edit();
    }

    /// Inserts a line break, keeping the indentation of the line it left.
    ///
    /// Indented SQL that loses its indentation on every newline is SQL people
    /// stop indenting.
    pub fn insert_newline(&mut self) {
        self.record(EditKind::Insert, false);
        self.last_insert_was_space = true;
        let separator = self.line_break_to_insert(self.cursor);
        let indent: String = self
            .current_line()
            .chars()
            .take_while(|c| *c == ' ')
            .collect();
        let mut inserted = String::with_capacity(indent.len() + separator.len());
        inserted.push_str(separator);
        // Only the indentation before the cursor is copied. Splitting a line in
        // the middle of its text must not invent leading spaces from further on.
        let column = self.column();
        inserted.push_str(&indent[..indent.len().min(column)]);
        self.insert_str_at(self.cursor, &inserted);
        self.cursor += inserted.len();
        self.after_edit();
    }

    /// Deletes the character or complete line break before the cursor.
    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let previous = self.previous_boundary(self.cursor);
        self.record(EditKind::Delete, self.last_edit == Some(EditKind::Delete));
        self.splice_text(previous..self.cursor, "");
        self.cursor = previous;
        self.after_edit();
    }

    /// Deletes the character or complete line break after the cursor.
    pub fn delete_forward(&mut self) {
        if self.cursor >= self.text.len() {
            return;
        }
        let next = self.next_boundary(self.cursor);
        self.record(EditKind::Delete, self.last_edit == Some(EditKind::Delete));
        self.splice_text(self.cursor..next, "");
        self.after_edit();
    }

    /// Deletes from the cursor back to the start of the previous word.
    pub fn delete_word_left(&mut self) {
        let target = self.word_left_from(self.cursor);
        if target == self.cursor {
            return;
        }
        self.record(EditKind::Delete, false);
        self.splice_text(target..self.cursor, "");
        self.cursor = target;
        self.after_edit();
    }

    /// Replaces the whole buffer, for example when loading a file.
    ///
    /// This is undoable like any other change: text arriving from elsewhere is
    /// exactly the kind of thing someone wants back.
    pub fn set_text(&mut self, text: impl Into<String>) {
        if self.replace_buffer(text.into()) {
            // Loading is not editing: the buffer matches what it was loaded from.
            self.mark_saved();
        }
    }

    /// Replaces the whole buffer as an edit rather than a file load, keeping
    /// the saved baseline so unsaved-draft checks still count the replacement.
    pub fn replace_text(&mut self, text: impl Into<String>) {
        let draft = self.has_unsaved_text();
        if self.replace_buffer(text.into()) {
            self.modified = true;
            if let Some(replaced) = self.past.back_mut() {
                replaced.replaced_draft = draft;
            }
        }
    }

    /// The drafts that [`Self::replace_text`] took away and that only undo still
    /// holds. One that was undone, saved or put back into the text is not among them.
    pub(crate) fn replaced_drafts(&self) -> impl Iterator<Item = &str> {
        self.past
            .iter()
            .filter(|snapshot| snapshot.replaced_draft)
            .map(|snapshot| &*snapshot.text)
            .filter(|draft| {
                !self.text.contains(draft.trim())
                    && self
                        .original
                        .is_none_or(|original| !original.matches(draft))
            })
    }

    fn replace_buffer(&mut self, text: String) -> bool {
        if text == *self.text && !self.missing_recovery_tail {
            return false;
        }
        self.record(EditKind::Replace, false);
        self.replace_all_text(text);
        self.missing_recovery_tail = false;
        self.cursor = self.text.len();
        self.goal_column = None;
        self.last_edit = Some(EditKind::Replace);
        self.revision = self.revision.wrapping_add(1);
        self.window = crate::app::list_window::ListWindow::default();
        self.held_column = None;
        true
    }

    /// Replaces one UTF-8-safe range, for example the word accepted from a
    /// completion menu.
    ///
    /// This is deliberately one non-coalesced edit. Accepting a candidate is a
    /// single user decision, so one undo returns the exact text and cursor that
    /// existed before the menu changed anything.
    pub fn replace_range(&mut self, range: std::ops::Range<usize>, replacement: &str) {
        if range.start > range.end
            || range.end > self.text.len()
            || !self.text.is_char_boundary(range.start)
            || !self.text.is_char_boundary(range.end)
            || &self.text[range.clone()] == replacement
        {
            return;
        }
        self.record(EditKind::Replace, false);
        let replaced =
            crate::query::completion::replace_range(&mut self.text, range.clone(), replacement);
        debug_assert!(replaced);
        self.update_line_starts_for_splice(range.clone(), replacement);
        self.cursor = range.start + replacement.len();
        self.last_insert_was_space = replacement.chars().last().is_some_and(char::is_whitespace);
        self.after_edit();
    }

    /// Inserts application-provided text unchanged as one undoable edit.
    pub(super) fn insert_literal(&mut self, text: &str) {
        self.replace_range(self.cursor..self.cursor, text);
    }

    /// Finds non-overlapping UTF-8-safe literal matches of `needle` in the
    /// buffer, capped at [`MAX_FIND_MATCHES`]. Returns `(matches, capped)`.
    #[must_use]
    pub fn find_matches(
        &self,
        needle: &str,
        case_sensitive: bool,
    ) -> (Vec<std::ops::Range<usize>>, bool) {
        if needle.is_empty() {
            return (Vec::new(), false);
        }
        let mut matches = Vec::new();
        let mut capped = false;
        if case_sensitive {
            for (start, _) in self.text.match_indices(needle) {
                if matches.len() >= MAX_FIND_MATCHES {
                    capped = true;
                    break;
                }
                matches.push(start..start + needle.len());
            }
            return (matches, capped);
        }
        if self.text.is_ascii() && needle.is_ascii() {
            let hay = self.text.as_bytes();
            let pat = needle.as_bytes();
            let mut idx = 0usize;
            while idx + pat.len() <= hay.len() {
                if hay[idx..idx + pat.len()].eq_ignore_ascii_case(pat) {
                    if matches.len() >= MAX_FIND_MATCHES {
                        capped = true;
                        break;
                    }
                    matches.push(idx..idx + pat.len());
                    idx += pat.len();
                } else {
                    idx += 1;
                }
            }
            return (matches, capped);
        }
        let needle_lower: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
        let mut byte_idx = 0usize;
        while byte_idx < self.text.len() {
            if let Some(end_byte) = match_case_insensitive_at(&self.text[byte_idx..], &needle_lower)
            {
                if matches.len() >= MAX_FIND_MATCHES {
                    capped = true;
                    break;
                }
                matches.push(byte_idx..byte_idx + end_byte);
                byte_idx += end_byte;
            } else if let Some(ch) = self.text[byte_idx..].chars().next() {
                byte_idx += ch.len_utf8();
            } else {
                break;
            }
        }
        (matches, capped)
    }

    /// Replaces one validated char-boundary range as a single undo step.
    pub fn replace_match(&mut self, range: std::ops::Range<usize>, replacement: &str) -> bool {
        if range.start > range.end
            || range.end > self.text.len()
            || !self.text.is_char_boundary(range.start)
            || !self.text.is_char_boundary(range.end)
            || &self.text[range.clone()] == replacement
        {
            return false;
        }
        self.record(EditKind::Replace, false);
        let replaced =
            crate::query::completion::replace_range(&mut self.text, range.clone(), replacement);
        debug_assert!(replaced);
        self.update_line_starts_for_splice(range.clone(), replacement);
        self.cursor = range.start + replacement.len();
        self.last_insert_was_space = replacement.chars().last().is_some_and(char::is_whitespace);
        self.end_undo_run();
        self.after_edit();
        true
    }

    /// Replaces all literal matches of `needle` (up to [`MAX_FIND_MATCHES`]) in
    /// one pass as a single atomic undo step, returning the replacement count.
    pub fn replace_all(&mut self, needle: &str, replacement: &str, case_sensitive: bool) -> usize {
        if needle.is_empty() {
            return 0;
        }
        let (matches, _) = self.find_matches(needle, case_sensitive);
        if matches.is_empty() {
            return 0;
        }
        let mut out = String::with_capacity(self.text.len());
        let mut last = 0usize;
        let old_cursor = self.cursor;
        let mut new_cursor = None;
        for range in &matches {
            if new_cursor.is_none() && old_cursor <= range.start {
                new_cursor = Some(out.len() + (old_cursor - last));
            }
            out.push_str(&self.text[last..range.start]);
            out.push_str(replacement);
            if new_cursor.is_none() && old_cursor < range.end {
                new_cursor = Some(out.len());
            }
            last = range.end;
        }
        let mapped_cursor = new_cursor.unwrap_or_else(|| out.len() + (old_cursor - last));
        out.push_str(&self.text[last..]);
        if out == *self.text {
            return 0;
        }
        self.record(EditKind::Replace, false);
        self.replace_all_text(out);
        self.cursor = mapped_cursor;
        self.last_insert_was_space = replacement.chars().last().is_some_and(char::is_whitespace);
        self.end_undo_run();
        self.after_edit();
        matches.len()
    }

    /// Inserts pasted text at the cursor as one non-coalesced undo step.
    ///
    /// Pasted text is typed text that arrived all at once. CRLF and CR line
    /// endings become LF so a query copied on Windows reads the same here, and
    /// the whole paste is a single edit so one undo takes back exactly what
    /// appeared. A paste over [`PASTE_LIMIT_BYTES`], or one that is empty after
    /// normalisation, is refused without touching the buffer, the cursor, the
    /// revision or the undo history.
    ///
    /// Returns whether the text was inserted.
    pub fn insert_paste(&mut self, text: &str) -> bool {
        if text.len() > PASTE_LIMIT_BYTES {
            return false;
        }
        let normalised = normalise_line_endings(text);
        if normalised.is_empty() {
            return false;
        }
        self.record(EditKind::Insert, false);
        self.last_insert_was_space = normalised.chars().last().is_some_and(char::is_whitespace);
        self.insert_str_at(self.cursor, &normalised);
        self.cursor += normalised.len();
        // The paste is one step and the run it starts ends here, so typing after
        // it is a step of its own rather than being folded back into the paste.
        self.end_undo_run();
        self.after_edit();
        true
    }

    /// Inserts a whole statement as one undoable edit, on lines of its own.
    ///
    /// It never lands inside another statement or behind its text: it goes after the
    /// one that the cursor is in, which gets the `;` that it lacks, because PostgreSQL
    /// would read the two as one. Refuses what [`Self::insert_paste`] refuses.
    pub fn insert_statement(&mut self, sql: &str) -> bool {
        let sql = normalise_line_endings(sql);
        if sql.is_empty() || sql.len() > PASTE_LIMIT_BYTES {
            return false;
        }
        let (at, mut lead) = self.statement_gap();
        let eol = self.line_break_to_insert(at);
        let line_start = self.line_starts[self.line_index_at(at)];
        if lead.is_empty() && !self.text[line_start..at].trim().is_empty() {
            lead.push_str(eol);
        }
        let line_end = line_content_end(&self.text, self.line_feed_after(at));
        let tail = if self.text[at..line_end].trim().is_empty() {
            ""
        } else {
            eol
        };
        self.record(EditKind::Insert, false);
        self.last_insert_was_space = false;
        self.insert_str_at(at, &format!("{lead}{sql}{tail}"));
        self.cursor = at + lead.len() + sql.len();
        self.end_undo_run();
        self.after_edit();
        true
    }

    /// Where a new statement goes for this cursor, and what ends the one before it.
    fn statement_gap(&self) -> (usize, String) {
        use crate::query::statements::{ends_in_line_comment, statement_at};

        let text: &str = &self.text;
        let Some(near) = statement_at(text, self.cursor) else {
            // Nothing but space and comments.
            let blank = text[self.line_start()..self.line_end()].trim().is_empty();
            return (if blank { self.cursor } else { text.len() }, String::new());
        };
        if self.cursor < near.start {
            return (self.cursor, String::new());
        }
        if !near.terminated {
            let eol = self.line_break_to_insert(near.end);
            // A psql command ends with its line.
            let close = if near.text.starts_with('\\') {
                String::new()
            } else if ends_in_line_comment(&near.text) {
                format!("{eol};")
            } else {
                ";".to_owned()
            };
            return (near.end, format!("{close}{eol}"));
        }
        let closed = text[near.end..]
            .find(';')
            .map_or(text.len(), |semicolon| near.end + semicolon + 1);
        let at = self.cursor.max(closed);
        let line_end = line_content_end(text, self.line_feed_after(at));
        // A comment behind the statement stays there, and stays whole.
        if text[at..line_end].trim_start().starts_with("--")
            || ends_in_line_comment(&text[closed..at])
        {
            (line_end, String::new())
        } else {
            (at, String::new())
        }
    }

    /// Toggles a `-- ` SQL line comment on the current line, preserving leading
    /// whitespace indentation, as one non-coalesced undo step.
    pub fn toggle_line_comment(&mut self) -> bool {
        let start = self.line_start();
        let end = self.line_end();
        let line = &self.text[start..end];
        let indent_bytes: usize = line
            .chars()
            .take_while(|ch| ch.is_whitespace())
            .map(char::len_utf8)
            .sum();
        let anchor = start + indent_bytes;
        let rest = &line[indent_bytes..];
        let has_comment_space = rest.starts_with("-- ");
        let has_comment_bare = !has_comment_space && rest.starts_with("--");

        self.end_undo_run();
        self.record(EditKind::Replace, false);
        if has_comment_space {
            self.splice_text(anchor..anchor + 3, "");
            if self.cursor >= anchor + 3 {
                self.cursor -= 3;
            } else if self.cursor > anchor {
                self.cursor = anchor;
            }
        } else if has_comment_bare {
            self.splice_text(anchor..anchor + 2, "");
            if self.cursor >= anchor + 2 {
                self.cursor -= 2;
            } else if self.cursor > anchor {
                self.cursor = anchor;
            }
        } else {
            self.insert_str_at(anchor, "-- ");
            if self.cursor >= anchor {
                self.cursor += 3;
            }
        }
        self.end_undo_run();
        self.after_edit();
        true
    }

    /// Duplicates the current line immediately below and places the caret at
    /// the corresponding character column on the new line as one undo step.
    pub fn duplicate_line(&mut self) -> bool {
        let start = self.line_start();
        let end = self.line_end();
        let column = self.column();
        let line_text = &self.text[start..end];
        let separator = self.line_break_to_insert(end);

        let mut inserted = String::with_capacity(line_text.len() + separator.len());
        inserted.push_str(separator);
        inserted.push_str(line_text);

        self.end_undo_run();
        self.record(EditKind::Replace, false);
        self.insert_str_at(end, &inserted);
        self.cursor = self.offset_in_line(end + separator.len(), column);
        self.end_undo_run();
        self.after_edit();
        true
    }

    /// Swaps the current line with the line above, keeping the caret on the
    /// moved line at its character column as one undo step.
    ///
    /// Returns `false` at the first line or when moving would join a literal CR to LF.
    pub fn move_line_up(&mut self) -> bool {
        let start = self.line_start();
        if start == 0 {
            return false;
        }
        let previous_lf = start - 1;
        let previous_start = self.text[..previous_lf]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        self.swap_adjacent_line_bodies(
            previous_start,
            previous_lf,
            self.line_feed_after(self.cursor),
        )
    }

    /// Swaps the current line with the line below, keeping the caret on the
    /// moved line at its character column as one undo step.
    ///
    /// Returns `false` at the last line or when moving would join a literal CR to LF.
    pub fn move_line_down(&mut self) -> bool {
        let lf = self.line_feed_after(self.cursor);
        if lf == self.text.len() {
            return false;
        }
        let next_start = lf + 1;
        let next_end = self.line_feed_after(next_start);
        self.swap_adjacent_line_bodies(self.line_start(), lf, next_end)
    }

    fn swap_adjacent_line_bodies(
        &mut self,
        upper_start: usize,
        upper_lf: usize,
        lower_end: usize,
    ) -> bool {
        let lower_start = upper_lf + 1;
        let upper_content_end = line_content_end(&self.text, upper_lf);
        let lower_content_end = line_content_end(&self.text, lower_end);
        let upper = &self.text[upper_start..upper_content_end];
        let separator = &self.text[upper_content_end..lower_start];
        let lower = &self.text[lower_start..lower_content_end];
        let lower_has_lf_only = lower_end < self.text.len() && lower_content_end == lower_end;
        if (separator == "\n" && lower.ends_with('\r'))
            || (lower_has_lf_only && upper.ends_with('\r'))
        {
            return false;
        }
        let (moved_start, moved_len) = if self.cursor < lower_start {
            (upper_start + lower.len() + separator.len(), upper.len())
        } else {
            (upper_start, lower.len())
        };
        let column = self.column();
        let swapped = format!("{lower}{separator}{upper}");

        self.end_undo_run();
        self.record(EditKind::Replace, false);
        self.splice_text(upper_start..lower_content_end, &swapped);
        self.cursor = self
            .offset_in_line(moved_start, column)
            .min(moved_start + moved_len);
        self.end_undo_run();
        self.after_edit();
        true
    }

    /// Deletes the current line cleanly (including its line break and
    /// preserving surrounding LF/CRLF separators) as one undo step.
    ///
    /// Returns `false` when the buffer is already empty.
    pub fn delete_line(&mut self) -> bool {
        if self.text.is_empty() {
            return false;
        }
        let column = self.column();
        let start = self.line_start();
        let lf = self.line_feed_after(self.cursor);

        self.end_undo_run();
        self.record(EditKind::Replace, false);
        if lf < self.text.len() {
            self.splice_text(start..lf + 1, "");
            self.cursor = self.offset_in_line(start, column);
        } else if start > 0 {
            let prev_break_start = line_content_end(&self.text, start - 1);
            let text_len = self.text.len();
            self.splice_text(prev_break_start..text_len, "");
            let new_line_start = self.line_starts[self.line_index_at(prev_break_start)];
            self.cursor = self.offset_in_line(new_line_start, column);
        } else {
            self.replace_all_text(String::new());
            self.cursor = 0;
        }
        self.end_undo_run();
        self.after_edit();
        true
    }

    /// Jumps the caret to the first non-whitespace byte (or line end if
    /// whitespace-only) of `one_based_line`, clamping to `1..=line_count()`.
    ///
    /// Returns `false` for line `0` without changing cursor, buffer text,
    /// `modified`, `revision`, or undo/redo history.
    pub fn jump_to_line(&mut self, one_based_line: usize) -> bool {
        if one_based_line == 0 {
            return false;
        }
        let target_line = one_based_line.min(self.line_count());
        let line_start = self.start_of_line(target_line);
        let line_end = line_content_end(&self.text, self.line_feed_after(line_start));
        let first_non_ws = self.text[line_start..line_end]
            .char_indices()
            .find(|(_, ch)| !ch.is_whitespace())
            .map_or(line_end, |(offset, _)| line_start + offset);
        self.set_cursor(first_non_ws);
        true
    }

    /// Takes back the last change.
    pub fn undo(&mut self) {
        let Some(previous) = self.past.pop_back() else {
            return;
        };
        self.past_bytes -= previous.text.len();
        // A step only changes sides here. Dropping one could lose the newest text,
        // which is nowhere else, so that only a new change makes room.
        self.future.push_back(Snapshot {
            replaced_draft: previous.replaced_draft,
            ..self.snapshot()
        });
        self.restore_snapshot(previous);
    }

    /// Puts back what undo took away.
    pub fn redo(&mut self) {
        let Some(next) = self.future.pop_back() else {
            return;
        };
        let current = Snapshot {
            replaced_draft: next.replaced_draft,
            ..self.snapshot()
        };
        self.past_bytes += current.text.len();
        self.past.push_back(current);
        self.restore_snapshot(next);
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: Arc::from(self.text.as_str()),
            cursor: self.cursor,
            missing_recovery_tail: self.missing_recovery_tail,
            replaced_draft: false,
        }
    }

    fn restore_snapshot(&mut self, snapshot: Snapshot) {
        self.replace_all_text(snapshot.text.to_string());
        self.missing_recovery_tail = snapshot.missing_recovery_tail;
        self.cursor = self.clamp_to_boundary(snapshot.cursor);
        self.goal_column = None;
        self.last_edit = None;
        self.modified = true;
        self.revision = self.revision.wrapping_add(1);
    }

    // ------------------------------------------------------------ movement

    /// Moves the cursor left by one character or complete line break.
    pub fn move_left(&mut self) {
        self.end_undo_run();
        self.goal_column = None;
        if self.cursor > 0 {
            self.cursor = self.previous_boundary(self.cursor);
        }
    }

    /// Moves the cursor right by one character or complete line break.
    pub fn move_right(&mut self) {
        self.end_undo_run();
        self.goal_column = None;
        if self.cursor < self.text.len() {
            self.cursor = self.next_boundary(self.cursor);
        }
    }

    /// Moves the cursor up one line, keeping the column where it can.
    pub fn move_up(&mut self) {
        self.end_undo_run();
        let start = self.line_start();
        if start == 0 {
            // Already on the first line: go to its beginning, which is what
            // every editor does and what stops the key feeling dead.
            self.cursor = 0;
            return;
        }
        let column = self.goal_column.unwrap_or_else(|| self.column());
        self.goal_column = Some(column);
        let previous_start = self.text[..start - 1]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        self.cursor = self.offset_in_line(previous_start, column);
    }

    /// Moves the cursor down one line, keeping the column where it can.
    pub fn move_down(&mut self) {
        self.end_undo_run();
        let end = self.line_feed_after(self.cursor);
        if end >= self.text.len() {
            self.cursor = self.text.len();
            return;
        }
        let column = self.goal_column.unwrap_or_else(|| self.column());
        self.goal_column = Some(column);
        self.cursor = self.offset_in_line(end + 1, column);
    }

    /// Moves to the first character of the line.
    pub fn move_line_start(&mut self) {
        self.end_undo_run();
        self.goal_column = None;
        self.cursor = self.line_start();
    }

    /// Moves past the last character of the line.
    pub fn move_line_end(&mut self) {
        self.end_undo_run();
        self.goal_column = None;
        self.cursor = self.line_end();
    }

    /// Moves to the start of the buffer.
    pub fn move_buffer_start(&mut self) {
        self.end_undo_run();
        self.goal_column = None;
        self.cursor = 0;
    }

    /// Moves to the end of the buffer.
    pub fn move_buffer_end(&mut self) {
        self.end_undo_run();
        self.goal_column = None;
        self.cursor = self.text.len();
    }

    /// Moves to the start of the previous word.
    pub fn move_word_left(&mut self) {
        self.end_undo_run();
        self.goal_column = None;
        self.cursor = self.word_left_from(self.cursor);
    }

    /// Moves past the end of the next word.
    pub fn move_word_right(&mut self) {
        self.end_undo_run();
        self.goal_column = None;
        self.cursor = self.word_right_from(self.cursor);
    }

    /// Moves up by a screenful, given how many lines are on screen.
    pub fn move_page_up(&mut self, lines: usize) {
        for _ in 0..lines.max(1) {
            self.move_up();
        }
    }

    /// Moves down by a screenful.
    pub fn move_page_down(&mut self, lines: usize) {
        for _ in 0..lines.max(1) {
            self.move_down();
        }
    }

    // ------------------------------------------------------------ internals

    /// Ends the run of edits that undo folds into one step.
    ///
    /// Typing, moving the cursor somewhere else, and typing again is two changes
    /// to the person who did it, so it must be two undo steps. Without this the
    /// two runs coalesce and one undo takes back work in a place the cursor is
    /// no longer near, which reads as the editor losing text.
    fn end_undo_run(&mut self) {
        self.last_edit = None;
    }

    /// Records the state before a change, unless it folds into the last one.
    fn record(&mut self, kind: EditKind, coalesce: bool) {
        if !coalesce {
            let snapshot = self.snapshot();
            push_history(&mut self.past, &mut self.past_bytes, snapshot);
        }
        // A new change makes the redo path unreachable, as it does everywhere.
        self.future.clear();
        self.last_edit = Some(kind);
    }

    fn insert_char_at(&mut self, offset: usize, ch: char) {
        self.text.insert(offset, ch);
        let mut buf = [0u8; 4];
        let inserted = ch.encode_utf8(&mut buf);
        self.update_line_starts_for_splice(offset..offset, inserted);
    }

    fn insert_str_at(&mut self, offset: usize, inserted: &str) {
        self.text.insert_str(offset, inserted);
        self.update_line_starts_for_splice(offset..offset, inserted);
    }

    fn splice_text(&mut self, range: std::ops::Range<usize>, replacement: &str) {
        self.text.replace_range(range.clone(), replacement);
        self.update_line_starts_for_splice(range, replacement);
    }

    fn replace_all_text(&mut self, text: String) {
        self.line_starts = compute_line_starts(&text);
        self.text = text.into();
    }

    fn update_line_starts_for_splice(&mut self, range: std::ops::Range<usize>, inserted: &str) {
        let remove_start = self
            .line_starts
            .partition_point(|&start| start <= range.start);
        let remove_end = self
            .line_starts
            .partition_point(|&start| start <= range.end);
        let old_len = range.end - range.start;
        let new_len = inserted.len();
        if new_len > old_len {
            let delta = new_len - old_len;
            for start in &mut self.line_starts[remove_end..] {
                *start += delta;
            }
        } else if old_len > new_len {
            let delta = old_len - new_len;
            for start in &mut self.line_starts[remove_end..] {
                *start -= delta;
            }
        }
        let has_newline = inserted.as_bytes().contains(&b'\n');
        if remove_start == remove_end && !has_newline {
            return;
        }
        if remove_start == remove_end && remove_end == self.line_starts.len() {
            for (offset, byte) in inserted.bytes().enumerate() {
                if byte == b'\n' {
                    self.line_starts.push(range.start + offset + 1);
                }
            }
            return;
        }
        let added = inserted
            .bytes()
            .enumerate()
            .filter_map(|(offset, byte)| (byte == b'\n').then_some(range.start + offset + 1));
        self.line_starts.splice(remove_start..remove_end, added);
    }

    /// Zero-based index of the line containing `byte_offset`.
    fn line_index_at(&self, byte_offset: usize) -> usize {
        self.line_starts
            .partition_point(|&start| start <= byte_offset)
            .saturating_sub(1)
    }

    fn after_edit(&mut self) {
        // Splicing text can bring a CR and LF together at the caret.
        self.cursor = self.clamp_to_boundary(self.cursor);
        self.modified = true;
        self.goal_column = None;
        self.revision = self.revision.wrapping_add(1);
    }

    /// The byte offset of the start of the line the cursor is on.
    fn line_start(&self) -> usize {
        self.line_starts[self.line_index_at(self.cursor)]
    }

    /// The first byte of a numbered line, or the buffer end.
    fn start_of_line(&self, one_based_line: usize) -> usize {
        if one_based_line <= 1 {
            return 0;
        }
        self.line_starts
            .get(one_based_line - 1)
            .copied()
            .unwrap_or(self.text.len())
    }

    /// The end of the current line body.
    fn line_end(&self) -> usize {
        line_content_end(&self.text, self.line_feed_after(self.cursor))
    }

    /// The LF at or after a byte offset, or the buffer end.
    fn line_feed_after(&self, start: usize) -> usize {
        let line_index = self.line_index_at(start);
        self.line_starts
            .get(line_index + 1)
            .map_or(self.text.len(), |&next_start| next_start - 1)
    }

    fn line_break_to_insert(&self, at: usize) -> &'static str {
        let end = self.line_feed_after(at);
        let lf = if end < self.text.len() {
            end
        } else {
            self.line_start().saturating_sub(1)
        };
        // A new LF alone would consume a literal CR just before the insertion.
        if self.text[..at].ends_with('\r') || line_content_end(&self.text, lf) < lf {
            "\r\n"
        } else {
            "\n"
        }
    }

    /// The text of the line the cursor is on.
    fn current_line(&self) -> &str {
        &self.text[self.line_start()..self.line_end()]
    }

    /// The cursor's column, in characters, zero-based.
    fn column(&self) -> usize {
        self.text[self.line_start()..self.cursor].chars().count()
    }

    /// The offset of a column within the line starting at `start`, clamped to
    /// that line's length.
    fn offset_in_line(&self, start: usize, column: usize) -> usize {
        let end = line_content_end(&self.text, self.line_feed_after(start));
        let line = &self.text[start..end];
        line.char_indices()
            .nth(column)
            .map_or(end, |(index, _)| start + index)
    }

    fn previous_boundary(&self, from: usize) -> usize {
        if self.text.as_bytes()[..from].ends_with(b"\r\n") {
            return from - 2;
        }
        let mut index = from.saturating_sub(1);
        while index > 0 && !self.text.is_char_boundary(index) {
            index -= 1;
        }
        index
    }

    fn next_boundary(&self, from: usize) -> usize {
        if self.text.as_bytes()[from..].starts_with(b"\r\n") {
            return from + 2;
        }
        let mut index = (from + 1).min(self.text.len());
        while index < self.text.len() && !self.text.is_char_boundary(index) {
            index += 1;
        }
        index
    }

    fn clamp_to_boundary(&self, from: usize) -> usize {
        let mut index = from.min(self.text.len());
        while index > 0 && !self.text.is_char_boundary(index) {
            index -= 1;
        }
        line_content_end(&self.text, index)
    }

    /// The start of the word before an offset.
    ///
    /// Words are runs of the characters SQL identifiers are made of. Punctuation
    /// runs are their own words, so moving through `orders.customer_id` stops
    /// where someone editing it would expect.
    fn word_left_from(&self, from: usize) -> usize {
        let mut index = from;
        while index > 0 {
            let previous = self.previous_boundary(index);
            if self.char_at(previous).is_some_and(char::is_whitespace) {
                index = previous;
            } else {
                break;
            }
        }
        let Some(anchor) = index.checked_sub(1).and_then(|_| {
            let previous = self.previous_boundary(index);
            self.char_at(previous)
        }) else {
            return index;
        };
        let word = is_word_char(anchor);
        while index > 0 {
            let previous = self.previous_boundary(index);
            match self.char_at(previous) {
                Some(ch) if !ch.is_whitespace() && is_word_char(ch) == word => index = previous,
                _ => break,
            }
        }
        index
    }

    /// The end of the word after an offset.
    fn word_right_from(&self, from: usize) -> usize {
        let mut index = from;
        while index < self.text.len() && self.char_at(index).is_some_and(char::is_whitespace) {
            index = self.next_boundary(index);
        }
        let Some(anchor) = self.char_at(index) else {
            return index;
        };
        let word = is_word_char(anchor);
        while index < self.text.len() {
            match self.char_at(index) {
                Some(ch) if !ch.is_whitespace() && is_word_char(ch) == word => {
                    index = self.next_boundary(index);
                }
                _ => break,
            }
        }
        index
    }

    fn char_at(&self, index: usize) -> Option<char> {
        self.text[index..].chars().next()
    }
}

fn compute_line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (index, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(index + 1);
        }
    }
    starts
}

fn push_history(stack: &mut VecDeque<Snapshot>, bytes: &mut usize, snapshot: Snapshot) {
    *bytes += snapshot.text.len();
    stack.push_back(snapshot);
    while stack.len() > HISTORY_LIMIT || (stack.len() > 1 && *bytes > HISTORY_MAX_BYTES) {
        if let Some(dropped) = stack.pop_front() {
            *bytes -= dropped.text.len();
        }
    }
}

/// Maps an LF offset to the preceding line's body end, preserving a lone CR.
pub(crate) fn line_content_end(text: &str, line_feed_or_end: usize) -> usize {
    let preceding = line_feed_or_end.saturating_sub(1);
    let bytes = text.as_bytes();
    if bytes.get(line_feed_or_end) == Some(&b'\n') && bytes.get(preceding) == Some(&b'\r') {
        preceding
    } else {
        line_feed_or_end
    }
}

/// Whether a character is part of an identifier-like word.
fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

fn match_case_insensitive_at(haystack: &str, needle_lower: &[char]) -> Option<usize> {
    if needle_lower.is_empty() {
        return None;
    }
    let mut matched = 0usize;
    for (offset, ch) in haystack.char_indices() {
        for lower_ch in ch.to_lowercase() {
            if matched >= needle_lower.len() || lower_ch != needle_lower[matched] {
                return None;
            }
            matched += 1;
        }
        if matched == needle_lower.len() {
            return Some(offset + ch.len_utf8());
        }
    }
    None
}

/// Turns CRLF and lone CR into LF without touching any other character.
fn normalise_line_endings(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests;
