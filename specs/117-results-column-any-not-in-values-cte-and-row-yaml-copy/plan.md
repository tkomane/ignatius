# Implementation Plan: Results Column = ANY, NOT IN, VALUES CTE & Row YAML Copy (`117`)

1. Pure Copy/SQL Builders (`src/query/copy_sql.rs`, `src/query/copy_sql/tests.rs`):
   - Implement `build_column_any_clause`, `build_column_not_in_list`, and `build_row_yaml` with deduplication, NULL skipping, YAML keyword/special-char/number quoting, NUL/empty refusals, and `MAX_COPY_SQL_BYTES` caps.
2. TEA, Keymap, Discovery, OSC 52 Review & Reducer (`src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, `src/app/update.rs`):
   - Extract `ColumnCollectionSqlKind` / `insert_column_collection_sql`, wire `Action::{InsertColumnAnyClause, InsertColumnNotInList, CopyTableValuesCte, CopyRowAsYaml}` and `CopyKind::{TableValuesCte, RowYaml}`, and add discovery, review, and reducer tests.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `results_column_any_not_in_values_cte_and_row_yaml_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
