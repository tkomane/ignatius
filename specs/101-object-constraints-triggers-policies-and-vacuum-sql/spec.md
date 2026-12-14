# Feature Specification: Object Constraints, Triggers, Policies, and Vacuum SQL (`101`)

**Feature Branch**: `feat/m55-object-constraints-triggers-policies-and-vacuum-sql`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When inspecting table definitions, write behavior, row-level security, and bloat from the Object Tree alongside `object-table-stats`, `object-index-usage`, `object-table-locks`, and `object-analyze-template`, operators regularly draft non-executing catalog inspections for constraints (`pg_catalog.pg_constraint`), triggers (`pg_catalog.pg_trigger`), RLS policies (`pg_catalog.pg_policies`), and maintenance `VACUUM (VERBOSE, ANALYZE)` statements without running SQL automatically. Feature `101` adds four non-executing Object Tree SQL template actions inserted as a single undoable editor edit.

## User Scenarios and Testing

### User Story 1 - Constraints, Triggers, RLS Policies, and Vacuum SQL Builders (`P1`)

When a supported relation is selected in the Objects tree, `object-table-constraints` (tables and partitioned tables), `object-table-triggers` (tables, partitioned tables, foreign tables, and views), `object-table-policies` (tables and partitioned tables), and `object-vacuum-template` (tables, partitioned tables, and materialized views) draft quoted/escaped SQL into the active editor as a single undoable edit without executing against the server. Unsupported object kinds refuse cleanly with an informative notice while leaving the editor untouched.

## Requirements

- **FR-001**: `src/query/object_sql.rs` (+ `src/query/object_sql/tests.rs`) MUST expose `is_table_relation`, `is_trigger_relation`, `build_table_constraints_sql`, `build_table_triggers_sql`, `build_table_policies_sql`, and `build_vacuum_template_sql` with strict identifier validation, single-quote-escaped literals, and byte cap enforcement.
- **FR-002**: `Action::{ObjectTableConstraints, ObjectTableTriggers, ObjectTablePolicies, ObjectVacuumTemplate}` and `ObjectQuickSqlKind::{TableConstraints, TableTriggers, TablePolicies, VacuumTemplate}` MUST wire cleanly across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with unit, discovery, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four generated SQL templates against live PostgreSQL with real primary-key/check constraints, trigger, and RLS policy metadata plus `VACUUM (VERBOSE, ANALYZE)`.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
