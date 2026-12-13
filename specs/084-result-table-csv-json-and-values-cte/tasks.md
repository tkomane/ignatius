# Tasks: Result Table CSV/JSON Copy, Column Values Copy, and VALUES CTE (`084`)

**Input**: `specs/084-result-table-csv-json-and-values-cte/{spec.md,plan.md}`

## Phase 1: Pure Table & Column Copy / VALUES CTE Builders

- [x] T001 Add `MAX_TABLE_COPY_ROWS`, `build_table_csv`, `build_table_json`, `build_column_values`, and `build_values_cte` in `src/query/copy_sql.rs`
- [x] T002 Add comprehensive unit tests in `src/query/copy_sql/tests.rs`

## Phase 2: Model, Value-Free Review, Keymap, Discovery & Reducer

- [x] T003 Add `CopyKind::{TableCsv, TableJson, ColumnValues}` (`src/app/model.rs`) and value-free `Kind::Copy` arms (`src/ui/review.rs`)
- [x] T004 Wire `CopyTableAsCsv`, `CopyTableAsJson`, `CopyColumnValues`, and `InsertValuesCte` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with shared `project_visible_table` helper

## Phase 3: Tests, Docs Sync & Verification

- [x] T005 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`
- [x] T006 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `CHANGELOG.md`, `README.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T007 Run `cargo fmt --all`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green checks, and squash-merge into `main`
