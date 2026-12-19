# Implementation Plan: Live Session TID Scan, Async Append, GEQO & Statistics Target Controls (`129`)

1. Connection Planner GUC Types & Parsing (`src/connection/target.rs`, `src/connection/mod.rs`, `src/connection/target/tests.rs`):
   - Extend `SessionPlannerGuc` with `EnableTidscan`, `EnableAsyncAppend`, `Geqo`, and `DefaultStatisticsTarget` (`MIN_DEFAULT_STATISTICS_TARGET = 1`, `MAX_DEFAULT_STATISTICS_TARGET = 10_000`, `parse_default_statistics_target_input`) with sidecar unit tests.
2. TEA, Model, Keymap, Discovery, Connection Details & Reducer:
   - Wire `Action::{SetEnableTidscan, SetEnableAsyncAppend, SetGeqo, SetDefaultStatisticsTarget}`, `Model` fields, disconnect cleanup, **Connection details** rows, and prompt/confirm flow across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `live_session_tidscan_async_append_geqo_and_statistics_target_controls_round_trip_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
