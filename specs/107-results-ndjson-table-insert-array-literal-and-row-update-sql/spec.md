# Feature Specification: Results NDJSON Copy, Multi-Row INSERT Copy, Column ARRAY Literal, and Row UPDATE SQL (`107`)

**Feature Branch**: `feat/m61-results-ndjson-table-insert-array-literal-and-row-update-sql`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When working with retained PostgreSQL result tables in Ignatius alongside `copy-table-tsv`, `insert-row-where-clause`, `insert-row-jsonb-literal`, and `copy-column-in-list`, operators frequently need bounded NDJSON line export (`copy-table-ndjson`), bounded multi-row `INSERT INTO ... VALUES (...), (...);` SQL export (`copy-table-insert-sql`), column `ARRAY[...]` literals from distinct visible values (`insert-column-array-literal`), and single-undo `UPDATE ... SET ... WHERE ...;` SQL keyed by the selected column (`insert-row-update-sql`).

## User Scenarios and Testing

### User Story 1 - Results NDJSON, Multi-Row INSERT, ARRAY Literal & Row UPDATE Drafting (`P1`)

When Results is focused on an available retained result set, `copy-table-ndjson` and `copy-table-insert-sql` project visible columns/rows up to `MAX_TABLE_COPY_ROWS` and route sanitized payloads through opt-in OSC 52 confirmation review (`CopyKind::TableNdjson`, `CopyKind::TableInsertSql`). `insert-column-array-literal` and `insert-row-update-sql` draft properly quoted/escaped `ARRAY[...]` and `UPDATE ... SET ... WHERE ...;` SQL into the active editor as one undoable edit without executing any database statements. With one source relation, `INSERT` and `UPDATE` name its columns rather than result aliases and refuse a named column that is not one plain column of it.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST implement `build_table_ndjson`, `build_table_insert_sql`, `build_column_array_literal`, and `build_row_update_sql` (+ unit tests in `src/query/copy_sql/tests.rs`), enforcing NUL refusal, escaping, and `MAX_COPY_SQL_BYTES`.
- **FR-002**: `Action::{CopyTableAsNdjson, CopyTableAsInsertSql, InsertColumnArrayLiteral, InsertRowUpdateSql}` and `CopyKind::{TableNdjson, TableInsertSql}` MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify live PostgreSQL execution of the generated multi-row INSERT, `ARRAY[...]` predicate (`= ANY (...)`), row `UPDATE`, and valid NDJSON rows.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
