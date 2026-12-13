# Implementation Plan: Result Grid Navigation and Quick Controls (`086`)

**Branch**: `feat/m40-result-grid-navigation-and-quick-controls`
**Spec**: `specs/086-result-grid-navigation-and-quick-controls/spec.md`

## Summary

Add `MAX_COLUMN_JUMP_ENTRIES`, `MAX_COLUMN_JUMP_PREVIEW_WIDTH`, `GridCommand::{JumpToColumn, JumpToRow}`, `parse_row_jump`, and `column_jump_preview` in `src/app/grid.rs` (+ sidecar `src/app/grid/tests.rs`), then wire `jump-to-column`, `jump-to-row`, `sort-result-column`, `toggle-freeze-column`, and `reset-result-view` across `message.rs`, `model.rs`, `palette.rs`, `ui/widgets/overlays.rs`, `ui/widgets/palette.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs`. Verify with unit, discovery, reducer, `documentation_matches_the_build`, `workflow_contract`, `xtask verify` (with live PostgreSQL), and `xtask security`.
