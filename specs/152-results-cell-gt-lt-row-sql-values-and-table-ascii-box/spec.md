# Feature Specification: Results Grid `>` / `<` Predicates, Row SQL VALUES & Table ASCII Box (`152`)

**Feature Branch**: `feat/m106-results-cell-gt-lt-row-sql-values-and-table-ascii-box`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending retained-result drafting and clipboard export in `src/query/copy_sql.rs`, Feature `152` adds two non-NULL cell strict range predicate builders (`insert-cell-gt-clause`, `insert-cell-lt-clause`), single-row PostgreSQL `VALUES (...)` tuple export (`copy-row-sql-values`, `CopyKind::RowSqlValues`), and bounded plain ASCII box table export (`copy-table-ascii`, `CopyKind::TableAscii`) respecting hidden-column projection, NUL/control-character sanitization, and `MAX_COPY_SQL_BYTES`.

## User Scenarios and Testing

### User Story 1 - Strict Cell Bounds & Row VALUES / Table ASCII Export (`P1`)

When inspecting retained Results cells or rows, an operator can insert `WHERE "col" > 'escaped'` or `WHERE "col" < 'escaped'` into the active editor (single atomic undo, refusing NULL cells) without executing SQL, or explicitly confirm opt-in OSC 52 clipboard export of either a single row as `VALUES (...)` or up to `MAX_TABLE_COPY_ROWS` visible rows as an aligned `+---+` ASCII box table.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST implement `build_cell_gt_clause`, `build_cell_lt_clause`, `build_row_sql_values`, and `build_table_ascii` (`src/query/copy_sql/tests.rs`).
- **FR-002**: `Action::{InsertCellGtClause, InsertCellLtClause, CopyRowSqlValues, CopyTableAscii}` and `CopyKind::{RowSqlValues, TableAscii}` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify live PostgreSQL `>` / `<` queries, live `VALUES (...)` round-tripping, and ASCII table formatting.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
