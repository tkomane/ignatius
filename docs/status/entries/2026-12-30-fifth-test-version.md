# The fifth test version is prepared, the fourth is skipped - 30 December 2026

- **Why**: after the tag `v0.1.0-rc.4` a fault was found. `seed --insert` failed on a table
  whose whole primary key is a foreign key of several columns, which `0.1.0-rc.3` filled
  ([entry](2026-12-29-seed-takes-each-parent-once.md)). On 29 December 2026 the owner chose to
  skip `0.1.0-rc.4` and to go to `0.1.0-rc.5`. The tag stays, because it cannot be moved or
  deleted. It has no release and no downloads.
- **What changed**: the version, its notes and the pages that name the next step. Nothing in the
  program changed here.
- **The notes** compare with `0.1.0-rc.3`, the newest published version, because nobody has
  `0.1.0-rc.4`. They hold what the notes of that one said, and what came after it: `seed` with
  every shape of a foreign key of several columns, foreign keys to partitioned tables
  ([entry](2026-12-29-seed-shared-keys-and-partitioned-parents.md)), a question before a draft is
  lost, the end with the terminal ([entry](2026-12-29-drafts-and-lost-terminals.md)), a lost
  connection that shows at once, intervals, closed pipes
  ([entry](2026-12-29-password-header-intervals-and-pipes.md)) and less work for each frame
  ([entry](2026-12-29-keep-what-frames-ask.md)).
- **Tests of the notes**: they took the version before this one in the changelog as the one that
  people have. They now take the newest published one, and the changelog has to say of a version
  in between that it was never published.
- **Checked here**: the new lines for scripts, with the published `0.1.0-rc.3` and a debug build
  of this version, side by side on PostgreSQL 18.7: nine shapes of keys in `seed`, a partitioned
  table in `docs` and `diagram`, `money` and `interval` in `analytics`, and the exit codes of
  `completion`, `audit`, `docs` and `import` whose reader has gone. The other lines were tried
  for `0.1.0-rc.4`. QA tried most of them again, with a release build.
- **Known faults**: the notes list the ones that can mislead someone about data or safety, or
  stop a common task. The others are in
  [compatibility](../../support/compatibility.md#known-faults-of-010-rc5).
- **Next**: QA, tests on Apple silicon and a rehearsal of both release workflows on one commit of
  `main`. The owner approved publishing on 30 December 2026. The signing
  rehearsal and the tag wait for the owner's yes to that commit.
