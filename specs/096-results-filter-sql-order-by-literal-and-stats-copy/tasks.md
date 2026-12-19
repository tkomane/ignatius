# Tasks: Results Filter SQL, ORDER BY, Cell Literal, and Column Stats Copy (`096`)

**Input**: `specs/096-results-filter-sql-order-by-literal-and-stats-copy/{spec.md,plan.md}`

## Phase 1: Pure Builders & Live PG Verification

- [x] T001 Add `MAX_SQL_FILTER_ANY_COLUMNS` and `build_filter_where_clause` in `src/app/result_filter.rs` (+ sidecar `src/app/result_filter/tests.rs`)
- [x] T002 Add `build_cell_sql_literal` and `build_order_by_clause` in `src/query/copy_sql.rs` (+ sidecar `src/query/copy_sql/tests.rs`)
- [x] T003 Promote `format_quick_stat_number` and add `ColumnQuickStats::render_summary` in `src/app/grid.rs` (+ sidecar `src/app/grid/tests.rs`) and reuse in `src/ui/widgets/results.rs`
- [x] T004 Add `results_filter_order_by_and_cell_literal_sql_execute_cleanly_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, Review & Reducer

- [x] T005 Wire `Action::{InsertFilterWhereClause, InsertResultOrderBy, InsertCellSqlLiteral, CopyColumnStats}` and `CopyKind::ColumnStats` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T006 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`
- [x] T007 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T008 Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
