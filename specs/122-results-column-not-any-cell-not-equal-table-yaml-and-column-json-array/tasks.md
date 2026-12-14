# Tasks: Results Column <> ALL, Negated WHERE, Table YAML & Column JSON Array (`122`)

**Input**: `specs/122-results-column-not-any-cell-not-equal-table-yaml-and-column-json-array/{spec.md,plan.md}`

## Phase 1: Pure Copy/SQL Builders & Live PG Verification

- [x] T001 Implement `build_column_not_any_clause`, `build_not_where_clause`, `build_table_yaml`, and `build_column_json_array` in `src/query/copy_sql.rs` (+ `src/query/copy_sql/tests.rs`)
- [x] T002 Add `results_column_not_any_cell_not_equal_table_yaml_and_column_json_array_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, OSC 52 Review & Reducer

- [x] T003 Wire `Action::{InsertColumnNotAnyClause, InsertCellNotEqualClause, CopyTableAsYaml, CopyColumnJsonArray}`, `CopyKind::{TableYaml, ColumnJsonArray}`, `ColumnCollectionSqlKind::NotAnyClause`, and `insert_cell_where_predicate` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T004 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
