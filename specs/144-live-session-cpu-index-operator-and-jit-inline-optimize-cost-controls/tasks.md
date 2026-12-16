# Tasks: Live Session CPU Index Tuple Cost, CPU Operator Cost, JIT Inline & JIT Optimize Cost Controls (`144`)

**Input**: `specs/144-live-session-cpu-index-operator-and-jit-inline-optimize-cost-controls/{spec.md,plan.md}`

## Phase 1: Planner GUC Enum & Validators

- [x] T001 Extend `SessionPlannerGuc` with `CpuIndexTupleCost`, `CpuOperatorCost`, `JitInlineAboveCost`, and `JitOptimizeAboveCost` plus bounds/validators in `src/connection/target.rs` and re-export in `src/connection/mod.rs` (+ sidecar unit tests in `src/connection/target/tests.rs`)

## Phase 2: TEA Actions, Model, Keymap, Discovery, UI & Reducer

- [x] T002 Wire `Action::{SetCpuIndexTupleCost, SetCpuOperatorCost, SetJitInlineAboveCost, SetJitOptimizeAboveCost}`, `Model` fields/disconnect cleanup, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, and `src/app/update.rs`
- [x] T003 Update/add discovery, layout, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `live_session_cpu_index_operator_and_jit_inline_optimize_cost_controls_round_trip_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
