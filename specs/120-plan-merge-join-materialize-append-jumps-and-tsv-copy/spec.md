# Feature Specification: Query Plan Merge Join, Materialize & Append Jumps + TSV Copy (`120`)

**Feature Branch**: `feat/m74-plan-merge-join-materialize-append-jumps-and-tsv-copy`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When analyzing PostgreSQL execution trees alongside `plan-jump-cte`, `plan-jump-bitmap-scan`, `plan-jump-aggregate`, and `copy-plan-csv`, operators routinely need to jump directly across merge joins (`Merge Join` / `Merge Cond`), materialization or memoize caches (`Materialize`, `Memoize`, `Cache Key`/`Hits`), and append or recursive union nodes (`Append`, `Merge Append`, `Recursive Union`, `Subplans Removed`), as well as export a compact sanitized TSV table of every node in preorder for spreadsheets and terminal inspection. Feature `120` retains memoize/cache and `Subplans Removed` facts in `DISPLAY_FACTS`, adds `PlanJumpMergeJoin` (`plan-jump-merge-join`), `PlanJumpMaterialize` (`plan-jump-materialize`), `PlanJumpAppend` (`plan-jump-append`), and `CopyPlanTsv` (`copy-plan-tsv`) routed through opt-in OSC 52 confirmation review.

## User Scenarios and Testing

### User Story 1 - Plan Merge Join/Materialize/Append Jumps & Bounded TSV Export (`P1`)

When a parsed `PlanDocument` is visible and runtime is idle, invoking `plan-jump-merge-join`, `plan-jump-materialize`, or `plan-jump-append` cycles depth-first (expanding collapsed ancestors and wrapping around cleanly) or reports an informative notice when absent. Invoking `copy-plan-tsv` builds a sanitized, tab/newline-escaped TSV report bounded by `MAX_PLAN_JSON_BYTES`, opens opt-in OSC 52 confirmation review, and re-derives payload staleness on connection change or node-count drift before emitting clipboard effects.

## Requirements

- **FR-001**: `src/query/plan.rs` MUST retain `Cache Evictions`, `Cache Hits`, `Cache Key`, `Cache Misses`, `Cache Mode`, and `Subplans Removed` in `DISPLAY_FACTS`, extract shared `node_flags`, add `PlanNode::{is_merge_join, is_materialize_node, is_append_node}`, add `PlanDocument::{merge_join_paths, materialize_node_paths, append_node_paths, render_tsv}`, update `render_markdown` and `render_json` diagnostic counts, and expose `PlanView::jump_to_next_{merge_join,materialize,append}` in `src/app/plan.rs` (`tests.rs`).
- **FR-002**: `Action::{PlanJumpMergeJoin, PlanJumpMaterialize, PlanJumpAppend, CopyPlanTsv}` and `CopyKind::PlanTsv` MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with discovery, review, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify merge join, materialize, and append detection/jumps plus TSV export against live PostgreSQL 14-18 `EXPLAIN (FORMAT JSON, ANALYZE, BUFFERS)` output.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
