# Feature Specification: Live Session Plan Cache Mode, Constraint Exclusion, Parallel Leader Participation & Hash Mem Multiplier Controls (`134`)

**Feature Branch**: `feat/m88-live-session-plan-cache-hash-mem-parallel-leader-and-constraint-exclusion-controls`
**Created**: 2026-12-15
**Status**: Complete

## Overview

When tuning PostgreSQL prepared-statement caching, partitioned query pruning, parallel execution, and hash memory budgets alongside `set-enable-tidscan`, `set-enable-async-append`, `set-geqo`, and `set-default-statistics-target`, operators adjust `plan_cache_mode` (`auto`, `force_generic_plan`, `force_custom_plan`), `constraint_exclusion` (`partition`, `on`, `off`), `parallel_leader_participation` (`on`/`off`), and `hash_mem_multiplier` (`1.0..=1000.0`) live on the active connection. Feature `134` adds `set-plan-cache-mode`, `set-constraint-exclusion`, `set-parallel-leader-participation`, and `set-hash-mem-multiplier` routed through parameterized `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under `user_sql_gate`, conditional **Connection details** rows, and disconnect cleanup.

## User Scenarios and Testing

### User Story 1 - Live Session Plan Cache, Constraint Exclusion, Parallel Leader & Hash Mem Multiplier Tuning (`P1`)

When connected, idle and in autocommit (Feature 169: refused while a transaction is open), invoking `set-plan-cache-mode`, `set-constraint-exclusion`, `set-parallel-leader-participation`, or `set-hash-mem-multiplier` validates enum, boolean (`on`/`off`), or bounded real (`1.0..=1000.0`) and `RESET` (`""`, `default`, `reset`) inputs locally before applying them to the live PostgreSQL session, updating the conditional rows inside **Connection details**, and clearing cached values on disconnect or target switch.

## Requirements

- **FR-001**: `src/connection/target.rs` and `src/connection/mod.rs` MUST extend `SessionPlannerGuc` with `PlanCacheMode`, `ConstraintExclusion`, `ParallelLeaderParticipation`, and `HashMemMultiplier`, and expose `MIN_HASH_MEM_MULTIPLIER`, `MAX_HASH_MEM_MULTIPLIER`, `parse_plan_cache_mode_input`, `parse_constraint_exclusion_input`, and `parse_hash_mem_multiplier_input` (`src/connection/target/tests.rs`).
- **FR-002**: `Model` session state, `Action::{SetPlanCacheMode, SetConstraintExclusion, SetParallelLeaderParticipation, SetHashMemMultiplier}`, keymap, discovery, **Connection details**, and disconnect reset logic MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST round-trip all four session planner settings (`set_planner_guc` set + `RESET`) against live PostgreSQL 14-18.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
