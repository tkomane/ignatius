# Tasks: Live Session CPU Tuple, Parallel Setup/Tuple & JIT Above Cost Controls (`139`)

## Phase 1: ConnectionTarget Constants, Enum, Validators & Unit Tests

- [x] T001 Extend `SessionPlannerGuc` with `CpuTupleCost`, `ParallelSetupCost`, `ParallelTupleCost`, and `JitAboveCost`, add `MIN_*`/`MAX_*` bounds and `parse_*_input` validators, normalize `-0.0` to `"0"`, and re-export in `src/connection/mod.rs` (+ sidecar tests in `src/connection/target/tests.rs`)

## Phase 2: Model, Actions, Keymap, Discovery, Connection Details & Reducer

- [x] T002 Wire `Action::{SetCpuTupleCost, SetParallelSetupCost, SetParallelTupleCost, SetJitAboveCost}` and `Model::session_{cpu_tuple_cost,parallel_setup_cost,parallel_tuple_cost,jit_above_cost}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs`
- [x] T003 Add discovery, layout, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `live_session_cpu_tuple_parallel_costs_and_jit_above_cost_controls_round_trip_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
