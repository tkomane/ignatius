# Tasks: Statement EXPLAIN ANALYZE VERBOSE, Sample Rows, Distinct Rows & FOR KEY SHARE Ops (`143`)

**Input**: `specs/143-statement-explain-analyze-verbose-sample-rows-distinct-rows-and-for-key-share-ops/{spec.md,plan.md}`

## Phase 1: Pure Statement Ops & Unit Tests

- [x] T001 Implement `wrap_statement_in_explain_analyze_verbose_at`, `wrap_statement_in_sample_rows_at`, `wrap_statement_in_distinct_rows_at`, and `toggle_statement_for_key_share_at` in `src/query/statement_ops.rs` (+ sidecar tests in `src/query/statement_ops/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{WrapStatementInExplainAnalyzeVerbose, WrapStatementInSampleRows, WrapStatementInDistinctRows, ToggleStatementForKeyShare}` across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`
- [x] T003 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `statement_explain_analyze_verbose_sample_rows_distinct_rows_and_for_key_share_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
