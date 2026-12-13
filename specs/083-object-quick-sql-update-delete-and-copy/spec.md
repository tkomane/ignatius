# Feature Specification: Object Tree Quick UPDATE, DELETE, and Qualified Name Copy (`083`)

**Feature Branch**: `feat/m37-object-quick-sql-update-delete-copy`
**Created**: 2026-12-13
**Status**: Complete

## Overview

Object Tree quick-SQL currently supports `SELECT` previews, row counts, `INSERT` templates, and column lists. Editing existing rows or copying a safely double-quoted `"schema"."relation"` name still requires manual typing. This feature adds four strictly offline, bounded Object Tree actions: `object-update-template` (parameterized `UPDATE` guarded by primary-key `WHERE` predicates or `WHERE /* add condition */ false`), `object-delete-template` (parameterized `DELETE` guarded by primary-key `WHERE` predicates or `WHERE /* add condition */ false`), `object-insert-name` (insert quoted `"schema"."object"` at the caret), and `object-copy-name` (copy quoted `"schema"."object"` via opt-in value-free OSC 52 confirmation).

## User Scenarios and Testing

### User Story 1 - Draft Safe Parameterized UPDATE and DELETE Templates From Objects (Priority: P1)

An operator with focus in Objects selects a table, partitioned table, or foreign table and invokes `object-update-template` or `object-delete-template` from the Command Palette or `[keys]`. Ignatius inserts a safely double-quoted, parameterized SQL template at the editor caret as one undoable edit without executing anything against PostgreSQL. Tables with primary keys generate `WHERE "pk" = :pk`, tables without loaded primary keys generate `WHERE /* add condition */ false;` (never an unguarded bare `UPDATE`/`DELETE`), generated/`requires_default_on_insert` columns are excluded from `SET`, and all distinct parameters across `SET` and `WHERE` share one deduplicated namespace bounded by `MAX_DISTINCT_PARAMETERS` (`64`).

### User Story 2 - Insert or Copy Quoted `"schema"."object"` Safely (Priority: P1)

An operator selects any object (or child column resolving to its parent object) in Objects and invokes `object-insert-name` to insert `"schema"."name"` at the editor caret, or `object-copy-name` to stage an opt-in value-free OSC 52 confirmation review that validates selection freshness before emitting `Effect::CopyValue`.

## Requirements

- **FR-001**: `src/query/object_sql.rs` MUST add `ObjectSqlError::NoUpdatableColumns`, `build_qualified_name_sql`, `build_update_template_sql`, and `build_delete_template_sql` with sidecar tests in `src/query/object_sql/tests.rs`.
- **FR-002**: `Action::{ObjectUpdateTemplate, ObjectDeleteTemplate, ObjectInsertQualifiedName, ObjectCopyQualifiedName}` MUST register across `message.rs`, `ui::keymap::CONFIGURABLE` (`object-update-template`, `object-delete-template`, `object-insert-name`, `object-copy-name`), `"Objects"` discovery, Command Palette (without matching `"Insert INSERT INTO"`), and `update.rs`.
- **FR-003**: `CopyKind::ObjectQualifiedName` MUST render a value-free `Kind::Copy` review in `src/ui/review.rs` (hiding schema/table identifiers) and verify `model.focus == Focus::Objects`, non-busy phase, connection generation, selected row index, and byte/character lengths in `copy_payload_for_candidate`.
- **FR-004**: Docs (`keymap.md`, `compatibility.md`, `roadmap.md`, `agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
