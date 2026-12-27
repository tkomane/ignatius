# A skill that looks at the real screen - 27 December 2026

**Wanted.** An agent in a cloud session had no way to look at the workbench. It could run
the tests, and the tests are not evidence about the terminal.

**Changed.** `.claude/skills/verify/` has the steps to prove a change and `tui.sh`, which
starts the fixtures, opens the workbench in `tmux`, presses keys, waits for text, saves the
screen and checks that quitting restores the terminal. Without Docker it uses an installed
PostgreSQL. It stops only a server that it started. `REVIEW.md` lists the eight kinds of
fault that were fixed more than once since 20 November 2026, with their pull requests, for
whoever reviews a change.

**Checked.** In a cloud Linux container without Docker images, from a fresh clone, on
PostgreSQL 16.16, built with Rust 1.100.1: running a query, hostile text at 100x30 and
80x24, a misspelled column, cancelling `pg_sleep(30)`, and quitting. `tui.sh` refused a
stand-in client that exits with 3 and one that stays on the alternate screen.

**Seen on the way.** `Ctrl+K d` with nothing selected leaves the screen exactly as it was,
and at 80x24 the key guide stops at `v` without saying that more keys follow. Both are
already on the status page.

**Open.** Not run with the Docker fixtures, with TLS, on macOS, or with the pinned Rust
1.97.1. It says nothing about Warp, Windows Terminal or a screen reader.
