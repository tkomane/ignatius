# A stopped worker keeps the text - 28 December 2026

- **Found by**: the joint check of everything merged after `0.1.0-rc.3`, before the next
  test version. All three faults are in `0.1.0-rc.3` too.
- **A worker that panics**: the panic hook restored the terminal from any thread. The thread
  that draws holds standard output while the client runs, so a worker waited there for good
  and its answer never came. Now a worker leaves the terminal alone and ends. The screen
  says that a background task stopped, treats the session as lost and keeps the drafts.
- **What the message holds**: the place in the source. The text of the panic is left out,
  because it can hold SQL.
- **Read-only destination of a sync**: the write transaction asked for `READ WRITE`, which
  overrides `default_transaction_read_only`. Only a dry run states the access mode now, and
  a read-only profile is refused before it connects.
- **Copy statement**: the last line was counted up to the byte before the end, which can lie
  inside a character.
- **Not covered**: a panic on the thread that reads the keys leaves a client that only a
  signal or closing the window ends. The drafts are kept then.
- **Verification**: unit tests, a test in a terminal of its own, and two in the sync
  contracts, each failing without its fix. Full suite and QA: recorded in the pull request.
