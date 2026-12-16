# Tasks: Live Session Plan Cache Mode, Constraint Exclusion, Parallel Leader Participation & Hash Mem Multiplier Controls (`134`)

**Input**: `specs/134-live-session-plan-cache-hash-mem-parallel-leader-and-constraint-exclusion-controls/{spec.md,plan.md}`

## Phase 1: Connection Planner GUC Types & Parsing

- [x] T001 Extend `SessionPlannerGuc` with `PlanCacheMode`, `ConstraintExclusion`, `ParallelLeaderParticipation`, and `HashMemMultiplier`, and add `MIN_HASH_MEM_MULTIPLIER`, `MAX_HASH_MEM_MULTIPLIER`, `parse_plan_cache_mode_input`, `parse_constraint_exclusion_input`, and `parse_hash_mem_multiplier_input` in `src/connection/target.rs` and `src/connection/mod.rs` (+ `src/connection/target/tests.rs`)

## Phase 2: TEA Actions, Model, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{SetPlanCacheMode, SetConstraintExclusion, SetParallelLeaderParticipation, SetHashMemMultiplier}`, `Model` session fields, disconnect cleanup, and **Connection details** rows across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, and `src/app/update.rs`
- [x] T003 Add discovery, layout, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `live_session_plan_cache_hash_mem_parallel_leader_and_constraint_exclusion_controls_round_trip_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
