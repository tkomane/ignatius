# Implementation Plan: Live Session JIT and Planner Controls (`093`)

1. Pure validators (`src/connection/target.rs`, `src/connection/mod.rs`, `src/connection/target/tests.rs`): add `MAX_PARALLEL_WORKERS_PER_GATHER`, `SessionPlannerGuc`, `parse_pg_bool_guc_input`, `parse_parallel_workers_input`.
2. Postgres session & live test (`src/postgres/session.rs`, `tests/postgres_integration.rs`): add `Session::set_planner_guc` using `apply_session_guc_setting` and test against live PostgreSQL.
3. TEA, UI & runtime (`model.rs`, `message.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/{overlays,palette}.rs`, `update.rs`, `cli/interactive.rs`): add `session_jit`/`session_enable_seqscan`/`session_parallel_workers`, `Action::{SetSessionJit, SetEnableSeqscan, SetParallelWorkers}`, `NamePurpose::SetPlannerGuc`, `Effect::SetPlannerGuc`, `Message::PlannerGucUpdated`, generation gating, and async execution.
4. Verification & docs: focused unit/layout/discovery/reducer/live-PG tests, doc sync (zero em/en dashes), `cargo fmt --all`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
