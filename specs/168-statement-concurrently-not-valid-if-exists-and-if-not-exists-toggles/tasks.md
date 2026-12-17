# Tasks: Statement DDL Safety Toggles (`168`)

## Phase 1: Statement Ops & Sidecar Unit Tests

- [x] T001 Implement the four builders with sidecar tests, including CR-only and CRLF buffers (`query::statement_ops::`: `38 passed`)

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T002 Wire `Action::{ToggleStatementConcurrently, ToggleStatementNotValid, ToggleStatementIfExists, ToggleStatementIfNotExists}` across `src/app/` and `src/ui/keymap.rs`
- [x] T003 Add discovery and reducer (`statement_concurrently_not_valid_if_exists_and_if_not_exists_toggle_cleanly`) tests (library suite: `2651 passed`)

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `statement_concurrently_not_valid_if_exists_and_if_not_exists_toggles_execute_against_live_postgresql` (live PG 18.7)
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md` and `docs/product/agent-delivery-plan.md`
- [x] T006 Record `docs/status.md` and run `xtask verify` (`3,353` passed) and `xtask security` (`7/8`, `cargo-deny` skipped); hosted CI on PostgreSQL 14-18 gates the merge
