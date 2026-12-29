//! The result model.
//!
//! Retained row counts are bounded: a [`ResultSet`] stops keeping rows once it
//! reaches its cap and records that it did. Individual values and driver frames
//! still allocate before row retention; this is not a process-memory ceiling. Truncation is therefore
//! a fact the interface can state, never a silent omission, and the client never
//! re-runs a query to page through it.
//!
//! Values arrive in PostgreSQL's text format, exactly as the server rendered
//! them. Numerics keep their precision, timestamps keep their offset, and types
//! this build has never heard of still display correctly.

use crate::query::value::Cell;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Fixed value-free explanation for an essential description not retained.
pub const RETAINED_DATA_UNAVAILABLE: &str =
    "Result data unavailable - retained-result limit reached";
/// Advice for a future deliberate execution, never an automatic replay.
pub const RETAINED_DATA_GUIDANCE: &str =
    "For a future complete streaming export, choose --output before execution.";

/// Largest notice message retained for display with an execution.
pub const MAX_NOTICE_MESSAGE_BYTES: usize = 64 * 1024;
const NOTICE_TRUNCATION_SUFFIX: &str = " ... [notice truncated]";

/// Maximum entries admitted in one notice observation window.
pub const MAX_NOTICE_COUNT: usize = 256;
/// Maximum retained UTF-8 severity, message and SQLSTATE in one observation window.
pub const MAX_NOTICE_TEXT_BYTES: usize = 1024 * 1024;
/// Maximum retained UTF-8 detail, hint and context in one observation window. It
/// is separate, so that none of them can push out a message.
pub const MAX_NOTICE_REMARK_BYTES: usize = 1024 * 1024;
/// Largest context retained with a notice. That of a recursive routine names
/// every call, innermost first.
pub const MAX_NOTICE_CONTEXT_BYTES: usize = 1024;

/// Precision of an observed client-side count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeCount {
    /// The exact observed count.
    Exact(u64),
    /// At least this many were observed; accounting saturated.
    AtLeast(u64),
    /// Accounting was unavailable.
    Unknown,
}

impl Default for NoticeCount {
    fn default() -> Self {
        Self::Exact(0)
    }
}

impl NoticeCount {
    /// Adds counts without wrapping or inventing precision.
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unknown, _) | (_, Self::Unknown) => Self::Unknown,
            (Self::Exact(a), Self::Exact(b)) => a
                .checked_add(b)
                .map_or(Self::AtLeast(u64::MAX), Self::Exact),
            (Self::Exact(a) | Self::AtLeast(a), Self::Exact(b) | Self::AtLeast(b)) => {
                Self::AtLeast(a.saturating_add(b))
            }
        }
    }
    /// Observations since an exact baseline; uncertain baselines cannot be subtracted.
    #[must_use]
    pub fn since(self, baseline: Self) -> Self {
        match (self, baseline) {
            (Self::Exact(a), Self::Exact(b)) if a >= b => Self::Exact(a - b),
            (Self::AtLeast(a), Self::Exact(b)) if a >= b => Self::AtLeast(a - b),
            _ => Self::Unknown,
        }
    }
    /// Whether the count is known to be zero.
    #[must_use]
    pub const fn is_zero(self) -> bool {
        matches!(self, Self::Exact(0))
    }
    /// Fixed, value-free wording with truthful precision.
    #[must_use]
    pub fn words(self) -> String {
        match self {
            Self::Exact(n) => n.to_string(),
            Self::AtLeast(n) => format!("at least {n}"),
            Self::Unknown => "an unknown number of".into(),
        }
    }
    /// Compact ASCII count, used only beside an explicit category label.
    #[must_use]
    pub fn compact(self) -> String {
        match self {
            Self::Exact(n) => n.to_string(),
            Self::AtLeast(n) => format!(">={n}"),
            Self::Unknown => "?".into(),
        }
    }
    /// The additive scripted status schema.
    #[must_use]
    pub fn to_json(self) -> serde_json::Value {
        match self {
            Self::Exact(n) => serde_json::json!({"count":n,"precision":"exact"}),
            Self::AtLeast(n) => serde_json::json!({"count":n,"precision":"at_least"}),
            Self::Unknown => serde_json::json!({"count":null,"precision":"unknown"}),
        }
    }
}

/// Client notice loss, independent of SQL outcome and result rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NoticeCounts {
    /// Notices rejected by admission.
    pub omitted: NoticeCount,
    /// Admitted messages shortened by the per-message rule.
    pub shortened: NoticeCount,
    /// Admitted prefix notices not returned when a future was abandoned.
    pub abandoned: NoticeCount,
}
impl NoticeCounts {
    /// Unavailable accounting, rather than a fabricated zero.
    pub const UNKNOWN: Self = Self {
        omitted: NoticeCount::Unknown,
        shortened: NoticeCount::Unknown,
        abandoned: NoticeCount::Unknown,
    };
    /// Adds fixed counters without retaining payload.
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        Self {
            omitted: self.omitted.plus(other.omitted),
            shortened: self.shortened.plus(other.shortened),
            abandoned: self.abandoned.plus(other.abandoned),
        }
    }
    /// Counts since a checkpoint with precision preserved.
    #[must_use]
    pub fn since(self, baseline: Self) -> Self {
        Self {
            omitted: self.omitted.since(baseline.omitted),
            shortened: self.shortened.since(baseline.shortened),
            abandoned: self.abandoned.since(baseline.abandoned),
        }
    }
    /// Whether any client loss or uncertain accounting needs disclosure.
    #[must_use]
    pub fn needs_report(self) -> bool {
        !self.omitted.is_zero() || !self.shortened.is_zero() || !self.abandoned.is_zero()
    }
    /// Exact fixed client wording, containing no server text.
    #[must_use]
    pub fn lines(self) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.omitted.is_zero() {
            lines.push(format!("Client omitted {} observed server notices after reaching the notice-retention limit.",self.omitted.words()));
        }
        if !self.shortened.is_zero() {
            lines.push(format!(
                "Client shortened {} retained server notice messages.",
                self.shortened.words()
            ));
        }
        if !self.abandoned.is_zero() {
            lines.push(format!("Client did not return {} retained server notices because an operation was abandoned.",self.abandoned.words()));
        }
        lines
    }
}

/// The observation window; it does not establish statement causation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoticeScope {
    /// Ordinary buffered execution.
    Query,
    /// Complete streaming export.
    Export,
    /// Structured plan request.
    Plan,
    /// Idle, metadata, startup or late messages on a connection.
    #[default]
    Connection,
}
impl NoticeScope {
    /// Stable machine-readable name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Query => "query",
            Self::Export => "export",
            Self::Plan => "plan",
            Self::Connection => "connection",
        }
    }
}

/// Fixed cumulative counters survive payload transfer and dropped outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NoticeCheckpoint {
    /// Monotonic until saturation; a saturated revision is not an unchanged proof.
    pub revision: u64,
    /// Committed counters for this physical connection.
    pub totals: NoticeCounts,
}
impl NoticeCheckpoint {
    /// A fail-closed snapshot when the accounting lock is unavailable.
    pub const UNKNOWN: Self = Self {
        revision: u64::MAX,
        totals: NoticeCounts::UNKNOWN,
    };
}

/// Bounded payload and client accounting for one observation window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeReport {
    /// Where messages were observed, without causal attribution.
    pub scope: NoticeScope,
    /// All admitted entries, including transferred statement notices; unavailable is None.
    pub retained: Option<u16>,
    /// Client accounting for this delivered report.
    pub counts: NoticeCounts,
    /// Entries not already owned by successful statement results.
    pub unattributed: Vec<Notice>,
    /// Cumulative committed counters, for duplicate-safe consumer transfer.
    pub checkpoint: NoticeCheckpoint,
    /// The client's own warning that the SQL left something on a server session
    /// that a proxy gives to other clients. It holds no value.
    pub left_behind: Option<String>,
}
impl Default for NoticeReport {
    fn default() -> Self {
        Self::empty(NoticeScope::Connection)
    }
}
impl NoticeReport {
    /// Empty known accounting, used for operations that did not establish an inbox.
    #[must_use]
    pub fn empty(scope: NoticeScope) -> Self {
        Self {
            scope,
            retained: Some(0),
            counts: NoticeCounts::default(),
            unattributed: Vec::new(),
            checkpoint: NoticeCheckpoint::default(),
            left_behind: None,
        }
    }
    /// No invented counts when accounting is unavailable.
    #[must_use]
    pub fn unavailable(scope: NoticeScope) -> Self {
        Self {
            scope,
            retained: None,
            counts: NoticeCounts::UNKNOWN,
            unattributed: Vec::new(),
            checkpoint: NoticeCheckpoint::UNKNOWN,
            left_behind: None,
        }
    }
    /// Additive value-free stderr representation.
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({"scope":self.scope.label(),"observed_only":true,"retained":self.retained,"omitted":self.counts.omitted.to_json(),"shortened":self.counts.shortened.to_json(),"abandoned":self.counts.abandoned.to_json(),"limits":{"count":MAX_NOTICE_COUNT,"text_bytes":MAX_NOTICE_TEXT_BYTES,"remark_bytes":MAX_NOTICE_REMARK_BYTES,"message_bytes":MAX_NOTICE_MESSAGE_BYTES}})
    }
}

/// An outcome whose notice report survives both success and error.
#[derive(Debug)]
pub struct Reported<T> {
    /// Original outcome; accounting never changes database facts.
    pub value: T,
    /// Bounded observed notices and client accounting.
    pub notice_report: NoticeReport,
}

/// A message the server sent alongside a result.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Notice {
    /// Server severity, for example `NOTICE` or `WARNING`.
    pub severity: String,
    /// The message text.
    pub message: String,
    /// SQLSTATE, when the server supplied one.
    pub code: Option<String>,
    /// More about it, such as `RAISE ... USING DETAIL` gives.
    pub detail: Option<String>,
    /// What to do about it, such as `RAISE ... USING HINT` gives.
    pub hint: Option<String>,
    /// Where it was raised, as the server's call stack.
    pub context: Option<String>,
}

impl Notice {
    /// The labelled parts that follow the message, in the order `psql` has
    /// them. The text is the server's own, so escape it before display.
    ///
    /// The context is left out, as `psql` leaves it out for all but errors.
    pub fn remarks(&self) -> impl Iterator<Item = (&'static str, &str)> {
        notice_remarks(self.detail.as_deref(), self.hint.as_deref())
    }

    /// Whether both say the same thing, wherever each was raised.
    #[must_use]
    pub fn says_the_same_as(&self, other: &Self) -> bool {
        self.severity == other.severity
            && self.message == other.message
            && self.code == other.code
            && self.detail == other.detail
            && self.hint == other.hint
    }

    /// The message with its [remarks](Self::remarks), each on a line of its own.
    #[must_use]
    pub fn into_text(self) -> String {
        let mut text = self.message.clone();
        for (label, remark) in self.remarks() {
            text.push_str(&format!("\n{label}: {remark}"));
        }
        text
    }
}

/// [`Notice::remarks`] for a message that is held in another type.
pub(crate) fn notice_remarks<'a>(
    detail: Option<&'a str>,
    hint: Option<&'a str>,
) -> impl Iterator<Item = (&'static str, &'a str)> {
    [("Detail", detail), ("Hint", hint)]
        .into_iter()
        .filter_map(|(label, text)| text.map(|text| (label, text)))
}

/// Retains a notice message without allowing one server message to dominate
/// the execution model. The suffix makes the loss visible.
#[must_use]
pub fn bounded_notice_message(message: &str) -> String {
    bounded_notice_text(message, MAX_NOTICE_MESSAGE_BYTES)
}

/// [`bounded_notice_message`] with a limit of the caller's.
pub(crate) fn bounded_notice_text(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }

    let end = notice_prefix_end(text, limit);
    let mut bounded = String::with_capacity(end + NOTICE_TRUNCATION_SUFFIX.len());
    bounded.push_str(&text[..end]);
    bounded.push_str(NOTICE_TRUNCATION_SUFFIX);
    bounded
}

/// Retained message byte length without allocating another application copy.
pub(crate) fn bounded_notice_text_len(text: &str, limit: usize) -> usize {
    if text.len() <= limit {
        return text.len();
    }
    notice_prefix_end(text, limit) + NOTICE_TRUNCATION_SUFFIX.len()
}

fn notice_prefix_end(message: &str, limit: usize) -> usize {
    let mut end = limit
        .saturating_sub(NOTICE_TRUNCATION_SUFFIX.len())
        .min(message.len());
    while end > 0 && !message.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// Buffered ingestion arithmetic; no transport or output ownership.
pub(crate) mod retention_budget;
/// Execution-wide logical occupied-result-data allowance in bytes.
pub use retention_budget::RETAINED_RESULT_DATA_BYTES as MAX_RETAINED_RESULT_DATA_BYTES;

/// Why the client did not retain all described result data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetentionReason {
    /// Existing configured per-result row cap.
    RowCap,
    /// Execution-wide occupied-data allowance.
    RetainedResultLimit,
    /// No essential description fit the allowance.
    DescriptionUnavailable,
}
impl RetentionReason {
    /// Fixed client wording, with no result text.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::RowCap => "row cap",
            Self::RetainedResultLimit => "retained-result limit",
            Self::DescriptionUnavailable => "unavailable description",
        }
    }
}

/// Typed availability, separate from a genuine empty result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResultRetention {
    /// All received rows were retained.
    #[default]
    Complete,
    /// A known description with a row-cap prefix.
    RowCap,
    /// A known description with an occupied-data prefix.
    DataLimit,
    /// Count-only control record; no name/type/value payload is retained.
    Unavailable { source_column_count: usize },
}

/// Fixed first affected result-set facts; ordinals exclude non-result statements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionLoss {
    /// One-based result-set ordinal.
    pub ordinal: usize,
    /// Client retention reason, independent of SQL outcome.
    pub reason: RetentionReason,
    /// Rows actually retained.
    pub retained: usize,
    /// Rows actually delivered by the server.
    pub received: u64,
    /// Known source column count, even when names were not retained.
    pub source_columns: usize,
}

/// Fixed scalar summary computed once when a retained Execution is replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RetentionLossSummary {
    /// Number of limited/unavailable result sets in the Execution.
    pub limited_sets: usize,
    /// First affected result's fixed facts; no ordinal list or result text.
    pub first: Option<RetentionLoss>,
}
impl RetentionLossSummary {
    /// Scans only at explicit accepted replacement, never at frame rendering.
    #[must_use]
    pub fn from_execution(execution: &Execution) -> Self {
        let mut summary = Self::default();
        for (index, set) in execution
            .statements
            .iter()
            .filter_map(|s| s.result_set.as_ref())
            .enumerate()
        {
            if let Some(reason) = set.retention_reason() {
                summary.limited_sets += 1;
                summary.first.get_or_insert(RetentionLoss {
                    ordinal: index + 1,
                    reason,
                    retained: set.retained(),
                    received: set.rows_seen,
                    source_columns: set.source_column_count(),
                });
            }
        }
        summary
    }
    /// Complete compact warning. Its allocation depends on fixed scalars only.
    #[must_use]
    pub fn warning(&self) -> Option<String> {
        (self.limited_sets > 0)
            .then(|| format!("Data limited in {} result set(s)", self.limited_sets))
    }
    /// Fixed first-result detail; never includes names, cells or source SQL.
    #[must_use]
    pub fn detail(&self) -> Option<String> {
        self.first.map(|first| {
            format!(
                "First: result set {}, {}; retained {} of {} received rows; {} source columns.",
                first.ordinal,
                first.reason.label(),
                first.retained,
                first.received,
                first.source_columns
            )
        })
    }
}

/// The column names that a result carries more than once, in result order.
///
/// PostgreSQL allows it, and a join on two `id` columns gives it. A JSON object
/// does not: writing both would keep only the last value.
#[must_use]
pub fn repeated_columns(columns: &[String]) -> Vec<&str> {
    let mut seen = std::collections::HashSet::with_capacity(columns.len());
    let mut repeated: Vec<&str> = Vec::new();
    for name in columns {
        if !seen.insert(name.as_str()) && !repeated.contains(&name.as_str()) {
            repeated.push(name);
        }
    }
    repeated
}

/// Retained rows, with a version that says whether they are still the same rows.
///
/// What is worked out from many rows can then be kept. Rows read and change like a
/// `Vec`. Every way to change them goes through `deref_mut`, which gives them a
/// version that no other rows in this process have, so equal versions mean equal rows.
#[derive(Clone, Default)]
pub struct Rows {
    cells: Vec<Vec<Cell>>,
    version: u64,
}

impl Rows {
    /// No rows. All empty rows share this version.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            cells: Vec::new(),
            version: 0,
        }
    }

    /// Differs from the version of any other rows.
    pub(crate) const fn version(&self) -> u64 {
        self.version
    }

    fn next_version() -> u64 {
        static LAST: AtomicU64 = AtomicU64::new(0);
        LAST.fetch_add(1, Ordering::Relaxed) + 1
    }
}

impl Deref for Rows {
    type Target = Vec<Vec<Cell>>;

    fn deref(&self) -> &Self::Target {
        &self.cells
    }
}

impl DerefMut for Rows {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.version = Self::next_version();
        &mut self.cells
    }
}

impl From<Vec<Vec<Cell>>> for Rows {
    fn from(cells: Vec<Vec<Cell>>) -> Self {
        Self {
            cells,
            version: Self::next_version(),
        }
    }
}

impl FromIterator<Vec<Cell>> for Rows {
    fn from_iter<I: IntoIterator<Item = Vec<Cell>>>(rows: I) -> Self {
        rows.into_iter().collect::<Vec<_>>().into()
    }
}

impl<'a> IntoIterator for &'a Rows {
    type Item = &'a Vec<Cell>;
    type IntoIter = std::slice::Iter<'a, Vec<Cell>>;

    fn into_iter(self) -> Self::IntoIter {
        self.cells.iter()
    }
}

impl IntoIterator for Rows {
    type Item = Vec<Cell>;
    type IntoIter = std::vec::IntoIter<Vec<Cell>>;

    fn into_iter(self) -> Self::IntoIter {
        self.cells.into_iter()
    }
}

impl PartialEq for Rows {
    fn eq(&self, other: &Self) -> bool {
        self.cells == other.cells
    }
}

impl Eq for Rows {}

impl PartialEq<Vec<Vec<Cell>>> for Rows {
    fn eq(&self, other: &Vec<Vec<Cell>>) -> bool {
        self.cells == *other
    }
}

impl std::fmt::Debug for Rows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cells.fmt(f)
    }
}

/// Rows returned by one statement, bounded by a cap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultSet {
    /// Column names in order.
    pub columns: Vec<String>,
    /// Optional server-described PostgreSQL type names in the same order.
    ///
    /// The simple query value path deliberately remains text-based so extension
    /// values keep their server rendering. A missing entry means the type could
    /// not be described, never that it was inferred from a cell.
    pub column_types: Vec<Option<String>>,
    /// Optional aligned structured-type metadata. Empty when no columns qualify.
    structured_columns: Vec<Option<crate::structured::Column>>,
    /// Retained rows. Never longer than the cap.
    pub rows: Rows,
    /// Total rows the server sent, including any beyond the cap.
    pub rows_seen: u64,
    /// The cap that was applied.
    pub cap: usize,
    /// Typed client retention state; does not change server success or affected rows.
    pub retention: ResultRetention,
}

impl ResultSet {
    /// Creates an empty set with a row cap.
    #[must_use]
    pub fn new(columns: Vec<String>, cap: usize) -> Self {
        Self {
            column_types: vec![None; columns.len()],
            structured_columns: Vec::new(),
            columns,
            rows: Rows::new(),
            rows_seen: 0,
            cap,
            retention: ResultRetention::Complete,
        }
    }

    /// Count-only result whose essential description was not admitted.
    /// This differs from a known description with zero returned rows.
    #[must_use]
    pub const fn unavailable(source_column_count: usize, cap: usize) -> Self {
        Self {
            columns: Vec::new(),
            column_types: Vec::new(),
            structured_columns: Vec::new(),
            rows: Rows::new(),
            rows_seen: 0,
            cap,
            retention: ResultRetention::Unavailable {
                source_column_count,
            },
        }
    }

    /// Whether retained names/rows may be used by data actions and encoders.
    #[must_use]
    pub const fn is_available(&self) -> bool {
        !matches!(self.retention, ResultRetention::Unavailable { .. })
    }

    /// Known source count without inventing retained column labels.
    #[must_use]
    pub fn source_column_count(&self) -> usize {
        match self.retention {
            ResultRetention::Unavailable {
                source_column_count,
            } => source_column_count,
            _ => self.columns.len(),
        }
    }

    /// Counts an unretained row without allocating/retaining a placeholder.
    pub(crate) fn discard_row(&mut self, reason: RetentionReason) {
        self.rows_seen += 1;
        if matches!(self.retention, ResultRetention::Complete) {
            self.retention = match reason {
                RetentionReason::RowCap => ResultRetention::RowCap,
                _ => ResultRetention::DataLimit,
            };
        }
    }

    /// The typed loss cause, including legacy synthetic count-only truncation.
    #[must_use]
    pub fn retention_reason(&self) -> Option<RetentionReason> {
        match self.retention {
            ResultRetention::Unavailable { .. } => Some(RetentionReason::DescriptionUnavailable),
            ResultRetention::DataLimit => Some(RetentionReason::RetainedResultLimit),
            ResultRetention::RowCap => Some(RetentionReason::RowCap),
            ResultRetention::Complete if self.rows_seen > self.rows.len() as u64 => {
                Some(RetentionReason::RowCap)
            }
            ResultRetention::Complete => None,
        }
    }

    /// Creates a result set with optional type labels from a server description.
    ///
    /// A vector with the wrong length is rejected as unavailable rather than
    /// being padded or truncated, because shifting a label onto another source
    /// column would be a more dangerous result than no label.
    #[must_use]
    pub fn with_column_types(
        columns: Vec<String>,
        column_types: Vec<Option<String>>,
        cap: usize,
    ) -> Self {
        let mut result = Self::new(columns, cap);
        result.set_column_types(column_types);
        result
    }

    /// Replaces type labels when their positions align exactly with the headers.
    /// Returns whether the metadata was accepted.
    pub fn set_column_types(&mut self, column_types: Vec<Option<String>>) -> bool {
        if !self.is_available() {
            return false;
        }
        self.structured_columns.clear();
        if column_types.len() != self.columns.len() {
            self.column_types = vec![None; self.columns.len()];
            return false;
        }
        self.column_types = column_types;
        true
    }

    /// The server-described type label for one source column, when available.
    #[must_use]
    pub fn column_type(&self, index: usize) -> Option<&str> {
        self.column_types.get(index).and_then(Option::as_deref)
    }

    pub(crate) fn set_structured_columns(
        &mut self,
        columns: Vec<Option<crate::structured::Column>>,
    ) {
        if self.is_available() && columns.len() == self.columns.len() {
            self.structured_columns = columns;
        }
    }

    pub(crate) fn structured_column(&self, index: usize) -> Option<crate::structured::Column> {
        self.structured_columns.get(index).copied().flatten()
    }

    /// Adds a row, keeping it only while the cap allows.
    ///
    /// Returns whether the row was retained, so a caller streaming to a file can
    /// tell the difference between "not kept" and "not received".
    pub fn push(&mut self, row: Vec<Cell>) -> bool {
        self.rows_seen += 1;
        if self.is_available()
            && !matches!(self.retention, ResultRetention::DataLimit)
            && self.rows.len() < self.cap
        {
            self.rows.push(row);
            true
        } else {
            if matches!(self.retention, ResultRetention::Complete) {
                self.retention = ResultRetention::RowCap;
            }
            false
        }
    }

    /// Whether the client could not retain the complete result.
    #[must_use]
    pub fn is_truncated(&self) -> bool {
        self.retention_reason().is_some()
    }

    /// Rows currently held in memory.
    #[must_use]
    pub fn retained(&self) -> usize {
        self.rows.len()
    }

    /// A short description of what is being shown, always stating truncation.
    #[must_use]
    pub fn window_label(&self) -> String {
        if !self.is_available() {
            return format!(
                "Result data unavailable - retained-result limit reached ({} source columns, {} received rows)",
                self.source_column_count(),
                self.rows_seen
            );
        }
        if self.retention_reason() == Some(RetentionReason::RetainedResultLimit) {
            return format!(
                "showing {} of {} rows (retained-result limit reached)",
                self.retained(),
                self.rows_seen
            );
        }
        if self.is_truncated() {
            format!(
                "showing {} of {} rows (limit {} reached)",
                self.rows.len(),
                self.rows_seen,
                self.cap
            )
        } else if self.rows_seen == 1 {
            "1 row".to_owned()
        } else {
            format!("{} rows", self.rows_seen)
        }
    }
}

/// What one statement produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementResult {
    /// Rows, when the statement returned any.
    pub result_set: Option<ResultSet>,
    /// Row count reported by the server on completion.
    ///
    /// PostgreSQL's simple query protocol reports a count. The full command tag
    /// is only used to notice a rollback, so the interface says "n rows" rather
    /// than inventing an "INSERT 0 n" string. See `docs/support/compatibility.md`.
    pub rows_affected: Option<u64>,
    /// How long the statement took, measured client-side.
    pub elapsed: Duration,
    /// Messages the server raised while running it.
    pub notices: Vec<Notice>,
}

/// A finished statement's elapsed time as the interface states it: whole
/// milliseconds with a spaced unit (`240 ms`). The Results summary and the
/// header both use this, so one duration reads the same in both places.
#[must_use]
pub fn elapsed_label(elapsed: Duration) -> String {
    format!("{} ms", elapsed.as_millis())
}

impl StatementResult {
    /// A one-line summary for the status bar and the CLI.
    #[must_use]
    pub fn summary(&self) -> String {
        let elapsed = elapsed_label(self.elapsed);
        match &self.result_set {
            Some(set) => format!("{}, {elapsed}", set.window_label()),
            None => match self.rows_affected {
                Some(1) => format!("1 row affected, {elapsed}"),
                Some(n) => format!("{n} rows affected, {elapsed}"),
                None => format!("completed, {elapsed}"),
            },
        }
    }
}

/// Whether the session is inside a transaction, and whether it is usable.
///
/// Read from the query backend's ReadyForQuery response after execution. The
/// status describes the backend after server-side rollback, cancellation or
/// other changes to a transaction. See [`crate::postgres::session`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransactionState {
    /// Not in a transaction. Each statement commits on its own.
    #[default]
    Autocommit,
    /// Inside a transaction that is still usable.
    Open,
    /// Inside a transaction that has failed. Nothing will run until it ends.
    Failed,
    /// The state could not be read.
    Unknown,
}

impl TransactionState {
    /// The label shown in the status bar. Always words.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Autocommit => "Autocommit",
            Self::Open => "In transaction",
            Self::Failed => "Transaction failed",
            Self::Unknown => "Transaction state unknown",
        }
    }

    /// What the user should do next, when there is something to do.
    #[must_use]
    pub const fn recovery(self) -> Option<&'static str> {
        match self {
            Self::Failed => Some("ROLLBACK ends it. Nothing else will run until you do."),
            Self::Open => Some("COMMIT or ROLLBACK when you are done."),
            Self::Autocommit | Self::Unknown => None,
        }
    }
}

/// How a whole execution ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionStatus {
    /// Every statement succeeded.
    Succeeded,
    /// A statement failed. Later statements did not run.
    Failed,
    /// A `COMMIT` was answered with a rollback, because the transaction had
    /// already failed. Later statements did not run.
    RolledBack,
    /// The user cancelled and the server confirmed.
    Cancelled,
    /// The connection dropped and the outcome of the last statement is unknown.
    ConnectionLost,
}

impl ExecutionStatus {
    /// Wording that reflects the real state, including when it is unknown.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Succeeded => "Completed",
            Self::Failed => "Failed",
            Self::RolledBack => "Rolled back",
            Self::Cancelled => "Query cancelled by server",
            Self::ConnectionLost => "Connection lost - query outcome unknown",
        }
    }
}

/// Identity of a running or finished query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JobId(pub u64);

impl std::fmt::Display for JobId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "job-{}", self.0)
    }
}

/// The full outcome of executing a buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Execution {
    /// The job this outcome belongs to. Stale results are rejected by comparing it.
    pub job: JobId,
    /// One entry per statement that ran, in order.
    pub statements: Vec<StatementResult>,
    /// How the execution ended.
    pub status: ExecutionStatus,
    /// Total elapsed time.
    pub elapsed: Duration,
    /// The failure, when one ended the execution. Results produced before it are
    /// still present in `statements`, because they really happened.
    pub error: Option<crate::diagnostics::Diagnostic>,
    /// The transaction state the server reported afterwards.
    pub transaction: TransactionState,
    /// Bounded operation-wide notice accounting and unattributed messages.
    pub notice_report: NoticeReport,
}

impl Execution {
    /// Total rows retained across every statement.
    #[must_use]
    pub fn retained_rows(&self) -> usize {
        self.statements
            .iter()
            .filter_map(|s| s.result_set.as_ref())
            .map(ResultSet::retained)
            .sum()
    }

    /// Whether any statement's rows were truncated.
    #[must_use]
    pub fn any_truncated(&self) -> bool {
        self.statements
            .iter()
            .filter_map(|s| s.result_set.as_ref())
            .any(ResultSet::is_truncated)
    }
}

#[cfg(test)]
mod tests;
