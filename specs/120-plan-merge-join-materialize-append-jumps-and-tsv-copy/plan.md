# Implementation Plan: Query Plan Merge Join, Materialize & Append Jumps + TSV Copy (`120`)

1. Pure Plan Predicates, Facts, TSV & Jumps (`src/query/plan.rs`, `src/app/plan.rs`, sidecar `tests.rs`):
   - Retain `Cache Evictions`, `Cache Hits`, `Cache Key`, `Cache Misses`, `Cache Mode`, and `Subplans Removed` in `DISPLAY_FACTS`.
   - Extract shared `node_flags` helper, add `PlanNode::{is_merge_join, is_materialize_node, is_append_node}`, `PlanDocument::{merge_join_paths, materialize_node_paths, append_node_paths, render_tsv}`, update `render_markdown`, `render_json`, and `render_csv`, and add `PlanView::jump_to_next_{merge_join,materialize,append}`.
2. TEA, Keymap, Discovery, OSC 52 Review & Reducer (`src/app/`, `src/ui/`):
   - Wire `Action::{PlanJumpMergeJoin, PlanJumpMaterialize, PlanJumpAppend, CopyPlanTsv}` and `CopyKind::PlanTsv` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `plan_merge_join_materialize_append_jumps_and_tsv_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PostgreSQL integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
