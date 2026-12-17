# Feature Specification: Live Session Role and work_mem Controls (`088`)

**Feature Branch**: `feat/m42-live-session-role-and-work-mem`
**Created**: 2026-12-13
**Status**: Complete

## Overview

When troubleshooting privilege boundaries (`SET ROLE` / `RESET ROLE`) or tuning memory for heavy sort/hash queries (`work_mem`) mid-session, operators need live session controls that take effect immediately on the active PostgreSQL connection without editing the draft SQL buffer or polluting query history. This feature adds `set-session-role` (`Action::SetSessionRole`) and `set-work-mem` (`Action::SetWorkMem`) under `"Session"` discovery using interactive `NamePrompt` inputs, serialized execution under `user_sql_gate` with `SELECT current_user::text` / `SHOW work_mem` read-back, and conditional `Effective role` and `work_mem` rows inside **Connection details**.

## User Scenarios and Testing

### User Story 1 - Switch or Reset Effective Session ROLE Live (Priority: P1)

An operator connected to PostgreSQL (not busy, and in autocommit (Feature 169: refused while a transaction is open)) runs `set-session-role` from the Command Palette or `[keys]`. Entering a role name within `MAX_ROLE_NAME_BYTES = 63` runs `SET ROLE <quoted_ident>` under `user_sql_gate` (while empty input, `none`, `default`, or `reset` runs `RESET ROLE`), reads back `SELECT current_user::text`, updates `Model::session_role`, and surfaces `Effective role` in **Connection details** (highlighted with `Token::Warning` whenever it differs from the login role) without altering editor SQL or history.

### User Story 2 - Adjust or Reset Live Session `work_mem` Safely (Priority: P1)

An operator runs `set-work-mem` and enters a memory budget in `kB`, `MB`, or `GB` within `MIN_WORK_MEM_KB = 64` (64kB) and `MAX_WORK_MEM_KB = 16_777_216` (16GB), or empty/`default`/`reset`. Ignatius normalizes the value, runs parameterized `pg_catalog.set_config('work_mem', $1, false)` (or `RESET work_mem`), reads back `SHOW work_mem`, updates `Model::session_work_mem`, and surfaces `work_mem` in **Connection details**.

## Requirements

- **FR-001**: `src/connection/target.rs` (re-exported in `src/connection/mod.rs`) MUST define `MAX_ROLE_NAME_BYTES = 63`, `MIN_WORK_MEM_KB = 64`, `MAX_WORK_MEM_KB = 16 * 1024 * 1024`, `parse_role_name_input`, and `parse_work_mem_input` with sidecar tests in `src/connection/target/tests.rs`.
- **FR-002**: `src/postgres/session.rs` MUST implement `Session::set_session_role` (`SET ROLE` / `RESET ROLE` + `SELECT current_user::text`) and `Session::set_work_mem` (`apply_session_guc_setting("work_mem", ...)`) serialized under `user_sql_gate`.
- **FR-003**: `Action::{SetSessionRole, SetWorkMem}`, `NamePurpose::{SetSessionRole, SetWorkMem}`, `Message::{SessionRoleUpdated, WorkMemUpdated}`, and `Effect::{SetSessionRole, SetWorkMem}` MUST wire across `message.rs`, `model.rs`, `ui/widgets/overlays.rs`, `ui/widgets/palette.rs`, `ui/keymap.rs` (`set-session-role`, `set-work-mem`), `discovery.rs`, `update.rs`, and `cli/interactive.rs`.
- **FR-004**: Docs (`keymap.md`, `compatibility.md`, `roadmap.md`, `agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
