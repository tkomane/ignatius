# Implementation Plan: Statement EXPLAIN ANALYZE VERBOSE, Sample Rows, Distinct Rows & FOR KEY SHARE Ops (`143`)

1. Statement Ops Builders (`src/query/statement_ops.rs`, `src/query/statement_ops/tests.rs`):
   - Add `StatementOpError::{NotWrappableInExplainAnalyzeVerbose, NotWrappableInSampleRows, NotWrappableInDistinctRows, NotForKeyShareToggleable}` and `WrapKind::{ExplainAnalyzeVerbose, SampleRows, DistinctRows}`.
   - Implement `wrap_statement_in_explain_analyze_verbose_at`, `wrap_statement_in_sample_rows_at`, `wrap_statement_in_distinct_rows_at`, and `toggle_statement_for_key_share_at` with sidecar unit tests.
2. TEA, Keymap, Discovery & Reducer:
   - Wire `Action::{WrapStatementInExplainAnalyzeVerbose, WrapStatementInSampleRows, WrapStatementInDistinctRows, ToggleStatementForKeyShare}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`, plus tests in `discovery/tests.rs` and `update/tests.rs`.
3. Live PG integration, docs sync & gates:
   - Add `statement_explain_analyze_verbose_sample_rows_distinct_rows_and_for_key_share_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, contract tests, live PG integration test, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
