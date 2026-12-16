# Tasks: Query Plan Sample Scan, Table Function Scan & Group Jumps + XML Copy (`150`)

## Phase 1: Plan Parser, Node Jumps, XML Renderer & Sidecar Tests

- [x] T001 Extend `DISPLAY_FACTS`, `PlanNode`, `PlanDocument`, `node_flags`, and `PlanDocument::render_xml` in `src/query/plan.rs` and `PlanView::jump_to_next_*` in `src/app/plan.rs` (+ tests in `src/query/plan/tests.rs` `20 passed` and `src/app/plan/tests.rs` `16 passed`)

## Phase 2: TEA Actions, Keymap, Discovery, Review & Reducer

- [x] T002 Wire `Action::{PlanJumpSampleScan, PlanJumpTableFunction, PlanJumpGroup, CopyPlanXml}` and `CopyKind::PlanXml` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T003 Add discovery (`36 passed`), keymap (`38 passed`), review (`12 passed`), and reducer (`plan_sample_scan_table_function_group_jumps_and_xml_copy_work_end_to_end`: `1 passed`) tests in `src/app/discovery/tests.rs`, `src/ui/keymap/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `plan_sample_scan_table_function_group_jumps_and_xml_copy_work_against_live_postgresql` in `tests/postgres_integration.rs` (live PostgreSQL 18.7: `1 passed; 0 failed`)
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build` (`26 passed`), `workflow_contract` (`24 passed`), `cargo --locked xtask verify` (`3,259` tests across `55` executed non-doc suites plus `0` doc-tests in `1` doc-test suite; Unix socket skipped), and `cargo --locked xtask security` (`7/8` passed; `cargo-deny` skipped)
