# Implementation Plan: Object Tree Quick UPDATE, DELETE, and Qualified Name Copy (`083`)

**Branch**: `feat/m37-object-quick-sql-update-delete-copy`
**Spec**: `specs/083-object-quick-sql-update-delete-and-copy/spec.md`

## Summary

Extend `src/query/object_sql.rs` (+ sidecar tests) with `NoUpdatableColumns`, `build_qualified_name_sql`, `build_update_template_sql`, and `build_delete_template_sql`; wire `Action::{ObjectUpdateTemplate, ObjectDeleteTemplate, ObjectInsertQualifiedName, ObjectCopyQualifiedName}` and `CopyKind::ObjectQualifiedName` through `model.rs`, `ui/review.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`; verify via unit, discovery, review, reducer, `documentation_matches_the_build`, `xtask verify`, and `xtask security`.
