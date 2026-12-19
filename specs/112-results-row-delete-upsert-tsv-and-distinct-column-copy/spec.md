# Feature Specification: Results Grid Row DELETE/UPSERT, Distinct Column & Row TSV Copy (`112`)

**Feature Branch**: `feat/m66-results-row-delete-upsert-tsv-and-distinct-column-copy`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When working with retained PostgreSQL result rows alongside `UPDATE`, `INSERT`, `VALUES CTE`, composite `WHERE`, `jsonb` row literal, and bounded table/row exports, operators regularly need to draft a keyed single-row `DELETE` statement, draft an idempotent PostgreSQL `INSERT ... ON CONFLICT (...) DO UPDATE` upsert, copy deduplicated non-NULL values from the active column, or copy the single selected row as sanitized two-line TSV. Feature `112` adds `insert-row-delete-sql`, `insert-row-upsert-sql`, `copy-column-distinct-values`, and `copy-row-tsv`.

## User Scenarios and Testing

### User Story 1 - Keyed Row DELETE & ON CONFLICT UPSERT SQL Drafts (`P1`)

When focused on Results with a retained non-plan result and visible row/columns, `insert-row-delete-sql` and `insert-row-upsert-sql` project visible columns/row values, infer the qualified target table from the retained SQL (or the `"table_name"` placeholder when there is no single source relation), name that table's columns rather than result aliases, refuse a named column that is not one plain column of it, key on the selected visible column, insert the quoted/escaped draft into the active editor as a single undoable edit without executing SQL, and switch focus to Editor.

### User Story 2 - Sanitized Row TSV & Deduplicated Column Values OSC 52 Copy (`P1`)

When focused on Results with `[clipboard] osc52 = true` and a retained non-plan result, `copy-row-tsv` stages the selected visible row as sanitized 2-line TSV (header + row) and `copy-column-distinct-values` stages encounter-order deduplicated non-NULL column values (capped at `DEFAULT_IN_LIST_MAX_VALUES` / `MAX_COPY_SQL_BYTES`) through the opt-in OSC 52 confirmation review modal. Stale jobs, selections, or disabled OSC 52 refuse safely.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST implement `build_row_delete_sql`, `build_row_upsert_sql`, `build_column_distinct_values`, and `build_row_tsv` enforcing NUL refusal, identifier quoting, single-quote escaping, TSV whitespace sanitization, and `MAX_COPY_SQL_BYTES` (`src/query/copy_sql/tests.rs`).
- **FR-002**: `Action::{InsertRowDeleteSql, InsertRowUpsertSql, CopyColumnDistinctValues, CopyRowAsTsv}` and `CopyKind::{RowTsv, ColumnDistinctValues}` MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify live PostgreSQL execution of `ON CONFLICT` upsert, keyed `DELETE`, distinct column copy, and row TSV copy.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
