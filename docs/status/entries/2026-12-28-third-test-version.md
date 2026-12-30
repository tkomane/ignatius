# The third test version is published - 28 December 2026

- **Why**: `0.1.0-rc.2` has faults that are fixed on `main`, some of which could change or
  remove the wrong rows: a rule with several actions was split
  ([entry](2026-12-28-rule-actions-stay-together.md)), an update by key also reached a child
  table ([entry](2026-12-28-cell-updates-and-inheritance.md)), and `partition plan` could
  propose the wrong partition ([entry](2026-12-28-plans-copies-and-lists.md)). The owner
  approved a public `0.1.0-rc.3` to replace it.
- **What changed**: the version, its notes, the recorded approval and the licence texts,
  which still named the older `tracing`. Nothing in the program changed after those fixes.
- **For scripts**: some commands now refuse what they ignored before. The notes begin with
  that list. Most of it was tried with the published `0.1.0-rc.2` and this version, side by
  side on PostgreSQL 18.7.
- **The procedure**: `release.yml` no longer takes a commit, so the rehearsal has to start
  while this version is the newest commit of `main`. The [steps](../../operations/release.md#steps)
  say so now, and that a published release cannot be corrected any more.
- **Before the tag**: the tests passed on Apple silicon, and both release workflows were
  rehearsed on the same commit. It was the first run at GitHub of the signing in three jobs.
  One job of the rehearsal lost its Mac at GitHub. After that GitHub had no Mac in time for
  the same job and then for another, and at first none for the test on Apple silicon and for
  one job of the tag's own build. **Re-run failed jobs** completed each: three times for the
  rehearsal, once for the test and once for the build.
- **Published** on 28 December 2026 at 21:36 SAST as a pre-release with 23 files,
  the first that GitHub locks
  ([release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.3),
  [runs and checksums](../../operations/release.md#third-test-version---28-december-2026)).
- **Tried from the public page**: all 23 files have the digests that GitHub gives. The Linux
  archive passed 25 spot checks on PostgreSQL 18.7 and 14.25. The macOS and
  Windows archives passed the hosted installation checks only. The attestation command of the
  notes was not run from outside GitHub, because this environment cannot reach the Sigstore
  root of trust.
- **Known fault**, tried live in the published version and also in `0.1.0-rc.2` by its code:
  in the workbench, a single statement that ends in one unclosed double quote, such as
  `SELECT 1 "`, or in an unclosed name whose last letter is not plain ASCII, such as
  `SELECT "é`, stays at "Running" and never reaches the server. `Ctrl+C` does not help.
  Quitting with `Ctrl+Q` loses the text, and the program does not end. Closing the terminal
  window instead keeps the text for the next start. Either way the old process stays, and an
  ordinary `kill` does not end it, only `kill -9`. The cause was a slice in `lex` in
  `src/query/update.rs`. `main` no longer has it
  ([entry](2026-12-28-unclosed-quotes-and-shared-lexer.md)).
- **Smaller fault of the same version**: in a light terminal with 256 or more colours and the
  default theme, three lines of the "Still running" question are black on a dark box.
