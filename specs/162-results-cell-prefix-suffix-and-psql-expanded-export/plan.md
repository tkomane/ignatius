# Implementation Plan: Results Cell Prefix & Suffix LIKE and psql Expanded Export (`162`)

1. Generalize `build_cell_pattern_predicate` in `src/query/copy_sql.rs` and implement `build_cell_prefix_clause`, `build_cell_suffix_clause`, `build_row_psql_expanded`, and `build_table_psql_expanded` with sidecar unit tests in `src/query/copy_sql/tests.rs`.
2. Wire `Action::{InsertCellPrefixClause, InsertCellSuffixClause, CopyRowPsqlExpanded, CopyTablePsqlExpanded}`, `CopyKind::{RowPsqlExpanded, TablePsqlExpanded}`, and `CellWherePredicate::{Prefix, Suffix}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`.
3. Add live PostgreSQL 18.7 integration test (`JobId(10147)`..=`JobId(10149)`) in `tests/postgres_integration.rs`.
4. Sync governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes and verify via `cargo --locked xtask verify`, `cargo --locked xtask security`, and hosted CI/CodeQL.
