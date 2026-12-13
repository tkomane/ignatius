# Feature Specification: Object Tree Latest-Rows, Column Distribution/Distinct, and Relation-Size SQL Builders (`090`)

**Feature Branch**: `feat/m44-object-column-analytics-and-size-sql`
**Created**: 2026-12-13
**Status**: Complete

## Overview

When exploring tables, views, or child columns in the Object Tree, operators regularly inspect the newest rows (`ORDER BY ... DESC LIMIT 100`), check value distributions (`GROUP BY ... ORDER BY row_count DESC LIMIT 100`) or distinct values on a specific column (`SELECT DISTINCT ... ORDER BY ... LIMIT 100`), or check relation storage size (`pg_total_relation_size`, `pg_relation_size`, `pg_indexes_size`). This feature adds four offline, single-undo, zero-execution Object Tree SQL template builders and actions (`object-select-latest`, `object-column-distribution`, `object-column-distinct`, `object-table-size`).

## User Scenarios and Testing

### User Story 1 - Latest Rows & Relation Storage Size SQL from Object Tree (Priority: P1)

When Objects has focus on an expanded table/view/materialized/partitioned/foreign relation with loaded columns, `object-select-latest` drafts a quoted `SELECT ... FROM "schema"."name" ORDER BY ... DESC LIMIT 100;` template into the active editor as a single undoable edit without executing SQL (preferring the selected child column if positioned on a column, otherwise all primary-key columns, otherwise the first loaded column). For tables, partitioned tables, and materialized views (`is_sized_relation`), `object-table-size` drafts a `pg_size_pretty(pg_total_relation_size(...))` / `pg_relation_size(...)` / `pg_indexes_size(...)` query with single-quote-escaped `::regclass` literals.

### User Story 2 - Column Value Distribution & Distinct Values SQL (Priority: P1)

When Objects focus sits on a child `NodeKind::Column` under a queryable relation (`selected_column_with_parent`), `object-column-distribution` drafts a `SELECT "col", count(*) AS row_count FROM "schema"."name" GROUP BY "col" ORDER BY row_count DESC LIMIT 100;` query, and `object-column-distinct` drafts `SELECT DISTINCT "col" FROM "schema"."name" ORDER BY "col" LIMIT 100;`, focusing the Editor without touching PostgreSQL.

## Requirements

- **FR-001**: `src/app/tree.rs` MUST implement `ObjectTree::selected_column_with_parent` (+ sidecar `src/app/tree/tests.rs`), and `src/query/object_sql.rs` MUST implement `is_sized_relation`, `build_select_latest_sql`, `build_column_distribution_sql`, `build_column_distinct_sql`, and `build_relation_size_sql` (+ sidecar `src/query/object_sql/tests.rs`).
- **FR-002**: `Action::{ObjectSelectLatest, ObjectColumnDistribution, ObjectColumnDistinct, ObjectTableSize}` (`object-select-latest`, `object-column-distribution`, `object-column-distinct`, `object-table-size`) MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` without executing SQL.
- **FR-003**: Docs (`keymap.md`, `compatibility.md`, `roadmap.md`, `agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
