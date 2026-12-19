# Feature Specification: Statement EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON), Duplicate Rows, Temp Table ON COMMIT DROP & FOR NO KEY UPDATE Ops (`138`)

**Feature Branch**: `feat/m92-statement-explain-verbose-settings-duplicate-rows-temp-drop-and-for-no-key-update-ops`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When authoring and auditing PostgreSQL queries offline alongside `wrap-statement-in-explain-analyze-json`, `wrap-statement-in-result-checksum`, `wrap-statement-in-declare-cursor`, and `toggle-statement-for-share`, operators routinely inspect verbose planner output and non-default GUC settings in machine-readable JSON (`EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)`), detect duplicate result rows via `SELECT to_jsonb(sub.*) AS row_json, count(*) AS duplicate_count FROM (...) AS sub GROUP BY to_jsonb(sub.*) HAVING count(*) > 1 ORDER BY duplicate_count DESC`, materialize scratch results that auto-drop at transaction end (`CREATE TEMP TABLE tmp_result ON COMMIT DROP AS ...`), and toggle weak row locks (`FOR NO KEY UPDATE`) cleanly without touching neighboring statements. Feature `138` adds `wrap-statement-in-explain-verbose-settings`, `wrap-statement-in-duplicate-rows`, `wrap-statement-in-temp-table-drop`, and `toggle-statement-for-no-key-update`.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo EXPLAIN Verbose Settings, Duplicate Rows, Temp Table Drop & FOR NO KEY UPDATE Toggle (`P1`)

When focused on Editor with SQL text and idle runtime, invoking `wrap-statement-in-explain-verbose-settings`, `wrap-statement-in-duplicate-rows`, `wrap-statement-in-temp-table-drop`, or `toggle-statement-for-no-key-update` transforms only the statement containing the caret as one atomic undo step while preserving sibling statements, leading comments, and `MAX_STATEMENT_OP_BYTES`. Unsupported shapes (DDL/already-`EXPLAIN` for `EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)`, DML/DDL for query wraps and `FOR NO KEY UPDATE`, or queries with conflicting row locks or targeted `OF` clauses) refuse cleanly without mutating the buffer or emitting SQL effects.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST extend `StatementOpError` and `WrapKind`, generalize `toggle_statement_row_lock_at`, and implement `wrap_statement_in_explain_verbose_settings_at`, `wrap_statement_in_duplicate_rows_at`, `wrap_statement_in_temp_table_drop_at`, and `toggle_statement_for_no_key_update_at` (`src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{WrapStatementInExplainVerboseSettings, WrapStatementInDuplicateRows, WrapStatementInTempTableDrop, ToggleStatementForNoKeyUpdate}` and `StatementTransformKind` variants MUST wire cleanly across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four transformed statement shapes cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
