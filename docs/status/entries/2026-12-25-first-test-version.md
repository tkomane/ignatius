# The first test version, 0.1.0-rc.1 - 25 December 2026

- **Decided by the owner on 25 December 2026**: publish `0.1.0-rc.1` as a public test version, and let one workflow write releases. [ADR-0008](../../architecture/decisions/0008-packaging-and-release.md#owner-approval-of-010-rc1---2026-12-25) has the scope.
- **What changed**: the version, its changelog heading and `release-notes/0.1.0-rc.1.md`. `release-publish.yml` publishes a signed candidate after checking it again ([how](../../operations/release.md#publish-a-signed-candidate)).
- **Rehearsed**: `release.yml` and `release-sign.yml` passed on `main` on 25 December 2026 ([result](../../operations/release.md#current-candidate-review)). This is the hosted proof that the entry "A tag can now lead to a signed candidate" below still missed.
- **Published on 25 December 2026** at 12:16 SAST as a pre-release with 23 files ([release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.1), [runs and checksums](../../operations/release.md#current-candidate-review)). `release-publish.yml` ran twice: once without publishing, once for real. GitHub's digest of every file matches the checked one.
- **Tried from the public page**: the Linux archive passed its checksum and 21 spot checks on PostgreSQL 18.7 and 14.25. The attestation command of the notes was not run from outside GitHub, because this environment cannot reach the Sigstore root of trust. The signing and publishing runs did verify it.
- **Still open for `0.1.0`**: use by hand in Warp, Windows Terminal, a Linux desktop and with a screen reader, the trademark check, a test report through `SECURITY.md`, the immutable releases setting, and the owner's approval of that version.
- **Verification**: recorded in the pull request.
