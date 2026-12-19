# Tasks: Offline Statement Count Wrap, Keyword Casing, and Duplicate (`091`)

**Input**: `specs/091-statement-count-wrap-case-and-duplicate/{spec.md,plan.md}`

## Phase 1: Pure Core Statement Ops

- [x] T001 Add `NotWrappableInCount`, `wrap_statement_in_count_at`, `uppercase_statement_keywords_at`, `lowercase_statement_keywords_at`, and `duplicate_statement_at` in `src/query/statement_ops.rs` (+ sidecar `src/query/statement_ops/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{WrapStatementInCount, UppercaseStatementKeywords, LowercaseStatementKeywords, DuplicateStatement}` across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T003 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`
- [x] T004 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T005 Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
