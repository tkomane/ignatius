# Tasks: Live Session Timeout and Read-Only Controls (`080`)

**Input**: `specs/080-live-session-timeout-and-readonly-controls/{spec.md,plan.md}`

## Phase 1: Pure Formatters & Session Adapter

- [x] T001 Add `SessionTimeoutKind`, `format_timeout_input`, and `format_set_read_only_sql` in `src/connection/target.rs`, re-export from `src/connection/mod.rs`, and add unit tests in `src/connection/target/tests.rs`
- [x] T002 Add `Session::set_session_timeout` and `Session::set_session_read_only` under `user_sql_gate` with read-back in `src/postgres/session.rs`

## Phase 2: TEA Model, Prompts, Review, Keymap, Discovery & Runtime

- [x] T003 Add 4 `Action` variants, 2 `Effect` variants, and 2 `Message` variants in `src/app/message.rs`; add `NamePurpose::SetSessionTimeout` and `pending_read_only_disable` in `src/app/model.rs`
- [x] T004 Wire `SetSessionTimeout` in `src/ui/widgets/overlays.rs` and `pending_read_only_disable` in `src/ui/review.rs`
- [x] T005 Register `set-statement-timeout`, `set-lock-timeout`, `set-idle-in-tx-timeout`, and `toggle-read-only` in `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/update.rs`, and `src/cli/interactive.rs`

## Phase 3: Tests & Documentation Sync

- [x] T006 Add reducer tests in `src/app/update/tests.rs` and discovery tests in `src/app/discovery/tests.rs`
- [x] T007 Add live PostgreSQL integration test in `tests/postgres_integration.rs` verifying timeouts and read-only enforcement
- [x] T008 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, and `docs/status.md` (zero em/en dashes)
- [x] T009 Run `cargo fmt --all`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green checks, and squash-merge into `main`
