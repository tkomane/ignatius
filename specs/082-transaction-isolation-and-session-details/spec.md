# Feature Specification: Live Transaction Isolation Controls & Enriched Session Details (`082`)

**Feature Branch**: `feat/m36-tx-isolation-and-session-details`
**Created**: 2026-12-08
**Status**: Complete

## Overview

PostgreSQL workflows requiring strict concurrency or repeatable analytics need explicit control over `READ COMMITTED`, `REPEATABLE READ`, and `SERIALIZABLE` isolation without hand-typing SQL into the active editor draft, plus immediate visibility of elevated isolation and backend identity (`backend_pid` and `server_version`). This feature adds two Command Palette pickers (`set-session-isolation` and `begin-transaction-isolation`), reads back server-confirmed isolation settings on `BEGIN` and session-default changes, displays a compact `[iso: RR]` or `[iso: SER]` header badge when an active/failed transaction uses elevated isolation, and enriches `Connection details` with compact `Backend`, conditional `Transaction`, and `Isolation` rows.

## User Scenarios and Testing

### User Story 1 - Start a Transaction or Update Session Default Isolation Safely (Priority: P1)

An operator connected to PostgreSQL and currently in `Autocommit` invokes `begin-transaction-isolation` or `set-session-isolation` from the Command Palette. Choosing a level from the searchable picker runs `BEGIN ISOLATION LEVEL <LEVEL>` or `SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL <LEVEL>` serialized under `user_sql_gate`, reads back `SHOW transaction_isolation` or `SHOW default_transaction_isolation` from the server, updates session state without modifying the editor draft or recording into query history, and refuses execution cleanly while a transaction is active, failed, or busy.

**Acceptance Scenarios**:

1. **Given** an idle connected session in `Autocommit`, **When** the operator selects `Serializable` in `begin-transaction-isolation`, **Then** `BEGIN ISOLATION LEVEL SERIALIZABLE` runs, `SHOW transaction_isolation` confirms `Serializable`, the header displays `[iso: SER]`, and the editor draft stays untouched.
2. **Given** an idle connected session in `Autocommit`, **When** the operator selects `Repeatable Read` in `set-session-isolation`, **Then** `SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL REPEATABLE READ` updates the session default, and a plain `BEGIN` afterward reports `RepeatableRead` via `SHOW transaction_isolation`.
3. **Given** an active or failed transaction or disconnected session, **When** inspecting `action_is_available` or dispatching either action, **Then** both actions report plain-English prerequisites and refuse to open/send SQL.

### User Story 2 - Elevated Header Badge & Enriched Connection Details (Priority: P1)

An operator in an elevated `RepeatableRead` or `Serializable` transaction sees a quiet `[iso: RR]` or `[iso: SER]` capsule beside `[sp: N]` in the header (`ReadCommitted` stays quiet), and opening read-only `Connection details` shows compact server-confirmed `Backend` (`PID <pid> (<server_version>)`), conditional active `Transaction`, and `Isolation` lines without clipping on `140x34` terminals or performing any refresh or network query.

## Requirements

- **FR-001**: `src/query/tx.rs` MUST export `IsolationLevel::{ReadCommitted, RepeatableRead, Serializable}` (`ALL`, `sql_clause`, `label`, `description`, `badge`, `is_elevated`, `from_pg_setting`), `TxOperation::BeginWithIsolation(IsolationLevel)`, and `format_set_session_isolation_sql(IsolationLevel)`.
- **FR-002**: `Session::execute_transaction_control` MUST read back `SHOW transaction_isolation` on successful `Begin` / `BeginWithIsolation`, and `Session::set_session_isolation` MUST execute `SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL ...` and read back `SHOW default_transaction_isolation`, both under `user_sql_gate`.
- **FR-003**: `Action::{SetSessionIsolation, BeginTransactionWithIsolation}` MUST register across `message.rs`, `ui::keymap` (`set-session-isolation`, `begin-transaction-isolation`), `app::discovery`, `app::palette` (`Purpose::{SetSessionIsolation, BeginWithIsolation}`), `app::update`, and `cli::interactive`.
- **FR-004**: `ui::widgets::header` MUST show `[iso: RR]` / `[iso: SER]` for elevated active/failed transactions, and `ui::widgets::palette::render_connection_details` MUST surface compact `Backend` (`PID ...`), conditional `Transaction`, and conditional `Isolation` rows cleanly within `140x34`.
- **FR-005**: Docs (`keymap.md`, `compatibility.md`, `roadmap.md`, `agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
