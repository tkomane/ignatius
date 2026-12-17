# Implementation Plan: Query Plan Diagnostic Jumps (`170`)

1. Add the predicates, path lists, metrics and flags in `src/query/plan.rs` and `PlanView::jump_to_next_*` in `src/app/plan.rs`, tested with PostgreSQL 18.7 plans in `src/query/plan/testdata/`.
2. Wire the four actions across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs` and `src/app/update.rs` with their sidecar tests.
3. Add the live PostgreSQL test (`JobId(10260)..=JobId(10279)`) and sync governed docs.
