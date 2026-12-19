# Implementation Plan: Object Tree Inheritance, Comments, Referencing Views & Column Case Conflicts SQL (`131`)

1. Pure Object SQL Builders (`src/query/object_sql.rs`, `src/query/object_sql/tests.rs`):
   - Implement `build_table_inheritance_sql`, `build_table_comments_sql`, `build_table_referencing_views_sql`, and `build_column_case_conflicts_sql` with strict quoting, regclass escaping, and `MAX_OBJECT_SQL_BYTES` validation.
2. TEA, Keymap, Discovery & Reducer (`src/app/{message,discovery,update}.rs`, `src/ui/keymap.rs`):
   - Wire `Action::{ObjectTableInheritance, ObjectTableComments, ObjectTableReferencingViews, ObjectColumnCaseConflicts}` and `ObjectQuickSqlKind` variants with relation-kind gating (`is_table_relation` for inheritance, `is_queryable_relation` for comments, referencing views, and column case conflicts) and single-undo editor drafting.
3. Live PostgreSQL integration, docs sync & gates:
   - Add `object_inheritance_comments_referencing_views_and_column_case_conflicts_sql_work_against_live_postgresql` in `tests/postgres_integration.rs`.
   - Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes).
   - Run `cargo fmt --all`, focused tests, live PG integration test, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.
