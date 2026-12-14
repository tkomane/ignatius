# Implementation Plan: Object Tree Grants, I/O Stats, Partitions, and Column Planner Stats SQL (`106`)

**Branch**: `feat/m60-object-grants-io-partitions-and-column-stats-sql` | **Date**: 2026-12-14 | **Spec**: `specs/106-object-grants-io-partitions-and-column-stats-sql/spec.md`

## Architecture Decisions

1. **Pure SQL Builders**: Implement `build_table_grants_sql`, `build_table_io_stats_sql`, `build_table_partitions_sql`, and `build_column_stats_sql` in `src/query/object_sql.rs` reusing `validate_table`, `validate_identifier`, `regclass_literal(schema, name, true)`, `escape_sql_string`, and `check_byte_cap`.
2. **Relation & Selection Gating**: Gate `ObjectTableGrants` via `is_queryable_relation`, `ObjectTableIoStats` via `is_sized_relation`, `ObjectTablePartitions` via `is_table_relation`, and `ObjectColumnStats` via `selected_column_with_parent` + `is_sized_relation` in both `discovery.rs` and `update.rs`.
3. **Offline Single-Undo Delivery**: Route all four actions through `insert_object_quick_sql` so drafts land in the active editor as a single undo step without database side effects.
