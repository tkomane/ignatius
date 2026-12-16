# Tasks: Statement EXPLAIN VERBOSE SETTINGS, Duplicate Rows, Temp Table ON COMMIT DROP & FOR NO KEY UPDATE Ops (`138`)

## Phase 1: Statement Ops Builders & Sidecar Unit Tests

- [x] T001 Implement `wrap_statement_in_explain_verbose_settings_at`, `wrap_statement_in_duplicate_rows_at`, `wrap_statement_in_temp_table_drop_at`, multi-word `toggle_statement_row_lock_at`, and `toggle_statement_for_no_key_update_at` in `src/query/statement_ops.rs` (+ sidecar tests in `src/query/statement_ops/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{WrapStatementInExplainVerboseSettings, WrapStatementInDuplicateRows, WrapStatementInTempTableDrop, ToggleStatementForNoKeyUpdate}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T003 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `statement_explain_verbose_settings_duplicate_rows_temp_table_drop_and_for_no_key_update_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
