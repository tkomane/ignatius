# Tasks: Live Session Index-Only Scan, Sort, Hash Agg, and Sequential Cost Controls (`109`)

**Input**: `specs/109-live-session-indexonlyscan-sort-hashagg-and-seq-cost-controls/{spec.md,plan.md}`

## Phase 1: Pure Validators & Live PG Verification

- [x] T001 Add cost bounds/shared helper/parser and `SessionPlannerGuc::{EnableIndexonlyscan, EnableSort, EnableHashagg, SeqPageCost}` in `src/connection/target.rs` (+ `mod.rs`, `src/postgres/session.rs`, and `src/connection/target/tests.rs`)
- [x] T002 Add `session_indexonlyscan_sort_hashagg_and_seq_cost_controls_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, UI & Reducer

- [x] T003 Wire `Action::{SetEnableIndexonlyscan, SetEnableSort, SetEnableHashagg, SetSeqPageCost}`, `Model` fields, and `Connection details` rows across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs`
- [x] T004 Add discovery, layout, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
