# An export and a backup listen for Ctrl+C before they make a file - 28 December 2026

- **What was wrong**: `query --output` made the `.partial` file, and only then began to
  listen for Ctrl+C. It also looked at the rows and at Ctrl+C in a random order, as plain
  mode did, so rows could already be in the file. A Ctrl+C in that time ended the client by
  the signal: no message, no exit `9`, and a partial file that nobody had named. The time is
  short. One test run in about 1300 met it.
- **How it was shown**: with the registration of the signal held back by `strace`, an
  unchanged client of `main` died by the signal and left an empty `.partial` file.
- **What changed**: the client listens before it makes the file, and waits with the same
  `run_until_interrupted` as a plain statement.
- **The same fault next door**: `backup` made its `.partial` file before it listened, too.
  `run_tool` now makes the file after it listens. A Ctrl+C that comes before `pg_dump`
  has started is an error of its own, and the backup removes the file.
- **Looked at and left**: `export` makes its file only when the first data arrives, and
  `restore-drill` listens first. `listen` opens its output first on purpose: a pipe without
  a reader waits there, and Ctrl+C must end it.
- **Still open**: Ctrl+C while the client still connects ends it by the signal, as before.
  No file exists then.
- **Verification**: recorded in the pull request.
