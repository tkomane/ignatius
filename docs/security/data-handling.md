# Data handling

What this program stores, where, for how long, and what it never stores.

## Never persisted

- **Result rows.** Nothing is written to disk unless the user explicitly exports.
  There is no cache and no crash-recovery copy of results.
- **Passwords.** No credential is written to the configuration file. A connection
  profile that names `password`, `pgpassword` or `sslpassword` is refused, by
  name, with the routes that do exist; the refusal never repeats the value back.
  ADR-0011 rejects a new OS credential store; existing user-managed credential
  routes remain the supported approach.
- **A password typed at the prompt.** When the server asks for one, what is
  typed lives in memory for as long as it takes to try the connection again and
  is then dropped. It is never written to the configuration file, never recorded
  in the history, never logged, and never passed as a process argument. The type
  holding it prints `<hidden>` rather than its contents, so an unexpected
  `{:?}` - in a panic, a test failure, a log line - cannot leak it. Nothing
  offers to remember it: ADR-0011 rejected the OS credential store. Reopening
  that decision requires the daily-use evidence named in the ADR.
- **Result rows in the history.** The statement history records the SQL that ran
  and how it ended. It never records what came back.
- **A cloud identity token.** When a connection authenticates through `entra`,
  `aws`, `gcp` or a provider defined in configuration, the credential is obtained
  by running that cloud's own tool and reading its standard output. It lives in
  `SecretString` for as long as the connections of one session take to open and
  is then dropped. It is never written to any file, never an environment
  variable, never a process argument, never recorded in the history and never
  logged. This client keeps no token cache of its own: the cloud's tool has one
  already, and a second would be a second thing to get wrong.

  What **is** written to configuration is the provider's name and, for a provider
  the user defines, the command to run. A name is not a secret and neither is a
  command line - but naming a program there means this client will execute it,
  which the threat model states as a capability the file did not previously have.

- **Prompted named-parameter values.** Answers for `:name` placeholders live in
  `SecretString` state while one query is collected or executed. The value is
  masked in the full-screen and plain prompts, is never placed in the SQL
  template, history, diagnostics, logs, palette, result metadata or terminal
  decoration, and is dropped after the execution attempt. Automation names an
  environment variable with `--param-env NAME=VARIABLE`; the value itself is
  not a command-line argument. Binding creates an escaped text literal only at
  the simple-query boundary. NUL is refused before send.

  Server error prose/object fields for parameterized execution and export are
  omitted with explicit privacy wording, retaining classification, validated
  SQLSTATE, statement ordinal, numeric position and built-in advice. This also
  protects transformed or truncated values that exact-value redaction cannot
  recognise. Before the first parameterized send, existing and future notices
  become value-free until disconnect, because their asynchronous arrival can
  outlive the request. Ordinary query errors remain detailed; deliberately
  returned row values remain query/export output.

- **Generated cell-update values.** A replacement and the selected row's key
  values are held in secret `ParameterBindings` for one reviewed, parameterized
  `UPDATE`. The template, identifiers, row and privilege facts are safe model
  state; raw replacement and key values are never written to history, logs,
  diagnostics or debug output. The interactive review intentionally shows the
  exact bound statement to the person who is about to confirm it. This is a
  visible decision surface, not persistence or telemetry.

## Local query plan history

`ignatius plan-history capture` explicitly saves a local telemetry series.
The catalog holds series names, timestamps, numeric measurements and SHA-256
digests for the capture route, schema, plan structure and settings. Raw SQL,
plan text, connection details, setting values and database rows stay out of
the catalog. Keep series names free of sensitive data. The file is private on
Unix and inherits the data directory's ACL on Windows.

Use `ignatius plan-history forget --series NAME` to delete one series. The
catalog retains up to 32 series and 64 observations per series, and reports
how many observations have aged out. Passing `--no-history` refuses capture.
The feature runs only on explicit request and stores no background samples.

## Interactive connection picker

The picker keeps only a safe presentation summary of each configured profile.
It copies the profile name, known location, database, role, TLS mode,
environment, read-only flag, provider name, description and a bounded validation
headline. The flattened unknown-field map is deliberately excluded, so a
password-shaped or other unsupported value cannot reach `Debug`, the renderer,
search results or the footer. Provider presentation contains names and safe
command summaries only; it never contains a token or provider output.

The reducer emits only `Option<String>` for the selected profile. The runtime
resolves the profile, target and credential outside the application model and
holds any `ConnectionTarget` or `SecretString` there. Opening, searching and
dismissing the picker do not read the network or execute a provider. Selecting
the default row invokes normal resolution without a profile; selecting a named
row invokes the existing profile validation and authentication boundaries.

**Connect again as started** shows the role, servers, database, TLS mode, classification and
read-only state of the command line, and no password. The runtime keeps the typed address in a
`SecretString` in process memory for it, because an address can hold a password. It writes the
address nowhere, and it does not keep a password that was typed into the prompt.

When switching, server-owned facts and retained results are removed before the
new attempt begins. The SQL buffer and local result-reading preferences are not
removed. A connection generation rejects late metadata, completion or
connection messages from the previous target, so old server facts cannot be
reintroduced after a switch.

## Local SQL formatting

Formatting is an in-memory transformation of the editor buffer. It creates no
separate copy, contacts PostgreSQL, reloads metadata, writes history or files,
transfers clipboard data, records telemetry, or changes result output. A changed
buffer is retained only as the normal editor text and one undo entry. Strings,
quoted identifiers, dollar bodies and comments are copied exactly; an
unterminated or over-limit input is refused without putting the SQL text in the
refusal message. Plain mode writes its formatted preview to stderr and keeps
the pending buffer in memory until an explicit terminator executes it.

## Exports

An export is the one route by which result data is written to disk, and it only
happens when the user asks for it by naming a file. Nothing is cached, and no
result is ever written anywhere else.

Exports reserve the `.partial` path exclusively and preserve existing partials.
Default publication preserves the final path even if another writer creates it
during the export. `--force` authorizes replacement of the final path after
the new file is flushed and synced. An interrupted export reports the recovery
path and leaves the partial available for inspection.

`ignatius backup` works the same way: `pg_dump` writes to a private `.partial`
file or directory, which takes the final name only when the backup is complete.
Unlike an export, a failed or cancelled backup is removed, because it cannot be
restored.

Interactive export chooses CSV, TSV, JSON, NDJSON or Markdown before the path is
accepted. The choice and retained-row scope are ephemeral model state; they do
not contact PostgreSQL, add history, transfer clipboard data or expose row
values in palette or diagnostic text. The filename extension has no authority.

CLI `--format insert` requires an explicit `--insert-table` and writes one
quoted statement per retained result row. Table and column names are quoted,
NULL is written as SQL `NULL`, and non-NULL values are escaped text literals
without type inference. Duplicate column labels and NUL-containing text are
refused. Generated INSERT output is data that may be executable: this client
never executes it automatically, and the user must review it before applying
it.

## Intentional terminal transfer

Copying a retained text cell is interactive-only and disabled by default. With
`[clipboard] osc52 = true`, and after an explicit confirmation, the client
writes the value as an OSC 52 sequence through the held terminal and flushes it.
The client never reads the destination clipboard, never clears it, and never
claims that the terminal accepted the sequence. The terminal, SSH path, or
multiplexer may observe or retain the value. NULL, stale, oversized, disabled,
and failed writes send no value; use an explicit export when a file is the
intended boundary.

All five sending-review surfaces share one transient wrapped view: clipboard,
generated UPDATE, production run, EXPLAIN ANALYZE and named parameters. The body
can be scrolled with the active navigation keys; acceptance requires its current
final page and enough room for review, input and complete command guidance.
Input stays fixed and parameter answers remain masked. Too-small geometry
refuses sending; actual resizing resets review and a newly observed input-time
resize cannot accept before a new frame. Existing identity, typed-name and
posture checks still run before the one-shot effect. Analyze/copy-target
redaction remains in force; the exact generated UPDATE is intentional review
output. This makes content reachable, not proof that someone read it.

## Interactive cell updates

Cell updates are TUI-only and are not an implicit edit mode. The analyzer
accepts only one direct single-table `SELECT`; live PostgreSQL metadata resolves
the relation, object kind, read privilege, update privilege and primary-key
membership. The first slice refuses production-classified connections and
server read-only sessions before asking for a replacement. It also refuses
views, joins, expressions, CTEs, set operations, missing or NULL key values and
primary-key cells.

The client presents a value prompt and then a separate review prompt. Only the
review Enter creates one `ExecuteParameterized` effect. Esc creates none. The
generated template is what can enter statement history; bound values remain in
secret memory until the adapter binds them at the existing simple-query
boundary. The prior result remains a snapshot and is never rerun automatically.
If its older metadata response arrives while another input/review owns the
screen, the client discards only that lookup, preserves the current input and
explains how to generate the cell update again. It does not queue or retry SQL.

## Interactive retained-result refresh

Refresh is an explicit TUI action over the source template attached to a
completed result. It is available only for one read-classified statement and
never falls back to the editable buffer. A multi-statement, write, structural,
destructive or unrecognised source is refused. The action does not create a
cache, timer, background watcher or second SQL source of truth.

Named-parameter values are collected again through the existing `SecretString`
prompt and are never reused from an earlier execution. The safe template may be
recorded under the ordinary history rules, while values stay out of history,
logs, diagnostics, debug output, palette state and terminal decoration. The
refresh follows the existing execution and connection lifecycle, reports its
actual or unknown outcome, and does not retry after failure or connection loss.
Changing focus, filtering, sorting, layout controls, reconnecting or completing
a cell update does not trigger it.

## Bracketed paste and palette previews

Feature 025 introduces terminal bracketed paste handling (SEC-2501) and command
palette contextual previews (SEC-2502).

Bracketed paste payloads are bounded at 1 MiB (1,048,576 bytes) before any buffer
mutation occurs; oversized payloads are rejected without partial insertion. Line
endings are normalized from CRLF or CR to LF. Pasted text is never executed
automatically as SQL, never bypasses transaction safeguards, and is never used to
implicitly confirm destructive prompts. When a masked password prompt is active,
bracketed paste delivers the payload as secret input into the password collector
without terminal echo, history persistence, or diagnostic logging. Pasting onto
non-editable surfaces (such as results tables or object trees) is safely ignored.

Command palette previews render inside a right-hand pane occupying 60% of the
80% height palette. Previews display only retained in-memory metadata, saved
query text, catalogue dependencies, or safe connection profile summaries (such as
name, location, database, role, and provider hints). Palette previews never
initiate background network I/O, execute external credential providers, query
PostgreSQL, or display unmasked passwords or token secrets. All preview text passes
through the terminal display sanitiser to strip escape sequences before rendering.

## Written to disk

| What | Where | Permissions | Lifetime |
| --- | --- | --- | --- |
| Configuration | `~/.config/ignatius/config.toml` or `%APPDATA%\ignatius\config.toml` | `0600` on Unix; profile ACL on Windows | Until deleted |
| Migration backups | Beside the configuration, timestamped | Same | Until deleted |
| Logs | `~/.local/share/ignatius/logs/ignatius.log` | `0600` on Unix | Rotated at 5 MB, one previous file kept |
| Saved queries | `queries/` under the resolved configuration directory, including named collections | `0600` for newly saved/replaced files on Unix; profile ACL on Windows | Written explicitly and kept until removed from disk |
| Saved-query replacement holds | Beside the original file, with a `.previous` suffix on the private staging name | Inherited from the original file | Removed after an ordinary replacement or restored on failure. An interrupted or conflicted replace can retain the file |
| User snippets | `snippets/` under the resolved configuration directory | `0600` for new captures from the full-screen editor on Unix; profile ACL on Windows | Written explicitly and kept until removed from disk |
| Removed saved queries and user snippets | Beside the original file, with `.removed` appended | Inherited from the original file | Kept until recovered or removed from disk |
| Statement history | `~/.local/share/ignatius/history.jsonl` | `0600` on Unix, set at creation and kept when the file is trimmed | Last 1000 entries by default; `ignatius history clear` removes it |
| Session recovery journal | `~/.local/share/ignatius/recovery/session_journal.json` (Windows: `%LOCALAPPDATA%\ignatius\recovery\session_journal.json`) | `0600` on Unix; recovery directory `0700` | Flagged clean on a normal exit and deleted at the next launch. `ignatius recovery discard` removes it when the slot is idle. 1 MiB per buffer, 24 MiB total |
| Session recovery lock | Empty `session.lock` beside the recovery journal | `0600` on Unix; profile ACL on Windows | Held by one workbench for its lifetime. The empty file stays between launches |

The session recovery journal holds the current text of open editor buffers, not
what ran. It holds no result rows, no connection credentials, no prompted
parameter values and no connection string. What the operator types literally
into SQL is stored like any other buffer text, including a credential typed into
a statement; the journal is a scratchpad, not a secret store, and
`ignatius recovery discard` removes it. Capturing a buffer does not record an
execution and does not add an entry to the statement history. A session started
with `history.enabled = false` or `--no-history` writes no recovery state at
all, so the mode that keeps less stays the mode that keeps less. `ignatius
recovery restore` prints the latest checkpoint and leaves it in place.
Interactive restore keeps the old journal until the next atomic checkpoint
replaces it. An enabled workbench claims the single recovery slot before
reading for startup, saving or removing the journal. A second workbench can
edit SQL and warns you to save its drafts. `recovery discard` requires an idle
slot. Keep `session.lock` in place while a workbench is open. Use different
`IGNATIUS_DATA_DIR` values for independent recovery or when running older
clients alongside this build.

Configuration writes, saved-query replacements, full-screen snippet captures,
history trimming and session recovery checkpoints reserve new sibling temporary
files exclusively, with Unix mode `0600` from creation.
Their contents are flushed and synced before rename; an existing temporary is
never reopened, followed or removed. Failed-write cleanup attempts remove
only this attempt's staging file. Stale files from an interrupted attempt are
left for the owner to inspect. Recovery uses the slot lock above to coordinate
its writers. Directory-entry durability across power loss depends on the
filesystem and operating system.

Migration backups reserve their timestamped name with exclusive creation,
including Unix `0600` before the first byte. Up to 128 existing-entry collisions
are skipped without following links. The backup contains the exact parsed
configuration bytes and is flushed and synced before replacement; an incomplete
backup is removed only by its own attempt, and a completed one remains available
if replacement fails. Migration is a parsed-snapshot operation: a concurrent
owner edit can still be overwritten. This does not provide compare-and-swap or
multi-process migration coordination.

Saved-query load/save refuses symbolic links and non-regular leaf entries;
listings omit them. A regular file replaced through a hard link is replaced as
a directory entry, leaving its other names unchanged. The configured library
root is trusted; same-user path replacement races are outside this boundary.

Reviewed Save moves the old file to a `.previous` sibling and verifies it
before publishing the staged draft at the now vacant name. A conflicting
destination keeps its bytes. If the old file needs attention, the application
reports the recovery path. An interrupted replace can leave a `.previous`
sibling in the query library. Inspect it before recovering or removing it.

Reviewed removal leaves the saved SQL or snippet contents in the `.removed`
file. The file remains readable with its existing permissions. To recover it,
rename it to its original filename once that name is available. An occupied
`.removed` destination is preserved, along with the source file.

Use `ignatius config paths` to locate the configuration and data directories.
To repeat first-run setup and keep saved SQL, rename only `config.toml`. The
configuration directory also holds queries, user snippets and their recovery
copies, so removing that directory removes those files.

## Release evidence handling

Feature 008 release evidence is separate from user configuration, query data and
local support logs. The current non-publishing workflow may retain only bounded
candidate artefacts, release records, checksum sidecars and safe identity or
gate metadata needed to review one exact target. Examples include product
version, source revision, working-tree state, target, compiler, build identity,
archive basename, byte size, SHA-256 digest and explicit inventory, signature,
provenance and readiness states.

Release evidence must not contain passwords, tokens, credential-bearing URIs,
SQL text, result rows, exports, configuration files, statement history,
environment dumps, process arguments or unrestricted logs. A workflow must use
explicit artefact, record and evidence paths rather than uploading the
workspace or user-data directories. The provider-neutral inventory and
signature/provenance contracts are defined in `release-evidence/inventory.md`
and `release-evidence/README.md`; their presence is not evidence that those
checks or evidence objects exist.

The candidate staging root is constrained by the schema-1 allowlist in
`release-evidence/scope.schema.json`: it contains a unique, non-empty list of
staging-root-relative portable paths, and the checker requires exactly those
ordinary files. Absolute or traversal paths, empty or dot components,
backslashes, colons, symlinks, non-regular files and paths outside the root are
rejected. This is only a file-set boundary; it does not scan secrets, generate
an inventory, verify signing or provenance, invoke a hosted runner, upload an
artefact or publish user data.

A local rehearsal is labelled `rehearsal` or `blocked` and never `published`.
Any hosted or long-term retention path for a live release, plus signing,
provenance, SBOM storage or publication, remains decision-gated and requires
owner-approved lifecycle, provider or offline mechanism where applicable, and
authorization.

## Native credentials and tickets

ADR-0012 closed Feature 001a without a native adapter. Its retained conditional
data-handling rule is still fixed: if a future GSSAPI, Kerberos or SSPI
requirement reopens that work, credentials, tickets, tokens and native
connection strings are secrets even when a provider describes them as
metadata. Any such adapter must keep them behind the existing non-printing
secret boundary and must never place them in configuration, history, logs,
release evidence or support bundles.

Native-driver diagnostics are untrusted text. They must pass through the same
redaction and terminal-sanitisation paths as other server-supplied messages
before display or logging. A support bundle may identify the product, source or
build, target, native dependency and error category, but must contain no ticket,
token, password, SQL text or result value. These rules do not select a provider,
dependency route or authentication mechanism.

## The statement history

Interactive sessions record what was run. Scripted `ignatius query` runs do not:
a script's SQL is already in the script, and a CI job should not accumulate a
file of statements nobody asked it to keep.

Each entry holds the time, the redacted connection target, the database, the
environment classification, the statement, its outcome and how long it took. It
holds no result rows and no password: the target goes through the same single
redaction implementation as every other output path before it is written.

**A statement that mentions a credential is never written.** The check looks for
`password`, `passwd`, `pwd`, `passphrase`, `secret`, `token`, `credential`,
`api_key`, `apikey` and `private_key` as substrings, so `password_hash` and
`access_token` are caught too. A statement in which the redaction below finds
something, such as a password in the connection URI of a subscription or of
`dblink`, is not written either. It over-refuses on purpose: a query about a `tokens_used` column is not
recorded either. A missing entry costs a retype; a password in a file that
outlives the session costs more.

That check is a heuristic and is not the only control. All of these are real:

| Control | What it does |
| --- | --- |
| `history.enabled = false` in `config.toml` | Nothing is ever recorded |
| `--no-history` | Pauses recording for one run |
| `Ctrl+K v` in the client | Pauses recording for the session, and the header says so |
| `ignatius history clear --yes` | Deletes the file |
| `ignatius history list` | Shows exactly what is kept |

A paused session is announced rather than hidden, in the header of the
full-screen client and in the opening lines of plain mode. The mode that keeps
less is the one worth stating.

## Logging

Off unless `IGNATIUS_LOG` is set. When on:

- SQL text and row values are never written. A statement appears as a job id and
  a character count, which identifies it in a support conversation without
  revealing it.
- Only Ignatius-owned events are admitted. Dependency tracing is excluded
  because a database driver may emit complete SQL at debug level. The variable
  accepts only `off`, `error`, `warn`, `info`, `debug` or `trace`; target
  directives fail closed.
- Every complete event passes through the one redaction implementation before
  any bytes are written.
- The file is size-bounded and rotated, so it cannot grow without limit.

Parameterized statements log only the job id and the character count of the
original template. The expanded SQL and all prompted values are deliberately
outside the logging descriptor.

## Redaction boundary

One implementation (`diagnostics::redaction`) processes every displayable string
that may carry a credential: connection URIs, libpq keyword/value strings,
environment and argument renderings, provider standard error, and complete log
events. It recognises URI userinfo passwords, in a PostgreSQL URI also those that
hold an unencoded `/`, `?` or `#`, the values of libpq secret keywords as libpq, a
shell, an environment file or JSON quotes and escapes them, inline
`Authorization` and `Proxy-Authorization` header values including quoted and
repr-style forms, and bare `Bearer` tokens of at least sixteen bytes. A known authorization scheme (`Bearer`, `Basic`, `Digest`,
`Negotiate`, `NTLM`) stays visible because it is not the secret.

It cannot recognise a password that appears as bare prose, the part behind a space
in a password that is neither quoted nor escaped, an unusual credential format, a
credential folded onto a header continuation line, or a secret split across
writes. A connection string that cannot be parsed is therefore
never repeated, not even redacted: the message says which part is wrong. Callers
must never place a bare secret into a message and must not build a second redaction
path; there is exactly one, and a divergence between two would be a leak.

## In memory

- Passwords are held in `secrecy::SecretString`, which does not print itself and
  zeroes on drop. Zeroing is best-effort: no userspace program can guarantee a
  value is unrecoverable from memory.
- Result rows are bounded by `query.max-buffered-rows`, default 10000. Rows past
  the cap are counted and dropped rather than retained.
- Parameter values are held only for one prompt and execution attempt. The
  simple-query request necessarily has a short-lived expanded copy in process
  memory; it is not retained, logged or written to history. Zeroing remains
  best-effort because no userspace program can guarantee memory erasure.

## Exposure this program cannot fix

- **Process arguments.** A password in a connection string on the command line is
  visible to every other process on the machine and is written to shell history.
  Use a `.pgpass` file, which this client reads: it keeps the password out of the
  command line, out of the environment, and out of shell history. A file others
  can read is refused rather than used.
- **Terminal scrollback.** Results shown on screen are in the terminal's buffer
  and, depending on the emulator, in its saved sessions.
- **The terminal clipboard path.** An explicitly copied value can be read or
  retained by the terminal, SSH path, multiplexer, or other applications. OSC 52
  is off by default, but enabling it is permission to move that value through
  the terminal. The client cannot verify acceptance or clear the destination.
