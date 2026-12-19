# Implementation Plan: Live Session Index Scan, Join, and Random Page Cost Controls (`099`)

1. Pure planner validators & unit tests (`src/connection/target.rs`, `src/connection/mod.rs`, `src/connection/target/tests.rs`):
   - Add `MIN_RANDOM_PAGE_COST = 0.1`, `MAX_RANDOM_PAGE_COST = 100.0`, `parse_random_page_cost_input`, and `SessionPlannerGuc::{EnableIndexscan, EnableHashjoin, EnableNestloop, RandomPageCost}`.
2. Live PostgreSQL integration (`tests/postgres_integration.rs`):
   - Add `interactive_session_indexscan_join_and_cost_controls_work_against_live_postgresql`.
3. TEA, Keymap, Discovery, UI & Reducer:
   - Wire `Action::{SetEnableIndexscan, SetEnableHashjoin, SetEnableNestloop, SetRandomPageCost}` and `Model` state across `message.rs`, `model.rs`, `keymap.rs`, `discovery.rs`, `widgets/palette.rs`, `update.rs`, plus `tests.rs`.
4. Docs sync & verification:
   - Update `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
