# Implementation Plan: Statement EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON), Result Checksum, Cursor & FOR SHARE Ops (`133`)

1. Pure Statement Ops (`src/query/statement_ops.rs`, `src/query/statement_ops/tests.rs`):
   - Extend `StatementOpError` and `WrapKind` with `ExplainAnalyzeJson`, `ResultChecksum`, and `DeclareCursor` and expose `wrap_statement_in_explain_analyze_json_at`, `wrap_statement_in_result_checksum_at`, and `wrap_statement_in_declare_cursor_at`.
   - Share `toggle_statement_row_lock_at` across `toggle_statement_for_update_at` and `toggle_statement_for_share_at`.
2. TEA, Keymap, Discovery & Reducer (`src/app/{message,discovery,update}.rs`, `src/ui/keymap.rs`):
   - Wire `Action::{WrapStatementInExplainAnalyzeJson, WrapStatementInResultChecksum, WrapStatementInDeclareCursor, ToggleStatementForShare}` and `StatementTransformKind` variants with single-undo atomic edits.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `statement_explain_analyze_json_result_checksum_cursor_and_for_share_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
