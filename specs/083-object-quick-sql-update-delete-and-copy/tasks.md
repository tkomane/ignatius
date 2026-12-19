# Tasks: Object Tree Quick UPDATE, DELETE, and Qualified Name Copy (`083`)

**Input**: `specs/083-object-quick-sql-update-delete-and-copy/{spec.md,plan.md}`

## Phase 1: Pure Object SQL Builders

- [x] T001 Add `ObjectSqlError::NoUpdatableColumns`, `build_qualified_name_sql`, `build_update_template_sql`, and `build_delete_template_sql` in `src/query/object_sql.rs`
- [x] T002 Add comprehensive unit tests in `src/query/object_sql/tests.rs`

## Phase 2: Actions, Copy Review, Keymap, Discovery & Reducer

- [x] T003 Add `CopyKind::ObjectQualifiedName` (`src/app/model.rs`) and value-free `Kind::Copy` review (`src/ui/review.rs`)
- [x] T004 Wire `ObjectUpdateTemplate`, `ObjectDeleteTemplate`, `ObjectInsertQualifiedName`, and `ObjectCopyQualifiedName` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T005 Add discovery, review, and reducer tests in `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and `src/app/update/tests.rs`
- [x] T006 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, and `docs/status.md` (zero em/en dashes)
- [x] T007 Run `cargo fmt --all`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green checks, and squash-merge into `main`
