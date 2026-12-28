//! Which rows of a scrolling list are on screen.
//!
//! The first visible row follows from the selected one, so every key that moves
//! the selection keeps it in view. A pointer is different: it selects a row that
//! is on screen already, and the list must then stay where it is, or the second
//! click of a pair lands on another row. So a click holds the rows in place, and
//! the hold ends when the selection next reaches the bottom row, where both
//! rules give the same rows.

use crate::app::model::Model;
use crate::ui::widgets::{objects_viewport, results_viewport};
use ratatui::layout::Rect;

/// The scroll position of one list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListWindow {
    /// The first visible row that a click left in place.
    held: Option<usize>,
}

impl ListWindow {
    /// The first visible row of `count` rows in a list `visible` rows high.
    ///
    /// The selected row is always among the visible ones, and a held list never
    /// leaves empty rows at its end while rows above are hidden.
    #[must_use]
    pub(crate) fn start(self, selected: usize, count: usize, visible: usize) -> usize {
        let selected = selected.min(count.saturating_sub(1));
        let follow = selected.saturating_sub(visible.saturating_sub(1));
        let last = selected.min(count.saturating_sub(visible)).max(follow);
        self.held.map_or(follow, |held| held.clamp(follow, last))
    }

    /// Keeps `start` as the first visible row for as long as the selection
    /// allows it.
    fn hold(&mut self, start: usize, selected: usize, count: usize, visible: usize) {
        let follow = Self::default().start(selected, count, visible);
        self.held = (start != follow).then_some(start);
    }
}

/// Selects a visible row of the object tree without moving the tree.
pub(crate) fn select_object_row(model: &mut Model, area: Rect, index: usize) {
    let count = model.tree.rows().len();
    let selected = index.min(count.saturating_sub(1));
    if let Some(visible) = objects_viewport(model, area) {
        let start = model.tree.window.start(model.tree.selected, count, visible);
        model.tree.window.hold(start, selected, count, visible);
    }
    model.tree.selected = selected;
}

/// Selects a visible cell of the result grid without moving the grid, down or
/// sideways.
pub(crate) fn select_result_cell(model: &mut Model, area: Rect, row: usize, column: usize) {
    let count = model.displayed_rows().len();
    let selected = row.min(count.saturating_sub(1));
    let mut shown = Vec::new();
    if let Some(viewport) = results_viewport(model, area) {
        let start = model
            .result_grid
            .window
            .start(model.selected_row, count, viewport.rows);
        model
            .result_grid
            .window
            .hold(start, selected, count, viewport.rows);
        shown = viewport.columns;
    }
    model.selected_row = selected;
    if let Some(set) = model.visible_result()
        && let Some(position) = model
            .result_grid
            .visible_columns(set.columns.len())
            .iter()
            .position(|&candidate| candidate == column)
    {
        model.selected_column = column;
        model.result_grid.horizontal_start = position;
        model.result_grid.held_column = None;
        if results_viewport(model, area).is_some_and(|viewport| viewport.columns != shown) {
            // The first item is the pinned column, which never moves.
            let first_movable = usize::from(model.result_grid.freeze_first);
            model.result_grid.held_column = shown.get(first_movable).copied();
        }
    }
}

/// Brings both lists up to date before an input moves a selection.
///
/// A selection can also move because the rows changed, for example with a new
/// result or a filter. What is on screen then is where the next step starts
/// from, not where the last click was.
pub(crate) fn settle(model: &mut Model) {
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    if model.tree.window.held.is_some()
        && let Some(visible) = objects_viewport(model, area)
    {
        let (selected, count) = (model.tree.selected, model.tree.rows().len());
        let start = model.tree.window.start(selected, count, visible);
        model.tree.window.hold(start, selected, count, visible);
    }
    if model.result_grid.window.held.is_some()
        && let Some(viewport) = results_viewport(model, area)
    {
        let (selected, count) = (model.selected_row, model.displayed_rows().len());
        let start = model
            .result_grid
            .window
            .start(selected, count, viewport.rows);
        model
            .result_grid
            .window
            .hold(start, selected, count, viewport.rows);
    }
}

#[cfg(test)]
mod tests;
