# Tasks: SQL Statement Outline and Quick Jump (`078`)

**Input**: `specs/078-sql-statement-outline-and-quick-jump/{spec.md,plan.md}`

## Phase 1: Pure Core Outline Extractor

- [x] T001 Create `src/query/outline.rs` with bounded `extract_outline` and `active_item_index`, reusing `statements::split`, `classify::classify`, and `value` sanitization helpers
- [x] T002 Export `pub mod outline;` in `src/query/mod.rs`
- [x] T003 Create sidecar unit test file `src/query/outline/tests.rs` covering multi-statement parsing, `-- @name:` labels, dollar-quoted PL/pgSQL blocks, impact classification, `active_item_index`, `500`-statement cap, `1 MiB` byte limit, and UTF-8 safe preview clipping

## Phase 2: App Model, Palette, Keymap & Discovery

- [x] T004 Add `Action::StatementOutline` in `src/app/message.rs`
- [x] T005 Add `Purpose::StatementOutline`, `PaletteCommand::JumpToOffset(usize)`, `Palette::from_statement_outline`, and Spotlight preview integration in `src/app/palette.rs`
- [x] T006 Wire `Purpose::StatementOutline` in `src/ui/widgets/palette.rs` (`purpose_icon` and exhaustive match arms)
- [x] T007 Register `("statement-outline", Action::StatementOutline)`, description, and short label in `src/ui/keymap.rs`
- [x] T008 Wire `Action::StatementOutline` into `src/app/discovery.rs` (`palette_actions`, `"Editor"` group, offline availability, prerequisite)
- [x] T009 Handle `Action::StatementOutline`, `PaletteCommand::JumpToOffset(offset)`, and Command Palette entry in `src/app/update.rs`

## Phase 3: Focused & UI Verification Tests

- [x] T010 Add tests in `src/app/update/tests.rs` verifying offline outline opening, caret pre-selection, jump-to-offset without mutating `text`/`modified`/`revision`/undo, and empty/oversized (>1 MiB) status notices
- [x] T011 Add discovery tests in `src/app/discovery/tests.rs` verifying offline availability when non-empty and unavailability when empty
- [x] T012 Add palette & widget render tests in `src/app/palette/tests.rs` and `src/ui/widgets/palette/tests.rs` for `120x32` Spotlight preview and `40x8` ASCII / `NO_COLOR` rendering

## Phase 4: Documentation Sync & Full Verification

- [x] T013 Sync `docs/design/keymap.md`, `docs/support/compatibility.md`, `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`, `CHANGELOG.md`, `README.md`, and `docs/status.md` (zero em/en dashes)
- [x] T014 Run `cargo fmt --all`, `cargo --locked xtask verify`, and `cargo --locked xtask security`, then push, open PR, wait for green checks, and squash-merge into `main`
