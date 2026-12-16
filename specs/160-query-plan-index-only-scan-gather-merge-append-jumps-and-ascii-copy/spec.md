# Feature Specification: Query Plan Index-Only Scan, Gather & Merge Append Jumps + ASCII Copy (`160`)

**Feature Branch**: `feat/m114-query-plan-index-only-scan-gather-merge-append-jumps-and-ascii-copy`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending structured PostgreSQL query plan navigation and export in `src/query/plan.rs` and `src/app/plan.rs`, Feature `160` adds depth-first navigation jumps across `Index Only Scan` (`plan-jump-index-only-scan`, retaining `Heap Fetches`), `Gather` / `Gather Merge` (`plan-jump-gather`, retaining `Single Copy`), and `Merge Append` (`plan-jump-merge-append`) nodes plus a bounded fixed-width ASCII box table export (`copy-plan-ascii`).

## User Scenarios and Testing

### User Story 1 - Index-Only Scan, Gather, Merge Append Jumps & ASCII Plan Copy (`P1`)

While inspecting an `EXPLAIN` or `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` query plan in Results, an operator can cycle across `Index Only Scan`, `Gather` / `Gather Merge`, and `Merge Append` nodes, view retained `Heap Fetches` and `Single Copy` facts, and copy a sanitized, bounded fixed-width ASCII box table summary via `copy-plan-ascii` with explicit clipboard review confirmation.

## Requirements

- **FR-001**: `src/query/plan.rs` MUST retain `Heap Fetches` and `Single Copy` in `DISPLAY_FACTS`, define `PlanNode::{is_index_only_scan, is_gather_node, is_merge_append_node}`, `PlanDocument::{index_only_scan_paths, gather_paths, merge_append_paths, render_ascii}`, update `count_metrics` and `node_flags`, and test in `src/query/plan/tests.rs`.
- **FR-002**: `src/app/plan.rs` MUST define `PlanView::jump_to_next_{index_only_scan, gather, merge_append}` with unit tests in `src/app/plan/tests.rs`.
- **FR-003**: `Action::{PlanJumpIndexOnlyScan, PlanJumpGather, PlanJumpMergeAppend, CopyPlanAscii}` and `CopyKind::PlanAscii` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-004**: `tests/postgres_integration.rs` MUST verify live `Index Only Scan` (`Heap Fetches`), `Gather` (`Workers Planned`), and `Merge Append` execution plus `render_ascii` against PostgreSQL 18.7, and governed docs MUST stay synced with zero em/en dashes.
