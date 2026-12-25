# The status page is short, and its history is an archive - 25 December 2026

- **What was wrong**: `AGENTS.md` tells every agent to read `docs/status.md` whole. It had
  more than 820,000 bytes and 10,600 lines. Nine in ten commits of the last 30 days on
  `main` wrote to it, mostly at its top, so two pull requests at the same time collided
  there. One did with this change.
- **What changed**:
  - `docs/status.md` says what is true now, in under 200 lines.
  - 361 dated entries moved to `docs/status/archive/`, one file for each month. The
    seven sections without a date are in `undated.md` there. The newest entry, on
    `0.1.0-rc.1`, has a file of its own. Only the targets of their relative links
    changed, because the files moved. In the newest entry, the name of an older one is
    a link now, where it said "below".
  - A new entry is a file of its own in `docs/status/entries/`, as this one is. The
    constitution (1.5.0) and the instructions say so.
  - Links from specifications and plans point to the archive. One in the delivery plan,
    to Wave 65, was already broken and now works.
- **Kept**: the test that looks for features in the status text reads the archive now. The
  rule against long dashes covers the page, the archive and every new entry.
- **New check**: `the_status_page_stays_a_page` in
  `tests/documentation_matches_the_build.rs` fails when the page reaches 200 lines or
  16 KiB. `tests/qa_status_history_contract.rs` checks the links, the names and dates of
  entries, that the archive neither gains nor loses one, and that the page lists the
  open tasks.
- **Limit**: no check notices a changed sentence inside an archived entry.
- **Verification**: recorded in the pull request.
