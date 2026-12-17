# Feature Specification: Live Session Timeout and Read-Only Controls (`080`)

**Feature Branch**: `feat/m34-live-session-timeout-readonly`
**Created**: 2026-12-08
**Status**: In Progress

## Overview

Startup timeouts (`--statement-timeout`, `--lock-timeout`, `--idle-in-transaction-session-timeout`) and `--read-only` protect PostgreSQL sessions at launch, while `set-search-path` and transaction controls adjust session state interactively. Operators frequently need to adjust timeouts or enter/exit session read-only safety mid-session without disconnecting or disturbing the active SQL editor draft or retained result grid. This feature adds live session controls (`set-statement-timeout`, `set-lock-timeout`, `set-idle-in-tx-timeout`, and `toggle-read-only`) backed by server read-back and `[PROD]` safety confirmation.

## User Scenarios and Testing

### User Story 1 - Live Session Timeouts (`statement_timeout`, `lock_timeout`, `idle_in_transaction_session_timeout`) (Priority: P1)

An operator connected to PostgreSQL opens `set-statement-timeout`, `set-lock-timeout`, or `set-idle-in-tx-timeout`, enters a human-readable timeout (`0`, `500ms`, `30s`, `5m`, `1h`, up to `24h`), and applies it live. Ignatius validates input offline using `parse_timeout_duration`, runs `SET <setting> = <ms>` + `SHOW <setting>` under `user_sql_gate`, and updates `SessionInfo` live without touching editor drafts or retained results.

**Acceptance Scenarios**:

1. **Given** a usable connection in autocommit (Feature 169: refused while a transaction is open), not busy, **When** `Action::SetStatementTimeout` / `SetLockTimeout` / `SetIdleInTxTimeout` runs, **Then** a prompt opens prefilled with the current configured duration (via `format_timeout_input`).
2. **Given** invalid duration input, **When** submitted, **Then** a clear notice appears and no SQL is sent.
3. **Given** valid duration input (`5s` or `0`), **When** submitted and executed, **Then** `SessionInfo` reflects the updated timeout and stale-generation responses are ignored.

### User Story 2 - Live Session Read-Only Toggle with Production Confirmation (Priority: P1)

An operator toggles session read-only mode (`SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY | READ WRITE`) in `TransactionState::Autocommit`. Enabling read-only is immediate on all targets; disabling read-only on `[PROD]` requires explicit `Kind::Production` confirmation review first, and read-back reports server/replica enforcement honestly (`pg_is_in_recovery()` or `default_transaction_read_only`).

**Acceptance Scenarios**:

1. **Given** an open or failed transaction, **When** `toggle-read-only` is checked or invoked, **Then** it is unavailable until returning to `Autocommit`.
2. **Given** `[PROD]` with `read_only = true` in `Autocommit`, **When** `toggle-read-only` is invoked, **Then** `Kind::Production` review opens (`Confirm read-write mode`) and cancelling keeps `read_only = true`, while confirming emits `Effect::SetSessionReadOnly { read_only: false }`.
3. **Given** a read-only replica returning `pg_is_in_recovery() = true`, **When** `set_session_read_only(false)` completes, **Then** `effective_read_only` remains `true` and the status notice informs the operator honestly.

## Requirements

- **FR-001**: `src/connection/target.rs` (re-exported from `src/connection/mod.rs`) MUST provide `SessionTimeoutKind`, `format_timeout_input`, and `format_set_read_only_sql`.
- **FR-002**: `src/postgres/session.rs` MUST provide `Session::set_session_timeout` and `Session::set_session_read_only` serialized under `user_sql_gate` with `SHOW` / `pg_is_in_recovery()` read-back.
- **FR-003**: `Action::{SetStatementTimeout, SetLockTimeout, SetIdleInTxTimeout, ToggleReadOnly}` MUST register in `CONFIGURABLE` (`set-statement-timeout`, `set-lock-timeout`, `set-idle-in-tx-timeout`, `toggle-read-only`), Command Palette, and `discovery` under `"Session"`.
- **FR-004**: `src/cli/interactive.rs` MUST handle `Effect::SetSessionTimeout` and `Effect::SetSessionReadOnly` with generation guards.
- **FR-005**: Live PostgreSQL integration tests in `tests/postgres_integration.rs` MUST verify all three timeout updates/resets and read-only `CREATE TEMP TABLE` enforcement + restoration.
