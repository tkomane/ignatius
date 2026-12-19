# Implementation Plan: Object Tree Latest-Rows, Column Distribution/Distinct, and Relation-Size SQL Builders (`090`)

**Branch**: `feat/m44-object-column-analytics-and-size-sql`
**Spec**: `specs/090-object-column-analytics-and-size-sql/spec.md`

## Summary

Add `TreeState::selected_column_with_parent` (`src/app/tree.rs`), add `is_sized_relation`, `build_select_latest_sql`, `build_column_distribution_sql`, `build_column_distinct_sql`, and `build_relation_size_sql` (`src/query/object_sql.rs`), and wire `object-select-latest`, `object-column-distribution`, `object-column-distinct`, and `object-table-size` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`. Verify with unit, discovery, reducer, `documentation_matches_the_build`, `workflow_contract`, `xtask verify`, and `xtask security`.
