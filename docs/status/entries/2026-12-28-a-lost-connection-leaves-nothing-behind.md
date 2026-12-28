# A lost connection leaves nothing behind - 28 December 2026

- **What was wrong**: a connection lost during maintenance left its screen "running", which
  blocked the next session. Answers for the old connection could arrive in the new one.
- **What changed**: a new connection closes every screen that belongs to a connection and
  raises the number that late answers are compared with. Drafts are local and stay.
- **Read-only**: the maintenance runner refuses, because PostgreSQL would run `VACUUM` and
  its kind in a read-only session.
- **Files off the screen's thread**: history, recovery copies, exports, saved queries and
  snippets are written by workers, in the order they were asked for. Quit waits up to two
  seconds for the history. A recovery copy that was dropped counts as done, so quit does
  not wait for it.
- **Verification**: unit tests beside each module. Full suite and QA: recorded in the pull
  request.
