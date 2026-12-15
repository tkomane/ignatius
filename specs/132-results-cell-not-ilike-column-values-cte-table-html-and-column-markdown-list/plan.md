# Implementation Plan: Results Cell NOT ILIKE, Column VALUES CTE, Table HTML & Column Markdown List (`132`)

1. Pure Copy & SQL Builders (`src/query/copy_sql.rs`, `src/query/copy_sql/tests.rs`):
   - Share `build_cell_ilike_predicate` across `build_cell_ilike_clause` and `build_cell_not_ilike_clause`.
   - Implement `build_column_values_cte` reusing `collect_distinct_sql_literals`, `build_table_html` with HTML entity escaping (`&`, `<`, `>`, `"`, `'`) and `<em>NULL</em>`, and `build_column_markdown_list` with deduplicated `- ...` formatting and 1 MiB bounds.
2. TEA, Keymap, Discovery, OSC 52 Review & Reducer (`src/app/{message,model,discovery,update}.rs`, `src/ui/{keymap,review}.rs`):
   - Wire `Action::{InsertCellNotIlikeClause, InsertColumnValuesCte, CopyTableHtml, CopyColumnMarkdownList}` and `CopyKind::{TableHtml, ColumnMarkdownList}`, `CellWherePredicate::NotIlike`, and `ColumnCollectionSqlKind::ValuesCte` with opt-in OSC 52 review and stale selection guards.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `results_cell_not_ilike_column_values_cte_table_html_and_column_markdown_list_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
