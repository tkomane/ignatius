# Implementation Plan: Live Session CPU Index Tuple Cost, CPU Operator Cost, JIT Inline & JIT Optimize Cost Controls (`144`)

1. Planner GUC Enum & Validators (`src/connection/target.rs`, `src/connection/mod.rs`, `src/connection/target/tests.rs`):
   - Add `MIN_*/MAX_*` constants, `SessionPlannerGuc::{CpuIndexTupleCost, CpuOperatorCost, JitInlineAboveCost, JitOptimizeAboveCost}`, and `parse_*_input` validators with unit tests.
2. TEA Actions, Model, Keymap, Discovery, Connection Details UI & Reducer:
   - Wire `Action::{SetCpuIndexTupleCost, SetCpuOperatorCost, SetJitInlineAboveCost, SetJitOptimizeAboveCost}`, `Model` state fields (cleared on disconnect), conditional `Connection details` rows in `src/ui/widgets/palette.rs` (`overlay_box` height bump `72 -> 76`), plus tests in `src/ui/layout/tests.rs`, `src/app/discovery/tests.rs`, and `src/app/update/tests.rs`.
3. Live PG integration, docs sync & gates:
   - Add `live_session_cpu_index_operator_and_jit_inline_optimize_cost_controls_round_trip_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, contract tests, live PG integration test, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
