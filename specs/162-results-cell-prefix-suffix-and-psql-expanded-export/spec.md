# Feature Specification: Results Cell Prefix & Suffix LIKE and psql Expanded Export (`162`)

**Feature Branch**: `feat/m116-results-cell-prefix-suffix-and-psql-expanded-export`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending retained Results Grid SQL drafting and opt-in clipboard exports in `src/query/copy_sql.rs`, Feature `162` adds case-sensitive prefix (`WHERE "col" LIKE 'escaped%' ESCAPE '\'`, `insert-cell-prefix-clause`) and suffix (`WHERE "col" LIKE '%escaped' ESCAPE '\'`, `insert-cell-suffix-clause`) predicate builders, single-row `psql \x` expanded export (`copy-row-psql-expanded`), and bounded multi-row `psql \x` expanded export (`copy-table-psql-expanded`).

## User Scenarios and Testing

### User Story 1 - Results Cell Prefix/Suffix Predicates & psql Expanded Export (`P1`)

While Results is focused with a retained query result, an operator can draft case-sensitive prefix or suffix `LIKE` `WHERE` predicates from non-null, non-empty cells (`insert-cell-prefix-clause`, `insert-cell-suffix-clause`) as one undoable editor edit, and stage single-row or bounded multi-row `psql \x` (`-[ RECORD i ]`) expanded exports (`copy-row-psql-expanded`, `copy-table-psql-expanded`) via value-free OSC 52 confirmation review.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST generalize `build_cell_pattern_predicate` and define `build_cell_prefix_clause`, `build_cell_suffix_clause`, `build_row_psql_expanded`, and `build_table_psql_expanded` with wildcard/quote escaping, control-char sanitization, `NULL` preservation, 1 MiB bounds, and unit tests in `src/query/copy_sql/tests.rs`.
- **FR-002**: `Action::{InsertCellPrefixClause, InsertCellSuffixClause, CopyRowPsqlExpanded, CopyTablePsqlExpanded}`, `CopyKind::{RowPsqlExpanded, TablePsqlExpanded}`, and `CellWherePredicate::{Prefix, Suffix}` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify live prefix/suffix `LIKE` queries and `psql \x` expanded formatting against PostgreSQL 18.7 (`public.orders`).
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
