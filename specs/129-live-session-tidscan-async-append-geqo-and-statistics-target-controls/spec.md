# Feature Specification: Live Session TID Scan, Async Append, GEQO & Statistics Target Controls (`129`)

**Feature Branch**: `feat/m83-live-session-tidscan-async-append-geqo-and-statistics-target-controls`
**Created**: 2026-12-15
**Status**: Complete

## Overview

When diagnosing PostgreSQL query plans alongside `set-enable-parallel-append`, `set-enable-partitionwise-join`, `set-enable-partitionwise-aggregate`, and `set-geqo-threshold`, operators regularly tune tuple-ID scans (`enable_tidscan`), asynchronous append across foreign/partition scans (`enable_async_append`), genetic query optimization (`geqo`), and per-column planner histogram granularity (`default_statistics_target`) live on the active connection. Feature `129` adds `set-enable-tidscan`, `set-enable-async-append`, `set-geqo`, and `set-default-statistics-target` with parameterized `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under `user_sql_gate`, conditional **Connection details** rows, and disconnect cleanup.

## User Scenarios and Testing

### User Story 1 - Live Session TID Scan, Async Append, GEQO & Statistics Target Tuning (`P1`)

When connected, idle and in autocommit (Feature 169: refused while a transaction is open), invoking `set-enable-tidscan`, `set-enable-async-append`, `set-geqo`, or `set-default-statistics-target` validates boolean (`on`/`off`) or bounded integer (`1..=10000` via `parse_default_statistics_target_input`) and `RESET` (`""`, `default`, `reset`) inputs locally before applying them cleanly to the live PostgreSQL session, updating the conditional rows inside **Connection details**, and clearing cached values on disconnect or target switch.

## Requirements

- **FR-001**: `src/connection/target.rs` and `src/connection/mod.rs` MUST extend `SessionPlannerGuc` with `EnableTidscan`, `EnableAsyncAppend`, `Geqo`, and `DefaultStatisticsTarget` and expose `MIN_DEFAULT_STATISTICS_TARGET`, `MAX_DEFAULT_STATISTICS_TARGET`, and `parse_default_statistics_target_input` (`src/connection/target/tests.rs`).
- **FR-002**: `Model` session state, `Action::{SetEnableTidscan, SetEnableAsyncAppend, SetGeqo, SetDefaultStatisticsTarget}`, keymap, discovery, **Connection details**, and disconnect reset logic MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST round-trip all four session planner settings (`set_planner_guc` set + `RESET`) against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
