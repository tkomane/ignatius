# Tasks: Query Plan Scan, Disk Spill, and Filter Jumps Plus Node Copy (`100`)

**Input**: `specs/100-plan-scan-spill-filter-jumps-and-node-copy/{spec.md,plan.md}`

## Phase 1: Pure Core & Plan Navigation

- [x] T001 Extend `DISPLAY_FACTS`, `PlanNode`, and `PlanDocument` (including `render_node_detail`) in `src/query/plan.rs` and unit tests in `src/query/plan/tests.rs`
- [x] T002 Add shared preorder jump helper, `jump_to_next_seq_scan`, `jump_to_next_disk_spill`, `jump_to_next_filter_discard`, and `selected_preorder_index` in `src/app/plan.rs` and `src/app/plan/tests.rs`

## Phase 2: TEA Actions, Keymap, Discovery, Review & Reducer

- [x] T003 Wire `Action::{PlanJumpSeqScan, PlanJumpDiskSpill, PlanJumpFilterDiscard, CopyPlanNode}` and `CopyKind::PlanNode` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T004 Add unit/contract tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Verification, Docs Sync & Release Gates

- [x] T005 Add `interactive_plan_scan_spill_filter_jumps_and_node_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T006 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T007 Run `cargo fmt --all`, focused tests, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
