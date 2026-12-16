# Tasks: Query Plan Memoize, Incremental Sort & SubPlan Jumps + HTML Copy (`155`)

## Phase 1: Plan Predicates, Jumps & HTML Renderer

- [x] T001 Implement `DISPLAY_FACTS` additions, `is_memoize_node`, `is_incremental_sort_node`, `is_subplan_node`, path helpers, summary counts, `node_flags`, and `render_html` in `src/query/plan.rs` (+ `src/app/plan.rs` jump helpers and sidecar unit tests)

## Phase 2: TEA Actions, Keymap, Discovery, Review & Reducer

- [x] T002 Wire `Action::{PlanJumpMemoize, PlanJumpIncrementalSort, PlanJumpSubplan, CopyPlanHtml}` and `CopyKind::PlanHtml` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T003 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `plan_memoize_incremental_sort_subplan_jumps_and_html_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
