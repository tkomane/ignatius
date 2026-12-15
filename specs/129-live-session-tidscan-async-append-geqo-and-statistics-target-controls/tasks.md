# Tasks: Live Session TID Scan, Async Append, GEQO & Statistics Target Controls (`129`)

**Input**: `specs/129-live-session-tidscan-async-append-geqo-and-statistics-target-controls/{spec.md,plan.md}`

## Phase 1: Connection Planner GUCs & Live PG Verification

- [x] T001 Extend `SessionPlannerGuc` and re-export `MIN_DEFAULT_STATISTICS_TARGET`, `MAX_DEFAULT_STATISTICS_TARGET`, and `parse_default_statistics_target_input` in `src/connection/target.rs` and `src/connection/mod.rs` (+ `src/connection/target/tests.rs`)
- [x] T002 Add `live_session_tidscan_async_append_geqo_and_statistics_target_controls_round_trip_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Model, Keymap, Discovery, Connection Details & Reducer

- [x] T003 Wire `Action::{SetEnableTidscan, SetEnableAsyncAppend, SetGeqo, SetDefaultStatisticsTarget}`, `Model` fields, **Connection details** rows, and disconnect cleanup across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs`
- [x] T004 Add discovery, layout, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
