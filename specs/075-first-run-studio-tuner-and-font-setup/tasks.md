# Tasks: First-Run Studio Preference Tuner & Offline Font Setup

- [x] T001 Bundle `SymbolsNerdFontMono-Regular.ttf`, MIT license, and README under `assets/fonts/`
- [x] T002 Implement `src/platform/font.rs` and sidecar `src/platform/font/tests.rs`
- [x] T003 Add `ValidatedThemes::theme_for_selection` and `TerminalGuard::set_mouse`
- [x] T004 Implement pure `SetupState` in `src/app/setup.rs` and `src/app/setup/tests.rs`
- [x] T005 Wire `Action::OpenSetup`, `Message`, `Effect`, `Model`, `discovery.rs`, `keymap.rs`, `update.rs`
- [x] T006 Implement `src/ui/widgets/setup.rs` and `src/ui/widgets/setup/tests.rs` and integrate in `layout.rs`
- [x] T007 Integrate `ignatius setup`, `--no-setup`, and runtime effects in `src/cli/mod.rs` and `src/cli/interactive.rs`
- [x] T008 Update PTY/ConPTY harnesses, add contract/PTY/unit tests, sync docs, and run `xtask verify` + `xtask security`
- [x] T009 Prove separate pending, success, and failure states, block hidden controls, and preserve explicit glyph choices
- [x] T010 Run the isolated editor and first-run PTY journeys and record local and hosted gate results separately

[PR #213 evidence](https://github.com/tkomane/ignatius/pull/213)
