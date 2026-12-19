# Feature Specification: Object Tree Controls, Duplicates, Locks, and Index SQL (`098`)

**Feature Branch**: `feat/m52-object-tree-controls-duplicates-locks-and-index-sql`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When navigating large PostgreSQL schemas in the Objects tree, operators often expand many nested schemas/tables or narrow the tree with `/` filters, inspect duplicate values on a column, investigate active relation locks via `pg_locks` + `pg_stat_activity`, or draft safe concurrent index creation SQL. Feature `098` adds five offline, non-executing Object Tree controls and quick-SQL builders: `object-collapse-all`, `clear-object-filter`, `object-column-duplicates`, `object-table-locks`, and `object-create-index-template`.

## User Scenarios and Testing

### User Story 1 - Collapse Expanded Tree & Clear Active Filter (`P1`)

- When Objects is visible and has expanded nodes, `object-collapse-all` recursively collapses every expanded branch while preserving root focus and reporting how many branches collapsed.
- When Objects has an active `/` tree filter, `clear-object-filter` clears `tree.filter` and keeps the selected node (or its closest visible ancestor) focused without hitting the database.

### User Story 2 - Column Duplicates, Relation Locks & Concurrent Index Template (`P1`)

- When Objects focuses a column under a queryable relation, `object-column-duplicates` drafts a `GROUP BY "col" HAVING count(*) > 1 ORDER BY duplicate_count DESC, "col" ASC LIMIT 100;` query as one undoable editor edit without executing SQL.
- When Objects focuses a table, partitioned table, or materialized view (or its child column), `object-table-locks` drafts a `pg_locks` JOIN `pg_stat_activity` query filtered by single-quote-escaped `'"schema"."name"'::regclass`.
- When Objects focuses a column under a table, partitioned table, or materialized view, `object-create-index-template` drafts `CREATE INDEX CONCURRENTLY "idx_..." ON "schema"."name" ("col");` (or `CREATE INDEX ...` without `CONCURRENTLY` for partitioned parent tables, adhering to PostgreSQL's 63-byte `NAMEDATALEN - 1` identifier limit) as one undoable edit without executing SQL.

## Requirements

- **FR-001**: `src/app/tree.rs` (+ sidecar `src/app/tree/tests.rs`) MUST add `ObjectTree::has_expanded_nodes`, `ObjectTree::collapse_all`, and `ObjectTree::clear_filter`.
- **FR-002**: `src/query/object_sql.rs` (+ sidecar `src/query/object_sql/tests.rs`) MUST add `build_column_duplicates_sql`, `build_table_locks_sql`, and `build_create_index_template_sql` enforcing NUL/empty identifier refusal, 63-byte index name bounds, and `MAX_OBJECT_SQL_BYTES = 1 MiB`.
- **FR-003**: `Action::{ObjectCollapseAll, ClearObjectFilter, ObjectColumnDuplicates, ObjectTableLocks, ObjectCreateIndexTemplate}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and single-undo reducer tests.
- **FR-004**: `tests/postgres_integration.rs` MUST verify duplicate detection, `pg_locks` join query, `CREATE INDEX CONCURRENTLY` on regular tables, and `CREATE INDEX` on partitioned tables against live PostgreSQL.
- **FR-005**: Governed docs MUST stay synced with zero em/en dashes.
