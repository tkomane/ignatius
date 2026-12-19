# Feature Specification: Live Session CPU Index Tuple Cost, CPU Operator Cost, JIT Inline & JIT Optimize Cost Controls (`144`)

**Feature Branch**: `feat/m98-live-session-cpu-index-operator-and-jit-inline-optimize-cost-controls`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When tuning planner cost constants and JIT compilation thresholds live alongside `set-cpu-tuple-cost`, `set-parallel-setup-cost`, `set-parallel-tuple-cost`, and `set-jit-above-cost`, operators frequently adjust `cpu_index_tuple_cost` (`0.0..=100.0`), `cpu_operator_cost` (`0.0..=100.0`), `jit_inline_above_cost` (`-1` or `0.0..=10000000.0`), and `jit_optimize_above_cost` (`-1` or `0.0..=10000000.0`) on the active PostgreSQL session. Feature `144` adds all four `SessionPlannerGuc` variants, strict finite/bounds/normalization validators (including `-0.0 -> "0"`), conditional **Connection details** rows, disconnect reset cleanup, and empty-input `RESET` support.

## User Scenarios and Testing

### User Story 1 - Live Session CPU Index/Operator & JIT Inline/Optimize Cost Tuning (`P1`)

When connected with runtime idle and in autocommit (Feature 169: refused while a transaction is open), invoking `set-cpu-index-tuple-cost`, `set-cpu-operator-cost`, `set-jit-inline-above-cost`, or `set-jit-optimize-above-cost` prompts for a validated finite numeric value (or empty input to `RESET` to server default), runs `SET` / `RESET` followed by canonical `SHOW` on the active session, updates `Model::session_*` and conditional **Connection details** rows, refuses invalid or control-byte values safely with `DiagnosticKind::Usage`, and clears all tracked overrides on disconnect.

## Requirements

- **FR-001**: `src/connection/target.rs` (re-exported in `src/connection/mod.rs`) MUST extend `SessionPlannerGuc` with `CpuIndexTupleCost`, `CpuOperatorCost`, `JitInlineAboveCost`, and `JitOptimizeAboveCost`, plus strict finite/range/normalization validators (`src/connection/target/tests.rs`).
- **FR-002**: `Action::{SetCpuIndexTupleCost, SetCpuOperatorCost, SetJitInlineAboveCost, SetJitOptimizeAboveCost}` and `Model::session_{cpu_index_tuple_cost,cpu_operator_cost,jit_inline_above_cost,jit_optimize_above_cost}` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute live set, reset, and invalid-input refusal checks against PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
