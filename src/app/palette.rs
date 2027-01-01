//! The command palette.
//!
//! One place to reach everything: commands, and the objects in the database.
//! Typing filters by subsequence rather than by prefix, so `cusord` finds
//! `customer_orders`, which is what makes a palette faster than a menu.
//!
//! The scorer is a few lines of our own rather than a dependency. It needs to be
//! predictable more than it needs to be clever: a user who types the initials of
//! a name expects that name first, every time.

use crate::app::grid::GridCommand;
use crate::app::message::Action;
use crate::app::model::{ExportFormat, Model, SubmissionSource};
use crate::buffer::MAX_EDITOR_BUFFERS;
use crate::config::ThemeChoice;
use crate::metacommand::COMMAND_TEMPLATES;
use crate::platform::FileVersion;
use crate::query::value::sanitize_for_display;
use std::path::PathBuf;

pub(crate) const PSQL_REMOVAL_UNAVAILABLE: &str = "No psql command to remove";
pub(crate) const PSQL_WATCH_AMBIGUOUS: &str = r"Repeated \watch. Edit the line.";

pub(crate) fn ambiguous_watch_notice(model: &Model) -> Option<&'static str> {
    crate::metacommand::has_ambiguous_watch_target(model.editor.text())
        .then_some(PSQL_WATCH_AMBIGUOUS)
}

/// What choosing an entry does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteCommand {
    /// Perform an action, exactly as a key binding would.
    Run(Action),
    /// Explain why a guided psql edit is unavailable.
    UnavailablePsqlEdit {
        /// Command being explained.
        action: Action,
        /// Guidance shown while the row is selected.
        reason: &'static str,
    },
    /// Explain why the selected relation needs too many values for an INSERT template.
    UnavailableInsertTemplate(String),
    /// Switch directly to a built-in theme for this session.
    SelectTheme(ThemeChoice),
    /// Open the read-only connection and authentication details surface.
    ConnectionDetails,
    /// Open fixed client-side notice retention accounting.
    NoticeDetails,
    /// Select a named profile or the default connection route.
    ConnectProfile(Option<String>),
    /// Connect again with the address and flags of the command line.
    ConnectAsStarted,
    /// Select the shape for an interactive retained-row export.
    ChooseExportFormat(ExportFormat),
    /// Insert text at the cursor, for example a qualified object name.
    Insert(String),
    /// Move the active editor caret to a byte offset without changing text.
    JumpToOffset(usize),
    /// Switch the active editor buffer tab by stable buffer id.
    SwitchEditorBuffer(u64),
    /// Open a saved query by name.
    Open(String),
    /// Review a selected saved query's removal.
    ReviewSavedRemoval {
        name: String,
        path: PathBuf,
        version: Option<FileVersion>,
    },
    /// Move the confirmed saved query to a recovery sibling.
    RemoveSavedQuery {
        name: String,
        path: PathBuf,
        version: FileVersion,
    },
    /// Close this picker without applying a change.
    KeepSavedQuery,
    /// Return to the original Save prompt without writing.
    EditSavedQueryName {
        /// Name supplied before the review.
        name: String,
        /// Editor source that supplied the draft.
        source: SubmissionSource,
    },
    /// Save the reviewed draft over the reviewed version of a saved query.
    ReplaceSavedQuery {
        /// Name supplied before the review.
        name: String,
        /// Editor source that supplied the draft.
        source: SubmissionSource,
        /// Exact file version shown for replacement.
        target: crate::queries::SavedQueryRevision,
    },
    /// Apply a guided edit to the editor that was reviewed.
    EditPsql {
        /// Buffer and revision shown in the review.
        source: SubmissionSource,
        /// Exact local edit the user selected.
        edit: PsqlEdit,
    },
    /// Apply a view-only result-grid command.
    Grid(GridCommand),
    /// Toggle one result source column by position.
    ResultColumn(usize),
    /// Jump to one result source column by position without rerunning SQL.
    JumpToResultColumn(usize),
    /// Update `SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL ...`.
    SetSessionIsolation(crate::query::tx::IsolationLevel),
    /// Start an explicit transaction via `BEGIN ISOLATION LEVEL ...`.
    BeginTransactionWithIsolation(crate::query::tx::IsolationLevel),
}

impl PaletteCommand {
    /// A status message for a row that cannot be activated.
    pub(crate) fn unavailable_reason(&self) -> Option<&str> {
        match self {
            Self::UnavailablePsqlEdit { reason, .. } => Some(reason),
            Self::UnavailableInsertTemplate(reason) => Some(reason),
            _ => None,
        }
    }
}

/// Local edits available from the psql command picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PsqlEdit {
    /// Prepare a single command in a scratch tab.
    Prepare(&'static str),
    /// Append the already-validated watch suffix to the current statement.
    AppendWatch(&'static str),
    /// Remove the exact directive bytes from the reviewed editor revision.
    Remove(std::ops::Range<usize>),
}

/// Why a reviewed edit cannot be applied to the current editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PsqlEditBlock {
    EditorChanged,
    TargetChanged,
    AtLimit,
}

impl PsqlEditBlock {
    pub(crate) fn notice(self) -> String {
        match self {
            Self::EditorChanged => "The editor changed. Open the command picker again.".to_owned(),
            Self::TargetChanged => "Tab target changed. Reopen the picker.".to_owned(),
            Self::AtLimit => {
                format!("Close a tab before opening another. {MAX_EDITOR_BUFFERS} tabs are open.")
            }
        }
    }
}

impl PsqlEdit {
    fn prepared_literal(&self) -> Option<&'static str> {
        self.prepared_text()
            .map(|text| text.trim_start_matches(['\r', '\n']))
    }

    pub(crate) fn prepared_text(&self) -> Option<&'static str> {
        match self {
            Self::Prepare(text) | Self::AppendWatch(text) => Some(text),
            Self::Remove(_) => None,
        }
    }

    pub(crate) fn prepared_argument(
        &self,
    ) -> Option<crate::metacommand::EditableArgument<'static>> {
        crate::metacommand::editable_argument(self.prepared_text()?)
    }

    pub(crate) fn check(
        &self,
        model: &Model,
        source: SubmissionSource,
        reviewed_target: Option<PsqlScratchTarget>,
    ) -> Result<(), PsqlEditBlock> {
        if source != model.editor_submission(None) {
            return Err(PsqlEditBlock::EditorChanged);
        }
        if matches!(self, Self::Prepare(_)) {
            let target = PsqlScratchTarget::for_editor(model);
            if reviewed_target != Some(target) {
                return Err(PsqlEditBlock::TargetChanged);
            }
            if target == PsqlScratchTarget::AtLimit {
                return Err(PsqlEditBlock::AtLimit);
            }
        }
        Ok(())
    }
}

/// Where a standalone psql command can be staged when the picker opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PsqlScratchTarget {
    Current,
    New,
    AtLimit,
}

impl PsqlScratchTarget {
    pub(crate) fn for_editor(model: &Model) -> Self {
        let buffer = model.buffers.active_buffer();
        if model.editor.text().is_empty()
            && buffer.file_path.is_none()
            && buffer.saved_query_name.is_none()
        {
            Self::Current
        } else if model.buffers.count() < MAX_EDITOR_BUFFERS {
            Self::New
        } else {
            Self::AtLimit
        }
    }

    pub(crate) const fn tab_label(self) -> &'static str {
        match self {
            Self::Current => "Current scratch tab",
            Self::New | Self::AtLimit => "New scratch tab",
        }
    }
}

/// One entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteEntry {
    /// What the user reads.
    pub label: String,
    /// Secondary text: a key binding, a type, a schema.
    pub detail: String,
    /// A short word saying which group this belongs to.
    pub group: &'static str,
    /// What happens when it is chosen.
    pub command: PaletteCommand,
}

/// The palette's state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Palette {
    /// What has been typed.
    pub query: String,
    /// Everything that could be chosen.
    pub entries: Vec<PaletteEntry>,
    /// Selected position within the current matches.
    pub selected: usize,
    /// The drawn list window retained during pointer navigation.
    pointer_window_start: Option<usize>,
    /// First wrapped row shown in the guided psql removal review.
    pub(crate) review_scroll: usize,
    /// Whether what it lists is still being read.
    ///
    /// The definition panel opens while it waits rather than after; so does
    /// this, for the same reason: a key that appears to do nothing is a key
    /// people press again.
    pub loading: bool,
    /// What this palette is for, shown in its title.
    ///
    /// The same widget searches commands, objects and past statements. Saying
    /// which is open is the difference between one overlay and three.
    pub purpose: Purpose,
    /// Context for a picker, or the display-safe target of a removal review.
    pub context_note: Option<String>,
    /// Scratch destination reviewed by the guided prepare picker.
    pub(crate) psql_scratch_target: Option<PsqlScratchTarget>,
    /// Rich saved-query metadata when populated from `Library::list()`.
    saved_queries: Vec<crate::queries::SavedQuery>,
    /// Rich local history metadata when opened from `Action::OpenHistory`.
    history_entries: Vec<crate::history::Entry>,
    /// Pre-formatted SQL previews indexed alongside outline entries.
    outline_previews: Vec<Vec<String>>,
}

/// What a palette is searching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Purpose {
    /// Actions that can do useful work in the current context.
    Commands,
    /// Commands and database objects.
    #[default]
    GoTo,
    /// Statements that have run.
    History,
    /// What an object depends on and what depends on it.
    Dependencies,
    /// Queries saved as files.
    SavedQueries,
    /// Search saved files to review a removal.
    RemoveSavedQueries,
    /// Confirm moving one exact saved file out of the library.
    ConfirmSavedRemoval,
    /// Choose whether to replace one exact saved file or change the name.
    ConfirmSavedReplacement,
    /// Commands that can be prepared in the editor.
    PreparePsql,
    /// Preview removing an existing psql directive.
    RemovePsql,
    /// View-only controls for the focused result grid.
    ResultControls,
    /// Source columns in the focused result grid.
    ResultColumns,
    /// Searchable column jump picker for the focused result grid.
    ResultColumnJump,
    /// Named profiles and the default connection route.
    Connections,
    /// File shapes for the retained interactive result.
    ExportFormats,
    /// Offline SQL statements extracted from the active editor draft.
    StatementOutline,
    /// Searchable switcher over open SQL editor buffer tabs.
    EditorBuffers,
    /// Select a PostgreSQL session default transaction isolation level.
    SetSessionIsolation,
    /// Select an isolation level to start an explicit PostgreSQL transaction.
    BeginWithIsolation,
}

impl Purpose {
    /// The title of the overlay, including how to leave it.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Commands => " Command palette  Type to search ",
            Self::GoTo => " Go to  Enter to choose, Esc to cancel ",
            Self::History => " History  Enter puts it in the editor, Esc to cancel ",
            Self::Dependencies => {
                " Dependencies  Enter puts the name in the editor, Esc to cancel "
            }
            Self::SavedQueries => " Saved queries  Enter opens it, Esc to cancel ",
            Self::RemoveSavedQueries => " Remove saved query  Choose a file to review ",
            Self::ConfirmSavedRemoval => " Review saved query removal ",
            Self::ConfirmSavedReplacement => " Replace saved query ",
            Self::PreparePsql => " Prepare psql command  Choose a command to edit ",
            Self::RemovePsql => " Remove psql command ",
            Self::ResultControls => " Result grid  Enter applies, Esc to cancel ",
            Self::ResultColumns => " Result columns  Enter toggles, Esc to cancel ",
            Self::ResultColumnJump => " Jump to column  Enter jumps, Esc to cancel ",
            Self::Connections => " Connection picker  Enter to connect, Esc to cancel ",
            Self::ExportFormats => " Export format  Enter to choose, Esc to cancel ",
            Self::StatementOutline => {
                " Statement outline  Enter jumps to statement, Esc to cancel "
            }
            Self::EditorBuffers => " Editor buffers  Enter switches, Esc to cancel ",
            Self::SetSessionIsolation => {
                " Session isolation  Enter applies default, Esc to cancel "
            }
            Self::BeginWithIsolation => {
                " Begin transaction  Enter starts isolation level, Esc to cancel "
            }
        }
    }

    /// What is said when nothing matches.
    #[must_use]
    pub const fn empty_message(self) -> &'static str {
        match self {
            Self::Commands => " No commands match.",
            Self::GoTo => " Nothing matches that.",
            Self::History => " No statement matches that.",
            Self::Dependencies => " Nothing here depends on it, and it depends on nothing here.",
            Self::SavedQueries | Self::RemoveSavedQueries => " Use Save query to keep SQL here. ",
            Self::ConfirmSavedRemoval | Self::ConfirmSavedReplacement => {
                " No action matches. Clear the search or close the review. "
            }
            Self::PreparePsql => " No psql command matches that. ",
            Self::RemovePsql => " No edit matches that. ",
            Self::ResultControls => " No result-grid controls are available here.",
            Self::ResultColumns => " This result has no source columns.",
            Self::ResultColumnJump => " No result column matches that.",
            Self::Connections => {
                " No named connections are configured. The default route remains available."
            }
            Self::ExportFormats => " No export formats are available.",
            Self::StatementOutline => " No statement matches that.",
            Self::EditorBuffers => " No editor buffer matches that.",
            Self::SetSessionIsolation | Self::BeginWithIsolation => {
                " No isolation level matches that."
            }
        }
    }

    /// A rule worth stating whenever this palette is open.
    ///
    /// The history's is here rather than in a message after each statement: this
    /// is where someone goes looking for one that is not there.
    #[must_use]
    pub const fn standing_note(self) -> Option<&'static str> {
        match self {
            Self::Commands => {
                Some("Ready actions are listed; unavailable chords explain their prerequisite.")
            }
            Self::GoTo => None,
            Self::History => Some(" Statements that mention a credential are never recorded."),
            // The limit is stated where the answer is read. A dependency list
            // people trust has to say what it cannot see.
            Self::Dependencies => Some(
                " Views and foreign keys only. What a function body reads is not recorded by PostgreSQL.",
            ),
            Self::SavedQueries
            | Self::ConfirmSavedReplacement
            | Self::PreparePsql
            | Self::RemovePsql => None,
            Self::RemoveSavedQueries => Some("Review the file before moving it."),
            Self::ConfirmSavedRemoval => Some("Moves to a .removed sibling."),
            Self::ResultControls => Some(
                "These controls only change the current retained result view. They never rerun SQL.",
            ),
            Self::ResultColumns => {
                Some("Enter toggles one source column. At least one column must remain shown.")
            }
            Self::ResultColumnJump => Some(
                "Jumps to any source column in the current result without rerunning SQL. Hidden columns are shown automatically.",
            ),
            Self::Connections => Some(
                "Profiles show safe hints only; passwords and provider tokens are never stored here. Choose the default row to use ordinary resolution.",
            ),
            Self::ExportFormats => Some(
                "This writes retained rows only. Choose a shape before naming the destination; the file extension does not choose for you.",
            ),
            Self::StatementOutline => Some(
                "Advisory keyword impact only. Selecting a statement moves the caret without running or editing SQL.",
            ),
            Self::EditorBuffers => {
                Some("Switches between open SQL tabs without losing unsaved edits or running SQL.")
            }
            Self::SetSessionIsolation => Some(
                "Runs SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL without editing the draft or history.",
            ),
            Self::BeginWithIsolation => {
                Some("Runs BEGIN ISOLATION LEVEL immediately without editing the draft or history.")
            }
        }
    }

    /// Whether the picker uses saved-query metadata and previews.
    #[must_use]
    pub const fn lists_saved_queries(self) -> bool {
        matches!(self, Self::SavedQueries | Self::RemoveSavedQueries)
    }

    pub(crate) const fn is_saved_file_review(self) -> bool {
        matches!(
            self,
            Self::ConfirmSavedRemoval | Self::ConfirmSavedReplacement
        )
    }

    pub(crate) const fn has_search_field(self) -> bool {
        !matches!(self, Self::RemovePsql | Self::ConfirmSavedReplacement)
    }

    pub(crate) const fn requires_match_to_accept(self) -> bool {
        matches!(self, Self::PreparePsql)
            || self.is_saved_file_review()
            || self.lists_saved_queries()
    }
}

impl Palette {
    /// Opens a palette over a set of entries.
    #[must_use]
    pub fn new(entries: Vec<PaletteEntry>) -> Self {
        Self {
            query: String::new(),
            entries,
            selected: 0,
            pointer_window_start: None,
            review_scroll: 0,
            loading: false,
            purpose: Purpose::GoTo,
            context_note: None,
            psql_scratch_target: None,
            saved_queries: Vec::new(),
            history_entries: Vec::new(),
            outline_previews: Vec::new(),
        }
    }

    /// Opens the general command palette with context and prerequisite guidance.
    #[must_use]
    pub fn over_commands(entries: Vec<PaletteEntry>, context_note: impl Into<String>) -> Self {
        Self {
            purpose: Purpose::Commands,
            context_note: Some(context_note.into()),
            ..Self::new(entries)
        }
    }

    /// Opens a palette over past statements.
    #[must_use]
    pub fn over_history(entries: Vec<PaletteEntry>) -> Self {
        Self {
            purpose: Purpose::History,
            ..Self::new(entries)
        }
    }

    /// Opens an offline statement outline over extracted [`StatementOutline`](crate::query::outline::StatementOutline) items.
    #[must_use]
    pub fn from_statement_outline(
        outline: &crate::query::outline::StatementOutline,
        selected: Option<usize>,
    ) -> Self {
        let mut entries = Vec::with_capacity(outline.items.len());
        let mut outline_previews = Vec::with_capacity(outline.items.len());

        for item in &outline.items {
            let line_span = if item.start_line == item.end_line {
                format!("L{}", item.start_line)
            } else {
                format!("L{}-{}", item.start_line, item.end_line)
            };
            let impact_badge = match item.impact {
                crate::query::classify::Impact::Read => "READ",
                crate::query::classify::Impact::EndsSession => "ENDS SESSION",
                crate::query::classify::Impact::Write => "WRITE",
                crate::query::classify::Impact::Structural => "DDL",
                crate::query::classify::Impact::Destructive => "DESTRUCTIVE",
            };
            let (label, detail) = if let Some(name) = &item.name {
                (
                    format!("{}. {name}", item.index),
                    format!("{line_span}  {impact_badge}  {}", item.summary),
                )
            } else {
                (
                    format!("{}. {}", item.index, item.summary),
                    format!("{line_span}  {impact_badge}"),
                )
            };

            let mut preview = Vec::with_capacity(item.preview_lines.len() + 5);
            if let Some(name) = &item.name {
                preview.push(format!("Name: {}", sanitize_for_display(name)));
            }
            preview.push(format!("Statement: #{} ({line_span})", item.index));
            preview.push(format!("Impact: {} (advisory)", item.impact.label()));
            preview.push(format!("Bytes: {}..{}", item.start_offset, item.end_offset));
            preview.push("SQL:".to_owned());
            for line in &item.preview_lines {
                preview.push(format!("  {line}"));
            }

            outline_previews.push(preview);
            entries.push(PaletteEntry {
                label,
                detail,
                group: "Outline",
                command: PaletteCommand::JumpToOffset(item.start_offset),
            });
        }

        let count = entries.len();
        let context_note = if outline.truncated {
            format!(
                "Showing first {count} of {} statements. Jumps move the caret without editing SQL.",
                outline.total_statements
            )
        } else {
            format!(
                "{count} statement{} in active buffer. Jumps move the caret without editing SQL.",
                if count == 1 { "" } else { "s" }
            )
        };
        let initial_selected = selected.unwrap_or(0).min(count.saturating_sub(1));

        Self {
            purpose: Purpose::StatementOutline,
            selected: initial_selected,
            context_note: Some(context_note),
            outline_previews,
            ..Self::new(entries)
        }
    }

    /// Opens a History palette backed by full sanitized [`Entry`](crate::history::Entry)
    /// metadata, enabling `@db:` / `@env:` / `@status:` filters and SQL previewing.
    #[must_use]
    pub fn from_history_entries(history: &[crate::history::Entry]) -> Self {
        let mut safe_history = Vec::with_capacity(history.len());
        let mut entries = Vec::with_capacity(history.len());
        for entry in history {
            if crate::history::mentions_a_credential(&entry.sql) {
                continue;
            }
            let safe = crate::history::Entry {
                at: entry.at.clone(),
                target: crate::diagnostics::redact_text(&entry.target),
                database: entry.database.clone(),
                environment: entry.environment.clone(),
                sql: crate::diagnostics::redact_text(&entry.sql),
                outcome: entry.outcome,
                elapsed_ms: entry.elapsed_ms,
            };
            entries.push(PaletteEntry {
                label: safe.one_line(),
                detail: format!(
                    "{}  {}  {}",
                    safe.when(),
                    safe.database,
                    safe.outcome.label()
                ),
                group: "History",
                command: PaletteCommand::Insert(safe.sql.clone()),
            });
            safe_history.push(safe);
        }
        Self {
            purpose: Purpose::History,
            history_entries: safe_history,
            ..Self::new(entries)
        }
    }

    /// Opens a palette over an object's dependencies.
    #[must_use]
    pub fn over_dependencies(entries: Vec<PaletteEntry>) -> Self {
        Self {
            purpose: Purpose::Dependencies,
            ..Self::new(entries)
        }
    }

    /// Opens a palette over the saved queries.
    #[must_use]
    pub fn over_saved_queries(entries: Vec<PaletteEntry>) -> Self {
        Self {
            purpose: Purpose::SavedQueries,
            ..Self::new(entries)
        }
    }

    /// Opens a palette over rich [`SavedQuery`](crate::queries::SavedQuery) metadata,
    /// enabling collection/`#tag`/description search and multi-line SQL previews.
    #[must_use]
    pub fn from_saved_queries(queries: &[crate::queries::SavedQuery]) -> Self {
        Self::saved_query_picker(queries, Purpose::SavedQueries)
    }

    /// Previews the same saved files before reviewing which one to move.
    #[must_use]
    pub fn removable_saved_queries(queries: &[crate::queries::SavedQuery]) -> Self {
        Self::saved_query_picker(queries, Purpose::RemoveSavedQueries)
    }

    fn saved_query_picker(queries: &[crate::queries::SavedQuery], purpose: Purpose) -> Self {
        let entries = queries
            .iter()
            .map(|query| {
                let tag_part = query
                    .tags
                    .iter()
                    .map(|tag| format!("#{tag}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                let text_part = query
                    .description
                    .as_deref()
                    .filter(|desc| !desc.trim().is_empty())
                    .unwrap_or(&query.summary);
                let detail = match (tag_part.is_empty(), text_part.is_empty()) {
                    (true, _) => text_part.to_owned(),
                    (false, true) => tag_part,
                    (false, false) => format!("{tag_part} - {text_part}"),
                };
                PaletteEntry {
                    label: query.name.clone(),
                    detail,
                    group: "Saved",
                    command: if purpose == Purpose::RemoveSavedQueries {
                        PaletteCommand::ReviewSavedRemoval {
                            name: query.name.clone(),
                            path: query.path.clone(),
                            version: query.version,
                        }
                    } else {
                        PaletteCommand::Open(query.name.clone())
                    },
                }
            })
            .collect();
        Self {
            purpose,
            saved_queries: queries.to_vec(),
            ..Self::new(entries)
        }
    }

    pub(crate) fn listed_saved_query(&self, name: &str) -> Option<&crate::queries::SavedQuery> {
        self.saved_queries.iter().find(|query| query.name == name)
    }

    /// Opens the view-only result-grid controls.
    #[must_use]
    pub fn over_result_controls(entries: Vec<PaletteEntry>) -> Self {
        Self {
            purpose: Purpose::ResultControls,
            ..Self::new(entries)
        }
    }

    /// Opens the searchable source-column chooser.
    #[must_use]
    pub fn over_result_columns(entries: Vec<PaletteEntry>) -> Self {
        Self {
            purpose: Purpose::ResultColumns,
            ..Self::new(entries)
        }
    }

    /// Opens the searchable editor buffer tab switcher.
    #[must_use]
    pub fn over_editor_buffers(entries: Vec<PaletteEntry>, selected: usize) -> Self {
        let initial = selected.min(entries.len().saturating_sub(1));
        Self {
            purpose: Purpose::EditorBuffers,
            selected: initial,
            ..Self::new(entries)
        }
    }

    /// Opens the searchable result-column jump picker.
    #[must_use]
    pub fn over_result_column_jump(
        entries: Vec<PaletteEntry>,
        selected: usize,
        context_note: Option<String>,
    ) -> Self {
        let initial = selected.min(entries.len().saturating_sub(1));
        Self {
            purpose: Purpose::ResultColumnJump,
            selected: initial,
            context_note,
            ..Self::new(entries)
        }
    }

    /// Opens the searchable connection picker.
    #[must_use]
    pub fn over_connections(entries: Vec<PaletteEntry>) -> Self {
        Self {
            purpose: Purpose::Connections,
            context_note: Some(
                "Choose where to connect. Selection resolves the route only after Enter."
                    .to_owned(),
            ),
            ..Self::new(entries)
        }
    }

    /// Opens the searchable retained-row export-format picker.
    #[must_use]
    pub fn over_export_formats(
        entries: Vec<PaletteEntry>,
        context_note: impl Into<String>,
    ) -> Self {
        Self {
            purpose: Purpose::ExportFormats,
            context_note: Some(context_note.into()),
            ..Self::new(entries)
        }
    }

    /// Opens the session default transaction isolation picker.
    #[must_use]
    pub fn for_session_isolation(current: Option<crate::query::tx::IsolationLevel>) -> Self {
        let entries = crate::query::tx::IsolationLevel::ALL
            .into_iter()
            .map(|level| {
                let active = if current == Some(level) {
                    " [current default]"
                } else {
                    ""
                };
                PaletteEntry {
                    label: format!("{}{active}", level.label()),
                    detail: format!("{}  ({})", level.description(), level.sql_clause()),
                    group: "Session",
                    command: PaletteCommand::SetSessionIsolation(level),
                }
            })
            .collect();
        let selected = current
            .and_then(|level| {
                crate::query::tx::IsolationLevel::ALL
                    .iter()
                    .position(|candidate| *candidate == level)
            })
            .unwrap_or(0);
        let mut palette = Self {
            purpose: Purpose::SetSessionIsolation,
            ..Self::new(entries)
        };
        palette.selected = selected;
        palette
    }

    /// Opens the explicit `BEGIN ISOLATION LEVEL ...` picker.
    #[must_use]
    pub fn for_begin_with_isolation(
        default_level: Option<crate::query::tx::IsolationLevel>,
    ) -> Self {
        let entries = crate::query::tx::IsolationLevel::ALL
            .into_iter()
            .map(|level| {
                let default_suffix = if default_level == Some(level) {
                    " [session default]"
                } else {
                    ""
                };
                PaletteEntry {
                    label: format!("{}{default_suffix}", level.label()),
                    detail: format!(
                        "{}  (BEGIN ISOLATION LEVEL {})",
                        level.description(),
                        level.sql_clause()
                    ),
                    group: "Transaction",
                    command: PaletteCommand::BeginTransactionWithIsolation(level),
                }
            })
            .collect();
        let selected = default_level
            .and_then(|level| {
                crate::query::tx::IsolationLevel::ALL
                    .iter()
                    .position(|candidate| *candidate == level)
            })
            .unwrap_or(0);
        let mut palette = Self {
            purpose: Purpose::BeginWithIsolation,
            ..Self::new(entries)
        };
        palette.selected = selected;
        palette
    }

    /// Opens the dependency palette before the answer has arrived.
    #[must_use]
    pub fn awaiting_dependencies() -> Self {
        Self {
            loading: true,
            ..Self::over_dependencies(Vec::new())
        }
    }

    /// Entries matching the query, best first.
    ///
    /// With no query the original order is preserved, so an empty palette is a
    /// browsable list rather than an arbitrary one.
    #[must_use]
    pub fn matches(&self) -> Vec<&PaletteEntry> {
        self.matched_indices()
            .into_iter()
            .map(|idx| &self.entries[idx])
            .collect()
    }

    /// The footer needs only the first available saved-query match.
    pub(crate) fn has_saved_query_match(&self) -> bool {
        if self.query.trim().is_empty() {
            return !self.entries.is_empty();
        }
        self.scored_entries().next().is_some()
    }

    /// Returns the substring used for match highlighting in the palette list.
    ///
    /// For History palettes backed by rich metadata, strips inline `@db:`,
    /// `@env:`, and `@status:` filter tokens so only free text highlights SQL.
    #[must_use]
    pub fn highlight_query(&self) -> String {
        if self.purpose == Purpose::History
            && !self.history_entries.is_empty()
            && self.history_entries.len() == self.entries.len()
        {
            return self
                .query
                .split_whitespace()
                .filter(|token| {
                    !(token.starts_with("@db:")
                        || token.starts_with("@env:")
                        || token.starts_with("@status:"))
                })
                .collect::<Vec<_>>()
                .join(" ");
        }
        self.query.clone()
    }

    fn matched_indices(&self) -> Vec<usize> {
        if self.query.trim().is_empty() {
            return (0..self.entries.len()).collect();
        }
        if self.purpose == Purpose::History
            && !self.history_entries.is_empty()
            && self.history_entries.len() == self.entries.len()
        {
            return self.matched_history_indices();
        }
        let mut scored: Vec<_> = self.scored_entries().collect();
        // Sort by score, then by original position, so results never reshuffle
        // between identical queries.
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        scored.into_iter().map(|(_, idx)| idx).collect()
    }

    fn scored_entries(&self) -> impl Iterator<Item = (i32, usize)> + '_ {
        let use_saved_metadata = self.purpose.lists_saved_queries()
            && !self.saved_queries.is_empty()
            && self.saved_queries.len() == self.entries.len();
        let prepare_search =
            (self.purpose == Purpose::PreparePsql).then(|| PrepareSearch::new(&self.query));
        self.entries
            .iter()
            .enumerate()
            .filter_map(move |(index, entry)| {
                let score = if use_saved_metadata {
                    score_saved_query_entry(&self.query, entry, &self.saved_queries[index])
                } else if let Some(search) = &prepare_search {
                    search.score(entry, self.psql_scratch_target)
                } else {
                    entry.search_score(&self.query, self.purpose)
                };
                score.map(|score| (score, index))
            })
    }

    fn matched_history_indices(&self) -> Vec<usize> {
        let mut db_filter: Option<&str> = None;
        let mut env_filter: Option<&str> = None;
        let mut status_filter: Option<&str> = None;
        let mut free_terms: Vec<&str> = Vec::new();

        for token in self.query.split_whitespace() {
            if let Some(rest) = token.strip_prefix("@db:") {
                if !rest.is_empty() {
                    db_filter = Some(rest);
                }
            } else if let Some(rest) = token.strip_prefix("@env:") {
                if !rest.is_empty() {
                    env_filter = Some(rest);
                }
            } else if let Some(rest) = token.strip_prefix("@status:") {
                if !rest.is_empty() {
                    status_filter = Some(rest);
                }
            } else {
                free_terms.push(token);
            }
        }

        let needle = free_terms.join(" ");
        let mut scored: Vec<(i32, usize)> = self
            .history_entries
            .iter()
            .enumerate()
            .filter_map(|(index, hist)| {
                if let Some(db) = db_filter
                    && !hist.database.eq_ignore_ascii_case(db)
                {
                    return None;
                }
                if let Some(env) = env_filter
                    && !hist.environment.eq_ignore_ascii_case(env)
                {
                    return None;
                }
                if let Some(status) = status_filter {
                    let matched_status = crate::history::Outcome::parse(status).map_or_else(
                        |_| hist.outcome.label().eq_ignore_ascii_case(status),
                        |parsed| hist.outcome == parsed,
                    );
                    if !matched_status {
                        return None;
                    }
                }
                if needle.is_empty() {
                    return Some((0, index));
                }
                let entry = &self.entries[index];
                let score = fuzzy_score(&needle, &entry.label)
                    .or_else(|| fuzzy_score(&needle, &hist.sql).map(|s| s - 15))
                    .or_else(|| fuzzy_score(&needle, &hist.database).map(|s| s - 30))
                    .or_else(|| fuzzy_score(&needle, &hist.target).map(|s| s - 40))?;
                Some((score, index))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        scored.into_iter().map(|(_, idx)| idx).collect()
    }

    /// An empty filter uses the visible index directly. Only rank matches when
    /// the filter could select an unavailable command.
    pub(crate) fn selected_command_is_unavailable(&self) -> bool {
        let unavailable = |entry: &PaletteEntry| entry.command.unavailable_reason().is_some();
        if self.query.trim().is_empty() {
            return self
                .entries
                .get(self.selected.min(self.entries.len().saturating_sub(1)))
                .is_some_and(unavailable);
        }
        if !self.entries.iter().any(|entry| {
            unavailable(entry) && entry.search_score(&self.query, self.purpose).is_some()
        }) {
            return false;
        }
        let matches = self.matched_indices();
        matches
            .get(self.selected.min(matches.len().saturating_sub(1)))
            .is_some_and(|&index| unavailable(&self.entries[index]))
    }

    /// The entry that would be chosen right now.
    #[must_use]
    pub fn selected_entry(&self) -> Option<PaletteEntry> {
        let indices = self.matched_indices();
        let orig_idx = indices
            .get(self.selected.min(indices.len().saturating_sub(1)))
            .copied()?;
        self.entries.get(orig_idx).cloned()
    }

    /// The exact directive and destination for a prepare entry.
    pub(crate) fn psql_prepare_summary(&self, entry: &PaletteEntry) -> Option<String> {
        let PaletteCommand::EditPsql { edit, .. } = &entry.command else {
            return None;
        };
        let literal = edit.prepared_literal()?;
        if matches!(edit, PsqlEdit::AppendWatch(_)) {
            return Some(format!("Append {literal} to current tab"));
        }
        Some(match self.psql_scratch_target? {
            PsqlScratchTarget::AtLimit => format!("Close a tab to stage {literal}"),
            target => format!("{}: {literal}", target.tab_label()),
        })
    }

    pub(crate) fn prepare_arguments_available(&self, model: &Model, entry: &PaletteEntry) -> bool {
        self.purpose == Purpose::PreparePsql
            && self.psql_edit_check(model, entry) == Some(Ok(()))
            && matches!(&entry.command, PaletteCommand::EditPsql { edit, .. }
                if edit.prepared_argument().is_some())
    }

    pub(crate) fn psql_edit_check(
        &self,
        model: &Model,
        entry: &PaletteEntry,
    ) -> Option<Result<(), PsqlEditBlock>> {
        let PaletteCommand::EditPsql { source, edit } = &entry.command else {
            return None;
        };
        Some(edit.check(model, *source, self.psql_scratch_target))
    }

    /// Distinguishes an empty library from a search with no matches.
    #[must_use]
    pub fn empty_message(&self) -> &'static str {
        if self.purpose.lists_saved_queries() && !self.entries.is_empty() {
            " No saved query matches that. "
        } else {
            self.purpose.empty_message()
        }
    }

    /// Types a character.
    pub fn push(&mut self, ch: char) {
        self.query.push(ch);
        self.selected = 0;
        self.reset_window();
    }

    /// Deletes the last character.
    pub fn backspace(&mut self) {
        self.query.pop();
        self.selected = 0;
        self.reset_window();
    }

    pub(crate) fn window_start(&self, visible: usize) -> usize {
        let follow_selection = self.selected.saturating_sub(visible.saturating_sub(1));
        self.pointer_window_start
            .unwrap_or(follow_selection)
            .clamp(follow_selection, self.selected)
    }

    pub(crate) fn preserve_window(&mut self, visible: usize) {
        self.pointer_window_start = Some(self.window_start(visible));
    }

    pub(crate) fn reset_window(&mut self) {
        self.pointer_window_start = None;
    }

    pub(crate) fn only_keeps_saved_query(&self) -> bool {
        self.purpose == Purpose::ConfirmSavedRemoval
            && matches!(
                self.entries.as_slice(),
                [PaletteEntry {
                    command: PaletteCommand::KeepSavedQuery,
                    ..
                }]
            )
    }

    /// Moves the selection, clamped to the matches.
    pub fn move_selection(&mut self, delta: isize) {
        let count = self.matches().len();
        if count == 0 {
            self.selected = 0;
            return;
        }
        let current = isize::try_from(self.selected).unwrap_or(0);
        let next = (current + delta).clamp(0, isize::try_from(count - 1).unwrap_or(0));
        self.selected = usize::try_from(next).unwrap_or(0);
    }

    /// Whether this palette's purpose and entries support a right-hand preview pane.
    #[must_use]
    pub fn supports_preview(&self) -> bool {
        match self.purpose {
            Purpose::SavedQueries
            | Purpose::RemoveSavedQueries
            | Purpose::ConfirmSavedReplacement
            | Purpose::PreparePsql
            | Purpose::Connections
            | Purpose::Dependencies => true,
            Purpose::ConfirmSavedRemoval => !self.only_keeps_saved_query(),
            Purpose::History => !self.history_entries.is_empty(),
            Purpose::StatementOutline => !self.outline_previews.is_empty(),
            Purpose::GoTo => self
                .entries
                .iter()
                .any(|entry| !matches!(entry.command, PaletteCommand::Run(_))),
            Purpose::Commands => self
                .matches()
                .iter()
                .any(|entry| entry.theme_choice().is_some()),
            _ => false,
        }
    }

    /// Derives safe multi-line preview text for the selected entry, or a fallback
    /// message when matches are empty.
    #[must_use]
    pub fn selected_preview(&self) -> Option<Vec<String>> {
        if !self.supports_preview() {
            return None;
        }
        let indices = self.matched_indices();
        if indices.is_empty() {
            return Some(vec!["No matching entry selected.".to_owned()]);
        }
        let orig_idx = indices[self.selected.min(indices.len() - 1)];
        if self.purpose == Purpose::History
            && let Some(hist) = self.history_entries.get(orig_idx)
        {
            return Some(history_entry_preview_lines(hist));
        }
        if self.purpose == Purpose::StatementOutline
            && let Some(preview) = self.outline_previews.get(orig_idx)
        {
            return Some(preview.clone());
        }
        let entry = self.entries.get(orig_idx)?;
        if self.purpose.lists_saved_queries()
            && let Some(saved) = self.listed_saved_query(&entry.label)
        {
            return Some(saved_query_preview_lines(saved));
        }
        Some(entry.preview_lines(self.purpose))
    }
}

fn score_saved_query_entry(
    needle: &str,
    entry: &PaletteEntry,
    saved: &crate::queries::SavedQuery,
) -> Option<i32> {
    let trimmed = needle.trim();
    fuzzy_score(trimmed, &entry.label)
        .or_else(|| {
            saved
                .collection
                .as_deref()
                .and_then(|col| fuzzy_score(trimmed, col))
                .map(|score| score - 10)
        })
        .or_else(|| {
            saved
                .tags
                .iter()
                .filter_map(|tag| {
                    let hash_tag = format!("#{tag}");
                    fuzzy_score(trimmed, &hash_tag).max(fuzzy_score(trimmed, tag))
                })
                .max()
                .map(|score| score - 15)
        })
        .or_else(|| {
            saved
                .description
                .as_deref()
                .and_then(|desc| fuzzy_score(trimmed, desc))
                .map(|score| score - 25)
        })
        .or_else(|| fuzzy_score(trimmed, &entry.detail).map(|score| score - 40))
        .or_else(|| fuzzy_score(trimmed, &saved.preview).map(|score| score - 60))
}

fn saved_query_preview_lines(query: &crate::queries::SavedQuery) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(format!(
        "Query: {}",
        sanitize_for_display(&crate::diagnostics::redact_text(&query.name))
    ));
    let origin = query.collection.as_deref().map_or_else(
        || "Saved".to_owned(),
        |col| {
            format!(
                "Saved / {}",
                sanitize_for_display(&crate::diagnostics::redact_text(col))
            )
        },
    );
    lines.push(format!("Origin: {origin}"));
    if !query.tags.is_empty() {
        let formatted_tags = query
            .tags
            .iter()
            .map(|tag| format!("#{tag}"))
            .collect::<Vec<_>>()
            .join(" ");
        lines.push(format!("Tags: {}", sanitize_for_display(&formatted_tags)));
    }
    if let Some(description) = query
        .description
        .as_deref()
        .filter(|d| !d.trim().is_empty())
    {
        lines.push(format!(
            "Description: {}",
            sanitize_for_display(description)
        ));
    }
    let sql_source = if query.preview.is_empty() {
        query.summary.as_str()
    } else {
        query.preview.as_str()
    };
    if !sql_source.is_empty() {
        if sql_source.contains('\n') {
            lines.push("SQL:".to_owned());
            for line in sql_source.lines() {
                lines.push(format!("  {}", sanitize_for_display(line)));
            }
        } else {
            lines.push(format!("SQL: {}", sanitize_for_display(sql_source)));
        }
    }
    lines
}

fn history_entry_preview_lines(entry: &crate::history::Entry) -> Vec<String> {
    const MAX_PREVIEW_SQL_LINES: usize = 24;
    let mut lines = Vec::new();
    lines.push(format!("When: {}", sanitize_for_display(&entry.when())));
    let redacted_target = crate::diagnostics::redact_text(&entry.target);
    lines.push(format!(
        "Target: {}",
        sanitize_for_display(&redacted_target)
    ));
    if !entry.database.is_empty() {
        lines.push(format!(
            "Database: {}",
            sanitize_for_display(&entry.database)
        ));
    }
    if !entry.environment.is_empty() {
        lines.push(format!(
            "Environment: {}",
            sanitize_for_display(&entry.environment)
        ));
    }
    lines.push(format!(
        "Status: {} ({} ms)",
        entry.outcome.label(),
        entry.elapsed_ms
    ));
    let redacted_sql = crate::diagnostics::redact_text(&entry.sql);
    if !redacted_sql.trim().is_empty() {
        lines.push("SQL:".to_owned());
        let all_lines: Vec<&str> = redacted_sql.lines().collect();
        for line in all_lines.iter().take(MAX_PREVIEW_SQL_LINES) {
            lines.push(format!("  {}", sanitize_for_display(line)));
        }
        if all_lines.len() > MAX_PREVIEW_SQL_LINES {
            let omitted = all_lines.len() - MAX_PREVIEW_SQL_LINES;
            lines.push(format!("  ... ({omitted} more line(s))"));
        }
    }
    lines
}

/// Whether the main palette should offer Prepare and carry the query into it.
pub(crate) fn is_prepare_intent(query: &str) -> bool {
    let query = query.trim();
    // Command vocabulary is ASCII and no command description is this long.
    if query.len() > 128 || !query.is_ascii() {
        return false;
    }
    let query = normalize_psql_query(query);
    if query.is_empty() {
        return false;
    }
    let terms = psql_intent_terms(&query);
    known_psql_spelling(&query, query.starts_with('\\'))
        || COMMAND_TEMPLATES.iter().any(|template| {
            psql_phrase_matches(&terms, template.description)
                || template
                    .search_aliases
                    .iter()
                    .any(|alias| psql_phrase_matches(&terms, alias))
        })
}

fn normalize_psql_query(query: &str) -> String {
    query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn command_spellings(
    literal: &'static str,
    aliases: &'static [&'static str],
) -> impl Iterator<Item = &'static str> {
    std::iter::once(literal)
        .chain(
            aliases
                .iter()
                .copied()
                .filter(|alias| alias.starts_with('\\')),
        )
        .map(|literal| literal.trim_start_matches('\\'))
}

fn known_psql_spelling(query: &str, allow_prefix: bool) -> bool {
    let query = query.strip_prefix('\\').unwrap_or(query);
    COMMAND_TEMPLATES.iter().any(|template| {
        command_spellings(template.literal, template.search_aliases)
            .any(|spelling| spelling == query || (allow_prefix && spelling.starts_with(query)))
    })
}

fn psql_intent_terms(query: &str) -> Option<std::str::SplitWhitespace<'_>> {
    let terms = query.split_whitespace();
    // Nearby words supply intent. A single vocabulary word or a scattered
    // fuzzy subsequence would make Prepare appear in unrelated main searches.
    (terms.clone().count() >= 2
        && terms
            .clone()
            .all(|term| term.bytes().all(|b| b.is_ascii_alphanumeric())))
    .then_some(terms)
}

fn psql_phrase_matches(terms: &Option<std::str::SplitWhitespace<'_>>, phrase: &str) -> bool {
    let Some(terms) = terms else {
        return false;
    };
    if phrase.starts_with('\\') {
        return false;
    }
    let phrase = phrase.to_ascii_lowercase();
    let mut words = phrase
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty());
    while let Some(first) = words.next() {
        let mut candidate = std::iter::once(first).chain(words.clone());
        if terms
            .clone()
            .all(|term| candidate.next().is_some_and(|word| word.starts_with(term)))
        {
            return true;
        }
    }
    false
}

struct PrepareSearch {
    query: String,
    qualifier: Option<&'static str>,
    command_spelling: bool,
}

impl PrepareSearch {
    fn new(query: &str) -> Self {
        let query = normalize_psql_query(query);
        let qualifier = ["current scratch tab", "new scratch tab", "current tab"]
            .into_iter()
            .find(|prefix| {
                query
                    .strip_prefix(*prefix)
                    .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with(' '))
            });
        let query = qualifier.map_or(query.as_str(), |prefix| query[prefix.len()..].trim_start());
        Self {
            command_spelling: known_psql_spelling(query, query.starts_with('\\')),
            query: query.to_owned(),
            qualifier,
        }
    }

    fn score(&self, entry: &PaletteEntry, target: Option<PsqlScratchTarget>) -> Option<i32> {
        let PaletteCommand::EditPsql { edit, .. } = &entry.command else {
            return None;
        };
        let literal = edit.prepared_literal()?;
        let append = matches!(edit, PsqlEdit::AppendWatch(_));
        let current_scratch = !append && target == Some(PsqlScratchTarget::Current);
        let destination_matches = match self.qualifier {
            Some("current tab") => append || current_scratch,
            Some("current scratch tab") => current_scratch,
            Some("new scratch tab") => !append && !current_scratch,
            _ => true,
        };
        if !destination_matches {
            return None;
        }
        if self.query.is_empty() {
            return Some(0);
        }
        let template = COMMAND_TEMPLATES
            .iter()
            .find(|template| !append && template.literal == literal);
        let aliases = template.map_or(&[][..], |template| template.search_aliases);
        if self.command_spelling {
            let query = self.query.strip_prefix('\\').unwrap_or(&self.query);
            // The two exact watch destinations tie so Append stays first.
            return command_spellings(literal, aliases)
                .filter_map(|spelling| {
                    if spelling == query {
                        Some(i32::MAX)
                    } else {
                        spelling.starts_with(query).then_some(i32::MAX - 1)
                    }
                })
                .max();
        }

        let terms = psql_intent_terms(&self.query);
        if aliases
            .iter()
            .any(|alias| psql_phrase_matches(&terms, alias))
        {
            return Some(i32::MAX - 2);
        }
        if template.is_some_and(|template| psql_phrase_matches(&terms, template.description)) {
            return Some(i32::MAX - 3);
        }
        // The display destination is a qualifier, so it cannot accidentally
        // satisfy a subsequence such as "watch" in "New scratch tab".
        let syntax = template.map_or_else(
            || entry.visible_detail(Purpose::PreparePsql),
            |template| template.syntax,
        );
        fuzzy_score(&self.query, &entry.label)
            .or_else(|| fuzzy_score(&self.query, syntax).map(|score| score - 40))
            .or_else(|| {
                aliases
                    .iter()
                    .filter_map(|alias| fuzzy_score(&self.query, alias))
                    .max()
            })
    }
}

impl PaletteEntry {
    fn search_score(&self, query: &str, purpose: Purpose) -> Option<i32> {
        if purpose == Purpose::Commands && self.label.eq_ignore_ascii_case(query.trim()) {
            return Some(i32::MAX);
        }
        if purpose == Purpose::Commands
            && self.command == PaletteCommand::Run(Action::PreparePsqlCommand)
            && is_prepare_intent(query)
        {
            return Some(i32::MAX - 1);
        }
        fuzzy_score(query, &self.label)
            .or_else(|| fuzzy_score(query, &self.detail).map(|score| score - 40))
    }

    /// Returns the built-in theme targeted by this entry, if any.
    #[must_use]
    pub const fn theme_choice(&self) -> Option<ThemeChoice> {
        match self.command {
            PaletteCommand::SelectTheme(choice) => Some(choice),
            _ => None,
        }
    }

    /// Formats safe, multi-line preview text for this entry under the given palette purpose.
    #[must_use]
    pub fn preview_lines(&self, purpose: Purpose) -> Vec<String> {
        match purpose {
            Purpose::Commands => {
                if let Some(choice) = self.theme_choice() {
                    let mut lines = vec![
                        format!("Theme: {}", choice.label()),
                        format!("Family: {}", theme_family_label(choice)),
                    ];
                    if !self.detail.is_empty() {
                        lines.push(format!("Summary: {}", sanitize_for_display(&self.detail)));
                    }
                    lines
                } else {
                    let mut lines = vec![
                        format!("Command: {}", sanitize_for_display(&self.label)),
                        format!("Group: {}", sanitize_for_display(self.group)),
                    ];
                    if !self.detail.is_empty() {
                        lines.push(format!("Details: {}", sanitize_for_display(&self.detail)));
                    }
                    lines
                }
            }
            Purpose::GoTo => {
                let mut lines = Vec::new();
                lines.push(format!("Kind: {}", sanitize_for_display(self.group)));
                let identifier = match &self.command {
                    PaletteCommand::Insert(text) if !text.is_empty() => text.as_str(),
                    _ => self.label.as_str(),
                };
                lines.push(format!("Identifier: {}", sanitize_for_display(identifier)));
                if !self.label.is_empty() && self.label != identifier {
                    lines.push(format!("Name: {}", sanitize_for_display(&self.label)));
                }
                if !self.detail.is_empty() {
                    if self.detail.contains('\n') {
                        lines.push("Summary:".to_owned());
                        for line in self.detail.lines() {
                            lines.push(format!("  {}", sanitize_for_display(line)));
                        }
                    } else {
                        lines.push(format!("Summary: {}", sanitize_for_display(&self.detail)));
                    }
                }
                lines
            }
            Purpose::SavedQueries | Purpose::RemoveSavedQueries => {
                let mut lines = Vec::new();
                lines.push(format!(
                    "Query: {}",
                    sanitize_for_display(&crate::diagnostics::redact_text(&self.label))
                ));
                lines.push(format!("Origin: {}", sanitize_for_display(self.group)));
                if !self.detail.is_empty() {
                    if self.detail.contains('\n') {
                        lines.push("SQL:".to_owned());
                        for line in self.detail.lines() {
                            lines.push(format!("  {}", sanitize_for_display(line)));
                        }
                    } else {
                        lines.push(format!("SQL: {}", sanitize_for_display(&self.detail)));
                    }
                }
                lines
            }
            Purpose::Connections => {
                let mut lines = Vec::new();
                lines.push(format!("Profile: {}", sanitize_for_display(&self.label)));
                lines.push(format!("Posture: {}", sanitize_for_display(self.group)));
                if !self.detail.is_empty() {
                    lines.push(format!("Target: {}", sanitize_for_display(&self.detail)));
                }
                lines
            }
            Purpose::Dependencies => {
                let mut lines = Vec::new();
                lines.push(format!("Direction: {}", sanitize_for_display(self.group)));
                lines.push(format!("Object: {}", sanitize_for_display(&self.label)));
                if !self.detail.is_empty() {
                    lines.push(format!("Details: {}", sanitize_for_display(&self.detail)));
                }
                lines
            }
            Purpose::PreparePsql => vec![
                sanitize_for_display(self.visible_detail(purpose)),
                sanitize_for_display(&self.label),
            ],
            Purpose::ConfirmSavedRemoval | Purpose::ConfirmSavedReplacement => vec![
                sanitize_for_display(&self.label),
                sanitize_for_display(&self.detail),
            ],
            _ => Vec::new(),
        }
    }

    pub(crate) fn visible_detail(&self, purpose: Purpose) -> &str {
        // The prepare picker renders the destination in the full-width
        // selected preview instead of repeating it here.
        if purpose == Purpose::PreparePsql
            && let Some((_, detail)) = self.detail.split_once(" | ")
        {
            return detail;
        }
        &self.detail
    }
}

/// Human-readable luminance family label for a built-in theme.
#[must_use]
pub const fn theme_family_label(choice: ThemeChoice) -> &'static str {
    match choice {
        ThemeChoice::Light | ThemeChoice::Paper => "Light",
        ThemeChoice::HighContrast => "High contrast",
        ThemeChoice::Dark
        | ThemeChoice::FieldIndustrial
        | ThemeChoice::Material
        | ThemeChoice::Atelier => "Dark",
    }
}

/// Scores a subsequence match, or returns `None` when the needle does not fit.
///
/// Higher is better. The rules, in order of weight:
///
/// - every matched character scores
/// - consecutive matches score more, so a contiguous run beats a scattered one
/// - a match at a word boundary scores more, so initials find what you mean
/// - a shorter haystack breaks ties, so `orders` beats `orders_archive_2019`
///
/// The search considers every alignment rather than taking the first one that
/// fits. A greedy scan matches `cot` against the `o` in `customer` and never
/// discovers the far better `c`-`o`-`t` at the start of each word in
/// `customer_order_totals`, which is exactly the case a palette exists for.
#[must_use]
pub fn fuzzy_score(needle: &str, haystack: &str) -> Option<i32> {
    const MATCH: i32 = 10;
    // Consecutive outweighs a word boundary on purpose. Without that, a name
    // like `o_r_d_e_r` beats `orders` for the query `order`, because every one
    // of its characters follows a separator. Contiguity is the stronger signal
    // of intent, so it is scored that way.
    const CONSECUTIVE: i32 = 18;
    const BOUNDARY: i32 = 14;
    const UNMATCHED: i32 = i32::MIN / 4;

    if needle.is_empty() {
        return Some(0);
    }
    let needle: Vec<char> = needle.to_lowercase().chars().collect();
    let mut folded = Vec::with_capacity(haystack.len());
    let mut is_boundary = Vec::with_capacity(haystack.len());
    let mut prev_raw: Option<char> = None;
    for raw_ch in haystack.chars() {
        let word_boundary = prev_raw.is_none()
            || matches!(prev_raw, Some('_' | '.' | ' ' | '-' | '/'))
            || (raw_ch.is_uppercase() && prev_raw.is_some_and(|c| c.is_ascii_lowercase()));
        for (sub_idx, lower_ch) in raw_ch.to_lowercase().enumerate() {
            folded.push(lower_ch);
            is_boundary.push(word_boundary && sub_idx == 0);
        }
        prev_raw = Some(raw_ch);
    }
    if needle.len() > folded.len() {
        return None;
    }

    // The value of matching a needle character at this position, before any
    // bonus for following on from the previous match.
    let position_score = |index: usize| -> i32 {
        let boundary = is_boundary.get(index).copied().unwrap_or(false);
        MATCH + if boundary { BOUNDARY } else { 0 }
    };

    // best[j] is the best score for the needle prefix matched so far, ending
    // with a match at haystack position j. `reachable` is the running maximum
    // over every earlier ending position, which is what lets a later alignment
    // win without an inner loop.
    let mut best = vec![UNMATCHED; folded.len()];
    for (i, needle_char) in needle.iter().enumerate() {
        let previous = best.clone();
        let mut reachable = UNMATCHED;
        for j in 0..folded.len() {
            // Anything ending before j - 1 is a non-consecutive predecessor.
            if j >= 2 {
                reachable = reachable.max(previous[j - 2]);
            }
            best[j] = if folded[j] != *needle_char {
                UNMATCHED
            } else if i == 0 {
                position_score(j)
            } else {
                let consecutive = if j > 0 { previous[j - 1] } else { UNMATCHED };
                let from_consecutive = if consecutive > UNMATCHED {
                    consecutive + CONSECUTIVE
                } else {
                    UNMATCHED
                };
                let from_gap = reachable;
                let predecessor = from_consecutive.max(from_gap);
                if predecessor <= UNMATCHED {
                    UNMATCHED
                } else {
                    predecessor + position_score(j)
                }
            };
        }
    }

    let score = best.into_iter().max().unwrap_or(UNMATCHED);
    if score <= UNMATCHED {
        return None;
    }
    // Prefer the shorter of two otherwise equal matches.
    Some(score - i32::try_from(folded.len()).unwrap_or(0) / 4)
}

#[cfg(test)]
mod tests;
