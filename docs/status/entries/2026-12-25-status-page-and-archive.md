# The status page is short, and its history is an archive - 25 December 2026

- **What was wrong**: `AGENTS.md` tells every agent to read `docs/status.md` whole. It had
  822,587 bytes and 10,628 lines. Of the last 332 commits on `main`, in 30 days, 300 wrote
  to it, mostly at its top, so two pull requests at the same time could collide there.
- **What changed**:
  - `docs/status.md` says what is true now, in under 200 lines.
  - All 361 dated entries moved to `docs/status/archive/`, one file for each month. The
    seven sections without a date are in `undated.md` there. Only the targets of their
    relative links changed, because the files moved.
  - A new entry is a file of its own in `docs/status/entries/`, as this one is. The
    constitution (1.5.0) and the instructions say so.
  - Links from specifications and plans point to the archive. One in the delivery plan,
    to Wave 65, was already broken and now works.
- **Kept**: the test that looks for features in the status text reads the archive now. The
  rule against long dashes covers the page, the archive and every new entry.
- **New check**: `the_status_page_stays_a_page` in
  `tests/documentation_matches_the_build.rs` fails when the page reaches 200 lines or
  16 KiB.
- **Limit**: no check stops an entry from being added to the archive.
- **Verification**: recorded in the pull request.
