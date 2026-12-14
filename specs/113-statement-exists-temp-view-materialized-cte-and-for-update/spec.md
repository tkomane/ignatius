# Feature Specification: Statement EXISTS, Temp View, Materialized CTE & FOR UPDATE Toggle (`113`)

**Feature Branch**: `feat/m67-statement-exists-temp-view-materialized-cte-and-for-update`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When authoring and debugging PostgreSQL SQL statements offline alongside `format-statement`, `toggle-statement-distinct`, `toggle-statement-returning`, `wrap-statement-in-cte`, `wrap-statement-in-json-agg`, and `wrap-statement-in-do-block`, operators regularly check row existence cleanly (`SELECT EXISTS (...) AS has_rows`), expose a complex query as a session temporary view (`CREATE OR REPLACE TEMP VIEW tmp_view AS`), force CTE optimization fences (`WITH base AS MATERIALIZED (...) SELECT * FROM base`), or toggle worker-queue locking clauses (`FOR UPDATE SKIP LOCKED`) without manually editing surrounding statements. Feature `113` adds `wrap-statement-in-exists`, `wrap-statement-in-temp-view`, `wrap-statement-in-materialized-cte`, and `toggle-statement-for-update`.

## User Scenarios and Testing

### User Story 1 - Offline Single-Undo EXISTS/Temp-View/Materialized-CTE Wraps & FOR UPDATE Toggle (`P1`)

When focused on Editor with SQL text and idle runtime, invoking `wrap-statement-in-exists`, `wrap-statement-in-temp-view`, `wrap-statement-in-materialized-cte`, or `toggle-statement-for-update` transforms only the statement containing the caret as one atomic undo step while preserving all sibling statements, leading comments, and `MAX_STATEMENT_OP_BYTES`. Unsupported shapes (such as DDL/DML for `EXISTS`/temp view/`WITH ...`, non-query statements for `FOR UPDATE`, or `FOR SHARE` / `FOR UPDATE OF t` in `ComplexLockClause`) refuse cleanly with clear notices without mutating the buffer or issuing SQL effects.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST extend `StatementOpError` and `WrapKind` and implement `wrap_statement_in_exists_at`, `wrap_statement_in_temp_view_at`, `wrap_statement_in_materialized_cte_at`, and `toggle_statement_for_update_at` (`src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{WrapStatementInExists, WrapStatementInTempView, WrapStatementInMaterializedCte, ToggleStatementForUpdate}` and `StatementTransformKind` variants MUST wire cleanly across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with discovery and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute all four transformed statement shapes cleanly against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
