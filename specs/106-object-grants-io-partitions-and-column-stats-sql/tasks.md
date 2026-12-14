# Tasks: Object Tree Grants, I/O Stats, Partitions, and Column Planner Stats SQL (`106`)

**Input**: `specs/106-object-grants-io-partitions-and-column-stats-sql/{spec.md,plan.md}`

## Phase 1: Pure Object SQL Builders & Unit Tests

- [x] T001 Add `build_table_grants_sql`, `build_table_io_stats_sql`, `build_table_partitions_sql`, and `build_column_stats_sql` in `src/query/object_sql.rs` (+ `src/query/object_sql/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{ObjectTableGrants, ObjectTableIoStats, ObjectTablePartitions, ObjectColumnStats}` and `ObjectQuickSqlKind::{TableGrants, TableIoStats, TablePartitions, ColumnStats}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T003 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `object_grants_io_partitions_and_column_stats_sql_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
