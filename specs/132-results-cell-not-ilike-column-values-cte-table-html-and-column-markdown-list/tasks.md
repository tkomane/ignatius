# Tasks: Results Cell NOT ILIKE, Column VALUES CTE, Table HTML & Column Markdown List (`132`)

**Input**: `specs/132-results-cell-not-ilike-column-values-cte-table-html-and-column-markdown-list/{spec.md,plan.md}`

## Phase 1: Pure Results SQL & Copy Builders + Live PG Verification

- [x] T001 Implement `build_cell_not_ilike_clause`, `build_column_values_cte`, `build_table_html`, and `build_column_markdown_list` in `src/query/copy_sql.rs` (+ `src/query/copy_sql/tests.rs`)
- [x] T002 Add `results_cell_not_ilike_column_values_cte_table_html_and_column_markdown_list_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, CopyKind, Keymap, Discovery, Review & Reducer

- [x] T003 Wire `Action::{InsertCellNotIlikeClause, InsertColumnValuesCte, CopyTableHtml, CopyColumnMarkdownList}` and `CopyKind::{TableHtml, ColumnMarkdownList}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T004 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
