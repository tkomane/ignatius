# Tasks: Results NDJSON Copy, Multi-Row INSERT Copy, Column ARRAY Literal, and Row UPDATE SQL (`107`)

**Input**: `specs/107-results-ndjson-table-insert-array-literal-and-row-update-sql/{spec.md,plan.md}`

## Phase 1: Pure Copy & SQL Builders

- [x] T001 Add `build_table_ndjson`, `build_table_insert_sql`, `build_column_array_literal`, and `build_row_update_sql` (+ shared `format_sql_target`) in `src/query/copy_sql.rs` and unit tests in `src/query/copy_sql/tests.rs`

## Phase 2: TEA Actions, CopyKind, Keymap, Discovery, Review & Reducer

- [x] T002 Wire `Action::{CopyTableAsNdjson, CopyTableAsInsertSql, InsertColumnArrayLiteral, InsertRowUpdateSql}` and `CopyKind::{TableNdjson, TableInsertSql}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T003 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `results_ndjson_table_insert_array_literal_and_row_update_sql_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
