# Feature Specification: Live Session Date Style Order, Parallel Maintenance Workers, IO Concurrency & Vacuum Cost Delay, plus Session Settings Refused in a Transaction (`169`)

**Feature Branch**: `feat/m123-live-session-datestyle-order-par-maint-workers-io-concurrency-vacuum-delay`
**Created**: 2026-12-17
**Status**: Implemented; hosted CI (PG 14-18) pending

## Overview

Feature `169` first fixes a truthfulness defect in every live session control, then adds four PostgreSQL USERSET session controls (`DateStyle` input order, `max_parallel_maintenance_workers`, `effective_io_concurrency`, `vacuum_cost_delay`).

## Owner decision (2026-12-17)

Session settings are **refused** while a transaction is open. They are not tracked and reconciled across `COMMIT` and `ROLLBACK`.

A `set_config(..., false)` or `RESET` made inside a transaction is transactional: `ROLLBACK`, and `ROLLBACK TO SAVEPOINT`, restore the old value on the server while **Connection details** keeps showing the new one. The correct value after a rollback may be an earlier override, and savepoints and rollbacks can come from typed SQL, so tracking cannot be truthful without re-reading the server. Refusal removes the whole class, and matches `toggle-read-only` and `set-session-isolation`.

## User Scenarios and Testing

### User Story 1 - A session control never reports a value a rollback will undo (`P1`)

1. **Given** an open transaction, **When** any session-setting action is checked, invoked or submitted, **Then** it is unavailable, sends nothing, keeps the cached value and says `End the active transaction (COMMIT or ROLLBACK) before updating <subject>.`
2. **Given** a session whose transaction state could not be read, **When** a session control is invoked, **Then** it is refused with a message that asks for any statement to be run first, and does not claim a transaction is open.
3. **Given** a newly opened session, whether at launch, after a switch or after a lost connection, **When** it reports connected, **Then** it is in autocommit and session controls are available.

### User Story 2 - Live date input order, maintenance workers, IO concurrency and vacuum delay (`P1`)

While connected and in autocommit, an operator can tune or reset `DateStyle` input order (`set-datestyle-order`), `max_parallel_maintenance_workers` (`set-parallel-maintenance-workers`), `effective_io_concurrency` (`set-effective-io-concurrency`) and `vacuum_cost_delay` (`set-vacuum-cost-delay`), see confirmed overrides in **Connection details** (`Date style`, `Par maint workers`, `IO concurrency`, `Vacuum delay`), and rely on disconnect cleanup without touching server configuration or editor drafts.

## Requirements

- **FR-001**: Every session-setting action (planner GUCs, `work_mem`, the three timeouts, `TimeZone`, `application_name`, `ROLE`, `search_path`) MUST require `TransactionState::Autocommit` when offered, when invoked and when submitted. The `toggle-read-only` disable review MUST re-check the same guard on confirmation.
- **FR-002**: `src/connection/target.rs` (re-exported via `src/connection/mod.rs`) MUST define `SessionPlannerGuc::{DateStyle, ParallelMaintenanceWorkers, EffectiveIoConcurrency, VacuumCostDelay}` and their parsers. Each parser MUST accept its own `SHOW` output.
- **FR-003**: `DateStyle` MUST keep ISO output: only the `MDY`, `DMY` or `YMD` input order is accepted, because partition bound parsing and generated SQL literals read server text in ISO form.
- **FR-004**: `max_parallel_maintenance_workers` accepts `0..=1024`, `effective_io_concurrency` `0..=1000`, `vacuum_cost_delay` `0..=100` milliseconds with an optional `ms` or `us` suffix, and is not rounded. Empty, `default` and `reset` run `RESET`.
- **FR-005**: The four actions MUST wire across messages, model, keymap, discovery, palette and reducer, with no default chord.
- **FR-006**: `tests/postgres_integration.rs` MUST show the rollback behaviour behind FR-001 and verify all four GUCs against live PostgreSQL (PG 14-18 in hosted CI, 18.7 locally).
- **FR-007**: Governed docs MUST stay synced with zero em/en dashes.

## Limits

- `DateStyle` changes only how PostgreSQL reads ambiguous date input in this session. A server or role default with another output style is replaced by ISO while the override is set, and such a default shown as a prefill is not accepted back unchanged.
- `max_parallel_maintenance_workers` affects `CREATE INDEX` and `VACUUM` run in this session, still capped by `max_parallel_workers` and `max_worker_processes`.
- `effective_io_concurrency` is a hint. The [PostgreSQL 17 documentation](https://www.postgresql.org/docs/17/runtime-config-resource.html) says that where `posix_fadvise` is missing any non-zero value is an error; the [PostgreSQL 18 page](https://www.postgresql.org/docs/18/runtime-config-resource.html) does not say so (both checked 2026-12-17). A server error is shown as is.
- `vacuum_cost_delay` throttles manual `VACUUM` and `ANALYZE` in this session only. Autovacuum uses `autovacuum_vacuum_cost_delay`.
- A value changed by SQL the user types (`SET`, `RESET ALL`, `DISCARD ALL`) is not observed. Connection details shows the value last confirmed by a session control.
- The guard runs when the request is made. A session write already sent is not ordered against a `BEGIN` submitted before the server replies.
