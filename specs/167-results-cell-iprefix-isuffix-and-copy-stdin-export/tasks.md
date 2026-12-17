# Tasks: Results Cell Case-Insensitive Prefix & Suffix ILIKE and COPY FROM STDIN Export (`167`)

## Phase 1: Predicate & COPY FROM STDIN Export Builders

- [x] T001 Implement `build_cell_iprefix_clause`, `build_cell_isuffix_clause`, `escape_copy_text_field`, `render_copy_stdin_rows`, `build_row_copy_stdin`, and `build_table_copy_stdin` in `src/query/copy_sql.rs` (+ unit tests in `src/query/copy_sql/tests.rs`)

## Phase 2: TEA Actions, Model, Keymap, Discovery, Review & Reducer

- [x] T002 Wire `Action::{InsertCellIprefixClause, InsertCellIsuffixClause, CopyRowCopyStdin, CopyTableCopyStdin}`, `CopyKind::{RowCopyStdin, TableCopyStdin}`, and `CellWherePredicate::{Iprefix, Isuffix}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`
- [x] T003 Add discovery (`src/app/discovery/tests.rs`), review (`src/ui/review/tests.rs`), and reducer (`src/app/update/tests.rs`) tests

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `results_cell_iprefix_isuffix_and_copy_stdin_work_against_live_postgresql` in `tests/postgres_integration.rs` and verify against live PostgreSQL 18.7
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security` (`3,313` passed across `55` non-doc suites + `0` doc-tests in `1` suite; `7/8` security gates passed, `cargo-deny` skipped)
