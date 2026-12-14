# Tasks: Query Plan Merge Join, Materialize & Append Jumps + TSV Copy (`120`)

**Input**: `specs/120-plan-merge-join-materialize-append-jumps-and-tsv-copy/{spec.md,plan.md}`

## Phase 1: Pure Plan Semantics, TSV & Live PG Verification

- [x] T001 Retain memoize/cache and `Subplans Removed` facts in `DISPLAY_FACTS`, extract shared `node_flags`, add `PlanNode::{is_merge_join, is_materialize_node, is_append_node}` and `PlanDocument::{merge_join_paths, materialize_node_paths, append_node_paths, render_tsv}`, update `render_markdown`/`render_json`/`render_csv`, and expose `PlanView::jump_to_next_{merge_join,materialize,append}` in `src/query/plan.rs` and `src/app/plan.rs` (+ sidecar `tests.rs`)
- [x] T002 Add `plan_merge_join_materialize_append_jumps_and_tsv_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, OSC 52 Review & Reducer

- [x] T003 Wire `Action::{PlanJumpMergeJoin, PlanJumpMaterialize, PlanJumpAppend, CopyPlanTsv}` and `CopyKind::PlanTsv` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T004 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify` (3,162 tests across 56 suites against disposable PostgreSQL 18.7 plain TCP + TLS; Unix socket skipped locally), and `cargo --locked xtask security` (7 of 8 gates passed; `cargo-deny` skipped locally), then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
