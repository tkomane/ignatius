# Tasks: Results Column = ANY, NOT IN, VALUES CTE & Row YAML Copy (`117`)

**Input**: `specs/117-results-column-any-not-in-values-cte-and-row-yaml-copy/{spec.md,plan.md}`

## Phase 1: Pure Copy/SQL Builders & Live PG Verification

- [x] T001 Implement `build_column_any_clause`, `build_column_not_in_list`, and `build_row_yaml` in `src/query/copy_sql.rs` (+ `src/query/copy_sql/tests.rs`)
- [x] T002 Add `results_column_any_not_in_values_cte_and_row_yaml_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, OSC 52 Review & Reducer

- [x] T003 Wire `Action::{InsertColumnAnyClause, InsertColumnNotInList, CopyTableValuesCte, CopyRowAsYaml}`, `CopyKind::{TableValuesCte, RowYaml}`, and `insert_column_collection_sql` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T004 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
