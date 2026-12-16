# Feature Specification: Results Cell IS NOT DISTINCT FROM, Column BETWEEN, Row HTML & Table SQL VALUES (`137`)

**Feature Branch**: `feat/m91-results-cell-is-not-distinct-column-between-row-html-and-table-sql-values`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When analyzing retained PostgreSQL result grids alongside `insert-cell-not-ilike-clause`, `insert-column-values-cte`, `copy-table-html`, and `copy-column-markdown-list`, operators frequently draft NULL-safe `IS NOT DISTINCT FROM` predicates (`insert-cell-is-not-distinct-clause`), column value range predicates using `BETWEEN` (`insert-column-between-clause`), HTML-escaped single-row key/value tables (`copy-row-html`), and standalone PostgreSQL `VALUES (...), (...)` tuple streams (`copy-table-sql-values`) through opt-in OSC 52 confirmation review. Feature `137` adds all four offline Results helpers.

## User Scenarios and Testing

### User Story 1 - Results Cell IS NOT DISTINCT FROM, Column BETWEEN, Row HTML & Table SQL VALUES (`P1`)

When focused on a visible cell, column, or table of an available Results grid and runtime is idle, invoking `insert-cell-is-not-distinct-clause` or `insert-column-between-clause` inserts the quoted, SQL-escaped, `MAX_COPY_SQL_BYTES`-bounded SQL into the active SQL editor as a single atomic undo step without executing SQL (supporting both non-NULL literals and `NULL` for `IS NOT DISTINCT FROM`, and refusing all-NULL columns for `BETWEEN`). Invoking `copy-row-html` or `copy-table-sql-values` formats the selected row as a vertical `<table>` with `<em>NULL</em>` or visible rows as PostgreSQL `VALUES` tuples, enforces `MAX_TABLE_COPY_ROWS` and `MAX_COPY_SQL_BYTES`, and routes strictly through opt-in OSC 52 confirmation review while refusing stale selection changes cleanly.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST implement `build_cell_is_not_distinct_clause`, `build_column_between_clause`, `build_row_html`, and `build_table_sql_values` (`src/query/copy_sql/tests.rs`).
- **FR-002**: `Action::{InsertCellIsNotDistinctClause, InsertColumnBetweenClause, CopyRowHtml, CopyTableSqlValues}`, `CopyKind::{RowHtml, TableSqlValues}`, `CellWherePredicate::IsNotDistinctFrom`, and `ColumnCollectionSqlKind::BetweenClause` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute `IS NOT DISTINCT FROM` (both non-NULL and `NULL`), `BETWEEN`, and `VALUES (...)` against live PostgreSQL 14-18, plus verify `build_row_html` on live result rows.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
