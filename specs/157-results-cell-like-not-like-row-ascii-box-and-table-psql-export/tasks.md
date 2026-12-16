# Tasks: Results Grid `LIKE` / `NOT LIKE` Predicates, Row ASCII Box & Table `psql` Export (`157`)

## Phase 1: Copy SQL Builders & Sidecar Unit Tests

- [x] T001 Generalize `build_cell_pattern_predicate` and implement `build_cell_like_clause`, `build_cell_not_like_clause`, `build_row_ascii`, and `build_table_psql` in `src/query/copy_sql.rs` (+ unit tests in `src/query/copy_sql/tests.rs`: `25 passed`)

## Phase 2: TEA Actions, Model, Keymap, Discovery, Review & Reducer

- [x] T002 Wire `Action::{InsertCellLikeClause, InsertCellNotLikeClause, CopyRowAscii, CopyTablePsql}` and `CopyKind::{RowAscii, TablePsql}` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`
- [x] T003 Add discovery (`src/app/discovery/tests.rs`: `36 passed`), keymap (`38 passed`), review (`src/ui/review/tests.rs`: `12 passed`), and reducer (`src/app/update/tests.rs`: `1 passed`) tests

## Phase 3: Live PG Integration, Docs Sync & Release Gates

- [x] T004 Add `results_cell_like_not_like_row_ascii_and_table_psql_work_against_live_postgresql` in `tests/postgres_integration.rs` (`1 passed; 0 failed` on live PG 18.7)
- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `documentation_matches_the_build` (`26 passed`), `workflow_contract` (`24 passed`), `cargo --locked xtask verify` (`3,281` non-doc tests across `55` suites + `0` doc-tests in `1` suite; Unix socket skipped), and `cargo --locked xtask security` (`7/8` passed; `cargo-deny` skipped)
