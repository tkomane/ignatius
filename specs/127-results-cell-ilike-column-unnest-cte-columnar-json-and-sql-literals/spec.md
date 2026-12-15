# Feature Specification: Results Cell ILIKE, Column unnest CTE, Columnar JSON & SQL Literals (`127`)

**Feature Branch**: `feat/m81-results-cell-ilike-column-unnest-cte-columnar-json-and-sql-literals`
**Created**: 2026-12-15
**Status**: Complete

## Overview

When working with retained PostgreSQL result grids alongside `insert-cell-not-equal-clause`, `insert-column-not-any-clause`, `copy-table-yaml`, and `copy-column-json-array`, operators routinely need escaped case-insensitive pattern predicates (`insert-cell-ilike-clause`), deduplicated `unnest(ARRAY[...])` CTE queries (`insert-column-unnest-cte`), bounded columnar JSON object exports (`copy-table-columnar-json`), and comma-separated deduplicated SQL literals (`copy-column-sql-literals`) through opt-in OSC 52 confirmation review. Feature `127` adds all four offline Results helpers.

## User Scenarios and Testing

### User Story 1 - Results Cell ILIKE, Column unnest CTE, Columnar JSON & SQL Literals (`P1`)

When focused on a visible cell, column, or table of an available Results grid and runtime is idle, invoking `insert-cell-ilike-clause` or `insert-column-unnest-cte` inserts the quoted, SQL-escaped, `MAX_COPY_SQL_BYTES`-bounded SQL into the active SQL editor as a single atomic undo step without executing SQL (while refusing NULL/empty cells for ILIKE cleanly). Invoking `copy-table-columnar-json` or `copy-column-sql-literals` formats visible rows as `{column: [...]}` JSON preserving `null` values or distinct escaped non-NULL SQL literals, enforces `MAX_TABLE_COPY_ROWS` and `MAX_COPY_SQL_BYTES`, and routes through opt-in OSC 52 confirmation review while rejecting stale selection changes cleanly.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST implement `build_cell_ilike_clause`, `build_column_unnest_cte`, `build_table_columnar_json`, and `build_column_sql_literals` (`src/query/copy_sql/tests.rs`).
- **FR-002**: `Action::{InsertCellIlikeClause, InsertColumnUnnestCte, CopyTableColumnarJson, CopyColumnSqlLiterals}`, `CopyKind::{TableColumnarJson, ColumnSqlLiterals}`, `CellWherePredicate`, and `ColumnCollectionSqlKind::UnnestCte` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute the generated `ILIKE ... ESCAPE '\'` predicate, `unnest(ARRAY[...])` CTE, `jsonb_each(<columnar_json>::jsonb)`, and `WHERE note IN (<sql_literals>)` queries cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
