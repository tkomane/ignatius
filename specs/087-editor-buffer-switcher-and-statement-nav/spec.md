# Feature Specification: Editor Buffer Switcher, Statement Navigation, and Delete Line (`087`)

**Feature Branch**: `feat/m41-buffer-switcher-and-statement-nav`
**Created**: 2026-12-13
**Status**: Complete

## Overview

When working across multiple SQL tabs and multi-statement scripts, cycling one tab at a time or scrolling line-by-line across blocks of SQL slows down navigation, and deleting a single line or duplicating/cleaning up scratch tabs takes extra manual steps. This feature adds six offline, zero-SQL editor workflow actions: searchable `switch-buffer` (`Action::SwitchEditorBuffer`), `duplicate-buffer` (`Action::DuplicateEditorBuffer`), `close-other-buffers` (`Action::CloseOtherEditorBuffers`), statement-boundary jumps `next-statement` / `prev-statement` (`Action::NextStatement`, `Action::PrevStatement`), and single-undo `delete-line` (`Action::DeleteLine`).

## User Scenarios and Testing

### User Story 1 - Searchable Buffer Switcher, Duplication, and Safe Tab Cleanup (Priority: P1)

An operator opens `switch-buffer` to jump directly between up to 16 open tabs using `Purpose::EditorBuffers`, pre-selected on the active tab and showing `[active]`, `[split]`, `[pinned]`, and `[unsaved]` status badges plus line counts and sanitized 1-line SQL previews. Operators can also duplicate the active draft into a fresh unpinned scratch tab (`duplicate-buffer`, clearing saved-file associations and enforcing `MAX_EDITOR_BUFFERS = 16`) or close all non-active unpinned tabs (`close-other-buffers`, preserving pinned tabs and split invariants).

### User Story 2 - Lexer-Aware Statement Navigation and Single-Undo Line Deletion (Priority: P1)

In the focused SQL editor, `next-statement` and `prev-statement` jump across statement boundaries using the PostgreSQL-aware `query::statements` lexer (ignoring semicolons inside single-quoted or dollar-quoted strings and comments) without mutating text, revision, or undo history, while `delete-line` deletes the current line (preserving LF/CRLF separators and UTF-8 column clamping) as one atomic undo step.

## Requirements

- **FR-001**: `src/buffer/mod.rs` MUST implement `BufferManager::{switch_to_id, duplicate_active, close_others}` preserving split-mode invariants and `MAX_EDITOR_BUFFERS`, with sidecar tests in `src/buffer/tests.rs`.
- **FR-002**: `src/query/statements.rs` MUST implement `next_statement_start` and `prev_statement_start` (+ sidecar `src/query/statements/tests.rs`), and `src/app/editor.rs` MUST implement `Editor::delete_line` (+ sidecar `src/app/editor/tests.rs`).
- **FR-003**: `Action::{SwitchEditorBuffer, DuplicateEditorBuffer, CloseOtherEditorBuffers, NextStatement, PrevStatement, DeleteLine}`, `Purpose::EditorBuffers`, and `PaletteCommand::SwitchEditorBuffer(u64)` MUST wire across `message.rs`, `palette.rs`, `ui/widgets/palette.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` without database I/O.
- **FR-004**: Docs (`keymap.md`, `compatibility.md`, `roadmap.md`, `agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`) MUST stay synced with zero em/en dashes.
