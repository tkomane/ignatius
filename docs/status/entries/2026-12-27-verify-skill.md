# A skill that looks at the real screen - 27 December 2026

**Wanted.** An agent in a cloud session had no way to look at the workbench. It could run
the tests, and the tests are not evidence about the terminal.

**Changed.** `.claude/skills/verify/` has the steps to prove a change and `tui.sh`, which
starts the fixtures, opens the workbench in `tmux`, presses keys, waits for text, saves the
screen and checks that quitting restores the terminal. Without Docker it uses a PostgreSQL
in `/usr/lib/postgresql`. It stops only a server that the same checkout started.
`REVIEW.md` lists the eight kinds of fault that were fixed more than once between 21 and 27
December 2026, with their pull requests, for whoever reviews a change.

**Found by QA.** The first version cut the shell history of whoever ran it to 500 lines,
could remove servers that another checkout had started again, pressed keys before the
client was connected, and mixed up the terminals of two checkouts on one server. The second
lost track of a server when two starts met, and called one ready that had no fixtures. Those
and eight smaller faults are fixed, and `tests/qa_verify_skill_contract.rs` holds them.

**Checked.** In a cloud Linux container without Docker images, on PostgreSQL 16.16, built
with Rust 1.100.1: the example of the skill 40 times in a row, a misspelled column at
80x24, cancelling `pg_sleep(30)`, and quitting. `close` refuses another exit code, the
alternate screen, a hidden cursor, a captured mouse and raw input.

**Seen on the way.** `Ctrl+K d` with nothing selected leaves the screen exactly as it was,
and at 80x24 the key guide stops at `v` without saying that more keys follow. Both are
already on the status page.

**Open.** `tui.sh` was not run with the real Docker fixtures, with TLS, on macOS, or with
the pinned Rust 1.97.1. It says nothing about Warp, Windows Terminal or a screen reader.
