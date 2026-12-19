# Feature Specification: Results Column = ANY, NOT IN, VALUES CTE & Row YAML Copy (`117`)

**Feature Branch**: `feat/m71-results-column-any-not-in-values-cte-and-row-yaml-copy`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When working with retained PostgreSQL result grids alongside `insert-row-delete-sql`, `insert-row-upsert-sql`, `copy-column-distinct-values`, and `copy-row-tsv`, operators frequently need query-ready `= ANY(ARRAY[...])` and `NOT IN (...)` predicates for visible column values, bounded `WITH sample (VALUES ...) AS ...` CTE exports across visible table rows, and YAML mappings of individual rows through opt-in OSC 52 confirmation review. Feature `117` adds `insert-column-any-clause`, `insert-column-not-in-list`, `copy-table-values-cte`, and `copy-row-yaml`.

## User Scenarios and Testing

### User Story 1 - Results Column = ANY / NOT IN Drafts & VALUES CTE / Row YAML OSC 52 Copy (`P1`)

When focused on a visible column or row of an available Results grid and runtime is idle, invoking `insert-column-any-clause` or `insert-column-not-in-list` inserts the quoted, SQL-escaped, deduplicated, `MAX_COPY_SQL_BYTES`-bounded predicate into the active SQL editor as a single atomic undo step without executing SQL. Invoking `copy-table-values-cte` or `copy-row-yaml` formats visible columns/rows into a sanitized VALUES CTE or YAML 1.2 key-value document and routes through the opt-in OSC 52 confirmation review, rejecting stale selection changes cleanly.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST implement `build_column_any_clause`, `build_column_not_in_list`, and `build_row_yaml` (`src/query/copy_sql/tests.rs`).
- **FR-002**: `Action::{InsertColumnAnyClause, InsertColumnNotInList, CopyTableValuesCte, CopyRowAsYaml}`, `CopyKind::{TableValuesCte, RowYaml}`, and `ColumnCollectionSqlKind` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute `= ANY`, `NOT IN`, and `VALUES` CTE queries cleanly against live PostgreSQL 14-18 and validate `build_row_yaml` against live cells.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
