# Implementation Plan: Query Plan Index-Only Scan, Gather & Merge Append Jumps + ASCII Copy (`160`)

1. Retain `Heap Fetches` and `Single Copy` in `DISPLAY_FACTS`; implement `is_index_only_scan`, `is_gather_node`, `is_merge_append_node`, path finders, `count_metrics` (`40`), `node_flags`, and `render_ascii` in `src/query/plan.rs` plus `PlanView::jump_to_next_{index_only_scan, gather, merge_append}` in `src/app/plan.rs`.
2. Wire `Action::{PlanJumpIndexOnlyScan, PlanJumpGather, PlanJumpMergeAppend, CopyPlanAscii}` and `CopyKind::PlanAscii` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with sidecar unit tests.
3. Add live PostgreSQL 18.7 integration test (`JobId(10140)`..=`JobId(10142)`) in `tests/postgres_integration.rs`.
4. Sync governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes and verify via `cargo --locked xtask verify`, `cargo --locked xtask security`, and hosted CI/CodeQL.
