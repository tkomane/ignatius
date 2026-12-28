# Security

## Reporting a vulnerability

Do not open a public issue. Use GitHub's private vulnerability reporting for
this repository: <https://github.com/tkomane/ignatius/security/advisories/new>.
A report there is visible only to the maintainer.

Include what you did, what happened, what you expected, and the version from
`ignatius version --verbose`. When environment, configuration or transport
diagnostics are relevant, also include `ignatius doctor --json` (redacted of
private filesystem paths or connection targets if needed). Please do not
include real credentials or real data in a report; synthetic examples are enough
to reproduce anything this project does.

Expect an acknowledgement within seven days and an assessment within thirty. If a
fix is warranted, you will be credited unless you prefer otherwise.

The maintainer owns triage: identify the affected version or source revision,
assess confidentiality and correctness impact, record a safe synthetic
reproduction, and coordinate the fix and affected verification. Keep the report
and any accidentally supplied data private. Public disclosure, release timing
and changes to access or reporting controls require the owner's decision.
The acknowledgement and assessment targets above do not promise a resolution
date. GitHub's repository API confirmed private vulnerability reporting,
Dependabot security updates, secret scanning, and push protection were all
enabled on 22 December 2026. Submission and notification handling remain
untested.

## What this project protects

- Database credentials never appear in output, logs, diagnostics, `Debug`
  representations, or error messages, including when a connection fails.
- A TLS failure is never followed by an unencrypted retry, and the transport
  state shown is what the server reports rather than what was requested.
- A connection parameter that would weaken confidentiality or identity checking
  and that this build does not implement fails the connection rather than being
  ignored.
- Values and identifiers from the database are escaped before display, so a
  hostile value cannot emit terminal control sequences. Generated SQL has to stay
  exact, so `ddl`, `diff`, `mask-rules`, `partition plan` and `seed` refuse to
  show their output on a terminal when it holds any. The program formats of other
  commands, such as `query --format csv`, are exact on a terminal too.
- Configuration is written atomically with owner-only permissions where the
  platform enforces them, and contains no secret values.
- Ignatius has no telemetry, update check or query-upload service. A selected
  cloud credential provider runs its own authentication tool, which may contact
  the cloud. Confirmed, opt-in OSC 52 can send one value through the terminal,
  SSH or multiplexer path. Those boundaries are documented in
  [the runtime context](docs/architecture/context.md).

## What it cannot protect

Stated plainly, because a security document that only lists strengths is
marketing:

- **Anyone who can read your process memory can read your credentials.** No
  userspace program can prevent this.
- **Process arguments are visible to other users on the machine.** A password in
  a URI on the command line is exposed to them and to your shell history. The
  client warns and offers safer routes; it cannot undo the exposure.
- **`PGPASSWORD` is visible to other processes.** It is consumed when present and
  never displayed, but the environment itself is not a secret store.
- **Redaction is pattern-based.** It recognises URI userinfo and libpq keyword
  forms. It cannot recognise a bare secret pasted into prose.
- **SQL classification is advisory.** Guardrails around destructive statements
  are a usability feature, not a security boundary. PostgreSQL permissions,
  transaction controls and server-side read-only settings are authoritative.
- **On Windows, owner-only file permissions are not enforced by this program.**
  Files inherit the profile's ACL, which is weaker than the Unix guarantee.
- **A download may be blocked, although it is signed.** Every published archive is
  signed and attested by `.github/workflows/release-sign.yml`: it has a keyless Sigstore
  signature and a provenance statement in the SLSA v1 format. That statement names the
  signing workflow as the builder, not the earlier run that compiled the archive, and the
  project claims no SLSA level. [Verify a download](docs/operations/pipeline.md#verify-a-download)
  gives the commands that check it. Apple has not notarised the macOS binary, and the Windows one has
  no Authenticode signature, so either system may warn about it or block it.
- **A file of `0.1.0-rc.1` or `0.1.0-rc.2` could still be replaced**, and `SHA256SUMS`
  with it. GitHub's immutable releases are on since 28 December 2026 and lock the files
  of every later release only. The check of the signature or the provenance would fail
  for a file that the release workflows did not sign.
  [What stops a bad change on its way to a release](docs/operations/pipeline.md#what-stops-what)

## Severity triage and response targets

Security reports and data-loss defects are triaged ahead of feature work while
preserving the exact affected build identity (`version`, `git_sha`, `build_id`,
and `target`). Ignatius uses a 4-tier severity rubric:

- **Critical**: Remote or local credential/secret disclosure, secret exfiltration,
  or unauthenticated TLS/transport bypass. Target initial response: within 48 hours;
  targeted advisory and patch candidate: within 7 days.
- **High**: Query or result privacy leakage across boundaries, inadvertent logging
  of SQL or cell payloads, or improper authorization bypass during write operations.
  Target initial response: within 5 days; targeted patch candidate: within 14 days.
- **Medium**: Local confidentiality boundary weaknesses, unexpected environment
  exposure, or local availability defects causing persistent inability to run queries.
  Target initial response: within 7 days; targeted patch candidate: within 30 days.
- **Low**: Minor diagnostic disclosure without secret exposure, non-critical terminal
  restoration defects, or cosmetic inconsistencies. Triaged during normal release
  maintenance cycles.

## Trust-key revocation and rollback handling

In the event of a compromised build workflow identity, a revoked Sigstore signing
certificate, or a defective release candidate, Ignatius enforces a strict fail-closed
posture:

1. **Catalogue revocation**: The candidate record in the release catalogue is immediately
   marked with status `blocked` or `withdrawn`, recording the revocation reason in its
   blockers list.
2. **Fail-closed verification.** `cargo xtask release trust verify` checks that
   the signature and provenance sidecars bind to the corresponding archives.
   Apply the approved identities and current revocation policy with independent
   Sigstore and SLSA verifiers. Record the outcome before running
   `cargo xtask release check`, which requires verified evidence for readiness.
3. **Advisory publication**: A private or public security advisory is published
   documenting the affected build identity and revocation details.
4. **Operator rollback**: Operators are guided to immediately roll back to the last
   verified build following the rollback runbook in `docs/operations/release.md`,
   preserving local configuration and query history without data loss.

## Supported versions

There is no stable release yet, so no version is supported. A fault in a test
version such as `0.1.0-rc.1` is fixed in a later version. This section will list
supported versions and their end dates once there is a stable release. See
[docs/support/compatibility.md](docs/support/compatibility.md) for the validated
platform and PostgreSQL server matrix (PostgreSQL 14-18 across macOS, Linux, and
Windows).

