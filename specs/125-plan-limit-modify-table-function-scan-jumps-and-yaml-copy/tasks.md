# Tasks: Query Plan Limit, ModifyTable & Function Scan Jumps + YAML Copy (`125`)

**Input**: `specs/125-plan-limit-modify-table-function-scan-jumps-and-yaml-copy/{spec.md,plan.md}`

## Phase 1: Pure Query Plan & Live PG Verification

- [x] T001 Extend `DISPLAY_FACTS`, `PlanNode`, `PlanDocument::render_yaml`, and `PlanView::jump_to_next_{limit,modify_table,function_scan}` in `src/query/plan.rs` and `src/app/plan.rs` (+ sidecar `tests.rs`)
- [x] T002 Add `plan_limit_modify_table_function_scan_jumps_and_yaml_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, OSC 52 Review & Reducer

- [x] T003 Wire `Action::{PlanJumpLimit, PlanJumpModifyTable, PlanJumpFunctionScan, CopyPlanYaml}` and `CopyKind::PlanYaml` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T004 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
