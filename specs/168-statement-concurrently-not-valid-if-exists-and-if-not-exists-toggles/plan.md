# Implementation Plan: Statement DDL Safety Toggles (`168`)

1. Add eight `StatementOpError` variants, a shared `toggle_keyword_run_after` helper and the four builders in `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`), reusing the existing depth-zero lexer.
2. Wire the actions across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs` and `src/app/update.rs` with their sidecar tests.
3. Add live coverage in `tests/postgres_integration.rs` (`JobId(10220)..=JobId(10233)`; the base already uses ids through 10187) and sync governed docs.
