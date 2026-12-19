# Feature Specification: Object Tree Check Constraints, DML Activity, Column Collations & Column Top Lengths SQL (`161`)

**Feature Branch**: `feat/m115-object-check-constraints-dml-activity-column-collations-and-column-top-lengths-sql`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending non-executing Object Tree quick-SQL builders in `src/query/object_sql.rs`, Feature `161` adds four PostgreSQL 14-18 catalog and data quality audits drafted into the active editor as a single undoable edit: table `CHECK` constraints (`object-table-check-constraints`), insert/update/delete DML activity & autovacuum change counters (`object-table-dml-activity`), per-column collation provider & determinism metadata (`object-table-column-collations`), and longest non-null column values by character and octet length (`object-column-top-lengths`).

## User Scenarios and Testing

### User Story 1 - Object Tree Check Constraints, DML Activity, Collations & Longest Values SQL (`P1`)

While Objects is focused on a table relation or column node, an operator can trigger `object-table-check-constraints`, `object-table-dml-activity`, `object-table-column-collations`, or `object-column-top-lengths` via the Command Palette or custom keybindings to draft quoted, bounded, non-executing SQL into the active editor as a single undoable edit and shift focus to Editor.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST implement `build_table_check_constraints_sql`, `build_table_dml_activity_sql`, `build_table_column_collations_sql`, and `build_column_top_lengths_sql` with identifier/table validation, `MAX_OBJECT_SQL_BYTES` caps, and unit tests in `src/query/object_sql/tests.rs`.
- **FR-002**: `Action::{ObjectTableCheckConstraints, ObjectTableDmlActivity, ObjectTableColumnCollations, ObjectColumnTopLengths}` and `ObjectQuickSqlKind::{TableCheckConstraints, TableDmlActivity, TableColumnCollations, ColumnTopLengths}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated queries against live PostgreSQL 18.7 (`public.orders`) and verify expected columns/rows.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
