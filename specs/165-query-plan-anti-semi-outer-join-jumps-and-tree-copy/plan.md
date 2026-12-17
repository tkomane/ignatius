# Implementation Plan: Query Plan Anti Join, Semi Join & Outer Join Jumps + Tree Copy (`165`)

1. Retain `Join Type` in `DISPLAY_FACTS`; implement `is_anti_join`, `is_semi_join`, `is_outer_join`, path finders, `count_metrics` (`43`), `node_flags`, and `render_tree` in `src/query/plan.rs` plus `PlanView::jump_to_next_{anti_join, semi_join, outer_join}` in `src/app/plan.rs`.
2. Wire `Action::{PlanJumpAntiJoin, PlanJumpSemiJoin, PlanJumpOuterJoin, CopyPlanTree}` and `CopyKind::PlanTree` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with sidecar unit tests.
3. Add live PostgreSQL 18.7 integration test (`JobId(10156)..=JobId(10158)`) in `tests/postgres_integration.rs`.
4. Sync governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes and verify via `cargo --locked xtask verify`, `cargo --locked xtask security`, and hosted CI/CodeQL.
