# Tasks: Live Session Materialize, Memoize, Incremental Sort & Join Collapse Controls (`114`)

**Input**: `specs/114-live-session-material-memoize-incremental-sort-and-join-collapse-controls/{spec.md,plan.md}`

## Phase 1: Pure Validators & Live PG Verification

- [x] T001 Add `MIN_JOIN_COLLAPSE_LIMIT` / `MAX_JOIN_COLLAPSE_LIMIT`, extract `parse_pg_uint_guc_input`, implement `parse_join_collapse_limit_input`, and extend `SessionPlannerGuc` in `src/connection/target.rs` and `src/connection/mod.rs` (+ `src/connection/target/tests.rs`)
- [x] T002 Add `session_material_memoize_incremental_sort_and_join_collapse_controls_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, UI & Reducer

- [x] T003 Wire `Action::{SetEnableMaterial, SetEnableMemoize, SetEnableIncrementalSort, SetJoinCollapseLimit}` and `Model` state/rows across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs`
- [x] T004 Add discovery, layout, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
