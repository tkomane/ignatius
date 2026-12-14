# Tasks: Live Session Gather Merge, Parallel Hash, Partition Pruning & From Collapse Controls (`119`)

**Input**: `specs/119-live-session-gathermerge-parallel-hash-partition-pruning-and-from-collapse-controls/{spec.md,plan.md}`

## Phase 1: Pure Validators & Live PG Verification

- [x] T001 Add `MIN_FROM_COLLAPSE_LIMIT` / `MAX_FROM_COLLAPSE_LIMIT`, implement `parse_from_collapse_limit_input`, and extend `SessionPlannerGuc` in `src/connection/target.rs` and `src/connection/mod.rs` (+ `src/connection/target/tests.rs`)
- [x] T002 Add `session_gathermerge_parallel_hash_partition_pruning_and_from_collapse_controls_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, UI & Reducer

- [x] T003 Wire `Action::{SetEnableGathermerge, SetEnableParallelHash, SetEnablePartitionPruning, SetFromCollapseLimit}` and `Model` state/rows across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs`
- [x] T004 Add discovery, layout, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify` (3,158 tests across 56 suites against disposable PostgreSQL 18.7 plain TCP + TLS; Unix socket skipped locally), and `cargo --locked xtask security` (7 of 8 gates passed; `cargo-deny` skipped locally), then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
