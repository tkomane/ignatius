# The fifth test version is published, the fourth is skipped - 30 December 2026

- **Why**: after the tag `v0.1.0-rc.4` a fault was found. `seed --insert` failed on a table
  whose whole primary key is a foreign key of several columns, which `0.1.0-rc.3` filled
  ([entry](2026-12-29-seed-takes-each-parent-once.md)). On 29 December 2026 the owner chose to
  skip `0.1.0-rc.4` and to go to `0.1.0-rc.5`. The tag stays, because it cannot be moved or
  deleted. It has no release and no downloads.
- **What changed**: the version, its notes and the pages that name the next step. Nothing in the
  program changed here.
- **The notes** compare with `0.1.0-rc.3`, the newest published version until then, because
  nobody has `0.1.0-rc.4`. They hold what the notes of that one said, and what came after it:
  `seed` with every shape of a foreign key of several columns, foreign keys to partitioned tables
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
  [compatibility](https://github.com/tkomane/ignatius/blob/v0.1.0-rc.5/docs/support/compatibility.md#known-faults-of-010-rc5).
- **Before the tag**: the owner approved publishing on 30 December 2026 at 08:15 SAST. The
  rehearsal build passed on this commit at the first attempt, with matching repeats. The hosted
  macOS tests passed at the second attempt, because GitHub had no machine for the first. The
  owner's own Apple silicon Mac passed 4,941 tests. The owner said yes to the signing and the
  tag, for this commit, on 30 December 2026 at 09:13 SAST. The signing rehearsal then passed,
  and the tag was made at 09:28 SAST.
- **The tag's own runs**: the build made all three archives, and their repeats matched, at the
  first attempt. Only the installation test on Apple silicon had to wait: GitHub had no machine
  for it from 10:05 to 12:38 SAST, so that job was started again ten times and passed at attempt
  11 of the run. Signing, the check without publishing and publishing each passed at the first
  attempt.
- **Published** on 30 December 2026 at 12:43 SAST as a pre-release with 23
  files, which GitHub locks
  ([release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.5),
  [runs and checksums](../../operations/release.md#fifth-test-version---30-december-2026)).
- **Tried from the public page**: all 23 files have the digests that GitHub gives. The
  Linux archive passed 31 spot checks on PostgreSQL 18.7 and 14.25. The macOS and
  Windows archives passed the hosted installation checks only. The attestation command of the
  notes was not run from outside GitHub, because this environment cannot reach the Sigstore
  root of trust.
