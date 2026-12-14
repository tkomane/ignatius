# Feature Specification: Statement LIMIT Toggle, Transaction Wrap, Comment Strip, and Minify (`097`)

**Feature Branch**: `feat/m51-statement-limit-tx-wrap-strip-comments-and-minify`
**Created**: 2026-12-14
**Status**: Complete

## Overview

When prototyping or testing SQL statements inside the multi-statement editor, operators frequently need to:
1. Bound or unbind an unbounded `SELECT` / `VALUES` / `WITH` query with `LIMIT 100` (`toggle-statement-limit`).
2. Sandbox an `INSERT` / `UPDATE` / `DELETE` / DDL statement inside an explicit rollback envelope (`BEGIN; ... ROLLBACK;`) before running (`wrap-statement-in-transaction`).
3. Strip PostgreSQL `--` line comments and nested `/* ... */` block comments from a query cleanly without touching string literals, quoted identifiers, or `$tag$...$tag$` bodies (`strip-statement-comments`).
4. Collapse a formatted query onto a single clean line for logs/CLI snippets (`minify-statement`) when no line comments or multi-line tokens would be corrupted.

Feature `097` delivers these four offline, lexer-aware, single-undo statement transforms without executing SQL or altering neighbor statements.

## User Scenarios and Testing

### User Story 1 - Toggle Safe `LIMIT 100` & Rollback Envelope (`P1`)

- When the caret sits inside a `SELECT`, `VALUES`, or `WITH` statement without top-level `OFFSET`, `FETCH`, `FOR UPDATE`/`SHARE`, or multiple/non-simple `LIMIT` clauses, `toggle-statement-limit` appends `LIMIT 100` (or removes a trailing `LIMIT <digits|ALL>`). Complex or non-query statements refuse cleanly without modifying the editor.
- When the caret sits inside a transactional statement, `wrap-statement-in-transaction` wraps only the active statement in `BEGIN;\n<body>;\nROLLBACK;` while preserving leading `--` comments and buffer EOL (`\n` / `\r\n`) and refusing `BEGIN`/`COMMIT`/`ROLLBACK`/`VACUUM`/`CLUSTER`/`REINDEX`/`CREATE DATABASE`/`ALTER SYSTEM`/`CONCURRENTLY`.

### User Story 2 - Strip Comments & Safe One-Line Minify (`P1`)

- `strip-statement-comments` removes `-- ...` line comments and nested `/* ... */` block comments outside `'...'`, `E'...'`, `"..."`, and `$tag$...$tag$` literals, preserving token separation (e.g. `SELECT/*c*/1` -> `SELECT 1`) and dropping comment-only lines cleanly.
- `minify-statement` refuses `--` line comments and multi-line strings/comments/identifiers cleanly (`CannotMinifyWithLineComment` / `CannotMinifyMultilineToken`) and collapses whitespace outside quoted/dollar tokens onto one line.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` (+ sidecar `src/query/statement_ops/tests.rs`) MUST export `DEFAULT_STATEMENT_LIMIT = 100`, `toggle_statement_limit_at`, `wrap_statement_in_transaction_at`, `strip_statement_comments_at`, `minify_statement_at`, and corresponding value-free `StatementOpError` variants enforcing `MAX_STATEMENT_OP_BYTES` (`1 MiB`).
- **FR-002**: `Action::{ToggleStatementLimit, WrapStatementInTransaction, StripStatementComments, MinifyStatement}` MUST wire across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with single-undo edits, neighbor statement isolation, zero SQL execution, and no fuzzy collisions.
- **FR-003**: `tests/postgres_integration.rs` MUST verify `LIMIT 100` toggle, `BEGIN; INSERT ...; ROLLBACK;` zero-row rollback, comment stripping, and one-line minification against live PostgreSQL.
- **FR-004**: Governed docs (`CHANGELOG.md`, `README.md`, `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
