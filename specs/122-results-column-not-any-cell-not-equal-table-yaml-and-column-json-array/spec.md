# Feature Specification: Results Column <> ALL, Negated WHERE, Table YAML & Column JSON Array (`122`)

**Feature Branch**: `feat/m76-results-column-not-any-cell-not-equal-table-yaml-and-column-json-array`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When working with retained PostgreSQL result grids alongside `insert-column-any-clause`, `insert-where-clause`, `copy-row-yaml`, and `copy-column-values`, operators frequently need query-ready `<> ALL(ARRAY[...])` exclusion predicates across visible distinct column values, negated cell predicates (`WHERE "col" <> '...'` or `WHERE "col" IS NOT NULL`), bounded YAML 1.2 sequence exports across visible table rows and columns, and row-ordered JSON array exports across visible column cells (preserving SQL `NULL` as JSON `null`) through opt-in OSC 52 confirmation review. Feature `122` adds `insert-column-not-any-clause`, `insert-cell-not-equal-clause`, `copy-table-yaml`, and `copy-column-json-array`.

## User Scenarios and Testing

### User Story 1 - Results Column <> ALL, Negated WHERE, Table YAML & Column JSON Array (`P1`)

When focused on a visible column, cell, or table of an available Results grid and runtime is idle, invoking `insert-column-not-any-clause` or `insert-cell-not-equal-clause` inserts the quoted, SQL-escaped, `MAX_COPY_SQL_BYTES`-bounded predicate into the active SQL editor as a single atomic undo step without executing SQL. Invoking `copy-table-yaml` or `copy-column-json-array` formats visible columns/rows as a deterministic YAML 1.2 sequence or a compact JSON array preserving `null` values, enforces `MAX_TABLE_COPY_ROWS` and `MAX_COPY_SQL_BYTES`, and routes through the opt-in OSC 52 confirmation review while rejecting stale selection changes cleanly.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST implement `build_column_not_any_clause`, `build_not_where_clause`, `build_table_yaml`, and `build_column_json_array` (`src/query/copy_sql/tests.rs`).
- **FR-002**: `Action::{InsertColumnNotAnyClause, InsertCellNotEqualClause, CopyTableAsYaml, CopyColumnJsonArray}`, `CopyKind::{TableYaml, ColumnJsonArray}`, `ColumnCollectionSqlKind::NotAnyClause`, and parameterized `insert_cell_where_predicate` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute `<> ALL(ARRAY[...])`, `<> '...'`, `IS NOT NULL`, and `jsonb_array_elements_text(<literal>::jsonb)` queries cleanly against live PostgreSQL 14-18 and validate `build_table_yaml` against live cells.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
