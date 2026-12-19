# Tasks: Statement NOT MATERIALIZED CTE, row_number, PREPARE & ON CONFLICT Toggle (`118`)

**Input**: `specs/118-statement-not-materialized-cte-row-number-prepare-and-on-conflict/{spec.md,plan.md}`

## Phase 1: Pure Statement Ops & Live PG Verification

- [x] T001 Implement `wrap_statement_in_not_materialized_cte_at`, `wrap_statement_in_row_number_at`, `wrap_statement_in_prepare_at`, and `toggle_statement_on_conflict_do_nothing_at` in `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`)
- [x] T002 Add `statement_not_materialized_cte_row_number_prepare_and_on_conflict_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{WrapStatementInNotMaterializedCte, WrapStatementInRowNumber, WrapStatementInPrepare, ToggleStatementOnConflictDoNothing}` and `StatementTransformKind` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T004 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify` (3,155 tests across 56 suites against disposable PostgreSQL 18.7 plain TCP + TLS; Unix socket skipped locally), and `cargo --locked xtask security` (7 of 8 gates passed; `cargo-deny` skipped locally), then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
