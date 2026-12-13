# Tasks: Live Transaction Isolation Controls & Enriched Session Details (`082`)

**Input**: `specs/082-transaction-isolation-and-session-details/{spec.md,plan.md}`

## Phase 1: Pure Core & PostgreSQL Session

- [x] T001 Extend `src/query/tx.rs` and sidecar `src/query/tx/tests.rs` with `IsolationLevel`, `TxOperation::BeginWithIsolation`, and `format_set_session_isolation_sql`
- [x] T002 Extend `TxControlOutcome` / `Session::execute_transaction_control` and add `Session::set_session_isolation` in `src/postgres/session.rs`

## Phase 2: TEA State, Pickers, Keymap, Discovery, Runtime & UI

- [x] T003 Wire `Action::{SetSessionIsolation, BeginTransactionWithIsolation}`, `Message::SessionIsolationUpdated`, `Effect::SetSessionIsolation`, and `Model` isolation fields in `src/app/message.rs` and `src/app/model.rs`
- [x] T004 Add `Purpose::{SetSessionIsolation, BeginWithIsolation}` and `PaletteCommand` variants in `src/app/palette.rs`, plus header `[iso: ...]` badge in `src/ui/widgets/header.rs` and `Backend`/`Transaction`/`Isolation` rows in `src/ui/widgets/palette.rs`
- [x] T005 Wire `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/update.rs`, and `src/cli/interactive.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T006 Add tests in `src/app/discovery/tests.rs`, `src/app/update/tests.rs`, `src/ui/layout/tests.rs`, and `tests/postgres_integration.rs`
- [x] T007 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, and `docs/status.md` (zero em/en dashes)
- [x] T008 Run `cargo fmt --all`, live PG integration, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green checks, and squash-merge into `main`
