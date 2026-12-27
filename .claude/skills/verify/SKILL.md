---
name: verify
description: Prove a change to Ignatius end to end, on the real terminal screen and against a real PostgreSQL. Use before calling any change done, and whenever a claim is about what the workbench shows, a key does, or a query returns.
---

# Verify a change

Tests alone are not evidence about the terminal. This skill opens the real workbench
in a terminal nobody has to look at, presses keys, and saves what the screen showed. It
works from a fresh clone on Linux and macOS with `tmux`, and in a cloud session. It uses
the synthetic fixtures only.

## 1. Build and start

```bash
cargo build --locked --workspace --all-features
v=.claude/skills/verify/tui.sh
$v up                      # Docker fixtures, or a local PostgreSQL if Docker cannot
```

If Docker is installed but not running in a cloud session, start `dockerd` in the
background first. `up` says which server it found. The local one has no TLS and one
version only: report TLS and the other versions as skips, never as passes.

## 2. Use the part you changed

Put the SQL in a file, open it, act, wait for the result, and save the screen:

```bash
printf 'SELECT label, value FROM rendering_cases ORDER BY label;' > /tmp/check.sql
$v open 100x30 -f /tmp/check.sql
$v wait 'Ready'
$v key C-r
$v wait '7 rows'
$v shot hostile-text       # target/verify/hostile-text.txt, and .ansi with colours
$v close                   # fails unless exit code 0 and the terminal is restored
```

Keys use tmux names: `C-r` runs, `C-c` cancels, `C-p` opens the palette, `C-k` then a
letter is a chord, `C-q` quits. `$v type 'text'` types, and `$v size 80x24` resizes. The
keymap is `docs/design/keymap.md`.

Read each screen yourself. A `wait` that passed proves one phrase, not that the rest of
the screen is right.

## 3. Always check these

1. **The change itself**, before and after. For a fix, reproduce the fault on `main`
   first. If you cannot, say so.
2. **One input that should fail.** The message must say what happened and what to do.
3. **80x24.** Every key that the screen needs is visible, or the screen says that there
   are more.
4. **Hostile server text**, if the change shows a name, value, notice or error from the
   server. `rendering_cases` holds an escape sequence that must stay printable.
5. **Cancel**, if the change waits for the server: `SELECT pg_sleep(30)`, then `C-c`.
6. **`--ascii` and `--plain`**, if the change adds a mark, colour or icon.

## 4. Run the full gate, then clean up

```bash
cargo --locked xtask verify
$v down
```

`xtask verify` finds the Docker fixtures by itself. It does not see a local PostgreSQL, so
then run this first, or every database test skips:

```bash
export IGNATIUS_TEST_PG_URI="$($v uri)"
```

Its summary still says `skip` for the database in that case. Look at the test output for
what ran. With `IGNATIUS_DEV_PORT` set, set it for every command here too.

`down` stops only a server that `up` started. If one was already running on the port, `up`
uses it and `down` leaves it alone.

## 5. Report

Show the saved screens for step 2, and list separately: what the focused check proved,
what the full suite proved, what was seen live and on which server version, and what is
still unverified. This is Linux or macOS under `tmux`. It says nothing about Warp,
Windows Terminal or a screen reader, and it does not close the by-hand tasks.
