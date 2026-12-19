# Implementation Plan: Results Column <> ALL, Negated WHERE, Table YAML & Column JSON Array (`122`)

1. Pure Copy/SQL Builders (`src/query/copy_sql.rs`, `src/query/copy_sql/tests.rs`):
   - Implement `build_column_not_any_clause`, `build_not_where_clause`, `build_table_yaml`, and `build_column_json_array` with empty/NUL refusals, SQL literal escaping, YAML 1.2 keyword/number/punctuation quoting, NULL preservation in JSON arrays, `MAX_TABLE_COPY_ROWS` / `DEFAULT_IN_LIST_MAX_VALUES` caps, and `MAX_COPY_SQL_BYTES` bounds.
2. TEA, Keymap, Discovery, OSC 52 Review & Reducer (`src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, `src/app/update.rs`):
   - Extend `ColumnCollectionSqlKind` with `NotAnyClause`, parameterize `insert_cell_where_predicate(model, negated)`, wire `Action::{InsertColumnNotAnyClause, InsertCellNotEqualClause, CopyTableAsYaml, CopyColumnJsonArray}` and `CopyKind::{TableYaml, ColumnJsonArray}`, and add discovery, review, and reducer tests.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `results_column_not_any_cell_not_equal_table_yaml_and_column_json_array_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
