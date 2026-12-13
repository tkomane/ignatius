# Implementation Plan: Query Plan Hotspot/Mismatch Navigation and Summary Copy (`094`)

1. Pure plan core (`src/query/plan.rs`, `src/app/plan.rs` + sidecar `tests.rs`): add `PlanDocument::estimate_mismatch_paths`, `PlanDocument::render_summary`, and `PlanView::{jump_to_hotspot, jump_to_next_mismatch, expand_all, collapse_all}`.
2. TEA, keymap, discovery & review (`src/app/model.rs`, `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, `src/app/update.rs`): add `CopyKind::PlanSummary`, `Action::{PlanJumpHotspot, PlanJumpEstimateMismatch, PlanExpandAll, PlanCollapseAll, CopyPlanSummary}`, availability/prerequisites, value-free OSC 52 review, and zero-effect reducer dispatch.
3. Verification & docs: add unit, discovery, review, and reducer tests; sync governed docs (zero em/en dashes); run `cargo fmt --all`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
