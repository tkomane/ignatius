# Feature Specification: Object Tree Invalid Indexes, HOT Updates, Column Storage & Column Non-ASCII SQL (`151`)

**Feature Branch**: `feat/m105-object-invalid-indexes-hot-updates-column-storage-and-column-non-ascii-sql`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending Object Tree quick SQL generation in `src/query/object_sql.rs`, Feature `151` adds four non-executing PostgreSQL 14-18 audit builders for the Object Tree: invalid/unready/dead index detection (`object-table-invalid-indexes`), heap-only tuple update ratio and fillfactor inspection (`object-table-hot-updates`), per-column TOAST storage/compression/type alignment inspection (`object-table-column-storage`), and non-ASCII/control character row detection (`object-column-non-ascii`).

## User Scenarios and Testing

### User Story 1 - Non-Executing Storage, Index Health & Encoding Audits (`P1`)

When focused on an eligible relation or column in the Object Tree, invoking any of `object-table-invalid-indexes`, `object-table-hot-updates`, `object-table-column-storage`, or `object-column-non-ascii` validates identifiers, builds an injection-safe `search_path`-qualified SQL draft, inserts it into the SQL editor as one atomic undo step, transfers focus to Editor, and never executes SQL automatically.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST implement `build_table_invalid_indexes_sql`, `build_table_hot_updates_sql`, `build_table_column_storage_sql`, and `build_column_non_ascii_sql` (`src/query/object_sql/tests.rs`).
- **FR-002**: `Action::{ObjectTableInvalidIndexes, ObjectTableHotUpdates, ObjectTableColumnStorage, ObjectColumnNonAscii}` and `ObjectQuickSqlKind::{TableInvalidIndexes, TableHotUpdates, TableColumnStorage, ColumnNonAscii}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated SQL queries cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
