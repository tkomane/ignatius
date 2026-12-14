# Tasks: Results TSV Copy, Row WHERE, JSONB Literal, and IN-List Copy (`102`)

**Input**: `specs/102-results-tsv-row-where-jsonb-literal-and-in-list-copy/{spec.md,plan.md}`

## Phase 1: Pure Core & Live PG Verification

- [x] T001 Add `format_tsv_field`, `build_table_tsv`, `build_row_where_clause`, and `build_row_jsonb_literal` in `src/query/copy_sql.rs` and `src/query/copy_sql/tests.rs`
- [x] T002 Add `results_tsv_row_where_jsonb_literal_and_in_list_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery, Review & Reducer

- [x] T003 Wire `Action::{CopyTableAsTsv, InsertRowWhereClause, InsertRowJsonbLiteral, CopyColumnInList}` and `CopyKind::{TableTsv, ColumnInList}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T004 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
