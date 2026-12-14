# Implementation Plan: Query Plan CTE, Bitmap & Aggregate Jumps + CSV Copy (`115`)

1. Pure Plan Predicates, Path Collectors, Counts & CSV Export (`src/query/plan.rs`, `src/app/plan.rs`):
   - Retain `"Exact Heap Blocks"` and `"Lossy Heap Blocks"` in `DISPLAY_FACTS`.
   - Implement `PlanNode::{is_cte_node, is_bitmap_scan, is_aggregate_node}`, `PlanDocument::{cte_node_paths, bitmap_scan_paths, aggregate_node_paths, render_csv}`, and update `PlanDocument::render_markdown` and `PlanDocument::render_json` counts.
   - Implement `PlanView::{jump_to_next_cte, jump_to_next_bitmap_scan, jump_to_next_aggregate}` in `src/app/plan.rs` with sidecar tests in `src/query/plan/tests.rs` and `src/app/plan/tests.rs`.
2. TEA, Keymap, Discovery, OSC 52 Copy Review & Reducer (`src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, `src/app/update.rs`):
   - Wire `Action::{PlanJumpCte, PlanJumpBitmapScan, PlanJumpAggregate, CopyPlanCsv}` and `CopyKind::PlanCsv` with sidecar tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `plan_cte_bitmap_aggregate_jumps_and_csv_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
