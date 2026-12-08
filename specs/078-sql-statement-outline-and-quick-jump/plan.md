# Implementation Plan: SQL Statement Outline and Quick Jump (`078`)

**Branch**: `feat/m32-sql-statement-outline`
**Spec**: `specs/078-sql-statement-outline-and-quick-jump/spec.md`

## Summary

Add a pure statement-outline extractor in `src/query/outline.rs` backed by `statements::split` and `classify::classify`, expose `Action::StatementOutline` (`statement-outline` in keymap and discovery `"Editor"` group), and display a Spotlight-compatible `Purpose::StatementOutline` palette with `PaletteCommand::JumpToOffset(usize)` that pre-selects the active caret statement and jumps cleanly with zero editor mutation or DB calls.

## Technical Context

- **Language / MSRV**: Rust 2024, MSRV 1.90 (`Cargo.toml`), `#![deny(unsafe_code)]`, `missing_debug_implementations = "warn"`.
- **Existing Dependencies to Reuse**:
  - `crate::query::statements::{split, Statement}`
  - `crate::query::classify::{classify, Impact}`
  - `crate::query::value::{sanitize_for_display, truncate_to_width}`
  - `crate::app::palette::{Palette, PaletteCommand, PaletteEntry, Purpose}`
  - `crate::ui::widgets::palette` Spotlight preview pipeline (`SQL:` + `  ...` lines)
- **Constraints**:
  - Sidecar test files only (`tests.rs`), never inline `#[cfg(test)] mod tests`.
  - No new crates or network/disk side effects.
  - Zero em/en dashes in UI strings and governed docs.

## Architecture & Module Changes

1. **`src/query/outline.rs` & `src/query/outline/tests.rs` & `src/query/mod.rs`**:
   - Constants: `MAX_OUTLINE_BYTES = 1_048_576`, `MAX_OUTLINE_STATEMENTS = 500`, `MAX_OUTLINE_PREVIEW_LINES = 24`, `MAX_OUTLINE_PREVIEW_BYTES = 2048`.
   - Types (`#[derive(Debug, Clone, PartialEq, Eq)]`):
     - `OutlineItem`: `index` (1-based), `name: Option<String>`, `summary: String`, `impact: Impact`, `start_offset: usize`, `end_offset: usize`, `start_line: usize`, `end_line: usize`, `preview_lines: Vec<String>`.
     - `StatementOutline`: `items: Vec<OutlineItem>`, `truncated: bool`, `total_statements: usize`, `exceeded_max_bytes: bool`.
   - Functions:
     - `extract_outline(sql: &str) -> StatementOutline`
     - `active_item_index(outline: &StatementOutline, cursor: usize) -> Option<usize>`
   - Helper logic:
     - Byte-size gate up front (`sql.len() > MAX_OUTLINE_BYTES` returns `exceeded_max_bytes = true` with empty items without allocating full statement vectors).
     - Line-start offset table (`Vec<usize>`) built in O(n) for O(log n) line number lookup (`1`-based).
     - `-- @name: <label>` detection by inspecting leading comment lines inside `stmt.text` or immediately preceding gap between statements (`-- @name:` case-insensitive prefix).
     - Sanitized single-line summary (`truncate_to_width` ~ 64 chars) plus bounded UTF-8 safe preview lines (`MAX_OUTLINE_PREVIEW_LINES`, `MAX_OUTLINE_PREVIEW_BYTES`).
     - `active_item_index`: prefers item where `start_offset <= cursor && cursor <= end_offset`, otherwise selects the nearest preceding item, else `Some(0)` if non-empty.

2. **`src/app/message.rs`**:
   - Add `Action::StatementOutline`.

3. **`src/app/palette.rs`**:
   - Add `Purpose::StatementOutline` and `PaletteCommand::JumpToOffset(usize)`.
   - Store `outline_previews: Vec<Vec<String>>` parallel to `entries`, matching `history_entries` pattern so original index maps cleanly across fuzzy filtering.
   - Add `Palette::from_statement_outline(outline: &StatementOutline, selected: Option<usize>) -> Self`.
   - Wire `Purpose::StatementOutline` into `supports_preview()`, `selected_preview()`, and all exhaustive matches in `src/app/palette.rs`.

4. **`src/ui/widgets/palette.rs`**:
   - Wire `Purpose::StatementOutline` in `purpose_icon` and any other `Purpose` match arms. Spotlight preview automatically renders `"SQL:"` + `"  ..."` lines via existing `highlighted_sql_spans` and hides the preview pane cleanly at `40x8`.

5. **`src/ui/keymap.rs`, `src/app/discovery.rs`, `src/app/update.rs`**:
   - `keymap.rs`: add `("statement-outline", Action::StatementOutline)` to `CONFIGURABLE`, plus `action_description` and `action_short_label`.
   - `discovery.rs`: include `Action::StatementOutline` in `palette_actions()`, `"Editor"` group in `palette_group()`, availability `!model.editor.text().trim().is_empty()`, and prerequisite string `"Type SQL in the editor first."`.
   - `update.rs`: handle `Action::StatementOutline` (check size limit, empty/whitespace outline, compute `active_item_index`, open `Palette::from_statement_outline`), handle `PaletteCommand::JumpToOffset(offset)` (clamp to valid UTF-8 char boundary within `model.editor.text()`, `model.editor.set_cursor`, `model.sync_active_buffer_from_editor()`, close palette, focus `FocusTarget::Editor`), and include `Action::StatementOutline` in the Command Palette entry builder.

6. **Tests & Docs**:
   - Unit tests in `src/query/outline/tests.rs`, `src/app/update/tests.rs`, `src/app/discovery/tests.rs`, `src/app/palette/tests.rs`, `src/ui/widgets/palette/tests.rs`.
   - Update `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, `docs/status.md`.
