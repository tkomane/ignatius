# Tasks: Query Plan Index-Only Scan, Gather & Merge Append Jumps + ASCII Copy (`160`)

## Phase 1: Plan Predicates, Facts, Jumps & ASCII Copy

- [x] T001 Retain `Heap Fetches` and `Single Copy` in `DISPLAY_FACTS` and implement `PlanNode::{is_index_only_scan, is_gather_node, is_merge_append_node}`, `PlanDocument::{index_only_scan_paths, gather_paths, merge_append_paths, render_ascii}`, `count_metrics`, and `node_flags` in `src/query/plan.rs` (+ unit tests in `src/query/plan/tests.rs`)
- [x] T002 Implement `PlanView::jump_to_next_{index_only_scan, gather, merge_append}` in `src/app/plan.rs` (+ unit tests in `src/app/plan/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery, Review & Reducer

- [x] T003 Wire `Action::{PlanJumpIndexOnlyScan, PlanJumpGather, PlanJumpMergeAppend, CopyPlanAscii}` and `CopyKind::PlanAscii` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`
- [x] T004 Add discovery (`src/app/discovery/tests.rs`), review (`src/ui/review/tests.rs`), and reducer (`src/app/update/tests.rs`) tests

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T005 Add `plan_index_only_scan_gather_merge_append_jumps_and_ascii_copy_work_against_live_postgresql` in `tests/postgres_integration.rs` and verify against live PostgreSQL 18.7
- [x] T006 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T007 Run `cargo fmt --all`, focused suites, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`
