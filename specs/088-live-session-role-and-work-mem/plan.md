# Implementation Plan: Live Session Role and work_mem Controls (`088`)

**Branch**: `feat/m42-live-session-role-and-work-mem`
**Spec**: `specs/088-live-session-role-and-work-mem/spec.md`

## Summary

Add `parse_role_name_input` and `parse_work_mem_input` in `src/connection/target.rs` (+ sidecar `tests.rs`), add `Session::set_session_role` and `Session::set_work_mem` in `src/postgres/session.rs`, and wire `set-session-role` / `set-work-mem` across `message.rs`, `model.rs`, `overlays.rs`, `palette.rs`, `keymap.rs`, `discovery.rs`, `update.rs`, and `cli/interactive.rs`. Verify with unit, discovery, reducer, UI, `documentation_matches_the_build`, `workflow_contract`, live PostgreSQL integration, `xtask verify`, and `xtask security`.
