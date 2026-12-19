# Feature Specification: Results Grid IS DISTINCT FROM, Column NOT BETWEEN, Row TOML & Table TOML (`142`)

**Feature Branch**: `feat/m96-results-cell-is-distinct-column-not-between-row-toml-and-table-toml`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When analyzing query results in Ignatius alongside `insert-cell-is-not-distinct-clause`, `insert-column-between-clause`, `copy-row-html`, and `copy-table-sql-values`, operators frequently need NULL-safe exclusion predicates (`WHERE "col" IS DISTINCT FROM ...`) to match rows whose value differs from a NULL or text cell (`insert-cell-is-distinct-clause`), negated range exclusion predicates (`WHERE "col" NOT BETWEEN '...' AND '...'`) across distinct non-NULL column values (`insert-column-not-between-clause`), single-row TOML 1.0 key-value export (`copy-row-toml`), and bounded array-of-tables `[[rows]]` TOML export (`copy-table-toml`). Feature `142` adds all four offline builders over retained result cells with strict NUL/empty-name validation and `MAX_COPY_SQL_BYTES` / `MAX_TABLE_COPY_ROWS` bounds.

## User Scenarios and Testing

### User Story 1 - NULL-Safe Cell IS DISTINCT FROM, Column NOT BETWEEN, Row TOML & Table TOML (`P1`)

When focused on a retained Results table, operators can insert `WHERE "col" IS DISTINCT FROM ...` (including `IS DISTINCT FROM NULL`) or `WHERE "col" NOT BETWEEN '<min>' AND '<max>'` (numeric ordering when every distinct scanned value parses as finite `f64`, otherwise lexicographical) as a single atomic editor undo step, and copy either the selected row as a TOML document or visible rows as a TOML `[[rows]]` array of tables through the opt-in OSC 52 confirmation review.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST implement `build_cell_is_distinct_clause`, `build_column_not_between_clause`, `build_row_toml`, and `build_table_toml` (`src/query/copy_sql/tests.rs`, including `toml::from_str` validation).
- **FR-002**: `Action::{InsertCellIsDistinctClause, InsertColumnNotBetweenClause, CopyRowToml, CopyTableToml}` and `CopyKind::{RowToml, TableToml}` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with unit, discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute the generated SQL predicates and verify TOML parsing against a live PostgreSQL 14-18 result set.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
