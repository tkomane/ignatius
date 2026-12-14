# Feature Specification: Query Plan Nested Loop, Index Scan, Parallel Jumps, and Markdown Copy (`105`)

**Feature Branch**: `feat/m59-plan-nested-loop-index-parallel-jumps-and-markdown-copy`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When inspecting PostgreSQL `EXPLAIN` and `EXPLAIN (ANALYZE)` trees alongside `plan-jump-hotspot`, `plan-jump-mismatch`, `plan-jump-seq-scan`, `plan-jump-disk-spill`, `plan-jump-filter-discard`, `copy-plan-summary`, and `copy-plan-node`, operators also need fast jumps to `Nested Loop` joins, index scans (`Index Scan`, `Index Only Scan`, `Bitmap Index Scan`, `Bitmap Heap Scan`, or named-index nodes), and parallel execution nodes (`Gather`, `Gather Merge`, `Parallel ...`, `Parallel Aware: true`, or positive `Workers Planned` / `Workers Launched`), plus bounded Markdown table export (`copy-plan-markdown`) for sharing plan trees in issues or pull requests.

## User Scenarios and Testing

### User Story 1 - Nested Loop, Index Scan, Parallel Jumps, and Markdown Copy (`P1`)

When a ready `PlanDocument` is loaded, `plan-jump-nested-loop`, `plan-jump-index-scan`, and `plan-jump-parallel` cycle depth-first (with wrap-around and automatic ancestor expansion) through matching nodes in `PlanView` and focus `Focus::Results`. `copy-plan-markdown` renders a bounded (`<= MAX_PLAN_JSON_BYTES`), sanitized GitHub-flavored Markdown header, diagnostic summary, and preorder table via opt-in OSC 52 confirmation review (`CopyKind::PlanMarkdown`), rejecting stale plan swaps or connection-generation changes cleanly.

## Requirements

- **FR-001**: `PlanNode::{is_nested_loop, is_index_scan, is_parallel_node}` and `PlanDocument::{nested_loop_paths, index_scan_paths, parallel_node_paths, render_markdown}` MUST be implemented in `src/query/plan.rs` (+ unit tests in `src/query/plan/tests.rs`) without altering existing `render_summary` or `render_node_detail` behavior.
- **FR-002**: `PlanView::{jump_to_next_nested_loop, jump_to_next_index_scan, jump_to_next_parallel}` MUST be implemented in `src/app/plan.rs` (+ unit tests in `src/app/plan/tests.rs`).
- **FR-003**: `Action::{PlanJumpNestedLoop, PlanJumpIndexScan, PlanJumpParallel, CopyPlanMarkdown}` and `CopyKind::PlanMarkdown` MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-004**: `tests/postgres_integration.rs` MUST verify live PostgreSQL `Nested Loop`, index scan, parallel plan detection, `PlanView` jumps, and `render_markdown()` output.
- **FR-005**: Governed docs MUST stay synced with zero em/en dashes.
