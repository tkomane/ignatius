# Feature Specification: Live Session Bitmap Scan, Merge Join, and Memory Controls (`104`)

**Feature Branch**: `feat/m58-live-session-bitmapscan-mergejoin-and-memory-controls`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When diagnosing PostgreSQL query plan transitions alongside `jit`, `enable_seqscan`, `enable_indexscan`, `enable_hashjoin`, `enable_nestloop`, `work_mem`, and `random_page_cost`, operators regularly test disabling bitmap heap scans (`enable_bitmapscan`), disabling merge joins (`enable_mergejoin`), or adjusting session index/maintenance budgets (`maintenance_work_mem`) and planner cache sizing estimates (`effective_cache_size`) cleanly without editing query text or losing draft buffers. Feature `104` extends `SessionPlannerGuc` and adds `set-enable-bitmapscan`, `set-enable-mergejoin`, `set-maintenance-work-mem`, and `set-effective-cache-size` via parameterized `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under `user_sql_gate`.

## User Scenarios and Testing

### User Story 1 - Live Bitmap/Merge Toggles & Memory Budget Controls (`P1`)

When a usable session is not busy and is in autocommit (Feature 169: refused while a transaction is open), `set-enable-bitmapscan`, `set-enable-mergejoin`, `set-maintenance-work-mem`, and `set-effective-cache-size` open `NamePrompt::for_planner_guc` prefilled with any confirmed override. Submitting `on`/`off` aliases (`enable_*`) or a bounded memory size (`1MB..=64GB` for `maintenance_work_mem`, `1MB..=1024GB` for `effective_cache_size` with `kB`/`MB`/`GB` or bare integer `kB`) applies the setting via parameterized `pg_catalog.set_config`, reads back `SHOW <guc>`, and surfaces conditional `Bitmap scan`, `Merge join`, `Maint work_mem`, and `Effective cache` rows inside **Connection details** (highlighting `"off"` toggles with `Token::Warning`). Submitting empty/`default`/`reset` executes `RESET <guc>`. Invalid inputs refuse cleanly without issuing SQL effects, and stale connection-generation updates are ignored.

## Requirements

- **FR-001**: `src/connection/target.rs` (+ re-exports in `src/connection/mod.rs` and tests in `src/connection/target/tests.rs`) MUST define `MIN_MAINTENANCE_WORK_MEM_KB`, `MAX_MAINTENANCE_WORK_MEM_KB`, `MIN_EFFECTIVE_CACHE_SIZE_KB`, `MAX_EFFECTIVE_CACHE_SIZE_KB`, `parse_maintenance_work_mem_input`, `parse_effective_cache_size_input`, and `SessionPlannerGuc::{EnableBitmapscan, EnableMergejoin, MaintenanceWorkMem, EffectiveCacheSize}`.
- **FR-002**: `Action::{SetEnableBitmapscan, SetEnableMergejoin, SetMaintenanceWorkMem, SetEffectiveCacheSize}` and `Model` state/UI rows MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with unit, discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify live PostgreSQL `pg_catalog.set_config`/`RESET` + `SHOW` read-back and invalid-input refusals for all four settings.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
