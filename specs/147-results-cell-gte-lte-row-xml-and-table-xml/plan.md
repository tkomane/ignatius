# Implementation Plan: Results Grid `>=` / `<=` Predicates, Row XML & Table XML (`147`)

1. Implement `build_cell_gte_clause`, `build_cell_lte_clause`, `build_row_xml`, and `build_table_xml` in `src/query/copy_sql.rs` (+ unit tests in `src/query/copy_sql/tests.rs`).
2. Wire `Action::{InsertCellGteClause, InsertCellLteClause, CopyRowXml, CopyTableXml}` and `CopyKind::{RowXml, TableXml}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`, adding discovery, review, and reducer tests.
3. Add `results_cell_gte_lte_row_xml_and_table_xml_work_against_live_postgresql` in `tests/postgres_integration.rs` (`JobId(10100)`..`JobId(10102)`) and verify against disposable PostgreSQL 18.7.
4. Sync governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes and pass all verify, security, CI, and CodeQL gates.
