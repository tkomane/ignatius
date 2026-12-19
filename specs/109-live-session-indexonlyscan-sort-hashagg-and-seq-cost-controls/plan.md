# Implementation Plan: Live Session Index-Only Scan, Sort, Hash Agg, and Sequential Cost Controls (`109`)

1. Pure validators & `SessionPlannerGuc` extension (`src/connection/target.rs`, `src/connection/mod.rs`, `src/connection/target/tests.rs`, `src/postgres/session.rs`):
   - Add `MIN_SEQ_PAGE_COST` / `MAX_SEQ_PAGE_COST`, extract shared `parse_pg_cost_guc_input`, implement `parse_seq_page_cost_input`, and add `SessionPlannerGuc::{EnableIndexonlyscan, EnableSort, EnableHashagg, SeqPageCost}`.
   - Update `set_planner_guc` doc comment in `src/postgres/session.rs`.
2. TEA, Keymap, Discovery, UI & Reducer:
   - Wire `Action::{SetEnableIndexonlyscan, SetEnableSort, SetEnableHashagg, SetSeqPageCost}` and `Model` state/rows across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs` (`overlay_box` height 48), `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `session_indexonlyscan_sort_hashagg_and_seq_cost_controls_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
