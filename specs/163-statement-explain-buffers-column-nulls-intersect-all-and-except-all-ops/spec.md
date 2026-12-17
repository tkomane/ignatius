# Feature Specification: Statement EXPLAIN BUFFERS, Column NULL Profile, INTERSECT ALL & EXCEPT ALL (`163`)

**Feature Branch**: `feat/m117-statement-explain-buffers-column-nulls-intersect-all-and-except-all`
**Created**: 2026-12-17
**Status**: Complete

## Overview

Extending single-statement offline editing in `src/query/statement_ops.rs`, Feature `163` adds four PostgreSQL 14-18 compatible SQL editor transforms with single-step atomic undo and without automatic execution: `EXPLAIN (BUFFERS)` wrapping (`wrap-statement-in-explain-buffers`), per-column `NULL` vs non-`NULL` profile wrapping (`wrap-statement-in-column-nulls`), top-level `INTERSECT` / `INTERSECT ALL` toggling (`toggle-statement-intersect-all`), and top-level `EXCEPT` / `EXCEPT ALL` toggling (`toggle-statement-except-all`).

## User Scenarios and Testing

### User Story 1 - EXPLAIN BUFFERS, Column NULL Profile, INTERSECT ALL & EXCEPT ALL (`P1`)

When positioning the cursor on a single SQL statement in the editor, an operator can offline-wrap explainable statements in `EXPLAIN (BUFFERS)` while preserving leading comments and refusing DDL or nested `EXPLAIN` statements, wrap readable queries in a `json_each(to_json(sub.*))` per-column profile query (columns in result order, SQL `NULL` and JSON `null` counted together as `null_or_json_null_count`, no profile rows for an empty result) while refusing DDL or DML including a data-modifying `WITH`, or toggle top-level `INTERSECT` / `INTERSECT ALL` and `EXCEPT` / `EXCEPT ALL` set operators while preserving nested subqueries, neighboring statements, and refusing `DISTINCT`, mixed chains, or comment-split operators.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST implement `wrap_statement_in_explain_buffers_at`, `wrap_statement_in_column_nulls_at`, `toggle_statement_intersect_all_at`, and `toggle_statement_except_all_at` (`src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{WrapStatementInExplainBuffers, WrapStatementInColumnNulls, ToggleStatementIntersectAll, ToggleStatementExceptAll}` MUST wire across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify all four generated transforms against live PostgreSQL 18.7 (`JobId(10150)..=JobId(10155)`).
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
