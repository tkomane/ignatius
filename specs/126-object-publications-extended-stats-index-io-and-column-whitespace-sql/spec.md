# Feature Specification: Object Tree Publications, Extended Stats, Index I/O & Column Whitespace SQL (`126`)

**Feature Branch**: `feat/m80-object-publications-extended-stats-index-io-and-column-whitespace-sql`
**Created**: 2026-12-15
**Status**: Complete

## Overview

When inspecting PostgreSQL relations in the Object Tree alongside `object-table-rules`, `object-table-sequences`, `object-table-dependencies`, and `object-column-percentiles`, operators routinely need non-executing catalog diagnostics for logical replication publications (`object-table-publications`), extended planner statistics (`object-table-extended-stats`), per-index buffer I/O hit ratios (`object-table-index-io`), and per-column leading/trailing whitespace, control character, and non-ASCII anomalies (`object-column-whitespace-check`). Feature `126` adds all four draft SQL builders with strict identifier/NUL validation and relation-kind gating.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo Object Tree Publications/Extended Stats/Index I/O/Whitespace SQL Drafts (`P1`)

When focused on Objects with an eligible relation or column selected and runtime idle, invoking `object-table-publications`, `object-table-extended-stats`, `object-table-index-io`, or `object-column-whitespace-check` inserts the quoted, SQL-escaped, `MAX_OBJECT_SQL_BYTES`-bounded query into the active SQL editor as one atomic undo step without executing SQL. Ineligible selections (such as `object-table-publications` on views or materialized views) are hidden from available discovery and refuse cleanly if invoked directly.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST implement `build_table_publications_sql`, `build_table_extended_stats_sql`, `build_table_index_io_sql`, and `build_column_whitespace_check_sql` (`src/query/object_sql/tests.rs`).
- **FR-002**: `Action::{ObjectTablePublications, ObjectTableExtendedStats, ObjectTableIndexIo, ObjectColumnWhitespaceCheck}` and `ObjectQuickSqlKind::{TablePublications, TableExtendedStats, TableIndexIo, ColumnWhitespaceCheck}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated SQL statements cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
