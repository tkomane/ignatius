# Implementation Plan: Results TSV Copy, Row WHERE, JSONB Literal, and IN-List Copy (`102`)

1. Pure builders & unit tests (`src/query/copy_sql.rs`, `src/query/copy_sql/tests.rs`):
   - Add `format_tsv_field`, `build_table_tsv`, `build_row_where_clause`, and `build_row_jsonb_literal`.
2. TEA, Keymap, Discovery, OSC 52 Review & Reducer:
   - Wire `Action::{CopyTableAsTsv, InsertRowWhereClause, InsertRowJsonbLiteral, CopyColumnInList}` and `CopyKind::{TableTsv, ColumnInList}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, `update.rs`, plus sidecar tests.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `results_tsv_row_where_jsonb_literal_and_in_list_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
