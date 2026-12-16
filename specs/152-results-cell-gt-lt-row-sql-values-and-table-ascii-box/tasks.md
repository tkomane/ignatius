# Tasks: Results Grid `>` / `<` Predicates, Row SQL VALUES & Table ASCII Box (`152`)

## Phase 1: Copy SQL Builders & Sidecar Unit Tests

- [x] T001 Implement `build_cell_gt_clause`, `build_cell_lt_clause`, `build_row_sql_values`, and `build_table_ascii` in `src/query/copy_sql.rs` (+ unit tests in `src/query/copy_sql/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery, Review & Reducer

- [x] T002 Wire `Action::{InsertCellGtClause, InsertCellLtClause, CopyRowSqlValues, CopyTableAscii}` and `CopyKind::{RowSqlValues, TableAscii}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T003 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `results_cell_gt_lt_row_sql_values_and_table_ascii_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
