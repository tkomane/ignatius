# Feature Specification: Live Session Synchronous Commit, Bytea Output, IntervalStyle & Extra Float Digits Controls (`159`)

**Feature Branch**: `feat/m113-live-session-synchronous-commit-bytea-output-intervalstyle-and-extra-float-digits-controls`
**Created**: 2026-12-16
**Status**: Complete

## Overview

Extending live PostgreSQL session tuning in `src/connection/target.rs`, Feature `159` adds four PostgreSQL 14-18 USERSET session controls (`synchronous_commit`, `bytea_output`, `intervalstyle`, `extra_float_digits`) with bounds/enum validation (`on`/`off`/`local`/`remote_write`/`remote_apply`, `hex`/`escape`, `postgres`/`postgres_verbose`/`sql_standard`/`iso_8601`, `-15..=3`), empty/`default`/`reset` `RESET` semantics, current-value prefill, conditional **Connection details** rows, and disconnect reset.

## User Scenarios and Testing

### User Story 1 - Live Session Commit Durability, Formatting & Precision Controls (`P1`)

While connected to PostgreSQL, an operator can tune or reset `synchronous_commit`, `bytea_output`, `intervalstyle`, and `extra_float_digits` via `set-synchronous-commit`, `set-bytea-output`, `set-intervalstyle`, and `set-extra-float-digits`, observe active overrides in **Connection details** (`Sync commit`, `Bytea output`, `Interval style`, `Float digits`), and rely on automatic disconnect cleanup without touching server configuration or editor drafts.

## Requirements

- **FR-001**: `src/connection/target.rs` (re-exported via `src/connection/mod.rs`) MUST define `MIN_EXTRA_FLOAT_DIGITS`, `MAX_EXTRA_FLOAT_DIGITS`, `SessionPlannerGuc::{SynchronousCommit, ByteaOutput, IntervalStyle, ExtraFloatDigits}`, and parsers (`parse_synchronous_commit_input`, `parse_bytea_output_input`, `parse_intervalstyle_input`, `parse_extra_float_digits_input`) with unit tests in `src/connection/target/tests.rs`.
- **FR-002**: `Action::{SetSynchronousCommit, SetByteaOutput, SetIntervalStyle, SetExtraFloatDigits}` MUST wire across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, and `src/app/update.rs` with discovery, layout, and reducer tests.
- **FR-003**: `tests/postgres_integration.rs` MUST verify all four GUCs round-trip and reset against live PostgreSQL 18.7 and reject invalid inputs via `DiagnosticKind::Usage`.
- **FR-004**: Governed docs MUST stay synced with zero em/en dashes.
