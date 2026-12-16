# Implementation Plan: Results Cell IS NOT DISTINCT FROM, Column BETWEEN, Row HTML & Table SQL VALUES (`137`)

1. Pure Results Copy/SQL Builders (`src/query/copy_sql.rs`, `src/query/copy_sql/tests.rs`):
   - Implement `build_cell_is_not_distinct_clause`, `build_column_between_clause`, `build_row_html`, and `build_table_sql_values` with sidecar unit tests.
2. TEA, Model, Keymap, Discovery, Review & Reducer:
   - Wire `Action::{InsertCellIsNotDistinctClause, InsertColumnBetweenClause, CopyRowHtml, CopyTableSqlValues}`, `CopyKind::{RowHtml, TableSqlValues}`, `CellWherePredicate::IsNotDistinctFrom`, and `ColumnCollectionSqlKind::BetweenClause` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`, plus sidecar tests in `discovery/tests.rs`, `review/tests.rs`, and `update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `results_is_not_distinct_between_row_html_and_table_sql_values_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
