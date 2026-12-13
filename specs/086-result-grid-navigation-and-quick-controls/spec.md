# Feature Specification: Result Grid Navigation and Quick Controls (`086`)

**Feature Branch**: `feat/m40-result-grid-navigation-and-quick-controls`
**Created**: 2026-12-13
**Status**: Complete

## Overview

When exploring wide or tall retained PostgreSQL result sets in the Results pane, scrolling column-by-column or row-by-row slows down navigation and requires opening the Result grid menu just to sort, freeze the first column, or reset the view. This feature adds purely client-side, zero-SQL result-grid navigation and direct controls: `jump-to-column` (`Action::JumpToResultColumn`), `jump-to-row` (`Action::JumpToResultRow`), `sort-result-column` (`Action::SortResultColumn`), `toggle-freeze-column` (`Action::ToggleFreezeFirstColumn`), and `reset-result-view` (`Action::ResetResultView`), plus entry points in `OpenResultControls` and `"Results"` Command Palette discovery.

## User Scenarios and Testing

### User Story 1 - Jump Directly to Any Source Result Column (Priority: P1)

An operator focused on the Results pane triggers `jump-to-column` (or chooses "Jump to result column" from Result grid controls). Ignatius opens a searchable `Purpose::ResultColumnJump` palette listing up to `MAX_COLUMN_JUMP_ENTRIES = 512` source columns with 1-based column positions, type names, `(selected)` / `(hidden)` badges, and sanitized single-line cell previews from the currently selected row (bounded to `MAX_COLUMN_JUMP_PREVIEW_WIDTH = 40`). Pressing Enter focuses Results, unhides the chosen column if hidden (recording a notice), selects it, and scrolls `horizontal_start` to reveal it without rerunning SQL.

### User Story 2 - Jump Directly to Any Visible Result Row (Priority: P1)

An operator triggers `jump-to-row` (or chooses "Jump to result row" from Result grid controls). Ignatius opens a `NamePurpose::JumpToResultRow` prompt showing the 1-based current row and visible row count. Submitting `"1,420"`, `"#42"`, or `"5"` jumps within the current sorted/filtered visible rows, while `"0"`, negative/non-numeric strings, or out-of-range row numbers leave `selected_row` untouched and show a clear notice.

### User Story 3 - Direct Bindable Sort, Freeze First Column, and View Reset Controls (Priority: P1)

Operators can bind or trigger `sort-result-column`, `toggle-freeze-column`, and `reset-result-view` directly from `[keys]` or the Command Palette in Results focus without touching the active SQL editor buffer or issuing any database I/O.

## Requirements

- **FR-001**: `src/app/grid.rs` MUST define `MAX_COLUMN_JUMP_ENTRIES = 512`, `MAX_COLUMN_JUMP_PREVIEW_WIDTH = 40`, `GridCommand::{JumpToColumn, JumpToRow}`, `parse_row_jump`, and `column_jump_preview`, with sidecar unit tests in `src/app/grid/tests.rs`.
- **FR-002**: `Action::{JumpToResultColumn, JumpToResultRow, SortResultColumn, ToggleFreezeFirstColumn, ResetResultView}`, `NamePurpose::JumpToResultRow`, `Purpose::ResultColumnJump`, and `PaletteCommand::JumpToResultColumn(usize)` MUST wire across `message.rs`, `model.rs`, `palette.rs`, `ui/widgets/overlays.rs`, `ui/widgets/palette.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with zero I/O side effects and zero changes when `plan.is_visible()`.
- **FR-003**: `OpenResultControls` (`grid_control_entries`) MUST expose "Jump to result column" and "Jump to result row" without breaking existing substring queries (`"visible"`, `"reset"`), and bindable keymap labels must not collide with `"Insert INSERT INTO"`.
- **FR-004**: Docs (`keymap.md`, `compatibility.md`, `roadmap.md`, `agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
