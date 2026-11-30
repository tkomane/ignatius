# Feature Specification: First-Run Studio Preference Tuner & Offline Font Setup

**Feature Directory**: `specs/075-first-run-studio-tuner-and-font-setup`
**Created**: 2026-11-30
**Status**: Merged in `fe8f8b7` on 30 November 2026.

## Problem Statement

1. **First-Run Preferences Discovery.** New users launching Ignatius without a `config.toml` silently start with built-in defaults (`atelier` theme, `auto` Unicode/ASCII glyphs, `comfortable` density, mouse reporting on, motion enabled) and have no guided way inside the app to visually verify whether their terminal font renders Nerd Font icons, preview themes side-by-side with live workbench feedback, or save tuned `[ui]` preferences atomically.
2. **Offline Cross-Platform Font Dependency.** Nerd Font icons (`Brand`, `Database`, `Schema`, `Table`, `Editor`) are opt-in and previously required manual external font downloads before enabling `glyphs = "nerd-font"`.

## Principles This Feature Must Keep

- **Principle III (Local-first and zero network calls).** `SymbolsNerdFontMono-Regular.ttf` (MIT License) is bundled offline in `assets/fonts/` and installed strictly into the user's local font directory with symlink refusal and atomic writes.
- **Principle VI / XI (Truthful degradation & editorial craft).** All UI uses `Theme` and `Token` exclusively (zero raw RGB/Indexed colors in `src/ui/widgets/`), honors `Basic16`, `NO_COLOR`, `ASCII`, compact viewports, and never guesses Nerd Font availability without user confirmation.
- **Skip Transparency.** Skipping on first run (`Esc` or `Skip & write defaults`) persists valid defaults to `config.toml`, explicitly informs the user what was written and where, and tells them how to re-open preferences later (`Ctrl+P -> Tune preferences`, `ignatius setup`, or editing `config.toml`).

## Scope & Acceptance Criteria

- **Interactive 4-Step Studio Tuner ("Tune Ignatius")**:
  - Automatically opens on interactive startup when `ConfigSource::Defaults`, `!no_setup`, `!plain`, and no recovery banner blocks startup.
  - Re-openable anytime via Command Palette (`Ctrl+P -> Tune preferences`), `tune-preferences` keybinding action, or `ignatius setup`.
  - Steps:
    1. `Icons & Symbols`: Live previews and an offline `Install Nerd Font Symbols` action. Installation preserves the selected glyph mode. A command-line glyph override governs the active terminal for the session.
    2. `Theme Gallery`: Live morphing theme selector (`atelier`, `paper`, `material`, `field-industrial`, `dark`, `light`, `high-contrast`, `auto`, plus `custom` if defined) + SQL/capsule swatch.
    3. `Ergonomics`: Live toggles for `density`, `mouse`, and `reduced-motion`.
    4. `Review & Save`: Target `config.toml` path, exact `[ui]` preview, `Save & launch` (`Enter`), and `Skip & write defaults` (`Esc` on first run). Save is available when the preview fits. While writing, the tuner reports progress and accepts Quit. The first-run Skip card reports the actual save result.
- **Offline Cross-Platform Font Installer (`src/platform/font.rs`)**:
  - `ignatius setup --install-font` installs bundled `SymbolsNerdFontMono-Regular.ttf` idempotently and exits cleanly.
- **Suppression Flag & Env Var**:
  - `--no-setup` / `IGNATIUS_NO_SETUP=1` suppresses the first-run tuner without writing a configuration file. `ignatius setup` can still open the tuner explicitly.
- **Ctrl+Q Quit**:
  - `Ctrl+Q` quits cleanly and immediately from any step of the Studio Tuner.
