# Feature Specification: Result Column Visibility and Projection SQL (`092`)

**Feature Branch**: `feat/m46-result-column-visibility-and-projection-sql`
**Created**: 2026-12-13
**Status**: Complete

## Overview

When inspecting wide query results in Results, operators frequently hide noisy columns to isolate relevant fields, restore all hidden columns without resetting sort/width/freeze settings, or copy/paste the exact PostgreSQL-quoted column identifier or visible column list into the SQL editor for a `SELECT` projection. This feature adds four zero-SQL, view-only / single-undo actions: `hide-result-column`, `show-all-result-columns`, `insert-result-column-name`, and `insert-visible-column-list`.

## User Scenarios and Testing

### User Story 1 - Direct Column Visibility Controls (`hide-result-column`, `show-all-result-columns`) (Priority: P1)

When Results is focused on a retained result without the query plan active, `hide-result-column` hides the currently selected visible source column via `toggle_result_column`, advances focus cleanly to the nearest remaining visible column, and refuses when only one visible column remains. `show-all-result-columns` clears `hidden_columns` via `ResultGridState::show_all_columns` while preserving sort order, custom widths, and frozen-column state.

### User Story 2 - Quoted Projection Identifier Drafting (`insert-result-column-name`, `insert-visible-column-list`) (Priority: P1)

When Results is focused on an available retained result with visible columns (even with 0 data rows), `insert-result-column-name` pastes `"col"` for the selected column at the active editor caret, and `insert-visible-column-list` pastes `"col1", "col2"` for all currently visible source columns in order at the editor caret, both as a single undoable edit without executing SQL.

## Requirements

- **FR-001**: `src/app/grid.rs` (+ sidecar `src/app/grid/tests.rs`) MUST add `GridCommand::{HideSelected, ShowAllColumns}` and `ResultGridState::show_all_columns`.
- **FR-002**: `src/query/copy_sql.rs` (+ sidecar `src/query/copy_sql/tests.rs`) MUST add `build_quoted_column_name` and `build_quoted_column_list` enforcing `MAX_COPY_SQL_BYTES = 1 MiB` and rejecting empty/NUL identifiers.
- **FR-003**: `Action::{HideResultColumn, ShowAllResultColumns, InsertResultColumnName, InsertVisibleColumnList}` MUST wire cleanly across `message.rs`, `ui/keymap.rs`, `discovery.rs`, `grid_control_entries` (keeping `"Choose visible columns"` unambiguous), and `update.rs` with discovery and single-undo reducer tests.
- **FR-004**: Governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
