# Implementation Plan: Editor Buffer Switcher, Statement Navigation, and Delete Line (`087`)

**Branch**: `feat/m41-buffer-switcher-and-statement-nav`
**Spec**: `specs/087-editor-buffer-switcher-and-statement-nav/spec.md`

## Summary

Add `BufferManager::{switch_to_id, duplicate_active, close_others}` (`src/buffer/mod.rs`), `next_statement_start` / `prev_statement_start` (`src/query/statements.rs`), and `Editor::delete_line` (`src/app/editor.rs`) with sidecar unit tests, then wire `switch-buffer`, `duplicate-buffer`, `close-other-buffers`, `next-statement`, `prev-statement`, and `delete-line` across `message.rs`, `palette.rs`, `ui/widgets/palette.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`. Verify with unit, discovery, reducer, `documentation_matches_the_build`, `workflow_contract`, `xtask verify` (with live PostgreSQL), and `xtask security`.
