# Tasks: Live Session Role and work_mem Controls (`088`)

**Input**: `specs/088-live-session-role-and-work-mem/{spec.md,plan.md}`

## Phase 1: Pure Validation & Live Session SQL

- [x] T001 Add `MAX_ROLE_NAME_BYTES`, `MIN_WORK_MEM_KB`, `MAX_WORK_MEM_KB`, `parse_role_name_input`, and `parse_work_mem_input` in `src/connection/target.rs` and `src/connection/mod.rs` (+ sidecar `src/connection/target/tests.rs`)
- [x] T002 Add `Session::set_session_role` and `Session::set_work_mem` in `src/postgres/session.rs`

## Phase 2: TEA State, Prompts, Discovery, Keymap, UI & Runtime

- [x] T003 Wire `Action::{SetSessionRole, SetWorkMem}`, `Message::{SessionRoleUpdated, WorkMemUpdated}`, `Effect::{SetSessionRole, SetWorkMem}`, `NamePurpose::{SetSessionRole, SetWorkMem}`, and `Model::{session_role, session_work_mem}` across `message.rs` and `model.rs`
- [x] T004 Wire prompt labels (`src/ui/widgets/overlays.rs`), conditional `Connection details` rows (`src/ui/widgets/palette.rs`), `ui/keymap.rs`, `discovery.rs`, `update.rs`, and `cli/interactive.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T005 Add tests in `src/app/discovery/tests.rs`, `src/app/update/tests.rs`, `src/ui/layout/tests.rs`, and `tests/postgres_integration.rs`
- [x] T006 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `CHANGELOG.md`, `README.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T007 Run `cargo fmt --all`, focused suites, live PG integration, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
