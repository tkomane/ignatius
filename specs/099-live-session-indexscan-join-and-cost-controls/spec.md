# Feature Specification: Live Session Index Scan, Join, and Random Page Cost Controls (`099`)

**Feature Branch**: `feat/m53-live-session-indexscan-join-and-cost-controls`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When diagnosing PostgreSQL query plan stability and storage cost estimation alongside `jit`, `enable_seqscan`, and `max_parallel_workers_per_gather`, operators routinely test disabling index scans (`enable_indexscan`), disabling hash joins (`enable_hashjoin`), disabling nested loops (`enable_nestloop`), or tuning SSD vs spinning-disk random I/O cost (`random_page_cost`) cleanly without editing query text or losing draft buffers. Feature `099` extends `SessionPlannerGuc` and adds `set-enable-indexscan`, `set-enable-hashjoin`, `set-enable-nestloop`, and `set-random-page-cost` via parameterized `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under `user_sql_gate`.

## User Scenarios and Testing

### User Story 1 - Live Planner & Cost Tuning (`P1`)

When a usable session is not busy and is in autocommit (Feature 169: refused while a transaction is open), `set-enable-indexscan`, `set-enable-hashjoin`, `set-enable-nestloop`, and `set-random-page-cost` open `NamePrompt::for_planner_guc` prefilled with any confirmed override. Submitting `on`/`off` aliases (`enable_*`) or a finite `0.1..=100.0` float (`random_page_cost`) applies the setting via parameterized `pg_catalog.set_config`, reads back `SHOW <guc>`, and surfaces `Index scan`, `Hash join`, `Nested loop`, and `Random page cost` rows inside **Connection details** (with `Token::Warning` when `"off"` or `!= "4"`). Submitting empty/`default`/`reset` executes `RESET <guc>`. Invalid inputs refuse cleanly without issuing SQL effects, and stale connection-generation updates are ignored.

## Requirements

- **FR-001**: `src/connection/target.rs` (+ re-exports in `src/connection/mod.rs` and tests in `src/connection/target/tests.rs`) MUST define `MIN_RANDOM_PAGE_COST = 0.1`, `MAX_RANDOM_PAGE_COST = 100.0`, `parse_random_page_cost_input`, and `SessionPlannerGuc::{EnableIndexscan, EnableHashjoin, EnableNestloop, RandomPageCost}`.
- **FR-002**: `tests/postgres_integration.rs` MUST verify live PostgreSQL `pg_catalog.set_config`/`RESET` + `SHOW` read-back and invalid-input refusals for all four planner/cost GUCs.
- **FR-003**: `Action::{SetEnableIndexscan, SetEnableHashjoin, SetEnableNestloop, SetRandomPageCost}` and corresponding `Model` fields/UI rows MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with unit, discovery, layout, and reducer tests.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
