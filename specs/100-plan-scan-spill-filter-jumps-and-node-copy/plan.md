# Implementation Plan: Query Plan Scan, Disk Spill, and Filter Jumps Plus Node Copy (`100`)

1. Pure plan model & local navigation (`src/query/plan.rs`, `src/app/plan.rs`, sidecar `tests.rs`):
   - Add `"Hash Batches"`, `"Sort Method"`, `"Sort Space Type"`, and `"Sort Space Used"` to `DISPLAY_FACTS`.
   - Add `PlanNode::{is_seq_scan, has_disk_spill, filter_removed_rows, has_filter_discards}` and `PlanDocument::{matching_paths, seq_scan_paths, disk_spill_paths, filter_discard_paths, render_node_detail}`.
   - Add `PlanView::{jump_to_next_in, jump_to_next_seq_scan, jump_to_next_disk_spill, jump_to_next_filter_discard, selected_preorder_index}`.
2. TEA actions, keymap, discovery, OSC 52 review, and reducer:
   - Wire `Action::{PlanJumpSeqScan, PlanJumpDiskSpill, PlanJumpFilterDiscard, CopyPlanNode}` and `CopyKind::PlanNode` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, `src/app/update.rs`, plus sidecar tests.
3. Live PostgreSQL integration & docs sync:
   - Add `interactive_plan_scan_spill_filter_jumps_and_node_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
