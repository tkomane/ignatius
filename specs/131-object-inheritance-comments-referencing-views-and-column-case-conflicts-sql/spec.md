# Feature Specification: Object Tree Inheritance, Comments, Referencing Views & Column Case Conflicts SQL (`131`)

**Feature Branch**: `feat/m85-object-inheritance-comments-referencing-views-and-column-case-conflicts-sql`
**Created**: 2026-12-15
**Status**: Complete

## Overview

When inspecting PostgreSQL relations in the Object Tree alongside `object-table-publications`, `object-table-extended-stats`, `object-table-index-io`, and `object-column-whitespace-check`, operators frequently audit table inheritance hierarchies (`pg_inherits` parents and children via `object-table-inheritance`), relation and column catalog descriptions (`pg_description` via `object-table-comments`), views and materialized views referencing the selected relation (`pg_depend` + `pg_rewrite` via `object-table-referencing-views`), and case-only string collisions inside a column (`lower(col::text)` via `object-column-case-conflicts`). Feature `131` adds all four draft SQL builders with strict identifier/NUL validation and relation-kind gating.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo Object Tree Inheritance/Comments/Referencing Views/Case Conflicts SQL Drafts (`P1`)

When focused on Objects with an eligible relation or column selected and runtime idle, invoking `object-table-inheritance`, `object-table-comments`, `object-table-referencing-views`, or `object-column-case-conflicts` inserts the quoted, SQL-escaped, `MAX_OBJECT_SQL_BYTES`-bounded query into the active SQL editor as one atomic undo step without executing SQL. Ineligible selections (such as `object-table-inheritance` on views or materialized views) are hidden from available discovery and refuse cleanly if invoked directly.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST implement `build_table_inheritance_sql`, `build_table_comments_sql`, `build_table_referencing_views_sql`, and `build_column_case_conflicts_sql` (`src/query/object_sql/tests.rs`).
- **FR-002**: `Action::{ObjectTableInheritance, ObjectTableComments, ObjectTableReferencingViews, ObjectColumnCaseConflicts}` and `ObjectQuickSqlKind::{TableInheritance, TableComments, TableReferencingViews, ColumnCaseConflicts}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated SQL statements cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
