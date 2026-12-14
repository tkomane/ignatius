# Implementation Plan: Object Tree Foreign Keys, Table Options, TOAST & Column Min/Max SQL (`111`)

1. Pure SQL Builders (`src/query/object_sql.rs`, `src/query/object_sql/tests.rs`):
   - Implement `build_table_foreign_keys_sql`, `build_table_options_sql`, `build_table_toast_sql`, and `build_column_minmax_sql` using `validate_table`, `validate_identifier`, `qualified_table`, `quote_identifier`, `regclass_literal(schema, name, true)`, and `check_byte_cap`.
2. TEA, Keymap, Discovery & Reducer:
   - Wire `Action::{ObjectTableForeignKeys, ObjectTableOptions, ObjectTableToast, ObjectColumnMinMax}` and `ObjectQuickSqlKind::{TableForeignKeys, TableOptions, TableToast, ColumnMinMax}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`, plus sidecar tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `object_foreign_keys_table_options_toast_and_column_minmax_sql_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
