# Feature Specification: Object Tree Rules, Sequences, Dependencies & Column Percentiles SQL (`121`)

**Feature Branch**: `feat/m75-object-rules-sequences-dependencies-and-column-percentiles-sql`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When inspecting PostgreSQL relations in the Object Tree alongside `object-table-indexes`, `object-table-vacuum-status`, `object-table-columns`, and `object-column-length-stats`, operators routinely need non-executing catalog diagnostics for rewrite rules (`object-table-rules`), owned or identity sequences (`object-table-sequences`), dependent views and relations (`object-table-dependencies`), and per-column discrete percentile distributions (`object-column-percentiles`). Feature `121` adds all four draft SQL builders with strict identifier/NUL validation and relation-kind gating.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo Object Tree Rules/Sequences/Dependencies/Percentiles SQL Drafts (`P1`)

When focused on Objects with an eligible relation or column selected and runtime idle, invoking `object-table-rules`, `object-table-sequences`, `object-table-dependencies`, or `object-column-percentiles` inserts the quoted, SQL-escaped, `MAX_OBJECT_SQL_BYTES`-bounded query into the active SQL editor as one atomic undo step without executing SQL. Ineligible selections (such as `object-table-sequences` on views) are hidden from available discovery and refuse cleanly if invoked directly.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST implement `build_table_rules_sql`, `build_table_sequences_sql`, `build_table_dependencies_sql`, and `build_column_percentiles_sql` (`src/query/object_sql/tests.rs`).
- **FR-002**: `Action::{ObjectTableRules, ObjectTableSequences, ObjectTableDependencies, ObjectColumnPercentiles}` and `ObjectQuickSqlKind::{TableRules, TableSequences, TableDependencies, ColumnPercentiles}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated SQL statements cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
