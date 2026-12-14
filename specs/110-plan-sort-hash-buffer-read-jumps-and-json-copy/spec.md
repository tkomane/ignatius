# Feature Specification: Query Plan Sort, Hash & Buffer Read Jumps + JSON Copy (`110`)

**Feature Branch**: `feat/m64-plan-sort-hash-buffer-read-jumps-and-json-copy`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When diagnosing slow PostgreSQL queries in the Query Plan pane alongside `Seq Scan`, `Nested Loop`, index scan, parallel execution, estimate mismatch, disk spill, and filter discard jumps, operators routinely need to jump straight to explicit sorts (`Sort` / `Incremental Sort`), hash operations (`Hash` / `Hash Join` / `HashAggregate` / `Parallel Hash` / `Parallel Hash Join`), or nodes performing physical/local/temp buffer reads (`Shared Read Blocks`, `Local Read Blocks`, `Temp Read Blocks`), or copy a structured sanitized JSON plan report for offline tooling and issue triage. Feature `110` adds local zero-SQL jumps (`plan-jump-sort`, `plan-jump-hash`, `plan-jump-buffer-read`) and opt-in OSC 52 structured JSON export (`copy-plan-json`).

## User Scenarios and Testing

### User Story 1 - Local Depth-First Plan Jumps for Sort, Hash, and Buffer Reads (`P1`)

When a ready `PlanDocument` is visible (regardless of focus or expanded/collapsed ancestors), invoking `plan-jump-sort`, `plan-jump-hash`, or `plan-jump-buffer-read` cycles depth-first (preorder with wrap-around from the active node, expanding collapsed ancestors) to the next matching node and updates `buffer_notice` with the 1-based match index and operation summary. When no matching node exists, the action stays cleanly disabled in discovery/palette and emits an informative notice if invoked directly.

### User Story 2 - Bounded Sanitized JSON Plan Copy via OSC 52 Review (`P1`)

When a ready plan is visible and the runtime is not busy, `copy-plan-json` renders `PlanDocument::render_json` (sanitizing string fields and enforcing the 1 MiB `MAX_PLAN_JSON_BYTES` bound) and opens the OSC 52 confirmation review modal with `"Confirm copy query plan as JSON"`. Disabling OSC 52 refuses safely before confirmation; confirming when generation, `node_count`, and `analyzed` match emits `Effect::CopyClipboard`; stale state rejects safely without copying.

## Requirements

- **FR-001**: `src/query/plan.rs` MUST retain `"Local Read Blocks"` and `"Shared Read Blocks"` in `DISPLAY_FACTS`, implement `PlanNode::{is_sort_node, is_hash_node, has_buffer_reads}`, `PlanDocument::{sort_node_paths, hash_node_paths, buffer_read_paths, render_json}`, and include positive `sorts`/`hashes`/`buffer_reads` counts in `PlanDocument::render_markdown`.
- **FR-002**: `src/app/plan.rs` MUST implement `PlanView::{jump_to_next_sort, jump_to_next_hash, jump_to_next_buffer_read}` with ancestor expansion and depth-first wrap-around.
- **FR-003**: `Action::{PlanJumpSort, PlanJumpHash, PlanJumpBufferRead, CopyPlanJson}` and `CopyKind::PlanJson` MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with unit, discovery, review, and reducer tests.
- **FR-004**: `tests/postgres_integration.rs` MUST verify `sort_node_paths`, `hash_node_paths`, `buffer_read_paths`, and `render_json` against live PostgreSQL `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` plans.
- **FR-005**: Governed docs MUST stay synced with zero em/en dashes.
