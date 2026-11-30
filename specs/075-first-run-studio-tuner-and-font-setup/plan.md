# Implementation Plan: First-Run Studio Preference Tuner & Offline Font Setup

1. Bundle MIT-licensed `SymbolsNerdFontMono-Regular.ttf` + `SYMBOLS_NERD_FONT_LICENSE.txt` + `README.md` under `assets/fonts/`.
2. Add `src/platform/font.rs` + sidecar `src/platform/font/tests.rs` for atomic, symlink-safe, idempotent offline font installation across macOS, Linux, and Windows.
3. Add `ValidatedThemes::theme_for_selection` in `src/ui/theme/custom.rs` and `TerminalGuard::set_mouse` in `src/ui/terminal.rs`.
4. Add pure `SetupState` reducer state & TOML preview logic in `src/app/setup.rs` + sidecar `src/app/setup/tests.rs`.
5. Wire `Action::OpenSetup` (`"tune-preferences"`), `Message::FontInstallFinished`, `Message::PreferencesSaved`, `Effect::InstallNerdFontSymbols`, `Effect::SavePreferences`, and `Effect::SetMouseCapture` through `src/app/{message.rs, model.rs, discovery.rs, update.rs}` and `src/ui/keymap.rs`.
6. Implement the editorial modal widget `src/ui/widgets/setup.rs` + sidecar `src/ui/widgets/setup/tests.rs` using `Theme`/`Token` only and shared geometry for mouse hit-testing; integrate in `src/ui/widgets/mod.rs` and `src/ui/layout.rs`.
7. Add `--no-setup` / `IGNATIUS_NO_SETUP` and `ignatius setup [--install-font]` in `src/cli/mod.rs`, and wire startup auto-open + effect execution in `src/cli/interactive.rs`.
8. Update existing non-setup PTY/ConPTY harnesses with `IGNATIUS_NO_SETUP=1`, add dedicated first-run PTY and unit/contract tests, update docs, and pass `cargo fmt`, `cargo --locked xtask verify`, and `cargo --locked xtask security`.

## Pre-merge QA decisions

- A preferences write has one pending state. While it is pending, editor and
  tuner actions cannot change or resubmit the patch. Quit remains available.
  The first-run defaults card shows pending, saved, or failed based on the
  corresponding completion. Reopening after a successful Skip uses the saved
  defaults as the cancellation baseline.
- At the too-small layout, tuner interactions wait for resize. Review exposes
  Save only when the path label and full `[ui]` patch can be shown. Resize and
  password prompts cannot activate hidden tuner controls. The wheel navigates
  only over the tuner's body.
- The tuner advertises the current keymap for activation, dismissal, step
  navigation and exit. First-run and save notices can name the palette action
  by its configured key.
- Installing symbols and selecting a glyph mode are independent. Track one
  installation across closing and reopening the tuner. Record the installer
  result without rewriting a staged glyph preference. An explicit runtime
  glyph flag governs live rendering throughout the session.
- Publish a font only to an unoccupied destination. An identical bundle is
  already installed. A different existing font or a linked/non-regular entry
  is preserved. Include the upstream notice in `ignatius setup --help` so it
  travels with the standalone client binary.
- Isolate editor PTY children from user state and use an owned, bounded
  process lifecycle. Exercise pending saves, failed default writes, hidden
  controls, ASCII/NO_COLOR rendering, and clean exit before the hosted gates.
