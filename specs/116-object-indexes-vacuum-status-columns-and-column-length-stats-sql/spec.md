# Feature Specification: Object Tree Indexes, Vacuum Status, Columns & Column Length Stats SQL (`116`)

**Feature Branch**: `feat/m70-object-indexes-vacuum-status-columns-and-column-length-stats-sql`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When inspecting PostgreSQL relations in the Object Tree alongside `object-table-foreign-keys`, `object-table-options`, `object-table-toast`, and `object-column-minmax`, operators routinely need non-executing catalog diagnostics for index validity/definitions (`object-table-indexes`), dead-tuple/vacuum/XID-age status (`object-table-vacuum-status`), ordered column metadata with comments and defaults (`object-table-columns`), and per-column string character/byte/empty-string distributions (`object-column-length-stats`). Feature `116` adds all four draft SQL builders with strict identifier/NUL validation and relation-kind gating.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo Object Tree Index/Vacuum/Column SQL Drafts (`P1`)

When focused on Objects with an eligible relation or column selected and runtime idle, invoking `object-table-indexes`, `object-table-vacuum-status`, `object-table-columns`, or `object-column-length-stats` inserts the quoted, SQL-escaped, `MAX_OBJECT_SQL_BYTES`-bounded query into the active SQL editor as one atomic undo step without executing SQL. Ineligible selections (such as `object-table-indexes` / `object-table-vacuum-status` on views) are hidden from available discovery and refuse cleanly if invoked directly.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST implement `build_table_indexes_sql`, `build_table_vacuum_status_sql`, `build_table_columns_sql`, and `build_column_length_stats_sql` (`src/query/object_sql/tests.rs`).
- **FR-002**: `Action::{ObjectTableIndexes, ObjectTableVacuumStatus, ObjectTableColumns, ObjectColumnLengthStats}` and `ObjectQuickSqlKind::{TableIndexes, TableVacuumStatus, TableColumns, ColumnLengthStats}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated SQL statements cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
