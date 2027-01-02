# Release

This document defines the release process and labels rehearsal evidence
separately. What has been published is on the
[releases page](https://github.com/tkomane/ignatius/releases). No artefact may be
described as signed, notarised or published until a real release proves it.
[How Ignatius is built, tested and released](pipeline.md) is the short version, with
pictures. This one is for whoever makes a release.

## Publishing options

The repository is public source at `tkomane/ignatius` since 2026-09-11. These are
the routes in increasing order of commitment. Each row assumes the ones above it.

| Option | Effort | Ongoing cost | Reversible | Reaches | Needs first |
| --- | --- | --- | --- | --- | --- |
| **A. Stay local** | None | None | Fully | You | Nothing |
| **B. Private GitHub remote** | Minutes | None | Fully | You, and anyone you invite | A repository |
| **C. Public source, no artefacts** | Minutes | Issues arrive | Awkward: forks and clones persist | Anyone who builds it | Green CI on all three platforms |
| **D. Tagged releases with binaries and checksums** | Hours | Every release, plus platform bug reports | Artefacts can be deleted, but people have them | Anyone who downloads | C, plus a signing decision |
| **E. crates.io** | Under an hour | Versions are permanent and cannot be unpublished, only yanked | **No.** A published version is forever | Rust users, `cargo install` | D, plus a stable public API or a binary-only crate |
| **F. Homebrew tap and Scoop** | Half a day each | A manifest update per release, forever | Yes: delete the tap | macOS and Windows users who expect a package manager | D, and a release cadence you can sustain |
| **G. Homebrew core and Winget** | Days, plus review | Their standards, their timelines | Hard | Everyone | F, plus a user base that justifies it |

**Current distribution is C (public source), and D for test versions only,**
the newest `0.1.0-rc.6` since 2 January 2027
([release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.6),
[approval](../architecture/decisions/0008-packaging-and-release.md#owner-approval-of-010-rc6---2027-01-02)).
[Current verification status](../status.md)

The [compatibility matrix](../support/compatibility.md#release-target-matrix)
records archive and runtime checks and remaining native hand use. Distribution
requires the approved signing and provenance identities, canonical release
evidence, independently verified sidecars and owner authorization for the exact
release. [ADR-0008](../architecture/decisions/0008-packaging-and-release.md#live-release-gates)

## Current candidate review

**Published on 2 January 2027** at 14:28 SAST: the tag `v0.1.0-rc.6` on
`ba46ed754015922a0d07f9a6b6d5076a5211597f` built `ci/53292598126-1`, which became the
pre-release `0.1.0-rc.6` with 23 files. It replaces `0.1.0-rc.5`, and GitHub locks its
files and its tag. The same commit was rehearsed first, build and signing.
[Rehearsal](https://github.com/tkomane/ignatius/actions/runs/53286602854),
[signing rehearsal](https://github.com/tkomane/ignatius/actions/runs/53292288745),
[macOS tests](https://github.com/tkomane/ignatius/actions/runs/53286604828),
[build](https://github.com/tkomane/ignatius/actions/runs/53292598126),
[signing](https://github.com/tkomane/ignatius/actions/runs/53296800145),
[check without publishing](https://github.com/tkomane/ignatius/actions/runs/53296985944),
[publishing](https://github.com/tkomane/ignatius/actions/runs/53297293185),
[release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.6) and
[retained evidence](../../release-evidence/runs/0.1.0-rc.6/53292598126-1/release-record.json).

| Target | Published archive SHA-256 |
| --- | --- |
| `aarch64-apple-darwin` | `3afe3fd53b9dc195e1af055d878ad50fcf609b1798277395eb8c06a01f90e01f` |
| `x86_64-pc-windows-msvc` | `af1abcd1355939778091ba296c2540285b50305c43ccb779616949c8edf22cb2` |
| `x86_64-unknown-linux-gnu` | `7a0d7debc56b7b59625ced084bb4fdc70e5bc2c6a23943f894012d25ff2df4ef` |

### Fifth test version - 30 December 2026

**Published on 30 December 2026** at 12:43 SAST: the tag `v0.1.0-rc.5` on
`427821cfcbc217e74593d488513139a16badc575` built `ci/52703208050-1`, which became the
pre-release `0.1.0-rc.5` with 23 files. It replaces `0.1.0-rc.3`, and GitHub locks its
files and its tag. The same commit was rehearsed first, build and signing.
[Rehearsal](https://github.com/tkomane/ignatius/actions/runs/52696298723),
[signing rehearsal](https://github.com/tkomane/ignatius/actions/runs/52702692538),
[macOS tests](https://github.com/tkomane/ignatius/actions/runs/52696300889),
[build](https://github.com/tkomane/ignatius/actions/runs/52703208050),
[signing](https://github.com/tkomane/ignatius/actions/runs/52732692588),
[check without publishing](https://github.com/tkomane/ignatius/actions/runs/52732966770),
[publishing](https://github.com/tkomane/ignatius/actions/runs/52733201035),
[release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.5) and
[retained evidence](../../release-evidence/runs/0.1.0-rc.5/52703208050-1/release-record.json).

| Target | Published archive SHA-256 |
| --- | --- |
| `aarch64-apple-darwin` | `e94a05a9a05bbc3065afba58cd1a1ed9fd6df891e882aa29a11aa18b3f03836c` |
| `x86_64-pc-windows-msvc` | `74b6c23d94e06b9b9ed7c0e8ea1bfb8ebdb7d8e07789fbb34e134a5cf54067e6` |
| `x86_64-unknown-linux-gnu` | `65e7ea65a74cfc2fe11c0928e2a05a45c7532e4cd56161071b57cf85daf92144` |

### Skipped fourth test version - 29 December 2026

**Tagged on 29 December 2026, skipped and never to be published:** `0.1.0-rc.4`, the tag
`v0.1.0-rc.4` on `c7b42572167197327340f60ccef2d2828dcd1d89`. After the tag a fault was found:
`seed --insert` failed on a table whose whole primary key is a foreign key of several columns,
which `0.1.0-rc.3` filled. The owner
[chose to go to `0.1.0-rc.5`](../architecture/decisions/0008-packaging-and-release.md#010-rc4-is-skipped---2026-12-29).
Do not sign or publish its candidate `ci/52584728016-1`. The tag cannot be moved or deleted,
and has no release. The repeat builds had matched. GitHub lost a macOS machine in the first
attempt; **Re-run failed jobs** completed the same candidate.
[Build](https://github.com/tkomane/ignatius/actions/runs/52584728016)

### Third test version - 28 December 2026

**Published on 28 December 2026** at 21:36 SAST: the tag `v0.1.0-rc.3` on
`cb2a5a098e6b5bc86257cd650dc14f70cf02d014` built `ci/52360323229-1`, which became the
pre-release `0.1.0-rc.3` with 23 files. It replaces `0.1.0-rc.2`, and is the first whose
files and tag GitHub locks. The same commit was rehearsed on `main` first, build and signing.
[Rehearsal](https://github.com/tkomane/ignatius/actions/runs/52333027171),
[signing rehearsal](https://github.com/tkomane/ignatius/actions/runs/52356015087),
[macOS tests](https://github.com/tkomane/ignatius/actions/runs/52333031187),
[build](https://github.com/tkomane/ignatius/actions/runs/52360323229),
[signing](https://github.com/tkomane/ignatius/actions/runs/52369497777),
[check without publishing](https://github.com/tkomane/ignatius/actions/runs/52369808909),
[publishing](https://github.com/tkomane/ignatius/actions/runs/52369986756),
[release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.3) and
[retained evidence](../../release-evidence/runs/0.1.0-rc.3/52360323229-1/release-record.json).

| Target | Published archive SHA-256 |
| --- | --- |
| `aarch64-apple-darwin` | `fb2c3a7e50df52fa3c617fb30261b5698f8ba68b7a256630fb44c035d4bfa5fe` |
| `x86_64-pc-windows-msvc` | `e6522b24c5c076d99432845b03f802aa1fd61908fa1a2b92b666f3f640d246ab` |
| `x86_64-unknown-linux-gnu` | `385688abe38030707ef8072585bc25e061c85940ffa27aeb29e3113748066028` |

### Second test version - 27 December 2026

**Published on 27 December 2026** at 23:57 SAST: the tag `v0.1.0-rc.2` on
`e002ecac99e4e590500cd4e81b912f8b77e47af6` built `ci/52169787512-1`, which became the
pre-release `0.1.0-rc.2` with 23 files. It replaces `0.1.0-rc.1`. The same commit was
rehearsed on `main` first, build and signing.
[Rehearsal](https://github.com/tkomane/ignatius/actions/runs/52157124258),
[signing rehearsal](https://github.com/tkomane/ignatius/actions/runs/52163355237),
[macOS tests](https://github.com/tkomane/ignatius/actions/runs/52157122079),
[build](https://github.com/tkomane/ignatius/actions/runs/52169787512),
[signing](https://github.com/tkomane/ignatius/actions/runs/52176593485),
[check without publishing](https://github.com/tkomane/ignatius/actions/runs/52176729621),
[publishing](https://github.com/tkomane/ignatius/actions/runs/52177363125),
[release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.2) and
[retained evidence](../../release-evidence/runs/0.1.0-rc.2/52169787512-1/release-record.json).

| Target | Published archive SHA-256 |
| --- | --- |
| `aarch64-apple-darwin` | `f47990ffa09efd4b54bb143d71f107fb75e2f60af6dccd87b54a3c6c14724f83` |
| `x86_64-pc-windows-msvc` | `a793ee23be5fc29ea676ceaeceeda84b646e108dabbaefdee450a6383533f0e7` |
| `x86_64-unknown-linux-gnu` | `798c8102d8aee09ddf8f77deca57c31978050270267e86253a1e5ad76e9210e8` |

### First test version - 25 December 2026

**Rehearsed on 25 December 2026** from `main` at
`5ad43661692a3b043777b6d41e8260274034bf13` as `ci/51708776655-1`. All three archives
were built, and their repeat builds matched byte for byte. The installation and
rollback checks passed on each target. GitHub gave one macOS job no machine;
**Re-run failed jobs** completed the same candidate.
[Rehearsal](https://github.com/tkomane/ignatius/actions/runs/51708776655)

The same day `release-sign.yml` ran for the first time. It signed the three
archives, attested their provenance and verified both.
[Signing rehearsal](https://github.com/tkomane/ignatius/actions/runs/51713788824)

| Target | Rehearsed archive SHA-256 |
| --- | --- |
| `aarch64-apple-darwin` | `f788502db82e1e673a2c041c242ff50835161678e98131e0b006241adcdd81a0` |
| `x86_64-pc-windows-msvc` | `77bf1fef9e43df1587a127fb9714f5b38cf124c23b5b0bbb45830c4a8406096a` |
| `x86_64-unknown-linux-gnu` | `59ce867e9b6d28b30ee01f5529608556675d1b2cc0372e487d44f5269087dcdf` |

Those archives name `main` as their signer and were never published.

**Published the same day:** the tag `v0.1.0-rc.1` on
`ca5335db5b5a0efbe50e15cf57ec0bfaf5682165` built `ci/51764200261-1`, which became the
pre-release `0.1.0-rc.1` with 23 files.
[Build](https://github.com/tkomane/ignatius/actions/runs/51764200261),
[signing](https://github.com/tkomane/ignatius/actions/runs/51768536406),
[check without publishing](https://github.com/tkomane/ignatius/actions/runs/51768700495),
[publishing](https://github.com/tkomane/ignatius/actions/runs/51768875397),
[release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.1) and
[retained evidence](../../release-evidence/runs/0.1.0-rc.1/51764200261-1/release-record.json).

| Target | Published archive SHA-256 |
| --- | --- |
| `aarch64-apple-darwin` | `391eeff21b721e9da40b45f36989850a6fb4917016c08ce971c90804bafed3ca` |
| `x86_64-pc-windows-msvc` | `05cc0f955d5cfef98d84f380171c55ecf3b56ca608b4301d730175ef1cf3d69a` |
| `x86_64-unknown-linux-gnu` | `35430ad7d01ca86157a5213dfceb4e7d951e441f88205e01fb6887f820cdcd3c` |

### Earlier candidate - 20 November 2026

This candidate is out of date. `main` has since changed the TLS provider, which
adds C code to each binary, and much else.

Version `0.1.0` was rehearsed on 20 November 2026 from source
`5e5712a25e75f08b02df7525b283d7a81ac355c9` as `ci/44721590021-1`.
The run-scoped Actions aggregate is `release-candidate-aggregate-44721590021-1`,
artifact `14622777105`, scheduled to expire on 27 November 2026 at 12:57:04 SAST.
Its retained `release-manifest.json` has SHA-256
`a7321380ea073b09abd324319f8ca616d7467e6be01f607a704aeac794245908`.
[Rehearsal](https://github.com/tkomane/ignatius/actions/runs/44721590021) and
[aggregate](https://github.com/tkomane/ignatius/actions/runs/44721590021/artifacts/14622777105).

| Target | Archive bytes | Archive SHA-256 |
| --- | ---: | --- |
| `aarch64-apple-darwin` | 5,875,883 | `368bfa594f01567c1daa63ab464f83a2f55ef4d311f94d76157124026a641e2f` |
| `x86_64-pc-windows-msvc` | 6,375,329 | `538ae8f89471ea4231019c3bbbe28e25050cd3a685e5a87838ea8fd82599980b` |
| `x86_64-unknown-linux-gnu` | 6,460,605 | `9bc4abb322c1706d5d866ce9c7609080f54e19986d941dca974e68e65d6b5ad2` |

The source includes the structured Cell Detail inspector and guarded edits,
the local query-plan history, and read-only fleet drift and health comparison.
Cell Detail validates the original PostgreSQL result column before a reviewed
write. This revision displays the confirmed cancellation for the current query
after PostgreSQL replies with SQLSTATE `57014`.
[Changelog at the rehearsed source](https://github.com/tkomane/ignatius/blob/5e5712a25e75f08b02df7525b283d7a81ac355c9/CHANGELOG.md#unreleased)
and [cancellation change](https://github.com/tkomane/ignatius/pull/118).

All 15 packaging jobs passed. Independent checks verified the 12-file scope,
three archives, inventory and runtime bindings, and 33 packaged smoke checks.
All three repeat-build pairs matched byte for byte. The two Windows builds
used isolated build outputs on one runner.
[Repeat-build comparison](https://github.com/tkomane/ignatius/actions/runs/44721590021/job/136248887017)

Each extracted archive passed read-only `verify-full` against a disposable
server, refused a bad certificate name, and passed scoped log-privacy checks.
All three replaced the exact earlier `61425c3` executable and rolled back to it
with configuration, saved SQL and history intact. The Linux archive requires
`GLIBC_2.39`. Exact macOS and Linux archives passed two consecutive cancellations
and same-session recovery. The hosted Warp source renderer and Windows Terminal
passed the live query and terminal-restoration journeys.
[Exact target matrix](../support/compatibility.md#release-target-matrix) and
[runtime evidence](verification.md#cancellation-fix-candidate---20-november-2026).

For review, verify the exact archive files before first start and use the
same-path rollback checks with isolated state. The independent cryptographic
checks need the approved signer and builder identities and trust sidecars.
[Manifest verifier](#verification-rules), [installation and first start](#platform-installation-and-first-start),
[configuration preservation and rollback](#configuration-data-preservation-and-rollback),
[independent verification commands](#independent-cryptographic-verification).

**Never published.** Readiness failed with exit 1 and eight issues: an untagged
detached record, incomplete canonical evidence, a state that cannot be published, and no
verified signature and provenance. The published test versions were built from newer
source.

### Owner release decision checklist (ADR-0008)

1. **Candidate source and tag.** Give the version one `CHANGELOG.md` heading
   that is exactly `## [<product_version>]`, with the date on a line below it.
   The release record looks that heading up. Rehearse the exact commit on
   `main` first, both `release.yml` and `release-sign.yml`: a ruleset forbids
   moving or deleting a `v*` tag, and a tagged release is signed by the
   workflow file at the tag, so a fault found after tagging costs the version
   number. Obtain owner approval for the exact tag and clean commit before
   tagging. Pushing the approved tag triggers the non-publishing candidate
   build, which stops at once when the tag does not match `Cargo.toml`, `main`
   or the changelog. Use a plain tag (`git tag v<product_version> <commit>`):
   signing compares the tag with the commit.

   A rehearsal on `main` cannot prove the tag's own signing identity. Releasing
   a prerelease version such as `0.1.0-rc.1` through every step first proves it
   without risking `0.1.0`.
2. **Signing and provenance identities (configured 2026-12-22).** Under the
   owner-delegated ADR-0008 trust configuration:
   - Signing workflow: `.github/workflows/release-sign.yml`
     (`workflow_dispatch`-only, non-publishing, no `contents: write`).
   - Sigstore keyless certificate identity:
     `https://github.com/tkomane/ignatius/.github/workflows/release-sign.yml@refs/tags/v<product_version>`
     for tagged releases (`@refs/heads/main` for non-publishing dry signing
     rehearsals only).
   - OIDC issuer: `https://token.actions.githubusercontent.com`.
   - SLSA v1 provenance signer workflow:
     `tkomane/ignatius/.github/workflows/release-sign.yml`
     (predicate `https://slsa.dev/provenance/v1`).
   - Lifecycle, rotation, expiry, revocation and outage policies are recorded
     in [ADR-0008](../architecture/decisions/0008-packaging-and-release.md#owner-delegated-trust-configuration---2026-12-22).
3. **Canonical evidence and retention (configured 2026-12-22).** Lightweight
   metadata and trust sidecars (`release-record.json`, `release-manifest.json`,
   `SHA256SUMS`, `*.cdx.json`, `*.sigstore.json`, `*.intoto.jsonl`,
   `trust-verification-summary.json`, `runtime/*.json`) are promoted into
   git under `release-evidence/runs/<product_version>/<run_id>-<attempt>/`.
   Binary archives remain permanently hosted on the immutable GitHub Release
   for `v<product_version>`. An archive holds only the binary, so attach
   `LICENSE`, `THIRD_PARTY_NOTICES.md` and `THIRD_PARTY_LICENSES.txt` beside
   them: the licences of the included code ask for their notices to travel
   with it. The workflow artifacts are the only copy until then, and expire
   after 7 days (candidate) and 30 days (trust bundle).
4. **Sign, attest and verify.** Dispatch `.github/workflows/release-sign.yml`
   on the ref whose identity the signature must carry. For a release that is
   the tag, and the candidate must be the tag's own `release.yml` run:

   ~~~sh
   gh workflow run release-sign.yml --ref v<product_version> \
     -f candidate_run=RUN_ID -f candidate_attempt=ATTEMPT \
     -f source_revision=FULL_SOURCE_REVISION
   ~~~

   `ATTEMPT` is the last number in the name of the retained aggregate
   artifact. For a rehearsal use `--ref main` and a run dispatched on `main`;
   its signature names `main` and is never promoted. `main` may have moved on since that
   run: `source_revision` stays the commit that was built. Signing writes to a public
   transparency log, so a rehearsal needs the owner's yes as well. The workflow
   has three jobs:
   - The first can only read. It runs `manifest verify` and `sbom candidate bind`,
     checks the reproducibility receipt, and hands on the SHA-256 of each file.
   - The second can sign and runs no code of the project. It refuses a file with
     another SHA-256, signs with `cosign sign-blob`, attests with
     `actions/attest-build-provenance`, verifies with `cosign verify-blob` and
     `gh attestation verify`, and keeps the trust bundle artifact.
   - The third can only read. It runs `xtask release trust verify` on the trust
     bundle. If it fails, the bundle is there but cannot be published.

   [Verifier commands](#independent-cryptographic-verification)
5. **Remaining platform and governance closures.** Complete human hand use in
   installed Warp (`macOS`), Windows 11 Terminal (`001 T051`), Linux desktop
   (`001 T052`), and human VoiceOver/NVDA auditory review (`007 T032`/`T033`),
   plus registrar/trademark legal clearance and live `SECURITY.md` submission
   receipt testing.
6. **Readiness and publication.** Validate the aggregate with
   `cargo --locked xtask release validate <record-path>`, then
   [promote the signed candidate](#promote-a-signed-candidate) and run
   `cargo --locked xtask release check <record-path>` for readiness. Present
   the evidence and open blockers to the owner. Publication requires
   separate owner approval for the exact product version, source
   revision, target set and distribution destination. If approved, record the
   controlled `authorization_reference` in ADR-0008 and
   [publish the signed candidate](#publish-a-signed-candidate). Publish only within
   the approved scope. A test version may come before the hand checks of step 5
   when the owner says so, because they are done with it. A stable version may not.

## Candidate review - 20 November 2026

The earlier review used `61425c34097020ecec3ffead0bec7d4251680814` and build
`ci/44681770913-1`. That separate archive set supplies the retained macOS PTY,
Linux xterm and Windows console interaction measurements and the earlier
structured-cell evidence. It predates the cancellation status correction.
[Earlier review](https://github.com/tkomane/ignatius/pull/115),
[earlier rehearsal](https://github.com/tkomane/ignatius/actions/runs/44681770913), and
[interaction measurements](verification.md#archived-release-interaction-timings).

## Release identity

Six facts, none derived from another:

| Fact | Source |
| --- | --- |
| Product version | `Cargo.toml`, and nothing else |
| Source revision | `git rev-parse HEAD`, captured by `build.rs` |
| Working tree state | clean or modified, captured by `build.rs` |
| Build identity | `IGNATIUS_BUILD_IDENTITY`, set by CI, `local` otherwise |
| Target triple | cargo's `TARGET` |
| Artefact checksum | Computed at packaging time |

`ignatius version --verbose` prints them separately. A rebuild of the same source
produces the same product version: the version is never inferred from a date, a
branch, or a CI run number.

## Candidate archive and checksum contract

This section defines the identity and integrity fields candidate tooling must
produce. The local commands below do not build, sign, upload or publish an
archive.

### Archive names and target identity

Every distributable archive or binary uses this basename shape:

```text
ignatius-<product_version>-<target><format_suffix>
```

For example:

```text
ignatius-0.1.0-preview.1-aarch64-apple-darwin.tar.gz
ignatius-0.1.0-preview.1-x86_64-pc-windows-msvc.zip
```

`<product_version>` comes from `Cargo.toml`. `<target>` is the exact Rust
target triple recorded by the build, including architecture, operating system
and environment where present. It is not shortened to a platform label and it
must not be inferred from the machine performing verification. `<format>` is
the actual archive or binary format recorded in the release record; the exact
format-to-suffix mapping is defined immediately below.

Names are canonical portable basenames: they start with an ASCII letter or
digit and contain only ASCII letters, digits, dots, underscores, hyphens and a
plus sign when that plus sign is the SemVer build-metadata separator. They
contain no adjacent dots, path separators or spaces, and duplicate names are
not allowed in one candidate. The target row, artefact name and build target
must agree. A supported platform without a built artefact is recorded as
`blocked` with a reason rather than represented by another platform's archive.

The product-version token is copied byte-for-byte from Cargo.toml and uses the
release schema's semantic-version grammar: numeric major, minor and patch with
optional ASCII alphanumeric, hyphen and dot prerelease/build identifiers, with
`+` separating build metadata. No escaping, normalisation or date suffix is
allowed. The target token uses only
ASCII letters, digits, hyphens, underscores and periods, begins with an
alphanumeric character, and contains no path separator, whitespace or `..`.
The format mapping is exact: `tar.gz` ends in `.tar.gz`, `zip` ends in `.zip`,
and `binary` has no suffix. The suffix is never selected from the host
operating system.

The set of artefacts must equal the set of target rows whose coverage is
`covered`, with exactly one artefact for each target. Rows marked `blocked` or
`out-of-scope` have no artefact entry and retain a non-empty reason.
Before a record can be `ready` or `published`, its target rows must include
every supported target in the release matrix. A target may be covered by an
artefact or explicitly blocked/out-of-scope with its reason; an omitted target
is a readiness failure, not an implicit skip.

### Structured manifest and checksum list

The candidate evidence directory contains two related files:

- `release-manifest.json` is UTF-8 JSON with `schema_version`,
  `product_version`, `source_revision`, `build_identity` and an `artefacts`
  array. Each array item has `name`, `target`, `format`, `size_bytes`,
  `checksum_algorithm` and `checksum`. The array is sorted by exact target
  triple, then exact basename. The identity fields must match the release
  record; no extra or duplicate artefact is permitted.
- `SHA256SUMS` is a UTF-8 text file with one line per artefact in the same
  basename order. Each line has exactly 64 lower-case hexadecimal characters,
  two spaces and the exact archive basename:

```text
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  ignatius-0.1.0-preview.1-aarch64-apple-darwin.tar.gz
```

The two files must cover exactly the same artefacts, once each. The manifest
files are evidence, not distributable artefacts, and are excluded from their
own checksum list. A parser rejects malformed JSON, non-canonical ordering,
unknown fields, missing entries, extra entries, duplicate names or duplicate
targets rather than guessing.

The canonical serialization is UTF-8 without a BOM, one final LF, no blank
lines, no trailing spaces and no insignificant JSON whitespace. Object keys
are sorted lexicographically at every level, integers use base-10 notation
without leading zeroes, and artefact arrays use target-triple then basename
order. Neither release-manifest.json nor SHA256SUMS is an artefact or may
appear as a line in SHA256SUMS. The manifest set must also equal the covered
target-row set; blocked and out-of-scope rows are excluded.

The corresponding release-record fields are `name`, `target`, `size_bytes`,
`checksum_algorithm`, `checksum_status`, `checksum`, `source_revision` and
`build_identity`. A `present` checksum must be a lower-case 64-character
SHA-256 digest. `missing` and `mismatch` are explicit blocked states; a
missing or mismatched digest is never replaced silently by a new manifest
entry. The manifest, release record and evidence bundle must all name the same
basename, target, product version, source revision and build identity.

### Verification rules

Recompute the digest from the downloaded bytes before extraction, then compare
it with both `SHA256SUMS` and the structured manifest. Also compare the byte
count with `size_bytes`. Verification fails closed when the archive is absent,
empty, renamed, listed more than once, represented by a non-SHA-256 digest, has
an extra or missing manifest entry, or produces a digest or size that does not
match the exact archive bytes and basename.

The digest and byte count prove properties of the exact bytes and basename
only. A separate metadata comparison must bind product version, target, source
revision and build identity across the manifest, release record and evidence
bundle. The platform commands below are hash and size primitives. `manifest verify`,
further below, compares their values, rejects missing or extra entries, and exits
non-zero when any comparison fails.

The platform-native commands are:

```bash
# macOS
shasum -a 256 -- "<archive>"
wc -c < "<archive>"

# Linux
sha256sum -- "<archive>"
wc -c -- "<archive>"
```

```powershell
# Windows PowerShell 7
$ErrorActionPreference = 'Stop'
$artifact = "<archive>"
(Get-FileHash -Algorithm SHA256 -LiteralPath $artifact).Hash.ToLowerInvariant()
(Get-Item -LiteralPath $artifact).Length
```

A passing checksum proves integrity of the bytes only; it does not prove
signing, provenance, publication or platform hand verification. The
non-publishing sidecar commands are:

~~~text
cargo --locked xtask release manifest generate \
  --record PATH --artefact-dir PATH --output-dir PATH
cargo --locked xtask release manifest verify \
  --record PATH --artefact-dir PATH \
  --manifest PATH --checksums PATH
~~~

`manifest generate` reads only the exact artefacts named by the one-record
catalogue, hashes their bytes and writes canonical `release-manifest.json` and
`SHA256SUMS` files into a new output directory without overwriting existing
evidence. The pair becomes visible together. `manifest verify` must
pass before `cargo --locked xtask release check PATH` is accepted for a candidate: it
re-reads the exact archive bytes, size, filename, target, source revision,
build identity and both sidecars, and fails closed before extraction. The
record check remains the metadata, evidence and publication-readiness gate; it
does not imply byte verification by itself.

The verifier also refuses a symlinked archive, manifest or checksum sidecar
before opening it. The archive boundary is therefore an ordinary-file check as
well as a digest check; a symlink cannot redirect byte verification to a
different file.

The `--output-dir` path must not already exist; this prevents a rerun from
silently replacing an evidence pair. The check uses symlink metadata, so a
dangling symlink at that path is also rejected rather than replaced, and a
symlinked parent is rejected before any evidence is written.

The candidate record written by `release generate` follows the same
non-overwriting boundary: its output parent must already exist and must not be
a symlink. This prevents a record path from redirecting writes outside the
intended staging root. Release validation and manifest operations also refuse a
symlinked catalogue input rather than following it as if it were the ordinary
release record.

The `--artefact-size` value passed to `release generate` is a declared
expectation until `manifest generate` re-reads the exact file and confirms it.
`cargo --locked xtask release generate` records a checksum as `present` only when
`--artefact-path` was supplied and the exact bytes were hashed. A caller-supplied
`--checksum` without that path is rejected. T013 now provides the separate
non-publishing `.github/workflows/release.yml` rehearsal: it builds one
target-specific archive per matrix row with the repository-owned deterministic
archive helper, generates and verifies these sidecars,
stages only the archive, record and verified sidecars under an exact upload
root, checks that root with `cargo --locked xtask release evidence-scope`, and retains it
as a run-scoped workflow artifact. The hardened workflow first freezes one
source revision and runs release-note validation, the locked all-features
workspace dependency audit, a full-history secret scan and the complete Linux
verifier before retaining any target bundle. Each matrix job emits a per-target
record with one shared run-attempt build identity. A final job downloads the
three bundles, rechecks each five-file scope, verifies each archive and
inventory against its manifest, and uses
`cargo --locked xtask release aggregate` to create a canonical three-target
record. It then generates and verifies one combined manifest, collects one
runtime sidecar per target, scans each retained target bundle and the final
package, and retains only the exact
three archives, aggregate record, combined manifest, checksum list, three
runtime sidecars and three CycloneDX inventories. Missing, duplicate,
unsupported or identity-mismatched inputs fail closed. Earlier rehearsals and
their retained file sets are recorded below. The readiness assertion and byte
reproducibility evidence remain part of the rehearsal.

The source job names the candidate once, from its run ID and attempt, and every
later job uses that name. GitHub cancels a macOS job that waited 15 minutes
without a machine, about three in ten during December 2026. The runtime check on Apple
silicon can still meet that. Such a job produced
nothing, so **Re-run failed jobs** (`gh run rerun RUN_ID --failed`) completes the
same candidate, as often as needed. Use it for a job that failed on its own
runner too: that job retained nothing either.

A target that already retained its bundle refuses to build again under the same
name, so one candidate never has two sets of bytes for a target. For a new
candidate use **Re-run all jobs** or a fresh dispatch.

### Where the Apple silicon archive is built

The archive for Apple silicon and both its repeat builds are made on an Intel Mac,
`macos-26-intel`, because GitHub is short of Apple silicon ones. `rustc` and Apple's linker
make the same kind of program there. Two things follow:

- The build machine cannot start the program. The runtime job does that on Apple silicon:
  it checks the version, source, build identity, target and compiler that the program
  reports, and the installation and rollback. The aggregate accepts only the program whose
  checksum the runtime job recorded. So a release needs one Apple silicon Mac for a few
  minutes, where it needed four for up to an hour.
- The bytes are not those that an Apple silicon Mac makes, because Cargo gives the crates
  other names there. Compare repeat builds from the same kind of machine only. The
  inventory records which one it was, as `ignatius:rust:host`.

GitHub [ends Intel Macs](https://github.blog/changelog/2025-09-19-github-actions-macos-13-runner-image-is-closing-down/)
in autumn 2027. To leave them, set the three rows back to an Apple silicon label, and
the tests and documents that name `macos-26-intel` with them.

### Where the other archives are built

The GNU/Linux archive and both repeat builds run on GitHub's `ubuntu-24.04`
image. The archived binary also runs there for the install and rollback checks
to exercise the glibc 2.39 baseline.
[Runner labels](https://github.com/actions/runner-images#available-images) and
[Ubuntu libc package](https://packages.ubuntu.com/noble/libc6).

The Windows reproducibility pair uses independent clean compiler outputs on
one hosted Windows VM. It records and checks the selected native inputs around
the two builds. This controls for image revisions that ship different compiler
and linker bytes under the same version labels. The comparator still compares
both Windows archives exactly, along with the independent Linux and macOS
repeat pairs. Reproducibility across different Windows images remains open.

The archive helper refuses an existing output and a symlinked output parent. It
creates the completed archive in the destination directory and installs it
with a same-directory hard link, so a concurrent destination cannot be
silently replaced or redirected through a directory symlink.

### Windows live archive diagnostic

Use the run ID of a successful non-publishing rehearsal dispatched on `main`,
the attempt in the name of its aggregate artifact, and the full source revision
in its retained manifest.

~~~sh
gh workflow run windows-archive-runtime-diagnostic.yml --ref main \
  -f candidate_run=RUN_ID -f candidate_attempt=ATTEMPT \
  -f source_revision=FULL_SOURCE_REVISION
~~~

The diagnostic verifies the retained aggregate's archive bytes and then
extracts its Windows ZIP. The packaged client connects to a disposable native
PostgreSQL cluster over loopback using `verify-full` and a read-only session.
The check also requires a typed TLS refusal for the numeric address and
value-free client debug logging. The job logs a metadata receipt with the
binary hash, runner image, database version, result and fixture cleanup.
Windows Terminal interaction, signing and provenance verification have their
own acceptance evidence.

### Inventory and trust sidecars

The owner trust choices are Sigstore keyless signing, a CycloneDX SBOM, and
GitHub OIDC/SLSA provenance ([ADR-0008](../architecture/decisions/0008-packaging-and-release.md)).
The local commands check inventory reproducibility and sidecar binding.
The approved independent verifiers check cryptographic trust.

~~~text
cargo --locked xtask release sbom generate \
  --lockfile=PATH --out=PATH
cargo --locked xtask release sbom verify \
  --lockfile=PATH --sbom=PATH
~~~

`sbom generate` derives a CycloneDX 1.5 inventory deterministically from
`Cargo.lock`: no network, no clock, no randomness, so the same lockfile
always yields the same bytes. Its parser understands only `[[package]]`
name/version entries and refuses unknown keys, duplicates, or unclosed lists
rather than silently dropping crates. `sbom verify` regenerates and
byte-compares, naming the first differing offset. An SBOM proves which
dependencies the source resolves, not what they do.

~~~text
cargo --locked xtask release trust verify \
  --manifest-dir=DIR --bundle-dir=DIR
~~~

For every manifest artefact, `trust verify` requires a signature digest in
`<name>.sigstore.json` and a provenance document in `<name>.intoto.jsonl`.
The signature's `messageDigest` must carry the manifest SHA-256. The
provenance document must identify the SLSA v1 predicate and bind the exact
archive name and SHA-256 in one subject. See the [accepted provenance
formats](#trust-bundle-sidecar-verification).

1. Run `manifest verify` to check the actual archive bytes against
   `release-manifest.json` and `SHA256SUMS`, then run `sbom verify` and
   `trust verify`.
2. Use the independent Sigstore verifier to check each signature against the
   certificate identity approved in the release record and verify its
   transparency log evidence.
3. Use the [independent provenance verifier](#slsa-provenance-verification)
   for the approved producer. Verify the SLSA predicate, builder and source
   identity against the exact candidate.
4. Every step must pass before the candidate can meet its trust gate.

## Native dependency boundary

The generic release contract above proves candidate identity, exact archive
bytes, checksums, provider-neutral evidence states and recoverable installation
steps. It does not prove the presence, version, trust or runtime loadability of
a native database dependency.

ADR-0012 closed Feature 001a without implementation: the required Entra route
uses a bearer token as the password over the existing TLS connection and needs
no libpq dependency. The archive therefore has no libpq discovery, bundling or
fallback path to diagnose. If a real GSSAPI, Kerberos or SSPI requirement later
reopens that decision, the new feature must own library and TLS identity,
architecture and runtime closure, loader search-path trust, clean-install
behaviour and repairable missing-dependency diagnostics. Its evidence would
have to bind back to the same product version, source revision, target, build
identity and archive basename recorded here.

The generic workflow must not grow a speculative native-library check. It
packages the current `tokio-postgres` build and keeps its existing driver and
TLS failure rules unchanged.

## Platform installation and first start

This is how to check, install and start an archive from the
[releases page](https://github.com/tkomane/ignatius/releases). The notes of each
version give the short form. There is no installer, package-manager manifest or
automatic update check. What was tested on each target is in the
[compatibility matrix](../support/compatibility.md#release-target-matrix).

Select an archive by exact target triple and format. Do not choose by a broad
platform label or extract an archive for another architecture.

| Host requirement | Target triple | Archive | Local tools |
| --- | --- | --- | --- |
| Apple silicon macOS | `aarch64-apple-darwin` | `tar.gz` | `shasum`, `tar`; `jq` for structured-sidecar review |
| x86_64 Windows | `x86_64-pc-windows-msvc` | `zip` | PowerShell `Get-FileHash`, `Expand-Archive` |
| x86_64 Linux with compatible GNU libc | `x86_64-unknown-linux-gnu` | `tar.gz` | `sha256sum`, `tar`; `jq` for structured-sidecar review |

The current release matrix does not define an x86_64 macOS, Windows ARM64,
Linux ARM64 or Linux musl archive. Those hosts are outside the release claim
until a target row and evidence are added. `uname -m` is a useful architecture
check on Unix. The Windows target row requires an x64 operating system, since
an emulated process can report a different architecture. Compare the host
architecture with the exact target and runtime evidence in the release record.

Check each Unix tool with `command -v`. In PowerShell, check
`Get-Command Get-FileHash, Expand-Archive -ErrorAction Stop`. If a required
checksum or extraction tool is missing, restore it through the host's normal
setup or use a compatible host with those tools before continuing. See the
structured-manifest alternatives below if `jq` is unavailable.

### Wrong architecture or missing host runtime

A wrong-architecture binary cannot run far enough to produce an Ignatius
diagnostic, so this check belongs before first start. Do not work around a
loader failure by trying an archive from another target row.

- On Apple silicon, `uname -m` must print `arm64`. `Bad CPU type in executable`
  means the selected archive does not match the host. This release matrix has
  no Intel macOS archive.
- On Linux, `uname -m` must print `x86_64`. For an `Exec format error`, recheck
  the host and archive targets. If the verified executable exists and the
  launcher reports `No such file or directory`, check for the ELF interpreter
  named by `readelf -lW ./ignatius`. For a missing `GLIBC_` version, compare the
  error with `getconf GNU_LIBC_VERSION`. Record the loader error and use an
  x86_64 host with a compatible GNU runtime. [Linux execve errors](https://man7.org/linux/man-pages/man2/execve.2.html#ERRORS)
- On Windows, run
  `[System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture` in
  PowerShell and require `X64`. `This app can't run on your PC` or a bad-image
  error is a target mismatch unless the retained platform evidence proves a
  different prerequisite failure. This matrix has no Windows ARM64 archive.

If `ignatius version --verbose` starts, record its exact target and compiler
identity. If it does not start, record the host architecture, archive basename,
digest result and the operating system's loader message. Do not include an
environment dump, configuration file, connection URI or credential in the
support evidence.

### Verify before extraction

Keep the archive, `SHA256SUMS`, structured manifest and release record together.
Use the exact basename and target named by the record. Each example checks the
selected archive's checksum and manifest entry before extraction, so a download
for one target can use the full release-wide `SHA256SUMS` unchanged. A checksum
match establishes the integrity of the archive bytes. Signing, notarisation
and platform acceptance have separate evidence.

On macOS and Linux, set `archive_path` and `target` to the selected archive
and its exact target triple. Run the block from the sidecar directory:

```bash
(
  set -eu
  archive_path='<verified-archive>'
  target='<target-triple>'
  name="${archive_path##*/}"
  expected="$(awk -v name="$name" '
    substr($0, 65) == "  " name {
      digest = substr($0, 1, 64)
      count++
    }
    END {
      if (count != 1 || digest !~ /^[0-9a-f]+$/) exit 1
      print digest
    }
  ' SHA256SUMS)" || {
    printf 'SHA256SUMS must contain exactly one SHA-256 entry for %s\n' "$name" >&2
    exit 1
  }
  if [ "$(uname -s)" = Darwin ]; then
    checksum="$(shasum -a 256 < "$archive_path")"
  else
    checksum="$(sha256sum < "$archive_path")"
  fi
  digest="${checksum%% *}"
  if [ "$digest" != "$expected" ]; then
    printf 'SHA-256 mismatch for %s\n' "$name" >&2
    exit 1
  fi
  size="$(wc -c < "$archive_path" | tr -d '[:space:]')"
  printf 'SHA-256 verified: %s\nBytes: %s\n' "$name" "$size"
  jq -es --arg name "$name" --arg target "$target" \
    --arg digest "$digest" --argjson size "$size" '
    length == 1 and (
      [.[0].artefacts[] | select(.name == $name or .target == $target)] |
      length == 1 and .[0].name == $name and .[0].target == $target and
      .[0].checksum_algorithm == "sha256" and .[0].checksum == $digest and
      .[0].size_bytes == $size
    )
  ' release-manifest.json
)
```

On Windows, run this block in PowerShell from the sidecar directory:

```powershell
$ErrorActionPreference = 'Stop'
$archive = '<verified-archive>'
$target = 'x86_64-pc-windows-msvc'
$name = Split-Path -Leaf $archive
$lines = @(Get-Content -LiteralPath '.\SHA256SUMS' |
    Where-Object { $_.Length -gt 64 -and $_.Substring(64) -ceq "  $name" })
if ($lines.Count -ne 1 -or $lines[0] -cnotmatch '^[0-9a-f]{64}  ') {
    throw "SHA256SUMS must contain exactly one SHA-256 entry for $name"
}
$expected = $lines[0].Substring(0, 64)
$actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $archive).Hash.ToLowerInvariant()
if ($actual -cne $expected) { throw "SHA-256 mismatch for $name" }
$bytes = (Get-Item -LiteralPath $archive).Length
Write-Output "SHA-256 verified: $name"
Write-Output "Bytes: $bytes"
$manifest = Get-Content -LiteralPath '.\release-manifest.json' -Raw | ConvertFrom-Json
$entries = @($manifest.artefacts | Where-Object { $_.name -ceq $name -or $_.target -ceq $target })
if ($entries.Count -ne 1 -or $entries[0].name -cne $name -or $entries[0].target -cne $target -or
    $entries[0].checksum_algorithm -cne 'sha256' -or
    $entries[0].checksum -cne $actual -or $entries[0].size_bytes -ne $bytes) {
    throw "Manifest must contain one matching SHA-256 and byte count for $name"
}
Write-Output "Manifest verified: $name"
```

On Unix the structured manifest check succeeds when `jq` prints `true` and
exits zero. Without `jq`, use a trusted JSON reader to compare the basename,
target, SHA-256 and byte count with the one matching entry.
The repository's maintainer-level verifier is the exact
`cargo --locked xtask release manifest verify` command documented above; it additionally
rejects malformed or non-canonical sidecars, missing or extra entries and
identity mismatches. If the structured manifest check cannot be completed,
record the checksum result and stop before extraction.

### macOS and Linux

After verification, extract into a new temporary directory and confirm that the
archive contains the one expected binary at its root. The workflow creates that
shape and does not include configuration or data files:

```bash
stage="$(mktemp -d)" &&
  tar -xzf "<verified-archive>" -C "$stage" &&
  test -f "$stage/ignatius" &&
  "$stage/ignatius" version --verbose
```

For a per-user installation, keep the binary under a user-owned directory and
put that directory on `PATH`. A versioned binary or directory is preferable to
overwriting the previous one. The repository's `cargo --locked xtask install` command
builds from a source checkout; it is not the installer for a release archive.
For example, after the first-start check, a Unix user can keep releases
side-by-side and point a stable per-user link at the selected one.

The last line of the block below replaces what is at `~/.local/bin/ignatius`. The
unrelated tool [noormdev/ignatius](https://github.com/noormdev/ignatius) has the same
command name, and its installer can use that folder too. Look with `type -a ignatius`
first, and choose another folder if it is there.

```bash
version='<product-version>'
target='<target-triple>'
install_root="$HOME/.local/lib/ignatius/$version/$target"
mkdir -p "$install_root" "$HOME/.local/bin"
install -m 0755 "$stage/ignatius" "$install_root/ignatius"
ln -sfn "$install_root/ignatius" "$HOME/.local/bin/ignatius"
```

The install root is separate from `~/.config/ignatius` and
`~/.local/share/ignatius`, which hold user state. Add `$HOME/.local/bin` to
`PATH` if it is not already there.
On macOS, signing and notarisation are not configured by this project. Do not
turn off platform security controls as an installation step; a blocked launch
must remain an explicit release-owner or signing decision.

On Linux, the `gnu` target requires a compatible GNU libc runtime. A successful
archive extraction is not a libc or first-run test. If the binary cannot start,
retain the diagnostic and use the target-specific support boundary rather than
substituting an archive from another row.

### Windows

After verification, extract to a new version-specific directory. Do not unpack
over an existing installation while diagnosing a candidate:

```powershell
$ErrorActionPreference = 'Stop'
$versionDir = Join-Path $env:LOCALAPPDATA 'Programs\Ignatius\<product-version>\x86_64-pc-windows-msvc'
New-Item -ItemType Directory -Force -Path $versionDir | Out-Null
Expand-Archive -LiteralPath '<verified-archive>' -DestinationPath $versionDir
$binary = Join-Path $versionDir 'ignatius.exe'
if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {
    throw "archive did not contain ignatius.exe at its root"
}
& $binary version --verbose
$env:Path = "$versionDir;$env:Path"
```

The temporary `PATH` change is for the current PowerShell process only. Add a
version directory to the user PATH through the normal Windows environment
settings only after its first-start checks pass. The `Programs` install root is
separate from `%APPDATA%\ignatius` and `%LOCALAPPDATA%\ignatius`, which hold
user state. The archive is a binary-only bundle; it does not install a service,
write configuration, or move database data.

### First-start checks

Run these checks from the installed binary before opening the full-screen
client or asking a user to connect:

```text
ignatius version --verbose
ignatius doctor --json
ignatius config paths
ignatius config validate
```

The first run may have no configuration file and should report built-in
defaults. `ignatius config init` is optional and writes a starter file; it does
not create a connection, store a password or contact a server. That file counts
as an existing configuration, so leave it absent in the isolated directory
when rehearsing the automatic Studio Preference Tuner. Use `ignatius setup`
to reopen the tuner with an existing configuration.
[First-run preferences and offline fonts](../support/compatibility.md#first-run-preferences-and-offline-fonts)

If a database check is needed, use a target with no password in the command text:

```text
ignatius connect --check "postgres://user@host:5432/database"
```

Supply credentials through the supported password-file, environment or prompt
routes, not by placing them in an archive command or shell history. Record the
binary's verbose identity and the exact target row used in the installation
evidence. Do not record a successful first start as platform hand evidence until
the binary has actually been opened on that platform.

Before accepting a candidate, repeat one synthetic statement with
`IGNATIUS_LOG=debug` and isolated configuration/data directories. The new log
bytes must contain the internal job id and statement character count, and must
not contain the statement sentinel, its result value, a credential marker or a
dependency trace target such as `tokio_postgres`. Use only the disposable local
database for this check. Any SQL or result value in the log rejects the candidate
even when installation and connection checks pass.

## Configuration, data preservation and rollback

An archive upgrade replaces a binary, not the user's configuration or local
state. Before changing the active binary, run `ignatius config paths` and copy
the exact configuration and data directories it reports to a protected,
user-controlled backup location. Treat the backup as sensitive: statement
history contains SQL text even though credentials are filtered heuristically,
and logs or saved queries may contain environment-specific information.

The paths are normally:

| Content | Unix default | Windows default |
| --- | --- | --- |
| Configuration and saved queries | `~/.config/ignatius` | `%APPDATA%\ignatius` |
| Data, history and logs | `~/.local/share/ignatius` | `%LOCALAPPDATA%\ignatius` |

`IGNATIUS_CONFIG_DIR`, `IGNATIUS_DATA_DIR` and the Unix XDG variables can
override these locations. Never back up only the defaults when
`ignatius config paths` reports an override.

### Side-by-side upgrade

1. Close running Ignatius processes and preserve the currently working binary
   and its verbose identity. Do not overwrite it yet.
2. Back up the configuration and data paths, including saved queries, history,
   logs and any migration backups that already exist. On Unix, preserve file
   permissions; on Windows, keep the backup in a location accessible only to
   the intended user.
3. Verify the new archive and extract it into a new version-specific location
   using the installation procedure above.
4. Run `version --verbose`, `doctor --json`, `config validate` and a non-secret
   `connect --check` from the new binary. Keep the old binary available until
   these checks and the required platform evidence pass.
5. If the new binary reports an older configuration schema, run
   `config migrate --dry-run` first. Review the named steps, then run
   `config migrate` only after the backup exists. A real migration creates a
   timestamped backup beside `config.toml`; a dry run writes nothing.
6. Switch the PATH entry or per-user launcher to the new version only after
   the checks pass. Do not delete the old binary or backup as part of the
   upgrade.

Configuration writes are atomic. A crash during a write leaves the previous
file intact, and a migration refuses to proceed when the file is invalid or is
from a newer schema than the binary understands. A missing configuration file
is valid and uses defaults. There is no result cache to migrate; result rows
are kept in memory unless the user explicitly exports them.

### Failed upgrade repair

If the new binary fails to start, reports a configuration error or fails its
non-secret connection check, keep the new version directory and diagnostics for
the evidence record. Switch the PATH or launcher back to the old binary. Do not
delete or edit the only copy of the configuration or data directory while
diagnosing the failure. If a migration already ran, restore the timestamped
pre-migration configuration backup before starting the older binary. If local
state is implicated, restore the separately backed-up data directory only
after first moving the failed state aside so it remains recoverable.

For a syntax or validation error with no known-good backup, run
`ignatius config paths`, copy the file aside, and use `config validate` to guide
the repair. Starting with defaults is a last-resort recovery path, not an
upgrade step. Do not use `config init --force` until the existing file has been
copied somewhere safe.

### Rollback

Rollback means returning both the binary and the configuration schema to the
last known-good pair:

1. Stop the new binary and keep its version directory and logs.
2. Restore the previous PATH entry or launcher without overwriting the new
   binary.
3. If configuration was migrated, move the current `config.toml` aside and
   restore the matching timestamped migration backup or external backup.
4. Restore data only if the old binary cannot read the current state; keep the
   current data under a dated recovery name rather than deleting it.
5. Run the old binary's `version --verbose`, `config validate` and
   `connect --check`, then record the rollback reason and the exact identities.

If the old binary reports that the configuration schema is newer, the binary
and configuration pair do not match; restore the older configuration backup or
use a newer binary. Never make a downgrade appear successful by silently
discarding a schema or state file. A rollback rehearsal is not complete until
the prior binary starts, the configuration validates and the recovery outcome
is recorded for the platform.

### Uninstallation and clean state removal

To completely remove Ignatius or clean up local state:

1. **Binary and staged releases**:
   - macOS and Linux: remove `$HOME/.local/bin/ignatius` and any staged version
     directories under `$HOME/.local/lib/ignatius`.
   - Windows: remove `%LOCALAPPDATA%\Programs\Ignatius` and remove the binary
     directory from the user `PATH` environment variable.
2. **Configuration**:
   - macOS and Linux: remove `$XDG_CONFIG_HOME/ignatius` (defaults to
     `~/.config/ignatius`).
   - Windows: remove `%APPDATA%\ignatius`.
3. **Local query history and state**:
   - Query history can be cleared while keeping the tool installed by running
     `ignatius history clear --yes`.
   - To remove all local data, query history, and logs entirely, remove
     `$XDG_DATA_HOME/ignatius` (defaults to `~/.local/share/ignatius`) on macOS/Linux
     and `%LOCALAPPDATA%\ignatius` on Windows.

## Non-publishing workflow dry run and authorization gate

The local dry run on 2026-08-31 exercised the implemented packaging path for
`aarch64-apple-darwin` at source revision
`f84afda2eb6b332c2b9659ef5b83671fbbdc4f74`, explicitly labelled modified. A
locked release build with identity `local-rehearsal-2026-08-31` produced the
root-only archive `ignatius-0.1.0-aarch64-apple-darwin.tar.gz`, 3,010,634 bytes,
with SHA-256
`c7ba67b568ea803d9f6f7d8e1de802e25cdf539d1377618c76825d1683aa380d`.
The repository validator accepted the blocked record, generated and verified
the one-artefact manifest and checksum list, and accepted the exact four-file
upload scope. Repeating the archive helper with the same binary and inputs
produced identical bytes.

The archive extracted to one root binary. Its identity, configuration paths
and configuration validation passed; `doctor --json` reported seven checks OK,
three expected skips and no failures. The network-disabled, digest-pinned
Gitleaks v8.30.0 container scanned only the checked upload root and reported no
leaks. These are local macOS and Docker results, not hosted workflow or
cross-platform installation evidence. The temporary files were not retained as
release evidence.

The first hosted attempt, run `33561901626` on 2026-09-01, checked out exact
revision `247d1c7e829aa5b642a5047e56e53d402e386dbb`. All three declared target
builds passed. All three then failed before archive creation because the common
step parsed one exact Cargo package-ID spelling for the version and received no
match under the pinned runner toolchain. No candidate archive, checksum sidecar
or run-scoped evidence bundle was retained.

The repair reads the product version directly from `Cargo.toml`, which is its
authority, and gives each pre-archive refusal an actionable message. It was
committed and pushed as
`24f1c8e7801ab5f1f6805e54e4e5f4db67ca1949`. Hosted CI run `33563478021`
passed all 10 jobs at that exact revision.

The owner authorized only the scoped commit, push and non-publishing workflow
rerun for product version `0.1.0`, that exact revision and the three declared
targets. Run `33563497933` completed across 2026-09-01 and 2026-09-02 in
Africa/Johannesburg. Every target job built one binary, created its root-only
archive, verified its record, manifest, checksum and blocked readiness result,
checked the exact four-file upload scope and retained that scope as a GitHub
Actions artifact for seven days.

The three downloaded bundles were independently inspected. They contained no
symlinks or unexpected files; record validation, manifest verification,
SHA-256 verification and the four-file evidence-scope check passed for every
target. Each archive contained exactly one executable with the declared binary
format and architecture. The downloaded Apple-silicon binary also passed
isolated first-start identity, configuration-path, configuration-validation and
diagnostic checks on an arm64 Mac. The Windows and Linux binaries were not run
on their target platforms, so the workflow result is packaging evidence rather
than cross-platform installation, upgrade or rollback evidence.

Run `33563497933` predates the current aggregate job and embedded a
target-suffixed build identity in each binary, so its retained records are
historical target-specific evidence and are not retroactively aggregatable.
The corrected workflow was pushed at
`fc79120b5229a1724a5a589dee4337acf2daa36b`. Hosted CI run `33614417589`
passed all ten jobs, and owner-authorized non-publishing release run
`33614446587` passed all three target archive jobs and its aggregate job.

Run `33614446587` used one shared attempt identity, `ci/33614446587-1`, for
all three targets while retaining target as a separate fact. Its final job
re-verified each downloaded four-file bundle, produced one canonical aggregate
record, verified one combined manifest and retained an exact six-file aggregate
scope. The aggregate artifact and all three target artifacts are bound to the
pushed SHA and retained through 2026-09-09. The downloaded aggregate record
validated, all three archive checksums matched and the combined manifest
verified locally.

The aggregate readiness check exited 1 as required and named eight issues:
incomplete and unmaterialised evidence, detached and untagged source, a
non-publishable state, and absent verified signature and provenance evidence.
The candidate must remain blocked until complete evidence, clean and correctly
tagged source, dependency inventory, verified signatures, verified provenance,
platform installation and recovery evidence, and publication authorization all
exist. A checksum match, successful build or successful aggregate job does not
satisfy those gates.

The corrected workflow run `33689674455` checked out the full source revision
`259ac76de6477719b8a3515777f3623b24237dd6` and completed all archive,
repeat-build, comparison, runtime and aggregate jobs. Every target produced
byte-identical repeat archives, and the three runtime jobs passed identity,
diagnostic, configuration, non-interactive refusal, side-by-side validation,
controlled invalid-configuration exit 3 and known-good rollback checks. The
run uses `/Brepro` for Windows reproducibility and is retained through
2026-09-09 with shared build identity `ci/33689674455-1`.

After download, the aggregate contained exactly nine ordinary files: three
target archives, one aggregate record, one combined manifest, `SHA256SUMS` and
three target runtime JSON sidecars. The local allowlist, record validation,
combined manifest and independent archive checksums passed. The runtime
sidecars are hosted automated smoke evidence only: they do not establish a
database query or direct `IGNATIUS_LOG=debug` privacy audit, full-screen
Windows/Linux terminal behaviour, or a published upgrade. The aggregate
readiness check remained blocked by eight named issues, including the
unmaterialised canonical evidence path, detached and untagged source, and
missing verified signature and provenance.

The recorded authorization for runs `33614446587` and `33689674455` covers only
the scoped commit, repository push, workflow dispatch and seven-day, run-scoped
non-publishing GitHub Actions artifacts. It does not
authorize a tag, signing operation, GitHub Release, package-registry upload,
package-manifest change or promotion into the canonical evidence tree. Before
any of those future operations, the owner must record new explicit
authorization naming the exact product version, source revision, target set,
artefact destinations and approved evidence retention boundary. This rehearsal
performed none of those publication operations.

## Trust verification and governance runbook (W11 and W13)

This runbook specifies operator and consumer verification procedures for release
trust artefacts (CycloneDX SBOM, Sigstore keyless signatures, SLSA provenance)
and the dependency vulnerability triage process.

### CycloneDX SBOM generation and verification

The software bill of materials is derived deterministically from `Cargo.lock`
using the pinned CycloneDX 1.5 schema without network access:

```bash
# Generate the deterministic CycloneDX SBOM from Cargo.lock
cargo xtask release sbom generate \
  --lockfile=Cargo.lock \
  --out=release-evidence/ignatius.cdx.json

# Verify the stored SBOM reproduces the exact locked crate inventory
cargo xtask release sbom verify \
  --lockfile=Cargo.lock \
  --sbom=release-evidence/ignatius.cdx.json
```

If any dependency is added, removed, or changed in version without regenerating
the SBOM, `sbom verify` exits non-zero and reports the exact byte offset where
the inventory diverges from the stored file.

### Candidate dependency inventories

The release workflow builds with pinned Cargo and captures the compiler records
for the build of the archive's program and the `xtask` packaging build. It
compares the emitted package identities against locked Cargo metadata and binds
the sidecar to the exact archive manifest. Reproduction uses the same build
flags, source, policy checks and build inputs. The two raw Cargo traces and
metadata file stay in runner scratch storage.

Each retained `evidence/<target>.cdx.json` includes the observed crate inputs
and their Cargo features, the inactive lockfile entries, and the release,
source, build, toolchain and archive identities. The workflow runs
`release sbom candidate verify-build` before upload and
`release sbom candidate bind` after the download. The aggregate also compares
the built executable's checksum with the checksum observed by the runtime job
after extraction.

The local `tokio-postgres` 0.7.18 patch appears as a library with
`ignatius:cargo:source=repository-patch`,
`ignatius:cargo:source-manifest=vendor/tokio-postgres/Cargo.toml`, and
`ignatius:cargo:source-tree-sha256`. The digest covers the regular files in the
package, sorted by slash-separated package-relative path. Each digest input
line contains the lowercase SHA-256 of one file, two spaces, its relative
path, and an LF. Both candidate verification commands reconstruct the digest
from the checked-out source.

CI and release preflight check the patched workspace and use the same pinned
Cargo Deny tool and policy to check the original crates.io release for
advisories and yanks. The latter check uses locked Cargo metadata generated
from a temporary workspace with the registry identity restored.

To verify a downloaded sidecar's binding, use the frozen source checkout and
first verify the archive manifest and checksums. Then run the following command.

~~~sh
cargo --locked xtask release sbom candidate bind \
  --target="$TARGET" --manifest="$AGGREGATE/evidence/release-manifest.json" \
  --sbom="$AGGREGATE/evidence/$TARGET.cdx.json"
~~~

### Trust bundle sidecar verification

Before publishing or distributing release archives, operators verify that the
Sigstore signature bundle and SLSA in-toto provenance statement bind the exact
SHA-256 archive checksums declared in `release-manifest.json`:

```bash
# Verify that sidecars bind the manifest checksums across manifest and bundle directories
cargo xtask release trust verify \
  --manifest-dir=<manifest-dir> \
  --bundle-dir=<bundle-dir>

# For a unified release distribution directory (e.g., dist/ or release-bundle/):
cargo xtask release trust verify \
  --manifest-dir=dist \
  --bundle-dir=dist
```

In operator wrapper tooling, `--dir <bundle-dir>` maps directly to passing the
bundle directory to both `--manifest-dir` and `--bundle-dir`.

Each `<archive>.intoto.jsonl` contains one JSON document. The dry binding
check accepts a bare in-toto v1 statement, a standalone DSSE envelope, or
a [Sigstore bundle containing a DSSE envelope](https://docs.sigstore.dev/about/bundle/#dsse-envelope).
Bundles must use the Sigstore v0.3 media type or a legacy version-parameter
media type listed in the [Sigstore bundle schema](https://github.com/sigstore/protobuf-specs/blob/main/protos/sigstore_bundle.proto).
An envelope contains a base64-encoded statement with an in-toto JSON
payload type and nonempty signature fields. The statement must specify `https://slsa.dev/provenance/v1`
as its predicate type. One subject must pair the exact manifest archive
name with its SHA-256 digest. Missing sidecars, duplicate keys, multiple
documents, ambiguous envelopes and mismatches block the check.

Run `manifest verify` to check the archive bytes and `SHA256SUMS`.
Cryptographic verification uses the signed envelope or bundle from the
approved producer.

### Independent cryptographic verification

Consumer verification of Sigstore signatures and SLSA provenance statements
does not depend on repository tooling. Users verify downloaded archives using
official standalone verifiers. For a published version,
[Verify a download](pipeline.md#verify-a-download) has the commands with the real values
and what they print. The ones here leave the values open, for a candidate.

#### Sigstore keyless signature verification (cosign)

Use cosign 3 or later, which reads this bundle format by default.

Set `APPROVED_SIGNER_IDENTITY` to the exact certificate identity from the
owner-approved trust decision for this release. It must include the workflow
reference. Pass the GitHub Actions OIDC issuer with that identity.
[Cosign verification options](https://docs.sigstore.dev/cosign/verifying/verify/)

```bash
cosign verify-blob "$ARCHIVE" \
  --bundle "$ARCHIVE.sigstore.json" \
  --certificate-identity "${APPROVED_SIGNER_IDENTITY:?Set the approved workflow identity}" \
  --certificate-oidc-issuer 'https://token.actions.githubusercontent.com'
```

#### SLSA provenance verification

The provenance is made by `release-sign.yml` and names that workflow as the builder. It
shows that this repository's signing workflow vouched for exactly these bytes. It does not
record how `release.yml` compiled them, and the project claims no SLSA level.
[What the provenance says](../architecture/decisions/0008-packaging-and-release.md#signing-apart-from-the-projects-code---28-december-2026)

For provenance produced by GitHub Artifact Attestations, pass the retained
Sigstore bundle, the approved signer workflow and source ref, and the source
revision from the release record. [GitHub Actions attestation output](https://github.com/actions/attest#outputs), [GitHub CLI verification](https://cli.github.com/manual/gh_attestation_verify).

```bash
gh attestation verify "$ARCHIVE" \
  --bundle "$PROVENANCE_SIDECAR" \
  --repo tkomane/ignatius \
  --signer-workflow "${APPROVED_SIGNER_WORKFLOW:?Set the approved signer workflow}" \
  --source-ref "${APPROVED_SOURCE_REF:?Set the approved source ref}" \
  --source-digest "${SOURCE_REVISION:?Set the release source revision}" \
  --predicate-type https://slsa.dev/provenance/v1
```

For a supported SLSA GitHub generator with standalone DSSE output, verify
using its approved builder identity and source tag. Compare the source
revision in the verified output to the release record. [SLSA verifier](https://github.com/slsa-framework/slsa-verifier#verification-for-github-builders).

```bash
slsa-verifier verify-artifact "$ARCHIVE" \
  --provenance-path "$PROVENANCE_SIDECAR" \
  --builder-id "${APPROVED_BUILDER_ID:?Set the approved builder identity}" \
  --source-uri github.com/tkomane/ignatius \
  --source-tag "${APPROVED_VERSION_TAG:?Set the approved release tag}" \
  --print-provenance
```

### Promote a signed candidate

`release check` reads one record and one evidence index. The workflows retain
the parts, and no workflow writes `verified` into a record: that word is the
operator's, after the two commands above passed on the downloaded archives.
Start from the aggregate of the tag's run, whose record is a `candidate` with a
`clean` source. The aggregate of an untagged rehearsal is `blocked` and cannot
be promoted.

~~~sh
version=0.1.0-rc.1; candidate=RUN_ID-ATTEMPT     # as in the artifact names
aggregate=PATH_TO_AGGREGATE; trust=PATH_TO_TRUST_BUNDLE
approval=approval:OWNER_REFERENCE                # recorded owner authorization
evidence="release-evidence/runs/$version/$candidate"

mkdir -p "$evidence/runtime"
cp "$aggregate"/evidence/* "$trust"/*.sigstore.json "$trust"/*.intoto.jsonl \
  "$trust/trust-verification-summary.json" "$evidence/"
cp "$aggregate"/runtime/*.json "$evidence/runtime/"
jq --arg approval "$approval" '.records[0] |= (
    .artefacts[] |= (.signature_status = "verified" | .provenance_status = "verified")
    | .evidence_reference.status = "complete"
    | .status = "ready"
    | .state_history += [{from: "candidate", to: "ready"}]
    | .authorization_reference = $approval)' \
  "$aggregate/record/release-record.json" > "$evidence/release-record.json"
jq '.records[0] | {schema_version, product_version, source_revision,
    inventory_status: "verified", artefacts}' \
  "$evidence/release-record.json" > "$evidence/index.json"
cargo --locked xtask release check "$evidence/release-record.json"
~~~

The final record goes into `release-notes/catalog.json`, in place of an earlier
record of the same version, because the catalogue allows one for each version.

`release-publish.yml` does these steps itself, after it has run both verification
commands again. Its release holds the result as `release-record.json` and
`release-evidence-index.json`, which is `index.json` above.

### Publish a signed candidate

`.github/workflows/release-publish.yml` is the only way to publish. It runs on
`main`, for one version tag.

Push the tag from a computer that may push tags. The environment in which agents
work for this project accepts branches only.

1. Write the notes as `release-notes/<product_version>.md`, before the tag. The
   first line is `# Ignatius <product_version>`.
2. Record the owner's approval in
   [ADR-0008](../architecture/decisions/0008-packaging-and-release.md#owner-approval-of-010-rc1---2026-12-25)
   on `main`, as `approval:owner-DATE-v<product_version>`.
3. After the tag's `release.yml` and `release-sign.yml` runs have passed, check the
   files without publishing. GitHub deletes the candidate 7 days after its run, so
   publish before that:

   ~~~sh
   gh workflow run release-publish.yml --ref main \
     -f tag=v<product_version> -f source_revision=FULL_SOURCE_REVISION \
     -f candidate_run=RUN_ID -f candidate_attempt=ATTEMPT \
     -f signing_run=SIGNING_RUN_ID \
     -f approval=approval:owner-DATE-v<product_version> -f publish=false
   ~~~

4. Read the list of files in the run summary. Then run the same command with
   `-f publish=true`. Nothing can be corrected after that: GitHub locks the files and the
   tag when the draft becomes public. Only the notes can still be edited.

A version with a hyphen becomes a pre-release, which GitHub never shows as the
latest release. If the last job stops after it made a draft, the draft stays, and
the next run refuses to go on until someone has looked at it and deleted it. Nobody
without write access can see a draft.

After publishing, download one archive as a stranger would, run the commands of the
notes on it, and put the evidence files under
`release-evidence/runs/<product_version>/<run_id>-<attempt>/`, unchanged. There
`release-evidence-index.json` is `index.json`, and `runtime-<target>.json` is
`runtime/<target>.json`. Add the record to `release-notes/catalog.json` as
`published`, with its `publication_evidence`, and run `release-notes/validate.sh`.
Copy the digests that GitHub shows for these files into `PUBLISHED` in
`tests/qa_release_record_contract.rs`, which fails for a published version without them.

### Dependency vulnerability triage and emergency patch releases

CI checks the dependencies against RustSec advisories and the policy in `deny.toml` on
every pull request, on `main` and once a week.

#### Vulnerability scanning

Run the same check locally with `cargo-deny`:

```bash
cargo deny --locked --workspace --all-features check advisories licenses bans sources
```

#### Triage protocol

When an advisory is reported:

1. **Classify dependency scope**:
   - Shipped runtime code (`src/` and core production dependencies).
   - Test or build tooling only (`tests/`, `xtask/`, or `dev-dependencies`).
2. **Evaluate reachability**:
   - Determine whether the vulnerable function, type, or code path is reachable
     from user input, network input, or configuration in `ignatius`.
   - If unreachable or isolated to dev-dependencies, document the rationale in
     the security tracker and schedule an update in the next routine cycle.
   - If reachable in shipped code, treat the advisory as an emergency blocker.
3. **Remediation**:
   - Bump the dependency version in `Cargo.toml` to a patched release.
   - Run `cargo update -p <crate_name>` to update `Cargo.lock`.
   - Run `cargo xtask verify` to ensure tests, formatting, and lints pass.
   - Run the [per-target inventory rehearsal](#candidate-dependency-inventories)
     and verify the retained archive binding.

#### Emergency patch release procedure

1. Record the CVE or RUSTSEC ID and patch summary in `CHANGELOG.md` under a new
   patch version section (for example `## [0.1.1]`, with nothing after it).
2. Increment the patch version in `Cargo.toml` (for example `version = "0.1.1"`).
3. Validate locally:
   ```bash
   cargo xtask verify
   ```
4. Run the non-publishing release rehearsal on `main` while the patch is its newest
   commit. The workflow takes no commit, and only a rehearsal on `main` can be signed.
   It produces archives and CycloneDX inventories for macOS, Windows, and Linux.
5. Obtain the owner's authorization for the exact tag and release actions.
   The tag-triggered workflow also stops at candidate preparation. Follow
   the [trust gates](#before-any-public-release) for signing, provenance,
   independent verification and publication.

### Trust-key revocation and rotation rehearsal (W15)

Maintainers rehearse signing-identity revocation and trust-bundle rotation to
ensure compromised identities cannot publish or validate releases:

1. **Rehearsal protocol**:
   - Prepare synthetic signature and provenance sidecars with missing or
     mismatched digests to exercise structural check failures.
   - Run trust verification to confirm the invalid sidecars are rejected:
     ```bash
     cargo --locked xtask release trust verify --manifest-dir=DIR --bundle-dir=DIR
     ```
     Verification must fail with non-zero exit code and explicitly name the
     offending sidecar.
   - Run release readiness check against the candidate catalog:
     ```bash
     cargo --locked xtask release check catalog.json
     ```
     `release check` must exit with code 1, reporting `Release readiness: blocked`
     and citing `signatures_and_provenance_verified` or missing verified signature/provenance
     evidence as blockers.
2. **Rotating GitHub Actions OIDC workflow references**:
   - When a workflow or signing identity is rotated, amend ADR-0008 first. Then update the
     expected OIDC issuer and certificate identity in `release-sign.yml`,
     `release-publish.yml` and the commands of the release notes. No secret holds them.
   - Use the approved independent verifier to check that signatures produced
     under older or revoked workflow identities are rejected.
3. **Operator rollback guidance**:
   - If a published release candidate is revoked or defective, mark its catalogue
     status as `withdrawn` or `blocked`.
   - Publish a security advisory instructing operators to roll back to the last
     verified build following the rollback runbook.
   - Ensure operator rollback preserves configuration files and statement history
     intact without data loss.

## Steps

1. Update `CHANGELOG.md` under a heading that is exactly `## [<version>]`. The
   changelog is the source of the release notes, which are written by hand from
   it: no command generates them.
2. Update the version in `Cargo.toml` and commit the lockfile change. Run
   `python3 scripts/third-party-licenses.py`: updates of dependencies since the last
   release leave the licence texts behind, and from this commit on a test says so.
   Look at the table "PostgreSQL fixture review" in the summary of the newest weekly CI
   run. For each major that it calls moved, review the new image and update
   `docker/postgres-images.env`, because the run stays green for these.
3. Confirm that the `CI`, `macOS` and `CodeQL` runs of this commit on `main` are green. A
   version tag does not start them again, and the release repeats only the Linux gate, not
   the tests on Windows and macOS. If the commit has no such runs, do not tag it. Confirm
   too that this commit passed on Apple silicon: either the status `Tests on Apple silicon`
   from the [owner's Mac](mac-check.md) is green on it, or a run of `macos.yml` started by
   hand on it passed (`gh workflow run macos.yml --ref main`). If GitHub has no such Mac,
   start it again.
4. Confirm `docs/support/compatibility.md` matches reality, especially the tested
   server versions and the unsupported parameter list.
5. Rehearse both release workflows on that commit of `main`, then tag it. One
   tag, one version, one changelog entry. `release.yml` and `macos.yml` take no commit:
   started by hand they use the newest one of `main`. So merge nothing between this
   version and the start of both, and compare the commit of each run with the one to tag.

   ~~~sh
   gh workflow run release.yml --ref main
   ~~~

   When it has passed and the owner has said yes to the public log entry, start
   `release-sign.yml` with `--ref main` as in
   [step 4 of the checklist](#owner-release-decision-checklist-adr-0008). No release
   workflow uses a build cache, so the builds on Intel Macs take 12 to 20 minutes longer
   than they did for `0.1.0-rc.2`.
6. Build artefacts in CI for each target from that tagged commit.
7. Re-verify all three target bundles, aggregate their records and exact bytes,
   and inspect the retained twelve-file scope, including one inventory per target.
8. Execute the packaged-archive J8 and W04 rehearsal probes on each extracted archive
   before recording candidate validation:
   - J8 Identity Probe: run `version --verbose` and verify Cargo.toml version, git revision,
     target triple, and build identity.
   - J8 Diagnostics Probe: run `doctor --json` and verify status and checks without credential
     disclosure.
   - J8 Invalid Configuration Refusal Probe: run `doctor` with a malformed `config.toml` and
     verify exit code 3 (`InvalidConfiguration`).
   - J8 Preservation and Rollback Probe: verify existing configuration and `history.jsonl`
     bytes remain 100% intact after candidate rehearsal and rollback.
   - W04 Runtime Privacy Sentinel Probe: run candidate binary with `IGNATIUS_LOG=debug`
     and `--plain` against an unreachable local endpoint with test statement stdin,
     confirming passwords, cell payloads, query tokens, and driver internal targets
     are never logged or displayed.
   The hosted archive smoke captures these checks in the target runtime JSON.
   It keeps stdout, stderr, history, and the debug log inside the disposable
   runtime directory. Live database privacy checks are recorded separately.
9. Publish checksums alongside the artefacts only after every remaining gate
   and the exact publication authorization are recorded.
10. Only then update any package manifest.

## Phased distribution

1. GitHub release archives with checksums for macOS, Windows and Linux.
2. A Homebrew tap and a Scoop manifest.
3. Winget, once identity and installer behaviour are stable.
4. Anything else only when there is someone to maintain it.

## Before any public release

- Finish the naming work in `docs/product/landscape.md`: the name is confirmed
  and the 2026-12-22 technical re-check confirmed `crates.io`, Homebrew core
  and DNS records remain clear, but formal trademark clearance and registrar
  confirmation remain owner-only actions.
- GitHub's repository API confirmed private vulnerability reporting,
  Dependabot security updates, secret scanning and push protection were enabled
  on 22 December 2026. Submission, notification and response handling remain
  untested. [Security policy](../../SECURITY.md)
- ADR-0008's CycloneDX, Sigstore keyless and GitHub OIDC/SLSA trust pipeline
  is configured in `.github/workflows/release-sign.yml` (non-publishing) with
  root `THIRD_PARTY_NOTICES.md` covering `aws-lc-rs` 1.20.0 / `aws-lc-sys`
  0.48.0, the bundled font and vendored `tokio-postgres`. It first ran on
  25 December 2026, as a rehearsal on `main`.
  `THIRD_PARTY_LICENSES.txt` holds the licence texts of the Rust crates in the
  binaries. `release-publish.yml` attaches both, and `LICENSE`, to the GitHub
  Release, because the archives hold only the binary. Live public tagging and publication still
  require explicit owner authorization after human acceptance gates pass.
- GitHub's immutable releases are switched on since 28 December 2026, as ADR-0008
  expects. Files and tag of every release published after that are locked, so a
  faulty release needs a new version. The notes can still be edited. The setting does
  not reach back: files of `0.1.0-rc.1` and `0.1.0-rc.2` can still be replaced.

## Support and deprecation

`v0.1.0` supports **PostgreSQL 14 through 18** across macOS arm64, Linux x64
GNU, and Windows x64 MSVC (all 5 PostgreSQL majors digest-pinned and tested in
CI). PostgreSQL 14 reached upstream end of support on 12 November 2026 and is
carried best-effort through `0.1.x` only; it is scheduled to be dropped in
`0.2.0`. PostgreSQL 19.0 (released 19 November 2026) is scheduled for `0.2.0`
once digest-pinned CI fixtures and matrix verification pass.

A breaking change to the exit codes, the machine output formats, or the
configuration schema requires a major version and a migration note, because
scripts depend on all three.
