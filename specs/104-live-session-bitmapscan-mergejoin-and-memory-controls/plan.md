# Implementation Plan: Live Session Bitmap Scan, Merge Join, and Memory Controls (`104`)

1. Pure validators & `SessionPlannerGuc` extension (`src/connection/target.rs`, `src/connection/mod.rs`, `src/connection/target/tests.rs`):
   - Add bounds constants, shared `parse_pg_memory_guc_input`, `parse_maintenance_work_mem_input`, `parse_effective_cache_size_input`, and `SessionPlannerGuc::{EnableBitmapscan, EnableMergejoin, MaintenanceWorkMem, EffectiveCacheSize}`.
2. TEA, Keymap, Discovery, UI & Reducer:
   - Wire `Action::{SetEnableBitmapscan, SetEnableMergejoin, SetMaintenanceWorkMem, SetEffectiveCacheSize}` and `Model` state/rows across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, `update.rs`, plus sidecar tests.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `interactive_session_bitmapscan_mergejoin_and_memory_controls_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
