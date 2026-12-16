# Tasks: Live Session Min Parallel Scan Sizes, Cursor Tuple Fraction & GEQO Effort Controls (`149`)

## Phase 1: GUC Definitions, Bounds Parsers & Unit Tests

- [x] T001 Add `SessionPlannerGuc::{MinParallelTableScanSize, MinParallelIndexScanSize, CursorTupleFraction, GeqoEffort}`, bounds constants, shared `parse_pg_zero_or_memory_guc_input`, and parsers in `src/connection/target.rs` and `src/connection/mod.rs` (+ unit tests in `src/connection/target/tests.rs`: `47 passed`)

## Phase 2: TEA Actions, Keymap, Discovery, UI & Reducer

- [x] T002 Wire `Action::{SetMinParallelTableScanSize, SetMinParallelIndexScanSize, SetCursorTupleFraction, SetGeqoEffort}` and `Model` state/hints across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/update.rs`, and `src/ui/widgets/palette.rs`
- [x] T003 Add discovery, layout (`150 passed`), keymap, and reducer (`session_min_parallel_scan_sizes_cursor_fraction_and_geqo_effort_controls_round_trip_and_clear_on_disconnect`: `1 passed`) tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `session_min_parallel_scan_sizes_cursor_fraction_and_geqo_effort_controls_work_against_live_postgresql` in `tests/postgres_integration.rs` (live PostgreSQL 18.7: `1 passed; 0 failed`)
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build` (`26 passed`), `workflow_contract` (`24 passed`), `cargo --locked xtask verify` (`3,255` tests across `55` executed non-doc suites plus `0` doc-tests in `1` doc-test suite; Unix socket skipped), and `cargo --locked xtask security` (`7/8` passed; `cargo-deny` skipped)
