# The format key that works, and the whole password promise - 28 December 2026

- **What was wrong**: the first key hint of the workbench was `Ctrl+Shift+F Format`. GNOME Terminal, Xfce Terminal and Konsole open their own search on it, and xterm sends it as `Ctrl+F`, which opens Find. The password dialog cut its last sentence at "kept nowhere: not in the" when the server's reason took two rows. Both found on a Linux desktop with `0.1.0-rc.2`.
- **Format key**: `after_chord` in `src/ui/keymap.rs`, made for `Ctrl+Space`, now also marks `Ctrl+Shift+F`. The status bar and the command palette show `Ctrl+K q` first, and help lists it above the direct key. A key set under `[keys]` is shown as set, and without a chord prefix the direct key is shown.
- **The other Ctrl+Shift keys**: `Ctrl+Shift+R` already stood behind `F6`. `Ctrl+Shift+D`, duplicate line, has no second key. Help now says that it needs enhanced terminal modifiers, and the pages name the command palette and `duplicate-line`. No new key was added.
- **`Ctrl+/`**: a terminal without the Kitty keyboard protocol sends it as the byte `0x1F`, which was read as `Ctrl+7` and did nothing. It now toggles the comment there too, unless `Ctrl+7` has a use under `[keys]`.
- **Password dialog**: the box grows by the rows that its words need, so the promise stays whole at 80x24. A reason longer than the terminal is shortened in the dialog; the error behind it keeps all of it.
- **Still open**: the recordings and screenshots under `docs/assets/` show the old hint in their status bar. They need `scripts/render-showcase.py` on a machine with the project's fonts.
- **Checked**: tests of the keymap, help and rendered frames, and screens from a pseudo-terminal.
