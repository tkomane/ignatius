# Tasks: Object Tree Exclusion Constraints, Generated Columns, Partial Indexes & Column Prefix Distribution SQL (`166`)

## Phase 1: Object SQL Builders & Unit Tests

- [x] T001 Implement `build_table_exclusion_constraints_sql`, `build_table_generated_columns_sql`, `build_table_partial_indexes_sql`, and `build_column_prefix_distribution_sql` in `src/query/object_sql.rs` (+ unit tests in `src/query/object_sql/tests.rs`: `33 passed`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{ObjectTableExclusionConstraints, ObjectTableGeneratedColumns, ObjectTablePartialIndexes, ObjectColumnPrefixDistribution}` and `ObjectQuickSqlKind::{TableExclusionConstraints, TableGeneratedColumns, TablePartialIndexes, ColumnPrefixDistribution}` across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`
- [x] T003 Add discovery (`src/app/discovery/tests.rs`: `36 passed`), keymap (`38 passed`), and reducer (`src/app/update/tests.rs`: `1 passed`) tests

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `object_exclusion_constraints_generated_columns_partial_indexes_and_column_prefix_distribution_execute_against_live_postgresql` in `tests/postgres_integration.rs` (`1 passed; 0 failed` on live PG 18.7, `JobId(10159)..=JobId(10162)`)
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all -- --check`, focused suites, `documentation_matches_the_build` (`26 passed`), `workflow_contract` (`24 passed`), `cargo --locked xtask verify` (`3,310` non-doc tests across `55` suites + `0` doc-tests in `1` suite; Unix socket skipped), and `cargo --locked xtask security` (`7/8` passed; `cargo-deny` skipped)
