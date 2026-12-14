# Implementation Plan: Statement NOT EXISTS, jsonb_pretty, EXPLAIN JSON & FETCH FIRST Ops (`123`)

1. Pure Statement Operations (`src/query/statement_ops.rs`, `src/query/statement_ops/tests.rs`):
   - Extend `StatementOpError` and `WrapKind` and implement `wrap_statement_in_not_exists_at`, `wrap_statement_in_json_pretty_at`, `wrap_statement_in_explain_json_at`, and `toggle_statement_fetch_first_at` preserving sibling statements, leading comments, CRLF/LF line endings, and `MAX_STATEMENT_OP_BYTES`.
2. TEA, Keymap, Discovery & Reducer (`src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/update.rs`):
   - Wire `Action::{WrapStatementInNotExists, WrapStatementInJsonPretty, WrapStatementInExplainJson, ToggleStatementFetchFirst}` and `StatementTransformKind` variants with discovery and single-undo offline reducer tests.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `statement_not_exists_json_pretty_explain_json_and_fetch_first_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
