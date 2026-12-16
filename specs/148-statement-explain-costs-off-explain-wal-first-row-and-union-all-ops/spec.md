# Feature Specification: Statement EXPLAIN COSTS OFF, EXPLAIN WAL, First Row & UNION ALL Ops (`148`)

**Feature Branch**: `feat/m102-statement-explain-costs-off-explain-wal-first-row-and-union-all-ops`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When editing multi-statement SQL scripts alongside `wrap-statement-in-explain-analyze-verbose`, `wrap-statement-in-sample-rows`, `wrap-statement-in-distinct-rows`, and `toggle-statement-for-key-share`, operators frequently inspect structural query plans without volatile cost estimates (`wrap-statement-in-explain-costs-off`, `EXPLAIN (COSTS OFF)`), inspect WAL activity (`wrap-statement-in-explain-wal`, `EXPLAIN (ANALYZE, BUFFERS, WAL)`), preview just the first row safely (`wrap-statement-in-first-row`, `LIMIT 1`), or switch top-level `UNION` / `UNION ALL` set operations (`toggle-statement-union-all`). Feature `148` adds all four offline single-undo statement transformations in `src/query/statement_ops.rs` without executing SQL automatically.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo Statement Wrapping & UNION ALL Toggling (`P1`)

When editing SQL in the editor with a valid statement under the caret, invoking `wrap-statement-in-explain-costs-off`, `wrap-statement-in-explain-wal`, `wrap-statement-in-first-row`, or `toggle-statement-union-all` transforms only the active statement as one atomic undo step (preserving leading line comments, line endings, nested subqueries, and neighbor statements) while refusing unsupported statement heads, `UNION DISTINCT` / mixed `UNION` clauses, comments separating `UNION` and `ALL`, or payloads exceeding `MAX_STATEMENT_OP_BYTES`.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST implement `wrap_statement_in_explain_costs_off_at`, `wrap_statement_in_explain_wal_at`, `wrap_statement_in_first_row_at`, and `toggle_statement_union_all_at` (`src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{WrapStatementInExplainCostsOff, WrapStatementInExplainWal, WrapStatementInFirstRow, ToggleStatementUnionAll}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four transformations cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
