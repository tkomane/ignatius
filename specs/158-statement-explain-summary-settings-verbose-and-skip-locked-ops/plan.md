# Implementation Plan: Statement EXPLAIN Summary, Settings, Verbose & SKIP LOCKED (`158`)

1. Add `StatementOpError::{NotWrappableInExplainSummary, NotWrappableInExplainSettings, NotWrappableInExplainVerbose, NotSkipLockedToggleable}`, `WrapKind::{ExplainSummary, ExplainSettings, ExplainVerbose}`, `wrap_statement_in_explain_summary_at`, `wrap_statement_in_explain_settings_at`, `wrap_statement_in_explain_verbose_at`, and `toggle_statement_skip_locked_at` in `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`).
2. Wire TEA actions across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/discovery/tests.rs`, `src/app/update.rs`, and `src/app/update/tests.rs`.
3. Add live PostgreSQL integration coverage in `tests/postgres_integration.rs` (`JobId(10135)..=JobId(10139)`), update governed docs with zero em/en dashes, run `xtask verify` and `xtask security`, push branch, open PR, wait for green CI/CodeQL, and squash-merge into `main`.
