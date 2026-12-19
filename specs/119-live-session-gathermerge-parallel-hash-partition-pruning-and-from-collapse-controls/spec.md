# Feature Specification: Live Session Gather Merge, Parallel Hash, Partition Pruning & From Collapse Controls (`119`)

**Feature Branch**: `feat/m73-live-session-gathermerge-parallel-hash-partition-pruning-and-from-collapse-controls`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When diagnosing PostgreSQL query plans inside an active session alongside `set-enable-material`, `set-enable-memoize`, `set-enable-incremental-sort`, and `set-join-collapse-limit`, operators regularly need to isolate parallel gather-merge nodes, parallel hash joins, runtime/plan partition pruning, and `FROM`-list join-order collapse thresholds without editing their SQL buffer. Feature `119` adds live parameterized session controls for `enable_gathermerge` (`set-enable-gathermerge`), `enable_parallel_hash` (`set-enable-parallel-hash`), `enable_partition_pruning` (`set-enable-partition-pruning`), and `from_collapse_limit` (`set-from-collapse-limit`) with bounded `1..=1000` integer validation, `SHOW` read-back verification, and conditional **Connection details** display rows.

## User Scenarios and Testing

### User Story 1 - Live Parameterized Session Planner Controls (`P1`)

When connected to PostgreSQL and idle, running `set-enable-gathermerge`, `set-enable-parallel-hash`, `set-enable-partition-pruning`, or `set-from-collapse-limit` opens a prefilled prompt, validates the input offline (`on`/`off` aliases, `1..=1000` for `from_collapse_limit`, or empty/`default`/`reset` to `RESET`), applies the setting under `user_sql_gate` via `pg_catalog.set_config($1, $2, false)` / `RESET` plus `SHOW` read-back, updates Connection details conditionally, and clears the cached overrides on disconnect or reconnect.

## Requirements

- **FR-001**: `src/connection/target.rs` MUST add `MIN_FROM_COLLAPSE_LIMIT` (`1`) / `MAX_FROM_COLLAPSE_LIMIT` (`1000`), implement `parse_from_collapse_limit_input`, and extend `SessionPlannerGuc` with `EnableGathermerge`, `EnableParallelHash`, `EnablePartitionPruning`, and `FromCollapseLimit` (`src/connection/target/tests.rs`).
- **FR-002**: `Action::{SetEnableGathermerge, SetEnableParallelHash, SetEnablePartitionPruning, SetFromCollapseLimit}` and `Model` state/rows MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify all four controls and invalid `from_collapse_limit` bounds against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
