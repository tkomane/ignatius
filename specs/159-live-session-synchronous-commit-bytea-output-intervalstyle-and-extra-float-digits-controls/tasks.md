# Tasks: Live Session Synchronous Commit, Bytea Output, IntervalStyle & Extra Float Digits Controls (`159`)

## Phase 1: GUC Bounds & Target Parsers

- [x] T001 Implement `MIN_EXTRA_FLOAT_DIGITS`, `MAX_EXTRA_FLOAT_DIGITS`, `SessionPlannerGuc::{SynchronousCommit, ByteaOutput, IntervalStyle, ExtraFloatDigits}`, and parsers in `src/connection/target.rs` and `src/connection/mod.rs` (+ unit tests in `src/connection/target/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery, Layout & Reducer

- [x] T002 Wire `Action::{SetSynchronousCommit, SetByteaOutput, SetIntervalStyle, SetExtraFloatDigits}` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, and `src/app/update.rs`
- [x] T003 Add discovery (`src/app/discovery/tests.rs`), layout (`src/ui/layout/tests.rs`), and reducer (`src/app/update/tests.rs`) tests

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `session_synchronous_commit_bytea_output_intervalstyle_and_extra_float_digits_controls_work_against_live_postgresql` in `tests/postgres_integration.rs` and verify against live PostgreSQL 18.7
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`
