# Tasks: Statement EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON), Result Checksum, Cursor & FOR SHARE Ops (`133`)

**Input**: `specs/133-statement-explain-analyze-json-result-checksum-cursor-and-for-share-ops/{spec.md,plan.md}`

## Phase 1: Pure Statement Ops & Live PG Verification

- [x] T001 Extend `StatementOpError`, `WrapKind`, and `toggle_statement_row_lock_at`, and implement `wrap_statement_in_explain_analyze_json_at`, `wrap_statement_in_result_checksum_at`, `wrap_statement_in_declare_cursor_at`, and `toggle_statement_for_share_at` in `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`)
- [x] T002 Add `statement_explain_analyze_json_result_checksum_cursor_and_for_share_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{WrapStatementInExplainAnalyzeJson, WrapStatementInResultChecksum, WrapStatementInDeclareCursor, ToggleStatementForShare}` and `StatementTransformKind` variants across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T004 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
