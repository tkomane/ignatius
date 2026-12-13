# Tasks: Query Plan Hotspot/Mismatch Navigation and Summary Copy (`094`)

**Input**: `specs/094-query-plan-navigation-and-summary-copy/{spec.md,plan.md}`

## Phase 1: Pure Query Plan & PlanView Methods

- [x] T001 Add `PlanDocument::{estimate_mismatch_paths, render_summary}` in `src/query/plan.rs` (+ sidecar `src/query/plan/tests.rs`)
- [x] T002 Add `PlanView::{jump_to_hotspot, jump_to_next_mismatch, expand_all, collapse_all}` in `src/app/plan.rs` (+ sidecar `src/app/plan/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery, Review & Reducer

- [x] T003 Wire `CopyKind::PlanSummary` and `Action::{PlanJumpHotspot, PlanJumpEstimateMismatch, PlanExpandAll, PlanCollapseAll, CopyPlanSummary}` across `model.rs`, `message.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T004 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
