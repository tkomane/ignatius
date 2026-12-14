# Feature Specification: Statement NOT MATERIALIZED CTE, row_number, PREPARE & ON CONFLICT Toggle (`118`)

**Feature Branch**: `feat/m72-statement-not-materialized-cte-row-number-prepare-and-on-conflict`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When authoring and tuning PostgreSQL SQL statements offline alongside `wrap-statement-in-materialized-cte`, `wrap-statement-in-exists`, `wrap-statement-in-temp-view`, and `toggle-statement-for-update`, operators regularly inline CTE plans (`WITH base AS NOT MATERIALIZED (...) SELECT * FROM base`), number result rows inline (`SELECT row_number() OVER () AS row_num, sub.* FROM (...) AS sub`), convert parameterizable queries or DML statements into prepared statements (`PREPARE ignatius_stmt AS ...`), and toggle idempotent conflict-skipping on `INSERT` statements (`ON CONFLICT DO NOTHING`, positioned cleanly before any trailing `RETURNING` clause) without manually editing surrounding statements. Feature `118` adds `wrap-statement-in-not-materialized-cte`, `wrap-statement-in-row-number`, `wrap-statement-in-prepare`, and `toggle-statement-on-conflict-do-nothing`.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo NOT MATERIALIZED CTE/row_number/PREPARE Wraps & ON CONFLICT Toggle (`P1`)

When focused on Editor with SQL text and idle runtime, invoking `wrap-statement-in-not-materialized-cte`, `wrap-statement-in-row-number`, `wrap-statement-in-prepare`, or `toggle-statement-on-conflict-do-nothing` transforms only the statement containing the caret as one atomic undo step while preserving all sibling statements, leading comments, and `MAX_STATEMENT_OP_BYTES`. Unsupported shapes (such as DDL/DML for query wraps, DDL/already-prepared statements for `PREPARE`, non-`INSERT` statements for `ON CONFLICT`, or targeted/`DO UPDATE` clauses in `ComplexOnConflictClause`) refuse cleanly with clear notices without mutating the buffer or issuing SQL effects.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST extend `StatementOpError` and `WrapKind` and implement `wrap_statement_in_not_materialized_cte_at`, `wrap_statement_in_row_number_at`, `wrap_statement_in_prepare_at`, and `toggle_statement_on_conflict_do_nothing_at` (`src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{WrapStatementInNotMaterializedCte, WrapStatementInRowNumber, WrapStatementInPrepare, ToggleStatementOnConflictDoNothing}` and `StatementTransformKind` variants MUST wire cleanly across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four transformed statement shapes cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
