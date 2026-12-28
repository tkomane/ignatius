# The second test version is published - 27 December 2026

- **Why**: `0.1.0-rc.1` has seven faults that are fixed on `main`: six from
  [a code audit](2026-12-27-six-audit-fixes.md) and
  [one in the password prompt](2026-12-27-echo-off-before-question.md). The owner approved
  a public `0.1.0-rc.2` to replace it.
- **What changed**: the version, its notes and the recorded approval. Nothing in the
  program changed after those fixes.
- **Before the tag**: the tests passed on Apple silicon, and both release workflows were
  rehearsed on the same commit. GitHub had no Mac for that test at first, for two jobs of
  the rehearsal and, one after the other, for two of the tag's own build. **Re-run failed
  jobs** completed each: once for the test and the rehearsal, twice for the build.
- **Published** on 27 December 2026 at 23:57 SAST as a pre-release with 23 files
  ([release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.2),
  [runs and checksums](../../operations/release.md#second-test-version---27-december-2026)).
- **Tried from the public page**: all 23 files have the digests that GitHub gives. The Linux
  archive passed 21 spot checks on PostgreSQL 18.7 and 14.25, and `snapshot check` says
  "INCOMPLETE" there for 501 tables. The macOS and Windows archives passed the hosted
  installation checks only. The attestation command of the notes was not run from outside
  GitHub, because this environment cannot reach the Sigstore root of trust.
