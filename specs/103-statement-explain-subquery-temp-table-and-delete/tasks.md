# Tasks: Statement EXPLAIN Toggle, Subquery/Temp-Table Wrap, and Delete (`103`)

**Input**: `specs/103-statement-explain-subquery-temp-table-and-delete/{spec.md,plan.md}`

## Phase 1: Pure Transforms & Live PG Verification

- [x] T001 Implement `toggle_statement_explain_at`, `wrap_statement_in_subquery_at`, `wrap_statement_in_temp_table_at`, and `delete_statement_at` in `src/query/statement_ops.rs` and `src/query/statement_ops/tests.rs`
- [x] T002 Add `statement_explain_subquery_temp_table_and_delete_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{ToggleStatementExplain, WrapStatementInSubquery, WrapStatementInTempTable, DeleteStatement}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T004 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
