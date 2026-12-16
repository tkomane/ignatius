# Feature Specification: Query Plan Subquery Scan, SetOp & LockRows Jumps + Mermaid Copy (`135`)

**Feature Branch**: `feat/m89-plan-subquery-setop-lock-rows-jumps-and-mermaid-copy`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When inspecting PostgreSQL `EXPLAIN` and `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` trees alongside `plan-jump-tid-scan`, `plan-jump-window`, `plan-jump-multi-loop`, and `copy-plan-ndjson`, operators frequently jump to subplan boundaries (`Subquery Scan`), set-operation nodes (`SetOp` with `Command`), and row-locking wrappers (`LockRows`), or paste a Mermaid `flowchart TD` diagram of the active plan directly into documentation and incident tickets. Feature `135` adds `plan-jump-subquery-scan`, `plan-jump-setop`, `plan-jump-lock-rows`, and `copy-plan-mermaid`.

## User Scenarios and Testing

### User Story 1 - Query Plan Subquery Scan, SetOp & LockRows Navigation + Bounded Mermaid Copy (`P1`)

When a ready query plan is open, `plan-jump-subquery-scan`, `plan-jump-setop`, and `plan-jump-lock-rows` cycle depth-first (with wrap-around) across matching plan nodes locally without touching PostgreSQL. `copy-plan-mermaid` renders the active plan tree as a deterministic, display-sanitized, `MAX_PLAN_JSON_BYTES`-bounded Mermaid `flowchart TD` diagram routed strictly through the opt-in OSC 52 confirmation review while refusing stale connection generations.

## Requirements

- **FR-001**: `src/query/plan.rs` and `src/app/plan.rs` MUST retain `Command` in `DISPLAY_FACTS`, implement `PlanNode::{is_subquery_scan, is_setop_node, is_lock_rows_node}`, `PlanDocument::{subquery_scan_paths, setop_node_paths, lock_rows_paths, render_mermaid}`, and `PlanView::jump_to_next_{subquery_scan,setop,lock_rows}` (`src/query/plan/tests.rs`, `src/app/plan/tests.rs`).
- **FR-002**: `Action::{PlanJumpSubqueryScan, PlanJumpSetOp, PlanJumpLockRows, CopyPlanMermaid}` and `CopyKind::PlanMermaid` MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute live `EXPLAIN (FORMAT JSON)` plans producing `Subquery Scan`, `SetOp` (with `Command`), and `LockRows` plus `render_mermaid()` against PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
