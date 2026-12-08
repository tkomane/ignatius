# Implementation Plan: Interactive Transaction Controls and Savepoints (`077`)

**Branch**: `feat/m31-transaction-savepoints` | **Date**: 2026-12-08 | **Spec**: [spec.md](spec.md)

## Architecture & Module Ownership

| Layer | File(s) | Responsibility |
| --- | --- | --- |
| Pure SQL & Validation | `src/query/tx.rs`, `src/query/tx/tests.rs`, `src/query/mod.rs` | `TxOperation`, `MAX_SAVEPOINTS = 64`, `MAX_SAVEPOINT_NAME_BYTES = 63`, `validate_savepoint_name`, `build_tx_sql` |
| Driver Adapter | `src/postgres/session.rs` | `Session::execute_transaction_control(&self, sql: &str) -> TxControlOutcome` under `user_sql_gate` with `transaction_state()` probe |
| Application Model/Reducer | `src/app/message.rs`, `src/app/model.rs`, `src/app/update.rs`, `src/app/discovery.rs`, `src/app/update/tests.rs`, `src/app/discovery/tests.rs` | 6 actions, `Effect::ExecuteTransactionControl`, `Message::TransactionControlFinished`, `NamePurpose` prompts, `pending_tx_commit` PROD guard, savepoint stack invariants, palette entries |
| UI & Keymap | `src/ui/keymap.rs`, `src/ui/review.rs`, `src/ui/widgets/overlays.rs`, `src/ui/widgets/header.rs`, `src/ui/widgets/tests.rs` | `CONFIGURABLE` names, `Confirm commit` title, 3 savepoint `NamePrompt` titles/labels, header savepoint indicator |
| Interactive Runtime | `src/cli/interactive.rs` | `spawn_execute_tx_control` bound to `connection_generation` |
| Live DB & Doc Contracts | `tests/postgres_integration.rs`, `tests/documentation_matches_the_build.rs` | Real PostgreSQL transaction/savepoint/isolation lifecycle test + docs sync |

## Architecture Review Checklist

- **Intent -> Message/Effect & Identity**: User actions emit `Effect::ExecuteTransactionControl { generation, operation }` (after optional `NamePrompt` or PROD `PendingRun` confirmation). Replies return `Message::TransactionControlFinished { generation, operation, transaction, error }`; stale `generation != model.connection_generation` is discarded immediately.
- **Pure vs I/O**: `src/query/tx.rs` and `src/app/` are 100% pure with zero I/O or clocks. Only `Session::execute_transaction_control` talks to PostgreSQL.
- **Trust & Bounds**: Savepoint names are bounded to 63 UTF-8 bytes (`NAMEDATALEN - 1`), reject NUL/control characters, and are always quoted via `quote_identifier`. Stack length is bounded at `MAX_SAVEPOINTS = 64`. Nothing is written to history or disk.
- **PostgreSQL Semantics**: `BEGIN`, `COMMIT`, `ROLLBACK`, `SAVEPOINT`, `ROLLBACK TO SAVEPOINT`, and `RELEASE SAVEPOINT` run under `user_sql_gate` via `batch_execute` followed by `self.transaction_state().await`. No automatic rollback, retry, or replay.
- **Keyboard & Degraded UI**: All 6 actions are in `CONFIGURABLE` and the Command Palette (`Ctrl+P`). Named prompts and `Kind::Production` review work at 40x8 in ASCII and `NO_COLOR`.
