# Feature Specification: Results Table Upsert, Typed VALUES CTE and CREATE TABLE Exports (`172`)

**Feature Branch**: `feat/m126-results-table-upsert-typed-values-cte-and-create-table-exports`
**Created**: 2026-12-17
**Status**: Implemented, full verify and hosted CI pending

## Overview

Three opt-in OSC 52 exports of the visible retained result: `copy-table-upsert-sql`, `copy-table-typed-values-cte` and `copy-table-create-table-sql`. Each passes the value-free copy review and executes nothing.

## User Scenarios and Testing

### User Story 1 - Carry a result to another table or database (`P1`)

With Results focused, an operator copies the displayed rows as a keyed upsert, as a CTE that keeps the column types, or as the `CREATE TABLE` that matches the result shape.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST build the three statements with quoted identifiers and type names, standard string literals, NUL refusal and the 1 MiB cap.
- **FR-002**: The upsert and `CREATE TABLE` exports MUST take a known table's column names from the source-column mapper, never from result labels. The upsert MUST refuse when a visible column is not one plain source column or a source column repeats. `CREATE TABLE` then uses `"table_name"` with the result labels. Without one source relation both use that placeholder.
- **FR-003**: Hidden columns, displayed row order and the 200 row cap MUST be honoured. The upsert key is the cursor column; a hidden cursor column is unavailable, and a NULL or repeated key is refused.
- **FR-004**: Missing types, pseudo-types and types whose input function accepts nothing (`record`, `void`, `unknown`, `cstring`, `anyarray`, `anycompatiblearray`, `gtsvector`, `pg_node_tree` and the statistics and BRIN summary types, plus their array forms) MUST be refused.
- **FR-005**: A builder refusal MUST be reported in its own words. Only a size overrun is reported as too large.
- **FR-006**: `Action::{CopyTableUpsertSql, CopyTableTypedValuesCte, CopyTableCreateTableSql}` MUST be wired through the keymap, discovery, review and reducer, with no default chord.
- **FR-007**: The upsert MUST be refused when a visible float or geometric column (or array of one, or a column of unknown type) belongs to a result received, or now viewed, with the tracked `extra_float_digits` below 1. The typed CTE and `CREATE TABLE` reviews MUST say so instead. The earlier `insert-row-update-sql` and `insert-row-upsert-sql` drafts, and `insert-row-delete-sql` with such a key, MUST refuse the same way, as MUST the reviewed cell `UPDATE` when a primary-key column is affected. `INSERT` and `COPY` output is a documented limitation.

## Honest limits

- The upsert key is assumed unique and is not checked. PostgreSQL rejects the statement without a matching unique index, and rejects generated or `GENERATED ALWAYS` identity columns.
- With the `"table_name"` placeholder the column names are result labels and must be edited.
- Types are bare `pg_type` names: no typmod, and a domain column is described by the server as its base type.
- A user type must be on the reader's `search_path`; a same-named type found earlier on it would be used instead.
- `CREATE TABLE` is shape only: no `NOT NULL`, defaults, keys or indexes. It needs at least one displayed row, and names the source table, so it is meant for another database.
- Values are the server's text under the session's output settings, and literals assume `standard_conforming_strings = on`.
- A typed `SET extra_float_digits` is not tracked, so its rounding is neither refused nor flagged.
