# Feature Specification: Statement EXPLAIN (ANALYZE, BUFFERS), Row JSON, Distinct Count & OFFSET Ops (`128`)

**Feature Branch**: `feat/m82-statement-explain-analyze-buffers-row-json-distinct-count-and-offset-ops`
**Created**: 2026-12-15
**Status**: Complete

## Overview

When authoring and diagnosing PostgreSQL statements offline alongside `wrap-statement-in-explain-json`, `wrap-statement-in-json-pretty`, `wrap-statement-in-count`, and `toggle-statement-fetch-first`, operators routinely need actual buffer-aware execution plans via `EXPLAIN (ANALYZE, BUFFERS)`, per-row JSONB conversion (`SELECT to_jsonb(sub.*) AS row_json FROM (...) AS sub`), deduplicated vs total row cardinality checks (`SELECT count(DISTINCT sub.*) AS distinct_rows, count(*) AS total_rows FROM (...) AS sub`), and composable pagination toggling via `OFFSET 100` without touching neighboring statements. Feature `128` adds `wrap-statement-in-explain-analyze-buffers`, `wrap-statement-in-row-json`, `wrap-statement-in-distinct-count`, and `toggle-statement-offset`.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo EXPLAIN (ANALYZE, BUFFERS) / Row JSON / Distinct Count Wraps & OFFSET Toggle (`P1`)

When focused on Editor with SQL text and idle runtime, invoking `wrap-statement-in-explain-analyze-buffers`, `wrap-statement-in-row-json`, `wrap-statement-in-distinct-count`, or `toggle-statement-offset` transforms only the statement containing the caret as one atomic undo step while preserving sibling statements, leading comments, and `MAX_STATEMENT_OP_BYTES`. Unsupported shapes (DML/DDL for query wraps, already-`EXPLAIN` or DDL for `EXPLAIN (ANALYZE, BUFFERS)`, non-query statements for `OFFSET`, or `OFFSET` queries with `FETCH`/`FOR UPDATE`/non-trailing `OFFSET`/duplicate `OFFSET`) refuse cleanly without mutating the buffer or emitting SQL effects.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST extend `StatementOpError` and `WrapKind` and implement `wrap_statement_in_explain_analyze_buffers_at`, `wrap_statement_in_row_json_at`, `wrap_statement_in_distinct_count_at`, and `toggle_statement_offset_at` (`src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{WrapStatementInExplainAnalyzeBuffers, WrapStatementInRowJson, WrapStatementInDistinctCount, ToggleStatementOffset}` and `StatementTransformKind` variants MUST wire cleanly across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four transformed statement shapes cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
