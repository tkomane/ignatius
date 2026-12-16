# Implementation Plan: Live Session Plan Cache Mode, Constraint Exclusion, Parallel Leader Participation & Hash Mem Multiplier Controls (`134`)

1. Connection Planner GUC Types & Parsing (`src/connection/target.rs`, `src/connection/mod.rs`, `src/connection/target/tests.rs`):
   - Extend `SessionPlannerGuc` with `PlanCacheMode`, `ConstraintExclusion`, `ParallelLeaderParticipation`, and `HashMemMultiplier` (`MIN_HASH_MEM_MULTIPLIER = 1.0`, `MAX_HASH_MEM_MULTIPLIER = 1000.0`, `parse_plan_cache_mode_input`, `parse_constraint_exclusion_input`, `parse_hash_mem_multiplier_input`) with sidecar unit tests.
2. TEA, Model, Keymap, Discovery, Connection Details & Reducer:
   - Wire `Action::{SetPlanCacheMode, SetConstraintExclusion, SetParallelLeaderParticipation, SetHashMemMultiplier}`, `Model` fields, disconnect cleanup, **Connection details** rows, and prompt/confirm flow across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `live_session_plan_cache_hash_mem_parallel_leader_and_constraint_exclusion_controls_round_trip_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
