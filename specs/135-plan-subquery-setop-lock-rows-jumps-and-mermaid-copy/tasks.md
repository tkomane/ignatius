# Tasks: Query Plan Subquery Scan, SetOp & LockRows Jumps + Mermaid Copy (`135`)

**Input**: `specs/135-plan-subquery-setop-lock-rows-jumps-and-mermaid-copy/{spec.md,plan.md}`

## Phase 1: Pure Query Plan Parsing, Predicates & Mermaid Export

- [x] T001 Retain `Command` in `DISPLAY_FACTS`, implement `PlanNode::{is_subquery_scan, is_setop_node, is_lock_rows_node}`, `PlanDocument::{subquery_scan_paths, setop_node_paths, lock_rows_paths, render_mermaid}`, and `PlanView::jump_to_next_{subquery_scan,setop,lock_rows}` in `src/query/plan.rs` and `src/app/plan.rs` (+ sidecar tests in `src/query/plan/tests.rs` and `src/app/plan/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery, Review & Reducer

- [x] T002 Wire `Action::{PlanJumpSubqueryScan, PlanJumpSetOp, PlanJumpLockRows, CopyPlanMermaid}` and `CopyKind::PlanMermaid` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`
- [x] T003 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `plan_subquery_setop_lock_rows_jumps_and_mermaid_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
