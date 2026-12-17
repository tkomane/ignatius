# Tasks: Query Plan Diagnostic Jumps (`170`)

- [x] T001 Predicates, path lists, metrics, flags and view jumps with unit tests
- [x] T002 Actions, keymap, discovery and reducer with sidecar tests
- [x] T003 Live test `plan_heap_fetches_lossy_bitmap_worker_shortfall_and_never_executed_jumps_work_against_live_postgresql` on PostgreSQL 18.7
- [x] T004 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md` and `docs/product/agent-delivery-plan.md`
- [x] T005 Record `docs/status.md` and run full `xtask verify` (`3,375` passed) and `xtask security` (`7/8`, `cargo-deny` skipped); hosted CI on PostgreSQL 14-18 gates the merge
