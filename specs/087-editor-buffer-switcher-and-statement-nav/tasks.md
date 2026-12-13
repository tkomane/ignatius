# Tasks: Editor Buffer Switcher, Statement Navigation, and Delete Line (`087`)

**Input**: `specs/087-editor-buffer-switcher-and-statement-nav/{spec.md,plan.md}`

## Phase 1: Pure Buffer, Statement, and Editor Primitives

- [x] T001 Add `BufferManager::{switch_to_id, duplicate_active, close_others}` in `src/buffer/mod.rs` (+ sidecar `src/buffer/tests.rs`)
- [x] T002 Add `next_statement_start` and `prev_statement_start` in `src/query/statements.rs` (+ sidecar `src/query/statements/tests.rs`) and `Editor::delete_line` in `src/app/editor.rs` (+ sidecar `src/app/editor/tests.rs`)

## Phase 2: TEA Actions, Palette, Keymap, Discovery & Reducer

- [x] T003 Wire `Action::{SwitchEditorBuffer, DuplicateEditorBuffer, CloseOtherEditorBuffers, NextStatement, PrevStatement, DeleteLine}`, `Purpose::EditorBuffers`, and `PaletteCommand::SwitchEditorBuffer(u64)` across `message.rs`, `palette.rs`, and `ui/widgets/palette.rs`
- [x] T004 Register bindable names (`switch-buffer`, `duplicate-buffer`, `close-other-buffers`, `next-statement`, `prev-statement`, `delete-line`), `"Editor"` discovery entries, and offline reducer transitions in `ui/keymap.rs`, `discovery.rs`, and `update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T005 Add unit, discovery, and reducer tests across `src/buffer/tests.rs`, `src/query/statements/tests.rs`, `src/app/editor/tests.rs`, `src/app/discovery/tests.rs`, and `src/app/update/tests.rs`
- [x] T006 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `CHANGELOG.md`, `README.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T007 Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
