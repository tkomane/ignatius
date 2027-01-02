# Threat model

**Written: 2026-08-15**, covering Feature 001. **Feature 001a addendum added:
2026-08-16.** The addendum is a decision-gated design review for a possible
native PostgreSQL adapter; it is not evidence that the adapter, its dependency
or an enterprise route exists. Revisit before any change that adds a credential
route, a network call, or a way to write files.

## Scope

A local, single-user command-line program that connects to PostgreSQL servers the
user chooses. There is no Ignatius server component or product account. The
client connects to PostgreSQL and may execute a configured cloud provider tool
that performs its own authentication network activity and caching. Confirmed,
opt-in OSC 52 can transfer one value through the terminal/SSH/multiplexer path.
The current trust zones and data flows are in
[the context diagram](../architecture/context.md); no query upload, telemetry
or automatic update service is introduced.

## Assets

| Asset | Where it lives | Why it matters |
| --- | --- | --- |
| Database credentials | Process memory, environment, connection strings | Direct access to the data |
| Connection metadata | Configuration, process arguments, logs | Reveals infrastructure |
| SQL text | Process memory, terminal scrollback | May embed keys or personal data |
| Result data | Process memory, terminal, exports | The data itself |
| Clipboard contents | The OS clipboard | Readable by other applications |
| Local configuration | `~/.config/ignatius` | Trusted input to the program |
| Log and diagnostic output | `~/.local/share/ignatius/logs` | Often shared for support |

## Actors and trust boundaries

- **The user.** Trusted. The program acts on their behalf and does not defend
  against them.
- **Other local users and processes.** Semi-trusted. They can read process
  arguments and the process list; on a shared machine they may be able to read
  files whose permissions are wrong.
- **The PostgreSQL server.** **Untrusted input.** Whoever can write to the
  database controls values, identifiers, notices and error text that this program
  renders. A compromised or hostile server sends whatever it likes.
- **The network between here and the server.** Untrusted.
- **Dependencies and the release channel.** Semi-trusted, and the supply chain is
  the least controlled surface in this list.

## Abuse cases and what is done about them

| Abuse case | Mitigation | Residual risk |
| --- | --- | --- |
| A value contains terminal escapes that repaint the screen or forge a prompt | Every server-supplied string is escaped before display, including column names (`query::value::sanitize_for_display`) | Escaping is by code point; a terminal with a non-standard control channel is out of scope |
| A value uses bidirectional overrides to display in a misleading order | Bidi overrides and isolates are escaped | None known |
| An attacker on the network reads or alters traffic | Remote targets default to `sslmode=verify-full` with the platform trust store; TLS failure is never retried without TLS | `prefer` and `require` give no identity guarantee. Both say so in words |
| Recorded TLS traffic is decrypted later by a quantum computer | TLS 1.3 offers the hybrid `X25519MLKEM768` key exchange first (ADR-0004). The session reports the group its own handshake negotiated, and never calls a session post-quantum unless that group was read back and is one | **Only when the server offers it**, and PostgreSQL does not by default (PostgreSQL 18 with OpenSSL 3.5 and `ssl_groups`). TLS 1.2 gets none, and its group is shown as not read back. Certificates and signatures stay classical. Behind a TLS-terminating proxy the group is the client-to-proxy leg while `pg_stat_ssl` describes the proxy-to-server leg |
| A user believes `require` verifies identity | The two are never described identically; the negotiated state is read from `pg_stat_ssl` | The user can still choose `require` deliberately |
| A parameter like `sslcrl`, `hostaddr` or `options` is silently ignored, so verification is weaker than asked, or another server or schema is used | Parameters that would change protection, server or meaning fail the connection, from a string, a service file or the environment. Any other that is not applied is named on standard error | None; this is the deliberate trade |
| A password leaks into a log, error, or screenshot | One redaction implementation; secrets in types that do not print; diagnostics redact on construction; the support logger admits only Ignatius-owned targets and redacts a complete event before writing | Redaction is pattern-based and cannot recognise a bare secret in prose |
| A password is exposed in the process list or shell history | Documented; `PGPASSWORD` produces a note offering a safer route | **Real for user-selected exposed routes.** Use the prompt or permission-checked passfile; ADR-0011 rejects a new OS credential store |
| A single-target credential reaches other hosts during a fleet comparison | Fleet matches password-file entries against each named route or uses its profile's cloud identity provider. TLS mode follows the profile or host default | The file owner's wildcard entries can explicitly share a credential across hosts |
| Another local user reads the configuration file | Owner-only permissions on Unix; no secret values in the file at all | Windows relies on the profile ACL, which is weaker |
| A stale temporary symlink redirects a configuration/history/query rewrite | New sibling temporaries use exclusive creation and Unix `0600` before content; failed attempts clean up only their own file | Parent directories remain inside the owner's trust boundary; no same-user race or power-loss directory durability guarantee |
| A migration backup follows a dangling link or copies bytes different from the parsed source | Backup names are reserved exclusively with private permissions; exact parsed bytes are flushed/synced before replacement; collisions stay untouched | Migration still uses parsed-snapshot/last-writer-wins semantics and can overwrite a concurrent owner edit; no multi-process coordination is claimed |
| A saved-query name resolves through a link outside its library | Load/save refuse linked or non-regular leaf entries and listing skips them; atomic replacement also avoids writing through hard-link aliases | The configured library root is trusted; another process with the owner's privileges can race path entries, including the final read/list leaf |
| A saved-query write replaces a concurrent edit | An occupied or changed destination requires review. Replacement verifies the held bytes and publishes and restores only into a vacant filename | A failed restore or interruption can retain a `.previous` sibling. Processes with an existing handle can still write to the held file |
| A support bundle carries data the user did not intend to share | Logs exclude SQL text, row values and dependency traces; logging is off by default and target directives fail closed | Terminal scrollback is outside the program's control |
| A compromised dependency or release artefact | Committed lockfile, pinned toolchain, advisory and licence checks in CI. Published archives have a Sigstore signature and build provenance | **Real.** A signature shows which workflow signed a file, not that its dependencies are sound. Nothing is notarised by Apple or has an Authenticode signature, and the published files could be replaced |
| A hostile server sends a huge result to exhaust memory | Rows past each retained-row cap avoid retained cell copies while still being counted; retained cells have a 1 MiB text bound | The driver first allocates complete frames; no aggregate retained-byte or whole-process ceiling exists. Streaming keeps complete values |
| A hostile server sends an enormous error or notice | Notice admission after driver connection is an ordered prefix of at most 256 entries/1 MiB retained UTF-8 fields per operation or idle window, with the existing 64 KiB message shortening and explicit client loss accounting; controls are escaped at display | Driver frame/field and startup-backlog allocations precede this boundary. Ordinary error fields, aggregate result data and process RSS remain outside this bound; overflow never sends SQL or changes transaction semantics |
| A cloud identity token is sent on a connection that turns out not to be encrypted | The token is never requested for a target whose `sslmode` would permit plain text; the check runs before the program does, and the transport rules are otherwise unchanged | None for the fetch. A user may still choose `require`, which encrypts without checking identity |
| A cloud provider's command line is built from a hostile host, user or database name | The command is an argument vector run directly with no shell; substitutions replace whole elements | None known. A provider whose own tool re-interprets an argument is that tool's problem |
| A missing Azure CLI launcher causes unintended program execution on Windows | Only the exact built-in `entra` provider on Windows may start the package, after a native spawn reports a missing program. An absolute PATH entry with `az.cmd` or `az.bat` and the `python.exe` of that package selects it. After `pip install --user` the package has none, so the first `python.exe` in an absolute PATH entry runs it. No batch file or shell takes part, arguments stay separate, and Python ignores its environment variables and imports nothing from the current directory. TLS and the deadline are checked as for every provider | PATH and the package that it selects remain trusted, as they are for `az` itself. The package can be in a folder that its user can write to |
| A missing Google Cloud CLI launcher causes unintended program execution on Windows | Only the exact built-in `gcp` provider on Windows may start Google's package, after a native spawn reports a missing program. The first absolute PATH entry with the package's launcher and script selects it, and a native `gcloud.exe` in that entry would have run already. No batch file or shell takes part, also when `CLOUDSDK_PYTHON` names one. TLS and the deadline are checked as for every provider | PATH, `CLOUDSDK_PYTHON` and the package that they select remain trusted, as they are for `gcloud` itself. The package can be in a folder that its user can write to |
| A cloud tool's error text carries a credential or terminal escapes into a message | Its standard error is redacted through the one existing implementation before display, including inline authorization header values and bare bearer tokens | Redaction is pattern-based; a folded or unusual credential shape may still pass |
| A token reaches a log, the history, or a process listing | It exists only in `SecretString`, is never an environment variable and never an argument; the history's credential rule is unchanged | Same residual as any other secret in memory |
| A prompted value closes a quote or adds a second SQL statement | The scanner recognises only executable `:name` spans and the binder sends each answer as one escaped PostgreSQL text literal; NUL is refused | Simple-query binding requires a short-lived expanded SQL copy in process memory |
| SQL changes string-literal semantics after connection bootstrap | Runtime binding checks the fresh server setting; separately sent buffered statements recheck, and a per-session user-SQL gate prevents an intervening setting change | Whole-message streaming follows PostgreSQL's initial parsing and transaction boundary; the client does not change the setting or retry work |
| A prompted value leaks through the TUI, plain prompt, history, debug output or log | Model, effect and runtime state use `SecretString` or redacted wrappers; prompts draw only a mask; history and logging retain the template descriptor only | A compromised terminal, debugger or process with equal privilege can inspect memory |
| A server error or delayed notice echoes a parameter or a transformed row key | Parameterized diagnostics omit server-controlled prose/object fields while retaining validated SQLSTATE and fixed guidance; notices become value-free for the rest of that physical session before parameterized entry adopts idle payload or performs a probe/bind/send; untransferred shortening provenance can be suppressed by that rewrite | Deliberately returned query/export rows and the explicit UPDATE review remain intentional output; no promise can constrain a hostile server's chosen result values |
| A generated cell update targets a different row or relation after the result changes | The analyzer keeps source-row and source-column identity, live metadata is resolved in the executing session, and review confirmation revalidates job, row, column, source SQL and connection posture | A database-side change between review and execution can still make the server reject or apply the statement according to the submitted primary-key predicate |
| Clipped warnings or exact SQL authorize a different action than the screen explains | Shared wrapped content/geometry gates both acceptance aliases; the current final page, fixed input/rail, actual runtime size facts and fresh post-resize confirmation are required | Reachability and an explicit key do not prove understanding; native terminal and participant acceptance remain separate |
| A late metadata response replaces a newer input owner while Enter still acts on the older review | Matching cell-update lookup is discarded with value-free retry guidance when a prompt/review/prefix/palette/help/pane input already owns the screen | The user deliberately regenerates the lookup after finishing or cancelling current input; no automatic SQL retry |
| Reading help or choosing its nested palette silently changes covered SQL | Help owns ordinary text/paste/navigation; real palette choices close help and direct editor choices dismiss covered reading panels before mutation | Explicit commands retain their existing SQL guards; native visual/hand-use acceptance remains separate |
| A client-invented UPDATE reaches production or a read-only session | Production classification and server read-only posture refuse before replacement input and again before the execution effect; there is no bypass in this workflow | Classification is user-supplied policy and cannot replace database permissions |
| An automated sync or direct seed insert writes to a production-classified destination by mistake | Require an explicit `--confirm-production` before provider authentication or connection. Sync destination profiles keep their own environment | Operators supply environment classifications. PostgreSQL permissions govern access |
| A replacement or key value becomes SQL syntax, history text or a second statement | Values remain in secret `ParameterBindings`; existing literal binding escapes them at the simple-query boundary, NUL and size limits refuse before send, and history keeps only the template | The review surface intentionally displays the bound statement to the operator who confirms it |
| A user mistakes the retained result for a post-update read | The completion state says the UPDATE ran once, identifies the prior result as a snapshot, and never reruns the SELECT automatically | The operator can still act on stale external data after the write; a deliberate rerun is required |
| A refresh replays edited, ambiguous or mutating input without the user's intent | The action uses only the retained source, requires exactly one read-classified statement, is available only after an explicit action, and refuses passive triggers, multi-statement input and non-read impact | Classification is advisory; a read-classified function can still have server-side side effects |
| A refresh silently reuses a prior named-parameter value or retries after an unknown outcome | The existing masked prompt collects values again, history keeps only the template, and completion or connection-loss handling reports one outcome without retry | A value remains in process memory for the active execution attempt, as with other prompted parameters |
| An automation route hangs for input or exposes a secret in process arguments | Non-interactive `query` refuses to prompt, accepts only `--param-env NAME=VARIABLE`, validates complete mappings before target resolution, and reads the value from the environment | Environment contents can still be observed by sufficiently privileged local processes |
| Configuration names a program that this client then executes | Inside the user's trust boundary and stated as such: the file is theirs, owner-only on Unix, and anything able to write it can already run programs as them. Definitions are validated when configuration loads, not at the moment of connecting | **Real where the boundary is weaker.** On Windows the configuration file relies on the profile ACL, so a machine where that is loose gains a new way to be abused rather than a first one |

## Explicit non-goals

- Defending against the user, or against anyone with the user's privileges.
- Defending against a compromised operating system, terminal emulator, or a
  debugger attached to the process.
- Preventing the user from choosing weak transport security deliberately, once
  they have been told plainly what it means.
- Guaranteeing that a secret is gone from memory. Zeroing is best-effort and no
  userspace program can promise more.

## Feature 008 release evidence trust path

The Feature 008 release path starts with an evidence chain that publishes nothing:

```text
source revision and lockfile -> build identity -> exact target archive
  -> SHA-256 sidecars -> release record -> retained evidence -> operator review
```

The chain makes the facts and their boundaries visible, but it does not create
trust by itself. Source control, a local build, a workflow record and a checksum
are separate evidence classes. A checksum proves the exact archive bytes and
basename; it does not prove signing, provenance, platform installation or
publication. The release record must keep product version, source revision,
working-tree state, build identity, target, archive size and digest bound to the
same candidate.

This boundary follows ADR-0008 and the provider-neutral contracts in
`release-evidence/README.md` and `release-evidence/inventory.md`.
The schema-1 allowlist in `release-evidence/scope.schema.json` constrains the
staging file set; it is separate from secret scanning, signing, provenance
verification and publication.

Current retained evidence may contain safe identity and gate facts such as the
product version, source revision, target, compiler, archive basename and size,
digest, build identity, verification result and explicit status values. Signature
and provenance states such as `not-configured`, `unsigned`, `missing`, `invalid`,
`mismatch` and `expired` remain blocking as applicable. `declared`, `observed`
and `blocked` evidence levels do not substitute for verification; a `verified`
level requires the exact binding checks.
It must not contain passwords, tokens, SQL text, result rows, configuration
files, environment dumps, unrestricted logs or credential-bearing connection
strings. Local, hosted and hand evidence remain distinct, and a candidate
remains blocked while the inventory, signature, provenance or owner
authorization gates are absent. Only verified signature and provenance states
may contribute to `ready`, and `published` additionally requires explicit owner
authorization and live publication evidence.

Three workflows share the work. `release.yml` builds the archives and signs
nothing. `release-sign.yml` signs them and attests their provenance. None of them uses a
build cache, and the one job that can sign runs no code of the project, only on files
whose digests a read-only job checked.
`release-publish.yml` checks both again and is the only one that can publish. The
test versions `0.1.0-rc.1`, `0.1.0-rc.2`, `0.1.0-rc.3`, `0.1.0-rc.5` and `0.1.0-rc.6` went
through all three, the first on 25 December 2026 and the newest on @@PUBLISHED_DAY@@.
`0.1.0-rc.4` was built and never published. What remains: whoever can merge a change to
these workflows can publish, and the files of the first two can still be replaced on GitHub.
Later ones are locked.
[Publishing workflow](../architecture/decisions/0008-packaging-and-release.md#owner-approval-of-010-rc1---2026-12-25)

## The owner's Mac as a test machine

`scripts/mac-check/` tests merged commits on a Mac that belongs to the owner. It adds one
credential outside the product: a fine-grained GitHub token that can set commit statuses of
this repository and nothing else. It is kept in the login keychain, used by `curl` through a
pipe, and never enters the virtual machine that runs the tests.
[What protects the Mac, and what remains](../operations/mac-check.md#what-protects-the-mac)

## Feature 001a addendum: native adapter and enterprise credentials

### Status and boundary

ADR-0012 closed Feature 001a without implementation after the owner identified
Entra token authentication as the actual enterprise requirement. No native
dependency, FFI boundary or loader was introduced. The controls below are
retained as the historical gate that would apply if a real GSSAPI, Kerberos or
Windows SSPI requirement reopens the decision; they are not current release
prerequisites.

If the migration is approved, native-driver knowledge remains inside
`src/postgres`. The reducer, query model, UI, plain mode, configuration schema
and diagnostics contract remain outside the FFI boundary. The native library,
the PostgreSQL server and enterprise authentication infrastructure are external
inputs and must be treated as untrusted or semi-trusted according to the table
below.

### Additional assets

| Asset | Where it lives | Why it matters |
| --- | --- | --- |
| Native library and its code-signing identity | Platform installation or release artefact | It executes with the client's privileges and can read credentials and query data |
| Native connection handles and buffers | Adapter process memory | Incorrect ownership or lifetime can cause memory corruption, leaks or cross-session disclosure |
| Enterprise tickets, tokens and delegated credentials | OS authentication subsystem, native handles and process memory | They can grant access beyond the current database session |
| Native loading and packaging metadata | Installer paths, environment and release evidence | A wrong library, architecture or search path can execute unintended code or fail misleadingly |
| Cancellation and worker lifecycle state | Adapter worker and session state | An incorrect outcome can replay SQL, abandon a transaction or leak a live handle |

### Additional trust boundaries

- **Native library boundary.** The client calls code outside the Rust safety model.
  Its ABI, version and ownership rules are not inferred from a successful link.
- **Platform loader boundary.** The operating system resolves a library and its
  transitive dependencies. A writable or unbounded search path is an execution
  path, not a convenience.
- **Enterprise authentication boundary.** Kerberos, GSSAPI or SSPI may consult
  tickets, agents, domain controllers or credential caches outside the client.
- **Release artefact boundary.** A bundled library and its metadata become part
  of the distributable trust chain and must be tied to the exact source and
  target.
- **Session actor boundary.** One owner must serialize operations on one native
  connection. No other task, reducer or UI component may manipulate its handle.

### Additional abuse cases and required controls

| Abuse case | Required control before implementation | Residual risk until evidence exists |
| --- | --- | --- |
| A user-controlled or writable directory causes an unintended native library to be loaded | Define an explicit, bounded loading path per platform; reject ambiguous discovery; record the selected path and library identity in diagnostics and release evidence | The platform-specific route is not selected; T010 remains open |
| The library has the wrong architecture, ABI or version | Validate architecture and required symbols before opening a database connection; fail with the affected platform and repair action | No clean-machine or missing-dependency evidence exists |
| An FFI wrapper uses a handle after close, frees it twice or leaks it on an error path | Confine `unsafe` to the adapter, document ownership invariants beside every wrapper, and test success, error, cancellation, connection loss and shutdown cleanup | The wrapper and its safety review do not yet exist |
| Two operations manipulate one native connection concurrently | Give each connection one serialized owner and reject or queue other operations according to the approved back-pressure rule | The actor design is proposed, not spiked or owner-approved; T011 remains open |
| Cancellation returns an unknown outcome and the client replays the SQL | Request cancellation once, drain the server result state, preserve unknown outcome wording and never automatically replay | Exact wrapper cancellation semantics are unverified |
| A ticket, token or connection string appears in logs, diagnostics or test failure text | Reuse the single redaction path, use non-printing secret types, prohibit raw native diagnostics from crossing the boundary, and include adversarial redaction tests | Enterprise routes and their provider-specific diagnostic shapes are unknown |
| An authentication failure silently falls back to a weaker route or TLS posture | Preserve the requested authentication and TLS guarantee; fail before connection or state the server-confirmed posture; never retry with weaker settings | The approved enterprise route and compatibility mapping are unresolved |
| A missing or incompatible native library falls back to the old driver while claiming enterprise support | Fail before an enterprise connection attempt with one repairable diagnostic, and label the existing driver as the non-enterprise baseline | Packaging and fallback policy require T008 and T010 decisions |
| A bundled dependency is replaced or mismatched after release | Tie the dependency inventory, checksum, target, provenance and artefact to one release record; verify before publication | Signing, provenance and clean-install evidence are not yet available |
| Shutdown leaves a worker, ticket-bearing handle or connection alive | Make shutdown ownership explicit, drain or terminate according to the approved lifecycle, and test normal exit, error, cancellation, panic and supported signals | Cross-platform native shutdown and ConPTY evidence remain open |

### Required data-handling rules

- Enterprise credentials, tickets, tokens and native connection strings are
  secrets even when a provider calls them metadata. They must use the existing
  non-printing secret boundary and never enter release evidence or support
  bundles.
- Native diagnostic text is untrusted input. It must pass through the existing
  redaction and terminal-sanitisation paths before it is displayed or logged.
- A support identity bundle may include product version, source/build identity,
  target, native dependency identity and error category, but not a ticket,
  token, password, SQL text or result value.
- No loader, authentication provider or packaging step may add telemetry,
  update checks, query upload or result upload. Any future network activity
  beyond the chosen database connection requires a new specification and threat
  model review.

### Traceability and evidence gate

| Feature 001a requirement | Threat-model control | Evidence required before the task can be closed |
| --- | --- | --- |
| SEC-1001 | Secret types, one redaction path and adversarial native diagnostics | Redacted provider fixtures and subprocess/log assertions with no credential material |
| SEC-1002 | FFI confined to `src/postgres`, with per-wrapper ownership invariants | Static boundary review, safety review and success/error/cancel/shutdown lifecycle tests |
| SEC-1003 | No authentication or TLS downgrade and no automatic replay | Server-backed refusal, cancellation and connection-loss tests with exact outcome wording |
| SEC-1004 | Bounded loader path, architecture/symbol validation and explicit missing-dependency failure | Clean macOS, Windows and Linux installation evidence plus dependency identity and mismatch tests |

These controls were prerequisites for an implementation that ADR-0012 rejected.
The former T008, T010 and T011 gates were never approved, and no Phase 3 native
source task is authorized by this retained addendum.

## Verification

Every mitigation above that is claimed as done has a test. The mapping is in the
traceability table in `specs/001-foundation-vertical-slice/plan.md`, under
SEC-001 to SEC-006 and REL-002. Anything without a test is listed as residual
risk rather than as a mitigation.
