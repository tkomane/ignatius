# Implementation Plan: Query Plan Subquery Scan, SetOp & LockRows Jumps + Mermaid Copy (`135`)

1. Pure Plan Parsing, Jumps & Mermaid (`src/query/plan.rs`, `src/app/plan.rs`, `src/query/plan/tests.rs`, `src/app/plan/tests.rs`):
   - Add `"Command"` to `DISPLAY_FACTS`, implement `PlanNode::{is_subquery_scan, is_setop_node, is_lock_rows_node}`, `PlanDocument::{subquery_scan_paths, setop_node_paths, lock_rows_paths, render_mermaid}`, and `PlanView::jump_to_next_{subquery_scan,setop,lock_rows}`, plus sidecar unit tests.
2. TEA, Keymap, Discovery, Review & Reducer:
   - Wire `Action::{PlanJumpSubqueryScan, PlanJumpSetOp, PlanJumpLockRows, CopyPlanMermaid}` and `CopyKind::PlanMermaid` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`, plus sidecar tests in `discovery/tests.rs`, `review/tests.rs`, and `update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `plan_subquery_setop_lock_rows_jumps_and_mermaid_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
