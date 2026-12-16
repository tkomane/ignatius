# Feature Specification: Statement EXPLAIN ANALYZE VERBOSE, Sample Rows, Distinct Rows & FOR KEY SHARE Ops (`143`)

**Feature Branch**: `feat/m97-statement-explain-analyze-verbose-sample-rows-distinct-rows-and-for-key-share-ops`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When editing multi-statement SQL scripts alongside `wrap-statement-in-explain-verbose-settings`, `wrap-statement-in-duplicate-rows`, `wrap-statement-in-temp-table-drop`, and `toggle-statement-for-no-key-update`, operators routinely need one-shot statement transformations that capture a full analyzed JSON plan with runtime buffers, verbose output, and active settings (`wrap-statement-in-explain-analyze-verbose`), draw a random 20-row sample (`wrap-statement-in-sample-rows`), deduplicate query results with `SELECT DISTINCT *` (`wrap-statement-in-distinct-rows`), or toggle `FOR KEY SHARE` row locking (`toggle-statement-for-key-share`). Feature `143` adds all four offline single-undo statement transformations in `src/query/statement_ops.rs` without executing SQL automatically.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo Statement Wrapping & FOR KEY SHARE Locking (`P1`)

When editing SQL in the editor with a valid statement under the caret, invoking `wrap-statement-in-explain-analyze-verbose`, `wrap-statement-in-sample-rows`, `wrap-statement-in-distinct-rows`, or `toggle-statement-for-key-share` transforms only the active statement as one atomic undo step (preserving leading line comments, line endings, and neighbor statements) while refusing unsupported statement heads, complex lock clauses, or payloads exceeding `MAX_STATEMENT_OP_BYTES`.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST implement `wrap_statement_in_explain_analyze_verbose_at`, `wrap_statement_in_sample_rows_at`, `wrap_statement_in_distinct_rows_at`, and `toggle_statement_for_key_share_at` (`src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{WrapStatementInExplainAnalyzeVerbose, WrapStatementInSampleRows, WrapStatementInDistinctRows, ToggleStatementForKeyShare}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four transformations cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
