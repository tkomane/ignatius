# Implementation Plan: Results Grid Row DELETE/UPSERT, Distinct Column & Row TSV Copy (`112`)

1. Pure Copy/SQL Builders (`src/query/copy_sql.rs`, `src/query/copy_sql/tests.rs`):
   - Implement `build_row_delete_sql`, `build_row_upsert_sql`, `build_column_distinct_values`, and `build_row_tsv` with sidecar unit tests.
2. TEA, Keymap, Discovery, OSC 52 Review & Reducer:
   - Wire `Action::{InsertRowDeleteSql, InsertRowUpsertSql, CopyColumnDistinctValues, CopyRowAsTsv}` and `CopyKind::{RowTsv, ColumnDistinctValues}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `results_row_delete_upsert_tsv_and_distinct_column_copy_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
