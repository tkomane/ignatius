# Implementation Plan: Live Session Materialize, Memoize, Incremental Sort & Join Collapse Controls (`114`)

1. Pure validators & `SessionPlannerGuc` extension (`src/connection/target.rs`, `src/connection/mod.rs`, `src/connection/target/tests.rs`):
   - Add `MIN_JOIN_COLLAPSE_LIMIT` / `MAX_JOIN_COLLAPSE_LIMIT`, extract shared `parse_pg_uint_guc_input`, refactor `parse_parallel_workers_input`, implement `parse_join_collapse_limit_input`, and add `SessionPlannerGuc::{EnableMaterial, EnableMemoize, EnableIncrementalSort, JoinCollapseLimit}`.
2. TEA, Keymap, Discovery, UI & Reducer (`src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, `src/app/update.rs`):
   - Wire `Action::{SetEnableMaterial, SetEnableMemoize, SetEnableIncrementalSort, SetJoinCollapseLimit}` and `Model` session fields/rows (`overlay_box` height `54`, layout viewport height `56`), plus sidecar tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `session_material_memoize_incremental_sort_and_join_collapse_controls_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PostgreSQL integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
