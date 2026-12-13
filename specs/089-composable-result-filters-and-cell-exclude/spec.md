# Feature Specification: Composable Result Filters, Cell Exclude, and Column NULL Filters (`089`)

**Feature Branch**: `feat/m43-composable-result-filters`
**Created**: 2026-12-13
**Status**: Complete

## Overview

When triaging large retained PostgreSQL result sets locally in the Results pane, operators often need to stack negative exclusions (`exclude-by-cell`), filter for missing vs populated column values (`filter-column-null`, `filter-column-not-null`), clear an active filter while keeping the active row selected (`clear-result-filter`), or match prefixes/suffixes, empty strings vs `NULL`, and inclusive numeric bounds (`col:^prefix`, `col:$suffix`, `col:empty`, `col:!empty`, `col:min..max`) without re-executing SQL.

## User Scenarios and Testing

### User Story 1 - Rich In-Memory Structured Filter Operators (Priority: P1)

In the Results filter bar (`/`), operators can narrow retained rows locally using `col:^prefix` (case-insensitive prefix, non-NULL), `col:$suffix` (case-insensitive suffix, non-NULL), `col:empty` / `col:!empty` (explicitly distinguishing empty `""` strings from SQL `NULL`), and `col:min..max` (inclusive finite numeric range, including negative values, rejecting malformed/reversed bounds safely).

### User Story 2 - Composable Cell Exclude, Column NULL/NOT NULL, and Filter Clear Actions (Priority: P1)

In Results focus without an open plan or active query, operators can trigger `exclude-by-cell` (appending `col:!=val` or `col:!null`), `filter-column-null` (appending `col:null`), and `filter-column-not-null` (appending `col:!null`) idempotently within `MAX_FILTER_TERMS = 16` and `MAX_FILTER_LEN = 1024`, or `clear-result-filter` to clear the filter while preserving the selected source row.

## Requirements

- **FR-001**: `src/app/result_filter.rs` MUST extend `ColumnFilterOp` with `StartsWith`, `EndsWith`, `IsEmpty`, `IsNotEmpty`, and `NumericRange { min, max }`, update `has_explicit_column_operator` / `parse_column_op`, and add `build_cell_exclude_expression`, `build_column_null_expression`, and `append_filter_term` (+ sidecar `src/app/result_filter/tests.rs`).
- **FR-002**: `Action::{ExcludeBySelectedCell, FilterColumnNull, FilterColumnNotNull, ClearResultFilter}` (`exclude-by-cell`, `filter-column-null`, `filter-column-not-null`, `clear-result-filter`) MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with zero database or editor side effects.
- **FR-003**: Docs (`keymap.md`, `compatibility.md`, `roadmap.md`, `agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
