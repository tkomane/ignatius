# Feature Specification: Live Session CPU Tuple Cost, Parallel Setup Cost, Parallel Tuple Cost & JIT Above Cost Controls (`139`)

**Feature Branch**: `feat/m93-live-session-cpu-tuple-parallel-costs-and-jit-above-cost-controls`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When tuning planner cost calibration and JIT compilation cutoffs live alongside `set-plan-cache-mode`, `set-constraint-exclusion`, `set-parallel-leader-participation`, and `set-hash-mem-multiplier`, operators adjust `cpu_tuple_cost` (`0.0..=100.0`), `parallel_setup_cost` (`0.0..=1000000.0`), `parallel_tuple_cost` (`0.0..=100.0`), and `jit_above_cost` (`-1` or `0.0..=10000000.0`) on the active connection. Feature `139` adds `set-cpu-tuple-cost`, `set-parallel-setup-cost`, `set-parallel-tuple-cost`, and `set-jit-above-cost` routed through parameterized `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under `user_sql_gate`, conditional **Connection details** rows, and disconnect/target-switch cleanup.

## User Scenarios and Testing

### User Story 1 - Live Session CPU Tuple, Parallel Setup/Tuple & JIT Threshold Tuning (`P1`)

When connected, idle and in autocommit (Feature 169: refused while a transaction is open), invoking `set-cpu-tuple-cost`, `set-parallel-setup-cost`, `set-parallel-tuple-cost`, or `set-jit-above-cost` validates bounded cost / `-1` disable inputs and `RESET` (`""`, `default`, `reset`) locally before applying them to the live PostgreSQL session, updating the conditional rows inside **Connection details**, and clearing cached values on disconnect or target switch.

## Requirements

- **FR-001**: `src/connection/target.rs` and `src/connection/mod.rs` MUST extend `SessionPlannerGuc` with `CpuTupleCost`, `ParallelSetupCost`, `ParallelTupleCost`, and `JitAboveCost`, expose the corresponding `MIN_*` / `MAX_*` bounds and `parse_*_input` validators, and normalize `-0.0` to `"0"` (`src/connection/target/tests.rs`).
- **FR-002**: `Model` session state, `Action::{SetCpuTupleCost, SetParallelSetupCost, SetParallelTupleCost, SetJitAboveCost}`, keymap, discovery, **Connection details**, and disconnect/target-switch reset logic MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST round-trip all four session cost/JIT settings (`set_planner_guc` set + `RESET` + invalid input rejection) against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
