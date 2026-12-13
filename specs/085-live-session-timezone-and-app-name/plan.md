# Implementation Plan: Live Session TimeZone and Application Name Controls (`085`)

**Branch**: `feat/m39-session-timezone-and-app-name`
**Spec**: `specs/085-live-session-timezone-and-app-name/spec.md`

## Summary

Add `parse_timezone_input` and `validate_application_name_input` in `src/connection/target.rs` (+ sidecar `tests.rs`), add `Session::set_session_timezone` and `Session::set_application_name` in `src/postgres/session.rs` using `pg_catalog.set_config` / `RESET` + `SHOW` read-back, and wire `set-session-timezone` / `set-application-name` across `message.rs`, `model.rs`, `overlays.rs`, `palette.rs`, `keymap.rs`, `discovery.rs`, `update.rs`, and `cli/interactive.rs`. Verify with unit, discovery, reducer, UI, `documentation_matches_the_build`, live PostgreSQL integration, `xtask verify`, and `xtask security`.
