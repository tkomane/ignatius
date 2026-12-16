# Implementation Plan: Statement EXPLAIN YAML, No Timing, EXPLAIN XML & NOWAIT (`153`)

1. Add `StatementOpError::{NotWrappableInExplainYaml, NotWrappableInExplainNoTiming, NotWrappableInExplainXml, NotNowaitToggleable}`, `WrapKind::{ExplainYaml, ExplainNoTiming, ExplainXml}`, `wrap_statement_in_explain_yaml_at`, `wrap_statement_in_explain_no_timing_at`, `wrap_statement_in_explain_xml_at`, and `toggle_statement_nowait_at` in `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`).
2. Wire TEA actions across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/discovery/tests.rs`, `src/app/update.rs`, and `src/app/update/tests.rs`.
3. Add live PostgreSQL integration coverage in `tests/postgres_integration.rs`, update governed docs with zero em/en dashes, run `xtask verify` and `xtask security`, push branch, open PR, wait for green CI/CodeQL, and squash-merge into `main`.
