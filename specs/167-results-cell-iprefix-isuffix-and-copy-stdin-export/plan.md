# Implementation Plan: Results Cell Case-Insensitive Prefix & Suffix ILIKE and COPY FROM STDIN Export (`167`)

1. Implement `build_cell_iprefix_clause`, `build_cell_isuffix_clause`, `escape_copy_text_field`, `render_copy_stdin_rows`, `build_row_copy_stdin`, and `build_table_copy_stdin` in `src/query/copy_sql.rs` with sidecar unit tests in `src/query/copy_sql/tests.rs`.
2. Wire `Action::{InsertCellIprefixClause, InsertCellIsuffixClause, CopyRowCopyStdin, CopyTableCopyStdin}`, `CopyKind::{RowCopyStdin, TableCopyStdin}`, and `CellWherePredicate::{Iprefix, Isuffix}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`.
3. Add live PostgreSQL 18.7 integration test (`JobId(10163)`..=`JobId(10165)`) in `tests/postgres_integration.rs`.
4. Sync governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) with zero em/en dashes and verify via `cargo --locked xtask verify`, `cargo --locked xtask security`, and hosted CI/CodeQL.
