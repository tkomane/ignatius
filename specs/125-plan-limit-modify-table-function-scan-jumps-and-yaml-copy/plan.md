# Implementation Plan: Query Plan Limit, ModifyTable & Function Scan Jumps + YAML Copy (`125`)

1. Pure Query Plan & View Navigation (`src/query/plan.rs`, `src/app/plan.rs`, sidecar `tests.rs`):
   - Retain `Conflict Resolution` and `Operation` in `DISPLAY_FACTS`, add `PlanNode::{is_limit_node, is_modify_table, is_function_scan}`, `PlanDocument::{limit_node_paths, modify_table_paths, function_scan_paths, render_yaml}`, update `node_flags`, `render_markdown`, and `render_json`, and expose `PlanView::jump_to_next_{limit,modify_table,function_scan}`.
2. TEA, Keymap, Discovery, OSC 52 Review & Reducer (`src/app/{message,model,discovery,update}.rs`, `src/ui/{keymap,review}.rs`):
   - Wire `Action::{PlanJumpLimit, PlanJumpModifyTable, PlanJumpFunctionScan, CopyPlanYaml}` and `CopyKind::PlanYaml` with opt-in OSC 52 review and generation staleness checks.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `plan_limit_modify_table_function_scan_jumps_and_yaml_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
