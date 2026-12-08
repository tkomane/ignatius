# Feature Specification: Interactive Transaction Controls and Savepoints

**Feature Branch**: `feat/m31-transaction-savepoints`
**Created**: 2026-12-08
**Status**: In Progress
**Milestone**: M31 - Interactive Transaction Controls & Savepoints

## Problem Statement

Today in the Ignatius interactive TUI, users have clear visibility into server transaction posture (`[TX ACTIVE]` / `[TX FAILED]` in the header and `TransactionState` in the footer), and `Session::transaction_state()` already preserves transaction characteristic setup right after `BEGIN`. However, starting, committing, rolling back, or managing savepoints requires manually typing `BEGIN;`, `COMMIT;`, `ROLLBACK;`, `SAVEPOINT ...;`, `ROLLBACK TO SAVEPOINT ...;`, or `RELEASE SAVEPOINT ...;` into the SQL editor, replacing or appending to the user's draft SQL and leaving no structured savepoint stack tracking when recovering from an aborted (`25P02`) transaction.

## Principles This Feature Must Keep

- **Principle I (Delight must remain truthful).** The transaction posture and savepoint stack reflect only server-confirmed outcomes via `ReadyForQuery` (`Session::transaction_state()`). Failed transaction-control statements report the PostgreSQL diagnostic and truthful resulting transaction state rather than assuming success.
- **Principle II (PostgreSQL correctness before generic abstraction).** Supports PostgreSQL's exact transaction and savepoint lifecycle: `BEGIN`, `COMMIT`, `ROLLBACK`, `SAVEPOINT "name"`, `ROLLBACK TO SAVEPOINT "name"` (valid in both `Open` and `Failed` transactions, preserving the target savepoint while discarding nested ones), and `RELEASE SAVEPOINT "name"` (discarding the target savepoint and all nested savepoints). Refuses savepoint names exceeding PostgreSQL's `NAMEDATALEN - 1` (63 bytes) or containing NUL/control characters.
- **Principle III (Local-first and private by default).** Savepoint stack state is strictly ephemeral and session-scoped in memory; nothing is persisted to disk or history.
- **Principle IV (Safe by default, with expert escape hatches).**
  - Executing `COMMIT` on a `PROD`-classified connection (`model.environment().is_production()`) pauses for explicit review confirmation (`Kind::Production`) before sending `COMMIT` to PostgreSQL; `Esc`/`Cancel` emits zero effects.
  - `RollbackTransaction` and `RollbackToSavepoint` remain directly actionable without a production write wall because rolling back undoes uncommitted changes and recovers `[TX FAILED]` transactions.
  - No automatic `ROLLBACK`, retry, or SQL replay is ever performed.
  - Transaction controls never modify the SQL editor buffer, caret, dirty state, undo stack, or retained query results.
- **Principle V (Keyboard-first, never keyboard-only).** All 6 transaction actions are registered in `CONFIGURABLE` (`src/ui/keymap.rs`), searchable in the Command Palette (`Ctrl+P`), and documented in `docs/design/keymap.md`.
- **Principle VI (Accessible meaning survives styling loss).** Active savepoint count and prompts degrade cleanly into explicit words in `Basic16`, `NO_COLOR`, ASCII, and 40x8 compact layouts without hiding `[PROD]`, `[READ ONLY]`, `[TX ACTIVE]`, or `[TX FAILED]`.

## User Scenarios & Testing

### User Story 1 - Explicit Transaction Lifecycle (`begin-transaction`, `commit-transaction`, `rollback-transaction`)

- From the Command Palette (or configured `[keys]`), the operator invokes:
  - `begin-transaction` when `Connected`, idle, and `TransactionState::Autocommit`. Emits `Effect::ExecuteTransactionControl` (`BEGIN`), leaving `TransactionState::Open` so subsequent statements (including `SET TRANSACTION ISOLATION LEVEL ...`) run in the open transaction.
  - `commit-transaction` when `Connected`, idle, and `TransactionState::Open`. On non-production targets it sends `COMMIT`; on `PROD` targets it opens the explicit `Kind::Production` confirmation review first.
  - `rollback-transaction` when `Connected`, idle, and `TransactionState::Open` or `TransactionState::Failed`. Sends `ROLLBACK`, returns to `TransactionState::Autocommit`, and clears the active savepoint stack.
- Unavailable states refuse cleanly with clear prerequisite text in the Command Palette and buffer notices without sending SQL.

### User Story 2 - Named Savepoints & Failed-Transaction Recovery (`create-savepoint`, `rollback-to-savepoint`, `release-savepoint`)

- Inside an open transaction (`TransactionState::Open`), `create-savepoint` opens a compact-safe named prompt (`NamePurpose::CreateSavepoint`), validates the name (1..=63 UTF-8 bytes, trimmed, no NUL or control characters, stack cap `MAX_SAVEPOINTS = 64`), sends `SAVEPOINT "name"`, and pushes the validated name onto `model.savepoints`.
- Inside either an open (`Open`) or aborted (`Failed`) transaction, `rollback-to-savepoint` opens `NamePurpose::RollbackToSavepoint` prefilled with the most recent active savepoint (if any), sends `ROLLBACK TO SAVEPOINT "name"`, restores `TransactionState::Open` on success, and truncates any savepoints created after `"name"` while keeping `"name"` active.
- Inside an open transaction (`Open`), `release-savepoint` opens `NamePurpose::ReleaseSavepoint` prefilled with the most recent active savepoint (if any), sends `RELEASE SAVEPOINT "name"`, and removes `"name"` and any newer nested savepoints from `model.savepoints`.
- Disconnecting, switching connection profiles, losing the connection, or observing `TransactionState::Autocommit` / `TransactionState::Unknown` clears `model.savepoints` cleanly.

## Functional Requirements

- **FR-001**: Implement pure `src/query/tx.rs` (`MAX_SAVEPOINTS = 64`, `MAX_SAVEPOINT_NAME_BYTES = 63`, `TxOperation`, `validate_savepoint_name`, `build_tx_sql` using `quote_identifier`) and sidecar `src/query/tx/tests.rs`.
- **FR-002**: Implement `Session::execute_transaction_control` in `src/postgres/session.rs` serialized by `user_sql_gate` that runs `batch_execute` without retry and reads fresh `self.transaction_state().await` on both success and non-fatal query failure.
- **FR-003**: Wire `Action::{BeginTransaction, CommitTransaction, RollbackTransaction, CreateSavepoint, RollbackToSavepoint, ReleaseSavepoint}`, `Effect::ExecuteTransactionControl`, `Message::TransactionControlFinished`, `NamePurpose::{CreateSavepoint, RollbackToSavepoint, ReleaseSavepoint}`, `Model::{savepoints, tx_control_in_flight, pending_tx_commit}`, stale `connection_generation` rejection, and `PROD` commit review (`Kind::Production`) in `src/app/` and `src/ui/`.
- **FR-004**: Wire `Effect::ExecuteTransactionControl` in `src/cli/interactive.rs`.
- **FR-005**: Surface active savepoint count truthfully in the header/status when space allows without crowding `[PROD]`, `[READ ONLY]`, `[TX ACTIVE]`, or `[TX FAILED]`.
- **FR-006**: Add unit, reducer, discovery, 40x8 rendering, and live PostgreSQL integration tests (`tests/postgres_integration.rs`), and synchronize `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, and `docs/status.md`.
