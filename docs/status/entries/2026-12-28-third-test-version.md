# The third test version is prepared - 28 December 2026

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
- **Not proven yet**: the signing workflow in three jobs and the builds without a cache have
  not run at GitHub, and nothing has been published since immutable releases are on.
- **Next**: tests on Apple silicon and a rehearsal of both release workflows on this commit.
  The signing rehearsal writes to a public log, so it needs the owner's yes first. The tag
  needs one of its own, and the signatures and the pre-release come after it. The release
  record follows after it is published.
