# How Ignatius is built, tested and released

Every download comes from one commit of this repository. This page shows the way it took,
and how to check that yourself.

<picture>
  <source media="(max-width: 768px) and (prefers-color-scheme: dark)" srcset="../assets/pipeline/overview-narrow-dark.svg" />
  <source media="(max-width: 768px)" srcset="../assets/pipeline/overview-narrow-light.svg" />
  <source media="(prefers-color-scheme: dark)" srcset="../assets/pipeline/overview-wide-dark.svg" />
  <img src="../assets/pipeline/overview-wide-light.svg" alt="From a change to a download, in four stations. Pull request: 20 checks on Linux, Windows, macOS and PostgreSQL 14 to 18. Main: the same 20 checks on the merged result. Apple silicon: the owner's Mac tests the newest merge in a new virtual machine. Release: a stack of six steps, which are tested once more, three archives built, each repeated twice, installed and run, signed separately, and checked again. Below the stack the owner picks the version, and on top of it the owner publishes." width="100%" />
</picture>

A change passes 20 jobs before it goes in, and the same 20 once more on `main`. The
owner's Mac then tests the newest commit on Apple silicon. A release is built, repeated,
tried, signed and checked by machines, but only the owner decides which version it is and
when it becomes public.

[Verify a download](#verify-a-download) ·
[What happens to a change](#what-happens-to-a-change) ·
[After the merge](#after-the-merge) ·
[From a tag to a release](#from-a-tag-to-a-release) ·
[What stops what](#what-stops-what) ·
[What this does not cover](#what-this-does-not-cover) ·
[Work on the pipeline](#work-on-the-pipeline)

## Verify a download

Each archive on the [releases page](https://github.com/tkomane/ignatius/releases) comes
with two small files. `.sigstore.json` is its signature, and `.intoto.jsonl` its
provenance: a signed statement about where it came from. You need one of two tools:
[cosign](https://docs.sigstore.dev/cosign/system_config/installation/) 3 or later for the
first, or the [GitHub CLI](https://cli.github.com/) for the second. Neither needs an
account for this.

### macOS and Linux

Set the version, then download the archive with both files:

```bash
version=0.1.0-rc.3
case "$(uname -s)" in
  Darwin) file="ignatius-$version-aarch64-apple-darwin.tar.gz" ;;
  Linux) file="ignatius-$version-x86_64-unknown-linux-gnu.tar.gz" ;;
esac
for part in "$file" "$file.sigstore.json" "$file.intoto.jsonl"; do
  curl -fLO "https://github.com/tkomane/ignatius/releases/download/v$version/$part"
done
```

Check the signature with cosign:

```bash
cosign verify-blob "$file" --bundle "$file.sigstore.json" \
  --certificate-identity "https://github.com/tkomane/ignatius/.github/workflows/release-sign.yml@refs/tags/v$version" \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

```text
Verified OK
```

Or check the provenance with the GitHub CLI:

```bash
gh attestation verify "$file" --bundle "$file.intoto.jsonl" \
  --repo tkomane/ignatius \
  --signer-workflow tkomane/ignatius/.github/workflows/release-sign.yml \
  --source-ref "refs/tags/v$version"
```

It lists what it checked and ends like this:

```text
✓ Verification succeeded!

The following 1 attestation matched the policy criteria

- Attestation #1
  - Build repo:..... tkomane/ignatius
  - Build workflow:. .github/workflows/release-sign.yml@refs/tags/v0.1.0-rc.3
  - Signer repo:.... tkomane/ignatius
  - Signer workflow: .github/workflows/release-sign.yml@refs/tags/v0.1.0-rc.3
```

In a script `gh` prints nothing when all is well, and the exit code is 0.

### Windows

The same in PowerShell, with the same answers:

```powershell
$version = '0.1.0-rc.3'
$file = "ignatius-$version-x86_64-pc-windows-msvc.zip"
foreach ($part in $file, "$file.sigstore.json", "$file.intoto.jsonl") {
  curl.exe -fLO "https://github.com/tkomane/ignatius/releases/download/v$version/$part"
}

cosign verify-blob $file --bundle "$file.sigstore.json" `
  --certificate-identity "https://github.com/tkomane/ignatius/.github/workflows/release-sign.yml@refs/tags/v$version" `
  --certificate-oidc-issuer https://token.actions.githubusercontent.com

gh attestation verify $file --bundle "$file.intoto.jsonl" `
  --repo tkomane/ignatius `
  --signer-workflow tkomane/ignatius/.github/workflows/release-sign.yml `
  --source-ref "refs/tags/v$version"
```

> [!IMPORTANT]
> If a check ends in an error, do not run the file. Download it again. If the check fails
> a second time, please [report it in private](../../SECURITY.md#reporting-a-vulnerability).

### What a pass means

- **It proves** that the signing workflow of this repository, running for the tag of that
  version, signed exactly these bytes. A changed file fails, and so does a file of another
  version.
- **It does not prove** that the program has no faults. The provenance names the workflow
  that signed, not the machine that compiled.
- **Your system may still warn you.** Apple has not notarised the Mac program, and the
  Windows program has no Authenticode signature.

`SHA256SUMS` on the same page finds a damaged download. It is not proof of origin, because
whoever could replace an archive could replace that list too.

To install, follow the notes of the version or the
[longer guide](release.md#platform-installation-and-first-start).

## What happens to a change

<picture>
  <source media="(max-width: 768px) and (prefers-color-scheme: dark)" srcset="../assets/pipeline/checks-narrow-dark.svg" />
  <source media="(max-width: 768px)" srcset="../assets/pipeline/checks-narrow-light.svg" />
  <source media="(prefers-color-scheme: dark)" srcset="../assets/pipeline/checks-wide-dark.svg" />
  <img src="../assets/pipeline/checks-wide-light.svg" alt="What a change must pass: 20 jobs in four rows. Does it work: Linux, Windows and macOS on Intel. With PostgreSQL: versions 14, 15, 16, 17 and 18, and 18 over a Unix socket. Is the code sound: style, Rust 1.90, lockfile and completions, and what a release may hold. Is it safe: CodeQL for Rust, Python and the workflows, crates and licences, secrets, and whether the workflows are valid and secure. One red check holds the merge." width="100%" />
</picture>

All 20 start together when a pull request to `main` opens, and again after every push to it.

| Check | What a pass tells you |
| --- | --- |
| `Test on Linux`, `Test on Windows`, `Test on macOS` | Everything compiles, and every test that needs no database passes. On Windows a script also types into the real program in a console |
| `PostgreSQL 14` to `PostgreSQL 18` | Every database test passes against a real server of that version, with and without TLS. An unexpected skip fails the job |
| `PostgreSQL 18 Unix socket` | A connection through a local socket works too |
| `Format, lints and API documentation` | The code is formatted, and the compiler, the linter and the documentation have no warning |
| `Minimum supported Rust 1.90` | The oldest Rust that the project promises still accepts the code |
| `Generated output and lockfile drift` | Shell completions come out for four shells, and the list of dependencies is the committed one |
| `Release evidence scope and secret scan` | The tests of the release tools pass, and a made-up release gets through its list of allowed files and its secret scan |
| `Analyze (rust)`, `Analyze (python)`, `Analyze (actions)` | CodeQL has searched the code, without its tests, and the workflows for security faults. New findings show in one more check, `CodeQL` |
| `Dependency advisories and licences` | No dependency has an advisory that nobody reviewed, a licence outside the list or an unknown source |
| `Repository secret scan` | Gitleaks finds no password or key in any commit, old ones included |
| `GitHub Actions semantics` | The workflows are valid |
| `GitHub Actions security audit` | The workflows have none of the weaknesses that zizmor knows, apart from one reviewed exception |

GitHub also lists `Reviewed PostgreSQL fixture drift` as skipped. That is right: it belongs to
the Monday run.

On 28 December 2026 a pull request waited about 17 minutes, which is how long the slowest
check, macOS, usually took. The quickest was 10 minutes and the slowest 30.

Green checks are not the end. A separate QA engineer, a person or an AI agent that did not
write the change, adds tests that try to break it and has to sign it off. Someone else's
pull request then waits for the owner, who decides.
[Which checks GitHub enforces](verification.md#required-gates-before-merging)

**From a fork** you get the same 20 jobs, with a token that can only read. On your first
contribution GitHub may wait for the owner's go before it starts them. When a check is red,
open it and read the first error. A new push starts all of them again. If the machine was
at fault, for example because GitHub had no Mac, someone with write access has to press
**Re-run failed jobs**, so ask in the pull request.
[What can turn red while the code is fine](verification.md#current-github-actions-coverage)

## After the merge

- **On `main`** the same 20 jobs run once more, because two good changes can be wrong
  together. A later merge does not cancel them.
- **On Apple silicon.** GitHub has too few of these Macs to test each change on one, so the
  checks above use an Intel Mac. A Mac of the owner asks every ten minutes for the newest
  commit of `main`, tests it in a new virtual machine and deletes the machine. The answer
  is the status `Tests on Apple silicon` on the commit, and no status means not tested. When
  the tests fail twice, an issue opens by itself. [How it works](mac-check.md)
- **Every Monday** all of these jobs but macOS run without a change, because a new
  advisory can make old code unsafe. The Monday run also says when a newer PostgreSQL image
  is there to review.

## From a tag to a release

<picture>
  <source media="(max-width: 768px) and (prefers-color-scheme: dark)" srcset="../assets/pipeline/release-narrow-dark.svg" />
  <source media="(max-width: 768px)" srcset="../assets/pipeline/release-narrow-light.svg" />
  <source media="(prefers-color-scheme: dark)" srcset="../assets/pipeline/release-wide-dark.svg" />
  <img src="../assets/pipeline/release-wide-light.svg" alt="From a tag to a public file, in four rows of three steps. Begin: the owner picks the version with a tag, the source is checked, and the complete gate runs on Linux. Build: three archives for Linux x64, Windows x64 and macOS arm64, two repeats of each that must be the same byte for byte, and a trial of each on its own system. Sign: check the files, sign them in a job that runs none of the project's code, and confirm. Publish: check again, the owner publishes, and the release is public and locked." width="100%" />
</picture>

1. **The owner decides the version.** The commit has to be green on `main` and on Apple
   silicon, and both release workflows are rehearsed on it first. Then the owner pushes
   the tag, and a rule keeps everyone from moving or deleting it.
2. **Check the source.** The run stops unless the tag names the version in `Cargo.toml`, the
   commit is on `main` and the changelog has one entry for it.
3. **Run the complete gate** on Linux with PostgreSQL 18, and check dependencies, licences,
   release notes and the whole history for secrets.
4. **Build three archives** side by side, for Linux x64, Windows x64 and Macs with Apple
   silicon. Each is built three times: once to publish, and twice more to compare. Those two
   have to be equal byte for byte.
5. **Try each archive** on its own system. The unpacked program has to report the right
   version, commit and target. Then a kept copy of the same program takes over again, as in a
   rollback, and configuration and history have to survive.
6. **Sign, apart from the project's code.** One job checks the files, a second signs exactly
   those, and a third confirms the result. Only the second can sign, and it runs nothing of
   the project.
7. **Check again.** Another workflow checks files, signatures and provenance once more, and
   stops there unless it is told to publish.
8. **The owner publishes.** The approval has to stand in the
   [release decision](../architecture/decisions/0008-packaging-and-release.md) on `main`, and
   only the owner's account is accepted. The files go into a draft, GitHub's own checksums
   are compared, and then the draft becomes public. GitHub then locks the files and the tag.

The [release guide](release.md#steps) has the commands.

## What stops what

| What could go wrong | What stops it |
| --- | --- |
| Someone changes an action or a container image that the pipeline uses | Each one is fixed to an exact commit or digest, and a test refuses anything else. Dependabot looks for newer actions and crates every week and proposes one only seven days after it came out. It does not hold back a security fix. Images are renewed by hand |
| A pull request asks for more rights than it should have | Its workflows can only read the source, apart from CodeQL, which may also file its findings. No workflow uses a stored secret, or a trigger that gives a stranger's code more rights |
| A branch name or an input carries a command | Scripts receive such text as data and never as part of the script. A test holds this |
| A test skips and looks like a pass | The PostgreSQL jobs read the output and fail, apart from a short list of known skips |
| A build cache was poisoned | No release workflow uses one. What is published is compiled from the locked source in that run |
| A dependency or the project's own code tries to sign something | The job that can sign checks out nothing, compiles nothing, and refuses a file whose checksum the job before did not record |
| Someone steals the signing key | There is none to steal. Each signature gets a short-lived certificate that names the workflow and the tag |
| The same source gives different programs | The two repeats differ, the run fails, and the version cannot be signed |
| Someone moves a tag to other code | A rule refuses it, and the publishing run compares the tag with the commit once more |
| Someone else starts the publishing | It accepts only the owner's account and an approval that names this very tag |
| A file is replaced after the release | GitHub locks the files of every release from 28 December 2026 on. A replaced file that the signing workflow did not sign also fails the check at the top of this page |
| Code from a stranger reaches the owner's Mac | It tests only what is on `main`, in a new virtual machine that has no token and cannot reach the home network |

## What this does not cover

- **Apple silicon comes after the merge.** A fault that only such a Mac shows is found late.
  The release steps ask for a pass before the tag.
- **Database tests run on Linux.** The Windows and macOS jobs have no server.
- **A release repeats only the Linux tests, with PostgreSQL 18.** For the rest it relies on
  the runs of `main`, which a person looks up before the tag.
- **No SLSA level is claimed.** The provenance does not record how the archive was compiled.
- **The repeats are compared with each other,** not with the published archive, which
  carries its own build number. The two for Windows come from one machine, so another
  Windows image may give other bytes.
- **The Mac archive is built on an Intel Mac.** It is started and tried on Apple silicon
  before it is signed, but not compiled there.
- **Real terminals and screen readers are tried by hand,** and that is
  [not finished](../status.md#not-done).
- **`0.1.0-rc.1` and `0.1.0-rc.2` are older than parts of this pipeline.** Their builds for
  Linux and macOS used a shared cache, one job both checked and signed them, and their files
  are not locked. The check at the top of this page works for both. `0.1.0-rc.3`, published
  on @@PUBLISHED_DAY@@, is the first that went the new way.

## Work on the pipeline

| File | What it does |
| --- | --- |
| [`ci.yml`](../../.github/workflows/ci.yml) | Linux, Windows, PostgreSQL, code, dependencies, secrets and workflow checks, and the Monday run |
| [`macos.yml`](../../.github/workflows/macos.yml) | The macOS tests: on Intel for every change, on Apple silicon when started by hand |
| [`codeql.yml`](../../.github/workflows/codeql.yml) | The security analysis of Rust, Python and the workflows |
| [`apple-silicon.yml`](../../.github/workflows/apple-silicon.yml) | Opens, extends or closes the issue after a result from the owner's Mac |
| [`release.yml`](../../.github/workflows/release.yml) | Checks, builds, repeats and tries the three archives. It signs and publishes nothing |
| [`release-sign.yml`](../../.github/workflows/release-sign.yml) | Checks, signs and confirms. Started by hand |
| [`release-publish.yml`](../../.github/workflows/release-publish.yml) | Checks everything again and publishes. Started by hand |
| `windows-*-diagnostic.yml` | Two examinations on Windows, of a built archive and of terminals. Started by hand, and no part of a release |

Run the gate before you push:

```bash
cargo xtask db up      # two throwaway PostgreSQL servers
cargo xtask verify     # formatting, lints, documentation and the test suite
cargo xtask security   # the rules below, and the scanners that you have
```

Tests hold the rules for the workflows, so a workflow that breaks one is red. Start with
[`tests/workflow_contract.rs`](../../tests/workflow_contract.rs). The files
`tests/qa_*_contract.rs` hold the rules that came with a single change.

More detail: [verification](verification.md), [release](release.md), the
[check on the owner's Mac](mac-check.md) and
[why releases work this way](../architecture/decisions/0008-packaging-and-release.md).
