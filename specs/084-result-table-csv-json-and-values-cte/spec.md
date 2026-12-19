# Feature Specification: Result Table CSV/JSON Copy, Column Values Copy, and VALUES CTE (`084`)

**Feature Branch**: `feat/m38-result-table-csv-json-values-cte`
**Created**: 2026-12-13
**Status**: Complete

## Overview

Results currently supports copying individual cells, single rows (`copy-row-json`, `copy-row-csv`, `copy-row-markdown`), visible Markdown tables (`copy-table-markdown`), and single-row `INSERT` templates (`insert-row-sql`). Copying whole filtered/sorted tables as RFC 4180 CSV or JSON arrays, copying one column's visible non-NULL values, or turning retained rows into an offline `WITH sample (...) AS (VALUES ...)` CTE still require exporting to a file or manual SQL assembly. This feature adds four offline retained-result actions bounded by `MAX_TABLE_COPY_ROWS = 200` and `MAX_COPY_SQL_BYTES = 1 MiB`: `copy-table-csv`, `copy-table-json`, `copy-column-values`, and `insert-values-cte`.

## User Scenarios and Testing

### User Story 1 - Copy Visible Retained Table as CSV/JSON or Single-Column Values (Priority: P1)

An operator with focus in Results invokes `copy-table-csv`, `copy-table-json`, or `copy-column-values`. Respecting hidden columns, active structured filters, and local grid sort, Ignatius builds up to `200` visible rows (or non-NULL column values) <= `1 MiB` and routes through opt-in `[clipboard] osc52 = true` value-free confirmation review (never exposing cell values in the review overlay). Changing column selection before confirming `copy-column-values` rejects the pending candidate as stale.

### User Story 2 - Draft Offline `WITH sample (...) AS (VALUES ...)` CTE From Visible Results (Priority: P1)

An operator with focus in Results invokes `insert-values-cte` to insert a valid PostgreSQL `WITH sample ("col1", ...) AS (VALUES ...) SELECT * FROM sample;` statement into the active SQL editor as a single undoable edit without executing anything against PostgreSQL.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST export `MAX_TABLE_COPY_ROWS = MAX_MARKDOWN_COPY_ROWS`, `build_table_csv`, `build_table_json`, `build_column_values`, and `build_values_cte` with sidecar tests in `src/query/copy_sql/tests.rs`.
- **FR-002**: `CopyKind::{TableCsv, TableJson, ColumnValues}` MUST render strictly value-free `Kind::Copy` prompts in `src/ui/review.rs` and validate freshness (including `selected_column` for `ColumnValues`) in `copy_payload_for_candidate`.
- **FR-003**: `Action::{CopyTableAsCsv, CopyTableAsJson, CopyColumnValues, InsertValuesCte}` MUST register in `message.rs`, `ui/keymap.rs` (`copy-table-csv`, `copy-table-json`, `copy-column-values`, `insert-values-cte`), `"Results"` discovery, Command Palette (without matching `"Insert INSERT INTO"`), and `update.rs`.
- **FR-004**: Docs (`keymap.md`, `compatibility.md`, `roadmap.md`, `agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
