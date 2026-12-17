# Feature Specification: Query Plan Anti Join, Semi Join & Outer Join Jumps + Tree Copy (`165`)

**Feature Branch**: `feat/m119-query-plan-anti-semi-outer-join-jumps-and-tree-copy`
**Created**: 2026-12-17
**Status**: Complete

## Overview

Extending structured PostgreSQL query plan navigation and export in `src/query/plan.rs` and `src/app/plan.rs`, Feature `165` adds `Join Type` retention in `DISPLAY_FACTS`, depth-first navigation jumps across Anti Join (`plan-jump-anti-join`, including `Anti` and `Right Anti`), Semi Join (`plan-jump-semi-join`, including `Semi` and `Right Semi`), and Outer Join (`plan-jump-outer-join`, including `Left`, `Right`, and `Full`) nodes, plus a sanitized, bounded indented ASCII tree export (`copy-plan-tree`).

## User Scenarios and Testing

### User Story 1 - Join Type Jumps & Indented ASCII Tree Plan Copy (`P1`)

While inspecting an `EXPLAIN` or `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` query plan in Results, an operator can cycle across Anti Join, Semi Join, and Outer Join nodes (`Left`, `Right`, `Full`), inspect retained `Join Type` facts, and copy a sanitized, bounded indented ASCII tree representation (`|-- ` / `` `-- ``) via `copy-plan-tree` with explicit clipboard review confirmation.

## Requirements

- **FR-001**: `src/query/plan.rs` MUST retain `Join Type` in `DISPLAY_FACTS`, define `PlanNode::{is_anti_join, is_semi_join, is_outer_join}`, `PlanDocument::{anti_join_paths, semi_join_paths, outer_join_paths, render_tree}`, update `count_metrics` (`43`) and `node_flags`, and test in `src/query/plan/tests.rs`.
- **FR-002**: `src/app/plan.rs` MUST define `PlanView::jump_to_next_{anti_join, semi_join, outer_join}` with unit tests in `src/app/plan/tests.rs`.
- **FR-003**: `Action::{PlanJumpAntiJoin, PlanJumpSemiJoin, PlanJumpOuterJoin, CopyPlanTree}` and `CopyKind::PlanTree` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-004**: `tests/postgres_integration.rs` MUST verify live Anti Join, Semi Join, and Left/Outer Join execution plus `render_tree` against PostgreSQL 18.7 (`JobId(10156)..=JobId(10158)`), and governed docs MUST stay synced with zero em/en dashes.
