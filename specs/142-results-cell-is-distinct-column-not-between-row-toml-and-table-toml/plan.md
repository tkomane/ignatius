# Implementation Plan: Results Grid IS DISTINCT FROM, Column NOT BETWEEN, Row TOML & Table TOML (`142`)

1. Pure `copy_sql` Builders (`src/query/copy_sql.rs`, `src/query/copy_sql/tests.rs`):
   - Extend `CellComparisonOp` with `IsDistinctFrom` and add `build_cell_is_distinct_clause`.
   - Share range-clause logic across `build_column_between_clause` and new `build_column_not_between_clause`.
   - Implement TOML 1.0 escaping/key formatting helpers and `build_row_toml` / `build_table_toml`, verified with `toml::from_str`.
2. TEA, Keymap, Discovery, Review & Reducer:
   - Wire `Action::{InsertCellIsDistinctClause, InsertColumnNotBetweenClause, CopyRowToml, CopyTableToml}` and `CopyKind::{RowToml, TableToml}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`, plus tests in `discovery/tests.rs`, `ui/review/tests.rs`, and `update/tests.rs`.
3. Live PG integration, docs sync & release gates:
   - Add `results_cell_is_distinct_column_not_between_row_toml_and_table_toml_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, contract tests, live PG integration test, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
