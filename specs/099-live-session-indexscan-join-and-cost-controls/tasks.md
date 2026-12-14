# Tasks: Live Session Index Scan, Join, and Random Page Cost Controls (`099`)

**Input**: `specs/099-live-session-indexscan-join-and-cost-controls/{spec.md,plan.md}`

## Phase 1: Validators & Live PG Verification

- [x] T001 Add `MIN_RANDOM_PAGE_COST`, `MAX_RANDOM_PAGE_COST`, `parse_random_page_cost_input`, and `SessionPlannerGuc::{EnableIndexscan, EnableHashjoin, EnableNestloop, RandomPageCost}` in `src/connection/target.rs` (+ `mod.rs` and `tests.rs`)
- [x] T002 Add `interactive_session_indexscan_join_and_cost_controls_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, UI & Reducer

- [x] T003 Wire `Action::{SetEnableIndexscan, SetEnableHashjoin, SetEnableNestloop, SetRandomPageCost}`, `Model` fields, and `Connection details` rows across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T004 Add discovery, layout, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
