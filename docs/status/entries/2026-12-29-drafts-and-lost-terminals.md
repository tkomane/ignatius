# Drafts at quit, lost terminals and the plan header - 29 December 2026

Five points of the section 4 work that `main` still lacked after 0.1.0-rc.4.

- **A terminal that is gone**: a parent that ignores the hangup keeps it from the client,
  which then ran on with a whole core. The tick that comes by four times a second now asks
  the terminal itself (`is_gone` in `src/ui/terminal.rs`), on macOS and Linux. The drafts
  are kept, as after `SIGHUP`.
- **Drafts at quit** ([entry](2026-12-28-quit-says-what-still-runs.md)): the first `Ctrl+Q`
  stays while a tab holds changed text that is neither saved nor in the history. One box
  covers running work and drafts. The history itself decides, for each statement and each
  comment, so SQL that ran while it was paused, or that holds a credential, counts as a
  draft. So does one that the history file could not take.
- **Object tree** ([entry](2026-12-28-exports-plans-and-checks.md)): a row says `procedure`,
  `aggregate` or `window function`.
- **Completion**: a list that comes from a cut snapshot says so during a reload too.
- **Plan header**: from 10 rows on, one row that begins with the hotspot. It leaves out
  whole facts where the pane is narrow, and takes a second row only when the hotspot and
  "cut short" do not fit in one.
- **Still open**: a generated script that replaces a draft in the editor counts as opened,
  not as changed. The draft can be undone until you quit, and quitting does not ask about
  it. The Windows shell calibration answers the question after two seconds, which was not
  run here.
- **Checked** with PostgreSQL 18.7 on macOS: unit tests beside each change, and the terminal
  tests that quit with a draft or lose their terminal. PostgreSQL 14 to 17, Linux, Windows
  and the full suite: recorded in the pull request.
