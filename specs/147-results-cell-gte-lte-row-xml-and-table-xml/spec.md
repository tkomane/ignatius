# Feature Specification: Results Grid `>=` / `<=` Predicates, Row XML & Table XML (`147`)

**Feature Branch**: `feat/m101-results-cell-gte-lte-row-xml-and-table-xml`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When analyzing query results in Ignatius alongside `insert-cell-is-distinct-clause`, `insert-column-not-between-clause`, `copy-row-toml`, and `copy-table-toml`, operators frequently draft range lower-bound predicates (`WHERE "col" >= 'escaped'`, `insert-cell-gte-clause`) or upper-bound predicates (`WHERE "col" <= 'escaped'`, `insert-cell-lte-clause`) from the selected non-NULL cell, copy a single retained row as an XML element (`copy-row-xml`), and copy visible retained rows as a structured `<table>` XML document (`copy-table-xml`). Feature `147` adds all four offline builders over retained result cells with strict NULL/NUL/empty-name validation and `MAX_COPY_SQL_BYTES` / `MAX_TABLE_COPY_ROWS` bounds.

## User Scenarios and Testing

### User Story 1 - Cell `>=` / `<=` Predicates, Row XML & Table XML (`P1`)

When focused on a retained Results table, operators can insert `WHERE "col" >= 'escaped'` or `WHERE "col" <= 'escaped'` from any non-NULL cell (refusing SQL NULL cells cleanly without modifying the editor) as a single atomic undo step, and copy either the selected row as XML (`<row>...</row>`) or visible rows as an XML table (`<table>...</table>`) with `<column name="..." null="true"/>` for SQL NULLs through the opt-in OSC 52 confirmation review.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST implement `build_cell_gte_clause`, `build_cell_lte_clause`, `build_row_xml`, and `build_table_xml` (`src/query/copy_sql/tests.rs`).
- **FR-002**: `Action::{InsertCellGteClause, InsertCellLteClause, CopyRowXml, CopyTableXml}` and `CopyKind::{RowXml, TableXml}` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with unit, discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute the generated SQL `>=` / `<=` predicates and verify XML export structure against a live PostgreSQL 14-18 result set.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
