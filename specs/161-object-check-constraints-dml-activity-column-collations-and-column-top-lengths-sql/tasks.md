# Tasks: Object Tree Check Constraints, DML Activity, Column Collations & Column Top Lengths SQL (`161`)

## Phase 1: Object SQL Builders & Unit Tests

- [x] T001 Implement `build_table_check_constraints_sql`, `build_table_dml_activity_sql`, `build_table_column_collations_sql`, and `build_column_top_lengths_sql` in `src/query/object_sql.rs` (+ unit tests in `src/query/object_sql/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{ObjectTableCheckConstraints, ObjectTableDmlActivity, ObjectTableColumnCollations, ObjectColumnTopLengths}` and `ObjectQuickSqlKind::{TableCheckConstraints, TableDmlActivity, TableColumnCollations, ColumnTopLengths}` across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`
- [x] T003 Add discovery (`src/app/discovery/tests.rs`) and reducer (`src/app/update/tests.rs`) tests

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `object_check_constraints_dml_activity_column_collations_and_column_top_lengths_execute_against_live_postgresql` in `tests/postgres_integration.rs` and verify against live PostgreSQL 18.7
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`
