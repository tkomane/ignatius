# Tasks: Results Grid IS DISTINCT FROM, Column NOT BETWEEN, Row TOML & Table TOML (`142`)

**Input**: `specs/142-results-cell-is-distinct-column-not-between-row-toml-and-table-toml/{spec.md,plan.md}`

## Phase 1: Pure `copy_sql` Builders & Unit Tests

- [x] T001 Implement `build_cell_is_distinct_clause`, `build_column_not_between_clause`, `build_row_toml`, and `build_table_toml` in `src/query/copy_sql.rs` (+ sidecar tests with `toml::from_str` round-trip in `src/query/copy_sql/tests.rs`)

## Phase 2: TEA Actions, Keymap, Discovery, Review & Reducer

- [x] T002 Wire `Action::{InsertCellIsDistinctClause, InsertColumnNotBetweenClause, CopyRowToml, CopyTableToml}` and `CopyKind::{RowToml, TableToml}` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`
- [x] T003 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `results_cell_is_distinct_column_not_between_row_toml_and_table_toml_work_against_live_postgresql` in `tests/postgres_integration.rs`
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
