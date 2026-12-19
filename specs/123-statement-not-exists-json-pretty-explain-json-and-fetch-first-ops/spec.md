# Feature Specification: Statement NOT EXISTS, jsonb_pretty, EXPLAIN JSON & FETCH FIRST Ops (`123`)

**Feature Branch**: `feat/m77-statement-not-exists-json-pretty-explain-json-and-fetch-first-ops`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When authoring and inspecting PostgreSQL statements offline alongside `wrap-statement-in-exists`, `wrap-statement-in-json-agg`, `toggle-statement-explain`, and `toggle-statement-limit`, operators regularly check emptiness with `SELECT NOT EXISTS (...) AS is_empty`, format query output rows into indented pretty JSON arrays with `jsonb_pretty(COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb))`, inspect raw structured planner JSON via `EXPLAIN (FORMAT JSON)`, and bound query results with SQL-standard `FETCH FIRST 100 ROWS ONLY` without touching neighboring statements. Feature `123` adds `wrap-statement-in-not-exists`, `wrap-statement-in-json-pretty`, `wrap-statement-in-explain-json`, and `toggle-statement-fetch-first`.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo NOT EXISTS / jsonb_pretty / EXPLAIN JSON Wraps & FETCH FIRST Toggle (`P1`)

When focused on Editor with SQL text and idle runtime, invoking `wrap-statement-in-not-exists`, `wrap-statement-in-json-pretty`, `wrap-statement-in-explain-json`, or `toggle-statement-fetch-first` transforms only the statement containing the caret as one atomic undo step while preserving all sibling statements, leading comments, and `MAX_STATEMENT_OP_BYTES`. Unsupported shapes (such as DML/DDL for query wraps, already-`EXPLAIN` or DDL for `EXPLAIN (FORMAT JSON)`, non-query statements for `FETCH FIRST`, or queries combining `LIMIT`/`OFFSET`/`FOR UPDATE`/`WITH TIES`/non-simple `FETCH` in `ComplexFetchClause`) refuse cleanly with clear notices without mutating the buffer or issuing SQL effects.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST extend `StatementOpError` and `WrapKind` and implement `wrap_statement_in_not_exists_at`, `wrap_statement_in_json_pretty_at`, `wrap_statement_in_explain_json_at`, and `toggle_statement_fetch_first_at` (`src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{WrapStatementInNotExists, WrapStatementInJsonPretty, WrapStatementInExplainJson, ToggleStatementFetchFirst}` and `StatementTransformKind` variants MUST wire cleanly across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four transformed statement shapes cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
