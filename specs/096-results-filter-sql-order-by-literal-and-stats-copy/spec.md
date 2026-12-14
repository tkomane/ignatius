# Feature Specification: Results Filter SQL, ORDER BY, Cell Literal, and Column Stats Copy (`096`)

**Feature Branch**: `feat/m50-results-filter-sql-order-by-literal-and-stats-copy`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When exploring retained query results in Results, operators frequently narrow rows with structured grid filters (`status:=paid amount:>100`), sort columns locally (`ASC`/`DESC NULLS LAST`), inspect one scalar cell, or examine live `ColumnQuickStats` metrics. Turning those local views back into PostgreSQL SQL or shareable plain-text analytics currently requires manually rewriting predicates or copying raw cells into hand-written clauses. Feature `096` adds four offline, bounded Actions: `insert-filter-where-clause`, `insert-result-order-by`, `insert-cell-sql-literal`, and `copy-column-stats`.

## User Scenarios and Testing

### User Story 1 - Active Results Filter and Sort to SQL Editor (`P1`)

When Results has focus on an available result set with an active non-empty filter, `insert-filter-where-clause` compiles the structured filter into a PostgreSQL `WHERE ...` clause with double-quoted identifiers, PostgreSQL single-quote/LIKE escaping, `IS DISTINCT FROM`, `IS NULL`/`IS NOT NULL`, `BETWEEN`, numeric comparisons, and disjoint multi-column `ILIKE` terms, and inserts it into the editor at the caret as a single undoable edit without executing SQL. Unknown explicit columns, truncated (`> 16` terms or `> 1024` bytes) filters, >64 unqualified columns, NUL bytes, or >1 MiB SQL refuse cleanly.

When Results has an active local column sort, `insert-result-order-by` drafts `ORDER BY "col" ASC NULLS LAST` or `ORDER BY "col" DESC NULLS LAST` into the editor as a single undoable edit without executing SQL.

### User Story 2 - Cell SQL Literal Paste & Column Quick-Stats OSC 52 Copy (`P1`)

When Results has focus on a selected visible retained cell, `insert-cell-sql-literal` inserts an escaped PostgreSQL single-quoted literal (`'...'`) or bare `NULL` at the editor caret as a single undoable edit without executing SQL or triggering OSC 52.

When Results has focus on a visible retained column with at least one visible row, `copy-column-stats` formats a deterministic plain-text summary of `ColumnQuickStats` (`column`, `rows`, `non_null`, `nulls`, `distinct`, plus numeric `min`/`max`/`sum`/`avg` when finite) and stages value-free OSC 52 confirmation (`Confirm copy column quick-stats`) with staleness checks against `selected_column` and `displayed_rows().len()`.

## Requirements

- **FR-001**: `src/app/result_filter.rs` (+ sidecar `src/app/result_filter/tests.rs`) MUST add `MAX_SQL_FILTER_ANY_COLUMNS = 64` and `build_filter_where_clause` refusing NUL bytes, unknown explicit columns, truncated filters (`> MAX_FILTER_TERMS` or `> MAX_FILTER_LEN`), `> 64` columns on unqualified search/exclude terms, or outputs `> MAX_COPY_SQL_BYTES` (1 MiB).
- **FR-002**: `src/query/copy_sql.rs` (+ sidecar `src/query/copy_sql/tests.rs`) MUST add `build_cell_sql_literal` and `build_order_by_clause` enforcing NUL-byte and 1 MiB bounds.
- **FR-003**: `src/app/grid.rs` (+ sidecar `src/app/grid/tests.rs`) MUST expose `format_quick_stat_number` (reused by `src/ui/widgets/results.rs`) and `ColumnQuickStats::render_summary` enforcing 1 MiB bounds and display-sanitized column names.
- **FR-004**: `Action::{InsertFilterWhereClause, InsertResultOrderBy, InsertCellSqlLiteral, CopyColumnStats}` and `CopyKind::ColumnStats` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with zero unintended SQL execution, single-undo editing, value-free OSC 52 confirmation, and stale-selection refusal.
- **FR-005**: Generated `WHERE`, `ORDER BY`, and cell SQL literals MUST execute cleanly against live PostgreSQL in `tests/postgres_integration.rs`.
- **FR-006**: Governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
