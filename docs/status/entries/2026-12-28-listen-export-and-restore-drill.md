# Listen, export and restore-drill close five known gaps - 28 December 2026

- **What was wrong**, each reproduced on `main` at `466f7b7` against PostgreSQL 18.7:
  - `listen` printed nothing until its wait ended, and of 600 notifications in one
    transaction it kept the last 500, with exit `0` and no word about the others.
  - `listen --output` with a bad path failed after the whole wait, with exit `70`, and
    what had arrived was lost.
  - `export` to standard output held the result in memory: 220 MB for 200 MB of rows.
  - `Ctrl+C` during `restore-drill` ended the client and left the scratch database.
- **What changed**:
  - `listen` writes each notification when the connection task hands it over. Up to 10000
    wait for a slow reader. What is dropped beyond that is counted, named and exits `9`.
  - `export` prints as it receives and took 30 MB for the same rows. The last part, up to
    64 KiB, waits for the confirmation. A failure after the first print says that the output
    is only a part.
  - A drill listens for `Ctrl+C` from before it creates the database to the end of its
    cleanup. It ends `pg_restore` and drops the database. The drop checks the `oid` that was
    read after the creation, so another database with that name is left alone.
    A database that somebody renamed or replaced during the drill is named as that.
- **Found beside it and fixed too**: 13 other commands that write a report noticed a bad
  `--output` path only after their work: `profile-routine`, `profile-queries`,
  `index-advisor`, `wal-stats`, `pool-stats`, `mask-rules`, `maintain progress`, `activity`,
  `audit`, `diagram`, `ddl`, `diff` and `docs`. So did `restore-drill`, and the commands
  that share a check with `bench`. All refuse it with exit `2` before they connect.
- **Behaviour change for scripts**: a failed `export` can now leave a part of the result in a
  pipe. The exit code says so, as before, and a script has to look at it.
- **Still open**:
  - `r` on the workbench's pub/sub screen adds everything received so far again on each
    press, and that screen does not say when it dropped notifications beyond 500.
  - `DROP DATABASE` takes a name, not an `oid`. A swap in the moment between the check and
    the drop, or between the creation and the reading of the `oid`, would not be seen.
  - A client that is killed, or loses its terminal, can still leave the scratch database.
  - While a stalled reader blocks the output, `Ctrl+C` is noticed when it reads again.
- **Verification**: recorded in the pull request.
