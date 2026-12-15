# Feature Specification: Query Plan TID Scan, Window & Multi-Loop Jumps + NDJSON Copy (`130`)

**Feature Branch**: `feat/m84-plan-tid-scan-window-multi-loop-jumps-and-ndjson-copy`
**Created**: 2026-12-15
**Status**: Complete

## Overview

When inspecting PostgreSQL `EXPLAIN` and `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` trees alongside `plan-jump-limit`, `plan-jump-modify-table`, `plan-jump-function-scan`, and `copy-plan-yaml`, operators frequently locate direct tuple-ID scans (`Tid Scan` / `Tid Range Scan` with `TID Cond`), window execution (`WindowAgg` with `Run Condition`), and repeated child re-executions (`Actual Loops > 1`, such as parameterized nested-loop inner scans), or stream the active query plan as line-delimited JSON (`NDJSON`) for log pipelines and jq queries. Feature `130` adds `plan-jump-tid-scan`, `plan-jump-window`, `plan-jump-multi-loop`, and `copy-plan-ndjson`.

## User Scenarios and Testing

### User Story 1 - Query Plan TID Scan, Window & Multi-Loop Navigation + Bounded NDJSON Copy (`P1`)

When a ready query plan is open, `plan-jump-tid-scan`, `plan-jump-window`, and `plan-jump-multi-loop` cycle depth-first (with wrap-around) across matching plan nodes locally without touching PostgreSQL. `copy-plan-ndjson` formats all retained plan nodes into deterministic, sanitized, `MAX_PLAN_JSON_BYTES`-bounded newline-delimited JSON objects and routes strictly through the opt-in OSC 52 confirmation review while rejecting stale connection generations.

## Requirements

- **FR-001**: `src/query/plan.rs` and `src/app/plan.rs` MUST retain `Run Condition` and `TID Cond` in `DISPLAY_FACTS`, implement `PlanNode::{is_tid_scan, is_window_node, has_multi_loop}`, `PlanDocument::{tid_scan_paths, window_node_paths, multi_loop_paths, render_ndjson}`, and `PlanView::jump_to_next_{tid_scan,window,multi_loop}` (`src/query/plan/tests.rs`, `src/app/plan/tests.rs`).
- **FR-002**: `Action::{PlanJumpTidScan, PlanJumpWindow, PlanJumpMultiLoop, CopyPlanNdjson}` and `CopyKind::PlanNdjson` MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute live `EXPLAIN` plans exercising `Tid Scan`, `WindowAgg`, and multi-loop (`Actual Loops > 1`) jumps plus `render_ndjson()` against PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
