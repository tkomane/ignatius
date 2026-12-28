//! Which rows of a scrolling list are on screen.
//!
//! The first visible row follows from the selected one, so every key that moves
//! the selection keeps it in view. A pointer is different: it selects a row that
//! is on screen already, and the list must then stay where it is, or the second
//! click of a pair lands on another row. So a click holds the rows in place, and
//! the hold ends when the selection next reaches the bottom row, where both
//! rules give the same rows.

use crate::app::model::Model;
use crate::ui::widgets::editor::view as editor_view;
use crate::ui::widgets::{editor_viewport, objects_viewport, results_viewport};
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

/// Moves the editor caret to one-based `(line, column)` without moving the
/// visible text when the target fits in the current window.
pub(crate) fn select_editor_position(model: &mut Model, area: Rect, line: usize, column: usize) {
    let viewport = editor_viewport(model, area);
    let line_count = model.editor.line_count();
    let old_row = viewport
        .as_ref()
        .map(|vp| model.editor.scroll_row(line_count, vp.rows));
    let old_col = viewport
        .as_ref()
        .filter(|vp| vp.columns > 0)
        .map(|vp| editor_view::viewport(&model.editor, vp.columns).offset);
    model.editor.set_position(line, column);
    if let (Some(vp), Some(row)) = (viewport.as_ref(), old_row) {
        let (selected, _) = model.editor.position();
        model
            .editor
            .window
            .hold(row, selected.saturating_sub(1), line_count, vp.rows);
    }
    if let (Some(vp), Some(old_offset)) = (viewport.as_ref(), old_col) {
        let (source, cursor) = model.editor.caret_line();
        model.editor.held_column =
            editor_view::Viewport::hold_after_click(source, cursor, vp.columns, old_offset);
    }
}

/// Brings lists and the editor up to date before an input moves a selection.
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
    if (model.editor.window.held.is_some() || model.editor.held_column.is_some())
        && let Some(viewport) = editor_viewport(model, area)
    {
        if model.editor.window.held.is_some() {
            let (selected, _) = model.editor.position();
            let count = model.editor.line_count();
            let selected = selected.saturating_sub(1);
            let start = model.editor.window.start(selected, count, viewport.rows);
            model
                .editor
                .window
                .hold(start, selected, count, viewport.rows);
        }
        if model.editor.held_column.is_some() {
            if viewport.columns == 0 {
                model.editor.held_column = None;
            } else {
                let view = editor_view::viewport(&model.editor, viewport.columns);
                model.editor.held_column = (view.offset != view.follow).then_some(view.offset);
            }
        }
    }
}

#[cfg(test)]
mod tests;
