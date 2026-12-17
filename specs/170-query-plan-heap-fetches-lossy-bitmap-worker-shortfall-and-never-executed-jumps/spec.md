# Feature Specification: Query Plan Heap Fetches, Lossy Bitmap, Worker Shortfall & Never Executed Jumps (`170`)

**Feature Branch**: `feat/m124-query-plan-heap-fetches-lossy-bitmap-worker-shortfall-never-executed-jumps`
**Created**: 2026-12-17
**Status**: Implemented; hosted CI (PG 14-18) pending

## Overview

Four local, depth-first jumps over facts that `EXPLAIN (ANALYZE, FORMAT JSON)` reports and `DISPLAY_FACTS` already retains. They report measurements, not verdicts.

## User Scenarios and Testing

### User Story 1 - Jump to what the run measured (`P1`)

With a ready plan, an operator can jump to the next node with heap fetches (`plan-jump-heap-fetches`), lossy bitmap heap blocks (`plan-jump-lossy-bitmap`), fewer workers launched than planned (`plan-jump-worker-shortfall`) or `Actual Loops` 0 (`plan-jump-never-executed`). Each jump expands collapsed ancestors and wraps. With no match the notice says the plan reports none and names `EXPLAIN ANALYZE`; the action is offered only when a node matches.

## Requirements

- **FR-001**: `src/query/plan.rs` MUST define the node predicates, the four path lists, four count metrics (`heap_fetch_nodes`, `lossy_bitmaps`, `worker_shortfalls`, `never_executed`) and four node flags (`heap-fetches`, `lossy-bitmap`, `worker-shortfall`, `never-executed`). A fact counts only when it is present, parses and is in range. Lossy blocks MUST include the per-worker counts under `Workers`.
- **FR-002**: A worker shortfall MUST require a node that ran (`Actual Loops` above 0). PostgreSQL 18.7 reports `Workers Planned` 2 and `Workers Launched` 0 on a `Gather` that was never executed.
- **FR-003**: The four actions MUST wire across messages, keymap, discovery and reducer, with no default chord.
- **FR-004**: `tests/postgres_integration.rs` MUST verify all four jumps against live PostgreSQL (PG 14-18 in hosted CI, 18.7 locally).
- **FR-005**: Governed docs MUST stay synced with zero em/en dashes.

## Limits

- All four need an `EXPLAIN ANALYZE` plan. A plain `EXPLAIN` reports none of the fields.
- Heap fetches are normal on recently changed pages. Lossy blocks mean the bitmap exceeded `work_mem`. A shortfall means fewer workers were available at run time. A never-executed node may be correct (`LIMIT` reached, empty outer side, false one-time filter).
- PostgreSQL 18.7 reports a parallel bitmap scan's lossy blocks per worker under `Workers`; the node's own count covers only the leader. The jump adds both, shown as the derived fact `Lossy Heap Blocks (workers)`. A server that reports no worker counts may leave a lossy parallel scan unreported.
- `Heap Fetches` needs no such sum: on 18.7 a parallel Index Only Scan with no leader participation still reported it on the node, and its `Workers` entries did not carry it.
- An empty notice says what the plan reports, not what happened during execution.
