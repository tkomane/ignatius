# Implementation Plan: Results Filter SQL, ORDER BY, Cell Literal, and Column Stats Copy (`096`)

1. Pure builders & unit tests:
   - `src/app/result_filter.rs` + sidecar `src/app/result_filter/tests.rs`: add `MAX_SQL_FILTER_ANY_COLUMNS = 64` and `build_filter_where_clause`.
   - `src/query/copy_sql.rs` + sidecar `src/query/copy_sql/tests.rs`: add `build_cell_sql_literal` and `build_order_by_clause`.
   - `src/app/grid.rs` + sidecar `src/app/grid/tests.rs` + `src/ui/widgets/results.rs`: promote `format_quick_stat_number` and add `ColumnQuickStats::render_summary`.
2. Live PostgreSQL integration test:
   - `tests/postgres_integration.rs`: add `results_filter_order_by_and_cell_literal_sql_execute_cleanly_against_live_postgresql`.
3. TEA, Keymap, Discovery & Review wiring:
   - `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs` (+ `tests.rs`), `src/ui/review.rs` (+ `tests.rs`), `src/app/update.rs` (+ `tests.rs`).
4. Verification & docs sync:
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused unit/discovery/review/reducer tests, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
