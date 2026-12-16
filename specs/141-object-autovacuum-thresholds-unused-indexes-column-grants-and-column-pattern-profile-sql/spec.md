# Feature Specification: Object Tree Autovacuum Thresholds, Unused Indexes, Column Grants & Column Pattern Profile SQL (`141`)

**Feature Branch**: `feat/m95-object-autovacuum-thresholds-unused-indexes-column-grants-and-column-pattern-profile-sql`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When inspecting PostgreSQL relations in the Object Tree alongside `object-table-replica-identity`, `object-table-column-defaults`, `object-table-bloat-estimate`, and `object-column-cardinality`, operators frequently inspect effective per-table autovacuum and autoanalyze trigger thresholds combining `reloptions` overrides with server GUCs (`object-table-autovacuum-thresholds`), unused non-primary, non-unique indexes sorted by relation size (`object-table-unused-indexes`), explicit column-level ACL privilege grants via `aclexplode(attacl)` (`object-table-column-grants`), and column value-shape pattern profiles collapsing uppercase letters, lowercase letters, and digits (`object-column-pattern-profile`). Feature `141` adds all four offline draft SQL builders with strict identifier/NUL validation and relation-kind gating.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo Autovacuum Thresholds, Unused Indexes, Column Grants & Pattern Profile SQL Drafts (`P1`)

When focused on Objects with an eligible relation or column selected and runtime idle, invoking `object-table-autovacuum-thresholds`, `object-table-unused-indexes`, `object-table-column-grants`, or `object-column-pattern-profile` inserts the quoted, SQL-escaped, `MAX_OBJECT_SQL_BYTES`-bounded query into the active SQL editor as one atomic undo step without executing SQL. Ineligible selections (such as `object-table-autovacuum-thresholds` or `object-table-unused-indexes` on views) are hidden from available discovery and refuse cleanly if invoked directly.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST implement `build_table_autovacuum_thresholds_sql`, `build_table_unused_indexes_sql`, `build_table_column_grants_sql`, and `build_column_pattern_profile_sql` (`src/query/object_sql/tests.rs`).
- **FR-002**: `Action::{ObjectTableAutovacuumThresholds, ObjectTableUnusedIndexes, ObjectTableColumnGrants, ObjectColumnPatternProfile}` and `ObjectQuickSqlKind::{TableAutovacuumThresholds, TableUnusedIndexes, TableColumnGrants, ColumnPatternProfile}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated SQL statements cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
