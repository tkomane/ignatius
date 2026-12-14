# Tasks: Query Plan Nested Loop, Index Scan, Parallel Jumps, and Markdown Copy (`105`)

**Input**: `specs/105-plan-nested-loop-index-parallel-jumps-and-markdown-copy/{spec.md,plan.md}`

## Phase 1: Pure Predicates, Markdown Renderer & PlanView Navigation

- [x] T001 Add `PlanNode::{is_nested_loop, is_index_scan, is_parallel_node}` and `PlanDocument::{nested_loop_paths, index_scan_paths, parallel_node_paths, render_markdown}` in `src/query/plan.rs` (+ `src/query/plan/tests.rs`)
- [x] T002 Add `PlanView::{jump_to_next_nested_loop, jump_to_next_index_scan, jump_to_next_parallel}` in `src/app/plan.rs` (+ `src/app/plan/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery, Review & Reducer

- [x] T003 Wire `Action::{PlanJumpNestedLoop, PlanJumpIndexScan, PlanJumpParallel, CopyPlanMarkdown}` and `CopyKind::PlanMarkdown` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T004 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T005 Add `interactive_plan_nested_loop_index_parallel_jumps_and_markdown_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T006 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T007 Run `cargo fmt --all`, focused tests, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
