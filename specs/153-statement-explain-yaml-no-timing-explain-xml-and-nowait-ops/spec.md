# Feature Specification: Statement EXPLAIN YAML, No Timing, EXPLAIN XML & NOWAIT (`153`)

**Feature Branch**: `feat/m107-statement-explain-yaml-no-timing-explain-xml-and-nowait-ops`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending single-statement offline editing in `src/query/statement_ops.rs`, Feature `153` adds four PostgreSQL 14-18 compatible SQL editor transforms with single-step atomic undo and without automatic execution: `EXPLAIN (FORMAT YAML)` wrapping (`wrap-statement-in-explain-yaml`), `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)` wrapping (`wrap-statement-in-explain-no-timing`), `EXPLAIN (FORMAT XML)` wrapping (`wrap-statement-in-explain-xml`), and `NOWAIT` row-lock modifier toggling (`toggle-statement-nowait`).

## User Scenarios and Testing

### User Story 1 - Explain Format / No-Timing Wrappers & NOWAIT Toggling (`P1`)

When positioning the cursor on a single SQL statement in the editor, an operator can offline-wrap explainable statements in `EXPLAIN (FORMAT YAML)`, `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)`, or `EXPLAIN (FORMAT XML)` while preserving leading comments and refusing DDL/nested-EXPLAIN statements, or toggle `NOWAIT` on a trailing simple `FOR UPDATE` / `FOR NO KEY UPDATE` / `FOR SHARE` / `FOR KEY SHARE` clause on read queries while refusing unsupported or complex lock clauses.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST implement `wrap_statement_in_explain_yaml_at`, `wrap_statement_in_explain_no_timing_at`, `wrap_statement_in_explain_xml_at`, and `toggle_statement_nowait_at` (+ unit tests in `src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{WrapStatementInExplainYaml, WrapStatementInExplainNoTiming, WrapStatementInExplainXml, ToggleStatementNowait}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify all four generated transforms against live PostgreSQL 18.7.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
