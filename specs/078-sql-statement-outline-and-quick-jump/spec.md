# Feature Specification: SQL Statement Outline and Quick Jump (`078`)

**Feature Branch**: `feat/m32-sql-statement-outline`
**Created**: 2026-12-08
**Status**: In Progress

## Overview

Multi-statement SQL scripts and scratchpads grow hard to navigate using line scrolling or blind search alone. Ignatius already splits SQL accurately with comment and dollar-quote awareness (`query::statements`) and classifies statement impact (`query::classify`). This feature exposes a strictly offline, bounded, keyboard-first **Statement Outline** palette (`statement-outline`) that lists every non-empty statement in the active editor draft, shows `-- @name:` labels when present, attaches advisory impact badges, pre-selects the statement containing the current caret, lets the user inspect a syntax-highlighted preview in the Spotlight preview pane, and jumps the editor caret directly to the chosen statement without modifying the draft, touching the database, or persisting anything to disk.

## User Scenarios and Testing

### User Story 1 - Open Statement Outline Offline and Jump to a Statement (Priority: P1)

An operator editing a multi-statement SQL file invokes **Statement Outline** (`statement-outline`) from the Command Palette or a configured keybinding while disconnected from PostgreSQL. The palette displays an ordered, numbered list of non-empty statements, highlights the statement at or nearest to the caret, and jumps the caret to the chosen statement's start offset when confirmed.

**Why this priority**: Fast, zero-latency script navigation is the core value of the outline and must work completely offline without executing SQL or mutating the draft.

**Independent Test**: Open a multi-statement editor buffer in offline state, trigger `Action::StatementOutline`, confirm caret-based initial selection, filter by SQL text or `-- @name:`, confirm selection, and assert the cursor moves to the statement start while buffer text, `modified`, `revision`, and undo state remain unchanged.

**Acceptance Scenarios**:

1. **Given** an editor containing multiple statements (including comments, dollar-quoted PL/pgSQL blocks, and trailing empty semicolons), **When** `Action::StatementOutline` is triggered, **Then** only non-empty statements appear in the palette in buffer order, numbered `1..N`, with `-- @name: <label>` labels preferred when immediately preceding the statement.
2. **Given** the editor caret sits inside or immediately after statement `k`, **When** the Statement Outline opens, **Then** entry `k` is pre-selected automatically.
3. **Given** an open Statement Outline, **When** the operator presses Enter on an entry, **Then** the palette closes, focus moves to the Editor, and the caret moves to the statement's clamped UTF-8 start offset with zero changes to `editor.text()`, `editor.modified`, `editor.revision()`, or undo history.

### User Story 2 - Advisory Impact Preview and Safety Awareness (Priority: P1)

An operator reviewing a migration or maintenance script opens the Statement Outline to spot write, structural, or destructive statements before running anything.

**Why this priority**: Seeing read/write/structural/destructive classification in the outline helps operators avoid mistakes without adding any execution side effects.

**Independent Test**: Populate an outline with `SELECT`, `INSERT`, `ALTER TABLE`, and `DROP TABLE` statements and verify impact tags (`READ`, `WRITE`, `DDL`, `DESTRUCTIVE` or equivalent advisory labels) and full Spotlight preview lines are derived solely from `query::classify` with a clear advisory notice.

**Acceptance Scenarios**:

1. **Given** statements spanning Read, Write, Structural, and Destructive categories, **When** `extract_outline` runs, **Then** each item records its `Impact` from `query::classify`, statement start/end byte offsets, 1-based start/end line numbers, and bounded sanitized SQL preview lines.
2. **Given** the Spotlight palette renders at `120x32`, **When** a statement entry is selected, **Then** `Palette::selected_preview()` surfaces line span, advisory impact tag, byte range, and syntax-highlighted SQL lines (`SQL:` + indented lines).

### User Story 3 - Bounded Memory, Empty/Oversized Buffers, and Compact Terminal Degradation (Priority: P2)

An operator invokes Statement Outline on an empty scratchpad, a massive >1 MiB SQL dump, a script with >500 statements, or inside a constrained `40x8` / ASCII / `NO_COLOR` terminal.

**Why this priority**: Large pasted dumps and narrow terminals must never hang, panic, OOM, or clip essential interaction cues.

**Independent Test**: Unit-test `extract_outline` at 0 statements, 501 statements, and >1 MiB input; test `Action::StatementOutline` on empty and >1 MiB buffers for clean status notices; render the outline palette in `40x8` ASCII `NO_COLOR` mode without panic or broken layout.

**Acceptance Scenarios**:

1. **Given** an empty or whitespace/comment-only editor buffer, **When** `Action::StatementOutline` is triggered, **Then** no palette opens and a status notice explains that there are no statements to outline.
2. **Given** an editor buffer exceeding `1 MiB` (`1_048_576` bytes), **When** `Action::StatementOutline` is triggered, **Then** the outline refuses to parse unbounded text and reports a clear status notice instead of blocking the UI loop.
3. **Given** a buffer within `1 MiB` containing more than `500` non-empty statements, **When** `extract_outline` runs, **Then** parsing stops cleanly at `500` items, marks `truncated = true`, and records `total_statements`, while the palette context note discloses the truncation.
4. **Given** a `40x8` viewport with ASCII borders and `NO_COLOR`, **When** the Statement Outline palette renders, **Then** it hides the Spotlight preview pane gracefully and keeps a legible filtered list without panicking.

## Requirements

### Functional Requirements

- **FR-001**: `src/query/outline.rs` MUST provide pure, side-effect-free functions `extract_outline(sql: &str) -> StatementOutline` and `active_item_index(outline: &StatementOutline, cursor: usize) -> Option<usize>`.
- **FR-002**: `extract_outline` MUST reuse `crate::query::statements::split` and `crate::query::classify::classify` rather than duplicating lexer or impact logic.
- **FR-003**: Named statements annotated with an immediately preceding `-- @name: <label>` comment (trimmed, control-sanitized) MUST surface that name in both the palette label and preview header while still matching raw SQL text in search.
- **FR-004**: Bounds MUST be enforced explicitly: `MAX_OUTLINE_BYTES = 1_048_576`, `MAX_OUTLINE_STATEMENTS = 500`, `MAX_OUTLINE_PREVIEW_LINES = 24`, `MAX_OUTLINE_PREVIEW_BYTES = 2048`. All byte truncation MUST land on valid UTF-8 boundaries.
- **FR-005**: `Action::StatementOutline` MUST appear in `Action`, `keymap::CONFIGURABLE` (`"statement-outline"`), Command Palette entries (`Purpose::Commands`), and `discovery` under group `"Editor"` with availability gated solely on `!model.editor.text().trim().is_empty()` (available offline).
- **FR-006**: `Purpose::StatementOutline` and `PaletteCommand::JumpToOffset(usize)` MUST integrate into `Palette` (`src/app/palette.rs`) and `ui::widgets::palette` (`purpose_icon`, `supports_preview`, `selected_preview`), reusing Spotlight's `SQL:` syntax-highlighted stripe renderer.
- **FR-007**: Confirming a `JumpToOffset(offset)` command MUST clamp `offset` to a valid UTF-8 char boundary in `model.editor.text()`, move the cursor without mutating editor contents/modified/revision/undo, close the palette, focus `FocusTarget::Editor`, and trigger focus pulse if focus changed.
- **FR-008**: No database queries, background tasks, or file writes may occur during outline extraction or jump execution.

## Constitution Alignment

- **Principle I (Safety & Honesty)**: Impact labels in the outline are explicitly presented as advisory syntax classifications and execute zero SQL.
- **Principle II (Deterministic Core & Pure Helpers)**: `src/query/outline.rs` is pure Rust with sidecar unit tests in `src/query/outline/tests.rs`.
- **Principle III (Terminal Aesthetics & Compatibility)**: Degrades cleanly to list-only mode at `40x8`, ASCII borders, and `NO_COLOR`; preserves Spotlight palette theme tokens without raw colors in `src/ui/widgets/`.
- **Principle VIII (Documentation Sync)**: Updates `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, and `docs/status.md` with zero em/en dashes.
