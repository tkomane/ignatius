# Implementation Plan: Query Plan Sort, Hash & Buffer Read Jumps + JSON Copy (`110`)

1. Pure Plan Predicates, Path Collectors, Markdown Summary Counts & JSON Export (`src/query/plan.rs`, `src/app/plan.rs`):
   - Retain `"Local Read Blocks"` and `"Shared Read Blocks"` in `DISPLAY_FACTS`.
   - Implement `PlanNode::{is_sort_node, is_hash_node, has_buffer_reads}`, `PlanDocument::{sort_node_paths, hash_node_paths, buffer_read_paths, render_json}`, and update `PlanDocument::render_markdown` summary diagnostics.
   - Implement `PlanView::{jump_to_next_sort, jump_to_next_hash, jump_to_next_buffer_read}` in `src/app/plan.rs` with sidecar unit tests in `src/query/plan/tests.rs` and `src/app/plan/tests.rs`.
2. TEA, Keymap, Discovery, OSC 52 Copy Review & Reducer:
   - Wire `Action::{PlanJumpSort, PlanJumpHash, PlanJumpBufferRead, CopyPlanJson}` and `CopyKind::PlanJson` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `plan_sort_hash_buffer_read_jumps_and_json_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
