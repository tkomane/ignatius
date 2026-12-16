# Tasks: Statement EXPLAIN COSTS OFF, EXPLAIN WAL, First Row & UNION ALL Ops (`148`)

## Phase 1: Statement Ops Transforms & Sidecar Unit Tests

- [x] T001 Implement `wrap_statement_in_explain_costs_off_at`, `wrap_statement_in_explain_wal_at`, `wrap_statement_in_first_row_at`, and `toggle_statement_union_all_at` in `src/query/statement_ops.rs` (+ unit tests in `src/query/statement_ops/tests.rs`: `22 passed`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{WrapStatementInExplainCostsOff, WrapStatementInExplainWal, WrapStatementInFirstRow, ToggleStatementUnionAll}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T003 Add discovery (`36 passed`), keymap (`38 passed`), and reducer (`statement_explain_costs_off_explain_wal_first_row_and_union_all_work_cleanly`: `1 passed`) tests in `src/app/discovery/tests.rs`, `src/ui/keymap/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `statement_explain_costs_off_explain_wal_first_row_and_union_all_ops_execute_against_live_postgresql` in `tests/postgres_integration.rs` (live PostgreSQL 18.7: `1 passed; 0 failed`)
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build` (`26 passed`), `workflow_contract` (`24 passed`), `cargo --locked xtask verify` (`3,252` tests across `55` executed non-doc suites plus `0` doc-tests in `1` doc-test suite; Unix socket skipped), and `cargo --locked xtask security` (`7/8` passed; `cargo-deny` skipped)
