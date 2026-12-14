# Implementation Plan: Statement EXISTS, Temp View, Materialized CTE & FOR UPDATE Toggle (`113`)

1. Pure Statement Ops (`src/query/statement_ops.rs`, `src/query/statement_ops/tests.rs`):
   - Extend `StatementOpError` (`NotWrappableInExists`, `NotWrappableInTempView`, `NotWrappableInMaterializedCte`, `NotForUpdateToggleable`, `ComplexLockClause`) and `WrapKind` (`Exists`, `TempView`, `MaterializedCte`).
   - Implement `wrap_statement_in_exists_at`, `wrap_statement_in_temp_view_at`, `wrap_statement_in_materialized_cte_at`, and `toggle_statement_for_update_at` with sidecar unit tests.
2. TEA, Keymap, Discovery & Reducer:
   - Wire `Action::{WrapStatementInExists, WrapStatementInTempView, WrapStatementInMaterializedCte, ToggleStatementForUpdate}` and `StatementTransformKind` variants across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `statement_exists_temp_view_materialized_cte_and_for_update_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
