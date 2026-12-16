# Implementation Plan: Statement EXPLAIN COSTS OFF, EXPLAIN WAL, First Row & UNION ALL Ops (`148`)

1. Implement `wrap_statement_in_explain_costs_off_at`, `wrap_statement_in_explain_wal_at`, `wrap_statement_in_first_row_at`, and `toggle_statement_union_all_at` in `src/query/statement_ops.rs` (+ unit tests in `src/query/statement_ops/tests.rs`).
2. Wire `Action::{WrapStatementInExplainCostsOff, WrapStatementInExplainWal, WrapStatementInFirstRow, ToggleStatementUnionAll}` and `StatementTransformKind::{WrapInExplainCostsOff, WrapInExplainWal, WrapInFirstRow, ToggleUnionAll}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`, adding discovery and reducer tests.
3. Add `statement_explain_costs_off_explain_wal_first_row_and_union_all_ops_execute_against_live_postgresql` in `tests/postgres_integration.rs` (`JobId(10103)`..`JobId(10107)`) and verify against disposable PostgreSQL 18.7.
4. Sync governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes and pass all verify, security, CI, and CodeQL gates.
