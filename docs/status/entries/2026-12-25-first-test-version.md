# The first test version, 0.1.0-rc.1 - 25 December 2026

- **Decided by the owner on 25 December 2026**: publish `0.1.0-rc.1` as a public test version, and let one workflow write releases. [ADR-0008](../../architecture/decisions/0008-packaging-and-release.md#owner-approval-of-010-rc1---2026-12-25) has the scope.
- **What changed**: the version, its changelog heading and `release-notes/0.1.0-rc.1.md`. `release-publish.yml` publishes a signed candidate after checking it again ([how](../../operations/release.md#publish-a-signed-candidate)).
- **Rehearsed**: `release.yml` and `release-sign.yml` passed on `main` on 25 December 2026 ([result](../../operations/release.md#current-candidate-review)). This is the hosted proof that the entry "A tag can now lead to a signed candidate" below still missed.
- **Not proven yet**: `release-publish.yml` has not run. It cannot be tried before a signed tag exists, but it runs from `main`, so a fault in it does not cost the version.
- **Still open for `0.1.0`**: use by hand in Warp, Windows Terminal, a Linux desktop and with a screen reader, the trademark check, a test report through `SECURITY.md`, the immutable releases setting, and the owner's approval of that version.
- **Verification**: recorded in the pull request.
