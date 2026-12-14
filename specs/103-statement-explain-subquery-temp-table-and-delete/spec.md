# Feature Specification: Statement EXPLAIN Toggle, Subquery/Temp-Table Wrap, and Delete (`103`)

**Feature Branch**: `feat/m57-statement-explain-subquery-temp-table-and-delete`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When iterating on multi-statement SQL buffers alongside `toggle-statement-limit`, `wrap-statement-in-cte`, `wrap-statement-in-count`, and `wrap-statement-in-transaction`, operators frequently benchmark an isolated statement with `EXPLAIN (ANALYZE, BUFFERS)` directly inside the buffer, nest a query in `SELECT * FROM (...) AS sub`, materialize a query into `CREATE TEMP TABLE tmp_result AS`, or cleanly delete a finished scratch statement without disturbing neighboring queries or running SQL automatically. Feature `103` adds four offline single-undo statement transforms.

## User Scenarios and Testing

### User Story 1 - Statement EXPLAIN Toggle, Subquery/Temp-Table Wrap, and Delete (`P1`)

With the caret inside an active SQL statement, `toggle-statement-explain` prepends `EXPLAIN (ANALYZE, BUFFERS)` (or strips modern `EXPLAIN (...)` and legacy `EXPLAIN [ANALYZE|ANALYSE|VERBOSE]` prefixes when already present) while keeping leading `--` comments and `;`; `wrap-statement-in-subquery` and `wrap-statement-in-temp-table` wrap `SELECT`, `VALUES`, `WITH`, or `TABLE` queries cleanly; and `delete-statement` removes the active statement and redundant blank separator lines as a single undoable edit without executing against PostgreSQL.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`) MUST define `toggle_statement_explain_at`, `wrap_statement_in_subquery_at`, `wrap_statement_in_temp_table_at`, and `delete_statement_at` with bounded byte limits (`MAX_STATEMENT_OP_BYTES`) and clean refusals for unsupported statement heads.
- **FR-002**: `Action::{ToggleStatementExplain, WrapStatementInSubquery, WrapStatementInTempTable, DeleteStatement}` MUST wire cleanly across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute `EXPLAIN (ANALYZE, BUFFERS)`, subquery wrap, and `CREATE TEMP TABLE` wraps against live PostgreSQL.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
