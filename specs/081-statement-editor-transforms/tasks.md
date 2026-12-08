# Tasks: Statement-Level Editor Transforms (`081`)

**Input**: `specs/081-statement-editor-transforms/{spec.md,plan.md}`

## Phase 1: Pure Core Statement Transform Module

- [x] T001 Create `src/query/statement_ops.rs` and export `pub mod statement_ops;` in `src/query/mod.rs`
- [x] T002 Create sidecar unit test file `src/query/statement_ops/tests.rs`

## Phase 2: App Model, Review, Keymap, Discovery & Reducer

- [x] T003 Add `CopyKind::StatementSql` in `src/app/model.rs` and value-free `Kind::Copy` rendering in `src/ui/review.rs`
- [x] T004 Register `FormatStatement`, `ToggleStatementComment`, `WrapStatementInCte`, `CopyStatementSql` across `message.rs`, `keymap.rs`, `discovery.rs`, and `update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T005 Add reducer tests in `src/app/update/tests.rs`, discovery tests in `src/app/discovery/tests.rs`, and review tests in `src/ui/review/tests.rs`
- [x] T006 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, and `docs/status.md` (zero em/en dashes)
- [x] T007 Run `cargo fmt --all`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green checks, and squash-merge into `main`
