# Feature Specification: Query Plan Memoize, Incremental Sort & SubPlan Jumps + HTML Copy (`155`)

**Feature Branch**: `feat/m109-plan-memoize-incremental-sort-subplan-jumps-and-html-copy`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending structured query plan navigation and export in `src/query/plan.rs` and `src/app/plan.rs`, Feature `155` adds depth-first navigation across `Memoize` (`plan-jump-memoize`, retaining `"Cache Overflows"`), `Incremental Sort` (`plan-jump-incremental-sort`, retaining `"Presorted Key"`), and `SubPlan` / `InitPlan` (`plan-jump-subplan`, excluding `CTE` definitions) nodes, plus sanitized, HTML-entity-escaped, bounded HTML `<table>` document export (`copy-plan-html`, `render_html`, `CopyKind::PlanHtml`).

## User Scenarios and Testing

### User Story 1 - Memoize, Incremental Sort & SubPlan Navigation + HTML Export (`P1`)

When inspecting an estimated or analyzed structured query plan, an operator can jump depth-first across `Memoize`, `Incremental Sort`, or `SubPlan` / `InitPlan` nodes using command palette actions or configurable `[keys]` bindings, inspect retained `"Cache Overflows"` and `"Presorted Key"` facts, and export the bounded depth-first node table as sanitized HTML through the value-free opt-in OSC 52 confirmation review.

## Requirements

- **FR-001**: `src/query/plan.rs` MUST retain `"Cache Overflows"` and `"Presorted Key"` in `DISPLAY_FACTS`, implement `PlanNode::{is_memoize_node, is_incremental_sort_node, is_subplan_node}`, `PlanDocument::{memoize_paths, incremental_sort_paths, subplan_paths, render_html}`, summary fields (`memoize_nodes`, `incremental_sorts`, `subplans`), and `node_flags` (`"memoize"`, `"incremental-sort"`, `"subplan"`).
- **FR-002**: `src/app/plan.rs` MUST implement `PlanView::{jump_to_next_memoize, jump_to_next_incremental_sort, jump_to_next_subplan}`.
- **FR-003**: `Action::{PlanJumpMemoize, PlanJumpIncrementalSort, PlanJumpSubplan, CopyPlanHtml}` and `CopyKind::PlanHtml` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-004**: `tests/postgres_integration.rs` MUST verify live PostgreSQL 18.7 plans with `Memoize`, `Incremental Sort`, `SubPlan`, jumps, and `render_html`, and governed docs MUST stay synced with zero em/en dashes.
