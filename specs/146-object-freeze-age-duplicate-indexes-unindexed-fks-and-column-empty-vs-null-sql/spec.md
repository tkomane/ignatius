# Feature Specification: Object Tree Freeze Age, Duplicate Indexes, Unindexed FKs & Column Empty vs NULL SQL (`146`)

**Feature Branch**: `feat/m100-object-freeze-age-duplicate-indexes-unindexed-fks-and-column-empty-vs-null-sql`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When inspecting PostgreSQL relations in the Object Tree alongside `object-table-autovacuum-thresholds`, `object-table-unused-indexes`, `object-table-column-grants`, and `object-column-pattern-profile`, operators frequently audit transaction ID / multixact freeze wraparound proximity including linked TOAST tables (`object-table-freeze-age`), exact and prefix-covered duplicate valid indexes (`object-table-duplicate-indexes`), outgoing foreign key constraints lacking a matching leading-column index (`object-table-unindexed-fks`), and column NULL vs empty string vs whitespace-only completeness (`object-column-empty-vs-null`). Feature `146` adds all four offline draft SQL builders with strict identifier/NUL validation and relation-kind gating.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo Freeze Age, Duplicate Indexes, Unindexed FKs & Column Empty vs NULL SQL Drafts (`P1`)

When focused on Objects with an eligible relation or column selected and runtime idle, invoking `object-table-freeze-age`, `object-table-duplicate-indexes`, `object-table-unindexed-fks`, or `object-column-empty-vs-null` inserts the quoted, SQL-escaped, `MAX_OBJECT_SQL_BYTES`-bounded query into the active SQL editor as one atomic undo step without executing SQL. Ineligible selections (such as views for freeze age / duplicate indexes / unindexed FKs, or non-table materialized views for `object-table-unindexed-fks`) are hidden from available discovery and refuse cleanly if invoked directly.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST implement `build_table_freeze_age_sql`, `build_table_duplicate_indexes_sql`, `build_table_unindexed_fks_sql`, and `build_column_empty_vs_null_sql` (`src/query/object_sql/tests.rs`).
- **FR-002**: `Action::{ObjectTableFreezeAge, ObjectTableDuplicateIndexes, ObjectTableUnindexedFks, ObjectColumnEmptyVsNull}` and `ObjectQuickSqlKind::{TableFreezeAge, TableDuplicateIndexes, TableUnindexedFks, ColumnEmptyVsNull}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated SQL statements cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
