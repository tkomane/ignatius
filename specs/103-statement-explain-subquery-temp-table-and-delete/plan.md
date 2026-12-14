# Implementation Plan: Statement EXPLAIN Toggle, Subquery/Temp-Table Wrap, and Delete (`103`)

1. Pure transforms & unit tests (`src/query/statement_ops.rs`, `src/query/statement_ops/tests.rs`):
   - Extend `StatementOpError` (`NotExplainable`, `NotWrappableInSubquery`, `NotWrappableInTempTable`) and `WrapKind` (`Subquery`, `TempTable`).
   - Implement `toggle_statement_explain_at`, `wrap_statement_in_subquery_at`, `wrap_statement_in_temp_table_at`, and `delete_statement_at`.
2. TEA, Keymap, Discovery & Reducer:
   - Wire `Action::{ToggleStatementExplain, WrapStatementInSubquery, WrapStatementInTempTable, DeleteStatement}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`, plus sidecar tests.
3. Live PostgreSQL verification, docs sync & gates:
   - Add `statement_explain_subquery_temp_table_and_delete_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
