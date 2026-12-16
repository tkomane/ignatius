# Tasks: Results Cell Prefix & Suffix LIKE and psql Expanded Export (`162`)

## Phase 1: Predicate & psql Expanded Export Builders

- [x] T001 Generalize `build_cell_pattern_predicate` and implement `build_cell_prefix_clause`, `build_cell_suffix_clause`, `build_row_psql_expanded`, and `build_table_psql_expanded` in `src/query/copy_sql.rs` (+ unit tests in `src/query/copy_sql/tests.rs`)

## Phase 2: TEA Actions, Model, Keymap, Discovery, Review & Reducer

- [x] T002 Wire `Action::{InsertCellPrefixClause, InsertCellSuffixClause, CopyRowPsqlExpanded, CopyTablePsqlExpanded}`, `CopyKind::{RowPsqlExpanded, TablePsqlExpanded}`, and `CellWherePredicate::{Prefix, Suffix}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T003 Add discovery (`src/app/discovery/tests.rs`), review (`src/ui/review/tests.rs`), and reducer (`src/app/update/tests.rs`) tests

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `results_cell_prefix_suffix_and_psql_expanded_work_against_live_postgresql` in `tests/postgres_integration.rs` and verify against live PostgreSQL 18.7
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`
