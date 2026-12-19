# Feature Specification: Object Tree Exclusion Constraints, Generated Columns, Partial Indexes & Column Prefix Distribution SQL (`166`)

**Feature Branch**: `feat/m120-object-exclusion-constraints-generated-cols-partial-indexes-and-prefix-dist`
**Created**: 2026-12-17
**Status**: Complete

## Overview

Extending non-executing Object Tree quick-SQL builders in `src/query/object_sql.rs`, Feature `166` adds four PostgreSQL 14-18 catalog and data quality audits drafted into the active editor as a single undoable edit: table `EXCLUDE` constraints (`object-table-exclusion-constraints`), generated and identity columns (`object-table-generated-columns`), partial and expression indexes (`object-table-partial-indexes`), and non-null 3-character prefix frequency distribution (`object-column-prefix-distribution`).

## User Scenarios and Testing

### User Story 1 - Object Tree Exclusion Constraints, Generated Columns, Partial Indexes & Column Prefix Distribution SQL (`P1`)

While Objects is focused on a table relation or column node, an operator can trigger `object-table-exclusion-constraints`, `object-table-generated-columns`, `object-table-partial-indexes`, or `object-column-prefix-distribution` via the Command Palette or custom keybindings to draft quoted, bounded, non-executing SQL into the active editor as a single undoable edit and shift focus to Editor.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST implement `build_table_exclusion_constraints_sql`, `build_table_generated_columns_sql`, `build_table_partial_indexes_sql`, and `build_column_prefix_distribution_sql` with identifier/table validation, `MAX_OBJECT_SQL_BYTES` caps, and unit tests in `src/query/object_sql/tests.rs`.
- **FR-002**: `Action::{ObjectTableExclusionConstraints, ObjectTableGeneratedColumns, ObjectTablePartialIndexes, ObjectColumnPrefixDistribution}` and `ObjectQuickSqlKind::{TableExclusionConstraints, TableGeneratedColumns, TablePartialIndexes, ColumnPrefixDistribution}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated queries against live PostgreSQL 18.7 (`public.orders`) and verify expected columns/rows (`JobId(10159)..=JobId(10162)`).
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
