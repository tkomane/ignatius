# Implementation Plan: M104 Query Plan Sample Scan, Table Function Scan & Group Jumps + XML Copy (`150`)

1. Extend `DISPLAY_FACTS`, `PlanNode`, `PlanDocument`, and `node_flags` in `src/query/plan.rs` with `Sample Scan`, `Table Function Scan`, and `Group` detectors, summary/JSON counts, and bounded entity-escaped `PlanDocument::render_xml()`; add `PlanView` jump methods in `src/app/plan.rs` (+ tests in `src/query/plan/tests.rs` and `src/app/plan/tests.rs`).
2. Wire `Action::{PlanJumpSampleScan, PlanJumpTableFunction, PlanJumpGroup, CopyPlanXml}` and `CopyKind::PlanXml` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs` with discovery, keymap, review, and reducer tests.
3. Add `plan_sample_scan_table_function_group_jumps_and_xml_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`.
4. Sync docs (`README.md`, `CHANGELOG.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes, verify all local and security gates, and open/merge the PR.
