# Tasks: Object Tree Inheritance, Comments, Referencing Views & Column Case Conflicts SQL (`131`)

**Input**: `specs/131-object-inheritance-comments-referencing-views-and-column-case-conflicts-sql/{spec.md,plan.md}`

## Phase 1: Pure Object SQL Builders & Live PG Verification

- [x] T001 Implement `build_table_inheritance_sql`, `build_table_comments_sql`, `build_table_referencing_views_sql`, and `build_column_case_conflicts_sql` in `src/query/object_sql.rs` (+ `src/query/object_sql/tests.rs`)
- [x] T002 Add `object_inheritance_comments_referencing_views_and_column_case_conflicts_sql_work_against_live_postgresql` in `tests/postgres_integration.rs`

## Phase 2: TEA Actions, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{ObjectTableInheritance, ObjectTableComments, ObjectTableReferencingViews, ObjectColumnCaseConflicts}` and `ObjectQuickSqlKind` variants across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`
- [x] T004 Add discovery and reducer tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`

## Phase 3: Docs Sync & Release Gates

- [x] T005 Sync `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused tests, `documentation_matches_the_build`, `workflow_contract`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
