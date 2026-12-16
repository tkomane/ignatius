# Tasks: Results Cell IS NOT DISTINCT FROM, Column BETWEEN, Row HTML & Table SQL VALUES (`137`)

**Input**: `specs/137-results-cell-is-not-distinct-column-between-row-html-and-table-sql-values/{spec.md,plan.md}`

## Phase 1: Pure Results SQL & Export Builders

- [x] T001 Implement `build_cell_is_not_distinct_clause`, `build_column_between_clause`, `build_row_html`, and `build_table_sql_values` in `src/query/copy_sql.rs` (+ sidecar tests in `src/query/copy_sql/tests.rs`)

## Phase 2: TEA Actions, CopyKind, Keymap, Discovery, Review & Reducer

- [x] T002 Wire `Action::{InsertCellIsNotDistinctClause, InsertColumnBetweenClause, CopyRowHtml, CopyTableSqlValues}`, `CopyKind::{RowHtml, TableSqlValues}`, `CellWherePredicate::IsNotDistinctFrom`, and `ColumnCollectionSqlKind::BetweenClause` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T003 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `results_is_not_distinct_between_row_html_and_table_sql_values_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
