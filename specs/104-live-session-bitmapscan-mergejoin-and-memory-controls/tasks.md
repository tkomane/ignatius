# Tasks: Live Session Bitmap Scan, Merge Join, and Memory Controls (`104`)

**Input**: `specs/104-live-session-bitmapscan-mergejoin-and-memory-controls/{spec.md,plan.md}`

## Phase 1: Pure Validators & Live PG Verification

- [x] T001 Add memory GUC bounds/parsers and `SessionPlannerGuc::{EnableBitmapscan, EnableMergejoin, MaintenanceWorkMem, EffectiveCacheSize}` in `src/connection/target.rs` (+ `mod.rs` and `tests.rs`)
- [x] T002 Add `interactive_session_bitmapscan_mergejoin_and_memory_controls_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, UI & Reducer

- [x] T003 Wire `Action::{SetEnableBitmapscan, SetEnableMergejoin, SetMaintenanceWorkMem, SetEffectiveCacheSize}`, `Model` fields, and `Connection details` rows across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs`
- [x] T004 Add discovery, layout, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
