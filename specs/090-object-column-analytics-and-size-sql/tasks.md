# Tasks: Object Tree Latest-Rows, Column Distribution/Distinct, and Relation-Size SQL Builders (`090`)

**Input**: `specs/090-object-column-analytics-and-size-sql/{spec.md,plan.md}`

## Phase 1: Pure Tree & Object SQL Builders

- [x] T001 Add `ObjectTree::selected_column_with_parent` in `src/app/tree.rs` (+ sidecar `src/app/tree/tests.rs`)
- [x] T002 Add `is_sized_relation`, `build_select_latest_sql`, `build_column_distribution_sql`, `build_column_distinct_sql`, and `build_relation_size_sql` in `src/query/object_sql.rs` (+ sidecar `src/query/object_sql/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{ObjectSelectLatest, ObjectColumnDistribution, ObjectColumnDistinct, ObjectTableSize}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T004 Add unit, discovery, and reducer tests in `src/app/tree/tests.rs`, `src/query/object_sql/tests.rs`, `src/app/discovery/tests.rs`, and `src/app/update/tests.rs`
- [x] T005 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `CHANGELOG.md`, `README.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
