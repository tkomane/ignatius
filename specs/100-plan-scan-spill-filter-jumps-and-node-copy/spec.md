# Feature Specification: Query Plan Scan, Disk Spill, and Filter Jumps Plus Node Copy (`100`)

**Feature Branch**: `feat/m54-plan-scan-spill-filter-jumps-and-node-copy`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When tuning SQL with `set-enable-seqscan`, `set-enable-indexscan`, `set-work-mem`, and `set-random-page-cost` in M48-M53, operators need fast local navigation inside a fetched JSON `EXPLAIN` / `EXPLAIN ANALYZE` plan to locate sequential scans (`Seq Scan`), disk-spilling sorts/hashes/temp-block nodes, and nodes discarding many rows via `Filter` or `Index Recheck`, plus a safe confirmation-gated action to copy the currently selected node's sanitized detail summary without re-running SQL. Feature `100` adds four local Query Plan Explorer actions and retains planner spill facts (`Hash Batches`, `Sort Method`, `Sort Space Type`, `Sort Space Used`) in `DISPLAY_FACTS`.

## User Scenarios and Testing

### User Story 1 - Jump to Seq Scan, Disk Spill, and Filter Discard Nodes (`P1`)

When a ready `PlanDocument` contains matching nodes, `plan-jump-seq-scan`, `plan-jump-disk-spill`, and `plan-jump-filter-discard` cycle depth-first (with wrap-around) to the next matching node, auto-expanding collapsed ancestors and focusing `Results`. When the active plan lacks matching nodes, discovery marks those actions unavailable with clear prerequisites and direct invocation emits an informative notice without mutating selection or issuing SQL.

### User Story 2 - Copy Selected Query Plan Node Detail via OSC 52 Review (`P1`)

When a node is selected in a ready `PlanDocument`, `copy-plan-node` renders a sanitized, bounded (`<= MAX_PLAN_JSON_BYTES`, `<= MAX_OSC52_BYTES`) plain-text node detail block (heading, mode/depth, `[hotspot]` / `[estimate mismatch]` / `[disk spill]` / `[filter discards]` markers, costs, row estimates/actuals/loops/ratio, self/inclusive time share, and retained `PlanFact` entries) and opens the OSC 52 confirmation review (`CopyKind::PlanNode`). Stale selection/document changes before confirmation are rejected safely without leaking node details into logs or review copy.

## Requirements

- **FR-001**: `src/query/plan.rs` (+ `src/query/plan/tests.rs`) MUST retain `"Hash Batches"`, `"Sort Method"`, `"Sort Space Type"`, and `"Sort Space Used"` in `DISPLAY_FACTS`; implement `PlanNode::{is_seq_scan, has_disk_spill, filter_removed_rows, has_filter_discards}`; implement `PlanDocument::{seq_scan_paths, disk_spill_paths, filter_discard_paths, render_node_detail}`.
- **FR-002**: `src/app/plan.rs` (+ `src/app/plan/tests.rs`) MUST share preorder jump-and-expand logic (`jump_to_next_in`) and expose `jump_to_next_seq_scan`, `jump_to_next_disk_spill`, `jump_to_next_filter_discard`, and `selected_preorder_index`.
- **FR-003**: `Action::{PlanJumpSeqScan, PlanJumpDiskSpill, PlanJumpFilterDiscard, CopyPlanNode}` and `CopyKind::PlanNode` MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with unit, discovery, review, and reducer tests.
- **FR-004**: `tests/postgres_integration.rs` MUST verify live PostgreSQL `EXPLAIN (ANALYZE, ...)` JSON plans for `Seq Scan`, `Rows Removed by Filter`, and `work_mem = '64kB'` disk `Sort Space Type: Disk` detection and node detail rendering.
- **FR-005**: Governed docs MUST stay synced with zero em/en dashes.
