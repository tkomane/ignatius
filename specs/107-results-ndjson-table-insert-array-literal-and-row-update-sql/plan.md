# Implementation Plan: Results NDJSON Copy, Multi-Row INSERT Copy, Column ARRAY Literal, and Row UPDATE SQL (`107`)

**Branch**: `feat/m61-results-ndjson-table-insert-array-literal-and-row-update-sql` | **Date**: 2026-12-14 | **Spec**: `specs/107-results-ndjson-table-insert-array-literal-and-row-update-sql/spec.md`

## Architecture Decisions

1. **Shared Target Formatting & Bounded Output**: Extract `format_sql_target` in `src/query/copy_sql.rs` shared by `build_row_insert`, `build_table_insert_sql`, and `build_row_update_sql`, enforcing `MAX_COPY_SQL_BYTES` across all builders.
2. **Projected Visible Grid & Inferred Relation**: Project hidden/reordered columns via `project_visible_table` / `project_visible_row_columns` and infer the target table from `model.last_sql` via `parse_update_source` (falling back safely to `"table_name"`).
3. **OSC 52 Review & Offline Single Undo**: Route `CopyTableAsNdjson` and `CopyTableAsInsertSql` through the value-free opt-in OSC 52 confirmation gate, and insert `ARRAY[...]` and `UPDATE ...` drafts via `edit_editor` without issuing SQL effects.
