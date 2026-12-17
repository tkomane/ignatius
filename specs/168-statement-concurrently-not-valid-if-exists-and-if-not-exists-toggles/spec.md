# Feature Specification: Statement DDL Safety Toggles (`168`)

**Feature Branch**: `feat/m122-statement-concurrently-not-valid-if-exists-and-if-not-exists-toggles`
**Created**: 2026-12-17
**Status**: Implemented; hosted CI pending

## Overview

Four single-statement, offline editor transforms in `src/query/statement_ops.rs` for the edits made by hand on most migrations: `toggle-statement-concurrently`, `toggle-statement-not-valid`, `toggle-statement-if-exists`, `toggle-statement-if-not-exists`. Each is one undoable edit and nothing is executed.

## User Scenarios and Testing

### User Story 1 - Toggle a DDL safety keyword (`P1`)

With the cursor on one statement, an operator adds or removes the keyword. Everything outside the edited run stays byte-identical, including comments, case, line endings and neighbouring statements. Because the result may be run against production, any shape that is not listed below is refused with a notice and the buffer is left alone.

| Action | Accepted statements |
| --- | --- |
| `CONCURRENTLY` | `CREATE [UNIQUE] INDEX`, `DROP INDEX`, `REFRESH MATERIALIZED VIEW`, `REINDEX INDEX/TABLE/SCHEMA/DATABASE` |
| `NOT VALID` | `ALTER TABLE ... ADD [CONSTRAINT name] CHECK` or `FOREIGN KEY`, one action |
| `IF EXISTS` | `DROP` of the 23 object kinds named in the refusal notice |
| `IF NOT EXISTS` | `CREATE TABLE`, `FOREIGN TABLE`, `INDEX`, `SEQUENCE`, `SCHEMA`, `EXTENSION`, `MATERIALIZED VIEW` |

Also refused: `REINDEX (...)` option lists; a `CONCURRENTLY` anywhere other than its expected position; adding it beside several index names, `CASCADE` or `WITH NO DATA`; a comment inside a keyword run; `NOT VALID` unless `ADD` directly follows the table name; removing `NOT VALID` when a comment sits just before it; adding `NOT VALID` to unterminated input; adding `IF NOT EXISTS` to an unnamed index.

## Limits

These are text edits. They do not know the session transaction state (`CREATE INDEX`, `DROP INDEX` and `REINDEX` with `CONCURRENTLY` fail inside a transaction block), whether a table is partitioned, or whether a materialized view has the unique index a concurrent refresh needs. `NOT VALID` skips the check of existing rows and no `VALIDATE CONSTRAINT` is drafted. `IF EXISTS` says nothing about `CASCADE`, dependencies or privileges. `IF NOT EXISTS` keeps an existing object without comparing it, and PostgreSQL still rejects it on `CREATE SCHEMA` with schema elements.

Removing `CONCURRENTLY` reports what the plain form blocks: `CREATE INDEX` blocks writes to the table, `REINDEX` blocks writes and most reads, `DROP INDEX` blocks reads and writes on the table, and `REFRESH MATERIALIZED VIEW` blocks reads of the view. Removing `NOT VALID` reports that every existing row is now checked while the lock is held.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST implement `toggle_statement_concurrently_at`, `toggle_statement_not_valid_at`, `toggle_statement_if_exists_at` and `toggle_statement_if_not_exists_at` (`src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{ToggleStatementConcurrently, ToggleStatementNotValid, ToggleStatementIfExists, ToggleStatementIfNotExists}` MUST wire across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs` and `src/app/update.rs` with discovery and reducer tests, and have no default chord.
- **FR-003**: `tests/postgres_integration.rs` MUST execute generated statements against live PostgreSQL using session temporary objects only (`JobId(10220)..=JobId(10233)`). The `CONCURRENTLY` step proves only that the syntax is accepted outside a transaction block, because PostgreSQL may build temporary-table indexes without concurrency.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
