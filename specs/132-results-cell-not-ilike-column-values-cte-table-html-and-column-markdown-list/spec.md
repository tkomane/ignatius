# Feature Specification: Results Cell NOT ILIKE, Column VALUES CTE, Table HTML & Column Markdown List (`132`)

**Feature Branch**: `feat/m86-results-cell-not-ilike-column-values-cte-table-html-and-column-markdown-list`
**Created**: 2026-12-15
**Status**: Complete

## Overview

When working with retained PostgreSQL result grids alongside `insert-cell-ilike-clause`, `insert-column-unnest-cte`, `copy-table-columnar-json`, and `copy-column-sql-literals`, operators routinely need negated case-insensitive pattern exclusion predicates (`insert-cell-not-ilike-clause`), typed multi-row `WITH vals("col") AS (VALUES ('a'), ('b'))` CTE queries (`insert-column-values-cte`), HTML-escaped `<table>` table exports with explicit `<em>NULL</em>` markers (`copy-table-html`), and deduplicated Markdown bulleted lists (`copy-column-markdown-list`) through opt-in OSC 52 confirmation review. Feature `132` adds all four offline Results helpers.

## User Scenarios and Testing

### User Story 1 - Results Cell NOT ILIKE, Column VALUES CTE, Table HTML & Column Markdown List (`P1`)

When focused on a visible cell, column, or table of an available Results grid and runtime is idle, invoking `insert-cell-not-ilike-clause` or `insert-column-values-cte` inserts the quoted, SQL-escaped, `MAX_COPY_SQL_BYTES`-bounded SQL into the active SQL editor as a single atomic undo step without executing SQL (while refusing NULL/empty cells for `NOT ILIKE` cleanly). Invoking `copy-table-html` or `copy-column-markdown-list` formats visible rows as HTML-escaped `<table>` markup preserving NULL cells as `<em>NULL</em>` or distinct non-NULL column values as `- ...` Markdown bullets, enforces `MAX_TABLE_COPY_ROWS` and `MAX_COPY_SQL_BYTES`, and routes through opt-in OSC 52 confirmation review while rejecting stale selection changes cleanly.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST implement `build_cell_not_ilike_clause`, `build_column_values_cte`, `build_table_html`, and `build_column_markdown_list` (`src/query/copy_sql/tests.rs`).
- **FR-002**: `Action::{InsertCellNotIlikeClause, InsertColumnValuesCte, CopyTableHtml, CopyColumnMarkdownList}`, `CopyKind::{TableHtml, ColumnMarkdownList}`, `CellWherePredicate::NotIlike`, and `ColumnCollectionSqlKind::ValuesCte` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute the generated `NOT ILIKE ... ESCAPE '\'` predicate and `WITH vals(...) AS (VALUES ...)` CTE cleanly against live PostgreSQL 14-18, plus verify HTML table and Markdown list export on live result rows.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
