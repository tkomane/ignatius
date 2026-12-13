# Implementation Plan: Composable Result Filters, Cell Exclude, and Column NULL Filters (`089`)

**Branch**: `feat/m43-composable-result-filters`
**Spec**: `specs/089-composable-result-filters-and-cell-exclude/spec.md`

## Summary

Extend `ColumnFilterOp` and add `build_cell_exclude_expression`, `build_column_null_expression`, and `append_filter_term` in `src/app/result_filter.rs` (+ sidecar `src/app/result_filter/tests.rs`), and wire `exclude-by-cell`, `filter-column-null`, `filter-column-not-null`, and `clear-result-filter` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`. Verify with unit, discovery, reducer, `documentation_matches_the_build`, `workflow_contract`, `xtask verify`, and `xtask security`.
