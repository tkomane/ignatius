# The sixth test version is published - 2 January 2027

- **Why**: `0.1.0-rc.5` is public, and its `import` loads a file by position against the names
  in its header. A snapshot of a misspelled schema also makes a check that never fails. Both are
  fixed on `main`, with most limits that its notes list
  ([entry](2027-01-02-most-known-limits-fixed.md)).
- **What changed**: the version, its notes and the pages that name the next step. Nothing in the
  program changed here.
- **The notes** compare with `0.1.0-rc.5`, the newest published version until then. They say
  first what changes for scripts, because more exit codes change than between the versions
  before.
- **Checked here**: the lines for scripts, with the published `0.1.0-rc.5` and a debug build of
  this version, side by side on PostgreSQL 18.7: headers in `import`, schemas and old files in
  `snapshot`, `VACUUM` and its kind on read-only connections, piped plain mode, readers that stop
  early, `audit`, `seed`, `analytics`, `diagram`, `docs`, `ddl`, `browse`, `.pgpass` and
  `PGCONNECT_TIMEOUT`. In the workbench, in tmux on PostgreSQL 14.25: the connection picker,
  the drafted `UPDATE`, the tree filter, the import and Pub/Sub screens, and the question about a
  replaced draft.
- **A silent network**, by dropping the packets of the server: the idle workbench of this
  version said "Connection lost" after 180 seconds. The one of `0.1.0-rc.5` still said "Ready"
  after 260 seconds. A `query` that waited for its answer ended with exit code `4` after 184
  seconds.
- **Corrected in the changelog**: `import --table schema.name` of `0.1.0-rc.5` did not always
  fail. It used a table of `public` with that whole name where there was one.
- **Not checked here**: the Azure CLI on Windows, macOS, and plain mode after a fault in the
  part that reads its input, which only a test has made.
- **Known faults**: the notes list the ones that can mislead someone about data or safety, or
  stop a common task. Each was looked for in this version, except those about Windows, macOS and
  the providers. The others are in
  [compatibility](../../support/compatibility.md#known-faults-of-010-rc6).
- **Before the tag**: the owner approved publishing on 2 January 2027 at 07:43 SAST.
  The rehearsal build and the hosted macOS tests both passed on
  `ba46ed754015922a0d07f9a6b6d5076a5211597f` at the first attempt, and the repeat builds
  matched. The owner's own Apple silicon Mac passed 5,104 tests. The owner said yes to the
  signing and the tag, for this commit, on 2 January 2027 at 13:40 SAST. The signing rehearsal
  then passed, and the tag was made at 13:43 SAST.
- **The tag's own runs**: the build made all three archives, their repeats matched, and the
  installation tests passed on all three systems, all at the first attempt. Signing, the check
  without publishing and publishing each passed at the first attempt too.
- **Published** on 2 January 2027 at 14:28 SAST as a pre-release with 23
  files, which GitHub locks
  ([release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.6),
  [runs and checksums](../../operations/release.md#current-candidate-review)).
- **Tried from the public page**: all 23 files have the digests that GitHub gives. The
  Linux archive passed 31 spot checks on PostgreSQL 18.7 and 14.25. The macOS and
  Windows archives passed the hosted installation checks only. The attestation command of the
  notes was not run from outside GitHub, because this environment cannot reach the Sigstore
  root of trust.
