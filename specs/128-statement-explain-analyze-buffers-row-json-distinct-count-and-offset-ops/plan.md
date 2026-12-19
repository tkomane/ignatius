# Implementation Plan: Statement EXPLAIN (ANALYZE, BUFFERS), Row JSON, Distinct Count & OFFSET Ops (`128`)

1. Pure Statement Ops (`src/query/statement_ops.rs`, `src/query/statement_ops/tests.rs`):
   - Extend `StatementOpError`, `WrapKind`, and `wrap_statement_at`, and implement `wrap_statement_in_explain_analyze_buffers_at`, `wrap_statement_in_row_json_at`, `wrap_statement_in_distinct_count_at`, and `toggle_statement_offset_at` with sidecar unit tests.
2. TEA, Keymap, Discovery & Reducer:
   - Wire `Action::{WrapStatementInExplainAnalyzeBuffers, WrapStatementInRowJson, WrapStatementInDistinctCount, ToggleStatementOffset}` and `StatementTransformKind` variants across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `statement_explain_analyze_buffers_row_json_distinct_count_and_offset_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
