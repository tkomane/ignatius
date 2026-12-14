# Implementation Plan: Statement LIMIT Toggle, Transaction Wrap, Comment Strip, and Minify (`097`)

1. Pure transforms & unit tests (`src/query/statement_ops.rs` + sidecar `src/query/statement_ops/tests.rs`):
   - Add `DEFAULT_STATEMENT_LIMIT = 100`, new `StatementOpError` variants, and `toggle_statement_limit_at`, `wrap_statement_in_transaction_at`, `strip_statement_comments_at`, and `minify_statement_at` reusing `src/query/statements.rs` helpers.
2. Live PostgreSQL integration (`tests/postgres_integration.rs`):
   - Add `statement_limit_tx_wrap_strip_comments_and_minify_execute_cleanly_against_live_postgresql`.
3. TEA, Keymap, Discovery & Reducer (`src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/update.rs`, plus `tests.rs`):
   - Register `ToggleStatementLimit`, `WrapStatementInTransaction`, `StripStatementComments`, and `MinifyStatement` (`toggle-statement-limit`, `wrap-statement-in-transaction`, `strip-statement-comments`, `minify-statement`).
4. Docs sync & verification:
   - Update `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
