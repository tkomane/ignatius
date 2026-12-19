# Implementation Plan: Statement NOT MATERIALIZED CTE, row_number, PREPARE & ON CONFLICT Toggle (`118`)

1. Pure Statement Ops (`src/query/statement_ops.rs`, `src/query/statement_ops/tests.rs`):
   - Extend `StatementOpError` (`NotWrappableInNotMaterializedCte`, `NotWrappableInRowNumber`, `NotWrappableInPrepare`, `NotOnConflictToggleable`, `ComplexOnConflictClause`) and `WrapKind` (`NotMaterializedCte`, `RowNumber`, `Prepare`).
   - Implement `wrap_statement_in_not_materialized_cte_at`, `wrap_statement_in_row_number_at`, `wrap_statement_in_prepare_at`, and `toggle_statement_on_conflict_do_nothing_at` with sidecar unit tests.
2. TEA, Keymap, Discovery & Reducer:
   - Wire `Action::{WrapStatementInNotMaterializedCte, WrapStatementInRowNumber, WrapStatementInPrepare, ToggleStatementOnConflictDoNothing}` and `StatementTransformKind` variants across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `statement_not_materialized_cte_row_number_prepare_and_on_conflict_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
