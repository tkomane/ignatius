# Implementation Plan: Live Transaction Isolation Controls & Enriched Session Details (`082`)

**Branch**: `feat/m36-tx-isolation-and-session-details`
**Spec**: `specs/082-transaction-isolation-and-session-details/spec.md`

## Summary

Extend `src/query/tx.rs` (+ sidecar `tests.rs`) with `IsolationLevel`, `TxOperation::BeginWithIsolation`, and `format_set_session_isolation_sql`; add server read-back (`SHOW transaction_isolation` / `SHOW default_transaction_isolation`) in `src/postgres/session.rs`; wire `Action::{SetSessionIsolation, BeginTransactionWithIsolation}`, `Purpose::{SetSessionIsolation, BeginWithIsolation}`, header `[iso: RR|SER]` badge, and compact `Backend`/`Transaction`/`Isolation` rows in `Connection details`; verify with focused unit/discovery/reducer/UI tests, live PostgreSQL 18.7 integration, `xtask verify`, and `xtask security`.
