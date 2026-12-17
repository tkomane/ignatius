# Feature Specification: Result Copy Markdown/CSV and Row Insert SQL (`079`)

**Feature Branch**: `feat/m33-result-copy-markdown-csv-insert`
**Created**: 2026-12-08
**Status**: In Progress

## Overview

Operators analyzing retained PostgreSQL query results frequently need to paste a single row or visible table slice into tickets, documentation, spreadsheets, or a follow-up `INSERT` script without re-running SQL against the server. Ignatius already offers `insert-where-clause`, `insert-in-list`, and opt-in OSC 52 `copy-row-json` (`src/query/copy_sql.rs`). This feature completes that retained-result builder suite with four strictly offline actions:

- `insert-row-sql`: inserts an escaped, single-undo `INSERT INTO <target> (...) VALUES (...);` statement for the selected retained row into the active SQL editor without executing it.
- `copy-row-csv`: copies the selected retained row (with header row) as RFC 4180 CSV through the existing opt-in, value-free OSC 52 confirmation review.
- `copy-row-markdown`: copies the selected retained row (with header row) as a GFM Markdown table through the opt-in OSC 52 confirmation review.
- `copy-table-markdown`: copies visible retained rows (capped at `MAX_MARKDOWN_COPY_ROWS = 200`, respecting active filters, sorting, and visible columns) as a GFM Markdown table through the opt-in OSC 52 confirmation review.

## User Scenarios and Testing

### User Story 1 - Generate Single-Row INSERT SQL in the Editor (Priority: P1)

An operator focused on a retained result row triggers **Insert row SQL** (`insert-row-sql`). Ignatius infers the target relation safely when the source SQL is a simple single-table query (`parse_update_source`), or falls back to `"table_name"` for joins/CTEs and other statements without one source relation (with one, it names that relation's columns rather than result aliases and refuses expressions or constants), escapes identifiers and literals, distinguishes SQL `NULL` (`NULL`) from empty strings (`''`), and inserts the `INSERT` statement into the active SQL editor as one undo step without executing SQL.

**Why this priority**: Turning an inspected row into a reproducible seed or replay script is high-value while preserving 100% offline, human-in-the-loop safety.

**Independent Test**: Run offline reducer tests with both a single-table source (`SELECT id, name FROM public.users`) and a join source, trigger `Action::InsertRowSql`, assert editor receives quoted `INSERT INTO ...`, undo reverts in one step, and zero DB effects emit.

**Acceptance Scenarios**:

1. **Given** a focused retained row from `SELECT id, name FROM public.users`, **When** `Action::InsertRowSql` runs, **Then** `"public"."users"` is targeted with all columns and values quoted, `Cell::Null` becomes `NULL`, `Cell::Text("")` becomes `''`, and no database effect is emitted.
2. **Given** a retained row from a join or missing source SQL, **When** `Action::InsertRowSql` runs, **Then** `"table_name"` is used and the status notice informs the operator that `"table_name"` is a placeholder.

### User Story 2 - Copy Row CSV, Row Markdown, and Table Markdown via Opt-In OSC 52 Review (Priority: P1)

An operator with `[clipboard] osc52 = true` focused on Results triggers `copy-row-csv`, `copy-row-markdown`, or `copy-table-markdown`. Just like `copy-value` and `copy-row-json`, Ignatius validates bounds (`MAX_COPY_SQL_BYTES = 1 MiB`, `MAX_MARKDOWN_COPY_ROWS = 200`), opens a value-free OSC 52 confirmation modal displaying only row/column counts and byte/character sizes, and emits `Effect::CopyToClipboard` only upon explicit confirmation.

**Why this priority**: All clipboard exports must obey the same opt-in OSC 52 gate, value-free prompt contract, and payload bounds so terminal secrets never leak into logs or unconfirmed escapes.

**Independent Test**: Test both `clipboard_osc52 = false` (refusal with `ClipboardNotice::Disabled`, zero effects) and `clipboard_osc52 = true` (value-free review renders without cell contents; confirming emits `Effect::CopyToClipboard`; changing selection before confirm rejects as stale).

**Acceptance Scenarios**:

1. **Given** `[clipboard] osc52 = false`, **When** `copy-row-csv`, `copy-row-markdown`, or `copy-table-markdown` runs, **Then** `ClipboardNotice::Disabled` is recorded and no confirmation modal opens or clipboard effect emits.
2. **Given** `[clipboard] osc52 = true` and a retained result with `|` and newlines in Markdown mode or commas/quotes/CR/LF in CSV mode, **When** confirmed, **Then** RFC 4180 CSV and GFM Markdown escape special sequences accurately (`[null]` for SQL `NULL` in Markdown, empty unquoted field for SQL `NULL` vs `""` for empty string in CSV).
3. **Given** more than `200` visible retained rows, **When** `copy-table-markdown` runs, **Then** output stops cleanly at `200` data rows and the confirmation modal discloses row truncation without exposing raw values.

## Requirements

### Functional Requirements

- **FR-001**: `src/query/copy_sql.rs` MUST export `MAX_MARKDOWN_COPY_ROWS = 200`, `build_row_insert`, `build_row_csv`, and `build_markdown_table`, all enforcing NUL-byte refusal and `MAX_COPY_SQL_BYTES` (`1 MiB`).
- **FR-002**: `Action::InsertRowSql`, `Action::CopyRowAsCsv`, `Action::CopyRowAsMarkdown`, and `Action::CopyTableAsMarkdown` MUST be registered in `Action`, `Action::all()`, `ui::keymap::CONFIGURABLE` (`"insert-row-sql"`, `"copy-row-csv"`, `"copy-row-markdown"`, `"copy-table-markdown"`), Command Palette entries, and `discovery` (`"Results"` group).
- **FR-003**: `CopyKind` MUST include `RowCsv`, `RowMarkdown`, and `TableMarkdown`, and `src/ui/review.rs` MUST render value-free confirmation prompts showing only row/column counts and byte/character counts.
- **FR-004**: All documentation (`docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`) MUST reflect the new actions and opt-in OSC 52 boundaries with zero em/en dashes.
