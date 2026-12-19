# Implementation Plan: Query Plan TID Scan, Window & Multi-Loop Jumps + NDJSON Copy (`130`)

1. Pure Query Plan & View Navigation (`src/query/plan.rs`, `src/app/plan.rs`, sidecar `tests.rs`):
   - Retain `Run Condition` and `TID Cond` in `DISPLAY_FACTS`, add `PlanNode::{is_tid_scan, is_window_node, has_multi_loop}`, `PlanDocument::{tid_scan_paths, window_node_paths, multi_loop_paths, render_ndjson}`, update `append_node_json`, `node_flags`, `render_markdown`, and `render_json`, and expose `PlanView::jump_to_next_{tid_scan,window,multi_loop}`.
2. TEA, Keymap, Discovery, OSC 52 Review & Reducer (`src/app/{message,model,discovery,update}.rs`, `src/ui/{keymap,review}.rs`):
   - Wire `Action::{PlanJumpTidScan, PlanJumpWindow, PlanJumpMultiLoop, CopyPlanNdjson}` and `CopyKind::PlanNdjson` with opt-in OSC 52 review and generation staleness checks.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `plan_tid_scan_window_multi_loop_jumps_and_ndjson_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
