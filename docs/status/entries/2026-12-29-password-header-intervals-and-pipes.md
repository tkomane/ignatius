# Password header, intervals, closed pipes and drafts - 29 December 2026

Faults from a hand test after 0.1.0-rc.4.

- **Header**: while the password prompt is open, the header and the footer say
  `Waiting for password`. `Connection failed` stays for an attempt that failed, also after
  `Esc`. The classification comes from the flags or the profile as soon as the target is
  known (`shown_environment` in `src/app/model.rs`), and is left out until then. What may run
  is still decided by the open session.
- **Intervals**: `IntervalKey` in `src/query/number_order.rs` now also reads
  `postgres_verbose`, `sql_standard` and `infinity`. A text that the server does not write
  still sorts after the values, as text.
- **Closed pipes**: `completion` writes its script to memory first, because the generator
  panics when it cannot write. For commands that have their whole answer before they print,
  the rest is dropped once the reader has left, and the exit code of the answer stays.
- **Lost connections**: `note_lost_connection` in `src/cli/interactive.rs` is the one place
  that asks the session itself, four times a second. It waits for an answer that is still on
  its way, and for an open prompt, whose keys would reach the pane below. A lost connection
  of the object tree alone changes nothing in the header.
- **Routine calls**: a time-limited or rolled back call runs in a transaction, and no `COMMIT`
  was sent when the connection closed. So "not kept" is certain, and only a procedure with
  rollback off, or a `COMMIT` without an answer, stays "unknown".
- **Drafts**: a tab keeps the length and a hash of the text it started from. They are compared
  at quit and at close, not at each key, so `[modified]` still shows after an undo. A quit
  during a save waits for its answer. Only the chord or the palette on the way back to the
  command keeps the question about a tab. A duplicated draft is a draft.
- **Still open**: commands that change something, such as `sync`, `import`,
  `migrate apply` and `seed --insert`, can still exit with `70` when the reader of their
  report leaves early.
- **Checked** with PostgreSQL 18.7 on Linux: 896 intervals with every mix of signs of
  months, days and time against `ORDER BY` in each style (also with 14), the password prompt in a real
  terminal, and each printing command with a reader that has gone. macOS, Windows and the
  full suite: recorded in the pull request.
- **Checked in tmux** against 0.1.0-rc.4 plus #534: the server was stopped under the idle
  workbench, a statement, a plan, a watch, a benchmark, a routine call, a profile,
  maintenance, activity, pool, sync and seed.
