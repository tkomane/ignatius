# Tasks: Object Tree Controls, Duplicates, Locks, and Index SQL (`098`)

**Input**: `specs/098-object-tree-controls-duplicates-locks-and-index-sql/{spec.md,plan.md}`

## Phase 1: Pure Core Builders & Live PG Verification

- [x] T001 Add `has_expanded_nodes`, `collapse_all`, and `clear_filter` in `src/app/tree.rs` (+ sidecar `src/app/tree/tests.rs`)
- [x] T002 Add `build_column_duplicates_sql`, `build_table_locks_sql`, and `build_create_index_template_sql` in `src/query/object_sql.rs` (+ sidecar `src/query/object_sql/tests.rs`)
- [x] T003 Add `object_duplicates_locks_and_create_index_sql_execute_cleanly_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T004 Wire `Action::{ObjectCollapseAll, ClearObjectFilter, ObjectColumnDuplicates, ObjectTableLocks, ObjectCreateIndexTemplate}` across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T005 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`
- [x] T006 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T007 Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
