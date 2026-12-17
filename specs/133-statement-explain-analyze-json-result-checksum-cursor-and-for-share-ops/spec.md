# Feature Specification: Statement EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON), Result Checksum, Cursor & FOR SHARE Ops (`133`)

**Feature Branch**: `feat/m87-statement-explain-analyze-json-result-checksum-cursor-and-for-share-ops`
**Created**: 2026-12-15
**Status**: Complete

## Overview

When authoring and auditing PostgreSQL queries offline alongside `wrap-statement-in-explain-analyze-buffers`, `wrap-statement-in-row-json`, `wrap-statement-in-distinct-count`, and `toggle-statement-offset`, operators routinely wrap statements in machine-readable execution plans (`EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)`), compute order-independent MD5 result checksums across rows (`SELECT count(*) AS row_count, md5(COALESCE(string_agg(md5(sub.*::text), '' ORDER BY sub.*::text), '')) AS result_md5 FROM (...) AS sub`), wrap queries in explicit read cursors (`DECLARE ignatius_cur CURSOR FOR ...`), and toggle shared row locks (`FOR SHARE`) cleanly without touching neighboring statements. Feature `133` adds `wrap-statement-in-explain-analyze-json`, `wrap-statement-in-result-checksum`, `wrap-statement-in-declare-cursor`, and `toggle-statement-for-share`.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo EXPLAIN JSON+, Result Checksum, Cursor Wraps & FOR SHARE Toggle (`P1`)

When focused on Editor with SQL text and idle runtime, invoking `wrap-statement-in-explain-analyze-json`, `wrap-statement-in-result-checksum`, `wrap-statement-in-declare-cursor`, or `toggle-statement-for-share` transforms only the statement containing the caret as one atomic undo step while preserving sibling statements, leading comments, and `MAX_STATEMENT_OP_BYTES`. Unsupported shapes (DDL/already-`EXPLAIN` for `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)`, DML/DDL for query wraps and `FOR SHARE`, or queries with `FOR UPDATE` / targeted `FOR SHARE OF`) refuse cleanly without mutating the buffer or emitting SQL effects.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST extend `StatementOpError` and `WrapKind` and implement `wrap_statement_in_explain_analyze_json_at`, `wrap_statement_in_result_checksum_at`, `wrap_statement_in_declare_cursor_at`, and `toggle_statement_for_share_at` (`src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{WrapStatementInExplainAnalyzeJson, WrapStatementInResultChecksum, WrapStatementInDeclareCursor, ToggleStatementForShare}` and `StatementTransformKind` variants MUST wire cleanly across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four transformed statement shapes cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
