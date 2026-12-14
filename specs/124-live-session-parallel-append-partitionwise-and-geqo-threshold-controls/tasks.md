# Tasks: Live Session Parallel Append, Partitionwise & GEQO Threshold Controls (`124`)

**Input**: `specs/124-live-session-parallel-append-partitionwise-and-geqo-threshold-controls/{spec.md,plan.md}`

## Phase 1: Connection Target GUC Validation & Live PG Verification

- [x] T001 Extend `SessionPlannerGuc` with `EnableParallelAppend`, `EnablePartitionwiseJoin`, `EnablePartitionwiseAggregate`, and `GeqoThreshold` plus `MIN_GEQO_THRESHOLD`, `MAX_GEQO_THRESHOLD`, and `parse_geqo_threshold_input` in `src/connection/target.rs` and `src/connection/mod.rs` (+ `src/connection/target/tests.rs`)
- [x] T002 Add `live_session_parallel_append_partitionwise_and_geqo_threshold_controls_round_trip_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Model, Keymap, Discovery, Overlay & Reducer

- [x] T003 Wire `Action::{SetEnableParallelAppend, SetEnablePartitionwiseJoin, SetEnablePartitionwiseAggregate, SetGeqoThreshold}`, `Model` fields, **Connection details** rows, and disconnect cleanup across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs`
- [x] T004 Add discovery, layout, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
