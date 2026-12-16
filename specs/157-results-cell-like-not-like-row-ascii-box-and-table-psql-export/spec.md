# Feature Specification: Results Grid `LIKE` / `NOT LIKE` Predicates, Row ASCII Box & Table `psql` Export (`157`)

**Feature Branch**: `feat/m111-results-cell-like-not-like-row-ascii-box-and-table-psql-export`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending retained-result drafting and clipboard export in `src/query/copy_sql.rs`, Feature `157` adds case-sensitive `LIKE` and `NOT LIKE` cell predicate builders (`insert-cell-like-clause`, `insert-cell-not-like-clause`), opt-in OSC 52 vertical 2-column ASCII box export for one selected row (`copy-row-ascii`, `CopyKind::RowAscii`), and opt-in OSC 52 classic PostgreSQL `psql` aligned table export for visible rows (`copy-table-psql`, `CopyKind::TablePsql`), respecting hidden-column projection, NUL/control-character sanitization, and `MAX_COPY_SQL_BYTES`.

## User Scenarios and Testing

### User Story 1 - Case-Sensitive `LIKE`/`NOT LIKE` Cell Filters & Row ASCII Box / Table `psql` Export (`P1`)

When inspecting retained Results cells or rows, an operator can insert `WHERE "col" LIKE '%<escaped>%' ESCAPE '\'` or `WHERE "col" NOT LIKE '%<escaped>%' ESCAPE '\'` into the active editor (single atomic undo, refusing NULL and empty cells) without executing SQL, or explicitly confirm opt-in OSC 52 clipboard export of either a single row as a vertical ASCII `+--------+-------+` box (`Column` / `Value`) or up to `MAX_TABLE_COPY_ROWS` visible rows as a classic `psql` aligned table with a `(N rows)` footer.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST implement `build_cell_like_clause`, `build_cell_not_like_clause`, `build_row_ascii`, and `build_table_psql` (`src/query/copy_sql/tests.rs`).
- **FR-002**: `Action::{InsertCellLikeClause, InsertCellNotLikeClause, CopyRowAscii, CopyTablePsql}` and `CopyKind::{RowAscii, TablePsql}` MUST wire across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify live PostgreSQL `LIKE` / `NOT LIKE` queries (`JobId(10131)..=JobId(10134)`) and live `build_row_ascii` / `build_table_psql` formatting on `public.orders`.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
