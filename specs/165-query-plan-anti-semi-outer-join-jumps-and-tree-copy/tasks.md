# Tasks: Query Plan Anti Join, Semi Join & Outer Join Jumps + Tree Copy (`165`)

## Phase 1: Plan Predicates, Facts, Jumps & Tree Copy

- [x] T001 Retain `Join Type` in `DISPLAY_FACTS` and implement `PlanNode::{is_anti_join, is_semi_join, is_outer_join}`, `PlanDocument::{anti_join_paths, semi_join_paths, outer_join_paths, render_tree}`, `count_metrics`, and `node_flags` in `src/query/plan.rs` (+ unit tests in `src/query/plan/tests.rs`: `23 passed`)
- [x] T002 Implement `PlanView::jump_to_next_{anti_join, semi_join, outer_join}` in `src/app/plan.rs` (+ unit tests in `src/app/plan/tests.rs`: `19 passed`)

## Phase 2: TEA Actions, Keymap, Discovery, Review & Reducer

- [x] T003 Wire `Action::{PlanJumpAntiJoin, PlanJumpSemiJoin, PlanJumpOuterJoin, CopyPlanTree}` and `CopyKind::PlanTree` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`
- [x] T004 Add discovery (`src/app/discovery/tests.rs`: `36 passed`), keymap (`38 passed`), review (`src/ui/review/tests.rs`: `12 passed`), and reducer (`src/app/update/tests.rs`: `1 passed`) tests

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T005 Add `plan_anti_semi_outer_join_jumps_and_tree_copy_work_against_live_postgresql` in `tests/postgres_integration.rs` and verify against live PostgreSQL 18.7 (`1 passed; 0 failed`)
- [x] T006 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T007 Run `cargo fmt --all -- --check`, focused suites, `documentation_matches_the_build` (`26 passed`), `workflow_contract` (`24 passed`), `cargo --locked xtask verify` (`3,307` non-doc tests across `55` suites + `0` doc-tests in `1` suite; Unix socket skipped), and `cargo --locked xtask security` (`7/8` passed; `cargo-deny` skipped)
