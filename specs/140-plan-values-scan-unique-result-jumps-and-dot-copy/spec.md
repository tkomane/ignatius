# Feature Specification: Query Plan Values Scan, Unique & Result Jumps + Graphviz DOT Copy (`140`)

**Feature Branch**: `feat/m94-plan-values-scan-unique-result-jumps-and-dot-copy`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When inspecting PostgreSQL `EXPLAIN` and `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` trees alongside `plan-jump-subquery-scan`, `plan-jump-setop`, `plan-jump-lock-rows`, and `copy-plan-mermaid`, operators frequently jump to inline row-literal scans (`Values Scan`), deduplication boundaries (`Unique`), and constant-folded / gating plan roots (`Result` with `One-Time Filter`), or paste a Graphviz DOT `digraph plan` of the active plan directly into graphing tools and incident reports. Feature `140` adds `plan-jump-values-scan`, `plan-jump-unique`, `plan-jump-result`, and `copy-plan-dot`.

## User Scenarios and Testing

### User Story 1 - Query Plan Values Scan, Unique & Result Navigation + Bounded Graphviz DOT Copy (`P1`)

When a ready query plan is open, `plan-jump-values-scan`, `plan-jump-unique`, and `plan-jump-result` cycle depth-first (with wrap-around) across matching plan nodes locally without touching PostgreSQL. `copy-plan-dot` renders the active plan tree as a deterministic, display-sanitized, `MAX_PLAN_JSON_BYTES`-bounded Graphviz `digraph plan { ... }` routed strictly through the opt-in OSC 52 confirmation review while refusing stale connection generations.

## Requirements

- **FR-001**: `src/query/plan.rs` and `src/app/plan.rs` MUST retain `One-Time Filter` in `DISPLAY_FACTS`, implement `PlanNode::{is_values_scan, is_unique_node, is_result_node}`, `PlanDocument::{values_scan_paths, unique_node_paths, result_node_paths, render_dot}`, and `PlanView::jump_to_next_{values_scan,unique,result}` (`src/query/plan/tests.rs`, `src/app/plan/tests.rs`).
- **FR-002**: `Action::{PlanJumpValuesScan, PlanJumpUnique, PlanJumpResult, CopyPlanDot}` and `CopyKind::PlanDot` MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute live `EXPLAIN (FORMAT JSON)` plans producing `Values Scan`, `Unique`, and `Result` (with `One-Time Filter`) plus `render_dot()` against PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
