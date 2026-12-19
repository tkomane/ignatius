# Implementation Plan: Result Table CSV/JSON Copy, Column Values Copy, and VALUES CTE (`084`)

**Branch**: `feat/m38-result-table-csv-json-values-cte`
**Spec**: `specs/084-result-table-csv-json-and-values-cte/spec.md`

## Summary

Extend `src/query/copy_sql.rs` (+ sidecar tests) with `MAX_TABLE_COPY_ROWS`, `build_table_csv`, `build_table_json`, `build_column_values`, and `build_values_cte`; add `CopyKind::{TableCsv, TableJson, ColumnValues}` and value-free `Kind::Copy` prompts; register `copy-table-csv`, `copy-table-json`, `copy-column-values`, and `insert-values-cte` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` reusing shared visible-table projection; verify via unit, discovery, review, reducer, `documentation_matches_the_build`, `xtask verify`, and `xtask security`.
