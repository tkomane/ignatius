# Tasks: Result Grid Navigation and Quick Controls (`086`)

**Input**: `specs/086-result-grid-navigation-and-quick-controls/{spec.md,plan.md}`

## Phase 1: Pure Grid Navigation Helpers

- [x] T001 Add `MAX_COLUMN_JUMP_ENTRIES = 512`, `MAX_COLUMN_JUMP_PREVIEW_WIDTH = 40`, `GridCommand::{JumpToColumn, JumpToRow}`, `parse_row_jump`, and `column_jump_preview` in `src/app/grid.rs` (+ sidecar `src/app/grid/tests.rs`)

## Phase 2: TEA Actions, Palette, Keymap, Discovery, Overlays & Reducer

- [x] T002 Wire `Action::{JumpToResultColumn, JumpToResultRow, SortResultColumn, ToggleFreezeFirstColumn, ResetResultView}`, `NamePurpose::JumpToResultRow`, `Purpose::ResultColumnJump`, and `PaletteCommand::JumpToResultColumn` across `message.rs`, `model.rs`, `palette.rs`, `ui/widgets/overlays.rs`, and `ui/widgets/palette.rs`
- [x] T003 Register bindable names (`jump-to-column`, `jump-to-row`, `sort-result-column`, `toggle-freeze-column`, `reset-result-view`), `"Results"` discovery entries, and zero-effect reducer transitions in `ui/keymap.rs`, `discovery.rs`, and `update.rs`

## Phase 3: Tests, Docs Sync & Verification

- [x] T004 Add unit, discovery, and reducer tests in `src/app/grid/tests.rs`, `src/app/discovery/tests.rs`, and `src/app/update/tests.rs`
- [x] T005 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `CHANGELOG.md`, `README.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, and `docs/status.md` (zero em/en dashes)
- [x] T006 Run `cargo fmt --all`, focused suites, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green CI/CodeQL, and squash-merge into `main`
