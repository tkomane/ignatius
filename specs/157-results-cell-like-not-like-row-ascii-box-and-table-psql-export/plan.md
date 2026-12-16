# Implementation Plan: M111 Results Grid `LIKE` / `NOT LIKE` Predicates, Row ASCII Box & Table `psql` Export (`157`)

1. Generalize `build_cell_ilike_predicate` to `build_cell_pattern_predicate` (preserving exact existing `ILIKE` / `NOT ILIKE` errors), add `build_cell_like_clause`, `build_cell_not_like_clause`, `build_row_ascii`, and `build_table_psql` in `src/query/copy_sql.rs`, and add sidecar unit tests in `src/query/copy_sql/tests.rs`.
2. Wire `Action::{InsertCellLikeClause, InsertCellNotLikeClause, CopyRowAscii, CopyTablePsql}` and `CopyKind::{RowAscii, TablePsql}` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs` with discovery, keymap, review, and reducer tests.
3. Add `results_cell_like_not_like_row_ascii_and_table_psql_work_against_live_postgresql` (`JobId(10131)..=JobId(10134)`) in `tests/postgres_integration.rs`.
4. Sync docs (`README.md`, `CHANGELOG.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes, run full verification + security gates, and open/merge the PR.
