# Feature Specification: Live Session Index-Only Scan, Sort, Hash Agg, and Sequential Cost Controls (`109`)

**Feature Branch**: `feat/m63-live-session-indexonlyscan-sort-hashagg-and-seq-cost-controls`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When diagnosing PostgreSQL query plan transitions alongside `jit`, `enable_seqscan`, `enable_indexscan`, `enable_bitmapscan`, `enable_hashjoin`, `enable_nestloop`, `enable_mergejoin`, `random_page_cost`, `work_mem`, `maintenance_work_mem`, and `effective_cache_size`, operators regularly test disabling index-only scans (`enable_indexonlyscan`), explicit sorts (`enable_sort`), or hash aggregates (`enable_hashagg`), or adjusting sequential scan cost (`seq_page_cost`) cleanly without editing query text or losing draft buffers. Feature `109` extends `SessionPlannerGuc` and adds `set-enable-indexonlyscan`, `set-enable-sort`, `set-enable-hashagg`, and `set-seq-page-cost` via parameterized `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under `user_sql_gate`.

## User Scenarios and Testing

### User Story 1 - Live Index-Only Scan, Sort, Hash Agg, and Seq Cost Controls (`P1`)

When a usable session is not busy and is in autocommit (Feature 169: refused while a transaction is open), `set-enable-indexonlyscan`, `set-enable-sort`, `set-enable-hashagg`, and `set-seq-page-cost` open `NamePrompt::for_planner_guc` prefilled with any confirmed override. Submitting `on`/`off` aliases (`enable_*`) or a finite positive cost (`0.1..=100.0` for `seq_page_cost`, formatted up to 4 decimal places with trailing zeros trimmed) applies the setting via parameterized `pg_catalog.set_config`, reads back `SHOW <guc>`, and surfaces conditional `Index-only scan`, `Sort`, `Hash agg`, and `Seq page cost` rows inside **Connection details** (highlighting `"off"` toggles and non-`"1"` `seq_page_cost` overrides with `Token::Warning`). Submitting empty/`default`/`reset` executes `RESET <guc>`. Invalid inputs refuse cleanly without issuing SQL effects, and stale connection-generation updates are ignored.

## Requirements

- **FR-001**: `src/connection/target.rs` (+ re-exports in `src/connection/mod.rs` and tests in `src/connection/target/tests.rs`) MUST define `MIN_SEQ_PAGE_COST`, `MAX_SEQ_PAGE_COST`, shared `parse_pg_cost_guc_input`, `parse_seq_page_cost_input`, and `SessionPlannerGuc::{EnableIndexonlyscan, EnableSort, EnableHashagg, SeqPageCost}`.
- **FR-002**: `Action::{SetEnableIndexonlyscan, SetEnableSort, SetEnableHashagg, SetSeqPageCost}` and `Model` state/UI rows (`session_enable_indexonlyscan`, `session_enable_sort`, `session_enable_hashagg`, `session_seq_page_cost`, plus raising Connection details overlay max size to `(96, 48)` so all rows fit at `140x50`) MUST wire cleanly across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with unit, discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify live PostgreSQL `pg_catalog.set_config`/`RESET` + `SHOW` read-back and invalid-input refusals for all four settings across PostgreSQL 14-18.
- **FR-004**: Security posture stays identical to existing session GUC controls: no new secret or credential routes, all updates routed through static allowlisted GUC names and parameterized `pg_catalog.set_config($1, $2, false)` / `RESET` under `user_sql_gate`.
- **FR-005**: Governed docs MUST stay synced with zero em/en dashes.
