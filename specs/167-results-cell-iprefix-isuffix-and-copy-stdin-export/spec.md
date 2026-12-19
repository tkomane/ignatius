# Feature Specification: Results Cell Case-Insensitive Prefix & Suffix ILIKE and COPY FROM STDIN Export (`167`)

**Feature Branch**: `feat/m121-results-cell-iprefix-isuffix-and-copy-stdin-export`
**Created**: 2026-12-17
**Status**: Complete

## Overview

Extending retained Results Grid SQL drafting and opt-in clipboard exports in `src/query/copy_sql.rs`, Feature `167` adds case-insensitive prefix (`WHERE "col" ILIKE 'escaped%' ESCAPE '\'`, `insert-cell-iprefix-clause`) and suffix (`WHERE "col" ILIKE '%escaped' ESCAPE '\'`, `insert-cell-isuffix-clause`) predicate builders, single-row PostgreSQL `COPY ... FROM STDIN;` text-format export (`copy-row-copy-stdin`), and bounded multi-row PostgreSQL `COPY ... FROM STDIN;` text-format export (`copy-table-copy-stdin`).

## User Scenarios and Testing

### User Story 1 - Results Cell ILIKE Prefix/Suffix Predicates & COPY FROM STDIN Export (`P1`)

While Results is focused with a retained query result, an operator can draft case-insensitive prefix or suffix `ILIKE` `WHERE` predicates from non-null, non-empty cells (`insert-cell-iprefix-clause`, `insert-cell-isuffix-clause`) as one undoable editor edit, and stage single-row or bounded multi-row PostgreSQL `COPY ... FROM STDIN;` text-format blocks (`copy-row-copy-stdin`, `copy-table-copy-stdin`) via value-free OSC 52 confirmation review.

## Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST implement `build_cell_iprefix_clause`, `build_cell_isuffix_clause`, `escape_copy_text_field`, `render_copy_stdin_rows`, `build_row_copy_stdin`, and `build_table_copy_stdin` with wildcard/quote/COPY-text escaping (`\\`, `\t`, `\n`, `\r`, `\b`, `\f`, `\v`, `\.` as `\\.`), `\N` for `NULL`, empty string preserved as empty field, NUL-byte refusal, 1 MiB bounds, and unit tests in `src/query/copy_sql/tests.rs`.
- **FR-002**: `Action::{InsertCellIprefixClause, InsertCellIsuffixClause, CopyRowCopyStdin, CopyTableCopyStdin}`, `CopyKind::{RowCopyStdin, TableCopyStdin}`, and `CellWherePredicate::{Iprefix, Isuffix}` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify live case-insensitive `ILIKE` prefix/suffix queries and `COPY ... FROM STDIN;` formatting against PostgreSQL 18.7 (`public.orders`).
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
