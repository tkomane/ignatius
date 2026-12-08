# Implementation Plan: Live Session Timeout and Read-Only Controls (`080`)

**Branch**: `feat/m34-live-session-timeout-readonly`
**Spec**: `specs/080-live-session-timeout-and-readonly-controls/spec.md`

## Summary

Expose live session `statement_timeout`, `lock_timeout`, `idle_in_transaction_session_timeout`, and `default_transaction_read_only` controls through pure formatters in `src/connection/target.rs`, serialized `Session` RPCs in `src/postgres/session.rs`, TEA state/prompts/confirmations in `src/app/` and `src/ui/`, runtime dispatch in `src/cli/interactive.rs`, and full unit + live PostgreSQL tests.

## Architecture & Module Changes

1. **`src/connection/target.rs` & `src/connection/mod.rs`**:
   - Add `SessionTimeoutKind::{Statement, Lock, IdleInTransaction}`, `format_timeout_input`, `format_set_read_only_sql`.
2. **`src/postgres/session.rs`**:
   - Add `Session::set_session_timeout` (`SET <kind> = <ms>` + `SHOW <kind>`) and `Session::set_session_read_only` (`SET SESSION CHARACTERISTICS AS TRANSACTION ...` + `current_setting('default_transaction_read_only')` + `pg_is_in_recovery()`).
3. **`src/app/{message.rs,model.rs,discovery.rs,update.rs}`, `src/ui/{keymap.rs,review.rs,widgets/overlays.rs}`, `src/cli/interactive.rs`**:
   - Wire all 4 `Session` actions, prompt (`NamePurpose::SetSessionTimeout`), `[PROD]` read-write confirmation (`pending_read_only_disable`), and generation-guarded effects/outcomes.
4. **Tests & Documentation Sync**:
   - Unit tests (`src/connection/target/tests.rs`), reducer tests (`src/app/update/tests.rs`), discovery tests (`src/app/discovery/tests.rs`), live PostgreSQL test (`tests/postgres_integration.rs`), plus doc/roadmap/status sync.
