# Implementation Plan: Live Session Parallel Append, Partitionwise & GEQO Threshold Controls (`124`)

1. Planner GUC Validation & Exports (`src/connection/target.rs`, `src/connection/mod.rs`, `src/connection/target/tests.rs`):
   - Extend `SessionPlannerGuc` with `EnableParallelAppend`, `EnablePartitionwiseJoin`, `EnablePartitionwiseAggregate`, and `GeqoThreshold` (`MIN_GEQO_THRESHOLD = 2`, `MAX_GEQO_THRESHOLD = 1000`, `parse_geqo_threshold_input`).
2. TEA, Keymap, Discovery, Overlay & Reducer (`src/app/{message,model,discovery,update}.rs`, `src/ui/{keymap,widgets/palette}.rs`):
   - Add `Action::{SetEnableParallelAppend, SetEnablePartitionwiseJoin, SetEnablePartitionwiseAggregate, SetGeqoThreshold}`, `Model` session fields + disconnect cleanup, **Connection details** rows (`overlay_box` max height `62`, viewport height `64`), and discovery, layout, and reducer tests.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `live_session_parallel_append_partitionwise_and_geqo_threshold_controls_round_trip_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
