# Tasks: Object Tree Invalid Indexes, HOT Updates, Column Storage & Column Non-ASCII SQL (`151`)

## Phase 1: Object SQL Builders & Sidecar Unit Tests

- [x] T001 Implement `build_table_invalid_indexes_sql`, `build_table_hot_updates_sql`, `build_table_column_storage_sql`, and `build_column_non_ascii_sql` in `src/query/object_sql.rs` (+ unit tests in `src/query/object_sql/tests.rs`: `30 passed`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{ObjectTableInvalidIndexes, ObjectTableHotUpdates, ObjectTableColumnStorage, ObjectColumnNonAscii}` and `ObjectQuickSqlKind` variants across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T003 Add discovery (`36 passed`), keymap (`38 passed`), and reducer (`object_invalid_indexes_hot_updates_column_storage_and_column_non_ascii_work_cleanly`: `1 passed`) tests in `src/app/discovery/tests.rs`, `src/ui/keymap/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `object_invalid_indexes_hot_updates_column_storage_and_column_non_ascii_sql_execute_against_live_postgresql` in `tests/postgres_integration.rs` (live PostgreSQL 18.7: `1 passed; 0 failed`)
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build` (`26 passed`), `workflow_contract` (`24 passed`), `cargo --locked xtask verify` (`3,262` tests across `55` executed non-doc suites plus `0` doc-tests in `1` doc-test suite; Unix socket skipped), and `cargo --locked xtask security` (`7/8` passed; `cargo-deny` skipped)
