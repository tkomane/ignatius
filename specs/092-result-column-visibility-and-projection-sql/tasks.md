# Tasks: Result Column Visibility and Projection SQL (`092`)

**Input**: `specs/092-result-column-visibility-and-projection-sql/{spec.md,plan.md}`

## Phase 1: Pure Core Grid State & Projection Builders

- [x] T001 Add `GridCommand::{HideSelected, ShowAllColumns}` and `ResultGridState::show_all_columns` in `src/app/grid.rs` (+ sidecar `src/app/grid/tests.rs`)
- [x] T002 Add `build_quoted_column_name` and `build_quoted_column_list` in `src/query/copy_sql.rs` (+ sidecar `src/query/copy_sql/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{HideResultColumn, ShowAllResultColumns, InsertResultColumnName, InsertVisibleColumnList}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, `grid_control_entries`, and `update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T004 Add unit, discovery, and reducer tests in `src/app/grid/tests.rs`, `src/query/copy_sql/tests.rs`, `src/app/discovery/tests.rs`, and `src/app/update/tests.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
