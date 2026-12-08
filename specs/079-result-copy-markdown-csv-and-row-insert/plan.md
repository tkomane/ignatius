# Implementation Plan: Result Copy Markdown/CSV and Row Insert SQL (`079`)

**Branch**: `feat/m33-result-copy-markdown-csv-insert`
**Spec**: `specs/079-result-copy-markdown-csv-and-row-insert/spec.md`

## Summary

Extend `src/query/copy_sql.rs` with pure bounded builders (`build_row_insert`, `build_row_csv`, `build_markdown_table`, `MAX_MARKDOWN_COPY_ROWS = 200`), wire `insert-row-sql`, `copy-row-csv`, `copy-row-markdown`, and `copy-table-markdown` through `Action`, `CopyKind`, `ui::review`, `keymap`, `discovery`, and `update`, and verify via unit, reducer, review, and full `xtask verify`/`xtask security` suites.

## Architecture & Module Changes

1. **`src/query/copy_sql.rs` & `src/query/copy_sql/tests.rs`**:
   - Add `pub const MAX_MARKDOWN_COPY_ROWS: usize = 200;`.
   - `build_row_insert(table: Option<(Option<&str>, &str)>, columns: &[String], row: &[Cell]) -> Result<String, &'static str>`
   - `build_row_csv(columns: &[String], row: &[Cell]) -> Result<String, &'static str>`
   - `build_markdown_table(columns: &[String], rows: &[&[Cell]], max_rows: usize) -> Result<(String, usize, bool), &'static str>`
2. **`src/app/model.rs` & `src/ui/review.rs`**:
   - Add `CopyKind::{RowCsv, RowMarkdown, TableMarkdown}` and render value-free confirmation rows in `src/ui/review.rs` (using `model.displayed_rows()` and `model.result_grid.visible_columns(...)` for `TableMarkdown` metadata).
3. **`src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/update.rs`**:
   - Register all 4 actions and bindable names (`insert-row-sql`, `copy-row-csv`, `copy-row-markdown`, `copy-table-markdown`) under `"Results"`.
   - Implement `insert_row_sql(model)` (using `parse_update_source` optionally for `(schema, relation)`, single-undo `insert_paste`, and `"table_name"` fallback notice) and unify `begin_copy_retained(model, kind)` / `copy_payload_for_candidate` for all retained copy kinds.
4. **Tests & Documentation Sync**:
   - Add tests in `src/query/copy_sql/tests.rs`, `src/app/update/tests.rs`, `src/app/discovery/tests.rs`, and `src/ui/review/tests.rs`.
   - Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`.
