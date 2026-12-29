# Password header, intervals and closed pipes - 29 December 2026

Three faults from a hand test of 0.1.0-rc.4.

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
- **Still open**: commands that change something, such as `sync`, `import`,
  `migrate apply` and `seed --insert`, can still exit with `70` when the reader of their
  report leaves early.
- **Checked** with PostgreSQL 18.7 on Linux: 896 intervals with every mix of signs of
  months, days and time against `ORDER BY` in each style (also with 14), the password prompt in a real
  terminal, and each printing command with a reader that has gone. macOS, Windows and the
  full suite: recorded in the pull request.
