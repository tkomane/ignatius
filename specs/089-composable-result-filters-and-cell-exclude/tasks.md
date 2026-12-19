# Tasks: Composable Result Filters, Cell Exclude, and Column NULL Filters (`089`)

**Input**: `specs/089-composable-result-filters-and-cell-exclude/{spec.md,plan.md}`

## Phase 1: Pure Filter Operators & Composition Helpers

- [x] T001 Extend `ColumnFilterOp` (`StartsWith`, `EndsWith`, `IsEmpty`, `IsNotEmpty`, `NumericRange`) and add `build_cell_exclude_expression`, `build_column_null_expression`, and `append_filter_term` in `src/app/result_filter.rs` (+ sidecar `src/app/result_filter/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{ExcludeBySelectedCell, FilterColumnNull, FilterColumnNotNull, ClearResultFilter}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T003 Add unit, discovery, and reducer tests in `src/app/result_filter/tests.rs`, `src/app/discovery/tests.rs`, and `src/app/update/tests.rs`
- [x] T004 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `CHANGELOG.md`, `README.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T005 Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
