# Feature Specification: Object Tree Foreign Keys, Table Options, TOAST & Column Min/Max SQL (`111`)

**Feature Branch**: `feat/m65-object-foreign-keys-table-options-toast-and-column-minmax-sql`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When inspecting PostgreSQL tables, views, or columns in the Object Tree alongside constraints, triggers, policies, grants, buffer I/O stats, child partitions, and planner statistics, operators regularly inspect outgoing/incoming foreign key relationships, table storage/persistence/replica-identity/RLS options, TOAST storage usage, and column min/max/distinct bounds without manually typing `pg_constraint` or `pg_class` queries. Feature `111` adds `object-table-foreign-keys`, `object-table-options`, `object-table-toast`, and `object-column-minmax`, inserting quoted/escaped non-executing PostgreSQL diagnostic queries into the active editor as a single undoable edit.

## User Scenarios and Testing

### User Story 1 - Non-Executing Object Tree Foreign Keys, Options, TOAST & Column Min/Max SQL (`P1`)

When focused on Objects with the editor idle, selecting a regular/partitioned table enables `object-table-foreign-keys`; selecting any sized relation (`Table`, `PartitionedTable`, `MaterializedView`) enables `object-table-options` and `object-table-toast`; selecting a column under a queryable relation (`Table`, `PartitionedTable`, `View`, `MaterializedView`, `ForeignTable`) enables `object-column-minmax`. Invoking an enabled action drafts quoted, single-quote-escaped SQL (`<= MAX_OBJECT_SQL_BYTES`) into the active editor as one atomic undo step and switches focus to Editor without executing SQL. Incompatible object kinds refuse cleanly.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST implement `build_table_foreign_keys_sql`, `build_table_options_sql`, `build_table_toast_sql`, and `build_column_minmax_sql` with identifier validation/quoting, single-quote escaping, and `MAX_OBJECT_SQL_BYTES` capping (`src/query/object_sql/tests.rs`).
- **FR-002**: `Action::{ObjectTableForeignKeys, ObjectTableOptions, ObjectTableToast, ObjectColumnMinMax}` and `ObjectQuickSqlKind` variants MUST wire cleanly across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests (`src/app/discovery/tests.rs`, `src/app/update/tests.rs`).
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated SQL statements against live PostgreSQL tables across PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
