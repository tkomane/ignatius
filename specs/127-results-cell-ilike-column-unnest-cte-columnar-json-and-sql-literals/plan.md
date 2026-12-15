# Implementation Plan: Results Cell ILIKE, Column unnest CTE, Columnar JSON & SQL Literals (`127`)

1. Pure Results SQL & Copy Builders (`src/query/copy_sql.rs`, `src/query/copy_sql/tests.rs`):
   - Implement `build_cell_ilike_clause`, `build_column_unnest_cte`, `build_table_columnar_json`, and `build_column_sql_literals` with sidecar unit tests.
2. TEA Actions, CopyKind, Keymap, Discovery, OSC 52 Review & Reducer:
   - Wire `Action::{InsertCellIlikeClause, InsertColumnUnnestCte, CopyTableColumnarJson, CopyColumnSqlLiterals}` and `CopyKind::{TableColumnarJson, ColumnSqlLiterals}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `results_cell_ilike_column_unnest_cte_columnar_json_and_sql_literals_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
