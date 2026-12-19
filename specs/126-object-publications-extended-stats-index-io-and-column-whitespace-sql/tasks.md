# Tasks: Object Tree Publications, Extended Stats, Index I/O & Column Whitespace SQL (`126`)

**Input**: `specs/126-object-publications-extended-stats-index-io-and-column-whitespace-sql/{spec.md,plan.md}`

## Phase 1: Pure Object SQL Builders & Live PG Verification

- [x] T001 Implement `build_table_publications_sql`, `build_table_extended_stats_sql`, `build_table_index_io_sql`, and `build_column_whitespace_check_sql` in `src/query/object_sql.rs` (+ `src/query/object_sql/tests.rs`)
- [x] T002 Add `object_publications_extended_stats_index_io_and_column_whitespace_sql_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{ObjectTablePublications, ObjectTableExtendedStats, ObjectTableIndexIo, ObjectColumnWhitespaceCheck}` and `ObjectQuickSqlKind` variants across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T004 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
