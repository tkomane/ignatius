# Feature Specification: Statement EXPLAIN Summary, Settings, Verbose & SKIP LOCKED (`158`)

**Feature Branch**: `feat/m112-statement-explain-summary-settings-verbose-and-skip-locked-ops`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending single-statement offline editing in `src/query/statement_ops.rs`, Feature `158` adds four PostgreSQL 14-18 compatible SQL editor transforms with single-step atomic undo and without automatic execution: `EXPLAIN (SUMMARY ON)` wrapping (`wrap-statement-in-explain-summary`), `EXPLAIN (SETTINGS ON)` wrapping (`wrap-statement-in-explain-settings`), `EXPLAIN (VERBOSE)` wrapping (`wrap-statement-in-explain-verbose`), and `SKIP LOCKED` row-lock modifier toggling (`toggle-statement-skip-locked`).

## User Scenarios and Testing

### User Story 1 - Explain Option Wrappers & SKIP LOCKED Toggling (`P1`)

When positioning the cursor on a single SQL statement in the editor, an operator can offline-wrap explainable statements in `EXPLAIN (SUMMARY ON)`, `EXPLAIN (SETTINGS ON)`, or `EXPLAIN (VERBOSE)` while preserving leading comments and refusing DDL/nested-EXPLAIN statements, or toggle `SKIP LOCKED` on a trailing simple `FOR UPDATE` / `FOR NO KEY UPDATE` / `FOR SHARE` / `FOR KEY SHARE` clause on read queries while refusing unsupported or complex lock clauses (`NOWAIT`, `OF table`, comment-split `SKIP LOCKED`).

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST implement `wrap_statement_in_explain_summary_at`, `wrap_statement_in_explain_settings_at`, `wrap_statement_in_explain_verbose_at`, and `toggle_statement_skip_locked_at` (`src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{WrapStatementInExplainSummary, WrapStatementInExplainSettings, WrapStatementInExplainVerbose, ToggleStatementSkipLocked}` MUST wire across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify all four generated transforms against live PostgreSQL 18.7 (`JobId(10135)..=JobId(10139)`).
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
