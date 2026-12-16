# Feature Specification: Query Plan ProjectSet, Recursive Union & WorkTable Scan Jumps + TOML Copy (`145`)

**Feature Branch**: `feat/m99-plan-project-set-recursive-union-worktable-jumps-and-toml-copy`
**Created**: 2026-12-16
**Status**: Complete

## Overview

When inspecting PostgreSQL `EXPLAIN` and `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` trees alongside `plan-jump-values-scan`, `plan-jump-unique`, `plan-jump-result`, and `copy-plan-dot`, operators frequently jump to set-returning expression evaluation (`ProjectSet`), recursive CTE union loops (`Recursive Union`), and recursive working-table reads (`WorkTable Scan`), or copy the active query plan as a structured TOML 1.0 document (`copy-plan-toml`) for automation, incident tickets, and diffable archival. Feature `145` adds `plan-jump-project-set`, `plan-jump-recursive-union`, `plan-jump-worktable-scan`, and `copy-plan-toml`.

## User Scenarios and Testing

### User Story 1 - Query Plan ProjectSet, Recursive Union & WorkTable Scan Navigation + Bounded TOML Copy (`P1`)

When a ready query plan is open, `plan-jump-project-set`, `plan-jump-recursive-union`, and `plan-jump-worktable-scan` cycle depth-first (with wrap-around) across matching plan nodes locally without touching PostgreSQL. `copy-plan-toml` renders the active plan tree as a deterministic, display-sanitized, `MAX_PLAN_JSON_BYTES`-bounded TOML 1.0 document routed strictly through the opt-in OSC 52 confirmation review while refusing stale connection generations.

## Requirements

- **FR-001**: `src/query/plan.rs` and `src/app/plan.rs` MUST implement `PlanNode::{is_project_set_node, is_recursive_union_node, is_worktable_scan_node}`, `PlanDocument::{project_set_node_paths, recursive_union_node_paths, worktable_scan_node_paths, render_toml}`, and `PlanView::jump_to_next_{project_set,recursive_union,worktable_scan}` (`src/query/plan/tests.rs`, `src/app/plan/tests.rs`).
- **FR-002**: `Action::{PlanJumpProjectSet, PlanJumpRecursiveUnion, PlanJumpWorkTableScan, CopyPlanToml}` and `CopyKind::PlanToml` MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST execute live `EXPLAIN (FORMAT JSON)` plans producing `ProjectSet`, `Recursive Union`, and `WorkTable Scan` plus `render_toml()` against PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
