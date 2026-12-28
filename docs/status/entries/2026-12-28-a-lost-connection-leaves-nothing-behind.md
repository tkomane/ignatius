# A lost connection leaves nothing behind - 28 December 2026

- **What was wrong**: a connection lost during maintenance left its screen "running", which
  blocked the next session. Answers for the old connection could arrive in the new one.
- **What changed**: a new connection closes every screen that belongs to a connection and
  raises the number that late answers are compared with. Drafts are local and stay.
- **Read-only**: the maintenance runner refuses, because PostgreSQL would run `VACUUM` and
  its kind in a read-only session.
- **Files off the screen's thread**: history, recovery copies, exports, saved queries and
  snippets are written by workers. Only the history keeps the order. A quit waits for every
  file that was asked for, and ends with the message of one that failed. That replaces "it
  never waits" in the [entry on quitting](2026-12-28-quit-says-what-still-runs.md). It waits
  up to two seconds for the history, also when that file never answers.
- **Recovery copies**: one that could not be written is tried again after two seconds, also
  when the draft did not change. The first draft of this change lost that, and QA found it.
- **History lines**: a line and its end are one write, so two clients do not join lines.
- **Verification**: unit tests beside each module. Full suite and QA: recorded in the pull
  request.
