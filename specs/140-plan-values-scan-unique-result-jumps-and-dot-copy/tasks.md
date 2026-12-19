# Tasks: Query Plan Values Scan, Unique & Result Jumps + Graphviz DOT Copy (`140`)

## Phase 1: Query Plan Predicates, DOT Export & Sidecar Unit Tests

- [x] T001 Retain `One-Time Filter` in `DISPLAY_FACTS`, implement `PlanNode::{is_values_scan, is_unique_node, is_result_node}`, `PlanDocument::{values_scan_paths, unique_node_paths, result_node_paths, render_dot}`, markdown/json summary counts, and `PlanView::jump_to_next_{values_scan,unique,result}` in `src/query/plan.rs` and `src/app/plan.rs` (+ sidecar tests in `src/query/plan/tests.rs` and `src/app/plan/tests.rs`)

## Phase 2: TEA Actions, CopyKind, Keymap, Discovery, Review & Reducer

- [x] T002 Wire `Action::{PlanJumpValuesScan, PlanJumpUnique, PlanJumpResult, CopyPlanDot}` and `CopyKind::PlanDot` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T003 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `plan_values_scan_unique_result_jumps_and_dot_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
