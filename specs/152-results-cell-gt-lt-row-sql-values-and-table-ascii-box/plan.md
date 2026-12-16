# Implementation Plan: M106 Results Grid `>` / `<` Predicates, Row SQL VALUES & Table ASCII Box (`152`)

1. Extend `CellComparisonOp` (`GreaterThan`, `LessThan`), extract shared `append_sql_values_tuple` for `build_row_sql_values` / `build_table_sql_values`, and add `build_table_ascii` in `src/query/copy_sql.rs` (+ tests in `src/query/copy_sql/tests.rs`).
2. Wire `Action::{InsertCellGtClause, InsertCellLtClause, CopyRowSqlValues, CopyTableAscii}` and `CopyKind::{RowSqlValues, TableAscii}` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs` with discovery, keymap, review, and reducer tests.
3. Add `results_cell_gt_lt_row_sql_values_and_table_ascii_work_against_live_postgresql` in `tests/postgres_integration.rs`.
4. Sync docs (`README.md`, `CHANGELOG.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes, run full verification + security gates, and open/merge the PR.
