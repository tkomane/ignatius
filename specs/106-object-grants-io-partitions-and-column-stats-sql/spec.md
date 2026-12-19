# Feature Specification: Object Tree Grants, I/O Stats, Partitions, and Column Planner Stats SQL (`106`)

**Feature Branch**: `feat/m60-object-grants-io-partitions-and-column-stats-sql`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When inspecting PostgreSQL tables, views, materialized views, and partitioned tables from the Object Tree alongside `object-table-constraints`, `object-table-triggers`, `object-table-policies`, and `object-vacuum-template`, operators also need single-undo, non-executing SQL templates to inspect effective `pg_class` ACL grants (`object-table-grants`), relation buffer/I/O hit ratios via `pg_statio_user_tables` (`object-table-io-stats`), child partitions and partition bounds via `pg_inherits` (`object-table-partitions`), and per-column planner statistics via `pg_stats` (`object-column-stats`).

## User Scenarios and Testing

### User Story 1 - Safe Non-Executing Object Tree Grant, I/O, Partition, and Column Stats Drafting (`P1`)

When Objects is focused and a compatible relation or column is selected, running `object-table-grants`, `object-table-io-stats`, `object-table-partitions`, or `object-column-stats` drafts a properly quoted and escaped PostgreSQL diagnostic query into the active SQL editor as one undoable edit, switches focus to `Focus::Editor`, emits zero database effects, and sets a clear notice. Incompatible object kinds or missing selections refuse safely without mutating the editor or running SQL.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST add `build_table_grants_sql`, `build_table_io_stats_sql`, `build_table_partitions_sql`, and `build_column_stats_sql` (+ unit tests in `src/query/object_sql/tests.rs`) enforcing identifier validation, escaping, and `MAX_OBJECT_SQL_BYTES`.
- **FR-002**: `Action::{ObjectTableGrants, ObjectTableIoStats, ObjectTablePartitions, ObjectColumnStats}` and `ObjectQuickSqlKind::{TableGrants, TableIoStats, TablePartitions, ColumnStats}` MUST wire cleanly across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify live PostgreSQL execution of all four generated SQL templates against a partitioned table, child partition, explicit `PUBLIC` grant, and `ANALYZE`d `pg_stats` rows.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
