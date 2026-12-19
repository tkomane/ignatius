# Tasks: Query Plan CTE, Bitmap & Aggregate Jumps + CSV Copy (`115`)

**Input**: `specs/115-plan-cte-bitmap-aggregate-jumps-and-csv-copy/{spec.md,plan.md}`

## Phase 1: Pure Plan Analysis & Live PG Verification

- [x] T001 Add `Exact Heap Blocks`/`Lossy Heap Blocks` facts, `PlanNode::{is_cte_node, is_bitmap_scan, is_aggregate_node}`, `PlanDocument::{cte_node_paths, bitmap_scan_paths, aggregate_node_paths, render_csv}`, `render_markdown`/`render_json` counts, and `PlanView::jump_to_next_{cte,bitmap_scan,aggregate}` (`src/query/plan.rs`, `src/app/plan.rs`, sidecar `tests.rs`)
- [x] T002 Add `plan_cte_bitmap_aggregate_jumps_and_csv_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, OSC 52 Review & Reducer

- [x] T003 Wire `Action::{PlanJumpCte, PlanJumpBitmapScan, PlanJumpAggregate, CopyPlanCsv}` and `CopyKind::PlanCsv` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T004 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
