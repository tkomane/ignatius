# Tasks: Statement LIMIT Toggle, Transaction Wrap, Comment Strip, and Minify (`097`)

**Input**: `specs/097-statement-limit-tx-wrap-strip-comments-and-minify/{spec.md,plan.md}`

## Phase 1: Pure Statement Transforms & Live PG Test

- [x] T001 Add `DEFAULT_STATEMENT_LIMIT`, `StatementOpError` variants, `toggle_statement_limit_at`, `wrap_statement_in_transaction_at`, `strip_statement_comments_at`, and `minify_statement_at` in `src/query/statement_ops.rs` (+ sidecar `src/query/statement_ops/tests.rs`)
- [x] T002 Add `statement_limit_tx_wrap_strip_comments_and_minify_execute_cleanly_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{ToggleStatementLimit, WrapStatementInTransaction, StripStatementComments, MinifyStatement}` across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T004 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
