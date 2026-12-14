# Feature Specification: Query Plan CTE, Bitmap & Aggregate Jumps + CSV Copy (`115`)

**Feature Branch**: `feat/m69-plan-cte-bitmap-aggregate-jumps-and-csv-copy`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When analyzing PostgreSQL execution trees alongside `plan-jump-sort`, `plan-jump-hash`, `plan-jump-buffer-read`, and `copy-plan-json`, operators routinely need to jump directly across CTE/subplan materializations, bitmap heap/index scans, and aggregate or window nodes, as well as export a compact RFC 4180 CSV summary of every node in preorder for spreadsheets and incident triage. Feature `115` retains `Exact Heap Blocks` and `Lossy Heap Blocks` in `DISPLAY_FACTS`, adds `PlanJumpCte` (`plan-jump-cte`), `PlanJumpBitmapScan` (`plan-jump-bitmap-scan`), `PlanJumpAggregate` (`plan-jump-aggregate`), and `CopyPlanCsv` (`copy-plan-csv`) routed through opt-in OSC 52 confirmation review.

## User Scenarios and Testing

### User Story 1 - Plan CTE/Bitmap/Aggregate Jumps & Bounded RFC 4180 CSV Export (`P1`)

When a parsed `PlanDocument` is visible and runtime is idle, invoking `plan-jump-cte`, `plan-jump-bitmap-scan`, or `plan-jump-aggregate` cycles depth-first (expanding collapsed ancestors and wrapping around cleanly) or reports an informative notice when absent. Invoking `copy-plan-csv` builds a sanitized, CRLF/comma/quote-escaped RFC 4180 CSV report bounded by `MAX_PLAN_JSON_BYTES`, opens opt-in OSC 52 confirmation review, and re-derives payload staleness on connection change or node-count drift before emitting clipboard effects.

## Requirements

- **FR-001**: `src/query/plan.rs` MUST retain `Exact Heap Blocks` and `Lossy Heap Blocks` in `DISPLAY_FACTS`, add `PlanNode::{is_cte_node, is_bitmap_scan, is_aggregate_node}`, add `PlanDocument::{cte_node_paths, bitmap_scan_paths, aggregate_node_paths, render_csv}`, update `render_markdown` and `render_json` diagnostic counts, and expose `PlanView::jump_to_next_{cte,bitmap_scan,aggregate}` in `src/app/plan.rs` (`tests.rs`).
- **FR-002**: `Action::{PlanJumpCte, PlanJumpBitmapScan, PlanJumpAggregate, CopyPlanCsv}` and `CopyKind::PlanCsv` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify CTE, bitmap scan, aggregate detection/jumps, and CSV export against live PostgreSQL 14-18 `EXPLAIN (FORMAT JSON, ANALYZE, BUFFERS)` output.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
