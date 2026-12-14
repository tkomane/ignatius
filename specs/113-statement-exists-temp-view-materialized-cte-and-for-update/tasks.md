# Tasks: Statement EXISTS, Temp View, Materialized CTE & FOR UPDATE Toggle (`113`)

**Input**: `specs/113-statement-exists-temp-view-materialized-cte-and-for-update/{spec.md,plan.md}`

## Phase 1: Pure Statement Ops & Live PG Verification

- [x] T001 Implement `wrap_statement_in_exists_at`, `wrap_statement_in_temp_view_at`, `wrap_statement_in_materialized_cte_at`, and `toggle_statement_for_update_at` in `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`)
- [x] T002 Add `statement_exists_temp_view_materialized_cte_and_for_update_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{WrapStatementInExists, WrapStatementInTempView, WrapStatementInMaterializedCte, ToggleStatementForUpdate}` and `StatementTransformKind` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T004 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
