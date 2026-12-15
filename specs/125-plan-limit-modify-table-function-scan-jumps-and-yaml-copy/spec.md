# Feature Specification: Query Plan Limit, ModifyTable & Function Scan Jumps + YAML Copy (`125`)

**Feature Branch**: `feat/m79-plan-limit-modify-table-function-scan-jumps-and-yaml-copy`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When inspecting PostgreSQL `EXPLAIN` and `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` trees alongside `plan-jump-merge-join`, `plan-jump-materialize`, `plan-jump-append`, and `copy-plan-tsv`, operators frequently isolate `Limit` caps, `ModifyTable` / `LockRows` write operators (with `Operation` and `Conflict Resolution` facts), and `Function Scan` / `Values Scan` / `Table Function Scan` / `ProjectSet` sources, or export the active query plan as structured YAML 1.2 for incident tickets and automation. Feature `125` adds `plan-jump-limit`, `plan-jump-modify-table`, `plan-jump-function-scan`, and `copy-plan-yaml`.

## User Scenarios and Testing

### User Story 1 - Query Plan Limit, ModifyTable & Function Scan Navigation + Bounded YAML Copy (`P1`)

When a ready query plan is open, `plan-jump-limit`, `plan-jump-modify-table`, and `plan-jump-function-scan` cycle depth-first (with wrap-around) across matching plan nodes locally without touching PostgreSQL. `copy-plan-yaml` formats the retained plan into a deterministic, sanitized, `MAX_PLAN_JSON_BYTES`-bounded YAML 1.2 document across all 14 preorder node fields and routes strictly through the opt-in OSC 52 confirmation review while rejecting stale connection generations.

## Requirements

- **FR-001**: `src/query/plan.rs` and `src/app/plan.rs` MUST retain `Conflict Resolution` and `Operation` in `DISPLAY_FACTS`, implement `PlanNode::{is_limit_node, is_modify_table, is_function_scan}`, `PlanDocument::{limit_node_paths, modify_table_paths, function_scan_paths, render_yaml}`, and `PlanView::jump_to_next_{limit,modify_table,function_scan}` (`src/query/plan/tests.rs`, `src/app/plan/tests.rs`).
- **FR-002**: `Action::{PlanJumpLimit, PlanJumpModifyTable, PlanJumpFunctionScan, CopyPlanYaml}` and `CopyKind::PlanYaml` MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute live `EXPLAIN` plans exercising `Limit`, `Function Scan`, and `ModifyTable` jumps plus `render_yaml()` against PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
