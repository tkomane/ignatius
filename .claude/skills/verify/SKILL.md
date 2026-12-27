---
name: verify
description: Prove a change to Ignatius end to end, on the real terminal screen and against a real PostgreSQL. Use before calling any change done, and whenever a claim is about what the workbench shows, a key does, or a query returns.
---

# Verify a change

Tests alone are not evidence about the terminal. This skill opens the real workbench
in a terminal nobody has to look at, presses keys, and saves what the screen showed. It
works from a fresh clone on Linux and in a cloud session, needs `tmux`, and uses the
synthetic fixtures only. On macOS it needs Docker for the server.

## 1. Build and start

```bash
cargo build --locked --workspace --all-features
v=.claude/skills/verify/tui.sh
$v up                      # Docker fixtures, or a local PostgreSQL if Docker cannot
```

If Docker is installed but not running in a cloud session, start `dockerd` in the
background first. `up` says what it started. A local PostgreSQL has no TLS and is one
version only: report TLS and the other versions as skips, never as passes. If a server
already runs on the port, `up` uses it as it is and says that it does not know its version.

## 2. Use the part you changed

Put the SQL in a file, open it, act, wait for the result, and save the screen:

```bash
printf 'SELECT label, value FROM rendering_cases ORDER BY label;' > target/verify/check.sql
$v open 100x30 -f target/verify/check.sql
$v wait 'No query has run yet'
$v key C-r
$v wait '7 rows'
$v shot hostile-text       # target/verify/hostile-text.txt, and .ansi with colours
$v close                   # fails unless exit code 0 and the terminal is restored
```

The first `wait` matters. The status line says `Ready` while the client still connects,
and a key pressed then does nothing.

Keys use tmux names: `C-r` runs, `C-c` cancels, `C-p` opens the palette, `C-k` then a
letter is a chord, `C-q` quits. `$v type 'text'` types, `$v size 80x24` resizes, and
`$v absent 'text'` fails if the text is there. The keymap is `docs/design/keymap.md`.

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
6. **`--ascii` and `--plain`**, if the change adds a mark, colour or icon. Plain mode has
   a prompt instead of the workbench, and `C-q` does nothing there. Leave it with
   `$v type '\q'` and `$v key Enter`, and then `$v close`.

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

`down` stops only a server that this checkout started, and leaves any other alone.

## 5. Report

Show the saved screens for step 2, and list separately: what the focused check proved,
what the full suite proved, what was seen live and on which server version, and what is
still unverified. `close` looks at the exit code, the alternate screen, the cursor, the
mouse and the input modes, and not at bracketed paste. This is `tmux`: it says nothing
about Warp, Windows Terminal or a screen reader, and it does not close the by-hand tasks.
