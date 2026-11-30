# Bundled Symbols Nerd Font Mono

Ignatius bundles the **Nerd Fonts Symbols Only** font (`SymbolsNerdFontMono-Regular.ttf`, v3.5.1) directly into the binary via `include_bytes!` so first-run setup can install icon glyph support strictly offline without making any network requests.

- **Upstream archive**: [NerdFontsSymbolsOnly v3.5.1](https://github.com/ryanoasis/nerd-fonts/releases/tag/v3.5.1)
- **License**: MIT License (see `SYMBOLS_NERD_FONT_LICENSE.txt` or `ignatius setup --help`)
- **Copyright**: Copyright (c) 2014 Ryan L McIntyre
- **File**: `SymbolsNerdFontMono-Regular.ttf`
- **SHA-256**: `fe471e538392f51910faab985fa8e192a39dd3426125edd15b71b3680df0e749`

## How Ignatius uses this asset

1. Automatic glyph detection never guesses a Nerd Font (`glyphs = "auto"` stays on Unicode/ASCII unless configured).
2. During first-run setup (Step 1: Icons & Symbols) or via `ignatius setup --install-font`, Ignatius writes `SymbolsNerdFontMono-Regular.ttf` into the current user's OS font directory atomically without touching system-wide root directories or contacting the internet:
   - **macOS**: `~/Library/Fonts/SymbolsNerdFontMono-Regular.ttf`
   - **Linux**: `$XDG_DATA_HOME/fonts/SymbolsNerdFontMono-Regular.ttf` or `~/.local/share/fonts/SymbolsNerdFontMono-Regular.ttf` (plus best-effort `fc-cache -f`)
   - **Windows**: `%LOCALAPPDATA%\Microsoft\Windows\Fonts\SymbolsNerdFontMono-Regular.ttf` (plus HKCU `Fonts` registry registration)
3. A matching file can be reused. If a different file already occupies the destination, Ignatius leaves it in place.
