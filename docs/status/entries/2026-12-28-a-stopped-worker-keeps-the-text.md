# A stopped worker keeps the text - 28 December 2026

- **Found by**: the joint check of everything merged after `0.1.0-rc.3`, before the next
  test version. All three faults are in `0.1.0-rc.3` too.
- **A worker that panics**: the panic hook restored the terminal from any thread. The thread
  that draws holds standard output while the client runs, so a worker waited there for good
  and its answer never came. Now a worker leaves the terminal alone and ends. The screen
  says that a background task stopped and keeps the drafts. Screens that waited say it too.
- **The session**: it is closed, so the server rolls back what was open and frees its locks.
  Left open, it would have stayed "idle in transaction" behind a screen that says "lost".
  The screen says "rolled back" only when no statement was under way.
- **Work on files** (export, saved queries, snippets, settings, history, recovery copy) has
  no part in the session and reports its own failure. A panic there leaves the connection and
  an open transaction alone. The history did not report it, nor a file that cannot be read or
  written; it does now.
- **The thread that reads the keys**: without it the client can do nothing, not even quit.
  It ends with exit code 70, and the drafts are offered at the next start. The same holds when
  the terminal gives an error instead of a key.
- **What the message holds**: the crate, file and line. The folder of the build is left out,
  because it can hold a name, and the text of the panic, because it can hold SQL. A failure
  of work on files does show that text to the person whose file it is, as before.
- **Read-only destination of a sync**: the write transaction asked for `READ WRITE`, which
  overrides `default_transaction_read_only`. Only a dry run states the access mode now. A
  read-only profile is refused before it connects; a role, a database or a standby that is
  read-only is refused at the start of the write transaction, before any lock. No other
  command asks for `READ WRITE` by itself.
- **Options of a sync that looked like protection**: `--environment` and `--read-only` describe
  the source, which a sync never writes to. Whoever meant the destination was not told. Both
  are refused now when the sync would write: `--read-only` always, and `--environment
  production` when neither `--target-environment` nor the profile classifies the destination.
- **Copy statement**: the last line was counted up to the byte before the end, which can lie
  inside a character. 67 other text actions were run over statements that begin and end in
  long characters, with both line endings and a byte order mark, at every cursor: no other
  one fails.
- **Not covered**: plain mode ends with exit code 0 when its reading thread panics, after
  the message. No pooler was used in the sync tests.
- **Verification**: unit tests, a test in a terminal of its own, a session closed on a live
  server, and `tests/qa_stopped_worker_contract.rs` and `tests/qa_sync_contract.rs`, each
  failing without its fix. Panics put in by hand at 16 places and looked at in a terminal.
  Sync also into a PostgreSQL 14 standby. Full suite: recorded in the pull request.
