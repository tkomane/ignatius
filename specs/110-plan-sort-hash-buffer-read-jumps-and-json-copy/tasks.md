# Tasks: Query Plan Sort, Hash & Buffer Read Jumps + JSON Copy (`110`)

**Input**: `specs/110-plan-sort-hash-buffer-read-jumps-and-json-copy/{spec.md,plan.md}`

## Phase 1: Pure Predicates, Path Collectors, Plan Jumps & JSON Export

- [x] T001 Retain `Local Read Blocks` and `Shared Read Blocks`, implement `PlanNode::{is_sort_node, is_hash_node, has_buffer_reads}` and `PlanDocument::{sort_node_paths, hash_node_paths, buffer_read_paths, render_json}`, and add `PlanView::{jump_to_next_sort, jump_to_next_hash, jump_to_next_buffer_read}` in `src/query/plan.rs` and `src/app/plan.rs` (+ sidecar `tests.rs`)
- [x] T002 Add `plan_sort_hash_buffer_read_jumps_and_json_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, OSC 52 Review & Reducer

- [x] T003 Wire `Action::{PlanJumpSort, PlanJumpHash, PlanJumpBufferRead, CopyPlanJson}` and `CopyKind::PlanJson` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T004 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
