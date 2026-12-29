//! View-only state and deterministic ordering for the interactive result grid.
//!
//! The server-owned [`crate::query::result::ResultSet`] remains in the order and
//! shape PostgreSQL returned. This module owns only the small, disposable view
//! around it: which source columns are visible, how they are sized, which
//! retained rows are ordered, and how a wide result is positioned on screen.
//! Keeping those facts separate is what makes reset, export, inspection, and a
//! new execution unsurprising.

use crate::app::list_window::ListWindow;
use crate::query::number_order::{IntervalKey, MoneyKey, NumberKey};
use crate::query::result::ResultSet;
use crate::query::value::{Cell, display_width, sanitize_for_display, truncate_to_width};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The narrowest width that still leaves a column distinguishable.
pub const MIN_COLUMN_WIDTH: usize = 4;
/// The widest explicit width a local view can request.
pub const MAX_COLUMN_WIDTH: usize = 80;
/// The amount a width control changes at a time.
pub const COLUMN_WIDTH_STEP: usize = 2;
/// Maximum number of distinct non-NULL values tracked for column quick-stats.
pub const MAX_QUICK_STATS_DISTINCT: usize = 10_000;
/// Maximum number of source columns listed in the quick column-jump picker.
pub const MAX_COLUMN_JUMP_ENTRIES: usize = 512;
/// Maximum display width of each cell preview inside the column-jump picker.
pub const MAX_COLUMN_JUMP_PREVIEW_WIDTH: usize = 40;

/// Numeric aggregates computed only when every non-NULL cell in a column
/// parses cleanly as a finite `f64`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumericQuickStats {
    /// Minimum finite value across non-NULL cells.
    pub min: f64,
    /// Maximum finite value across non-NULL cells.
    pub max: f64,
    /// Finite sum across non-NULL cells.
    pub sum: f64,
    /// Finite arithmetic mean across non-NULL cells.
    pub avg: f64,
}

/// Live client-side summary metrics for one column across visible retained rows.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnQuickStats {
    /// Number of visible retained rows inspected.
    pub total_rows: usize,
    /// Number of non-NULL cells inspected.
    pub non_null: usize,
    /// Number of SQL NULL (or missing) cells inspected.
    pub null_count: usize,
    /// Distinct non-NULL values observed, bounded by [`MAX_QUICK_STATS_DISTINCT`].
    pub distinct: usize,
    /// Whether distinct cardinality exceeded [`MAX_QUICK_STATS_DISTINCT`].
    pub distinct_capped: bool,
    /// Numeric aggregates, present only when `non_null > 0` and every non-NULL
    /// cell parses cleanly as a finite `f64`.
    pub numeric: Option<NumericQuickStats>,
}

impl ColumnQuickStats {
    /// Computes quick-stats for `column` over `visible_rows` of `set`.
    #[must_use]
    pub fn compute(set: &ResultSet, visible_rows: &[usize], column: usize) -> Self {
        if column >= set.columns.len() {
            return Self {
                total_rows: 0,
                non_null: 0,
                null_count: 0,
                distinct: 0,
                distinct_capped: false,
                numeric: None,
            };
        }

        let mut total_rows = 0usize;
        let mut non_null = 0usize;
        let mut null_count = 0usize;
        let mut distinct_values: HashSet<&str> =
            HashSet::with_capacity(visible_rows.len().min(MAX_QUICK_STATS_DISTINCT));
        let mut distinct_capped = false;
        let mut all_numeric = true;
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        let mut sum = 0.0_f64;

        for &row_index in visible_rows {
            let Some(row) = set.rows.get(row_index) else {
                continue;
            };
            total_rows += 1;
            let Some(raw) = row.get(column).and_then(Cell::raw) else {
                null_count += 1;
                continue;
            };
            non_null += 1;
            if !distinct_values.contains(raw) {
                if distinct_values.len() < MAX_QUICK_STATS_DISTINCT {
                    distinct_values.insert(raw);
                } else {
                    distinct_capped = true;
                }
            }
            if all_numeric {
                match raw.trim().parse::<f64>() {
                    Ok(value) if value.is_finite() => {
                        min = min.min(value);
                        max = max.max(value);
                        sum += value;
                        if !sum.is_finite() {
                            all_numeric = false;
                        }
                    }
                    _ => {
                        all_numeric = false;
                    }
                }
            }
        }

        let numeric = if all_numeric && non_null > 0 {
            let avg = sum / (non_null as f64);
            (sum.is_finite() && avg.is_finite()).then_some(NumericQuickStats { min, max, sum, avg })
        } else {
            None
        };

        Self {
            total_rows,
            non_null,
            null_count,
            distinct: distinct_values.len(),
            distinct_capped,
            numeric,
        }
    }

    /// Formats a deterministic plain-text summary of this column's quick-stats
    /// for bounded opt-in OSC 52 copy.
    pub fn render_summary(
        &self,
        column: &str,
        retained_rows: usize,
        filtered: bool,
    ) -> Result<String, &'static str> {
        let col_name = if column.is_empty() {
            "col".to_owned()
        } else {
            sanitize_for_display(column)
        };
        let distinct_label = if self.distinct_capped {
            format!("{}+", thousands(self.distinct as u64))
        } else {
            thousands(self.distinct as u64)
        };
        let rows_line = if filtered {
            format!(
                "rows: {} visible of {} retained",
                thousands(self.total_rows as u64),
                thousands(retained_rows as u64),
            )
        } else {
            format!("rows: {}", thousands(self.total_rows as u64))
        };

        let mut lines = vec![
            format!("column: {col_name}"),
            rows_line,
            format!("non_null: {}", thousands(self.non_null as u64)),
            format!("nulls: {}", thousands(self.null_count as u64)),
            format!("distinct: {distinct_label}"),
        ];
        if let Some(num) = self.numeric {
            lines.push(format!("min: {}", format_quick_stat_number(num.min)));
            lines.push(format!("max: {}", format_quick_stat_number(num.max)));
            lines.push(format!("sum: {}", format_quick_stat_number(num.sum)));
            lines.push(format!("avg: {}", format_quick_stat_number(num.avg)));
        }

        let summary = lines.join("\n");
        if summary.len() > crate::query::copy_sql::MAX_COPY_SQL_BYTES {
            return Err("column stats summary exceeds the 1 MiB limit");
        }
        Ok(summary)
    }
}

/// Formats one finite numeric quick-stat value compactly and deterministically.
#[must_use]
pub fn format_quick_stat_number(value: f64) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        format!("{value:.0}")
    } else if value.abs() >= 1e12 || (value.abs() > 0.0 && value.abs() < 1e-4) {
        format!("{value:.4e}")
    } else {
        let formatted = format!("{value:.4}");
        let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
        trimmed.to_owned()
    }
}

/// Formats the viewport position line for the rows actually on screen.
///
/// `first` and `last` are one-based and inclusive. The returned shape is pinned
/// in `contracts/grid.md`: a plain result names the retained total, a truncated
/// one adds what the server returned, and a filtered one names the match count.
/// `None` means there is nothing to state, so an empty result keeps its own
/// wording rather than showing `rows 0-0`.
#[must_use]
pub fn viewport_position_label(
    first: usize,
    last: usize,
    matching: usize,
    retained: usize,
    rows_seen: u64,
    truncated: bool,
    filtered: bool,
) -> Option<String> {
    if first == 0 || last < first {
        return None;
    }
    let range = format!(
        "rows {}-{}",
        thousands(first as u64),
        thousands(last as u64)
    );
    let body = if filtered {
        format!(
            "{range} matching {} of {} retained",
            thousands(matching as u64),
            thousands(retained as u64)
        )
    } else {
        format!("{range} of {} retained", thousands(retained as u64))
    };
    Some(if truncated {
        format!("{body}, of {} returned", thousands(rows_seen))
    } else {
        body
    })
}

/// Groups a count with commas, matching the pinned wording shapes.
fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Calculates an automatic readable width for one source column.
#[must_use]
pub fn automatic_column_width(set: &ResultSet, index: usize) -> usize {
    let has_any_type = set.column_types.iter().any(Option::is_some);
    let header = set
        .columns
        .get(index)
        .map_or(0, |name| display_width(&sanitize_for_display(name)));
    let type_name = set.column_type(index).map_or_else(
        || {
            if has_any_type {
                display_width("unavailable")
            } else {
                0
            }
        },
        |name| display_width(&sanitize_for_display(name)),
    );
    let mut width = header.max(type_name);
    if width >= MAX_COLUMN_WIDTH {
        return MAX_COLUMN_WIDTH;
    }
    for row in &set.rows {
        if let Some(cell) = row.get(index) {
            let cell_width = display_width(&cell.display());
            if cell_width > width {
                width = cell_width;
                if width >= MAX_COLUMN_WIDTH {
                    return MAX_COLUMN_WIDTH;
                }
            }
        }
    }
    width.max(MIN_COLUMN_WIDTH)
}

/// Decides which columns read as numbers and should be right-aligned.
pub(crate) fn column_alignment(set: &ResultSet) -> Vec<bool> {
    (0..set.columns.len())
        .map(|index| {
            let mut saw_value = false;
            for row in &set.rows {
                let Some(cell) = row.get(index) else { continue };
                let Some(text) = cell.raw() else { continue };
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    continue;
                }
                saw_value = true;
                if trimmed.parse::<f64>().is_err() {
                    return false;
                }
            }
            saw_value
        })
        .collect()
}

/// The local direction applied to one source column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    /// Smaller values appear first.
    Ascending,
    /// Larger values appear first.
    Descending,
}

impl SortDirection {
    /// Words suitable for a title or palette detail.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ascending => "ascending",
            Self::Descending => "descending",
        }
    }
}

/// A local sort over one source-column position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortSpec {
    /// Zero-based source-column position.
    pub column: usize,
    /// Direction of the local comparison.
    pub direction: SortDirection,
}

/// A command offered by the result-grid controls surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridCommand {
    /// Cycle the selected column through ascending, descending, and original order.
    SortSelected,
    /// Open the searchable source-column chooser.
    ChooseColumns,
    /// Increase the selected column's local width.
    WidenSelected,
    /// Decrease the selected column's local width.
    NarrowSelected,
    /// Show or hide the available server type labels.
    ToggleTypes,
    /// Show or hide the live column quick-stats summary bar.
    ToggleColumnStats,
    /// Pin the first visible source column while moving across the rest.
    ToggleFreezeFirst,
    /// Open the searchable source-column jump picker without rerunning SQL.
    JumpToColumn,
    /// Open a 1-based visible row jump prompt without rerunning SQL.
    JumpToRow,
    /// Hide the currently selected visible result column.
    HideSelected,
    /// Restore all hidden result columns without resetting sort, widths, or freeze.
    ShowAllColumns,
    /// Restore automatic widths, visibility, order, and horizontal position.
    Reset,
}

/// What the grid works out from every retained row, kept until its inputs change.
///
/// Every frame and most keys ask for these. Each answer is kept with the inputs that
/// decide it and compared with the live ones before it is used, because the filter, the
/// sort and the result are fields that anything may change. A copy starts empty and two
/// grids are equal without it.
#[derive(Default)]
struct GridFacts(Mutex<Facts>);

#[derive(Default)]
struct Facts {
    source: Source,
    widths: Option<Arc<[usize]>>,
    numeric: Option<Arc<[bool]>>,
    shown: Option<Shown>,
    /// The statistics of one column over exactly these shown rows.
    stats: Option<(Arc<[usize]>, usize, ColumnQuickStats)>,
}

/// The result that the kept facts are about.
#[derive(Default, PartialEq, Eq)]
struct Source {
    available: bool,
    rows: u64,
    columns: Vec<String>,
    column_types: Vec<Option<String>>,
}

/// The rows that a filter and a sort leave, in their order.
struct Shown {
    filter: String,
    sort: Option<SortSpec>,
    rows: Arc<[usize]>,
}

impl Source {
    fn of(set: &ResultSet) -> Self {
        Self {
            available: set.is_available(),
            rows: set.rows.version(),
            columns: set.columns.clone(),
            column_types: set.column_types.clone(),
        }
    }

    fn is(&self, set: &ResultSet) -> bool {
        self.rows == set.rows.version()
            && self.available == set.is_available()
            && self.columns == set.columns
            && self.column_types == set.column_types
    }
}

impl GridFacts {
    /// The kept facts about `set`, without any about another result.
    fn about(&self, set: &ResultSet) -> MutexGuard<'_, Facts> {
        let mut facts = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !facts.source.is(set) {
            *facts = Facts {
                source: Source::of(set),
                ..Facts::default()
            };
        }
        facts
    }
}

impl Clone for GridFacts {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for GridFacts {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for GridFacts {}

impl std::fmt::Debug for GridFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GridFacts").finish_non_exhaustive()
    }
}

/// The disposable presentation state for the current retained result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultGridState {
    /// The current local sort, if any.
    pub sort: Option<SortSpec>,
    /// Source-column positions omitted from the grid.
    pub hidden_columns: BTreeSet<usize>,
    /// Explicit display widths by source-column position.
    pub widths: BTreeMap<usize, usize>,
    /// Whether available server type labels should be drawn.
    pub show_types: bool,
    /// Whether the live column quick-stats summary bar should be drawn.
    pub show_quick_stats: bool,
    /// Whether the first visible source column should stay pinned.
    pub freeze_first: bool,
    /// Start position in the visible source-column sequence.
    pub horizontal_start: usize,
    /// Which rows are on screen.
    pub(crate) window: ListWindow,
    /// The first movable source column that a click left in place.
    pub(crate) held_column: Option<usize>,
    /// Header labels belonging to the result this state was created for.
    pub columns_signature: Vec<String>,
    /// A short limitation or recovery note for the current result view.
    pub note: Option<String>,
    facts: GridFacts,
}

impl Default for ResultGridState {
    fn default() -> Self {
        Self {
            sort: None,
            hidden_columns: BTreeSet::new(),
            widths: BTreeMap::new(),
            show_types: true,
            show_quick_stats: true,
            freeze_first: false,
            horizontal_start: 0,
            window: ListWindow::default(),
            held_column: None,
            columns_signature: Vec::new(),
            note: None,
            facts: GridFacts::default(),
        }
    }
}

impl ResultGridState {
    /// Creates the default reading preferences.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears state tied to the previous result while retaining session reading
    /// preferences for type labels, quick-stats visibility, and the frozen
    /// identity column.
    pub fn reset_for_result(&mut self, columns: &[String]) {
        let show_types = self.show_types;
        let show_quick_stats = self.show_quick_stats;
        let freeze_first = self.freeze_first;
        *self = Self {
            show_types,
            show_quick_stats,
            freeze_first,
            columns_signature: columns.to_vec(),
            ..Self::default()
        };
    }

    /// Restores the current result to its automatic view.
    pub fn reset_view(&mut self) {
        self.sort = None;
        self.hidden_columns.clear();
        self.widths.clear();
        self.horizontal_start = 0;
        self.held_column = None;
        self.note = None;
    }

    /// Returns source columns in their original order, excluding hidden ones.
    #[must_use]
    pub fn visible_columns(&self, column_count: usize) -> Vec<usize> {
        let visible: Vec<usize> = (0..column_count)
            .filter(|index| !self.hidden_columns.contains(index))
            .collect();
        // All public transitions prevent this state. The fallback keeps a model
        // assembled by a test or a future deserialiser safe at render time.
        if visible.is_empty() && column_count > 0 {
            vec![0]
        } else {
            visible
        }
    }

    /// Shows or hides one source column, returning whether the state changed.
    pub fn toggle_column(&mut self, index: usize, column_count: usize) -> bool {
        if index >= column_count {
            self.note = Some("That result column is no longer available.".to_owned());
            return false;
        }
        if self.hidden_columns.remove(&index) {
            self.note = None;
            return true;
        }
        if self.visible_columns(column_count).len() <= 1 {
            self.note = Some("At least one result column must remain shown.".to_owned());
            return false;
        }
        self.hidden_columns.insert(index);
        self.note = None;
        true
    }

    /// Restores any hidden columns without altering sort order, widths, or freeze state.
    pub fn show_all_columns(&mut self) -> usize {
        let restored = self.hidden_columns.len();
        self.hidden_columns.clear();
        self.note = if restored == 0 {
            Some("All result columns are already shown.".to_owned())
        } else {
            None
        };
        restored
    }

    /// Returns an explicit width, clamped to the supported range, or the
    /// automatic width supplied by the renderer.
    #[must_use]
    pub fn width_for(&self, index: usize, automatic: usize) -> usize {
        self.widths
            .get(&index)
            .copied()
            .unwrap_or(automatic)
            .clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH)
    }

    /// Applies a bounded width step to one source column.
    #[must_use]
    pub fn adjust_width(&mut self, index: usize, automatic: usize, delta: isize) -> usize {
        let current = self.width_for(index, automatic);
        let width = if delta.is_negative() {
            current.saturating_sub(delta.unsigned_abs())
        } else {
            current.saturating_add(delta as usize)
        }
        .clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH);
        self.widths.insert(index, width);
        self.note = None;
        width
    }

    /// Cycles the local sort for a source column.
    pub fn toggle_sort(&mut self, index: usize) {
        self.sort = match self.sort {
            Some(SortSpec {
                column,
                direction: SortDirection::Ascending,
            }) if column == index => Some(SortSpec {
                column,
                direction: SortDirection::Descending,
            }),
            Some(SortSpec {
                column,
                direction: SortDirection::Descending,
            }) if column == index => None,
            _ => Some(SortSpec {
                column: index,
                direction: SortDirection::Ascending,
            }),
        };
        self.note = None;
    }

    /// The pinned wording for the active sort, or `None` in server order.
    ///
    /// `contracts/grid.md` requires `sorted by {column} ascending` or
    /// `sorted by {column} descending`; the caller states server order with the
    /// existing wording when this returns `None`.
    #[must_use]
    pub fn sort_label(&self, columns: &[String]) -> Option<String> {
        let sort = self.sort?;
        let name = columns.get(sort.column).map_or_else(
            || format!("column {}", sort.column + 1),
            |name| sanitize_for_display(name),
        );
        Some(format!("sorted by {name} {}", sort.direction.label()))
    }

    /// The source rows of `set` that pass `filter`, in the order of the local sort.
    pub(crate) fn shown_rows(&self, set: &ResultSet, filter: &str) -> Arc<[usize]> {
        let mut facts = self.facts.about(set);
        if let Some(shown) = &facts.shown
            && shown.filter == filter
            && shown.sort == self.sort
        {
            return Arc::clone(&shown.rows);
        }
        let filtered = crate::app::result_filter::filter_rows(set, filter);
        let rows: Arc<[usize]> = self.sort_rows(&filtered, set).into();
        facts.shown = Some(Shown {
            filter: filter.to_owned(),
            sort: self.sort,
            rows: Arc::clone(&rows),
        });
        rows
    }

    /// [`automatic_column_width`] of every source column.
    pub(crate) fn automatic_widths(&self, set: &ResultSet) -> Arc<[usize]> {
        Arc::clone(self.facts.about(set).widths.get_or_insert_with(|| {
            (0..set.columns.len())
                .map(|index| automatic_column_width(set, index))
                .collect()
        }))
    }

    /// Which source columns read as numbers and are aligned to the right.
    pub(crate) fn numeric_columns(&self, set: &ResultSet) -> Arc<[bool]> {
        Arc::clone(
            self.facts
                .about(set)
                .numeric
                .get_or_insert_with(|| column_alignment(set).into()),
        )
    }

    /// [`ColumnQuickStats`] of `column` over `rows`, which [`Self::shown_rows`] returned.
    pub(crate) fn quick_stats(
        &self,
        set: &ResultSet,
        rows: &Arc<[usize]>,
        column: usize,
    ) -> ColumnQuickStats {
        let mut facts = self.facts.about(set);
        // The kept rows are held here, so no other rows can have their address.
        if let Some((over, of, stats)) = &facts.stats
            && Arc::ptr_eq(over, rows)
            && *of == column
        {
            return stats.clone();
        }
        let stats = ColumnQuickStats::compute(set, rows, column);
        facts.stats = Some((Arc::clone(rows), column, stats.clone()));
        stats
    }

    /// Orders source-row indices without changing the server-owned result.
    #[must_use]
    pub fn sort_rows(&self, rows: &[usize], set: &ResultSet) -> Vec<usize> {
        let Some(sort) = self.sort else {
            return rows.to_vec();
        };
        if rows.len() <= 1 {
            return rows.to_vec();
        }
        let sort_kind = match set.column_type(sort.column) {
            None => ColumnSortKind::Numeric,
            Some(t) if crate::analytics::is_numeric_pg_type(t) => ColumnSortKind::Numeric,
            Some(t) if crate::analytics::is_money_pg_type(t) => ColumnSortKind::Money,
            Some(t) if crate::analytics::is_interval_pg_type(t) => ColumnSortKind::Interval,
            Some(_) => ColumnSortKind::Other,
        };
        let mut keyed: Vec<(usize, SortKey)> = rows
            .iter()
            .copied()
            .map(|row_index| {
                let cell = set.rows.get(row_index).and_then(|row| row.get(sort.column));
                (row_index, SortKey::from_cell(cell, sort_kind))
            })
            .collect();
        keyed.sort_by(|(left_index, left_key), (right_index, right_key)| {
            let directed = match (left_key, right_key) {
                (SortKey::Null, SortKey::Null) => Ordering::Equal,
                // NULL is intentionally last in both directions. A direction changes
                // values, not the meaning of absence.
                (SortKey::Null, _) => Ordering::Greater,
                (_, SortKey::Null) => Ordering::Less,
                _ => {
                    let ord = left_key.cmp_non_null(right_key);
                    match sort.direction {
                        SortDirection::Ascending => ord,
                        SortDirection::Descending => ord.reverse(),
                    }
                }
            };
            directed.then(left_index.cmp(right_index))
        });
        keyed.into_iter().map(|(row_index, _)| row_index).collect()
    }

    /// The source columns on screen, in the order they are drawn.
    ///
    /// A click holds the columns where they are for as long as the selected
    /// one is among them. Otherwise [`column_window`] decides.
    #[must_use]
    pub(crate) fn column_window(
        &self,
        visible_columns: &[usize],
        selected_column: usize,
        widths: &[usize],
        available: usize,
    ) -> Vec<usize> {
        if let Some(start) = self
            .held_column
            .and_then(|held| visible_columns.iter().position(|index| *index == held))
        {
            let mut held = Vec::new();
            let mut budget = available;
            if self.freeze_first && start > 0 {
                let frozen = visible_columns[0];
                held.push(frozen);
                budget = budget.saturating_sub(column_cost(width_at(widths, frozen), true));
            }
            let first_in_grid = held.is_empty();
            held.extend(fit_window(
                visible_columns,
                start,
                widths,
                budget,
                first_in_grid,
            ));
            if held.contains(&selected_column) {
                return held;
            }
        }
        column_window(
            visible_columns,
            selected_column,
            widths,
            available,
            self.freeze_first,
            self.horizontal_start,
        )
    }
}

/// Chooses the source columns that fit in a horizontal result viewport.
///
/// The returned order is render order. When freezing is enabled, the first item
/// is the first visible source column and the remaining items are the movable
/// window. The selected column is always included, even when the terminal is too
/// narrow for two ordinary columns to fit.
#[must_use]
pub fn column_window(
    visible_columns: &[usize],
    selected_column: usize,
    widths: &[usize],
    available: usize,
    freeze_first: bool,
    horizontal_start: usize,
) -> Vec<usize> {
    if visible_columns.is_empty() {
        return Vec::new();
    }
    let selected_position = visible_columns
        .iter()
        .position(|index| *index == selected_column)
        .unwrap_or(0);

    if !freeze_first {
        let mut start = horizontal_start.min(visible_columns.len() - 1);
        let mut window = fit_window(visible_columns, start, widths, available, true);
        if !window.contains(&selected_column) {
            start = selected_position;
            window = fit_window(visible_columns, start, widths, available, true);
        }
        while start > 0 {
            let candidate = fit_window(visible_columns, start - 1, widths, available, true);
            if candidate.contains(&selected_column) {
                start -= 1;
                window = candidate;
            } else {
                break;
            }
        }
        return window;
    }

    let frozen = visible_columns[0];
    if visible_columns.len() == 1 {
        return vec![frozen];
    }

    let frozen_cost = column_cost(width_at(widths, frozen), true);
    let movable_budget = available.saturating_sub(frozen_cost);
    let movable = &visible_columns[1..];
    let mut start = horizontal_start
        .saturating_sub(1)
        .min(movable.len().saturating_sub(1));
    let mut window = if selected_position == 0
        && movable_budget < column_cost(width_at(widths, movable[start]), false)
    {
        Vec::new()
    } else {
        fit_window(movable, start, widths, movable_budget, false)
    };
    if selected_position > 0 && !window.contains(&selected_column) {
        let movable_selected = selected_position - 1;
        start = movable_selected;
        window = fit_window(movable, start, widths, movable_budget, false);
    }
    if !window.is_empty() {
        while start > 0 {
            let candidate = fit_window(movable, start - 1, widths, movable_budget, false);
            if selected_position == 0 || candidate.contains(&selected_column) {
                start -= 1;
                window = candidate;
            } else {
                break;
            }
        }
    }

    let mut result = Vec::with_capacity(window.len() + 1);
    result.push(frozen);
    result.extend(window);
    result
}

fn fit_window(
    columns: &[usize],
    start: usize,
    widths: &[usize],
    available: usize,
    first_in_grid: bool,
) -> Vec<usize> {
    let mut used = 0usize;
    let mut fitted = Vec::new();
    for &index in columns.iter().skip(start) {
        let cost = column_cost(width_at(widths, index), first_in_grid && fitted.is_empty());
        if fitted.is_empty() || used.saturating_add(cost) <= available {
            fitted.push(index);
            used = used.saturating_add(cost);
        } else {
            break;
        }
    }
    fitted
}

fn width_at(widths: &[usize], index: usize) -> usize {
    widths
        .get(index)
        .copied()
        .unwrap_or(MIN_COLUMN_WIDTH)
        .clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH)
}

fn column_cost(width: usize, first: bool) -> usize {
    width.saturating_add(if first { 1 } else { 3 })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColumnSortKind {
    Numeric,
    Money,
    Interval,
    Other,
}

/// Precomputed sort key for one cell so sorting computes typed keys and
/// lowercase text once per row (O(R)) instead of on every comparator call
/// (O(R log R)).
///
/// Order for non-NULL values: empty text comes first, then typed values by
/// server order, then all other text. NULL is handled explicitly by `sort_rows`
/// so it stays last in both ascending and descending directions.
enum SortKey {
    Empty,
    Number(NumberKey),
    Money(MoneyKey),
    Interval(IntervalKey),
    Text {
        /// Precomputed Unicode lowercase key when `display` contains non-ASCII
        /// characters; `None` when `display` is pure ASCII so no extra buffer
        /// is allocated.
        lower: Option<String>,
        display: String,
    },
    Null,
}

impl SortKey {
    fn from_cell(cell: Option<&Cell>, sort_kind: ColumnSortKind) -> Self {
        let Some(cell) = cell.filter(|cell| !cell.is_null()) else {
            return Self::Null;
        };
        let raw = cell.raw().unwrap_or_default();
        if raw.is_empty() {
            return Self::Empty;
        }
        match sort_kind {
            ColumnSortKind::Numeric => {
                if let Some(number) = NumberKey::parse(raw) {
                    return Self::Number(number);
                }
            }
            ColumnSortKind::Money => {
                if let Some(money) = MoneyKey::parse(raw) {
                    return Self::Money(money);
                }
            }
            ColumnSortKind::Interval => {
                if let Some(interval) = IntervalKey::parse(raw) {
                    return Self::Interval(interval);
                }
            }
            ColumnSortKind::Other => {
                if let Some(number) = NumberKey::parse_finite(raw) {
                    return Self::Number(number);
                }
            }
        }
        let display = cell.display();
        let lower = if display.is_ascii() {
            None
        } else {
            Some(display.to_lowercase())
        };
        Self::Text { lower, display }
    }

    fn cmp_non_null(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Empty, Self::Empty) => Ordering::Equal,
            (Self::Empty, _) => Ordering::Less,
            (_, Self::Empty) => Ordering::Greater,
            (Self::Number(left), Self::Number(right)) => left.cmp(right),
            (Self::Money(left), Self::Money(right)) => left.cmp(right),
            (Self::Interval(left), Self::Interval(right)) => left.cmp(right),
            (Self::Number(_), Self::Money(_) | Self::Interval(_)) => Ordering::Less,
            (Self::Money(_), Self::Number(_)) => Ordering::Greater,
            (Self::Money(_), Self::Interval(_)) => Ordering::Less,
            (Self::Interval(_), Self::Number(_) | Self::Money(_)) => Ordering::Greater,
            (Self::Number(_) | Self::Money(_) | Self::Interval(_), Self::Text { .. }) => {
                Ordering::Less
            }
            (Self::Text { .. }, Self::Number(_) | Self::Money(_) | Self::Interval(_)) => {
                Ordering::Greater
            }
            (
                Self::Text {
                    lower: left_lower,
                    display: left_display,
                },
                Self::Text {
                    lower: right_lower,
                    display: right_display,
                },
            ) => compare_text_keys(
                left_lower.as_deref(),
                left_display,
                right_lower.as_deref(),
                right_display,
            ),
            // NULL is handled by the caller so it always sorts last.
            (Self::Null, Self::Null) => Ordering::Equal,
            (Self::Null, _) => Ordering::Greater,
            (_, Self::Null) => Ordering::Less,
        }
    }
}

fn compare_text_keys(
    left_lower: Option<&str>,
    left_display: &str,
    right_lower: Option<&str>,
    right_display: &str,
) -> Ordering {
    let folded = match (left_lower, right_lower) {
        (None, None) => left_display
            .bytes()
            .map(|b| b.to_ascii_lowercase())
            .cmp(right_display.bytes().map(|b| b.to_ascii_lowercase())),
        (Some(left), Some(right)) => left.cmp(right),
        (None, Some(right)) => left_display
            .chars()
            .map(|c| c.to_ascii_lowercase())
            .cmp(right.chars()),
        (Some(left), None) => left
            .chars()
            .cmp(right_display.chars().map(|c| c.to_ascii_lowercase())),
    };
    folded.then_with(|| left_display.cmp(right_display))
}

/// Parses a 1-based visible row jump request (allowing optional leading `#`
/// and cleanly placed `,` thousands separators) into a zero-based index.
pub fn parse_row_jump(raw: &str, visible_rows: usize) -> Result<usize, String> {
    if visible_rows == 0 {
        return Err("There are no visible rows to jump to.".to_owned());
    }
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix('#').unwrap_or(trimmed).trim();
    if stripped.is_empty() {
        return Err("Invalid row number; enter a positive integer (1 or greater).".to_owned());
    }

    let digits = if stripped.contains(',') {
        let mut groups = stripped.split(',');
        let first = groups.next().unwrap_or_default();
        let valid_first = (1..=3).contains(&first.len())
            && first.bytes().all(|b| b.is_ascii_digit())
            && !first.starts_with('0');
        let valid_rest = groups.all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()));
        if !valid_first || !valid_rest {
            return Err("Invalid row number; enter a positive integer (1 or greater).".to_owned());
        }
        stripped.replace(',', "")
    } else {
        if !stripped.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Invalid row number; enter a positive integer (1 or greater).".to_owned());
        }
        stripped.to_owned()
    };

    let Ok(row) = digits.parse::<usize>() else {
        return Err(format!("Row {digits} is out of range (1-{visible_rows})."));
    };
    if row == 0 {
        return Err("Row number must be 1 or greater.".to_owned());
    }
    if row > visible_rows {
        return Err(format!("Row {row} is out of range (1-{visible_rows})."));
    }
    Ok(row - 1)
}

/// Formats a compact, sanitized single-line preview of a cell for column jump entries.
#[must_use]
pub fn column_jump_preview(cell: Option<&Cell>) -> Option<String> {
    let cell = cell?;
    if cell.is_null() {
        return Some("NULL".to_owned());
    }
    let sanitized = sanitize_for_display(&cell.display());
    let collapsed = sanitized.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    Some(truncate_to_width(
        &collapsed,
        MAX_COLUMN_JUMP_PREVIEW_WIDTH,
        false,
    ))
}

#[cfg(test)]
mod tests;
