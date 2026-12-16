# Tasks: Query Plan ProjectSet, Recursive Union & WorkTable Scan Jumps + TOML Copy (`145`)

## Phase 1: Query Plan Predicates, TOML Export & Sidecar Unit Tests

- [x] T001 Implement `PlanNode::{is_project_set_node, is_recursive_union_node, is_worktable_scan_node}`, `PlanDocument::{project_set_node_paths, recursive_union_node_paths, worktable_scan_node_paths, render_toml}`, and `PlanView::jump_to_next_{project_set,recursive_union,worktable_scan}` in `src/query/plan.rs` and `src/app/plan.rs` (+ sidecar tests in `src/query/plan/tests.rs` and `src/app/plan/tests.rs`)

## Phase 2: TEA Actions, CopyKind, Keymap, Discovery, Review & Reducer

- [x] T002 Wire `Action::{PlanJumpProjectSet, PlanJumpRecursiveUnion, PlanJumpWorkTableScan, CopyPlanToml}` and `CopyKind::PlanToml` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T003 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `plan_project_set_recursive_union_worktable_jumps_and_toml_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
