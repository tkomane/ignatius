# Implementation Plan: Query Plan Memoize, Incremental Sort & SubPlan Jumps + HTML Copy (`155`)

1. Extend `src/query/plan.rs` and `src/app/plan.rs` with `Memoize`, `Incremental Sort`, and `SubPlan`/`InitPlan` predicates, summary counts, flags, `PlanView` jump helpers, and bounded `render_html` (+ unit tests in `src/query/plan/tests.rs` and `src/app/plan/tests.rs`).
2. Wire `Action::{PlanJumpMemoize, PlanJumpIncrementalSort, PlanJumpSubplan, CopyPlanHtml}` and `CopyKind::PlanHtml` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/discovery/tests.rs`, `src/ui/review.rs`, `src/ui/review/tests.rs`, `src/app/update.rs`, and `src/app/update/tests.rs`.
3. Add live PostgreSQL 18.7 integration test in `tests/postgres_integration.rs`, update governed docs with zero em/en dashes, run `xtask verify` and `xtask security`, push branch, open PR, wait for green CI/CodeQL, and squash-merge into `main`.
