# Feature Specification: Live Session Client Messages, Quote Identifiers, Check Function Bodies & Row Security Controls (`164`)

**Feature Branch**: `feat/m118-live-session-client-min-messages-quote-idents-check-fn-bodies-row-security`
**Created**: 2026-12-17
**Status**: Complete

## Overview

Extending live PostgreSQL session tuning in `src/connection/target.rs`, Feature `164` adds four PostgreSQL 14-18 USERSET session controls (`client_min_messages`, `quote_all_identifiers`, `check_function_bodies`, `row_security`) with enum/boolean validation (`debug5`..`debug1`/`log`/`notice`/`warning`/`error`, `on`/`off`), empty/`default`/`reset` `RESET` semantics, current-value prefill, conditional **Connection details** rows, and disconnect reset.

## User Scenarios and Testing

### User Story 1 - Live Session Messaging, Quoting, Body Validation & Row Security Controls (`P1`)

While connected to PostgreSQL, an operator can tune or reset `client_min_messages`, `quote_all_identifiers`, `check_function_bodies`, and `row_security` via `set-client-min-messages`, `set-quote-all-identifiers`, `set-check-function-bodies`, and `set-row-security`, observe active overrides in **Connection details** (`Client msgs`, `Quote idents`, `Check fn bodies`, `Row security`), and rely on automatic disconnect cleanup without touching server configuration or editor drafts.

## Requirements

- **FR-001**: `src/connection/target.rs` (re-exported via `src/connection/mod.rs`) MUST define `SessionPlannerGuc::{ClientMinMessages, QuoteAllIdentifiers, CheckFunctionBodies, RowSecurity}` and `parse_client_min_messages_input` (reusing `parse_pg_bool_guc_input` for the three boolean GUCs) with unit tests in `src/connection/target/tests.rs`.
- **FR-002**: `Action::{SetClientMinMessages, SetQuoteAllIdentifiers, SetCheckFunctionBodies, SetRowSecurity}` MUST wire across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, and `src/app/update.rs` with discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify all four GUCs round-trip and reset against live PostgreSQL 18.7 and reject invalid inputs via `DiagnosticKind::Usage`.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
