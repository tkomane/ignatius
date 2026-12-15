# Tasks: Statement EXPLAIN (ANALYZE, BUFFERS), Row JSON, Distinct Count & OFFSET Ops (`128`)

**Input**: `specs/128-statement-explain-analyze-buffers-row-json-distinct-count-and-offset-ops/{spec.md,plan.md}`

## Phase 1: Pure Statement Ops & Live PG Verification

- [x] T001 Extend `StatementOpError`, `WrapKind`, and `wrap_statement_at`, and implement `wrap_statement_in_explain_analyze_buffers_at`, `wrap_statement_in_row_json_at`, `wrap_statement_in_distinct_count_at`, and `toggle_statement_offset_at` in `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`)
- [x] T002 Add `statement_explain_analyze_buffers_row_json_distinct_count_and_offset_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{WrapStatementInExplainAnalyzeBuffers, WrapStatementInRowJson, WrapStatementInDistinctCount, ToggleStatementOffset}` and `StatementTransformKind` variants across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T004 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
