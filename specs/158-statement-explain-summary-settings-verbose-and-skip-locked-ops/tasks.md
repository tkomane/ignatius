# Tasks: Statement EXPLAIN Summary, Settings, Verbose & SKIP LOCKED (`158`)

## Phase 1: Statement Ops & Sidecar Unit Tests

- [x] T001 Implement `wrap_statement_in_explain_summary_at`, `wrap_statement_in_explain_settings_at`, `wrap_statement_in_explain_verbose_at`, and `toggle_statement_skip_locked_at` in `src/query/statement_ops.rs` (+ unit tests in `src/query/statement_ops/tests.rs`: `24 passed`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{WrapStatementInExplainSummary, WrapStatementInExplainSettings, WrapStatementInExplainVerbose, ToggleStatementSkipLocked}` across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`
- [x] T003 Add discovery (`src/app/discovery/tests.rs`: `36 passed`), keymap (`38 passed`), and reducer (`statement_explain_summary_settings_verbose_and_skip_locked_ops_work_cleanly`: `1 passed`) tests

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `statement_explain_summary_settings_verbose_and_skip_locked_ops_execute_against_live_postgresql` in `tests/postgres_integration.rs` (`1 passed; 0 failed` on live PG 18.7)
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `documentation_matches_the_build` (`26 passed`), `workflow_contract` (`24 passed`), `cargo --locked xtask verify` (`3,284` non-doc tests across `55` suites + `0` doc-tests in `1` suite; Unix socket skipped), and `cargo --locked xtask security` (`7/8` passed; `cargo-deny` skipped)
