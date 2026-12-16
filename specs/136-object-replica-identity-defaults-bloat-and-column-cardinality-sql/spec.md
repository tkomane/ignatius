# Feature Specification: Object Tree Replica Identity, Column Defaults, Bloat Estimate & Column Cardinality SQL (`136`)

**Feature Branch**: `feat/m90-object-replica-identity-defaults-bloat-and-column-cardinality-sql`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When inspecting PostgreSQL relations in the Object Tree alongside `object-table-inheritance`, `object-table-comments`, `object-table-referencing-views`, and `object-column-case-conflicts`, operators frequently inspect table replication identity, persistence, and row-level security flags (`object-table-replica-identity`), full column defaults, `NOT NULL`, `GENERATED`, and `IDENTITY` definitions (`object-table-column-defaults`), heap size, dead tuple percentages, and vacuum/analyze timestamps (`object-table-bloat-estimate`), and per-column distinct count, selectivity percentage, uniqueness, and duplicate-row counts (`object-column-cardinality`). Feature `136` adds all four offline draft SQL builders with strict identifier/NUL validation and relation-kind gating.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo Replica Identity, Column Defaults, Bloat & Cardinality SQL Drafts (`P1`)

When focused on Objects with an eligible relation or column selected and runtime idle, invoking `object-table-replica-identity`, `object-table-column-defaults`, `object-table-bloat-estimate`, or `object-column-cardinality` inserts the quoted, SQL-escaped, `MAX_OBJECT_SQL_BYTES`-bounded query into the active SQL editor as one atomic undo step without executing SQL. Ineligible selections (such as `object-table-replica-identity` or `object-table-bloat-estimate` on views) are hidden from available discovery and refuse cleanly if invoked directly.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST implement `build_table_replica_identity_sql`, `build_table_column_defaults_sql`, `build_table_bloat_estimate_sql`, and `build_column_cardinality_sql` (`src/query/object_sql/tests.rs`).
- **FR-002**: `Action::{ObjectTableReplicaIdentity, ObjectTableColumnDefaults, ObjectTableBloatEstimate, ObjectColumnCardinality}` and `ObjectQuickSqlKind::{TableReplicaIdentity, TableColumnDefaults, TableBloatEstimate, ColumnCardinality}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated SQL statements cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
