# ADR-0008: Hand-rolled release workflow first, cargo-dist deferred

- Status: Accepted. The rehearsal implements per-target inventories and
  trust-sidecar binding. Signing, verified provenance and distribution remain
  owner-gated.
- Date: 2026-08-15
- T031 update: 2026-08-16

## Context

Release identity must distinguish product version, source revision, build
identity, target triple and artefact checksum. A rebuild must not invent a new
version. Feature 008 also needs a dependency inventory and separate signature
and provenance evidence without turning a local rehearsal or a passing build
into a release claim.

## Decision

- Release identity is captured at build time by `build.rs` into distinct
  constants: version from `Cargo.toml`, revision and cleanliness from git, target
  from cargo, build identity from `IGNATIUS_BUILD_IDENTITY` (defaulting to
  `local`), and compiler version. `ignatius version --verbose` prints all of them
  separately.
- Distribution is phased: target-specific release archives with checksums for
  macOS, Windows and Linux first; Homebrew tap and Scoop manifest second;
  Winget only once identity and installer behaviour are stable. A target is
  covered only when its own artefact and evidence row exist; coverage is not
  inferred from another target or from compilation alone.
- The initial checksum contract is SHA-256. Each manifest entry records the
  exact artefact filename, target identity, algorithm and digest, and the
  digest is verified against the exact retrieved bytes. A checksum establishes
  byte integrity, not builder identity or trusted inputs.
- The dependency inventory is a provider-neutral release-candidate contract,
  not an inventory of this worktree. It covers direct and transitive inputs,
  including target-specific and optional inputs that are active for the
  candidate, and binds them to the source revision, product version, target,
  build identity and toolchain. Its authoritative inputs are the manifests,
  committed lockfile, declared toolchain file, build configuration and source
  identity. The minimum generation contract uses locked Cargo metadata, the
  repository's supply-chain policy checks, input digests, path
  normalisation and fail-closed privacy checks. Release candidates use the
  CycloneDX format and per-target generation procedure below.
- Signature and provenance are separate evidence classes. Each future evidence
  unit must bind to the same product version, source revision, target, exact
  artefact name and declared checksum. Signature verification additionally
  requires the approved verification identity; provenance verification binds
  the builder, build type, relevant manifest and lockfile identity, verifier
  and controlled retained reference. Neither may rely on an inferred branch,
  tag, date or CI run number.
- Signature status is explicit per artefact: `not-configured`, `unsigned`,
  `verified`, `invalid` or `expired`. Only `verified` may contribute to a
  ready decision; the other states block readiness as applicable. Provenance
  status is explicit per artefact: `not-configured`, `missing`, `verified`,
  `mismatch` or `invalid`, with only `verified` contributing to readiness.
- Rehearsal evidence is labelled as rehearsal or blocked and is never called
  published. A live publication, signing or provenance workflow requires an
  owner-approved decision and retained, independently repeatable evidence.
- `cargo-dist` is deferred rather than rejected. Adopting it before there is a
  release to automate would mean inheriting its assumptions before knowing which
  ones matter.

## Alternatives considered

- **cargo-dist now.** Mature and would save work later. Deferred until the
  release actually exists and its signing and provenance support can be evaluated
  against a real pipeline rather than a description of one.
- **Deriving the version from git tags.** Rejected outright by principle VIII: it
  makes a rebuild produce a different product version.

## Live release gates

The dated trust choices below establish the providers and formats. A live
release still requires:

- an approved signing identity, key lifecycle and failure handling policy;
- an approved provenance builder identity and retention policy;
- retained candidate evidence with independently verified archive signatures
  and provenance using the approved identities; and
- owner authorization for the exact live release and distribution route.

The candidate record retains an explicit blocking state for each unresolved
gate.

## Owner trust choices - 2026-09-30

The owner chose the trust providers; implementation and dry validation follow
under W11, and the live release authorization gate below stays blocking:

- Signing: Sigstore keyless (ephemeral OIDC keys, no long-term secrets).
- SBOM: CycloneDX, matching the tooling already pinned for `xtask`.
- Provenance: GitHub OIDC/SLSA from CI-hosted builds.
- Superseded open items: see the delegated configuration amendment below.

## Owner-delegated trust configuration - 2026-12-22

Under owner delegation to finalize ADR-0008 configuration without publishing a
public release prior to human acceptance sign-off, the following concrete
identities, lifecycle rules, and retention locations are approved:

- **Signing workflow:** `.github/workflows/release-sign.yml`
  (`workflow_dispatch`-only, non-publishing, no `contents: write`).
  `.github/workflows/release.yml` remains read-only (`contents: read`) and free
  of signing or attestation credentials.
- **Sigstore keyless certificate identity:**
  - Tagged releases:
    `https://github.com/tkomane/ignatius/.github/workflows/release-sign.yml@refs/tags/v<product_version>`
  - Non-publishing dry signing rehearsals on `main`:
    `https://github.com/tkomane/ignatius/.github/workflows/release-sign.yml@refs/heads/main`
    (rehearsal evidence only; never promoted as a tagged release signature).
- **Sigstore OIDC issuer:** `https://token.actions.githubusercontent.com`.
- **SLSA provenance signer workflow:**
  `tkomane/ignatius/.github/workflows/release-sign.yml` via GitHub Artifact
  Attestations (`actions/attest-build-provenance`, pinned commit SHA),
  predicate `https://slsa.dev/provenance/v1`.
- **Canonical evidence retention location:**
  - Lightweight metadata and trust sidecars are tracked in git under
    `release-evidence/runs/<product_version>/<run_id>-<attempt>/`
    (`release-record.json`, `release-manifest.json`, `SHA256SUMS`,
    `*.cdx.json`, `*.sigstore.json`, `*.intoto.jsonl`,
    `trust-verification-summary.json`, `runtime/*.json`).
  - Binary release archives (`ignatius-<version>-<target>.{tar.gz,zip}`) remain
    permanently hosted on the immutable GitHub Release for `v<product_version>`
    alongside `LICENSE`, `THIRD_PARTY_NOTICES.md`, `THIRD_PARTY_LICENSES.txt`
    and the trust sidecars.
- **Key lifecycle, rotation, expiry, revocation, and outages:**
  - Ephemeral Fulcio OIDC certificates expire shortly after issuance; no
    long-term private signing key exists to rotate or leak.
  - Changing the signing workflow path, repository slug, or OIDC issuer
    requires an ADR-0008 amendment before any tagged release uses it.
  - Rekor transparency-log timestamps establish validity at signing time.
  - Compromised workflow identities or defective candidates are revoked
    fail-closed by setting the catalogue record to `blocked` or `withdrawn`,
    publishing an advisory, and rolling operators back per `SECURITY.md`.
  - Fulcio, Rekor, or GitHub Attestation outages block signing/promotion rather
    than falling back to unsigned promotion.
- **Remaining authorization boundary:** Public git tagging and GitHub Release
  publication still require explicit owner approval once the remaining human
  acceptance gates are complete.

## Owner approval of 0.1.0-rc.1 - 2026-12-25

On 25 December 2026 the owner approved publishing `0.1.0-rc.1` as a public test
version, and approved a workflow that can write releases. The recorded reference
is `approval:owner-2026-12-25-v0.1.0-rc.1`. It covers:

- **Version and source:** `0.1.0-rc.1`, from the commit on `main` that the tag
  `v0.1.0-rc.1` names.
- **Files:** the three archives of the release target matrix, `LICENSE`,
  `THIRD_PARTY_NOTICES.md`, `THIRD_PARTY_LICENSES.txt`, the trust sidecars and the
  lightweight evidence.
- **Destination:** one GitHub pre-release. No package manager or registry.

It comes before the human acceptance gates (installed Warp, Windows Terminal,
Linux desktop, screen reader, trademark and the `SECURITY.md` report test). Those
are to be done with this version. They still hold for `0.1.0`, which needs its own
approval.

**Publishing workflow:** `.github/workflows/release-publish.yml`.

- Only the owner's account can start it, by hand and on `main`. It takes a tag, the
  two runs of that tag and an approval reference. It refuses a reference that this
  file, on `main`, does not contain.
- It checks the manifest, checksums, inventories, signatures and provenance again,
  then runs `release check` on the promoted record. Unless `publish` is switched on,
  it stops there.
- Only its last job has `contents: write`. That job runs no code from the
  repository. It uploads to a draft, compares GitHub's digest of each file with the
  checked one, and then publishes. It never replaces a release.
- `release.yml` and `release-sign.yml` keep their scopes and publish nothing.

**Alternative:** uploading by hand from the owner's computer needs no such
workflow. It was not chosen, because nothing would then tie the uploaded files to
the checked ones.

**Accepted risk:** a workflow on `main` can now write to the repository. Whoever
could merge a change to it could publish. The [merge rule](../../operations/agent-playbook.md#quality-assurance-on-every-pull-request)
and `tests/workflow_contract.rs` guard it.

## Owner approval of 0.1.0-rc.2 - 2026-12-27

On 27 December 2026 the owner approved publishing `0.1.0-rc.2` as a public test
version that replaces `0.1.0-rc.1`, because that one has seven faults that are fixed
on `main`. The recorded reference is `approval:owner-2026-12-27-v0.1.0-rc.2`. It covers
the commit on `main` that the tag `v0.1.0-rc.2` names, and the same files, destination
and conditions as the approval of `0.1.0-rc.1`. `0.1.0` still needs its own approval.

## Signing apart from the project's code - 28 December 2026

On 28 December 2026 the owner asked for the gaps in the pipeline to be closed. Two
things changed. The identities, the approvals, the retention and the published files
stay as they are above.

- **No build cache.** `release.yml` and `release-sign.yml` compile from the locked
  source in every run, as `release-publish.yml` already did. The caches are shared with
  workflows that release nothing. `release.yml` also builds only the branch or tag that
  it is started on. Its input for another ref is gone.
- **The signing job runs no code of the project.** `release-sign.yml` has three jobs. The
  first can only read. It checks the candidate and hands on the names and SHA-256 digests
  of the files. The second alone can sign and attest. It has no checkout, no Cargo and no
  cache, downloads the same files and refuses any that differ from those digests. The
  third can only read, and runs `xtask release trust verify` on the trust bundle. When it
  fails, the signing run has failed, and `release-publish.yml` refuses that run.

**What the provenance says.** It is made by `release-sign.yml` and names that workflow
and its run as the builder. The archives were compiled before, by the run of
`release.yml` that `trust-verification-summary.json` names as `candidate_run`. The
provenance shows that this repository's signing workflow vouched for exactly these bytes.
It is no record of the compilation, and the project claims no SLSA level.

**Alternative:** attesting in `release.yml`, where the archives are compiled, would name
that run as the builder. It was not chosen, because the job that compiles every
dependency would then hold the signing identity.

## Owner approval of 0.1.0-rc.3 - 2026-12-28

On 28 December 2026 the owner approved publishing `0.1.0-rc.3` as a public test
version that replaces `0.1.0-rc.2`. The recorded reference is
`approval:owner-2026-12-28-v0.1.0-rc.3`. It covers the same files, destination and
conditions as the approval of `0.1.0-rc.1`. Making the tag `v0.1.0-rc.3` is a separate
yes of the owner, for one exact commit on `main`. `0.1.0` still needs its own approval.

It is the first version with GitHub's immutable releases switched on: its files and its
tag are locked from the moment it is published, and a fault in it needs a new version.

## Owner approval of 0.1.0-rc.4 - 2026-12-28

On 28 December 2026 at 23:09 SAST the owner approved publishing `0.1.0-rc.4` as a public
test version that replaces `0.1.0-rc.3`, which can hang on an unclosed double quote. The
recorded reference is `approval:owner-2026-12-28-v0.1.0-rc.4`. It covers the same files,
destination and conditions as the approval of `0.1.0-rc.1`, and no other version. Making
the tag `v0.1.0-rc.4` is a separate yes of the owner, for one exact commit on `main`.
`0.1.0` still needs its own approval.

## 0.1.0-rc.4 is skipped - 2026-12-29

The tag `v0.1.0-rc.4` was made on 29 December 2026 on
`c7b42572167197327340f60ccef2d2828dcd1d89`, and its candidate was built. Then a fault was
found: `seed --insert` failed on a table whose whole primary key is a foreign key of several
columns, which `0.1.0-rc.3` filled. The same day the owner chose to skip `0.1.0-rc.4` and to
go to `0.1.0-rc.5`.

- `0.1.0-rc.4` is never published, so its approval above is not used. The tag stays, because
  a ruleset forbids moving or deleting a `v*` tag. It has no release and no downloads.
- This choice was no approval to publish `0.1.0-rc.5`, which got its own.

## Owner approval of 0.1.0-rc.5 - 2026-12-30

On 30 December 2026 at 08:15 SAST the owner approved publishing `0.1.0-rc.5` as a public
test version that replaces `0.1.0-rc.3`, once it has passed every test. The recorded
reference is `approval:owner-2026-12-30-v0.1.0-rc.5`. It covers the same files, destination
and conditions as the approval of `0.1.0-rc.1`, and no other version. The signing rehearsal
and the tag `v0.1.0-rc.5` are a separate yes of the owner, for one exact commit on `main`.
`0.1.0` still needs its own approval.

## Owner approval of 0.1.0-rc.6 - 2027-01-02

On 2 January 2027 at 07:43 SAST the owner approved publishing `0.1.0-rc.6` as a public
test version that replaces `0.1.0-rc.5`, once it has passed every test. The recorded
reference is `approval:owner-2027-01-02-v0.1.0-rc.6`. It covers the same files, destination
and conditions as the approval of `0.1.0-rc.1`, and no other version. The signing rehearsal
and the tag `v0.1.0-rc.6` are a separate yes of the owner, for one exact commit on `main`.
`0.1.0` still needs its own approval.

## Trust verification and governance specification (W11 and W13)

Under W11 and W13, the trust contract establishes deterministic SBOM generation,
binding verification of Sigstore and SLSA sidecars, and independent verification
procedures.

### Operator trust commands

- **Lockfile inventory**
  ```bash
  cargo xtask release sbom generate --lockfile=Cargo.lock --out=release-evidence/ignatius.cdx.json
  cargo xtask release sbom verify --lockfile=Cargo.lock --sbom=release-evidence/ignatius.cdx.json
  ```
  The generation process derives the component list directly from `Cargo.lock`
  without network or timestamp nondeterminism. Verification enforces byte-exact
  reproducibility. Release candidates use a per-target inventory bound to the
  observed compilation and exact archive. [Candidate inventory procedure](../../operations/release.md#candidate-dependency-inventories)

- **Trust bundle sidecar binding verification**:
  ```bash
  cargo xtask release trust verify --manifest-dir=<dir> --bundle-dir=<dir>
  # For unified release bundles:
  cargo xtask release trust verify --manifest-dir=dist --bundle-dir=dist
  ```
  Wrapper tooling accepts `--dir <bundle-dir>` mapping to identical manifest and
  bundle directories. The task checks the signature digest in
  `<archive>.sigstore.json`, then checks for an SLSA v1 subject that pairs the
  exact archive name and SHA-256 in `<archive>.intoto.jsonl` against
  `release-manifest.json`. The provenance sidecar holds one in-toto v1 statement,
  directly or inside a DSSE envelope. GitHub Artifact Attestations retain
  that envelope inside a Sigstore bundle. `manifest verify` independently
  checks the archive bytes against the manifest and `SHA256SUMS`. [GitHub
  attestation output](https://github.com/actions/attest#outputs),
  [Sigstore DSSE bundle](https://docs.sigstore.dev/about/bundle/#dsse-envelope).

### Independent consumer verification

Consumers verify downloaded release archives without repository dependencies
using standard ecosystem verifiers:

- **Sigstore keyless verification (cosign)**. Use `cosign verify-blob` against
  the exact archive and signature bundle. Pass the owner-approved workflow
  certificate identity with `--certificate-identity` and the GitHub Actions
  OIDC issuer with `--certificate-oidc-issuer`. The approved identity must
  include the exact workflow reference. [Release operations commands](../../operations/release.md#sigstore-keyless-signature-verification-cosign)

- **SLSA provenance verification**. For a GitHub Artifact Attestations bundle,
  use `gh attestation verify --bundle` with the approved signer workflow,
  exact source ref and source digest, and the SLSA v1 predicate. For a
  supported SLSA GitHub generator's standalone DSSE envelope, use
  `slsa-verifier verify-artifact` with the approved builder and source tag,
  then compare the verified source revision to the release record.
  Follow the [release operations guide](../../operations/release.md#slsa-provenance-verification)
  for the commands. The live signing and provenance identities remain
  approval gates.

### Dependency vulnerability triage and emergency patch-release runbook

Supply-chain governance enforces continuous auditing and fail-closed response:

- **Automated scanning**:
  ```bash
  cargo audit
  cargo deny check advisories bans licenses sources
  ```
- **Triage classification**:
  Advisories are triaged by reachability: shipped runtime paths (`src/`) vs
  test/xtask-only paths (`tests/`, `xtask/`). Reachable vulnerabilities in shipped
  code block candidate release readiness immediately.
- **Emergency patch release**:
  Patches are applied via minimal dependency updates in `Cargo.toml`/`Cargo.lock`,
  validated with `cargo xtask verify` and recorded in `CHANGELOG.md`. Rehearse
  the exact source with the non-publishing workflow. An owner-authorized tag
  triggers candidate preparation. Obtain approval for the exact signing and
  publication actions separately.

## Consequences

- The repository may document the provider-neutral inventory, signature and
  provenance contracts and their blocked states. It must not claim that an
  artefact is signed, that provenance is verified, that an inventory or SBOM
  has been generated, or that a package manager is available without the
  corresponding evidence.
- Cross-platform artefacts are produced by CI, not from the development machine,
  which has only the host target installed.
- The inventory does not include database targets, configuration, SQL, result
  data, exported files, terminal scrollback, credential stores, secrets,
  unrestricted logs or operator-specific paths. Provider outages and missing
  verification routes block readiness rather than weakening the claim.

## Evidence basis

This T031 update is limited to decisions already recorded in the Feature 008
planning and evidence contracts:

- `specs/008-release-experience/research.md` - archive-first distribution,
  SHA-256 checksums, provider-neutral inventory/signing/provenance decisions
  and open gates.
- `specs/008-release-experience/plan.md` - release scope, trust boundaries,
  ownership separation and the prohibition on unapproved signing or
  publication dependencies.
- `specs/008-release-experience/tasks.md` - T017, T018, T019, T020 and T031
  status and the non-publishing delivery boundary.
- `release-evidence/inventory.md` - dependency-inventory inputs, minimum
  record, privacy boundary and fail-closed verification rules.
- `release-evidence/README.md` - provider-neutral signature/provenance fields,
  status values, binding rules and the provider decision gate.

## Reversibility

High for the workflows and the tools. Low for a published version: `0.1.0-rc.1`
has been public since 25 December 2026. It can be withdrawn, but people may already
have its files.
