# Feature Specification: Results TSV Copy, Row WHERE, JSONB Literal, and IN-List Copy (`102`)

**Feature Branch**: `feat/m56-results-tsv-row-where-jsonb-literal-and-in-list-copy`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When inspecting retained query results in Results Grid alongside Markdown/CSV/JSON exports (`copy-table-csv`, `copy-table-json`, `copy-column-values`, `insert-where-clause`, `insert-in-list`), operators routinely paste visible tables into spreadsheets as TSV, build composite single-row `WHERE` predicates across all visible columns, serialize a selected row as a PostgreSQL `'...'::jsonb` literal, or copy a deduplicated `"col" IN (...)` predicate to the clipboard via opt-in OSC 52 confirmation without re-running SQL. Feature `102` adds these four offline Results Grid builders and copy actions.

## User Scenarios and Testing

### User Story 1 - Spreadsheet TSV & Column IN-List OSC 52 Copy (`P1`)

When Results has focus on a ready, available retained result set, `copy-table-tsv` formats visible columns and visible rows (capped at `MAX_TABLE_COPY_ROWS` and `1 MiB`) as tab-separated values with embedded tabs, CR, and LF normalized to spaces for safe spreadsheet paste via opt-in OSC 52 confirmation review (`CopyKind::TableTsv`). `copy-column-in-list` formats up to `DEFAULT_IN_LIST_MAX_VALUES` visible distinct non-NULL values of the selected column as `"col" IN (...)` via opt-in OSC 52 confirmation review (`CopyKind::ColumnInList`), rejecting stale column changes before confirmation.

### User Story 2 - Composite Row WHERE & JSONB Literal SQL Drafts (`P1`)

When a retained result row is selected in Results, `insert-row-where-clause` drafts `WHERE "col1" = ... AND "col2" IS NULL` over visible columns and `insert-row-jsonb-literal` drafts `'{"col":...}'::jsonb` over visible columns into the SQL editor as a single undoable edit without executing against PostgreSQL.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` (+ `src/query/copy_sql/tests.rs`) MUST define `build_table_tsv`, `build_row_where_clause`, and `build_row_jsonb_literal` with strict NUL rejection, identifier/literal escaping, and `MAX_COPY_SQL_BYTES` caps.
- **FR-002**: `Action::{CopyTableAsTsv, InsertRowWhereClause, InsertRowJsonbLiteral, CopyColumnInList}` and `CopyKind::{TableTsv, ColumnInList}` MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with unit, discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify TSV formatting, composite `WHERE` filtering (`= ... AND ... IS NULL`), `::jsonb` round-trip extraction, and `IN (...)` predicate execution against live PostgreSQL.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
