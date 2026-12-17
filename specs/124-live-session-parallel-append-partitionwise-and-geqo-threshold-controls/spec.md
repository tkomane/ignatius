# Feature Specification: Live Session Parallel Append, Partitionwise & GEQO Threshold Controls (`124`)

**Feature Branch**: `feat/m78-live-session-parallel-append-partitionwise-and-geqo-threshold-controls`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When diagnosing PostgreSQL query plans alongside `set-enable-gathermerge`, `set-enable-parallel-hash`, `set-enable-partition-pruning`, and `set-from-collapse-limit`, operators regularly tune parallel append (`enable_parallel_append`), partitionwise joins (`enable_partitionwise_join`), partitionwise aggregation (`enable_partitionwise_aggregate`), and genetic query optimization join thresholds (`geqo_threshold`) live on the active connection. Feature `124` adds `set-enable-parallel-append`, `set-enable-partitionwise-join`, `set-enable-partitionwise-aggregate`, and `set-geqo-threshold` with parameterized `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under `user_sql_gate`, conditional **Connection details** rows, and disconnect cleanup.

## User Scenarios and Testing

### User Story 1 - Live Session Parallel Append, Partitionwise & GEQO Threshold Tuning (`P1`)

When connected, idle and in autocommit (Feature 169: refused while a transaction is open), invoking `set-enable-parallel-append`, `set-enable-partitionwise-join`, `set-enable-partitionwise-aggregate`, or `set-geqo-threshold` validates boolean (`on`/`off`) or bounded integer (`2..=1000` via `parse_geqo_threshold_input`) and `RESET` (`""`, `default`, `reset`) inputs locally before applying them cleanly to the live PostgreSQL session, updating the conditional rows inside **Connection details**, and clearing cached values on disconnect or target switch.

## Requirements

- **FR-001**: `src/connection/target.rs` and `src/connection/mod.rs` MUST extend `SessionPlannerGuc` with `EnableParallelAppend`, `EnablePartitionwiseJoin`, `EnablePartitionwiseAggregate`, and `GeqoThreshold` and expose `MIN_GEQO_THRESHOLD`, `MAX_GEQO_THRESHOLD`, and `parse_geqo_threshold_input` (`src/connection/target/tests.rs`).
- **FR-002**: `Model` session state, `Action::{SetEnableParallelAppend, SetEnablePartitionwiseJoin, SetEnablePartitionwiseAggregate, SetGeqoThreshold}`, keymap, discovery, **Connection details**, and disconnect reset logic MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST round-trip all four session planner settings (`set_planner_guc` set + `RESET`) against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
