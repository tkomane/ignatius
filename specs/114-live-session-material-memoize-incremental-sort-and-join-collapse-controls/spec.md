# Feature Specification: Live Session Materialize, Memoize, Incremental Sort & Join Collapse Controls (`114`)

**Feature Branch**: `feat/m68-live-session-material-memoize-incremental-sort-and-join-collapse-controls`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When diagnosing PostgreSQL query plans inside an active session alongside `set-enable-indexonlyscan`, `set-enable-sort`, `set-enable-hashagg`, and `set-seq-page-cost`, operators frequently need to isolate node materialization, memoized nested-loop lookups, incremental sorts, and explicit join-order collapse thresholds without editing their SQL buffer. Feature `114` adds live parameterized session controls for `enable_material` (`set-enable-material`), `enable_memoize` (`set-enable-memoize`), `enable_incremental_sort` (`set-enable-incremental-sort`), and `join_collapse_limit` (`set-join-collapse-limit`) with bounded `1..=1000` integer validation, `SHOW` read-back verification, and conditional **Connection details** display rows.

## User Scenarios and Testing

### User Story 1 - Live Parameterized Session Planner Controls (`P1`)

When connected to PostgreSQL and idle, running `set-enable-material`, `set-enable-memoize`, `set-enable-incremental-sort`, or `set-join-collapse-limit` opens a prefilled prompt, validates the input offline (`on`/`off` aliases, `1..=1000` for `join_collapse_limit`, or empty/`default`/`reset` to `RESET`), applies the setting under `user_sql_gate` via `pg_catalog.set_config($1, $2, false)` / `RESET` plus `SHOW` read-back, updates Connection details conditionally, and clears the cached overrides on disconnect or reconnect.

## Requirements

- **FR-001**: `src/connection/target.rs` MUST add `MIN_JOIN_COLLAPSE_LIMIT` (`1`) / `MAX_JOIN_COLLAPSE_LIMIT` (`1000`), extract shared `parse_pg_uint_guc_input`, implement `parse_join_collapse_limit_input`, and extend `SessionPlannerGuc` with `EnableMaterial`, `EnableMemoize`, `EnableIncrementalSort`, and `JoinCollapseLimit` (`src/connection/target/tests.rs`).
- **FR-002**: `Action::{SetEnableMaterial, SetEnableMemoize, SetEnableIncrementalSort, SetJoinCollapseLimit}` and `Model` state/rows MUST wire across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify all four controls and invalid `join_collapse_limit` bounds against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
