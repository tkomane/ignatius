# Implementation Plan: Live Session Gather Merge, Parallel Hash, Partition Pruning & From Collapse Controls (`119`)

1. Pure validators & `SessionPlannerGuc` extension (`src/connection/target.rs`, `src/connection/mod.rs`, `src/connection/target/tests.rs`):
   - Add `MIN_FROM_COLLAPSE_LIMIT` / `MAX_FROM_COLLAPSE_LIMIT`, implement `parse_from_collapse_limit_input`, and add `SessionPlannerGuc::{EnableGathermerge, EnableParallelHash, EnablePartitionPruning, FromCollapseLimit}`.
2. TEA, Keymap, Discovery, UI & Reducer (`src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, `src/app/update.rs`):
   - Wire `Action::{SetEnableGathermerge, SetEnableParallelHash, SetEnablePartitionPruning, SetFromCollapseLimit}` and `Model` session fields/rows (`overlay_box` height `58`, layout viewport height `60`), plus sidecar tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `session_gathermerge_parallel_hash_partition_pruning_and_from_collapse_controls_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PostgreSQL integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
