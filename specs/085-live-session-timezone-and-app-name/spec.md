# Feature Specification: Live Session TimeZone and Application Name Controls (`085`)

**Feature Branch**: `feat/m39-session-timezone-and-app-name`
**Created**: 2026-12-13
**Status**: Complete

## Overview

When inspecting timestamptz results across regions or tagging interactive sessions for `pg_stat_activity` observability, operators need to change PostgreSQL `TimeZone` (`SET TimeZone` / `RESET TimeZone`) and `application_name` mid-session without editing their active SQL buffer or polluting query history. This feature adds `set-session-timezone` (`Action::SetSessionTimezone`) and `set-application-name` (`Action::SetApplicationName`) under `"Session"` discovery using interactive `NamePrompt` inputs, parameterized `pg_catalog.set_config(...)` / `RESET` execution under `user_sql_gate` with `SHOW` read-back, and conditional `Time zone` and `App name` rows in **Connection details**.

## User Scenarios and Testing

### User Story 1 - Update or Reset Session TimeZone Live Without Touching Draft SQL (Priority: P1)

An operator connected to PostgreSQL (not busy, and in autocommit (Feature 169: refused while a transaction is open)) runs `set-session-timezone` from the Command Palette or `[keys]`. Entering an IANA/POSIX time zone such as `America/New_York`, `UTC`, or `UTC+2` executes parameterized `pg_catalog.set_config('TimeZone', $1, false)` serialized under `user_sql_gate`, reads back `SHOW TimeZone`, stores it on `Model::session_timezone`, and surfaces it in **Connection details** without touching the editor draft or history; submitting an empty string, `default`, or `reset` runs `RESET TimeZone`.

### User Story 2 - Update or Reset Session `application_name` Live (Priority: P1)

An operator runs `set-application-name` and enters a printable ASCII string up to `MAX_APPLICATION_NAME_BYTES = 63` (PostgreSQL `NAMEDATALEN - 1`). Ignatius executes parameterized `pg_catalog.set_config('application_name', $1, false)` (or `RESET application_name` for empty/`default`/`reset`), reads back `SHOW application_name`, stores it on `Model::session_application_name`, and displays it in **Connection details**.

## Requirements

- **FR-001**: `src/connection/target.rs` (re-exported in `src/connection/mod.rs`) MUST define `MAX_TIMEZONE_BYTES = 128`, `MAX_APPLICATION_NAME_BYTES = 63`, `parse_timezone_input`, and `validate_application_name_input` with sidecar unit tests in `src/connection/target/tests.rs`.
- **FR-002**: `src/postgres/session.rs` MUST implement `Session::set_session_timezone` and `Session::set_application_name` serialized under `user_sql_gate` using parameterized `pg_catalog.set_config(...)` or `RESET` plus `SHOW` read-back (`row.get(0)`).
- **FR-003**: `Action::{SetSessionTimezone, SetApplicationName}` and `NamePurpose::{SetSessionTimezone, SetApplicationName}` MUST wire across `message.rs`, `model.rs`, `ui/widgets/overlays.rs`, `ui/widgets/palette.rs`, `ui/keymap.rs` (`set-session-timezone`, `set-application-name`), `discovery.rs`, `update.rs`, and `cli/interactive.rs`.
- **FR-004**: Docs (`keymap.md`, `compatibility.md`, `roadmap.md`, `agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
