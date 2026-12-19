# Feature Specification: Offline Statement Count Wrap, Keyword Casing, and Duplicate (`091`)

**Feature Branch**: `feat/m45-statement-count-wrap-case-and-duplicate`
**Created**: 2026-12-13
**Status**: Complete

## Overview

When iterating on multi-statement SQL scripts in the editor, engineers frequently need to count the rows returned by the active `SELECT`/`VALUES`/`WITH` query without disturbing neighbor statements, normalize SQL keyword casing without corrupting quoted identifiers, string literals, comments, or dot-qualified members, or duplicate an isolated statement cleanly before editing a variant. This feature adds four bounded (`MAX_STATEMENT_OP_BYTES = 1 MiB`), strictly offline, single-undo statement transforms in `src/query/statement_ops.rs`: `wrap-statement-in-count`, `uppercase-statement-keywords`, `lowercase-statement-keywords`, and `duplicate-statement`.

## User Scenarios and Testing

### User Story 1 - Wrap Active Query in `SELECT count(*)` (Priority: P1)

With the caret inside a `SELECT`, `VALUES`, or `WITH` statement, `wrap-statement-in-count` replaces only the active statement span (preserving leading line comments, line endings, and any trailing semicolon) with `SELECT count(*) AS row_count\nFROM (\n  <body>\n) AS sub` as a single undoable edit without executing SQL, refusing non-query DML/DDL cleanly.

### User Story 2 - Lexer-Aware Keyword Casing & Safe Statement Duplication (Priority: P1)

With the caret inside any SQL statement, `uppercase-statement-keywords` and `lowercase-statement-keywords` re-case only lexer-recognized `TokenKind::Keyword` tokens (`crate::query::highlight::tokens`) while skipping dot-qualified members (`t.from`), type casts (`::...`), strings, dollar-quoted blocks, quoted identifiers, and comments. `duplicate-statement` duplicates only the active statement below a blank line (inserting a semicolon between copies when the source lacked one and placing the caret at the start of the copy) without mutating neighbor statements or touching PostgreSQL.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST implement `wrap_statement_in_count_at`, `uppercase_statement_keywords_at`, `lowercase_statement_keywords_at`, and `duplicate_statement_at` within `MAX_STATEMENT_OP_BYTES = 1 MiB` (+ sidecar `src/query/statement_ops/tests.rs`).
- **FR-002**: `Action::{WrapStatementInCount, UppercaseStatementKeywords, LowercaseStatementKeywords, DuplicateStatement}` MUST wire across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs` with zero side-effect execution and single-step `Undo`.
- **FR-003**: Documentation (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
