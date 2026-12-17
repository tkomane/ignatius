# Feature Specification: Live Session JIT and Planner Controls (`093`)

**Feature Branch**: `feat/m47-live-session-jit-and-planner-controls`
**Created**: 2026-12-13
**Status**: Complete

## Overview

When investigating query plans and execution regressions directly inside Ignatius, DBAs and engineers routinely test query plans without JIT overhead (`jit = off`), force index scans over sequential scans (`enable_seqscan = off`), or isolate parallel vs serial plan shapes (`max_parallel_workers_per_gather = 0..64`) on the active session. This feature adds three live session GUC controls (`set-session-jit`, `set-enable-seqscan`, and `set-parallel-workers`) using parameterized `pg_catalog.set_config($1, $2, false)` / `RESET` plus authoritative `SHOW` read-back under `user_sql_gate`, surfaces non-default overrides with warning emphasis in **Connection and auth details**, and resets them cleanly on disconnect/reconnect.

## User Scenarios and Testing

### User Story 1 - Live Session `jit`, `enable_seqscan`, and `max_parallel_workers_per_gather` Controls (Priority: P1)

When connected, idle and in autocommit (Feature 169: refused while a transaction is open), operators invoke `set-session-jit`, `set-enable-seqscan`, or `set-parallel-workers` from the Command Palette or configurable `[keys]` bindings, enter `on`/`off` (or boolean alias) / `0..=64`, or leave empty / `default` / `reset` to issue `RESET`, and immediately receive PostgreSQL's authoritative `SHOW <guc>` value in the status notice and Connection details overlay without altering the active editor SQL or history.

### User Story 2 - Connection Details Visibility & Generation Safety (Priority: P1)

When a planner GUC is confirmed on the active connection, **Connection and auth details** lists `JIT`, `Seq scan`, and `Parallel workers` (with `Token::Warning` highlight when `jit = off`, `enable_seqscan = off`, or `max_parallel_workers_per_gather = 0`). Stale-generation replies after disconnect/reconnect are dropped, and reconnect/disconnect clears cached session GUC indicators.

## Requirements

- **FR-001**: `src/connection/target.rs` (+ re-exports in `src/connection/mod.rs` and sidecar `src/connection/target/tests.rs`) MUST define `MAX_PARALLEL_WORKERS_PER_GATHER = 64`, `SessionPlannerGuc::{Jit, EnableSeqscan, ParallelWorkers}`, `parse_pg_bool_guc_input`, and `parse_parallel_workers_input`.
- **FR-002**: `Session::set_planner_guc` in `src/postgres/session.rs` MUST execute parameterized `pg_catalog.set_config($1, $2, false)` or `RESET <guc>` followed by `SHOW <guc>` read-back, verified against live PostgreSQL in `tests/postgres_integration.rs`.
- **FR-003**: `Action::{SetSessionJit, SetEnableSeqscan, SetParallelWorkers}`, `NamePurpose::SetPlannerGuc`, `Message::PlannerGucUpdated`, `Effect::SetPlannerGuc`, overlays/palette rendering, `discovery.rs`, `update.rs`, and `cli/interactive.rs` MUST wire end to end with unit, discovery, layout, and reducer tests.
- **FR-004**: Governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
