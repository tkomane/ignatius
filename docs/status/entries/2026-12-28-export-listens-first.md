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
- **A request that stops nothing**: the server ignores a request to cancel that arrives
  while it runs nothing, for example between the check before a statement with parameters
  and the statement. The client asked once and then no longer listened, so the statement ran
  on. QA met this in the first version of this change, and `main` had it for a later Ctrl+C.
  `run_until_interrupted` now asks again every second until the statement ends. Plain mode
  and `query` share it.
- **The same fault next door**: `backup` made its `.partial` file before it listened, too.
  `run_tool` now makes the file after it listens. A Ctrl+C that comes before `pg_dump`
  has started is an error of its own, and the backup removes the file.
  A Ctrl+C that ended `pg_dump` before the client had looked was reported as an error of
  `pg_dump`, in about one of seven tries with a tool that stops at once. The client now
  looks again when the tool has ended.
- **Looked at and left**: `export` makes its file only when the first data arrives, and
  `restore-drill` listens first. `listen` opens its output first on purpose: a pipe without
  a reader waits there, and Ctrl+C must end it.
- **Still open**: Ctrl+C while the client still connects ends it by the signal, as before.
  No file exists then. The commands that write a finished report, such as `audit --output`,
  do not listen while they write it. A Ctrl+C in that instant leaves the `.partial` file.
- **Verification**: recorded in the pull request.
