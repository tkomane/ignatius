# Tasks: Live Session JIT and Planner Controls (`093`)

**Input**: `specs/093-live-session-jit-and-planner-controls/{spec.md,plan.md}`

## Phase 1: Pure Validators & Session API

- [x] T001 Add `MAX_PARALLEL_WORKERS_PER_GATHER`, `SessionPlannerGuc`, `parse_pg_bool_guc_input`, and `parse_parallel_workers_input` in `src/connection/target.rs` (+ `mod.rs` + sidecar `src/connection/target/tests.rs`)
- [x] T002 Add `Session::set_planner_guc` in `src/postgres/session.rs` and live PostgreSQL integration test in `tests/postgres_integration.rs`

## Phase 2: TEA Model, Actions, Keymap, Discovery, UI, Reducer & Runtime

- [x] T003 Wire `Action::{SetSessionJit, SetEnableSeqscan, SetParallelWorkers}`, `NamePurpose::SetPlannerGuc`, `Effect::SetPlannerGuc`, `Message::PlannerGucUpdated`, overlays/details rendering, `update.rs`, and `cli/interactive.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T004 Add discovery, layout, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, live PostgreSQL test, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
