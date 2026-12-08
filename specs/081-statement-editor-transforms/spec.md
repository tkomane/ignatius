# Feature Specification: Statement-Level Editor Transforms (`081`)

**Feature Branch**: `feat/m35-statement-editor-transforms`
**Created**: 2026-12-08
**Status**: In Progress

## Overview

In multi-statement SQL scripts, formatting the whole buffer rewrites neighboring statements and psql directives, toggling comments one line at a time is tedious for long queries, wrapping an ad-hoc `SELECT` into a `WITH` CTE takes manual indentation, and copying the active statement still goes through ad-hoc line selection. This feature adds four strictly offline, bounded, single-undo statement-level editor transforms: `format-statement`, `toggle-statement-comment`, `wrap-statement-in-cte`, and `copy-statement-sql`.

## User Scenarios and Testing

### User Story 1 - Format, Comment/Uncomment, and Wrap One Statement Without Touching Neighbors (Priority: P1)

An operator editing a multi-statement SQL script invokes `format-statement`, `toggle-statement-comment`, or `wrap-statement-in-cte`. Only the active statement under the cursor (or contiguous `--` comment block under the cursor when uncommenting) is transformed as one atomic undo step, leaving surrounding statements untouched and preserving LF/CRLF endings.

**Acceptance Scenarios**:

1. **Given** multiple statements in the editor, **When** `format-statement` runs, **Then** only the statement under the cursor is formatted (`query::format_sql`), `Undo` reverts it in one step, and neighboring statements remain byte-identical.
2. **Given** a multi-line SQL statement under the cursor, **When** `toggle-statement-comment` runs twice, **Then** the first pass comments every non-empty line (`-- `) as one undo step and the second pass uncomments the contiguous `--` block cleanly back to valid SQL.
3. **Given** a `SELECT` or `VALUES` statement (optionally preceded by `-- @name:` comment lines), **When** `wrap-statement-in-cte` runs, **Then** it wraps the SQL body into `WITH base AS (...) SELECT * FROM base` while keeping leading comments above the CTE, refusing non-query statements cleanly.

### User Story 2 - Copy Active Statement via Opt-In Value-Free OSC 52 Review (Priority: P1)

An operator invokes `copy-statement-sql` while focused on Editor or any pane. With `[clipboard] osc52 = true` and size <= 1 MiB, Ignatius opens a value-free confirmation review showing only line span and byte/character counts; confirming emits `Effect::CopyValue`, while editing the buffer before confirming rejects the candidate cleanly as stale.

## Requirements

- **FR-001**: `src/query/statement_ops.rs` MUST export `MAX_STATEMENT_OP_BYTES` (`1 MiB`), `StatementEdit`, `StatementCopy`, `StatementOpError`, `format_statement_at`, `toggle_statement_comment_at`, `wrap_statement_in_cte_at`, and `extract_statement_for_copy`.
- **FR-002**: `Action::{FormatStatement, ToggleStatementComment, WrapStatementInCte, CopyStatementSql}` MUST register in `CONFIGURABLE` (`format-statement`, `toggle-statement-comment`, `wrap-statement-in-cte`, `copy-statement-sql`), Command Palette, and `discovery` (`"Editor"` group, offline available).
- **FR-003**: `CopyKind::StatementSql` MUST render a value-free `Kind::Copy` confirmation prompt in `src/ui/review.rs` without leaking SQL text and verify editor revision in `copy_payload_for_candidate`.
- **FR-004**: Docs (`keymap.md`, `compatibility.md`, `roadmap.md`, `agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
