# Tasks: Live Session TimeZone and Application Name Controls (`085`)

**Input**: `specs/085-live-session-timezone-and-app-name/{spec.md,plan.md}`

## Phase 1: Pure Validation & Live Session SQL

- [x] T001 Add `MAX_TIMEZONE_BYTES`, `MAX_APPLICATION_NAME_BYTES`, `parse_timezone_input`, and `validate_application_name_input` in `src/connection/target.rs` and `src/connection/mod.rs` (+ sidecar `src/connection/target/tests.rs`)
- [x] T002 Add `Session::set_session_timezone` and `Session::set_application_name` in `src/postgres/session.rs`

## Phase 2: TEA State, Prompts, Discovery, Keymap, UI & Runtime

- [x] T003 Wire `Action::{SetSessionTimezone, SetApplicationName}`, `Message::{SessionTimezoneUpdated, ApplicationNameUpdated}`, `Effect::{SetSessionTimezone, SetApplicationName}`, `NamePurpose::{SetSessionTimezone, SetApplicationName}`, and `Model::{session_timezone, session_application_name}` across `message.rs` and `model.rs`
- [x] T004 Wire prompt labels (`src/ui/widgets/overlays.rs`), conditional `Connection details` rows (`src/ui/widgets/palette.rs`), `ui/keymap.rs`, `discovery.rs`, `update.rs`, and `cli/interactive.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T005 Add tests in `src/app/discovery/tests.rs`, `src/app/update/tests.rs`, `src/ui/layout/tests.rs`, and `tests/postgres_integration.rs`
- [x] T006 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `CHANGELOG.md`, `README.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T007 Run `cargo fmt --all`, live PG integration (if DB available), `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green checks, and squash-merge into `main`
