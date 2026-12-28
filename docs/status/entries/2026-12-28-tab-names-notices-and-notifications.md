# Tab names, maintenance notices and notifications are shown whole - 28 December 2026

- **What was wrong**, each seen on `main` at `bf3f9b8` in tmux at 80x24, against PostgreSQL 18.7:
  - The index advisor, WAL stats and connection pool cut the name of the third tab, or did not show it. The plan diff cut its mode, `[MODE: ESTIMATE]`. At 60x24 nine of the twelve screens cut a name or a badge.
  - The maintenance runner showed two of 216 notices of `ANALYZE VERBOSE`. No key showed the others.
  - Each `r` on the Pub/Sub screen added all that the session held to what was already shown. It did not say that the session keeps only the newest 500. After `c`, the next `r` brought the cleared ones back.
- **What changed**:
  - `render_overlay_tabs` draws every report screen's tabs. It takes a short name beside each whole one, and uses the longest that leave all tabs and the badge whole. Where three short names do not fit, only the open tab keeps its name.
  - The maintenance runner scrolls as the `Ctrl+K` guide does. Both use `RowWindow`, which counts the rows, answers the keys and writes `Rows 1-13 of 640` in the bottom border.
  - A poll replaces the list with what the session holds, and carries the count of dropped ones. The selection stays on its notification. `c` makes the session forget the ones that the screen had read, and no later ones.
  - The live progress list follows its selection. The Pub/Sub columns no longer run into each other, and a cut payload ends in an ellipsis.
- **Still open**: the arguments tab of the routine runner does not scroll to a call's last notices. It counts the lines it leaves out and names the command that shows them. The client keeps 256 notices of a run, and the footer counts the rest.
- **Verification**: recorded in the pull request.
