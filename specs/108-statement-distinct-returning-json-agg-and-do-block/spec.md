# Feature Specification: Statement DISTINCT/RETURNING Toggles, JSONB Aggregation Wrap, and PL/pgSQL DO Block Wrap (`108`)

**Feature Branch**: `feat/m62-statement-distinct-returning-json-agg-and-do-block`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When refining PostgreSQL queries and DML scripts in Ignatius alongside `toggle-statement-explain`, `wrap-statement-in-subquery`, `wrap-statement-in-temp-table`, and `delete-statement`, operators frequently toggle `SELECT DISTINCT` (`toggle-statement-distinct`), append or remove `RETURNING *` on `INSERT`/`UPDATE`/`DELETE`/`MERGE` (`toggle-statement-returning`), aggregate query rows into JSONB (`wrap-statement-in-json-agg`), or wrap transactional statements in an anonymous collision-safe `DO $$ ... END $$;` block (`wrap-statement-in-do-block`) as one undoable edit without leaving the buffer.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo DISTINCT, RETURNING *, jsonb_agg, and DO Block Transforms (`P1`)

When the editor holds non-empty SQL and only the active statement under the caret is targeted, `toggle-statement-distinct`, `toggle-statement-returning`, `wrap-statement-in-json-agg`, and `wrap-statement-in-do-block` transform only that statement as one undoable edit without contacting the database, leaving sibling statements untouched and refusing incompatible clauses (`DISTINCT ON (...)`, custom `RETURNING` expressions, existing `DO`/transaction-control statements) with safe status notices.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST implement `toggle_statement_distinct_at`, `toggle_statement_returning_at`, `wrap_statement_in_json_agg_at`, and `wrap_statement_in_do_block_at` (+ `StatementOpError` variants and unit tests in `src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{ToggleStatementDistinct, ToggleStatementReturning, WrapStatementInJsonAgg, WrapStatementInDoBlock}` and `StatementTransformKind` variants MUST wire cleanly across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify live PostgreSQL execution of `SELECT DISTINCT`, `INSERT ... RETURNING *`, `COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb)`, and `DO $$ BEGIN ... END $$`.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
