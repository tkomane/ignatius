# Feature Specification: Object Tree Health Stats, Index Usage, NULL Check, and Analyze SQL (`095`)

**Feature Branch**: `feat/m49-object-stats-index-usage-null-check-and-analyze`
**Created**: 2026-12-13
**Status**: Complete

## Overview

When investigating slow plans or bloated tables in PostgreSQL, operators routinely inspect `pg_stat_user_tables` scan/tuple/analyze counters (`object-table-stats`), inspect `pg_stat_user_indexes` index scan counts and sizes (`object-index-usage`), quantify NULL coverage on a selected column (`object-column-null-check`), or draft `ANALYZE VERBOSE "schema"."name";` (`object-analyze-template`). This feature adds those four offline, single-undo, non-executing Object Tree SQL template builders and actions and verifies the generated SQL against live PostgreSQL 18.7 (and 14-18 in CI).

## User Scenarios and Testing

### User Story 1 - Relation Stats, Index Usage & ANALYZE Template (Priority: P1)

When Objects has focus on a table, partitioned table, or materialized view (or one of its child columns), `object-table-stats` drafts a `pg_stat_user_tables` query filtered by single-quote-escaped `schemaname` and `relname`, `object-index-usage` drafts a `pg_stat_user_indexes` query ordered by `idx_scan DESC, indexrelname ASC` with `pg_size_pretty(pg_relation_size(indexrelid))`, and `object-analyze-template` drafts `ANALYZE VERBOSE "schema"."name";`, each focusing the editor as one undoable edit without executing SQL (leaving normal PROD/read-only guards active if the operator runs it). Views, sequences, functions, extensions, and schemas refuse cleanly.

### User Story 2 - Selected Column NULL Coverage Check (Priority: P1)

When Objects has focus on a child column node under a queryable relation, `object-column-null-check` drafts `SELECT count(*) AS total_rows, count("col") AS non_null_rows, count(*) - count("col") AS null_rows, round(100.0 * (count(*) - count("col")) / NULLIF(count(*), 0), 2) AS null_pct FROM "schema"."name";` as a single undoable edit without executing SQL.

## Requirements

- **FR-001**: `src/query/object_sql.rs` (+ sidecar `src/query/object_sql/tests.rs`) MUST add `build_table_stats_sql`, `build_index_usage_sql`, `build_column_null_check_sql`, and `build_analyze_template_sql` enforcing `MAX_OBJECT_SQL_BYTES = 1 MiB` and escaping quotes/identifiers cleanly.
- **FR-002**: `Action::{ObjectTableStats, ObjectIndexUsage, ObjectColumnNullCheck, ObjectAnalyzeTemplate}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with zero side-effect execution and discovery/reducer tests.
- **FR-003**: Generated SQL MUST execute cleanly against live PostgreSQL in `tests/postgres_integration.rs`.
- **FR-004**: Governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
