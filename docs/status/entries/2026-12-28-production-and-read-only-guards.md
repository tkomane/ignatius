# Production and read-only guards - 28 December 2026

- **What was wrong**: `runbook --allow-writes` ran a `DELETE` on a production-classified
  target without a second question. `profile-routine` called a routine there in the same
  way. `maintain` ran on a read-only connection, because PostgreSQL does not count
  `VACUUM`, `ANALYZE`, `REINDEX` and `CLUSTER` as writes.
- **What changed**: the first two need `--confirm-production`, and `maintain` refuses a
  read-only target. All three are checked before a sign-in or a connection. The session
  checks maintenance again, so the workbench has the same rule.
- **Timeouts**: the limit of a routine call was written in its options and never sent. It is
  now a `SET LOCAL statement_timeout` in a message of its own, because PostgreSQL starts the
  timer with the value from before the message. A procedure that is to keep its changes gets
  no limit: that needs a transaction around it, and then its own `COMMIT` fails.
- **Left out**: naming the types of a result without asking the server saved a round trip,
  and moved the notices of parsing into those of the query. It is not in this change.
- **Verification**: `tests/qa_safety_guards_contract.rs` runs the commands without a server.
  Unit tests cover the session. Full suite and QA: recorded in the pull request.
